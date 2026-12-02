//! The OpenAI Codex CLI adapter.
//!
//! Codex writes rollout files to `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`.
//! Two layouts exist:
//!
//! - **Wrapped** (current): every line is `{"timestamp", "type", "payload"}`,
//!   where `type` is `session_meta`, `turn_context`, `response_item`,
//!   `event_msg` or `compacted`.
//! - **Legacy** (early 2025): the first line is the session header and later
//!   lines are bare response items, with `{"record_type": "state"}` lines mixed in.
//!
//! Codex records the conversation twice: as `response_item`s, which are what
//! the model saw, and as `event_msg`s, which are what the terminal showed.
//! This adapter reads the response items, and reads only token counts, turn
//! ends and errors from the event messages. Nothing is counted twice.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::LineOutcome;
use super::patch::parse_apply_patch;
use super::util::{command_text, parse_ts, str_field, string_field, summarize_tool};
use crate::model::{Event, EventKind, NoticeLevel};

const IGNORED_EVENT_MSGS: &[&str] = &[
    "user_message",
    "agent_message",
    "agent_reasoning",
    "agent_reasoning_raw_content",
    "agent_reasoning_section_break",
    "task_started",
    "exec_command_begin",
    "exec_command_end",
    "exec_command_output_delta",
    "patch_apply_begin",
    "patch_apply_end",
    "mcp_tool_call_begin",
    "mcp_tool_call_end",
    "web_search_begin",
    "web_search_end",
    "turn_diff",
    "plan_update",
    "get_history_entry_response",
    "background_event",
    "session_configured",
    "entered_review_mode",
    "exited_review_mode",
    "view_image_tool_call",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodexState {
    /// The model named by the latest `turn_context`.
    model: Option<String>,
    /// The cumulative token totals at the last `token_count`, to turn totals into deltas.
    last_total: TokenTotals,
    usage_seq: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct TokenTotals {
    input: u64,
    cached: u64,
    output: u64,
}

#[derive(Deserialize)]
struct Wrapped {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    ty: Option<String>,
    payload: Option<Value>,
}

/// A wrapped `session_meta` line. Newer logs nest the fields under `meta`.
fn session_meta(p: &Value, ts: Option<i64>) -> Event {
    let meta = p.get("meta").unwrap_or(p);
    Event {
        ts: ts.or_else(|| parse_ts(str_field(meta, &["timestamp"]))),
        uuid: None,
        kind: EventKind::SessionMeta {
            session_id: str_field(meta, &["id"]).map(str::to_string),
            cwd: str_field(meta, &["cwd"]).map(str::to_string),
            git_branch: p
                .get("git")
                .and_then(|g| str_field(g, &["branch"]).map(str::to_string)),
            format_version: str_field(meta, &["cli_version"]).map(str::to_string),
        },
    }
}

/// The text parts of a content array, joined with `sep`.
fn join_text(parts: Option<&Value>, sep: &str) -> String {
    parts
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|c| c.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(sep)
        })
        .unwrap_or_default()
}

impl CodexState {
    pub fn parse_line(&mut self, raw: &str, out: &mut Vec<Event>) -> LineOutcome {
        let Ok(w) = serde_json::from_str::<Wrapped>(raw) else {
            return LineOutcome::Malformed;
        };
        let start = out.len();
        let outcome = match (w.ty.as_deref(), w.payload) {
            (Some(ty), Some(payload)) => {
                let ts = parse_ts(w.timestamp.as_deref());
                self.wrapped(ty, &payload, ts, out)
            }
            _ => {
                // The legacy layout has no wrapper. Reparse the line as a bare value.
                let Ok(v) = serde_json::from_str::<Value>(raw) else {
                    return LineOutcome::Malformed;
                };
                Self::legacy(&v, out)
            }
        };
        match outcome {
            LineOutcome::Parsed if out.len() == start => LineOutcome::Ignored,
            other => other,
        }
    }

    fn wrapped(
        &mut self,
        ty: &str,
        p: &Value,
        ts: Option<i64>,
        out: &mut Vec<Event>,
    ) -> LineOutcome {
        match ty {
            "session_meta" => {
                out.push(session_meta(p, ts));
                LineOutcome::Parsed
            }
            "turn_context" => {
                if let Some(m) = str_field(p, &["model"]).map(str::to_string) {
                    self.model = Some(m);
                }
                LineOutcome::Ignored
            }
            "response_item" => Self::response_item(p, ts, out),
            "event_msg" => self.event_msg(p, ts, out),
            "compacted" => {
                out.push(Event {
                    ts,
                    uuid: None,
                    kind: EventKind::Notice {
                        level: NoticeLevel::Info,
                        text: "Context compacted".into(),
                    },
                });
                LineOutcome::Parsed
            }
            other => LineOutcome::Unknown(other.to_string()),
        }
    }

    fn legacy(v: &Value, out: &mut Vec<Event>) -> LineOutcome {
        if v.get("record_type").is_some() {
            return LineOutcome::Ignored;
        }
        if v.get("type").is_none() && v.get("id").is_some() && v.get("timestamp").is_some() {
            out.push(Event {
                ts: parse_ts(v.get("timestamp").and_then(Value::as_str)),
                uuid: None,
                kind: EventKind::SessionMeta {
                    session_id: str_field(v, &["id"]).map(str::to_string),
                    cwd: None,
                    git_branch: v
                        .get("git")
                        .and_then(|g| str_field(g, &["branch"]).map(str::to_string)),
                    format_version: Some("legacy".into()),
                },
            });
            return LineOutcome::Parsed;
        }
        Self::response_item(v, None, out)
    }

    fn response_item(p: &Value, ts: Option<i64>, out: &mut Vec<Event>) -> LineOutcome {
        let mut push = |kind: EventKind| {
            out.push(Event {
                ts,
                uuid: str_field(p, &["id"]).map(str::to_string),
                kind,
            })
        };
        let ty = string_field(p, "type");
        match ty {
            "message" => {
                let role = string_field(p, "role");
                let text = join_text(p.get("content"), "\n");
                if text.trim().is_empty() {
                    return LineOutcome::Ignored;
                }
                match role {
                    "user" => {
                        // Codex injects its environment and instructions as user messages.
                        let t = text.trim_start();
                        if t.starts_with("<environment_context>")
                            || t.starts_with("<user_instructions>")
                            || t.starts_with("# AGENTS.md")
                        {
                            return LineOutcome::Ignored;
                        }
                        push(EventKind::UserPrompt { text });
                    }
                    "assistant" => push(EventKind::AssistantText { text }),
                    _ => return LineOutcome::Ignored,
                }
            }
            "reasoning" => {
                let text = join_text(p.get("summary"), "\n\n");
                if text.trim().is_empty() {
                    return LineOutcome::Ignored;
                }
                push(EventKind::Thinking { text });
            }
            "function_call" | "custom_tool_call" | "local_shell_call" => {
                let call_id = str_field(p, &["call_id", "id"])
                    .map(str::to_string)
                    .unwrap_or_default();
                let (name, input): (String, Value) = match ty {
                    "function_call" => {
                        let args = p.get("arguments").and_then(Value::as_str).unwrap_or("{}");
                        let parsed = serde_json::from_str(args)
                            .unwrap_or_else(|_| Value::String(args.to_string()));
                        (
                            str_field(p, &["name"])
                                .map(str::to_string)
                                .unwrap_or_default(),
                            parsed,
                        )
                    }
                    "custom_tool_call" => (
                        str_field(p, &["name"])
                            .map(str::to_string)
                            .unwrap_or_default(),
                        p.get("input").cloned().unwrap_or(Value::Null),
                    ),
                    _ => (
                        "local_shell".to_string(),
                        p.get("action").cloned().unwrap_or(Value::Null),
                    ),
                };
                // apply_patch arrives as its own tool or as `shell ["apply_patch", patch]`.
                let patch_text = if name == "apply_patch" {
                    input
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| str_field(&input, &["input", "patch"]).map(str::to_string))
                } else {
                    input
                        .get("command")
                        .and_then(Value::as_array)
                        .filter(|c| c.first().and_then(Value::as_str) == Some("apply_patch"))
                        .and_then(|c| c.get(1))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                };
                let (name, summary) = if patch_text.is_some() {
                    ("apply_patch".to_string(), "apply patch".to_string())
                } else {
                    let summary = summarize_tool(&name, &input);
                    (name, summary)
                };
                let input_str = match &input {
                    Value::String(s) => s.clone(),
                    v => v.to_string(),
                };
                push(EventKind::ToolCall {
                    call_id: call_id.clone(),
                    name,
                    input: input_str,
                    summary,
                });
                if let Some(patch) = patch_text {
                    for f in parse_apply_patch(&patch) {
                        push(EventKind::FileEdit {
                            call_id: Some(call_id.clone()),
                            path: f.path,
                            op: f.op,
                            hunks: f.hunks,
                        });
                    }
                }
            }
            "function_call_output" | "custom_tool_call_output" => {
                let call_id = str_field(p, &["call_id"])
                    .map(str::to_string)
                    .unwrap_or_default();
                let (output, exit_code) = tool_output(p.get("output"));
                let is_error = exit_code.is_some_and(|c| c != 0)
                    || p.get("output")
                        .and_then(|o| o.get("success"))
                        .and_then(Value::as_bool)
                        == Some(false);
                push(EventKind::ToolResult {
                    call_id,
                    output,
                    is_error,
                    exit_code,
                    spawned_agent: None,
                });
            }
            "web_search_call" => {
                let query = p
                    .get("action")
                    .and_then(|a| str_field(a, &["query"]).map(str::to_string))
                    .unwrap_or_default();
                push(EventKind::ToolCall {
                    call_id: str_field(p, &["id"])
                        .map(str::to_string)
                        .unwrap_or_default(),
                    name: "web_search".into(),
                    input: p.get("action").map(Value::to_string).unwrap_or_default(),
                    summary: query,
                });
            }
            "" => return LineOutcome::Unknown("response_item:<missing type>".into()),
            other => return LineOutcome::Unknown(format!("response_item:{other}")),
        }
        LineOutcome::Parsed
    }

    fn event_msg(&mut self, p: &Value, ts: Option<i64>, out: &mut Vec<Event>) -> LineOutcome {
        let ty = string_field(p, "type");
        let mut push = |kind: EventKind| {
            out.push(Event {
                ts,
                uuid: None,
                kind,
            })
        };
        match ty {
            "token_count" => {
                let Some(total) = p.get("info").and_then(|i| i.get("total_token_usage")) else {
                    return LineOutcome::Ignored;
                };
                let n = |key| total.get(key).and_then(Value::as_u64).unwrap_or(0);
                let now = TokenTotals {
                    input: n("input_tokens"),
                    cached: n("cached_input_tokens"),
                    output: n("output_tokens"),
                };
                // A total below the last one means Codex started counting
                // again: the new total is all new usage.
                let prev = if now.input < self.last_total.input
                    || now.cached < self.last_total.cached
                    || now.output < self.last_total.output
                {
                    TokenTotals::default()
                } else {
                    self.last_total
                };
                self.last_total = now;
                let d_input = now.input.saturating_sub(prev.input);
                let d_cached = now.cached.saturating_sub(prev.cached);
                let d_output = now.output.saturating_sub(prev.output);
                if d_input == 0 && d_output == 0 {
                    return LineOutcome::Ignored;
                }
                self.usage_seq += 1;
                push(EventKind::Usage {
                    message_id: format!("codex-usage-{}", self.usage_seq),
                    model: self.model.clone().unwrap_or_else(|| "unknown".into()),
                    // OpenAI counts cached tokens inside input tokens.
                    input: d_input.saturating_sub(d_cached),
                    output: d_output,
                    cache_read: d_cached,
                    cache_write: 0,
                    cache_write_1h: 0,
                });
            }
            "task_complete" => push(EventKind::TurnEnd { duration_ms: None }),
            "turn_aborted" => push(EventKind::Notice {
                level: NoticeLevel::Interrupted,
                text: format!(
                    "Turn aborted: {}",
                    p.get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("interrupted")
                ),
            }),
            "error" | "stream_error" => push(EventKind::Notice {
                level: NoticeLevel::Error,
                text: str_field(p, &["message"])
                    .map(str::to_string)
                    .unwrap_or_else(|| "Error".into()),
            }),
            t if IGNORED_EVENT_MSGS.contains(&t) => return LineOutcome::Ignored,
            other => return LineOutcome::Unknown(format!("event_msg:{other}")),
        }
        LineOutcome::Parsed
    }
}

/// A function output is a string that is often JSON with `output` and `metadata.exit_code`.
fn tool_output(v: Option<&Value>) -> (String, Option<i32>) {
    let Some(v) = v else {
        return (String::new(), None);
    };
    let parsed: Option<Value> = match v {
        Value::String(s) if s.starts_with('{') => serde_json::from_str(s).ok(),
        Value::Object(_) => Some(v.clone()),
        _ => None,
    };
    if let Some(obj) = parsed.as_ref().filter(|o| o.get("output").is_some()) {
        let text = obj
            .get("output")
            .and_then(|o| o.as_str().map(str::to_string).or_else(|| command_text(o)))
            .unwrap_or_default();
        let code = obj
            .get("metadata")
            .and_then(|m| m.get("exit_code"))
            .and_then(Value::as_i64)
            .and_then(|c| i32::try_from(c).ok());
        return (text, code);
    }
    match v {
        Value::String(s) => {
            // Newer versions return plain text that starts with "Exit code: N".
            let code = s
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("Exit code: "))
                .and_then(|c| c.trim().parse().ok());
            (s.clone(), code)
        }
        other => (other.to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_lines(lines: &[Value]) -> (Vec<LineOutcome>, Vec<Event>) {
        let mut state = CodexState::default();
        let mut out = Vec::new();
        let outcomes = lines
            .iter()
            .map(|l| state.parse_line(&l.to_string(), &mut out))
            .collect();
        (outcomes, out)
    }

    fn item(payload: Value) -> Value {
        json!({"timestamp": "2026-01-15T11:00:00Z", "type": "response_item", "payload": payload})
    }

    fn msg(payload: Value) -> Value {
        json!({"timestamp": "2026-01-15T11:00:00Z", "type": "event_msg", "payload": payload})
    }

    fn context(model: &str) -> Value {
        json!({"type": "turn_context", "payload": {"model": model}})
    }

    fn totals(input: u64, cached: u64, output: u64) -> Value {
        msg(
            json!({"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": input, "cached_input_tokens": cached, "output_tokens": output
            }}}),
        )
    }

    /// (model, input, cache_read, output) of each usage event.
    fn usage(events: &[Event]) -> Vec<(String, u64, u64, u64)> {
        events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Usage {
                    model,
                    input,
                    cache_read,
                    output,
                    ..
                } => Some((model.clone(), *input, *cache_read, *output)),
                _ => None,
            })
            .collect()
    }

    fn only(events: &[Event]) -> &EventKind {
        assert_eq!(events.len(), 1, "{events:?}");
        &events[0].kind
    }

    #[test]
    fn totals_that_go_backward_start_a_new_count() {
        let (_, events) = parse_lines(&[
            context("gpt-5-codex"),
            totals(1000, 400, 100),
            totals(1500, 600, 150),
            totals(300, 100, 20),
            totals(500, 100, 60),
        ]);
        let m = "gpt-5-codex".to_string();
        assert_eq!(
            usage(&events),
            vec![
                (m.clone(), 600, 400, 100),
                (m.clone(), 300, 200, 50),
                (m.clone(), 200, 100, 20),
                (m, 200, 0, 40),
            ]
        );
    }

    #[test]
    fn a_drop_in_any_one_total_starts_a_new_count() {
        let m = "gpt-5-codex".to_string();
        // Only output goes backward.
        let (_, events) = parse_lines(&[
            context("gpt-5-codex"),
            totals(1000, 400, 100),
            totals(1500, 600, 50),
        ]);
        assert_eq!(
            usage(&events),
            vec![(m.clone(), 600, 400, 100), (m.clone(), 900, 600, 50)]
        );
        // Only cached input goes backward.
        let (_, events) = parse_lines(&[
            context("gpt-5-codex"),
            totals(1000, 400, 100),
            totals(1500, 300, 150),
        ]);
        assert_eq!(
            usage(&events),
            vec![(m.clone(), 600, 400, 100), (m, 1200, 300, 150)]
        );
    }

    #[test]
    fn each_turn_context_sets_the_model_for_later_usage() {
        let (outcomes, events) = parse_lines(&[
            context("gpt-5-codex"),
            totals(100, 0, 10),
            context("gpt-5-codex-mini"),
            totals(300, 0, 30),
        ]);
        assert_eq!(outcomes[0], LineOutcome::Ignored);
        let models: Vec<String> = usage(&events).into_iter().map(|u| u.0).collect();
        assert_eq!(models, ["gpt-5-codex", "gpt-5-codex-mini"]);
    }

    #[test]
    fn local_shell_call_is_a_shell_tool_call() {
        let (_, events) = parse_lines(&[item(json!({
            "type": "local_shell_call", "call_id": "c1", "status": "completed",
            "action": {"type": "exec", "command": ["bash", "-lc", "cargo test"]}
        }))]);
        match only(&events) {
            EventKind::ToolCall {
                call_id,
                name,
                summary,
                ..
            } => {
                assert_eq!(call_id, "c1");
                assert_eq!(name, "local_shell");
                assert_eq!(summary, "cargo test");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn exec_command_reads_cmd() {
        let (_, events) = parse_lines(&[item(json!({
            "type": "function_call", "call_id": "c2", "name": "exec_command",
            "arguments": json!({"cmd": "go test ./..."}).to_string()
        }))]);
        match only(&events) {
            EventKind::ToolCall { name, summary, .. } => {
                assert_eq!(name, "exec_command");
                assert_eq!(summary, "go test ./...");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn web_search_call_shows_the_query() {
        let (_, events) = parse_lines(&[item(json!({
            "type": "web_search_call", "id": "ws1", "status": "completed",
            "action": {"type": "search", "query": "tokio select cancel safety"}
        }))]);
        match only(&events) {
            EventKind::ToolCall {
                call_id,
                name,
                summary,
                ..
            } => {
                assert_eq!(call_id, "ws1");
                assert_eq!(name, "web_search");
                assert_eq!(summary, "tokio select cancel safety");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn turn_aborted_is_an_interruption() {
        let (_, events) = parse_lines(&[
            msg(json!({"type": "turn_aborted", "reason": "user_interrupt"})),
            msg(json!({"type": "turn_aborted"})),
        ]);
        let texts: Vec<(NoticeLevel, String)> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Notice { level, text } => Some((*level, text.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                (
                    NoticeLevel::Interrupted,
                    "Turn aborted: user_interrupt".into()
                ),
                (NoticeLevel::Interrupted, "Turn aborted: interrupted".into()),
            ]
        );
    }

    #[test]
    fn error_and_stream_error_are_error_notices() {
        let (_, events) = parse_lines(&[
            msg(json!({"type": "error", "message": "rate limited"})),
            msg(json!({"type": "stream_error", "message": "stream disconnected"})),
            msg(json!({"type": "error"})),
        ]);
        let texts: Vec<(NoticeLevel, String)> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Notice { level, text } => Some((*level, text.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                (NoticeLevel::Error, "rate limited".into()),
                (NoticeLevel::Error, "stream disconnected".into()),
                (NoticeLevel::Error, "Error".into()),
            ]
        );
    }
}

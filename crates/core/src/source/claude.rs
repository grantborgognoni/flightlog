//! The Claude Code adapter.
//!
//! Claude Code writes one JSON object per line to
//! `~/.claude/projects/<project>/<session>.jsonl`, and one file per subagent
//! to `<session>/subagents/agent-<id>.jsonl`. Each line has a `type`. The
//! `user` and `assistant` lines carry an Anthropic Messages API `message`.
//! One API response is split across several lines, one per content block,
//! and each of those lines repeats the response's `usage`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

use super::LineOutcome;
use super::util::{
    lenient_bool, lenient_count, lenient_millis, lenient_string, parse_ts, string_field,
    summarize_tool,
};
use crate::model::{DiffLine, EditOp, Event, EventKind, Hunk, LineKind, NoticeLevel};

/// Line types that are known and carry nothing the timeline shows.
const IGNORED_TYPES: &[&str] = &[
    "attachment",
    "api-request",
    "api-request-blob",
    "api-request-shape",
    "data-flow-records",
    "mode",
    "permission-mode",
    "session-owner",
    "atis-latch",
    "last-prompt",
    "queue-operation",
    "tools-used",
    "file-history-snapshot",
    "file-history-delta",
    "pr-link",
    "agent-name",
    "bridge-session",
    "frame-link",
    "cost-state",
    "artifact-comment-monitor",
    "progress",
];

/// `system` subtypes that are known and not shown.
const IGNORED_SYSTEM: &[&str] = &[
    "stop_hook_summary",
    "local_command",
    "away_summary",
    "bridge_status",
    "agents_killed",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeState {
    meta_emitted: bool,
}

/// One log line. Fields are read leniently: a field with an unexpected type
/// reads as missing instead of dropping the whole line.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(rename = "type", default, deserialize_with = "lenient_string")]
    ty: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    uuid: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    timestamp: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    session_id: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    cwd: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    git_branch: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    version: Option<String>,
    #[serde(default, deserialize_with = "lenient_bool")]
    is_meta: Option<bool>,
    #[serde(default, deserialize_with = "lenient_bool")]
    is_api_error_message: Option<bool>,
    #[serde(default, deserialize_with = "lenient_string")]
    subtype: Option<String>,
    #[serde(default, deserialize_with = "lenient_millis")]
    duration_ms: Option<i64>,
    #[serde(default, deserialize_with = "lenient_string")]
    content: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    ai_title: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    custom_title: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    summary: Option<String>,
    #[serde(borrow)]
    message: Option<Message<'a>>,
    #[serde(borrow)]
    tool_use_result: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(default, deserialize_with = "lenient_string")]
    id: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    model: Option<String>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default, deserialize_with = "lenient_count")]
    input_tokens: u64,
    #[serde(default, deserialize_with = "lenient_count")]
    output_tokens: u64,
    #[serde(default, deserialize_with = "lenient_count")]
    cache_read_input_tokens: u64,
    #[serde(default, deserialize_with = "lenient_count")]
    cache_creation_input_tokens: u64,
    cache_creation: Option<CacheCreation>,
}

/// Cache writes split by lifetime.
#[derive(Deserialize)]
struct CacheCreation {
    #[serde(default, deserialize_with = "lenient_count")]
    ephemeral_1h_input_tokens: u64,
}

#[derive(Deserialize)]
struct Block<'a> {
    #[serde(rename = "type")]
    ty: String,
    text: Option<String>,
    thinking: Option<String>,
    id: Option<String>,
    name: Option<String>,
    #[serde(borrow)]
    input: Option<&'a RawValue>,
    tool_use_id: Option<String>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
    is_error: Option<bool>,
}

/// The parts of `toolUseResult` this adapter reads. Its shape depends on the tool.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ToolUseResult {
    #[serde(rename = "type")]
    ty: Option<String>,
    file_path: Option<String>,
    content: Option<Value>,
    structured_patch: Option<Vec<PatchHunk>>,
    original_file: Option<String>,
    agent_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchHunk {
    old_start: u32,
    new_start: u32,
    lines: Vec<String>,
}

impl ClaudeState {
    pub fn parse_line(&mut self, raw: &str, out: &mut Vec<Event>) -> LineOutcome {
        let line: Line<'_> = match serde_json::from_str(raw) {
            Ok(l) => l,
            Err(_) => return LineOutcome::Malformed,
        };
        let ts = parse_ts(line.timestamp.as_deref());
        let start = out.len();
        let ty = line.ty.as_deref().unwrap_or("");

        if !self.meta_emitted
            && line.session_id.is_some()
            && matches!(ty, "user" | "assistant" | "system")
        {
            self.meta_emitted = true;
            out.push(Event {
                ts,
                uuid: None,
                kind: EventKind::SessionMeta {
                    session_id: line.session_id.clone(),
                    cwd: line.cwd.clone(),
                    git_branch: line.git_branch.clone().filter(|b| !b.is_empty()),
                    format_version: line.version.clone(),
                },
            });
        }

        let mut push = |kind: EventKind| {
            out.push(Event {
                ts,
                uuid: line.uuid.clone(),
                kind,
            })
        };

        match ty {
            "user" => {
                if line.is_meta == Some(true) {
                    return LineOutcome::Ignored;
                }
                let Some(msg) = &line.message else {
                    return LineOutcome::Ignored;
                };
                user_message(msg, line.tool_use_result, &mut push);
            }
            "assistant" => {
                let Some(msg) = &line.message else {
                    return LineOutcome::Ignored;
                };
                assistant_message(msg, line.is_api_error_message == Some(true), &mut push);
            }
            "system" => {
                if let Some(outcome) = system_line(&line, &mut push) {
                    return outcome;
                }
            }
            "ai-title" | "custom-title" | "summary" => {
                let text = line.custom_title.or(line.ai_title).or(line.summary);
                match text {
                    Some(text) if !text.trim().is_empty() => push(EventKind::Title { text }),
                    _ => return LineOutcome::Ignored,
                }
            }
            t if IGNORED_TYPES.contains(&t) => return LineOutcome::Ignored,
            "" => return LineOutcome::Unknown("<missing type>".into()),
            other => return LineOutcome::Unknown(other.to_string()),
        }

        if out.len() == start {
            LineOutcome::Ignored
        } else {
            LineOutcome::Parsed
        }
    }
}

/// A user message: prompts, and the results of tool calls.
fn user_message(
    msg: &Message<'_>,
    tool_use_result: Option<&RawValue>,
    push: &mut impl FnMut(EventKind),
) {
    let mut tur = tool_use_result.and_then(|r| serde_json::from_str::<ToolUseResult>(r.get()).ok());
    for block in content_blocks(msg.content) {
        match block {
            ContentItem::Text(text) => push_user_text(push, text),
            ContentItem::Block(b) if b.ty == "text" => {
                push_user_text(push, b.text.unwrap_or_default())
            }
            ContentItem::Block(b) if b.ty == "tool_result" => {
                let call_id = b.tool_use_id.unwrap_or_default();
                let output = result_text(b.content);
                let r = tur.take().unwrap_or_default();
                push(EventKind::ToolResult {
                    call_id: call_id.clone(),
                    output,
                    is_error: b.is_error.unwrap_or(false),
                    exit_code: None,
                    spawned_agent: r.agent_id.clone(),
                });
                if let Some(edit) = file_edit(Some(call_id), r) {
                    push(edit);
                }
            }
            ContentItem::Block(_) => {}
        }
    }
}

/// An assistant message: replies, thinking, tool calls and token usage.
/// `api_error` marks a message that reports a failed API call.
fn assistant_message(msg: &Message<'_>, api_error: bool, push: &mut impl FnMut(EventKind)) {
    let model = msg.model.clone().unwrap_or_default();
    let synthetic = model == "<synthetic>";
    for block in content_blocks(msg.content) {
        let ContentItem::Block(b) = block else {
            continue;
        };
        match b.ty.as_str() {
            "text" => {
                let text = b.text.unwrap_or_default();
                if api_error {
                    push(EventKind::Notice {
                        level: NoticeLevel::Error,
                        text,
                    });
                } else if !text.trim().is_empty() {
                    push(EventKind::AssistantText { text });
                }
            }
            "thinking" => {
                let text = b.thinking.unwrap_or_default();
                if !text.trim().is_empty() {
                    push(EventKind::Thinking { text });
                }
            }
            "tool_use" | "server_tool_use" => {
                let name = b.name.unwrap_or_default();
                let input = b.input.map(|r| r.get().to_string()).unwrap_or_default();
                let value: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
                push(EventKind::ToolCall {
                    call_id: b.id.unwrap_or_default(),
                    summary: summarize_tool(&name, &value),
                    name,
                    input,
                });
            }
            _ => {}
        }
    }
    if let (Some(u), Some(id), false) = (&msg.usage, &msg.id, synthetic) {
        push(EventKind::Usage {
            message_id: id.clone(),
            model,
            input: u.input_tokens,
            output: u.output_tokens,
            cache_read: u.cache_read_input_tokens,
            cache_write: u.cache_creation_input_tokens,
            cache_write_1h: u
                .cache_creation
                .as_ref()
                .map_or(0, |c| c.ephemeral_1h_input_tokens)
                .min(u.cache_creation_input_tokens),
        });
    }
}

/// A `system` line. Returns the outcome for a subtype that adds no event.
fn system_line(line: &Line<'_>, push: &mut impl FnMut(EventKind)) -> Option<LineOutcome> {
    match line.subtype.as_deref().unwrap_or("") {
        "turn_duration" => push(EventKind::TurnEnd {
            duration_ms: line.duration_ms,
        }),
        "api_error" => push(EventKind::Notice {
            level: NoticeLevel::Error,
            text: line.content.clone().unwrap_or_else(|| "API error".into()),
        }),
        "compact_boundary" => push(EventKind::Notice {
            level: NoticeLevel::Info,
            text: "Context compacted".into(),
        }),
        "informational" => push(EventKind::Notice {
            level: NoticeLevel::Info,
            text: line.content.clone().unwrap_or_default(),
        }),
        s if IGNORED_SYSTEM.contains(&s) => return Some(LineOutcome::Ignored),
        other => return Some(LineOutcome::Unknown(format!("system:{other}"))),
    }
    None
}

fn push_user_text(push: &mut impl FnMut(EventKind), text: String) {
    if text.trim().is_empty() {
        return;
    }
    if text.starts_with("[Request interrupted by user") {
        push(EventKind::Notice {
            level: NoticeLevel::Interrupted,
            text,
        });
    } else {
        push(EventKind::UserPrompt { text });
    }
}

enum ContentItem<'a> {
    Text(String),
    Block(Block<'a>),
}

/// Message content is either a string or an array of blocks.
fn content_blocks<'a>(raw: Option<&'a RawValue>) -> Vec<ContentItem<'a>> {
    let Some(raw) = raw else { return Vec::new() };
    let s = raw.get();
    if s.starts_with('"') {
        return serde_json::from_str::<String>(s)
            .map(|t| vec![ContentItem::Text(t)])
            .unwrap_or_default();
    }
    if s.starts_with('[') {
        // Parse block by block so one odd block can't drop the others.
        if let Ok(items) = serde_json::from_str::<Vec<&'a RawValue>>(s) {
            return items
                .into_iter()
                .filter_map(|i| serde_json::from_str::<Block<'a>>(i.get()).ok())
                .map(ContentItem::Block)
                .collect();
        }
    }
    Vec::new()
}

/// A tool result's content is a string or an array of text and image parts.
fn result_text(raw: Option<&RawValue>) -> String {
    let Some(raw) = raw else { return String::new() };
    match serde_json::from_str::<Value>(raw.get()) {
        Ok(Value::String(s)) => s,
        Ok(Value::Array(parts)) => parts
            .iter()
            .map(|p| match p.get("type").and_then(Value::as_str) {
                Some("text") => string_field(p, "text").to_string(),
                Some(other) => format!("[{other}]"),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Files up to this size are stored whole, for the context around a diff.
const WHOLE_FILE_LIMIT: usize = 256 * 1024;

/// Applies a structured patch to the original file and returns one hunk
/// covering the whole file. Returns `None` if the patch doesn't fit the file.
fn whole_file_hunk(original: &str, patch: &[PatchHunk]) -> Option<Hunk> {
    let old: Vec<&str> = original.lines().collect();
    let context = |l: &&str| DiffLine {
        kind: LineKind::Context,
        text: l.to_string(),
    };
    let mut lines: Vec<DiffLine> = Vec::with_capacity(old.len() + 8);
    let mut at = 0usize;
    let mut hunks: Vec<&PatchHunk> = patch.iter().collect();
    hunks.sort_by_key(|h| h.old_start);
    for h in hunks {
        let start = (h.old_start as usize).saturating_sub(1);
        if start < at || start > old.len() {
            return None;
        }
        lines.extend(old[at..start].iter().map(context));
        at = start;
        for l in &h.lines {
            let kind = match l.chars().next() {
                Some(' ') => LineKind::Context,
                Some('-') => LineKind::Remove,
                Some('+') => LineKind::Add,
                _ => continue,
            };
            let text = &l[1..];
            if kind != LineKind::Add {
                if old.get(at).copied() != Some(text) {
                    return None;
                }
                at += 1;
            }
            lines.push(DiffLine {
                kind,
                text: text.to_string(),
            });
        }
    }
    lines.extend(old[at.min(old.len())..].iter().map(context));
    Some(Hunk {
        old_start: 1,
        new_start: 1,
        lines,
    })
}

/// Builds a file edit from an Edit, MultiEdit or Write result.
fn file_edit(call_id: Option<String>, r: ToolUseResult) -> Option<EventKind> {
    let path = r.file_path?;
    let patch = r.structured_patch?;
    let created = r.ty.as_deref() == Some("create");
    let hunks: Vec<Hunk> = if created && patch.is_empty() {
        let content = r.content.as_ref().and_then(Value::as_str).unwrap_or("");
        vec![Hunk {
            old_start: 1,
            new_start: 1,
            lines: content
                .lines()
                .map(|l| DiffLine {
                    kind: LineKind::Add,
                    text: l.to_string(),
                })
                .collect(),
        }]
    } else if let Some(whole) = r
        .original_file
        .as_deref()
        .filter(|o| o.len() <= WHOLE_FILE_LIMIT)
        .and_then(|o| whole_file_hunk(o, &patch))
    {
        vec![whole]
    } else {
        patch
            .iter()
            .map(|h| {
                Hunk::from_prefixed_lines(
                    h.old_start,
                    h.new_start,
                    h.lines.iter().map(String::as_str),
                )
            })
            .collect()
    };
    Some(EventKind::FileEdit {
        call_id,
        path,
        op: if created {
            EditOp::Create
        } else {
            EditOp::Update
        },
        hunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old_start: u32, lines: &[&str]) -> PatchHunk {
        PatchHunk {
            old_start,
            new_start: old_start,
            lines: lines.iter().map(|l| l.to_string()).collect(),
        }
    }

    #[test]
    fn whole_file_keeps_unchanged_lines_as_context() {
        let original = "a\nb\nc\nd\ne\n";
        let h = whole_file_hunk(original, &[hunk(3, &[" c", "-d", "+D"])]).unwrap();
        let kinds: Vec<LineKind> = h.lines.iter().map(|l| l.kind).collect();
        use LineKind::*;
        assert_eq!(kinds, vec![Context, Context, Context, Remove, Add, Context]);
        assert_eq!(h.lines[4].text, "D");
    }

    fn parse(line: &str) -> (LineOutcome, Vec<Event>) {
        let mut out = Vec::new();
        let outcome = ClaudeState::default().parse_line(line, &mut out);
        (outcome, out)
    }

    #[test]
    fn null_usage_fields_keep_the_line() {
        let (outcome, out) = parse(
            r#"{"type":"assistant","sessionId":"s","message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":5,"output_tokens":7,"cache_read_input_tokens":null,"cache_creation_input_tokens":null}}}"#,
        );
        assert_eq!(outcome, LineOutcome::Parsed);
        assert!(out.iter().any(|e| matches!(
            e.kind,
            EventKind::Usage {
                input: 5,
                output: 7,
                cache_read: 0,
                cache_write: 0,
                ..
            }
        )));
    }

    #[test]
    fn a_float_duration_is_read() {
        let (outcome, out) =
            parse(r#"{"type":"system","subtype":"turn_duration","durationMs":1234.7}"#);
        assert_eq!(outcome, LineOutcome::Parsed);
        assert!(matches!(
            out[0].kind,
            EventKind::TurnEnd {
                duration_ms: Some(1234)
            }
        ));
    }

    #[test]
    fn an_unknown_type_with_object_fields_is_unknown() {
        let (outcome, _) = parse(r#"{"type":"brand-new","content":{"a":1},"summary":[1,2]}"#);
        assert_eq!(outcome, LineOutcome::Unknown("brand-new".into()));
    }

    #[test]
    fn whole_file_rejects_a_patch_that_does_not_fit() {
        assert!(whole_file_hunk("a\nb\n", &[hunk(1, &["-x"])]).is_none());
    }

    fn edit_result(result: serde_json::Value) -> EventKind {
        let line = serde_json::json!({
            "type": "user", "sessionId": "s", "uuid": "u2",
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}
            ]},
            "toolUseResult": result,
        });
        let (outcome, out) = parse(&line.to_string());
        assert_eq!(outcome, LineOutcome::Parsed);
        out.into_iter()
            .find(|e| matches!(e.kind, EventKind::FileEdit { .. }))
            .unwrap()
            .kind
    }

    #[test]
    fn an_edit_result_keeps_its_hunk_line_numbers() {
        let kind = edit_result(serde_json::json!({
            "filePath": "/p/src/lib.rs",
            "structuredPatch": [
                {"oldStart": 10, "oldLines": 3, "newStart": 10, "newLines": 3,
                 "lines": [" a", "-b", "+B", " c"]},
                {"oldStart": 40, "oldLines": 1, "newStart": 40, "newLines": 2,
                 "lines": [" x", "+y"]}
            ]
        }));
        let EventKind::FileEdit {
            call_id,
            path,
            op,
            hunks,
        } = kind
        else {
            unreachable!()
        };
        assert_eq!(call_id.as_deref(), Some("t1"));
        assert_eq!(path, "/p/src/lib.rs");
        assert_eq!(op, EditOp::Update);
        let starts: Vec<(u32, u32)> = hunks.iter().map(|h| (h.old_start, h.new_start)).collect();
        assert_eq!(starts, vec![(10, 10), (40, 40)]);
        let first: Vec<(LineKind, &str)> = hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.text.as_str()))
            .collect();
        use LineKind::*;
        assert_eq!(
            first,
            vec![(Context, "a"), (Remove, "b"), (Add, "B"), (Context, "c")]
        );
    }

    #[test]
    fn a_created_file_shows_its_content_as_added() {
        let kind = edit_result(serde_json::json!({
            "type": "create", "filePath": "/p/new.txt",
            "content": "one\ntwo\n", "structuredPatch": []
        }));
        let EventKind::FileEdit { op, hunks, .. } = kind else {
            unreachable!()
        };
        assert_eq!(op, EditOp::Create);
        let lines: Vec<(LineKind, &str)> = hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.text.as_str()))
            .collect();
        assert_eq!(lines, vec![(LineKind::Add, "one"), (LineKind::Add, "two")]);
    }

    #[test]
    fn title_lines_become_titles() {
        let title = |line: &str| match parse(line) {
            (LineOutcome::Parsed, out) => match &out[0].kind {
                EventKind::Title { text } => Some(text.clone()),
                other => panic!("{other:?}"),
            },
            (LineOutcome::Ignored, _) => None,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            title(r#"{"type":"ai-title","aiTitle":"Fix the parser"}"#).as_deref(),
            Some("Fix the parser")
        );
        assert_eq!(
            title(r#"{"type":"custom-title","customTitle":"Mine"}"#).as_deref(),
            Some("Mine")
        );
        assert_eq!(
            title(r#"{"type":"summary","summary":"Older format"}"#).as_deref(),
            Some("Older format")
        );
        assert_eq!(title(r#"{"type":"ai-title","aiTitle":"  "}"#), None);
    }
}

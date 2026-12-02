//! Builds the session timeline from stored events.
//!
//! A tool call and its result become one row, with the time between them as
//! the duration. A subagent's events nest under the call that started it.

use std::collections::{HashMap, HashSet};

use crate::index::{RowKind, RowStatus, TimelineRow};
use crate::model::{EventKind, NoticeLevel};
use crate::redact::truncate_clear_of_secrets;
use crate::source::{sat_u32, truncate_chars};
use crate::testrun::TestStatus;

/// One event as read back from the index.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredEvent {
    pub seq: u32,
    pub agent_id: Option<String>,
    pub ts: Option<i64>,
    pub kind: EventKind,
    pub test: Option<TestStatus>,
}

/// A subagent and the call that started it, from its `meta.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentLink {
    pub agent_id: String,
    pub parent_call: Option<String>,
    pub description: Option<String>,
}

/// The first non-empty line, with whitespace collapsed, cut to 300 characters.
/// A secret that crosses the cut is dropped whole.
pub fn preview(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_clear_of_secrets(&collapsed, 300).to_string()
}

/// A session title made from its first prompt, for sessions the agent
/// didn't title: the first sentence or line, cut at a word boundary near
/// 60 characters, without a trailing full stop.
pub fn title_from_prompt(prompt: &str) -> String {
    const MAX: usize = 56;
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    // End at the first sentence break: a full stop, question or exclamation
    // mark followed by a space.
    let sentence = line
        .char_indices()
        .find(|&(i, c)| matches!(c, '.' | '?' | '!') && line[i + c.len_utf8()..].starts_with(' '))
        .map_or(line.as_str(), |(i, c)| &line[..i + c.len_utf8()]);
    let mut title = if sentence.chars().count() <= MAX {
        sentence.to_string()
    } else {
        let cut = truncate_chars(sentence, MAX);
        let cut = cut.rfind(' ').map_or(cut, |i| &cut[..i]);
        format!("{}…", cut.trim_end_matches([',', ';', ':', ' ']))
    };
    if title.ends_with('.') && !title.ends_with("..") {
        title.pop();
    }
    if title.is_empty() {
        "Untitled session".into()
    } else {
        title
    }
}

/// Shortens MCP tool names: `mcp__github__create_issue` becomes `github.create_issue`.
pub fn tool_label(name: &str) -> String {
    match name.strip_prefix("mcp__") {
        Some(rest) => rest.replacen("__", ".", 1),
        None => name.to_string(),
    }
}

pub fn is_agent_tool(name: &str) -> bool {
    matches!(name, "Agent" | "Task")
}

/// How an event reads wherever it is shown: its row kind, label and status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub kind: RowKind,
    pub label: String,
    pub status: RowStatus,
}

/// How `kind` reads. `in_agent` is true for a subagent's events, whose
/// prompt is the task it was given. A tool call reads as pending until its
/// result is known. `None` for events that are never shown on their own.
pub fn look(kind: &EventKind, in_agent: bool) -> Option<Look> {
    let (kind, label, status) = match kind {
        EventKind::UserPrompt { .. } => (
            RowKind::Prompt,
            if in_agent { "Task" } else { "You" },
            RowStatus::None,
        ),
        EventKind::AssistantText { .. } => (RowKind::Assistant, "Reply", RowStatus::None),
        EventKind::Thinking { .. } => (RowKind::Thinking, "Thinking", RowStatus::None),
        EventKind::Notice { level, .. } => match level {
            NoticeLevel::Error => (RowKind::Notice, "Error", RowStatus::Error),
            NoticeLevel::Interrupted => (RowKind::Notice, "Interrupted", RowStatus::Interrupted),
            NoticeLevel::Info => (RowKind::Notice, "Notice", RowStatus::None),
        },
        EventKind::ToolCall { name, .. } => {
            let kind = if is_agent_tool(name) {
                RowKind::Agent
            } else {
                RowKind::Tool
            };
            return Some(Look {
                kind,
                label: tool_label(name),
                status: RowStatus::Pending,
            });
        }
        EventKind::ToolResult { is_error, .. } => (
            RowKind::Tool,
            "Output",
            if *is_error {
                RowStatus::Error
            } else {
                RowStatus::Ok
            },
        ),
        EventKind::FileEdit { .. } => (RowKind::Tool, "Edit", RowStatus::Ok),
        EventKind::TurnEnd { .. }
        | EventKind::SessionMeta { .. }
        | EventKind::Title { .. }
        | EventKind::Usage { .. } => return None,
    };
    Some(Look {
        kind,
        label: label.to_string(),
        status,
    })
}

struct Ctx<'a> {
    results: HashMap<&'a str, &'a StoredEvent>,
    diffs: HashMap<&'a str, (u32, u32)>,
    agent_for_call: HashMap<&'a str, &'a str>,
    groups: HashMap<Option<&'a str>, Vec<&'a StoredEvent>>,
    visited: HashSet<&'a str>,
    redact: &'a dyn Fn(&str) -> String,
}

/// Builds the rows. `redact` is applied to every preview.
pub fn build<'a>(
    events: &'a [StoredEvent],
    agents: &'a [AgentLink],
    redact: &dyn Fn(&str) -> String,
) -> Vec<TimelineRow> {
    let mut ctx = Ctx {
        results: HashMap::new(),
        diffs: HashMap::new(),
        agent_for_call: HashMap::new(),
        groups: HashMap::new(),
        visited: HashSet::new(),
        redact,
    };
    for a in agents {
        if let Some(call) = &a.parent_call {
            ctx.agent_for_call.insert(call, &a.agent_id);
        }
    }
    for e in events {
        match &e.kind {
            EventKind::ToolResult {
                call_id,
                spawned_agent,
                ..
            } => {
                ctx.results.insert(call_id, e);
                if let Some(agent) = spawned_agent {
                    ctx.agent_for_call.entry(call_id).or_insert(agent);
                }
            }
            EventKind::FileEdit {
                call_id: Some(call_id),
                hunks,
                ..
            } => {
                let d = ctx.diffs.entry(call_id).or_default();
                for h in hunks {
                    d.0 += sat_u32(h.added());
                    d.1 += sat_u32(h.removed());
                }
            }
            _ => {}
        }
        ctx.groups.entry(e.agent_id.as_deref()).or_default().push(e);
    }
    for g in ctx.groups.values_mut() {
        g.sort_by_key(|e| e.seq);
    }

    let mut rows = Vec::new();
    emit(&mut ctx, None, 0, None, &mut rows);

    // Subagents whose launching call wasn't found still get shown, at the end.
    let mut orphans: Vec<(u32, &str)> = ctx
        .groups
        .iter()
        .filter_map(|(k, v)| k.map(|id| (v.first().map_or(0, |e| e.seq), id)))
        .filter(|(_, id)| !ctx.visited.contains(id))
        .collect();
    orphans.sort();
    for (_, id) in orphans {
        ctx.visited.insert(id);
        emit(&mut ctx, Some(id), 0, None, &mut rows);
    }
    rows
}

fn emit<'a>(
    ctx: &mut Ctx<'a>,
    agent: Option<&'a str>,
    depth: u32,
    parent_seq: Option<u32>,
    rows: &mut Vec<TimelineRow>,
) {
    let Some(events) = ctx.groups.remove(&agent) else {
        return;
    };
    for e in events {
        let Some(look) = look(&e.kind, e.agent_id.is_some()) else {
            continue;
        };
        let mut row = TimelineRow {
            seq: e.seq,
            depth,
            kind: look.kind,
            ts: e.ts,
            duration_ms: None,
            label: look.label,
            text: String::new(),
            status: look.status,
            test: None,
            agent_id: e.agent_id.clone(),
            parent_seq,
            diff_added: 0,
            diff_removed: 0,
        };
        match &e.kind {
            EventKind::UserPrompt { text }
            | EventKind::AssistantText { text }
            | EventKind::Thinking { text }
            | EventKind::Notice { text, .. } => {
                row.text = (ctx.redact)(&preview(text));
                rows.push(row);
            }
            EventKind::ToolCall {
                call_id, summary, ..
            } => {
                let result = ctx.results.get(call_id.as_str()).copied();
                let spawned = ctx.agent_for_call.get(call_id.as_str()).copied();
                if spawned.is_some() {
                    row.kind = RowKind::Agent;
                }
                row.status = match result.map(|r| &r.kind) {
                    Some(EventKind::ToolResult { is_error: true, .. }) => RowStatus::Error,
                    Some(_) => RowStatus::Ok,
                    None => RowStatus::Pending,
                };
                row.text = (ctx.redact)(summary);
                row.duration_ms = match (e.ts, result.and_then(|r| r.ts)) {
                    (Some(a), Some(b)) if b >= a => Some(b - a),
                    _ => None,
                };
                row.test = result.and_then(|r| r.test);
                if let Some((a, r)) = ctx.diffs.get(call_id.as_str()) {
                    row.diff_added = *a;
                    row.diff_removed = *r;
                }
                rows.push(row);
                if let Some(agent_id) = spawned
                    && ctx.visited.insert(agent_id)
                {
                    emit(ctx, Some(agent_id), depth + 1, Some(e.seq), rows);
                }
            }
            // Results and edits fold into their call's row.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(seq: u32, agent: Option<&str>, ts: i64, kind: EventKind) -> StoredEvent {
        StoredEvent {
            seq,
            agent_id: agent.map(str::to_string),
            ts: Some(ts),
            kind,
            test: None,
        }
    }

    #[test]
    fn pairs_calls_with_results_and_nests_agents() {
        let events = vec![
            ev(
                1,
                None,
                0,
                EventKind::UserPrompt {
                    text: "fix it".into(),
                },
            ),
            ev(
                2,
                None,
                10,
                EventKind::ToolCall {
                    call_id: "c1".into(),
                    name: "Bash".into(),
                    input: "{}".into(),
                    summary: "ls".into(),
                },
            ),
            ev(
                3,
                None,
                260,
                EventKind::ToolResult {
                    call_id: "c1".into(),
                    output: "ok".into(),
                    is_error: false,
                    exit_code: None,
                    spawned_agent: None,
                },
            ),
            ev(
                4,
                None,
                300,
                EventKind::ToolCall {
                    call_id: "c2".into(),
                    name: "Agent".into(),
                    input: "{}".into(),
                    summary: "explore".into(),
                },
            ),
            ev(
                6,
                None,
                900,
                EventKind::ToolResult {
                    call_id: "c2".into(),
                    output: "done".into(),
                    is_error: false,
                    exit_code: None,
                    spawned_agent: Some("a1".into()),
                },
            ),
            ev(
                7,
                None,
                950,
                EventKind::AssistantText {
                    text: "Done.".into(),
                },
            ),
            ev(
                5,
                Some("a1"),
                400,
                EventKind::UserPrompt {
                    text: "explore".into(),
                },
            ),
            ev(
                8,
                Some("a1"),
                500,
                EventKind::ToolCall {
                    call_id: "c3".into(),
                    name: "Read".into(),
                    input: "{}".into(),
                    summary: "a.rs".into(),
                },
            ),
        ];
        let rows = build(&events, &[], &|s| s.to_string());
        let shape: Vec<(u32, u32, RowKind)> =
            rows.iter().map(|r| (r.seq, r.depth, r.kind)).collect();
        assert_eq!(
            shape,
            vec![
                (1, 0, RowKind::Prompt),
                (2, 0, RowKind::Tool),
                (4, 0, RowKind::Agent),
                (5, 1, RowKind::Prompt),
                (8, 1, RowKind::Tool),
                (7, 0, RowKind::Assistant),
            ]
        );
        assert_eq!(rows[1].duration_ms, Some(250));
        assert_eq!(rows[4].status, RowStatus::Pending);
    }

    #[test]
    fn titles_come_from_the_first_sentence() {
        assert_eq!(
            title_from_prompt(
                "TestCompactionKeepsLatest fails about one run in ten. Find the race."
            ),
            "TestCompactionKeepsLatest fails about one run in ten"
        );
        assert_eq!(
            title_from_prompt("\n  Add a Len method\nand test it"),
            "Add a Len method"
        );
        assert_eq!(
            title_from_prompt(
                "Add an optional TTL to Put so that expired keys read as missing and compaction drops them"
            ),
            "Add an optional TTL to Put so that expired keys read as…"
        );
        assert_eq!(title_from_prompt("Bump v1.2.3 now"), "Bump v1.2.3 now");
        assert_eq!(title_from_prompt("   "), "Untitled session");
    }

    #[test]
    fn mcp_names_are_shortened() {
        assert_eq!(
            tool_label("mcp__github__create_issue"),
            "github.create_issue"
        );
        assert_eq!(tool_label("Bash"), "Bash");
    }
}

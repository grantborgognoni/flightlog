//! Markdown export of one session.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::error::Result;
use crate::index::{Index, RowKind, SessionSummary, TimelineRow};
use crate::model::{EventKind, SourceKind};
use crate::redact::{maybe_redact, truncate_clear_of_secrets};
use crate::testrun::TestStatus;
use crate::timeline::{self, StoredEvent};

/// Longest tool output written into an export, in characters.
const MAX_OUTPUT_CHARS: usize = 4000;

fn fmt_time(ms: Option<i64>) -> String {
    ms.and_then(chrono::DateTime::from_timestamp_millis)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| "unknown".into())
}

pub fn fmt_duration(ms: i64) -> String {
    let s = ms / 1000;
    match s {
        _ if ms < 1000 => format!("{ms} ms"),
        0..60 => format!("{:.1} s", ms as f64 / 1000.0),
        60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, (s % 3600) / 60),
    }
}

/// A fence longer than any backtick run in `text`.
fn fence(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat(longest.max(2) + 1)
}

fn quote(text: &str, depth: u32) -> String {
    let prefix = "> ".repeat(depth as usize);
    text.lines()
        .map(|l| format!("{prefix}{l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Renders a session as Markdown. Secrets are masked unless `reveal` is set.
pub fn render_markdown(
    s: &SessionSummary,
    events: &[StoredEvent],
    rows: &[TimelineRow],
    reveal: bool,
) -> String {
    let by_seq: HashMap<u32, &StoredEvent> = events.iter().map(|e| (e.seq, e)).collect();
    let results: HashMap<&str, &StoredEvent> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::ToolResult { call_id, .. } => Some((call_id.as_str(), e)),
            _ => None,
        })
        .collect();
    let r = |t: &str| maybe_redact(t, reveal);

    let mut md = String::new();
    let _ = writeln!(md, "# {}\n", r(&s.title));
    let source = match s.source {
        SourceKind::ClaudeCode => "Claude Code",
        SourceKind::Codex => "Codex CLI",
    };
    let duration = match (s.started_at, s.ended_at) {
        (Some(a), Some(b)) => fmt_duration(b - a),
        _ => "unknown".into(),
    };
    let rows_table = [
        ("Project", s.project.clone()),
        (
            "Agent",
            format!("{source} {}", s.format_version.as_deref().unwrap_or("")),
        ),
        ("Model", s.model.clone().unwrap_or_else(|| "unknown".into())),
        ("Started", fmt_time(s.started_at)),
        ("Duration", duration),
        (
            "Tokens",
            format!(
                "{} input, {} output, {} cache read, {} cache write",
                s.input_tokens, s.output_tokens, s.cache_read_tokens, s.cache_write_tokens
            ),
        ),
        ("Estimated cost", format!("${:.2}", s.cost_usd)),
        ("Outcome", s.outcome.as_str().to_string()),
    ];
    md.push_str("| | |\n|---|---|\n");
    for (k, v) in rows_table {
        let _ = writeln!(md, "| {k} | {} |", v.replace('|', "\\|"));
    }
    md.push_str("\n## Timeline\n\n");

    for row in rows {
        let Some(ev) = by_seq.get(&row.seq) else {
            continue;
        };
        let d = row.depth;
        let block = match &ev.kind {
            EventKind::UserPrompt { text } | EventKind::AssistantText { text } => {
                format!("**{}**\n\n{}", row.label, r(text))
            }
            EventKind::Thinking { text } => format!("*{}*\n\n{}", row.label, r(text)),
            EventKind::Notice { text, .. } => format!("**{}**: {}", row.label, r(text)),
            EventKind::ToolCall {
                call_id, summary, ..
            } => {
                let mut b = format!("**{}** `{}`", row.label, r(summary).replace('`', "'"));
                let mut status = Vec::new();
                if let Some(ms) = row.duration_ms {
                    status.push(fmt_duration(ms));
                }
                if row.kind == RowKind::Agent {
                    status.push("subagent".into());
                }
                if row.diff_added + row.diff_removed > 0 {
                    status.push(format!("+{} −{}", row.diff_added, row.diff_removed));
                }
                if let Some(t) = row.test {
                    status.push(format!(
                        "tests {}",
                        if t == TestStatus::Pass {
                            "passed"
                        } else {
                            "failed"
                        }
                    ));
                }
                if !status.is_empty() {
                    let _ = write!(b, " ({})", status.join(", "));
                }
                if let Some(EventKind::ToolResult {
                    output, is_error, ..
                }) = results.get(call_id.as_str()).map(|e| &e.kind)
                    && !output.trim().is_empty()
                {
                    let out = r(truncate_clear_of_secrets(output, MAX_OUTPUT_CHARS));
                    let f = fence(&out);
                    let label = if *is_error { "Error output" } else { "Output" };
                    let _ = write!(
                        b,
                        "\n\n<details><summary>{label}</summary>\n\n{f}text\n{out}\n{f}\n\n</details>"
                    );
                }
                b
            }
            _ => continue,
        };
        md.push_str(&quote(&block, d));
        md.push_str("\n\n");
    }
    md
}

/// Loads a session from the index and renders it.
pub async fn export_markdown(index: &Index, id: &str, reveal: bool) -> Result<String> {
    let summary = index.session(id, reveal).await?;
    let events = index.events(id).await?;
    let agents = index.agents(id).await?;
    let rows = timeline::build(&events, &agents, &|t: &str| t.to_string());
    Ok(render_markdown(&summary, &events, &rows, reveal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(fmt_duration(450), "450 ms");
        assert_eq!(fmt_duration(2500), "2.5 s");
        assert_eq!(fmt_duration(754_000), "12m 34s");
        assert_eq!(fmt_duration(7_380_000), "2h 03m");
    }

    #[test]
    fn fences_outgrow_backticks_in_content() {
        assert_eq!(fence("plain"), "```");
        assert_eq!(fence("has ``` inside"), "````");
    }
}

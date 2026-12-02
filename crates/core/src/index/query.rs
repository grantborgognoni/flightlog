//! Read queries over the index.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use super::Index;
use super::types::*;
use crate::cost::PriceTable;
use crate::error::{Error, Result};
use crate::incremental::ParserState;
use crate::model::{EventKind, Hunk, SourceKind};
use crate::redact::{find_secrets, mask, maybe_redact};
use crate::source::{ParseStats, is_shell_tool, sat_u32, shell_command};
use crate::testrun::TestStatus;
use crate::timeline::{self, AgentLink, StoredEvent};

const SESSION_COLUMNS: &str = "id, source, project, cwd, title, first_prompt, git_branch, format_version, started_at, ended_at,
    model, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, unpriced_tokens, event_count,
    prompt_count, tool_calls, error_count, files_touched, test_pass, test_fail, subagents, outcome, outcome_detail";

/// The columns [`stored_from_row`] reads.
const EVENT_COLUMNS: &str = "seq, agent_id, ts, body, test_status";

/// The session's title, or one made from its first prompt. Masking runs on
/// the whole text before the prompt is shortened into a title.
fn session_title(r: &SqliteRow, reveal: bool) -> Result<String> {
    let title: Option<String> = r.try_get("title")?;
    let first_prompt: Option<String> = r.try_get("first_prompt")?;
    Ok(match (title, first_prompt) {
        (Some(t), _) => maybe_redact(&t, reveal),
        (None, Some(p)) => timeline::title_from_prompt(&maybe_redact(&p, reveal)),
        (None, None) => "Untitled session".into(),
    })
}

fn session_from_row(r: &SqliteRow, reveal: bool) -> Result<SessionSummary> {
    let source: String = r.try_get("source")?;
    let title = session_title(r, reveal)?;
    Ok(SessionSummary {
        id: r.try_get("id")?,
        source: SourceKind::parse(&source).unwrap_or(SourceKind::ClaudeCode),
        project: maybe_redact(&r.try_get::<String, _>("project")?, reveal),
        cwd: r
            .try_get::<Option<String>, _>("cwd")?
            .map(|c| maybe_redact(&c, reveal)),
        title,
        git_branch: r
            .try_get::<Option<String>, _>("git_branch")?
            .map(|b| maybe_redact(&b, reveal)),
        format_version: r.try_get("format_version")?,
        started_at: r.try_get("started_at")?,
        ended_at: r.try_get("ended_at")?,
        model: r.try_get("model")?,
        input_tokens: r.try_get("input_tokens")?,
        output_tokens: r.try_get("output_tokens")?,
        cache_read_tokens: r.try_get("cache_read_tokens")?,
        cache_write_tokens: r.try_get("cache_write_tokens")?,
        cost_usd: r.try_get("cost_usd")?,
        unpriced_tokens: r.try_get("unpriced_tokens")?,
        event_count: r.try_get("event_count")?,
        prompt_count: r.try_get("prompt_count")?,
        tool_calls: r.try_get("tool_calls")?,
        error_count: r.try_get("error_count")?,
        files_touched: r.try_get("files_touched")?,
        test_pass: r.try_get("test_pass")?,
        test_fail: r.try_get("test_fail")?,
        subagents: r.try_get("subagents")?,
        outcome: Outcome::parse(&r.try_get::<String, _>("outcome")?),
        outcome_detail: r
            .try_get::<Option<String>, _>("outcome_detail")?
            .map(|d| maybe_redact(&d, reveal)),
    })
}

fn stored_from_row(r: &SqliteRow) -> Result<StoredEvent> {
    let body: String = r.try_get("body")?;
    let test: Option<String> = r.try_get("test_status")?;
    Ok(StoredEvent {
        seq: u32::try_from(r.try_get::<i64, _>("seq")?).unwrap_or(0),
        agent_id: r.try_get("agent_id")?,
        ts: r.try_get("ts")?,
        kind: serde_json::from_str(&body)?,
        test: test.as_deref().and_then(TestStatus::parse),
    })
}

/// Removes the `cwd/` prefix from every path in `text` that starts with it.
fn strip_cwd(text: &str, cwd: Option<&str>) -> String {
    match cwd {
        Some(c) => text.replace(&format!("{}/", c.trim_end_matches('/')), ""),
        None => text.to_string(),
    }
}

/// Shows `path` relative to `cwd` when it is inside it.
fn display_path(path: &str, cwd: Option<&str>) -> String {
    cwd.and_then(|c| Path::new(path).strip_prefix(c).ok())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// The lines of a hunk as one text, for finding secrets that span lines.
fn hunk_text(h: &Hunk) -> String {
    h.lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Masks each hunk as a whole, then splits it back into its lines. Masking
/// keeps the line count, and every line keeps its kind.
fn redact_hunks(hunks: &mut [Hunk], reveal: bool) {
    if reveal {
        return;
    }
    for h in hunks {
        let masked = maybe_redact(&hunk_text(h), false);
        for (l, text) in h.lines.iter_mut().zip(masked.split('\n')) {
            l.text = text.to_string();
        }
    }
}

impl FileEditView {
    /// The view of a stored file edit, masked unless `reveal`. `None` for
    /// any other kind of event.
    fn from_event(
        ev: StoredEvent,
        call_seq: Option<u32>,
        cwd: Option<&str>,
        reveal: bool,
    ) -> Option<Self> {
        let EventKind::FileEdit {
            path,
            op,
            mut hunks,
            ..
        } = ev.kind
        else {
            return None;
        };
        let added = sat_u32(hunks.iter().map(Hunk::added).sum());
        let removed = sat_u32(hunks.iter().map(Hunk::removed).sum());
        redact_hunks(&mut hunks, reveal);
        Some(FileEditView {
            seq: ev.seq,
            call_seq,
            ts: ev.ts,
            agent_id: ev.agent_id,
            path: maybe_redact(&display_path(&path, cwd), reveal),
            op,
            hunks,
            added,
            removed,
        })
    }
}

/// Start of a highlighted term in [`Index::search`] snippets.
pub const MARK_OPEN: char = '\u{E000}';
/// End of a highlighted term in [`Index::search`] snippets.
pub const MARK_CLOSE: char = '\u{E001}';
/// Characters of context kept before the first highlighted term.
const SNIPPET_LEAD: usize = 40;
/// Longest snippet, in characters of source text.
const SNIPPET_CHARS: usize = 160;

/// Byte offset `n` characters before `at`, or 0.
fn chars_back(text: &str, at: usize, n: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .nth(n.saturating_sub(1))
        .map_or(0, |(i, _)| i)
}

/// Byte offset `n` characters after `at`, or the end.
fn chars_forward(text: &str, at: usize, n: usize) -> usize {
    text[at..]
        .char_indices()
        .nth(n)
        .map_or(text.len(), |(i, _)| at + i)
}

/// Pushes `text[range]`, wrapping the parts of `marks` inside it in markers.
fn push_marked(out: &mut String, text: &str, range: Range<usize>, marks: &[Range<usize>]) {
    let mut at = range.start;
    for m in marks {
        let (start, end) = (m.start.max(range.start), m.end.min(range.end));
        if start >= end {
            continue;
        }
        out.push_str(&text[at..start]);
        out.push(MARK_OPEN);
        out.push_str(&text[start..end]);
        out.push(MARK_CLOSE);
        at = end;
    }
    out.push_str(&text[at..range.end]);
}

/// A short excerpt around the first highlighted term of `highlighted`, the
/// full text of an event with matched terms wrapped in markers. Secrets are
/// found in the full text. An excerpt that starts or ends inside one still
/// masks it. A mask that covers a matched term is highlighted.
fn search_snippet(highlighted: &str, reveal: bool) -> String {
    let mut text = String::with_capacity(highlighted.len());
    let mut marks = Vec::new();
    let mut open = None;
    for c in highlighted.chars() {
        match c {
            MARK_OPEN => open = Some(text.len()),
            MARK_CLOSE => {
                if let Some(start) = open.take() {
                    marks.push(start..text.len());
                }
            }
            _ => text.push(c),
        }
    }
    let secrets = if reveal {
        Vec::new()
    } else {
        find_secrets(&text)
    };

    let focus = marks.first().map_or(0, |m| m.start);
    // Start at a word: back to the previous space when it is near, else
    // forward to the next one.
    let mut start = chars_back(&text, focus, SNIPPET_LEAD);
    if start > 0 {
        let reach = chars_back(&text, start, SNIPPET_LEAD);
        start = match text[reach..start].rfind(char::is_whitespace) {
            Some(space) => reach + space + 1,
            None if reach == 0 => 0,
            None => text[start..focus]
                .find(char::is_whitespace)
                .map_or(start, |space| start + space + 1),
        };
    }
    let mut end = chars_forward(&text, start, SNIPPET_CHARS);
    if end < text.len()
        && let Some(space) = text[focus..end].rfind(char::is_whitespace)
    {
        end = focus + space;
    }
    for f in &secrets {
        if f.range.start < start && start < f.range.end {
            start = f.range.start;
        }
        if f.range.start < end && end < f.range.end {
            end = f.range.end;
        }
    }

    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut at = start;
    for f in secrets
        .iter()
        .filter(|f| f.range.start >= start && f.range.end <= end)
    {
        push_marked(&mut out, &text, at..f.range.start, &marks);
        let hit = marks
            .iter()
            .any(|m| m.start < f.range.end && f.range.start < m.end);
        if hit {
            out.push(MARK_OPEN);
        }
        out.push_str(&mask(&text[f.range.clone()], f.kind));
        if hit {
            out.push(MARK_CLOSE);
        }
        at = f.range.end;
    }
    push_marked(&mut out, &text, at..end, &marks);
    if end < text.len() {
        out.push('…');
    }
    out.replace(['\n', '\r'], " ")
}

/// The distinct terms that `highlighted` wraps in markers.
fn marked_terms(highlighted: &str) -> Vec<String> {
    let mut terms: Vec<String> = highlighted
        .split(MARK_OPEN)
        .skip(1)
        .filter_map(|part| part.split_once(MARK_CLOSE).map(|(term, _)| term))
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    terms.sort_unstable();
    terms.dedup();
    terms
}

/// Wraps each occurrence of `terms` in `text` in markers, ignoring ASCII case.
fn mark_terms(text: &str, terms: &[String]) -> String {
    let lower = text.to_ascii_lowercase();
    let mut spans: Vec<Range<usize>> = Vec::new();
    for t in terms {
        // Search matches whole words or their starts. Marks do too.
        spans.extend(
            lower
                .match_indices(t.as_str())
                .filter(|(i, _)| !lower[..*i].ends_with(|c: char| c.is_alphanumeric()))
                .map(|(i, m)| i..i + m.len()),
        );
    }
    spans.sort_by_key(|r| r.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for r in spans {
        if r.start < at {
            continue;
        }
        out.push_str(&text[at..r.start]);
        out.push(MARK_OPEN);
        out.push_str(&text[r.clone()]);
        out.push(MARK_CLOSE);
        at = r.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Shortest last word matched as a prefix, after other words.
const MIN_PREFIX_CHARS: usize = 2;
/// Shortest word matched as a prefix when it is the whole query.
const MIN_LONE_PREFIX_CHARS: usize = 3;

/// Turns free text into an FTS5 query: every word must match, and the last
/// word matches as a prefix once it is long enough. A shorter one matches
/// whole words only, since its prefix would match most of the index.
/// Quoting each word keeps FTS syntax out of reach, and a typed `*` is
/// dropped, so it can't make a short word a prefix.
fn fts_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.replace(['"', '*'], ""))
        .filter(|w| !w.is_empty())
        .collect();
    let (last, rest) = words.split_last()?;
    let mut q: Vec<String> = rest.iter().map(|w| format!("\"{w}\"")).collect();
    let min = if rest.is_empty() {
        MIN_LONE_PREFIX_CHARS
    } else {
        MIN_PREFIX_CHARS
    };
    // The prefix applies to the last token FTS sees in the word.
    let token = last
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    let star = if token.chars().count() >= min {
        "*"
    } else {
        ""
    };
    q.push(format!("\"{last}\"{star}"));
    Some(q.join(" "))
}

impl Index {
    pub async fn list_sessions(
        &self,
        f: &SessionFilter,
        reveal: bool,
    ) -> Result<Vec<SessionSummary>> {
        let mut sql = format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE event_count > 0");
        let mut binds: Vec<String> = Vec::new();
        if let Some(t) = f.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            sql.push_str(
                " AND (title LIKE ? OR first_prompt LIKE ? OR project LIKE ? OR model LIKE ?)",
            );
            let like = format!("%{t}%");
            binds.extend([like.clone(), like.clone(), like.clone(), like]);
        }
        if let Some(p) = &f.project {
            sql.push_str(" AND project = ?");
            binds.push(p.clone());
        }
        if let Some(s) = f.source {
            sql.push_str(" AND source = ?");
            binds.push(s.as_str().to_string());
        }
        if let Some(o) = f.outcome {
            sql.push_str(" AND outcome = ?");
            binds.push(o.as_str().to_string());
        }
        if let Some(m) = &f.model {
            sql.push_str(" AND EXISTS (SELECT 1 FROM usage u WHERE u.session_id = sessions.id AND u.model = ?)");
            binds.push(m.clone());
        }
        if let Some(since) = f.since {
            sql.push_str(" AND ended_at >= ?");
            binds.push(since.to_string());
        }
        if let Some(until) = f.until {
            sql.push_str(" AND started_at < ?");
            binds.push(until.to_string());
        }
        if let Some(d) = &f.day {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM usage u WHERE u.session_id = sessions.id
                   AND date(u.ts / 1000, 'unixepoch', 'localtime') = ?)",
            );
            binds.push(d.clone());
        }
        let order = f.sort.unwrap_or(SessionSort::Started).sql();
        let dir = if f.descending.unwrap_or(true) {
            "DESC"
        } else {
            "ASC"
        };
        sql.push_str(&format!(
            " ORDER BY {order} {dir}, started_at DESC, id LIMIT ?"
        ));
        // The SQL is built only from constant fragments; values are bound.
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for b in &binds {
            q = q.bind(b);
        }
        let rows = q
            .bind(i64::from(f.limit.unwrap_or(2000)))
            .fetch_all(self.pool())
            .await?;
        rows.iter().map(|r| session_from_row(r, reveal)).collect()
    }

    /// Counts per project, agent, outcome and model, over all sessions.
    pub async fn facets(&self) -> Result<SessionFacets> {
        async fn counts(index: &Index, sql: &'static str) -> Result<Vec<(String, i64)>> {
            let rows = sqlx::query(sql).fetch_all(index.pool()).await?;
            rows.iter()
                .map(|r| Ok((r.try_get(0)?, r.try_get(1)?)))
                .collect()
        }
        let sources = counts(self, "SELECT source, COUNT(*) FROM sessions WHERE event_count > 0 GROUP BY 1 ORDER BY 2 DESC, 1").await?;
        let outcomes = counts(self, "SELECT outcome, COUNT(*) FROM sessions WHERE event_count > 0 GROUP BY 1 ORDER BY 2 DESC, 1").await?;
        Ok(SessionFacets {
            projects: counts(self, "SELECT project, COUNT(*) FROM sessions WHERE event_count > 0 GROUP BY 1 ORDER BY 2 DESC, 1").await?,
            sources: sources
                .into_iter()
                .filter_map(|(s, n)| Some((SourceKind::parse(&s)?, n)))
                .collect(),
            outcomes: outcomes
                .into_iter()
                .map(|(o, n)| (Outcome::parse(&o), n))
                .collect(),
            models: counts(
                self,
                "SELECT model, COUNT(DISTINCT session_id) FROM usage GROUP BY 1 ORDER BY 2 DESC, 1",
            )
            .await?,
        })
    }

    pub async fn session(&self, id: &str, reveal: bool) -> Result<SessionSummary> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {SESSION_COLUMNS} FROM sessions WHERE id = ?"
        )))
        .bind(id)
        .fetch_optional(self.pool())
        .await?
        .ok_or_else(|| Error::SessionNotFound(id.to_string()))?;
        session_from_row(&row, reveal)
    }

    /// Ids of sessions whose id, or whose id after the `source:` part, starts
    /// with `prefix`, oldest first.
    pub async fn session_ids_with_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM sessions WHERE event_count > 0
               AND (substr(id, 1, length(?1)) = ?1
                 OR substr(id, instr(id, ':') + 1, length(?1)) = ?1)
             ORDER BY started_at, id",
        )
        .bind(prefix)
        .fetch_all(self.pool())
        .await?)
    }

    /// Every stored event of a session, in order.
    pub async fn events(&self, id: &str) -> Result<Vec<StoredEvent>> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {EVENT_COLUMNS} FROM events WHERE session_id = ? ORDER BY seq"
        )))
        .bind(id)
        .fetch_all(self.pool())
        .await?;
        rows.iter().map(stored_from_row).collect()
    }

    pub async fn agents(&self, id: &str) -> Result<Vec<AgentLink>> {
        let rows = sqlx::query(
            "SELECT agent_id, agent_parent_call, agent_description FROM log_files
             WHERE session_id = ? AND agent_id IS NOT NULL AND deleted_size IS NULL",
        )
        .bind(id)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|r| {
                Ok(AgentLink {
                    agent_id: r.try_get("agent_id")?,
                    parent_call: r.try_get("agent_parent_call")?,
                    description: r.try_get("agent_description")?,
                })
            })
            .collect()
    }

    pub async fn timeline(&self, id: &str, reveal: bool) -> Result<Vec<TimelineRow>> {
        let events = self.events(id).await?;
        let agents = self.agents(id).await?;
        let shorten = self.shortener(id, reveal).await?;
        Ok(timeline::build(&events, &agents, &shorten))
    }

    /// Rows added or changed since `after_seq`, for live updates. Reads only
    /// the new events and the calls they complete, not the whole session.
    pub async fn timeline_since(
        &self,
        id: &str,
        after_seq: u32,
        reveal: bool,
    ) -> Result<TimelineDelta> {
        let new_rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {EVENT_COLUMNS} FROM events WHERE session_id = ? AND seq > ? ORDER BY seq"
        )))
        .bind(id)
        .bind(i64::from(after_seq))
        .fetch_all(self.pool())
        .await?;
        let mut events: Vec<StoredEvent> = new_rows
            .iter()
            .map(stored_from_row)
            .collect::<Result<_>>()?;
        let last_seq = events.last().map_or(after_seq, |e| e.seq);
        if events.is_empty() {
            return Ok(TimelineDelta {
                added: Vec::new(),
                changed: Vec::new(),
                last_seq,
            });
        }

        // Context: the calls that new results complete, and the agent calls
        // that new subagent events nest under, each with its own result.
        let agents = self.agents(id).await?;
        let mut call_ids = BTreeSet::new();
        let mut new_agents = BTreeSet::new();
        for e in &events {
            if let EventKind::ToolResult { call_id, .. } = &e.kind {
                call_ids.insert(call_id.clone());
            }
            if let Some(a) = &e.agent_id {
                new_agents.insert(a.clone());
            }
        }
        for a in &agents {
            if new_agents.contains(&a.agent_id)
                && let Some(call) = &a.parent_call
            {
                call_ids.insert(call.clone());
            }
        }
        for call in &call_ids {
            let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {EVENT_COLUMNS} FROM events
                 WHERE session_id = ? AND call_id = ? AND seq <= ? ORDER BY seq"
            )))
            .bind(id)
            .bind(call)
            .bind(i64::from(after_seq))
            .fetch_all(self.pool())
            .await?;
            for r in rows {
                events.push(stored_from_row(&r)?);
            }
        }
        events.sort_by_key(|e| e.seq);
        events.dedup_by_key(|e| e.seq);

        let shorten = self.shortener(id, reveal).await?;
        let rows = timeline::build(&events, &agents, &shorten);
        let (added, changed): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.seq > after_seq);
        Ok(TimelineDelta {
            added,
            changed,
            last_seq,
        })
    }

    /// Redacts, and shows paths inside the project relative to it.
    async fn shortener(&self, id: &str, reveal: bool) -> Result<impl Fn(&str) -> String + use<>> {
        let cwd = self.session(id, true).await?.cwd;
        Ok(move |s: &str| maybe_redact(&strip_cwd(s, cwd.as_deref()), reveal))
    }

    pub async fn event_detail(&self, id: &str, seq: u32, reveal: bool) -> Result<EventDetail> {
        let session = self.session(id, true).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {EVENT_COLUMNS} FROM events WHERE session_id = ? AND seq = ?"
        )))
        .bind(id)
        .bind(i64::from(seq))
        .fetch_optional(self.pool())
        .await?
        .ok_or_else(|| Error::SessionNotFound(format!("{id}#{seq}")))?;
        let ev = stored_from_row(&row)?;
        let look = timeline::look(&ev.kind, ev.agent_id.is_some()).unwrap_or(timeline::Look {
            kind: RowKind::Notice,
            label: ev.kind.name().to_string(),
            status: RowStatus::None,
        });
        let mut detail = EventDetail {
            seq,
            kind: look.kind,
            label: look.label,
            ts: ev.ts,
            duration_ms: None,
            body: String::new(),
            is_command: false,
            output: None,
            is_error: false,
            exit_code: None,
            test: None,
            notice_level: None,
            edits: Vec::new(),
            redacted: false,
        };
        let mut raw_texts: Vec<String> = Vec::new();
        match ev.kind {
            EventKind::UserPrompt { text }
            | EventKind::AssistantText { text }
            | EventKind::Thinking { text } => detail.body = text,
            EventKind::Notice { level, text } => {
                detail.notice_level = Some(level);
                detail.body = text;
            }
            EventKind::ToolCall {
                call_id,
                name,
                input,
                ..
            } => {
                let parsed: Option<serde_json::Value> = serde_json::from_str(&input).ok();
                let command = parsed
                    .as_ref()
                    .filter(|_| is_shell_tool(&name))
                    .and_then(shell_command);
                detail.is_command = command.is_some();
                detail.body = match command {
                    Some(cmd) => cmd,
                    None => parsed
                        .and_then(|v| serde_json::to_string_pretty(&v).ok())
                        .unwrap_or(input),
                };
                let related = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT {EVENT_COLUMNS} FROM events
                     WHERE session_id = ? AND call_id = ? AND kind IN ('tool_result', 'file_edit') ORDER BY seq"
                )))
                .bind(id)
                .bind(&call_id)
                .fetch_all(self.pool())
                .await?;
                for r in related {
                    let rel = stored_from_row(&r)?;
                    match rel.kind {
                        EventKind::ToolResult {
                            output,
                            is_error,
                            exit_code,
                            ..
                        } => {
                            detail.duration_ms = match (ev.ts, rel.ts) {
                                (Some(a), Some(b)) if b >= a => Some(b - a),
                                _ => None,
                            };
                            detail.is_error = is_error;
                            detail.exit_code = exit_code;
                            detail.test = rel.test;
                            raw_texts.push(output.clone());
                            detail.output = Some(maybe_redact(&output, reveal));
                        }
                        EventKind::FileEdit { ref hunks, .. } => {
                            raw_texts.extend(hunks.iter().map(hunk_text));
                            detail.edits.extend(FileEditView::from_event(
                                rel,
                                Some(seq),
                                session.cwd.as_deref(),
                                reveal,
                            ));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        raw_texts.push(detail.body.clone());
        detail.redacted = raw_texts.iter().any(|t| !find_secrets(t).is_empty());
        detail.body = maybe_redact(&detail.body, reveal);
        Ok(detail)
    }

    /// Every file edit in the session, in the order it happened.
    pub async fn edits(&self, id: &str, reveal: bool) -> Result<Vec<FileEditView>> {
        let session = self.session(id, true).await?;
        let rows = sqlx::query(
            "SELECT e.seq, e.agent_id, e.ts, e.body, e.test_status,
               (SELECT c.seq FROM events c WHERE c.session_id = e.session_id AND c.call_id = e.call_id
                 AND c.kind = 'tool_call') AS call_seq
             FROM events e WHERE e.session_id = ? AND e.kind = 'file_edit'
             ORDER BY COALESCE(e.ts, 0), e.seq",
        )
        .bind(id)
        .fetch_all(self.pool())
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let ev = stored_from_row(&r)?;
            let call_seq: Option<i64> = r.try_get("call_seq")?;
            let call_seq = call_seq.and_then(|c| u32::try_from(c).ok());
            out.extend(FileEditView::from_event(
                ev,
                call_seq,
                session.cwd.as_deref(),
                reveal,
            ));
        }
        Ok(out)
    }

    /// Full-text search across every session. Returns the best match in each
    /// session, best first, with the number of other matches in it. At most
    /// `limit` sessions are returned.
    pub async fn search(&self, text: &str, limit: u32, reveal: bool) -> Result<Vec<SearchHit>> {
        Ok(self.search_results(text, limit, reveal).await?.hits)
    }

    /// Like [`Index::search`], and also counts every session that matches.
    pub async fn search_results(
        &self,
        text: &str,
        limit: u32,
        reveal: bool,
    ) -> Result<SearchResults> {
        let Some(q) = fts_query(text) else {
            return Ok(SearchResults::default());
        };
        // Every match is ranked, read from the narrow `events_hit` index.
        // Each session keeps its best match and its count, then the kept
        // events and their sessions are read.
        let rows = sqlx::query(
            "WITH hits AS (
               SELECT e.id, e.session_id, e.ts, events_fts.rank AS score
               FROM events_fts JOIN events e INDEXED BY events_hit ON e.id = events_fts.rowid
               WHERE events_fts MATCH ?
             ), ranked AS (
               SELECT id, score, ts,
                 ROW_NUMBER() OVER (PARTITION BY session_id ORDER BY score, ts DESC) AS rn,
                 COUNT(*) OVER (PARTITION BY session_id) AS n
               FROM hits
             ), top AS (
               SELECT id, score, ts, n, COUNT(*) OVER () AS sessions
               FROM ranked WHERE rn = 1 ORDER BY score, ts DESC LIMIT ?
             )
             SELECT t.id, t.n, t.sessions, e.session_id, e.seq, e.agent_id, e.ts, e.body,
               e.summary, s.project, s.cwd, s.title, s.first_prompt
             FROM top t JOIN events e ON e.id = t.id JOIN sessions s ON s.id = e.session_id
             ORDER BY t.score, t.ts DESC",
        )
        .bind(&q)
        .bind(i64::from(limit))
        .fetch_all(self.pool())
        .await?;
        let Some(first) = rows.first() else {
            return Ok(SearchResults::default());
        };
        let sessions = u32::try_from(first.try_get::<i64, _>("sessions")?).unwrap_or(u32::MAX);
        // One pass over the matches highlights the kept rows. The unary `+`
        // keeps FTS5 from running the query again for each rowid.
        let ids: Vec<i64> = rows
            .iter()
            .map(|r| r.try_get("id"))
            .collect::<std::result::Result<_, _>>()?;
        let marked: HashMap<i64, String> = sqlx::query_as(
            "SELECT rowid, highlight(events_fts, 0, char(57344), char(57345))
             FROM events_fts
             WHERE events_fts MATCH ? AND +rowid IN (SELECT value FROM json_each(?))",
        )
        .bind(&q)
        .bind(serde_json::to_string(&ids)?)
        .fetch_all(self.pool())
        .await?
        .into_iter()
        .collect();
        rows.iter()
            .map(|r| {
                let id: i64 = r.try_get("id")?;
                let event: EventKind = serde_json::from_str(&r.try_get::<String, _>("body")?)?;
                let agent_id: Option<String> = r.try_get("agent_id")?;
                let look = timeline::look(&event, agent_id.is_some()).unwrap_or(timeline::Look {
                    kind: RowKind::Notice,
                    label: event.name().to_string(),
                    status: RowStatus::None,
                });
                let highlighted = marked.get(&id).map_or("", String::as_str);
                // A tool call is indexed as its name and raw input. Its
                // summary reads better, when the match is in it.
                let summary: Option<String> = r.try_get("summary")?;
                let marked_summary = match (&event, summary) {
                    (EventKind::ToolCall { .. }, Some(summary)) => {
                        Some(mark_terms(&summary, &marked_terms(highlighted)))
                            .filter(|m| m.contains(MARK_OPEN))
                    }
                    _ => None,
                };
                let snippet =
                    search_snippet(marked_summary.as_deref().unwrap_or(highlighted), reveal);
                let cwd: Option<String> = r.try_get("cwd")?;
                let snippet = strip_cwd(&snippet, cwd.as_deref());
                Ok(SearchHit {
                    session_id: r.try_get("session_id")?,
                    seq: u32::try_from(r.try_get::<i64, _>("seq")?).unwrap_or(0),
                    kind: look.kind,
                    label: look.label,
                    status: look.status,
                    ts: r.try_get("ts")?,
                    project: maybe_redact(&r.try_get::<String, _>("project")?, reveal),
                    title: session_title(r, reveal)?,
                    snippet,
                    more: u32::try_from(r.try_get::<i64, _>("n")? - 1).unwrap_or(0),
                })
            })
            .collect::<Result<Vec<_>>>()
            .map(|hits| SearchResults { hits, sessions })
    }

    /// Tokens and estimated cost over time, by project and by model.
    /// `since` is the report's start in Unix milliseconds; `None` means all time.
    pub async fn usage_report(&self, since: Option<i64>) -> Result<UsageReport> {
        let prices = PriceTable::builtin();
        let since = since.unwrap_or(i64::MIN);
        let rows = sqlx::query(
            "SELECT date(u.ts / 1000, 'unixepoch', 'localtime') AS day, u.model, s.project, u.session_id,
               SUM(u.input) AS input, SUM(u.output) AS output,
               SUM(u.cache_read) AS cache_read, SUM(u.cache_write) AS cache_write,
               SUM(u.cache_write_1h) AS cache_write_1h
             FROM usage u JOIN sessions s ON s.id = u.session_id
             WHERE u.ts IS NOT NULL AND u.ts >= ?
             GROUP BY day, u.model, s.project, u.session_id",
        )
        .bind(since)
        .fetch_all(self.pool())
        .await?;

        #[derive(Default)]
        struct Acc {
            totals: TokenTotals,
            sessions: HashSet<String>,
        }
        let mut by_day: BTreeMap<String, BTreeMap<String, TokenTotals>> = BTreeMap::new();
        let mut by_project: HashMap<String, Acc> = HashMap::new();
        let mut by_model: HashMap<String, Acc> = HashMap::new();
        let mut unpriced: BTreeSet<String> = Default::default();
        let mut totals = TokenTotals::default();

        for r in rows {
            let day: String = r.try_get("day")?;
            let model: String = r.try_get("model")?;
            let project: String = r.try_get("project")?;
            let sid: String = r.try_get("session_id")?;
            let t = super::tokens_at(&r, 4)?;
            let cost = prices.cost(&model, t);
            if cost.is_none() {
                unpriced.insert(model.clone());
            }
            let row = TokenTotals {
                cost_usd: cost.unwrap_or(0.0),
                ..t.into()
            };
            totals.add(&row);
            by_day
                .entry(day)
                .or_default()
                .entry(model.clone())
                .or_default()
                .add(&row);
            let p = by_project.entry(project).or_default();
            p.totals.add(&row);
            p.sessions.insert(sid.clone());
            let m = by_model.entry(model).or_default();
            m.totals.add(&row);
            m.sessions.insert(sid);
        }

        let named = |map: HashMap<String, Acc>| {
            let mut v: Vec<NamedUsage> = map
                .into_iter()
                .map(|(name, a)| NamedUsage {
                    name,
                    sessions: a.sessions.len() as i64,
                    totals: a.totals,
                })
                .collect();
            v.sort_by(|a, b| {
                b.totals
                    .cost_usd
                    .total_cmp(&a.totals.cost_usd)
                    .then(a.name.cmp(&b.name))
            });
            v
        };
        let days = by_day
            .into_iter()
            .map(|(day, models)| {
                let mut t = TokenTotals::default();
                let mut by_model: Vec<NamedUsage> = models
                    .into_iter()
                    .map(|(name, totals)| {
                        t.add(&totals);
                        NamedUsage {
                            name,
                            totals,
                            sessions: 0,
                        }
                    })
                    .collect();
                by_model.sort_by(|a, b| a.name.cmp(&b.name));
                DayUsage {
                    day,
                    totals: t,
                    by_model,
                }
            })
            .collect();
        Ok(UsageReport {
            days,
            by_project: named(by_project),
            by_model: named(by_model),
            cache_hit_share: totals.cache_hit_share(),
            totals,
            prices_as_of: prices.as_of.clone(),
            unpriced_models: unpriced.into_iter().collect(),
        })
    }

    pub async fn stats(&self) -> Result<IndexStats> {
        let sessions: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE event_count > 0")
                .fetch_one(self.pool())
                .await?;
        let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
            .fetch_one(self.pool())
            .await?;
        let states: Vec<String> =
            sqlx::query_scalar("SELECT state FROM log_files WHERE deleted_size IS NULL")
                .fetch_all(self.pool())
                .await?;
        let mut merged = ParseStats::default();
        for s in &states {
            match serde_json::from_str::<ParserState>(s) {
                Ok(st) => merged.merge(&st.stats),
                // The next ingest reads that file again from the start.
                Err(e) => tracing::warn!(error = %e, "skipping an unreadable parser state"),
            }
        }
        let versions = sqlx::query(
            "SELECT source || ' ' || COALESCE(format_version, 'unknown') AS v, COUNT(*) AS n
             FROM sessions WHERE event_count > 0 GROUP BY v ORDER BY n DESC",
        )
        .fetch_all(self.pool())
        .await?;
        let mut unknown: Vec<(String, i64)> = merged
            .unknown
            .into_iter()
            .map(|(k, v)| (k, v as i64))
            .collect();
        unknown.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(IndexStats {
            sessions,
            files: states.len() as i64,
            events,
            lines: merged.lines as i64,
            ignored_lines: merged.ignored as i64,
            malformed_lines: merged.malformed as i64,
            unknown,
            format_versions: versions
                .iter()
                .map(|r| Ok((r.try_get("v")?, r.try_get("n")?)))
                .collect::<Result<_>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_quotes_words_and_prefixes_the_last() {
        assert_eq!(
            fts_query("flaky test").as_deref(),
            Some("\"flaky\" \"test\"*")
        );
        assert_eq!(fts_query("a\"b OR").as_deref(), Some("\"ab\" \"OR\"*"));
        assert_eq!(fts_query("   "), None);
    }

    #[test]
    fn a_short_last_word_matches_whole_words_only() {
        let q = |t| fts_query(t).unwrap();
        assert_eq!(q("t"), "\"t\"");
        assert_eq!(q("te"), "\"te\"");
        assert_eq!(q("tes"), "\"tes\"*");
        assert_eq!(q("cargo t"), "\"cargo\" \"t\"");
        assert_eq!(q("cargo te"), "\"cargo\" \"te\"*");
        assert_eq!(q("éé"), "\"éé\"");
    }

    #[test]
    fn a_typed_star_does_not_lower_the_prefix_minimum() {
        let q = |t| fts_query(t).unwrap();
        assert_eq!(q("te*"), "\"te\"");
        assert_eq!(q("t**"), "\"t\"");
        assert_eq!(q("te-"), "\"te-\"");
        assert_eq!(q("tes*"), "\"tes\"*");
        assert_eq!(q("cargo t*"), "\"cargo\" \"t\"");
    }

    #[test]
    fn matched_terms_are_marked_in_other_text() {
        let terms =
            marked_terms("Bash {\"command\":\"\u{E000}Cargo\u{E001} test\"} \u{E000}cargo\u{E001}");
        assert_eq!(terms, ["cargo"]);
        assert_eq!(
            mark_terms("cargo test && CARGO build", &terms),
            "\u{E000}cargo\u{E001} test && \u{E000}CARGO\u{E001} build"
        );
        assert_eq!(mark_terms("npm test", &terms), "npm test");
        assert_eq!(mark_terms("make", &["m".into()]), "\u{E000}m\u{E001}ake");
        assert_eq!(
            mark_terms("python -m", &["m".into()]),
            "python -\u{E000}m\u{E001}"
        );
        assert_eq!(mark_terms("time", &["m".into()]), "time");
    }

    #[test]
    fn paths_are_shown_relative_to_cwd() {
        assert_eq!(display_path("/w/p/src/a.rs", Some("/w/p")), "src/a.rs");
        assert_eq!(display_path("/etc/hosts", Some("/w/p")), "/etc/hosts");
    }
}

#[cfg(test)]
mod search_tests {

    use super::*;
    use crate::discover::{Roots, discover};

    /// Sessions whose prompts repeat words from a small vocabulary. Scores
    /// tie within and across sessions.
    async fn corpus() -> (tempfile::TempDir, Index) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("claude").join("-w-p");
        std::fs::create_dir_all(&project).unwrap();
        let words = ["error", "timeout", "cargo", "test", "build", "errors"];
        let mut ts = 1_700_000_000_000i64;
        for s in 0..40u64 {
            let mut text = String::new();
            for e in 0..(3 + s % 7) {
                let a = words[((s * 7 + e * 3) % 6) as usize];
                let b = words[((s + e) % 6) as usize];
                let c = words[((s * e) % 6) as usize];
                ts += 1000;
                let when = chrono::DateTime::from_timestamp_millis(ts).unwrap();
                let line = serde_json::json!({
                    "type": "user", "sessionId": format!("s{s}"), "cwd": "/w/p",
                    "uuid": format!("u{s}-{e}"), "timestamp": when.to_rfc3339(),
                    "message": {"role": "user", "content": format!("{a} {b} {c}")}
                });
                text.push_str(&format!("{line}\n"));
            }
            std::fs::write(project.join(format!("s{s}.jsonl")), text).unwrap();
        }
        let index = Index::in_memory().await.unwrap();
        index
            .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
            .await
            .unwrap();
        (dir, index)
    }

    /// The best match per session by score then newest, best sessions
    /// first, with the count of other matches, computed from every match.
    async fn reference(index: &Index, text: &str, limit: usize) -> Vec<(String, u32, u32)> {
        let q = fts_query(text).unwrap();
        let rows = sqlx::query(
            "SELECT e.session_id, e.seq, e.ts, bm25(events_fts) AS score
             FROM events_fts JOIN events e ON e.id = events_fts.rowid
             WHERE events_fts MATCH ?",
        )
        .bind(&q)
        .fetch_all(index.pool())
        .await
        .unwrap();
        let mut best: HashMap<String, (f64, i64, u32, u32)> = HashMap::new();
        for r in rows {
            let sid: String = r.get(0);
            let seq: i64 = r.get(1);
            let ts: i64 = r.get(2);
            let score: f64 = r.get(3);
            let e = best.entry(sid).or_insert((f64::MAX, i64::MIN, 0, 0));
            e.3 += 1;
            if score < e.0 || (score == e.0 && ts > e.1) {
                (e.0, e.1, e.2) = (score, ts, seq as u32);
            }
        }
        let mut v: Vec<_> = best.into_iter().collect();
        v.sort_by(|a, b| a.1.0.total_cmp(&b.1.0).then(b.1.1.cmp(&a.1.1)));
        v.into_iter()
            .take(limit)
            .map(|(sid, (_, _, seq, n))| (sid, seq, n - 1))
            .collect()
    }

    #[tokio::test]
    async fn search_keeps_the_best_match_per_session_in_rank_order() {
        let (_dir, index) = corpus().await;
        for (text, limit) in [
            ("error", 10),
            ("error", 100),
            ("cargo test", 5),
            ("timeout", 3),
            ("err", 40),
        ] {
            let got: Vec<(String, u32, u32)> = index
                .search(text, limit, false)
                .await
                .unwrap()
                .into_iter()
                .map(|h| (h.session_id, h.seq, h.more))
                .collect();
            let want = reference(&index, text, limit as usize).await;
            assert!(!want.is_empty(), "{text}");
            assert_eq!(got, want, "{text} limit {limit}");
        }
    }
}

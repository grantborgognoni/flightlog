//! Types the index returns to the CLI and the app.

use serde::{Deserialize, Serialize};

use crate::cost::Tokens;
use crate::model::{EditOp, Hunk, NoticeLevel, SourceKind};
use crate::testrun::TestStatus;

/// How a session ended, judged from its last events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The agent's last word was a reply.
    Completed,
    /// Stopped by the user.
    Interrupted,
    /// The session ended on an error.
    Errored,
    /// The log ends mid-turn. The result isn't clear.
    Unknown,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Completed => "completed",
            Outcome::Interrupted => "interrupted",
            Outcome::Errored => "errored",
            Outcome::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "completed" => Outcome::Completed,
            "interrupted" => Outcome::Interrupted,
            "errored" => Outcome::Errored,
            _ => Outcome::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionSummary {
    pub id: String,
    pub source: SourceKind,
    pub project: String,
    pub cwd: Option<String>,
    pub title: String,
    pub git_branch: Option<String>,
    pub format_version: Option<String>,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub model: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    /// Estimated, from the price table.
    pub cost_usd: f64,
    /// Tokens from models with no price, which the cost leaves out.
    pub unpriced_tokens: i64,
    pub event_count: i64,
    pub prompt_count: i64,
    pub tool_calls: i64,
    pub error_count: i64,
    pub files_touched: i64,
    pub test_pass: i64,
    pub test_fail: i64,
    pub subagents: i64,
    pub outcome: Outcome,
    /// Why the session errored or was interrupted, when the log says.
    pub outcome_detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionFilter {
    /// Matches the title, first prompt and project.
    pub text: Option<String>,
    pub project: Option<String>,
    pub source: Option<SourceKind>,
    pub outcome: Option<Outcome>,
    /// Sessions that used this model at all, including in subagents.
    pub model: Option<String>,
    /// Sessions with usage on this local day, as `YYYY-MM-DD`.
    pub day: Option<String>,
    /// Sessions active at or after this time, in Unix milliseconds.
    pub since: Option<i64>,
    /// Sessions that started before this time, in Unix milliseconds.
    pub until: Option<i64>,
    pub sort: Option<SessionSort>,
    /// Defaults to true: newest, longest or largest first.
    pub descending: Option<bool>,
    pub limit: Option<u32>,
}

/// Columns the session list can sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SessionSort {
    Started,
    Title,
    Duration,
    Model,
    Tokens,
    Cost,
    Files,
    Tests,
    Outcome,
}

impl SessionSort {
    /// The ORDER BY expression. Values come from this fixed list only.
    pub fn sql(self) -> &'static str {
        match self {
            SessionSort::Started => "started_at",
            SessionSort::Title => "lower(COALESCE(title, first_prompt, ''))",
            SessionSort::Duration => "(ended_at - started_at)",
            SessionSort::Model => "model",
            SessionSort::Tokens => {
                "(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens)"
            }
            SessionSort::Cost => "cost_usd",
            SessionSort::Files => "files_touched",
            SessionSort::Tests => "(test_pass + test_fail)",
            SessionSort::Outcome => "outcome",
        }
    }
}

/// How many sessions have each value, for the filter menus.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionFacets {
    pub projects: Vec<(String, i64)>,
    pub sources: Vec<(SourceKind, i64)>,
    pub outcomes: Vec<(Outcome, i64)>,
    pub models: Vec<(String, i64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RowKind {
    Prompt,
    Assistant,
    Thinking,
    Tool,
    Agent,
    Notice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    None,
    Ok,
    Error,
    /// A tool call with no result yet.
    Pending,
    Interrupted,
}

/// One row of the session timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TimelineRow {
    pub seq: u32,
    /// Nesting depth. Subagent rows sit one level under the call that started them.
    pub depth: u32,
    pub kind: RowKind,
    pub ts: Option<i64>,
    /// From a tool call to its result.
    pub duration_ms: Option<i64>,
    /// The tool name, or a word for the row kind.
    pub label: String,
    /// A one-line preview, redacted unless revealed.
    pub text: String,
    pub status: RowStatus,
    pub test: Option<TestStatus>,
    pub agent_id: Option<String>,
    /// The row of the agent call this row nests under.
    pub parent_seq: Option<u32>,
    /// Lines added and removed, for a call that edited a file.
    pub diff_added: u32,
    pub diff_removed: u32,
}

/// Rows added and changed since a known point, for live updates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TimelineDelta {
    /// Rows with a `seq` after the caller's last one, in timeline order.
    /// A row with `parent_seq` belongs after the last row of that subtree.
    pub added: Vec<TimelineRow>,
    /// Earlier rows whose result, duration or status changed.
    pub changed: Vec<TimelineRow>,
    pub last_seq: u32,
}

/// Everything about one timeline row, for the detail pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EventDetail {
    pub seq: u32,
    pub kind: RowKind,
    pub label: String,
    pub ts: Option<i64>,
    pub duration_ms: Option<i64>,
    /// The prompt, reply or thinking text, or the tool input.
    pub body: String,
    /// True when `body` is a shell command rather than the raw tool input.
    pub is_command: bool,
    /// The tool's output, when there is one.
    pub output: Option<String>,
    pub is_error: bool,
    pub exit_code: Option<i32>,
    pub test: Option<TestStatus>,
    pub notice_level: Option<NoticeLevel>,
    pub edits: Vec<FileEditView>,
    /// True when the text had secrets that were masked.
    pub redacted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FileEditView {
    pub seq: u32,
    /// The timeline row of the call that made the edit.
    pub call_seq: Option<u32>,
    pub ts: Option<i64>,
    pub agent_id: Option<String>,
    /// Relative to the session's working directory when it is inside it.
    pub path: String,
    pub op: EditOp,
    pub hunks: Vec<Hunk>,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SearchHit {
    pub session_id: String,
    pub seq: u32,
    /// The kind, label and status the timeline gives the event.
    pub kind: RowKind,
    pub label: String,
    pub status: RowStatus,
    pub ts: Option<i64>,
    pub project: String,
    pub title: String,
    /// Matched terms are wrapped in U+E000 and U+E001. For a tool call this
    /// is its one-line summary when the match is in it.
    pub snippet: String,
    /// Other matches in the same session.
    pub more: u32,
}

/// The best match of each session, best first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    /// Sessions with a match. More than `hits` holds when the limit cut
    /// the list short.
    pub sessions: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TokenTotals {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cost_usd: f64,
}

impl From<Tokens> for TokenTotals {
    /// The token counts, with no cost.
    fn from(t: Tokens) -> Self {
        let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        TokenTotals {
            input: n(t.input),
            output: n(t.output),
            cache_read: n(t.cache_read),
            cache_write: n(t.cache_write),
            cost_usd: 0.0,
        }
    }
}

impl TokenTotals {
    pub fn add(&mut self, other: &TokenTotals) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.cost_usd += other.cost_usd;
    }

    /// The share of prompt tokens served from the cache.
    pub fn cache_hit_share(&self) -> f64 {
        let prompt = self.input + self.cache_read + self.cache_write;
        if prompt == 0 {
            0.0
        } else {
            self.cache_read as f64 / prompt as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DayUsage {
    /// `YYYY-MM-DD`, local time.
    pub day: String,
    pub totals: TokenTotals,
    pub by_model: Vec<NamedUsage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NamedUsage {
    pub name: String,
    pub totals: TokenTotals,
    pub sessions: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UsageReport {
    pub days: Vec<DayUsage>,
    pub by_project: Vec<NamedUsage>,
    pub by_model: Vec<NamedUsage>,
    pub totals: TokenTotals,
    pub cache_hit_share: f64,
    pub prices_as_of: String,
    /// Models in the logs that the price table has no entry for.
    pub unpriced_models: Vec<String>,
}

/// Counts for `flightlog stats` and the app's status bar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IndexStats {
    pub sessions: i64,
    pub files: i64,
    pub events: i64,
    pub lines: i64,
    pub ignored_lines: i64,
    pub malformed_lines: i64,
    /// Unknown event types and how many lines had each.
    pub unknown: Vec<(String, i64)>,
    pub format_versions: Vec<(String, i64)>,
}

/// What a delete removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeleteCounts {
    pub sessions: i64,
    pub events: i64,
}

/// What one ingest call did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestReport {
    pub session_id: String,
    pub new_events: usize,
    pub reset: bool,
}

/// What [`super::Index::ingest_all`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub new_events: usize,
    /// Files that could not be read. Each is logged, and nothing of it is
    /// stored, so the next pass reads it again.
    pub skipped: Vec<std::path::PathBuf>,
}

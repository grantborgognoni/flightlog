//! The normalized event model.
//!
//! Every source adapter maps its own log format into [`Event`]. Everything
//! downstream (the index, the timeline, the cost model and the UI) reads only
//! these types. A new agent format needs a new adapter and nothing else.

use serde::{Deserialize, Serialize};

/// The agent that wrote a log file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    ClaudeCode,
    Codex,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::ClaudeCode => "claude_code",
            SourceKind::Codex => "codex",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude_code" => Some(SourceKind::ClaudeCode),
            "codex" => Some(SourceKind::Codex),
            _ => None,
        }
    }
}

/// One normalized event from a session log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Unix time in milliseconds, when the source records one.
    pub ts: Option<i64>,
    /// The source's own id for the line, when it has one.
    pub uuid: Option<String>,
    pub kind: EventKind,
}

/// What happened. The variant name is stored in the index as `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    /// Facts about the session itself. Emitted once per file.
    SessionMeta {
        session_id: Option<String>,
        cwd: Option<String>,
        git_branch: Option<String>,
        /// The version of the agent that wrote the file.
        format_version: Option<String>,
    },
    /// A title the agent or the user gave the session.
    Title {
        text: String,
    },
    UserPrompt {
        text: String,
    },
    AssistantText {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolCall {
        call_id: String,
        name: String,
        /// The tool input as a JSON string.
        input: String,
        /// One line that says what the call does, such as a command or a path.
        summary: String,
    },
    ToolResult {
        call_id: String,
        output: String,
        is_error: bool,
        exit_code: Option<i32>,
        /// The subagent this call started, when the call was an agent launch.
        spawned_agent: Option<String>,
    },
    FileEdit {
        call_id: Option<String>,
        path: String,
        op: EditOp,
        hunks: Vec<Hunk>,
    },
    /// Token usage for one model response. A response can be split across
    /// several lines. Readers keep the largest value per `message_id`.
    Usage {
        message_id: String,
        model: String,
        input: u64,
        output: u64,
        cache_read: u64,
        /// All cache writes, of either lifetime.
        cache_write: u64,
        /// The part of `cache_write` cached for one hour, which costs more.
        #[serde(default)]
        cache_write_1h: u64,
    },
    TurnEnd {
        duration_ms: Option<i64>,
    },
    Notice {
        level: NoticeLevel,
        text: String,
    },
}

impl EventKind {
    /// The stable name stored in the index.
    pub fn name(&self) -> &'static str {
        match self {
            EventKind::SessionMeta { .. } => "session_meta",
            EventKind::Title { .. } => "title",
            EventKind::UserPrompt { .. } => "user_prompt",
            EventKind::AssistantText { .. } => "assistant_text",
            EventKind::Thinking { .. } => "thinking",
            EventKind::ToolCall { .. } => "tool_call",
            EventKind::ToolResult { .. } => "tool_result",
            EventKind::FileEdit { .. } => "file_edit",
            EventKind::Usage { .. } => "usage",
            EventKind::TurnEnd { .. } => "turn_end",
            EventKind::Notice { .. } => "notice",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Interrupted,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum EditOp {
    Create,
    Update,
    Delete,
}

/// One hunk of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Context,
    Add,
    Remove,
}

impl Hunk {
    /// Parses unified-diff body lines (`+x`, `-x`, ` x`). Other lines are skipped.
    pub fn from_prefixed_lines<'a>(
        old_start: u32,
        new_start: u32,
        lines: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let lines = lines
            .into_iter()
            .filter_map(|l| {
                let (kind, rest) = match l.chars().next() {
                    Some('+') => (LineKind::Add, &l[1..]),
                    Some('-') => (LineKind::Remove, &l[1..]),
                    Some(' ') => (LineKind::Context, &l[1..]),
                    None => (LineKind::Context, ""),
                    _ => return None,
                };
                Some(DiffLine {
                    kind,
                    text: rest.to_string(),
                })
            })
            .collect();
        Hunk {
            old_start,
            new_start,
            lines,
        }
    }

    pub fn added(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.kind == LineKind::Add)
            .count()
    }

    pub fn removed(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.kind == LineKind::Remove)
            .count()
    }
}

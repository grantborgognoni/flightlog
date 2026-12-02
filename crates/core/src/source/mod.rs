//! Source adapters. Each one maps one agent's log format into [`Event`]s.
//!
//! Both formats are undocumented and change between versions. Adapters
//! follow three rules:
//!
//! 1. Unknown fields are ignored. Serde does this by default.
//! 2. Unknown event types are counted in [`ParseStats::unknown`] and skipped.
//! 3. A line that isn't JSON is counted as malformed and skipped.
//!
//! No input line can make an adapter return an error.

pub mod claude;
pub mod codex;
mod patch;
mod util;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{Event, SourceKind};

pub use patch::parse_apply_patch;
pub use util::{
    command_text, is_shell_tool, sat_u32, shell_command, summarize_tool, truncate_chars,
};

/// What an adapter made of one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineOutcome {
    /// The line produced zero or more events.
    Parsed,
    /// The line has a known type that carries nothing worth showing.
    Ignored,
    /// The line has a type this adapter doesn't know. The string names it.
    Unknown(String),
    /// The line isn't valid JSON.
    Malformed,
}

/// Running counts for one file. Persisted with the parser state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseStats {
    pub lines: u64,
    pub events: u64,
    pub ignored: u64,
    pub malformed: u64,
    /// Unknown event types, by name.
    pub unknown: BTreeMap<String, u64>,
}

impl ParseStats {
    pub fn record(&mut self, outcome: &LineOutcome, events: usize) {
        self.lines += 1;
        self.events += events as u64;
        match outcome {
            LineOutcome::Parsed => {}
            LineOutcome::Ignored => self.ignored += 1,
            LineOutcome::Malformed => self.malformed += 1,
            LineOutcome::Unknown(t) => *self.unknown.entry(t.clone()).or_default() += 1,
        }
    }

    pub fn merge(&mut self, other: &ParseStats) {
        self.lines += other.lines;
        self.events += other.events;
        self.ignored += other.ignored;
        self.malformed += other.malformed;
        for (k, v) in &other.unknown {
            *self.unknown.entry(k.clone()).or_default() += v;
        }
    }
}

/// The adapter for one file, with whatever state it carries between lines.
///
/// This is an enum rather than a trait object so the state can be serialized
/// into the index and parsing can resume after a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum Adapter {
    ClaudeCode(claude::ClaudeState),
    Codex(codex::CodexState),
}

impl Adapter {
    pub fn new(kind: SourceKind) -> Self {
        match kind {
            SourceKind::ClaudeCode => Adapter::ClaudeCode(claude::ClaudeState::default()),
            SourceKind::Codex => Adapter::Codex(codex::CodexState::default()),
        }
    }

    /// Parses one line, without its newline, and appends any events to `out`.
    pub fn parse_line(&mut self, line: &str, out: &mut Vec<Event>) -> LineOutcome {
        match self {
            Adapter::ClaudeCode(s) => s.parse_line(line, out),
            Adapter::Codex(s) => s.parse_line(line, out),
        }
    }
}

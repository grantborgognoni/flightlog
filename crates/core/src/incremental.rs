//! Incremental, line-oriented parsing.
//!
//! Agents append to their logs while they run. The parser keeps the byte
//! offset of the last complete line it read. Each change costs only the
//! new bytes. A trailing line without a newline is held back until the
//! newline arrives, because the agent may be in the middle of writing it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::model::{Event, SourceKind};
use crate::source::{Adapter, ParseStats};

const READ_CHUNK: usize = 1 << 20;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// The version of what the adapters make of a line. Raise it when a change
/// alters the events or counts a line produces: the index then reads every
/// file that still exists again from the start.
pub const PARSER_VERSION: u32 = 1;

/// Everything needed to resume parsing a file. It is stored in the index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParserState {
    /// The [`PARSER_VERSION`] that read the file.
    pub version: u32,
    /// Bytes consumed, up to and including the last complete line's newline.
    pub offset: u64,
    pub adapter: Adapter,
    #[serde(default)]
    pub stats: ParseStats,
}

impl ParserState {
    pub fn new(kind: SourceKind) -> Self {
        ParserState {
            version: PARSER_VERSION,
            offset: 0,
            adapter: Adapter::new(kind),
            stats: ParseStats::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalParser {
    state: ParserState,
    /// Bytes after `offset` that don't end in a newline yet.
    pending: Vec<u8>,
}

/// What a call to [`IncrementalParser::read_file`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOutcome {
    /// New bytes were read from the stored offset.
    Appended,
    /// Nothing new.
    Unchanged,
    /// The file is shorter than the stored offset: it was replaced.
    /// The caller should drop what it indexed from this file and start over.
    Truncated,
}

impl IncrementalParser {
    pub fn new(kind: SourceKind) -> Self {
        Self::from_state(ParserState::new(kind))
    }

    pub fn from_state(state: ParserState) -> Self {
        IncrementalParser {
            state,
            pending: Vec::new(),
        }
    }

    pub fn state(&self) -> &ParserState {
        &self.state
    }

    pub fn into_state(self) -> ParserState {
        self.state
    }

    pub fn offset(&self) -> u64 {
        self.state.offset
    }

    pub fn stats(&self) -> &ParseStats {
        &self.state.stats
    }

    /// Feeds the next bytes of the file. Complete lines are parsed into `out`.
    pub fn feed(&mut self, mut bytes: &[u8], out: &mut Vec<Event>) {
        while let Some(nl) = memchr::memchr(b'\n', bytes) {
            let (head, rest) = bytes.split_at(nl);
            bytes = &rest[1..];
            if self.pending.is_empty() {
                self.parse_complete_line(head, out);
            } else {
                let mut line = std::mem::take(&mut self.pending);
                line.extend_from_slice(head);
                self.parse_complete_line(&line, out);
            }
        }
        self.pending.extend_from_slice(bytes);
    }

    /// Parses a trailing line that has no newline. Call it only when the file
    /// is known to be complete, such as a fixture or an export.
    pub fn finish(&mut self, out: &mut Vec<Event>) {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.parse_complete_line(&line, out);
        }
    }

    fn parse_complete_line(&mut self, line: &[u8], out: &mut Vec<Event>) {
        let first = self.state.offset == 0;
        // `line` excludes the newline, which is one more byte consumed.
        self.state.offset += line.len() as u64 + 1;
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let line = match line.strip_prefix(UTF8_BOM) {
            Some(rest) if first => rest,
            _ => line,
        };
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        let before = out.len();
        let outcome = match std::str::from_utf8(line) {
            Ok(text) => self.state.adapter.parse_line(text, out),
            Err(_) => crate::source::LineOutcome::Malformed,
        };
        self.state.stats.record(&outcome, out.len() - before);
    }

    /// Reads whatever was appended to `path` since the stored offset.
    pub fn read_file(&mut self, path: &Path, out: &mut Vec<Event>) -> Result<ReadOutcome> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let start = self.state.offset;
        if len < start {
            return Ok(ReadOutcome::Truncated);
        }
        if len == start {
            return Ok(ReadOutcome::Unchanged);
        }
        file.seek(SeekFrom::Start(start))?;
        self.pending.clear();
        let mut buf = vec![0u8; READ_CHUNK];
        // Read only up to the length seen above. A concurrent append is
        // picked up by the next call rather than half-read by this one.
        let mut remaining = len - start;
        while remaining > 0 {
            let want = buf
                .len()
                .min(usize::try_from(remaining).unwrap_or(usize::MAX));
            let n = file.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            remaining -= n as u64;
            self.feed(&buf[..n], out);
        }
        // A partial last line is re-read from `offset` next time.
        self.pending.clear();
        Ok(ReadOutcome::Appended)
    }
}

/// Parses a whole byte buffer at once. Used by tests, the benchmark and export.
pub fn parse_all(kind: SourceKind, bytes: &[u8]) -> (Vec<Event>, ParseStats) {
    let mut parser = IncrementalParser::new(kind);
    let mut out = Vec::new();
    parser.feed(bytes, &mut out);
    parser.finish(&mut out);
    let stats = parser.stats().clone();
    (out, stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_back_a_partial_line() {
        let mut p = IncrementalParser::new(SourceKind::ClaudeCode);
        let mut out = Vec::new();
        p.feed(br#"{"type":"mode"}"#, &mut out);
        assert_eq!(p.offset(), 0);
        assert_eq!(p.stats().lines, 0);
        p.feed(b"\n", &mut out);
        assert_eq!(p.offset(), 16);
        assert_eq!(p.stats().ignored, 1);
    }

    #[test]
    fn a_byte_order_mark_on_the_first_line_is_skipped() {
        let line = br#"{"type":"user","sessionId":"s","uuid":"u1","message":{"role":"user","content":"hi"}}"#;
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(line);
        bytes.push(b'\n');
        let (events, stats) = parse_all(SourceKind::ClaudeCode, &bytes);
        assert_eq!(stats.malformed, 0);
        assert_eq!(events, parse_all(SourceKind::ClaudeCode, line).0);
        let mut p = IncrementalParser::new(SourceKind::ClaudeCode);
        p.feed(&bytes, &mut Vec::new());
        assert_eq!(p.offset(), bytes.len() as u64);
    }

    #[test]
    fn counts_malformed_lines() {
        let (events, stats) = parse_all(SourceKind::ClaudeCode, b"not json\n\xff\xfe\n\n");
        assert!(events.is_empty());
        assert_eq!(stats.malformed, 2);
    }
}

//! Flightlog core: a flight recorder for AI coding agents.
//!
//! This crate reads the session logs that coding agents write to disk,
//! normalizes them into one event model, and indexes them in SQLite with
//! full-text search. It has no UI dependency. The CLI and the desktop app
//! are thin layers over it.
//!
//! - [`source`]: one adapter per log format, mapping lines to [`model::Event`]s.
//! - [`incremental`]: resumable parsing from a byte offset.
//! - [`index`]: the SQLite index and its queries.
//! - [`timeline`]: turns stored events into timeline rows.
//! - [`redact`]: secret detection and masking.
//! - [`cost`]: the price table and cost estimate.

pub mod cost;
pub mod discover;
pub mod error;
pub mod export;
pub mod fs_private;
pub mod incremental;
pub mod index;
pub mod model;
pub mod redact;
pub mod source;
pub mod testrun;
pub mod timeline;

pub use error::{Error, Result};

/// Compiles a constant pattern. Every pattern is covered by tests.
#[allow(clippy::expect_used)]
pub(crate) fn re(p: &str) -> regex::Regex {
    regex::Regex::new(p).expect("valid constant pattern")
}

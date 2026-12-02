//! Golden-file tests: each fixture's parsed events and counts are compared
//! with a reviewed snapshot in `tests/snapshots/`.

mod common;

use flightlog_core::incremental::parse_all;
use flightlog_core::model::SourceKind;
use serde_json::json;

fn golden(name: &str, kind: SourceKind, rel: &str) {
    let (events, stats) = parse_all(kind, &common::read(rel));
    insta::assert_json_snapshot!(name, json!({ "stats": stats, "events": events }));
}

#[test]
fn claude_main_session() {
    golden("claude_main", SourceKind::ClaudeCode, common::CLAUDE_MAIN);
}

#[test]
fn claude_subagent() {
    golden(
        "claude_subagent",
        SourceKind::ClaudeCode,
        common::CLAUDE_AGENT,
    );
}

#[test]
fn claude_unknown_and_malformed() {
    golden(
        "claude_unknown",
        SourceKind::ClaudeCode,
        common::CLAUDE_UNKNOWN,
    );
}

#[test]
fn codex_wrapped() {
    golden("codex_wrapped", SourceKind::Codex, common::CODEX_WRAPPED);
}

#[test]
fn codex_legacy() {
    golden("codex_legacy", SourceKind::Codex, common::CODEX_LEGACY);
}

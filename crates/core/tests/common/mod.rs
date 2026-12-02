#![allow(dead_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // clippy.toml covers #[test] functions, not helpers.

use std::path::{Path, PathBuf};

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

pub const CLAUDE_MAIN: &str =
    "claude/-home-dev-tinyproj/11111111-1111-4111-8111-111111111111.jsonl";
pub const CLAUDE_AGENT: &str =
    "claude/-home-dev-tinyproj/11111111-1111-4111-8111-111111111111/subagents/agent-a1b2c3.jsonl";
pub const CLAUDE_UNKNOWN: &str =
    "claude/-home-dev-tinyproj/22222222-2222-4222-8222-222222222222.jsonl";
pub const CODEX_WRAPPED: &str =
    "codex/2026/01/15/rollout-2026-01-15T11-00-00-33333333-3333-4333-8333-333333333333.jsonl";
pub const CODEX_LEGACY: &str =
    "codex/2025/05/01/rollout-2025-05-01T09-00-00-44444444-4444-4444-8444-444444444444.jsonl";

pub fn read(rel: &str) -> Vec<u8> {
    std::fs::read(fixtures().join(rel)).expect("fixture exists")
}

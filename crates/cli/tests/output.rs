//! The built `flightlog` binary masks secrets and drops terminal control
//! characters in what it prints.

#![allow(clippy::unwrap_used)] // clippy.toml covers #[test] functions, not helpers.

use std::path::Path;
use std::process::Command;

/// A key built at runtime, so no literal here trips a secret scanner.
fn key() -> String {
    ["sk-ant-", "api03-", "Zx9Qw8Er7Ty6Ui5Op4As3Df2Gh1"].concat()
}

const PASSWORD: &str = "Qm7vLx2pTz9wKe4";

/// Runs the binary against the fixture under `dir` and returns its stdout.
fn run(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_flightlog"))
        .arg("--db")
        .arg(dir.join("index.db"))
        .arg("--claude-dir")
        .arg(dir.join("claude"))
        .arg("--codex-dir")
        .arg(dir.join("codex"))
        .args(args)
        .env("HOME", dir)
        .env_remove("FLIGHTLOG_DB")
        .env_remove("FLIGHTLOG_CLAUDE_DIR")
        .env_remove("FLIGHTLOG_CODEX_DIR")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn fixture(dir: &Path) {
    let project = dir.join("claude").join("-home-dev-app");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(dir.join("codex")).unwrap();
    let text = format!(
        "deploy with {} and DB_PASSWORD={PASSWORD}\x1b]0;owned\x07 then \x1b[2J\u{202E}reversed\u{200B} done",
        key()
    );
    let line = serde_json::json!({
        "type": "user", "sessionId": "e2e1", "cwd": "/home/dev/app", "uuid": "u1",
        "timestamp": "2026-01-15T10:00:00Z",
        "message": {"role": "user", "content": text}
    });
    std::fs::write(project.join("e2e1.jsonl"), format!("{line}\n")).unwrap();
}

/// The eight-character pieces of `secret` that show in `out`.
fn leaked(out: &str, secret: &str) -> Vec<String> {
    let chars: Vec<char> = secret.chars().collect();
    chars
        .windows(8)
        .map(|w| w.iter().collect::<String>())
        .filter(|p| out.contains(p.as_str()))
        .collect()
}

fn assert_clean(what: &str, out: &str) {
    for secret in [key(), PASSWORD.to_string()] {
        let bad = leaked(out, &secret);
        assert!(bad.is_empty(), "{what}: {bad:?} in {out:?}");
    }
    let bad: Vec<char> = out
        .chars()
        .filter(|&c| c != '\n' && c != '\t' && c.is_control())
        .chain(
            out.chars()
                .filter(|c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{200B}')),
        )
        .collect();
    assert!(bad.is_empty(), "{what}: {bad:?} in {out:?}");
}

#[test]
fn search_and_export_print_masked_clean_text() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    run(dir.path(), &["index"]);

    let search = run(dir.path(), &["search", "deploy"]);
    assert!(search.contains("deploy"), "{search}");
    // The highlight is the binary's own escape code. Nothing else may remain.
    let search = search.replace("\x1b[1m", "").replace("\x1b[0m", "");
    assert_clean("search", &search);

    let export = run(dir.path(), &["export", "e2e1"]);
    assert!(export.contains("deploy with"), "{export}");
    assert_clean("export", &export);

    let revealed = run(dir.path(), &["export", "e2e1", "--reveal"]);
    assert!(revealed.contains(&key()), "{revealed}");
}

#[test]
fn a_closed_pipe_ends_output_quietly() {
    let dir = tempfile::tempdir().unwrap();
    fixture(dir.path());
    run(dir.path(), &["index"]);
    for args in [&["stats"][..], &["search", "deploy"], &["export", "e2e1"]] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_flightlog"))
            .arg("--db")
            .arg(dir.path().join("index.db"))
            .args(args)
            .env("HOME", dir.path())
            .env_remove("FLIGHTLOG_DB")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // As `flightlog stats | head -0` does, the reader goes away first.
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {:?} {stderr}", out.status);
        assert!(stderr.is_empty(), "{args:?}: {stderr}");
    }
}

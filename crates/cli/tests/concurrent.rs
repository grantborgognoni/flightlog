//! Two `flightlog` processes share one index: one indexes while the other
//! keeps opening it to read stats and search.

#![allow(clippy::unwrap_used)] // clippy.toml covers #[test] functions, not helpers.

use std::path::Path;
use std::process::{Command, Output};

fn flightlog(dir: &Path, db: &str, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_flightlog"));
    cmd.arg("--db")
        .arg(dir.join(db))
        .arg("--claude-dir")
        .arg(dir.join("logs").join("claude"))
        .arg("--codex-dir")
        .arg(dir.join("logs").join("codex"))
        .args(args)
        .env("HOME", dir)
        .env_remove("FLIGHTLOG_DB")
        .env_remove("FLIGHTLOG_CLAUDE_DIR")
        .env_remove("FLIGHTLOG_CODEX_DIR");
    cmd
}

fn check(what: &str, out: &Output) {
    assert!(
        out.status.success(),
        "{what} failed with {:?}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn stats(dir: &Path, db: &str) -> serde_json::Value {
    let out = flightlog(dir, db, &["stats", "--json"]).output().unwrap();
    check("stats", &out);
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn a_reader_process_does_not_crash_an_indexing_process() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let now = chrono::Utc::now().timestamp_millis();
    for seed in 1..=8 {
        flightlog_synth::write_demo(&logs, now, 30, seed).unwrap();
    }

    let mut writer = flightlog(dir.path(), "index.db", &["index"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut reads = 0;
    loop {
        if writer.try_wait().unwrap().is_some() {
            break;
        }
        let out = flightlog(dir.path(), "index.db", &["stats"])
            .output()
            .unwrap();
        check("stats", &out);
        let out = flightlog(dir.path(), "index.db", &["search", "error"])
            .output()
            .unwrap();
        check("search", &out);
        reads += 1;
    }
    let out = writer.wait_with_output().unwrap();
    check("index", &out);
    assert!(reads > 0, "the reader ran while the index was written");

    // The shared index holds what an index written alone holds.
    let out = flightlog(dir.path(), "alone.db", &["index"])
        .output()
        .unwrap();
    check("index alone", &out);
    let shared = stats(dir.path(), "index.db");
    let alone = stats(dir.path(), "alone.db");
    assert!(alone["events"].as_i64().unwrap() > 0);
    assert_eq!(shared["sessions"], alone["sessions"]);
    assert_eq!(shared["events"], alone["events"]);
}

//! Deleting one session, and every session whose logs are gone.

#![allow(clippy::unwrap_used, clippy::expect_used)] // clippy.toml covers #[test] functions, not helpers.

mod common;

use std::io::Write;
use std::path::Path;

use flightlog_core::discover::{Roots, discover};
use flightlog_core::index::{DeleteCounts, Index, SessionFilter};

const MAIN: &str = "claude_code:11111111-1111-4111-8111-111111111111";
const UNKNOWN: &str = "claude_code:22222222-2222-4222-8222-222222222222";
const CODEX: &str = "codex:33333333-3333-4333-8333-333333333333";
const LEGACY: &str = "codex:44444444-4444-4444-8444-444444444444";

/// A copy of the fixture tree, indexed.
async fn indexed_copy() -> (tempfile::TempDir, Roots, Index) {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let target = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy(&e.path(), &target);
            } else {
                std::fs::copy(e.path(), target).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    copy(&common::fixtures(), dir.path());
    let roots = Roots::under(dir.path());
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&roots), |_, _| {})
        .await
        .unwrap();
    (dir, roots, index)
}

async fn ids(index: &Index) -> Vec<String> {
    let mut ids: Vec<String> = index
        .list_sessions(&SessionFilter::default(), false)
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    ids.sort_unstable();
    ids
}

async fn ingest(index: &Index, roots: &Roots) -> usize {
    index
        .ingest_all(&discover(roots), |_, _| {})
        .await
        .unwrap()
        .new_events
}

#[tokio::test]
async fn deleting_a_session_removes_all_of_its_rows() {
    let (_dir, roots, index) = indexed_copy().await;
    let before = index.stats().await.unwrap();
    let main = index.session(MAIN, false).await.unwrap();
    assert!(
        !index
            .search("punctuation", 10, false)
            .await
            .unwrap()
            .is_empty()
    );

    let counts = index.delete_session(MAIN).await.unwrap();
    assert_eq!(
        counts,
        DeleteCounts {
            sessions: 1,
            events: main.event_count,
        }
    );

    assert!(index.session(MAIN, false).await.is_err());
    assert!(
        index
            .search("punctuation", 10, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(index.timeline(MAIN, false).await.is_err());
    assert_eq!(ids(&index).await, [UNKNOWN, CODEX, LEGACY]);
    let after = index.stats().await.unwrap();
    assert_eq!(after.sessions, before.sessions - 1);
    assert_eq!(after.events, before.events - main.event_count);
    // The main log and the subagent's log are no longer counted.
    assert_eq!(after.files, before.files - 2);
    let usage = index.usage_report(None).await.unwrap();
    assert!(
        usage
            .by_model
            .iter()
            .all(|m| !m.name.starts_with("claude-haiku"))
    );
    let facets = index.facets().await.unwrap();
    assert!(facets.projects.contains(&("tinyproj".to_string(), 1)));

    // Deleting it again finds nothing.
    assert_eq!(
        index.delete_session(MAIN).await.unwrap(),
        DeleteCounts::default()
    );

    // Its logs still exist, but unchanged they are not read again.
    assert_eq!(ingest(&index, &roots).await, 0);
    assert!(index.session(MAIN, false).await.is_err());
    assert_eq!(index.stats().await.unwrap(), after);
}

#[tokio::test]
async fn a_deleted_session_whose_log_grows_comes_back_in_full() {
    let (dir, roots, index) = indexed_copy().await;
    let main = index.session(MAIN, false).await.unwrap();
    let events = index.events(MAIN).await.unwrap().len();
    index.delete_session(MAIN).await.unwrap();

    let path = dir.path().join(common::CLAUDE_MAIN);
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(
        f,
        r#"{{"type":"user","sessionId":"11111111-1111-4111-8111-111111111111","message":{{"role":"user","content":"one more thing"}},"uuid":"u-100","timestamp":"2026-01-15T10:05:00.000Z"}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // The main log grew. It is read from the start, not from where it was
    // when the session was deleted.
    ingest(&index, &roots).await;
    let back = index.session(MAIN, false).await.unwrap();
    assert_eq!(back.title, main.title);
    assert_eq!(back.prompt_count, main.prompt_count + 1);
    assert_eq!(
        index
            .search("one more thing", 5, false)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        index.search("punctuation", 10, false).await.unwrap().len(),
        1
    );

    // The subagent's log is read again too, by the next pass at the latest.
    ingest(&index, &roots).await;
    assert_eq!(index.events(MAIN).await.unwrap().len(), events + 1);
    let back = index.session(MAIN, false).await.unwrap();
    assert_eq!(back.subagents, 1);
    assert_eq!(back.output_tokens, main.output_tokens);
}

#[tokio::test]
async fn sessions_whose_logs_are_gone_are_found_and_deleted() {
    let (dir, roots, index) = indexed_copy().await;
    assert!(index.sessions_with_missing_logs().await.unwrap().is_empty());
    let before = index.stats().await.unwrap();

    // The Codex session's log is gone. The main Claude session loses only
    // its subagent's log and stays.
    std::fs::remove_file(dir.path().join(common::CODEX_WRAPPED)).unwrap();
    std::fs::remove_file(dir.path().join(common::CLAUDE_AGENT)).unwrap();
    assert_eq!(index.sessions_with_missing_logs().await.unwrap(), [CODEX]);
    let codex = index.session(CODEX, false).await.unwrap();
    // The index keeps a session whose log is gone until it is deleted.
    ingest(&index, &roots).await;
    assert_eq!(index.session(CODEX, false).await.unwrap(), codex);

    let counts = index.delete_sessions_with_missing_logs().await.unwrap();
    assert_eq!(
        counts,
        DeleteCounts {
            sessions: 1,
            events: codex.event_count,
        }
    );
    assert_eq!(ids(&index).await, [MAIN, UNKNOWN, LEGACY]);
    let hits = index.search("Len method", 10, false).await.unwrap();
    assert!(hits.iter().all(|h| h.session_id != CODEX));
    let after = index.stats().await.unwrap();
    assert_eq!(after.sessions, before.sessions - 1);
    assert_eq!(after.events, before.events - codex.event_count);
    assert!(index.sessions_with_missing_logs().await.unwrap().is_empty());
    assert_eq!(
        index.delete_sessions_with_missing_logs().await.unwrap(),
        DeleteCounts::default()
    );
}

#[tokio::test]
async fn a_deleted_session_comes_back_whole_when_only_a_subagent_log_grows() {
    let (dir, roots, index) = indexed_copy().await;
    let main = index.session(MAIN, false).await.unwrap();
    let events = index.events(MAIN).await.unwrap().len();
    index.delete_session(MAIN).await.unwrap();

    let path = dir.path().join(common::CLAUDE_AGENT);
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(
        f,
        r#"{{"isSidechain":true,"cwd":"/home/dev/tinyproj","sessionId":"11111111-1111-4111-8111-111111111111","agentId":"a1b2c3","type":"assistant","message":{{"id":"msg_S3","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[{{"type":"text","text":"one more note"}}]}},"uuid":"s-005","timestamp":"2026-01-15T10:00:40.000Z"}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // A watcher reads only the file that changed.
    let agent = discover(&roots)
        .into_iter()
        .find(|f| f.agent_id.is_some())
        .unwrap();
    index.ingest(&agent).await.unwrap();
    let back = index.session(MAIN, false).await.unwrap();
    assert_eq!(back.title, main.title);
    assert_eq!(back.prompt_count, main.prompt_count);
    assert_eq!(index.events(MAIN).await.unwrap().len(), events + 1);
}

/// The raw bytes of the database, its write-ahead log and its shared memory
/// file.
fn db_bytes(db: &Path) -> Vec<u8> {
    let mut bytes = std::fs::read(db).unwrap();
    for suffix in ["-wal", "-shm"] {
        let mut file = db.as_os_str().to_owned();
        file.push(suffix);
        if let Ok(b) = std::fs::read(Path::new(&file)) {
            bytes.extend(b);
        }
    }
    bytes
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[tokio::test]
async fn deleted_text_is_purged_from_the_database_files() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let markers = ["zqmarkerdeleted4417", "zqmarkerpruned9023"];
    for (i, marker) in markers.iter().enumerate() {
        let mut text = String::new();
        for n in 0..40 {
            let line = serde_json::json!({
                "type": "user", "sessionId": format!("s{i}"), "cwd": "/home/dev/x",
                "uuid": format!("u{i}-{n}"), "timestamp": "2026-01-01T00:00:00Z",
                "message": {"role": "user", "content": format!("deploy with {marker} line {n}")}
            });
            text.push_str(&format!("{line}\n"));
        }
        std::fs::write(project.join(format!("s{i}.jsonl")), text).unwrap();
    }
    let db = dir.path().join("data").join("index.db");
    let index = Index::open(&db).await.unwrap();
    let roots = Roots::under(dir.path());
    ingest(&index, &roots).await;
    for m in markers {
        assert!(contains(&db_bytes(&db), m), "{m} stored");
    }

    index.delete_session("claude_code:s0").await.unwrap();
    std::fs::remove_file(project.join("s1.jsonl")).unwrap();
    index.delete_sessions_with_missing_logs().await.unwrap();
    assert!(ids(&index).await.is_empty());
    assert!(index.purge().await.unwrap(), "nothing is owed");
    let bytes = db_bytes(&db);
    for m in markers {
        assert!(!contains(&bytes, m), "{m} left on disk");
    }
}

/// Writes a log of `n` prompts that each contain `marker`.
fn marker_log(path: &Path, marker: &str, n: usize) {
    let mut text = String::new();
    for i in 0..n {
        let line = serde_json::json!({
            "type": "user", "sessionId": "s", "cwd": "/home/dev/x",
            "uuid": format!("u{i}"), "timestamp": "2026-01-01T00:00:00Z",
            "message": {"role": "user", "content": format!("deploy with {marker} line {i}")}
        });
        text.push_str(&format!("{line}\n"));
    }
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn text_a_re_read_replaced_is_purged_by_a_delete() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let log = project.join("s.jsonl");
    marker_log(&log, "zqmarkerfirst5530", 40);
    let db = dir.path().join("data").join("index.db");
    let index = Index::open(&db).await.unwrap();
    let roots = Roots::under(dir.path());
    ingest(&index, &roots).await;

    // A shorter log replaces it, so it is read again from the start.
    marker_log(&log, "zqmarkersecond8841", 10);
    ingest(&index, &roots).await;
    assert!(
        index
            .search("zqmarkerfirst5530", 5, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index
            .search("zqmarkersecond8841", 5, false)
            .await
            .unwrap()
            .len(),
        1
    );

    index.delete_session("claude_code:s").await.unwrap();
    assert!(index.purge().await.unwrap());
    let bytes = db_bytes(&db);
    for m in ["zqmarkerfirst5530", "zqmarkersecond8841"] {
        assert!(!contains(&bytes, m), "{m} left on disk");
    }
}

#[tokio::test]
async fn a_purge_that_a_reader_held_back_is_finished_by_the_next_open() {
    use sqlx::{Connection, Executor};
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    marker_log(&project.join("s.jsonl"), "zqmarkerheld2207", 40);
    let db = dir.path().join("data").join("index.db");
    let index = Index::open(&db).await.unwrap();
    ingest(&index, &Roots::under(dir.path())).await;

    // Another process is in the middle of a read.
    let mut reader = sqlx::SqliteConnection::connect(&format!("sqlite://{}", db.display()))
        .await
        .unwrap();
    reader.execute("BEGIN").await.unwrap();
    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
        .fetch_one(&mut reader)
        .await
        .unwrap();
    assert_eq!(events, 40);

    index.delete_session("claude_code:s").await.unwrap();
    assert!(
        !index.purge().await.unwrap(),
        "a held-back checkpoint is not reported as clean"
    );
    // Another process sees the cleanup is still owed.
    let other = Index::open(&db).await.unwrap();
    assert!(!other.purge().await.unwrap());

    // The next process to open the index finishes it.
    reader.execute("COMMIT").await.unwrap();
    reader.close().await.unwrap();
    let next = Index::open(&db).await.unwrap();
    assert!(
        !contains(&db_bytes(&db), "zqmarkerheld2207"),
        "left on disk"
    );
    assert!(index.purge().await.unwrap());
    assert!(other.purge().await.unwrap());
    assert!(next.purge().await.unwrap());
}

#[tokio::test]
async fn logs_under_a_missing_or_unreadable_folder_are_not_gone() {
    let (dir, _roots, index) = indexed_copy().await;

    // The Claude folder is missing, as on an unmounted drive.
    let claude = dir.path().join("claude");
    let moved = dir.path().join("claude-away");
    std::fs::rename(&claude, &moved).unwrap();
    assert!(index.sessions_with_missing_logs().await.unwrap().is_empty());
    assert_eq!(
        index.delete_sessions_with_missing_logs().await.unwrap(),
        DeleteCounts::default()
    );
    std::fs::rename(&moved, &claude).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let project = claude.join("-home-dev-tinyproj");
        std::fs::set_permissions(&project, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root can read anything. Check only when the lock took effect.
        if std::fs::read_dir(&project).is_err() {
            assert!(index.sessions_with_missing_logs().await.unwrap().is_empty());
        }
        std::fs::set_permissions(&project, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // A project folder removed under a readable root is gone.
    std::fs::remove_dir_all(claude.join("-home-dev-tinyproj")).unwrap();
    assert_eq!(
        index.sessions_with_missing_logs().await.unwrap(),
        [MAIN, UNKNOWN]
    );
}

/// Writes `files` logs of `events` prompts each, with words from a fixed
/// pseudo-random sequence so the search index holds many distinct terms.
fn word_logs(project: &Path, prefix: &str, files: usize, events: usize) {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut word = || {
        (0..6)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'a' + u8::try_from(x % 26).unwrap())
            })
            .collect::<String>()
    };
    for f in 0..files {
        let mut text = String::new();
        for n in 0..events {
            let words: Vec<String> = (0..30).map(|_| word()).collect();
            let line = serde_json::json!({
                "type": "user", "sessionId": format!("{prefix}{f}"), "cwd": "/home/dev/x",
                "uuid": format!("u{n}"), "timestamp": "2026-01-01T00:00:00Z",
                "message": {"role": "user", "content": words.join(" ")}
            });
            text.push_str(&format!("{line}\n"));
        }
        std::fs::write(project.join(format!("{prefix}{f}.jsonl")), text).unwrap();
    }
}

async fn fts_segments(index_db: &Path) -> i64 {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", index_db.display()))
        .await
        .unwrap();
    sqlx::query_scalar("SELECT COUNT(DISTINCT segid) FROM events_fts_idx")
        .fetch_one(&mut conn)
        .await
        .unwrap()
}

/// A delete or prune made while bulk ingests run, as when the command line
/// deletes during the app's first scan. The search index must not pile up
/// segments, which would fail every later write.
async fn delete_during_bulk_ingest(prune: bool) {
    const BASE: usize = 1000;
    const EVENTS: usize = 40;
    const WRITERS: usize = 4;
    const MORE: usize = 1500;
    let dir = tempfile::tempdir().unwrap();
    let logs = |name: &str| dir.path().join(name).join("claude").join("-home-dev-x");
    std::fs::create_dir_all(logs("base")).unwrap();
    word_logs(&logs("base"), "a", BASE, EVENTS);
    let db = dir.path().join("data").join("index.db");
    let index = Index::open(&db).await.unwrap();
    let base = Roots::under(&dir.path().join("base"));
    ingest(&index, &base).await;
    if prune {
        std::fs::remove_file(logs("base").join("a0.jsonl")).unwrap();
    }

    let mut writers = Vec::new();
    for w in 0..WRITERS {
        let name = format!("bulk{w}");
        std::fs::create_dir_all(logs(&name)).unwrap();
        word_logs(&logs(&name), &format!("b{w}x"), MORE, 1);
        let files = discover(&Roots::under(&dir.path().join(&name)));
        let index = Index::open(&db).await.unwrap();
        writers.push(tokio::spawn(async move {
            index
                .ingest_all(&files, |_, _| {})
                .await
                .unwrap()
                .new_events
        }));
    }
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let sampler = {
        let (db, peak) = (db.clone(), peak.clone());
        tokio::spawn(async move {
            loop {
                let n = fts_segments(&db).await;
                peak.fetch_max(n, std::sync::atomic::Ordering::Relaxed);
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let counts = if prune {
        index.delete_sessions_with_missing_logs().await.unwrap()
    } else {
        index.delete_session("claude_code:a0").await.unwrap()
    };
    assert_eq!(counts.sessions, 1);
    for w in writers {
        assert_eq!(w.await.unwrap(), MORE);
    }
    index.purge().await.unwrap();
    sampler.abort();

    let peak = peak.load(std::sync::atomic::Ordering::Relaxed);
    assert!(peak < 64, "{peak} search index segments");
    let stats = index.stats().await.unwrap();
    let kept = i64::try_from((BASE - 1) * EVENTS + WRITERS * MORE).unwrap();
    assert_eq!(stats.events, kept);

    // Later writes still succeed.
    word_logs(&logs("base"), "c", 3, EVENTS);
    assert_eq!(ingest(&index, &base).await, 3 * EVENTS);
    assert!(index.close().await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_during_a_bulk_ingest_keeps_the_search_index_small() {
    delete_during_bulk_ingest(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prune_during_a_bulk_ingest_keeps_the_search_index_small() {
    delete_during_bulk_ingest(true).await;
}

/// Writes a large session log with a marker in its last prompts, and returns
/// its id.
fn large_marker_session(project: &Path, events: usize, seed: u64, marker: &str) -> String {
    let mut bytes = flightlog_synth::large_claude_session(events, seed);
    let first: serde_json::Value =
        serde_json::from_slice(bytes.split(|b| *b == b'\n').next().unwrap()).unwrap();
    let sid = first["sessionId"].as_str().unwrap().to_owned();
    for n in 0..5 {
        let line = serde_json::json!({
            "type": "user", "sessionId": sid, "cwd": "/home/dev/x",
            "uuid": format!("m{n}"), "timestamp": "2026-01-01T00:00:00Z",
            "message": {"role": "user", "content": format!("deploy with {marker} line {n}")}
        });
        bytes.extend(format!("{line}\n").into_bytes());
    }
    std::fs::write(project.join(format!("{sid}.jsonl")), bytes).unwrap();
    format!("claude_code:{sid}")
}

/// The longest time another connection waited to write while `work` ran.
async fn longest_write_wait<F: std::future::Future>(
    db: &Path,
    work: F,
) -> (F::Output, std::time::Duration) {
    use sqlx::{ConnectOptions, Connection, Executor};
    let opts = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(db)
        .busy_timeout(std::time::Duration::from_secs(60));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let probe = {
        let stop = stop.clone();
        tokio::spawn(async move {
            let mut conn = opts.connect().await.unwrap();
            let mut longest = std::time::Duration::ZERO;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let t = std::time::Instant::now();
                conn.execute("BEGIN IMMEDIATE").await.unwrap();
                conn.execute("COMMIT").await.unwrap();
                longest = longest.max(t.elapsed());
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            conn.close().await.unwrap();
            longest
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let out = work.await;
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    (out, probe.await.unwrap())
}

/// Deleting a large session holds the write lock briefly, and its text is
/// still gone from disk once the cleanup has run.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_delete_holds_the_write_lock_briefly_and_leaves_no_text() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    for seed in 0..3 {
        large_marker_session(&project, 5000, 100 + seed, "zqmarkerkept2291");
    }
    let marker = "zqmarkerlarge6120";
    let id = large_marker_session(&project, 2000, 7, marker);
    let db = dir.path().join("data").join("index.db");
    let index = Index::open(&db).await.unwrap();
    ingest(&index, &Roots::under(dir.path())).await;
    assert!(contains(&db_bytes(&db), marker));

    let (counts, wait) = longest_write_wait(&db, index.delete_session(&id)).await;
    assert!(counts.unwrap().events > 1000);
    // The old secure-delete path made it wait about 1.4 s here in debug.
    assert!(wait.as_millis() < 1000, "another write waited {wait:?}");
    assert!(index.purge().await.unwrap());
    assert!(!contains(&db_bytes(&db), marker), "{marker} left on disk");
    assert_eq!(index.search(marker, 5, false).await.unwrap().len(), 0);
    assert!(
        !index
            .search("zqmarkerkept2291", 5, false)
            .await
            .unwrap()
            .is_empty()
    );
}

//! Opening an index left in an odd state: an interrupted first index, a
//! write held by another process, and several processes opening at once.

#![allow(clippy::unwrap_used, clippy::expect_used)] // clippy.toml covers #[test] functions, not helpers.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flightlog_core::discover::{Roots, discover};
use flightlog_core::index::{Index, SessionFilter, SessionSummary};
use sqlx::{ConnectOptions, Executor};

fn fixture_copy() -> tempfile::TempDir {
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
    dir
}

async fn sessions(index: &Index) -> Vec<SessionSummary> {
    let mut s = index
        .list_sessions(&SessionFilter::default(), false)
        .await
        .unwrap();
    s.sort_by(|a, b| a.id.cmp(&b.id));
    s
}

fn ids(s: &[SessionSummary]) -> Vec<&str> {
    s.iter().map(|s| s.id.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_interrupted_first_index_hides_no_session() {
    let dir = fixture_copy();
    let files = discover(&Roots::under(dir.path()));
    let db = dir.path().join("index.db");

    let index = Arc::new(Index::open(&db).await.unwrap());
    let task = {
        let index = Arc::clone(&index);
        let files = files.clone();
        tokio::spawn(async move {
            index
                .ingest_all(&files, |done, _| assert!(done < 3, "interrupted"))
                .await
        })
    };
    assert!(task.await.is_err(), "the index run stops after three files");
    drop(index);

    // The three sessions read before the stop show at once.
    let index = Index::open(&db).await.unwrap();
    let early = sessions(&index).await;
    let read: Vec<String> = files[..3].iter().map(|f| f.session_id.clone()).collect();
    let mut read: Vec<&str> = read.iter().map(String::as_str).collect();
    read.sort_unstable();
    assert_eq!(ids(&early), read);

    // The next run finishes the rest, and every session matches a clean run.
    index.ingest_all(&files, |_, _| {}).await.unwrap();
    let fresh = Index::in_memory().await.unwrap();
    fresh.ingest_all(&files, |_, _| {}).await.unwrap();
    assert_eq!(sessions(&index).await, sessions(&fresh).await);
    assert_eq!(sessions(&index).await.len(), 4);
}

#[tokio::test]
async fn opening_an_index_does_not_wait_for_another_writer() {
    let dir = fixture_copy();
    let db = dir.path().join("index.db");
    let index = Index::open(&db).await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();
    drop(index);

    // Another process is in the middle of a write.
    let mut other = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&db)
        .connect()
        .await
        .unwrap();
    other.execute("BEGIN IMMEDIATE").await.unwrap();

    // Well under the 10 s busy timeout, with room for a slow runner.
    let opened = tokio::time::timeout(Duration::from_secs(8), Index::open(&db)).await;
    let index = opened.expect("open waited for the writer").unwrap();
    assert_eq!(sessions(&index).await.len(), 4);
    other.execute("ROLLBACK").await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn processes_opening_a_new_index_at_once_all_succeed() {
    for _ in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("index.db");
        let opens: Vec<_> = (0..6)
            .map(|_| {
                let db = db.clone();
                tokio::spawn(async move { Index::open(&db).await.map(drop) })
            })
            .collect();
        for o in opens {
            o.await.unwrap().unwrap();
        }
    }
}

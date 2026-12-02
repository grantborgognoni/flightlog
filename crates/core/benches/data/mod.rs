//! The data set the search and first-scan benchmarks share: the synthetic
//! demo of seeds 1 to 440 written into one directory, about a million
//! events. It is built once under `target/bench-data` and reused.
//! `FLIGHTLOG_BENCH_DATA` moves it. Delete the directory to rebuild it.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use flightlog_core::discover::{Roots, discover};
use flightlog_core::index::Index;
use flightlog_synth as synth;

const DAYS: u32 = 30;
const SEEDS: u64 = 440;
const DONE: &str = "complete";

/// Where the data set lives.
pub fn root() -> PathBuf {
    std::env::var_os("FLIGHTLOG_BENCH_DATA").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bench-data"),
        PathBuf::from,
    )
}

/// The log directory, with `claude` and `codex` inside. Written on first use.
pub fn logs() -> PathBuf {
    let dir = root().join("logs");
    if dir.join(DONE).exists() {
        return dir;
    }
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("remove partial logs");
    }
    eprintln!("writing {SEEDS} demo data sets to {}", dir.display());
    let start = Instant::now();
    let mut sessions = 0;
    for seed in 1..=SEEDS {
        sessions += synth::write_demo(&dir, synth::DEMO_EPOCH_MS, DAYS, seed).expect("write demo");
    }
    std::fs::write(dir.join(DONE), "").expect("mark logs complete");
    eprintln!("wrote {sessions} sessions in {:.0?}", start.elapsed());
    dir
}

/// The log files a first scan reads.
pub fn files(logs: &Path) -> Vec<flightlog_core::discover::SessionFile> {
    discover(&Roots::under(logs))
}

/// An index of [`logs`], built on first use.
pub async fn index() -> Index {
    let logs = logs();
    let path = root().join("index").join("index.db");
    let done = root().join("index").join(DONE);
    if !done.exists() {
        if let Some(dir) = path.parent()
            && dir.exists()
        {
            std::fs::remove_dir_all(dir).expect("remove partial index");
        }
        eprintln!("indexing {}", logs.display());
        let start = Instant::now();
        let index = Index::open(&path).await.expect("open index");
        index
            .ingest_all(&files(&logs), |_, _| {})
            .await
            .expect("index logs");
        drop(index);
        std::fs::write(&done, "").expect("mark index complete");
        eprintln!("indexed in {:.0?}", start.elapsed());
    }
    Index::open(&path).await.expect("open index")
}

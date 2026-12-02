//! Times a first scan: indexing about a million events into a new index,
//! as the app does on first launch.
//!
//! Run with:
//!
//! ```sh
//! cargo run --release -p flightlog-core --example first_scan [runs]
//! ```
//!
//! The first run writes the data set, which takes a few minutes, and later
//! runs reuse it (see `benches/data/mod.rs`). Each run indexes into a new
//! temporary directory and prints its wall time.

#![allow(clippy::expect_used)]

#[allow(dead_code)] // The search bench uses the rest.
#[path = "../benches/data/mod.rs"]
mod data;

use std::time::Instant;

use flightlog_core::index::Index;

#[tokio::main]
async fn main() {
    let runs: usize = std::env::args()
        .nth(1)
        .map_or(1, |a| a.parse().expect("runs is a number"));
    let logs = data::logs();
    for run in 1..=runs {
        let dir = tempfile::tempdir().expect("temp dir");
        let start = Instant::now();
        let index = Index::open(&dir.path().join("index.db"))
            .await
            .expect("open index");
        let files = data::files(&logs);
        index
            .ingest_all(&files, |_, _| {})
            .await
            .expect("index logs");
        let elapsed = start.elapsed();
        let stats = index.stats().await.expect("stats");
        println!(
            "run {run}: {} files, {} sessions, {} events in {:.1} s",
            files.len(),
            stats.sessions,
            stats.events,
            elapsed.as_secs_f64()
        );
    }
}

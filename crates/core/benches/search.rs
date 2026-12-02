//! Full-text search over an index of about a million events.
//!
//! Run with:
//!
//! ```sh
//! cargo bench -p flightlog-core --bench search
//! ```
//!
//! The first run writes the data set and indexes it, which takes a few
//! minutes. Later runs reuse both (see `data/mod.rs`). The median of each
//! query is in `target/criterion/search/<query>/new/estimates.json`.

#![allow(clippy::expect_used)]

mod data;

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};

/// The app asks for this many hits.
const LIMIT: u32 = 200;
const QUERIES: [&str; 4] = ["cargo test", "error", "footnote", "timeout"];

fn search(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let index = rt.block_on(data::index());
    let stats = rt.block_on(index.stats()).expect("stats");
    eprintln!(
        "index: {} sessions, {} events",
        stats.sessions, stats.events
    );

    let mut group = c.benchmark_group("search");
    group.sample_size(30);
    for q in QUERIES {
        let r = rt
            .block_on(index.search_results(q, LIMIT, false))
            .expect("search");
        eprintln!("{q:?}: {} of {} sessions", r.hits.len(), r.sessions);
        group.bench_function(q, |b| {
            b.iter(|| {
                rt.block_on(index.search(black_box(q), LIMIT, false))
                    .expect("search")
            })
        });
    }
    group.finish();
}

criterion_group!(benches, search);
criterion_main!(benches);

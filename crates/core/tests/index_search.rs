//! Indexes the fixture tree, then checks sessions, search, the timeline,
//! file edits, usage and incremental re-reads.

#![allow(clippy::unwrap_used, clippy::expect_used)] // clippy.toml covers #[test] functions, not helpers.

mod common;

use std::io::Write;

use flightlog_core::discover::{Roots, discover};
use flightlog_core::index::{Index, Outcome, RowKind, SessionFilter, TimelineDelta, TimelineRow};

async fn indexed() -> Index {
    let index = Index::in_memory().await.unwrap();
    let files = discover(&Roots::under(&common::fixtures()));
    assert_eq!(files.len(), 5);
    index.ingest_all(&files, |_, _| {}).await.unwrap();
    index
}

const MAIN: &str = "claude_code:11111111-1111-4111-8111-111111111111";
const CODEX: &str = "codex:33333333-3333-4333-8333-333333333333";

#[tokio::test]
async fn indexes_every_session() {
    let index = indexed().await;
    let sessions = index
        .list_sessions(&SessionFilter::default(), false)
        .await
        .unwrap();
    assert_eq!(sessions.len(), 4);

    let main = index.session(MAIN, false).await.unwrap();
    assert_eq!(main.title, "Ignore punctuation in wordcount");
    assert_eq!(main.project, "tinyproj");
    assert_eq!(main.format_version.as_deref(), Some("2.1.300"));
    assert_eq!(main.subagents, 1);
    assert_eq!(main.files_touched, 1);
    assert_eq!(main.test_fail, 1);
    assert_eq!(main.outcome, Outcome::Interrupted);
    assert_eq!(main.model.as_deref(), Some("claude-opus-5-5"));
    // msg_A appears on two lines with output 40 then 95. Only the larger counts.
    // Main: 95 + 120 + 80 + 60 + 30. Subagent: 40 + 25.
    assert_eq!(main.output_tokens, 95 + 120 + 80 + 60 + 30 + 40 + 25);
    // Opus 5.5 at 4 / 20 / 0.20 / 5 per million: 11 in, 385 out, 81,300 cache
    // read, 1,950 cache write. Haiku 5.5 at 0.10 / 0.50 / 0.01 / 0.125: 9 in,
    // 65 out, 3,000 read, 3,200 write.
    let opus = 11.0 * 4.0 + 385.0 * 20.0 + 81_300.0 * 0.2 + 1_950.0 * 5.0;
    let haiku = 9.0 * 0.1 + 65.0 * 0.5 + 3_000.0 * 0.01 + 3_200.0 * 0.125;
    assert!(
        (main.cost_usd - (opus + haiku) / 1e6).abs() < 1e-12,
        "{}",
        main.cost_usd
    );

    let codex = index.session(CODEX, false).await.unwrap();
    assert_eq!(codex.project, "gokv");
    assert_eq!(codex.test_pass, 1);
    assert_eq!(codex.files_touched, 2);
    assert_eq!(codex.outcome, Outcome::Completed);
    // Two distinct token_count totals; the repeated one adds nothing.
    assert_eq!(codex.output_tokens, 400);
    assert_eq!(codex.cache_read_tokens, 14_000);
    assert_eq!(codex.input_tokens, 3_000);
    // GPT-5 Codex at 1.25 in, 10 out, 0.125 cache read.
    let want = (3_000.0 * 1.25 + 400.0 * 10.0 + 14_000.0 * 0.125) / 1e6;
    assert!((codex.cost_usd - want).abs() < 1e-12, "{}", codex.cost_usd);
}

#[tokio::test]
async fn search_finds_prompts_tool_output_and_edits() {
    let index = indexed().await;
    let hits = index.search("punctuation", 10, false).await.unwrap();
    // The prompt, the thinking and the reply all match; they come back as one row.
    let main = hits.iter().find(|h| h.session_id == MAIN).unwrap();
    assert!(main.more >= 2);

    let hits = index.search("findall", 10, false).await.unwrap();
    assert!(
        hits.iter()
            .any(|h| h.kind == RowKind::Tool && h.label == "Edit")
    );

    // A tool call reads as its summary, not its raw input.
    let hits = index.search("pytest", 10, false).await.unwrap();
    let call = hits.iter().find(|h| h.session_id == MAIN).unwrap();
    assert_eq!((call.kind, call.label.as_str()), (RowKind::Tool, "Bash"));
    assert_eq!(call.snippet, "python -m \u{E000}pytest\u{E001} -q");
    // A prompt has the label the timeline gives it.
    let hits = index.search("Run tests", 10, false).await.unwrap();
    let prompt = hits.iter().find(|h| h.session_id == MAIN).unwrap();
    assert_eq!(
        (prompt.kind, prompt.label.as_str()),
        (RowKind::Prompt, "You")
    );

    let hits = index.search("go test", 10, false).await.unwrap();
    assert!(hits.iter().any(|h| h.session_id == CODEX));

    // A prefix matches, and FTS syntax in the query is treated as text.
    let ids = |hits: Vec<flightlog_core::index::SearchHit>| -> Vec<(String, u32)> {
        hits.into_iter().map(|h| (h.session_id, h.seq)).collect()
    };
    let prefix = ids(index.search("tokeni", 10, false).await.unwrap());
    assert_eq!(
        prefix,
        ids(index.search("tokenize", 10, false).await.unwrap())
    );
    assert!(!prefix.is_empty());
    let plain = ids(index.search("punctuation in", 10, false).await.unwrap());
    assert!(!plain.is_empty());
    assert_eq!(
        ids(index
            .search("punctuation) IN \"*", 10, false)
            .await
            .unwrap()),
        plain
    );
    assert!(
        index
            .search("NEAR( OR \"", 10, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(index.search("\" \" *", 10, false).await.unwrap().is_empty());
}

#[test]
fn search_never_fails_on_any_text() {
    use proptest::prelude::*;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let index = rt.block_on(indexed());
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(300));
    let text = prop_oneof![
        any::<String>(),
        proptest::collection::vec(
            prop_oneof![
                Just("\"".to_string()),
                Just("*".to_string()),
                Just("(".to_string()),
                Just(")".to_string()),
                Just(":".to_string()),
                Just("^".to_string()),
                Just("NEAR".to_string()),
                Just("OR".to_string()),
                Just("AND".to_string()),
                Just("NOT".to_string()),
                Just(" ".to_string()),
                "[a-z]{1,6}",
            ],
            0..10
        )
        .prop_map(|parts| parts.concat()),
    ];
    runner
        .run(&text, |q| {
            let r = rt.block_on(index.search(&q, 5, false));
            prop_assert!(r.is_ok(), "{q:?}: {r:?}");
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn timeline_nests_the_subagent_under_its_call() {
    let index = indexed().await;
    let rows = index.timeline(MAIN, false).await.unwrap();
    let agent = rows.iter().position(|r| r.kind == RowKind::Agent).unwrap();
    assert_eq!(rows[agent].depth, 0);
    assert_eq!(rows[agent + 1].depth, 1);
    assert_eq!(rows[agent + 1].kind, RowKind::Prompt);
    let grep = rows.iter().find(|r| r.label == "Grep").unwrap();
    assert_eq!(grep.depth, 1);
    assert_eq!(grep.duration_ms, Some(300));

    let edit = rows.iter().find(|r| r.label == "Edit").unwrap();
    assert_eq!((edit.diff_added, edit.diff_removed), (1, 1));

    let bash = rows.iter().find(|r| r.label == "Bash").unwrap();
    assert_eq!(bash.test, Some(flightlog_core::testrun::TestStatus::Fail));

    let detail = index.event_detail(MAIN, edit.seq, false).await.unwrap();
    assert_eq!(detail.edits.len(), 1);
    assert_eq!(detail.edits[0].path, "wordcount.py");
}

#[tokio::test]
async fn edits_come_in_order() {
    let index = indexed().await;
    let edits = index.edits(CODEX, false).await.unwrap();
    let paths: Vec<&str> = edits.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, vec!["store.go", "store_test.go"]);
}

/// The local date of an RFC 3339 time, as `DayUsage.day` and the day filter use.
fn local_day(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .unwrap()
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d")
        .to_string()
}

#[tokio::test]
async fn usage_report_groups_by_model_and_project() {
    let index = indexed().await;
    let report = index.usage_report(None).await.unwrap();
    let named = |v: &[flightlog_core::index::NamedUsage]| -> Vec<(String, i64, i64, i64)> {
        v.iter()
            .map(|n| (n.name.clone(), n.sessions, n.totals.input, n.totals.output))
            .collect()
    };
    // Most expensive first.
    assert_eq!(
        named(&report.by_model),
        vec![
            ("claude-opus-5-5".into(), 1, 11, 385),
            ("gpt-5-codex".into(), 1, 3_000, 400),
            ("claude-haiku-5-5".into(), 1, 9, 65),
            ("claude-sonnet-5-5".into(), 1, 10, 8),
        ]
    );
    assert_eq!(
        named(&report.by_project),
        vec![
            ("tinyproj".into(), 2, 30, 458),
            ("gokv".into(), 1, 3_000, 400),
        ]
    );
    let t = &report.totals;
    assert_eq!(
        (t.input, t.output, t.cache_read, t.cache_write),
        (3_030, 858, 98_300, 5_150)
    );
    // Opus 33,754, Codex 9,500, Haiku 463.4 and Sonnet 100 millionths of a dollar.
    assert!((t.cost_usd - 0.043_817_4).abs() < 1e-12, "{}", t.cost_usd);
    assert!((report.cache_hit_share - 98_300.0 / (3_030.0 + 98_300.0 + 5_150.0)).abs() < 1e-12);
    assert!(report.unpriced_models.is_empty());

    // Output by local day: every Claude main and Codex response, then the
    // Sonnet one a day later.
    let mut want: std::collections::BTreeMap<String, i64> = Default::default();
    for (ts, out) in [
        ("2026-01-15T10:00:04Z", 95 + 120 + 80 + 60 + 30),
        ("2026-01-15T10:00:15Z", 40 + 25),
        ("2026-01-15T11:00:05Z", 120),
        ("2026-01-15T11:00:10Z", 280),
        ("2026-01-16T09:00:02Z", 8),
    ] {
        *want.entry(local_day(ts)).or_default() += out;
    }
    let got: std::collections::BTreeMap<String, i64> = report
        .days
        .iter()
        .map(|d| (d.day.clone(), d.totals.output))
        .collect();
    assert_eq!(got, want);
}

#[tokio::test]
async fn usage_report_starts_at_the_given_time() {
    let index = indexed().await;
    let ms = |s: &str| {
        chrono::DateTime::parse_from_rfc3339(s)
            .unwrap()
            .timestamp_millis()
    };
    // Codex reports at 11:00:05 and 11:00:10; Claude's usage is earlier.
    let report = index
        .usage_report(Some(ms("2026-01-15T11:00:05Z")))
        .await
        .unwrap();
    let models: Vec<&str> = report.by_model.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(models, vec!["gpt-5-codex", "claude-sonnet-5-5"]);
    assert_eq!(report.totals.output, 400 + 8);

    let later = index
        .usage_report(Some(ms("2026-01-15T11:00:06Z")))
        .await
        .unwrap();
    assert_eq!(later.totals.output, 400 - 120 + 8);
    let none = index.usage_report(Some(i64::MAX)).await.unwrap();
    assert!(none.days.is_empty());
    assert_eq!(none.totals.output, 0);
}

#[tokio::test]
async fn reingest_reads_only_appended_lines() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-tinyproj");
    std::fs::create_dir_all(&project).unwrap();
    let path = project.join("11111111-1111-4111-8111-111111111111.jsonl");
    std::fs::write(&path, common::read(common::CLAUDE_MAIN)).unwrap();

    let index = Index::in_memory().await.unwrap();
    let roots = Roots::under(dir.path());
    let files = discover(&roots);
    let first = index.ingest(&files[0]).await.unwrap();
    assert!(first.new_events > 10);
    assert_eq!(index.ingest(&files[0]).await.unwrap().new_events, 0);

    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    // A partial line is held back until its newline arrives.
    write!(f, r#"{{"type":"user","sessionId":"11111111-1111-4111-8111-111111111111","message":{{"role":"user","content":"one more"#).unwrap();
    f.flush().unwrap();
    assert_eq!(index.ingest(&files[0]).await.unwrap().new_events, 0);
    writeln!(
        f,
        r#" thing"}},"uuid":"u-100","timestamp":"2026-01-15T10:05:00.000Z"}}"#
    )
    .unwrap();
    f.flush().unwrap();
    assert_eq!(index.ingest(&files[0]).await.unwrap().new_events, 1);

    let hits = index.search("one more thing", 5, false).await.unwrap();
    assert_eq!(hits.len(), 1);

    // A file that shrinks was replaced. It is read again from the start.
    std::fs::write(&path, common::read(common::CLAUDE_UNKNOWN)).unwrap();
    let report = index.ingest(&files[0]).await.unwrap();
    assert!(report.reset);

    // Nothing from the old content survives: the index equals a fresh one.
    assert!(
        index
            .search("one more thing", 5, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        index
            .search("punctuation", 5, false)
            .await
            .unwrap()
            .is_empty()
    );
    let fresh = Index::in_memory().await.unwrap();
    fresh.ingest(&files[0]).await.unwrap();
    let sid = &files[0].session_id;
    assert_eq!(
        index.timeline(sid, false).await.unwrap(),
        fresh.timeline(sid, false).await.unwrap()
    );
    let (got, want) = (
        index.session(sid, false).await.unwrap(),
        fresh.session(sid, false).await.unwrap(),
    );
    assert_eq!(got.event_count, want.event_count);
    assert_eq!(got.title, want.title);
    assert_eq!(got, want);
    assert_eq!(
        index.stats().await.unwrap().events,
        fresh.stats().await.unwrap().events
    );
}

#[tokio::test]
async fn secrets_are_masked_unless_revealed() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let secret = format!("{}{}", "AKIA", "Q7ZTQ7ZTQ7ZTQ7ZT");
    let line = serde_json::json!({
        "type": "user", "sessionId": "s1", "cwd": "/home/dev/x", "uuid": "u1",
        "timestamp": "2026-01-01T00:00:00Z",
        "message": {"role": "user", "content": format!("deploy with {secret}")}
    });
    std::fs::write(project.join("s1.jsonl"), format!("{line}\n")).unwrap();
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();

    let masked = index.timeline("claude_code:s1", false).await.unwrap();
    assert!(!masked[0].text.contains(&secret));
    let revealed = index.timeline("claude_code:s1", true).await.unwrap();
    assert!(revealed[0].text.contains(&secret));
    let detail = index
        .event_detail("claude_code:s1", masked[0].seq, false)
        .await
        .unwrap();
    assert!(detail.redacted);
}

/// A session read in two steps, as live updates see it: the timeline after
/// the first step, the delta since then, the timeline after the second
/// step, and the last seq of the first step.
async fn live_scenario(
    agent_tail: &str,
) -> (
    Index,
    Vec<TimelineRow>,
    TimelineDelta,
    Vec<TimelineRow>,
    u32,
) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-tinyproj");
    let sub = project
        .join("11111111-1111-4111-8111-111111111111")
        .join("subagents");
    std::fs::create_dir_all(&sub).unwrap();
    let main = project.join("11111111-1111-4111-8111-111111111111.jsonl");
    let agent = sub.join("agent-a1b2c3.jsonl");
    std::fs::copy(
        common::fixtures()
            .join(common::CLAUDE_AGENT)
            .with_extension("meta.json"),
        sub.join("agent-a1b2c3.meta.json"),
    )
    .unwrap();
    let main_text = String::from_utf8(common::read(common::CLAUDE_MAIN)).unwrap();
    let agent_text = String::from_utf8(common::read(common::CLAUDE_AGENT)).unwrap();
    let main_lines: Vec<&str> = main_text.lines().collect();
    let agent_lines: Vec<&str> = agent_text.lines().collect();

    // First: the main thread up to the agent launch, and half the subagent.
    std::fs::write(&main, main_lines[..9].join("\n") + "\n").unwrap();
    std::fs::write(&agent, agent_lines[..2].join("\n") + "\n").unwrap();
    let index = Index::in_memory().await.unwrap();
    let roots = Roots::under(dir.path());
    for f in discover(&roots) {
        index.ingest(&f).await.unwrap();
    }
    let before = index.timeline(MAIN, false).await.unwrap();
    let last = before.iter().map(|r| r.seq).max().unwrap();

    // Then the rest of both files arrives.
    std::fs::write(&main, main_text.clone()).unwrap();
    std::fs::write(&agent, agent_text.clone() + agent_tail).unwrap();
    for f in discover(&roots) {
        index.ingest(&f).await.unwrap();
    }
    let after = index.timeline(MAIN, false).await.unwrap();
    let delta = index.timeline_since(MAIN, last, false).await.unwrap();
    (index, before, delta, after, last)
}

#[tokio::test]
async fn live_updates_return_only_new_and_changed_rows() {
    let (index, _, delta, after, last) = live_scenario("").await;

    let expected_new: Vec<u32> = after
        .iter()
        .filter(|r| r.seq > last)
        .map(|r| r.seq)
        .collect();
    let got_new: Vec<u32> = delta.added.iter().map(|r| r.seq).collect();
    assert_eq!(got_new, expected_new);
    for r in delta.added.iter().chain(&delta.changed) {
        let full = after.iter().find(|a| a.seq == r.seq).unwrap();
        assert_eq!(r, full, "row {}", r.seq);
    }
    // The agent call was pending and now has its result.
    let call = delta
        .changed
        .iter()
        .find(|r| r.kind == RowKind::Agent)
        .unwrap();
    assert_eq!(call.status, flightlog_core::index::RowStatus::Ok);
    // New subagent rows point at the call they nest under.
    assert!(delta.added.iter().any(|r| r.parent_seq == Some(call.seq)));
    // The last stored event, which can be one the timeline doesn't show.
    let newest = index.events(MAIN).await.unwrap().last().unwrap().seq;
    assert!(newest > last);
    assert_eq!(delta.last_seq, newest);

    // Nothing new: no rows, and the position stays where it was.
    let empty = index.timeline_since(MAIN, newest, false).await.unwrap();
    assert!(empty.added.is_empty() && empty.changed.is_empty());
    assert_eq!(empty.last_seq, newest);
}

#[tokio::test]
async fn live_updates_move_past_a_trailing_hidden_event() {
    // The subagent's log is read last. The end of its turn is stored but not shown.
    let tail = r#"{"type":"system","subtype":"turn_duration","durationMs":1200,"isSidechain":true,"agentId":"a1b2c3","sessionId":"11111111-1111-4111-8111-111111111111","timestamp":"2026-01-05T10:20:00.000Z"}"#;
    let (index, _, delta, _, _) = live_scenario(&(tail.to_string() + "\n")).await;
    let newest = index.events(MAIN).await.unwrap().last().unwrap().seq;
    assert_eq!(delta.last_seq, newest);
    assert!(!delta.added.is_empty());
    assert!(delta.added.iter().all(|r| r.seq < delta.last_seq));
}

/// `src/lib/fixtures/timeline-delta.json` holds the live scenario. The
/// frontend checks that merging the delta into `before` gives `after`.
/// When the file is stale this test rewrites it and fails; commit the result.
#[tokio::test]
async fn live_delta_fixture_is_current() {
    let (_, before, delta, after, _) = live_scenario("").await;
    let json = serde_json::to_string_pretty(&serde_json::json!({
        "before": before,
        "delta": delta,
        "after": after,
    }))
    .unwrap()
        + "\n";
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/lib/fixtures/timeline-delta.json");
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    if committed != json {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &json).unwrap();
        panic!(
            "{} was stale and has been rewritten. Commit it.",
            path.display()
        );
    }
}

#[tokio::test]
async fn search_returns_one_row_per_session_best_first() {
    let index = indexed().await;
    let hits = index.search("tokenize", 10, false).await.unwrap();
    let mut ids: Vec<&str> = hits.iter().map(|h| h.session_id.as_str()).collect();
    let total = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), total, "one row per session");
    let main = hits.iter().find(|h| h.session_id == MAIN).unwrap();
    assert!(main.more > 0, "other matches in the session are counted");
    // Paths inside the project are shown relative to it.
    let hits = index.search("findall", 10, false).await.unwrap();
    assert!(
        hits[0].snippet.contains("wordcount.py"),
        "{}",
        hits[0].snippet
    );
    assert!(!hits[0].snippet.contains("/home/dev/tinyproj/"));
}

#[tokio::test]
async fn sessions_sort_filter_and_count() {
    use flightlog_core::index::SessionSort;
    let index = indexed().await;
    let by_cost = SessionFilter {
        sort: Some(SessionSort::Cost),
        ..Default::default()
    };
    let s = index.list_sessions(&by_cost, false).await.unwrap();
    assert!(s.windows(2).all(|w| w[0].cost_usd >= w[1].cost_usd));
    let asc = SessionFilter {
        sort: Some(SessionSort::Cost),
        descending: Some(false),
        ..Default::default()
    };
    let s = index.list_sessions(&asc, false).await.unwrap();
    assert!(s.windows(2).all(|w| w[0].cost_usd <= w[1].cost_usd));

    let haiku = SessionFilter {
        model: Some("claude-haiku-5-5".into()),
        ..Default::default()
    };
    let s = index.list_sessions(&haiku, false).await.unwrap();
    assert_eq!(
        s.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
        vec![MAIN]
    );

    // Sessions with usage on a local day. Claude's and Codex's responses on
    // the 15th fall within an hour of each other. A zone can split them.
    const OTHER: &str = "claude_code:22222222-2222-4222-8222-222222222222";
    let usage = [
        (MAIN, "2026-01-15T10:00:03Z"),
        (MAIN, "2026-01-15T10:00:37Z"),
        (CODEX, "2026-01-15T11:00:05Z"),
        (CODEX, "2026-01-15T11:00:10Z"),
        (OTHER, "2026-01-16T09:00:02Z"),
    ];
    for (_, ts) in usage {
        let d = local_day(ts);
        let mut want: Vec<&str> = usage
            .iter()
            .filter(|(_, t)| local_day(t) == d)
            .map(|(id, _)| *id)
            .collect();
        want.sort_unstable();
        want.dedup();
        let day = SessionFilter {
            day: Some(d.clone()),
            ..Default::default()
        };
        let mut got: Vec<String> = index
            .list_sessions(&day, false)
            .await
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect();
        got.sort_unstable();
        assert_eq!(got, want, "{d}");
    }

    let f = index.facets().await.unwrap();
    assert!(f.projects.iter().any(|(p, n)| p == "tinyproj" && *n == 2));
    assert!(f.models.iter().any(|(m, _)| m == "gpt-5-codex"));

    // A Codex session without a title is named from its first prompt.
    let codex = index.session(CODEX, false).await.unwrap();
    assert_eq!(codex.title, "Add a Len method to Store and test it");
}

#[cfg(unix)]
#[tokio::test]
async fn index_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let dir = tempfile::tempdir().unwrap();
    let db_dir = dir.path().join("data").join("flightlog");
    let db = db_dir.join("index.db");
    let index = Index::open(&db).await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(&common::fixtures())), |_, _| {})
        .await
        .unwrap();
    assert_eq!(mode(&db_dir), 0o700);
    for name in ["index.db", "index.db-wal", "index.db-shm"] {
        assert_eq!(mode(&db_dir.join(name)), 0o600, "{name}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn an_existing_data_directory_is_tightened_on_open() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let dir = tempfile::tempdir().unwrap();
    let db_dir = dir.path().join("flightlog");
    std::fs::create_dir(&db_dir).unwrap();
    std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(Index::open(&db_dir.join("index.db")).await.unwrap());
    assert_eq!(mode(&db_dir), 0o700);

    // A shared directory chosen with FLIGHTLOG_DB keeps its mode.
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    std::fs::write(shared.join("notes.txt"), "x").unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
    drop(Index::open(&shared.join("index.db")).await.unwrap());
    assert_eq!(mode(&shared), 0o755);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_processes_ingesting_at_once_store_each_event_once() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-tinyproj");
    std::fs::create_dir_all(&project).unwrap();
    let path = project.join("11111111-1111-4111-8111-111111111111.jsonl");
    // A long log: both readers are parsing at the same time.
    let text = String::from_utf8(common::read(common::CLAUDE_MAIN)).unwrap();
    let mut long = String::new();
    for i in 0..300 {
        for (n, line) in text.lines().enumerate() {
            long.push_str(&line.replace("\"uuid\":\"", &format!("\"uuid\":\"{i}-{n}-")));
            long.push('\n');
        }
    }
    std::fs::write(&path, long).unwrap();
    let files = discover(&Roots::under(dir.path()));
    let db = dir.path().join("index.db");
    let a = Index::open(&db).await.unwrap();
    let b = Index::open(&db).await.unwrap();
    let (ra, rb) = tokio::join!(a.ingest(&files[0]), b.ingest(&files[0]));
    let total = ra.unwrap().new_events + rb.unwrap().new_events;

    let fresh = Index::in_memory().await.unwrap();
    let want = fresh.ingest(&files[0]).await.unwrap().new_events;
    assert_eq!(total, want);
    assert_eq!(a.stats().await.unwrap().events, want as i64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_processes_indexing_everything_at_once_both_finish() {
    let dir = tempfile::tempdir().unwrap();
    let now = flightlog_synth::DEMO_EPOCH_MS;
    flightlog_synth::write_demo(&dir.path().join("one"), now, 30, 7).unwrap();
    flightlog_synth::write_demo(&dir.path().join("two"), now, 30, 8).unwrap();
    let one = discover(&Roots::under(&dir.path().join("one")));
    let two = discover(&Roots::under(&dir.path().join("two")));
    let both: Vec<_> = two.iter().chain(&one).cloned().collect();
    let db = dir.path().join("index.db");
    let a = Index::open(&db).await.unwrap();
    let b = Index::open(&db).await.unwrap();
    // One process sums its sessions while the other is still writing.
    let (ra, rb) = tokio::join!(
        a.ingest_all(&one, |_, _| {}),
        b.ingest_all(&both, |_, _| {})
    );
    let total = ra.unwrap().new_events + rb.unwrap().new_events;

    let fresh = Index::in_memory().await.unwrap();
    let want = fresh.ingest_all(&both, |_, _| {}).await.unwrap().new_events;
    assert_eq!(total, want);
    let f = SessionFilter::default();
    let mut got = a.list_sessions(&f, false).await.unwrap();
    let mut expected = fresh.list_sessions(&f, false).await.unwrap();
    got.sort_by(|x, y| x.id.cmp(&y.id));
    expected.sort_by(|x, y| x.id.cmp(&y.id));
    assert_eq!(got, expected);
}

#[tokio::test]
async fn one_hour_cache_writes_are_priced_in_the_session_and_the_report() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let line = serde_json::json!({
        "type": "assistant", "sessionId": "s1", "cwd": "/home/dev/x", "uuid": "u1",
        "timestamp": "2026-01-01T00:00:00Z",
        "message": {
            "id": "m1", "model": "claude-opus-5-5",
            "content": [{"type": "text", "text": "done"}],
            "usage": {
                "input_tokens": 0, "output_tokens": 0, "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 1_000_000,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 600_000,
                    "ephemeral_1h_input_tokens": 400_000
                }
            }
        }
    });
    std::fs::write(project.join("s1.jsonl"), format!("{line}\n")).unwrap();
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();
    // Input is $4 per million: 5-minute writes cost 1.25x, 1-hour writes 2x.
    let want = 0.6 * 4.0 * 1.25 + 0.4 * 4.0 * 2.0;
    let s = index.session("claude_code:s1", false).await.unwrap();
    assert!((s.cost_usd - want).abs() < 1e-9, "{}", s.cost_usd);
    assert_eq!(s.cache_write_tokens, 1_000_000);
    let report = index.usage_report(None).await.unwrap();
    assert!((report.totals.cost_usd - want).abs() < 1e-9);
}

#[tokio::test]
async fn usage_from_an_unknown_model_is_counted_as_unpriced() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let line = |id: &str, model: &str, input: u64, output: u64| {
        serde_json::json!({
            "type": "assistant", "sessionId": "s1", "cwd": "/home/dev/x", "uuid": id,
            "timestamp": "2026-01-01T00:00:00Z",
            "message": {
                "id": id, "model": model,
                "content": [{"type": "text", "text": "done"}],
                "usage": {"input_tokens": input, "output_tokens": output}
            }
        })
    };
    let lines = [
        line("m1", "claude-opus-5-5", 1_000_000, 0),
        line("m2", "acme-coder-9", 300, 200),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(project.join("s1.jsonl"), text).unwrap();
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();

    // Only the priced model counts toward cost: a million input tokens at $4.
    let s = index.session("claude_code:s1", false).await.unwrap();
    assert_eq!(s.unpriced_tokens, 500);
    assert!((s.cost_usd - 4.0).abs() < 1e-9, "{}", s.cost_usd);
    let report = index.usage_report(None).await.unwrap();
    assert_eq!(report.unpriced_models, vec!["acme-coder-9".to_string()]);
    assert!((report.totals.cost_usd - 4.0).abs() < 1e-9);
    assert_eq!(report.totals.input, 1_000_300);
}

/// Writes a Claude session of `n` prompts that each contain `word`, one
/// minute apart from `start`.
fn prompts_session(dir: &std::path::Path, id: &str, word: &str, n: usize, start: i64) {
    let project = dir.join("claude").join("-home-dev-x");
    std::fs::create_dir_all(&project).unwrap();
    let mut text = String::new();
    for i in 0..n {
        let ts = chrono::DateTime::from_timestamp(start + i as i64 * 60, 0).unwrap();
        let line = serde_json::json!({
            "type": "user", "sessionId": id, "cwd": "/home/dev/x", "uuid": format!("{id}-{i}"),
            "timestamp": ts.to_rfc3339(),
            "message": {"role": "user", "content": format!("{word} number {i}")}
        });
        text.push_str(&format!("{line}\n"));
    }
    std::fs::write(project.join(format!("{id}.jsonl")), text).unwrap();
}

#[tokio::test]
async fn search_keeps_a_session_whose_matches_are_all_older_than_many_others() {
    let dir = tempfile::tempdir().unwrap();
    prompts_session(dir.path(), "old", "zqterm", 3, 1_700_000_000);
    let index = Index::in_memory().await.unwrap();
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();
    prompts_session(dir.path(), "busy", "zqterm", 20_001, 1_800_000_000);
    index
        .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
        .await
        .unwrap();

    let hits = index.search("zqterm", 10, false).await.unwrap();
    let more = |id: &str| hits.iter().find(|h| h.session_id == id).map(|h| h.more);
    assert_eq!(more("claude_code:old"), Some(2));
    assert_eq!(more("claude_code:busy"), Some(20_000));

    // A limit below the number of matching sessions says how many match.
    let cut = index.search_results("zqterm", 1, false).await.unwrap();
    assert_eq!(cut.hits.len(), 1);
    assert_eq!(cut.sessions, 2);
}

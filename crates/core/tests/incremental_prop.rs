//! Parsing a file appended in arbitrary chunks gives the same events as
//! parsing it whole. So does stopping, saving the parser state, and resuming
//! from the saved offset, which is what happens across an app restart.

#![allow(clippy::unwrap_used, clippy::expect_used)] // clippy.toml covers #[test] functions, not helpers.

mod common;

use flightlog_core::incremental::{IncrementalParser, ParserState};
use flightlog_core::model::{Event, SourceKind};
use flightlog_synth as synth;
use proptest::prelude::*;

fn whole(kind: SourceKind, bytes: &[u8]) -> (Vec<Event>, ParserState) {
    let mut p = IncrementalParser::new(kind);
    let mut out = Vec::new();
    p.feed(bytes, &mut out);
    (out, p.into_state())
}

fn corpus() -> Vec<(SourceKind, Vec<u8>)> {
    let mut claude = Vec::new();
    for f in [
        common::CLAUDE_MAIN,
        common::CLAUDE_AGENT,
        common::CLAUDE_UNKNOWN,
    ] {
        claude.extend(common::read(f));
    }
    claude.extend(synth::large_claude_session(300, 3));
    let mut codex = common::read(common::CODEX_WRAPPED);
    codex.extend(common::read(common::CODEX_LEGACY));
    vec![(SourceKind::ClaudeCode, claude), (SourceKind::Codex, codex)]
}

/// Splits `bytes` at the given cut points, which may be in the middle of a
/// line or even of a UTF-8 character.
fn chunks<'a>(bytes: &'a [u8], cuts: &[usize]) -> Vec<&'a [u8]> {
    let mut points: Vec<usize> = cuts.iter().map(|c| c % (bytes.len() + 1)).collect();
    points.sort_unstable();
    points.dedup();
    let mut out = Vec::new();
    let mut last = 0;
    for p in points {
        out.push(&bytes[last..p]);
        last = p;
    }
    out.push(&bytes[last..]);
    out
}

/// The start of `x`'s debug form. Events in the corpus hold over 1 MiB of text.
fn brief(x: &impl std::fmt::Debug) -> String {
    let full = format!("{x:?}");
    match full.char_indices().nth(300) {
        Some((i, _)) => format!("{}... ({} bytes)", &full[..i], full.len()),
        None => full,
    }
}

/// Fails with the first differing event, not both lists.
fn same_events(got: &[Event], want: &[Event]) -> Result<(), TestCaseError> {
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        return Err(TestCaseError::fail(format!(
            "event {i} differs\n got: {}\nwant: {}",
            brief(&got[i]),
            brief(&want[i])
        )));
    }
    if got.len() != want.len() {
        return Err(TestCaseError::fail(format!(
            "{} events, want {}",
            got.len(),
            want.len()
        )));
    }
    Ok(())
}

/// Fails with the start of each state, not the whole of both.
fn same_state(got: &ParserState, want: &ParserState) -> Result<(), TestCaseError> {
    if got != want {
        return Err(TestCaseError::fail(format!(
            "state differs\n got: {}\nwant: {}",
            brief(got),
            brief(want)
        )));
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chunked_feeding_equals_whole_file(cuts in prop::collection::vec(any::<usize>(), 0..64)) {
        for (kind, bytes) in corpus() {
            let (expected, expected_state) = whole(kind, &bytes);
            let mut p = IncrementalParser::new(kind);
            let mut out = Vec::new();
            for c in chunks(&bytes, &cuts) {
                p.feed(c, &mut out);
            }
            same_events(&out, &expected)?;
            same_state(p.state(), &expected_state)?;
        }
    }

    #[test]
    fn resuming_from_saved_state_equals_whole_file(cut in any::<usize>()) {
        for (kind, bytes) in corpus() {
            let (expected, _) = whole(kind, &bytes);
            let cut = cut % (bytes.len() + 1);

            // First run: read up to `cut`, which may end mid-line.
            let mut p = IncrementalParser::new(kind);
            let mut out = Vec::new();
            p.feed(&bytes[..cut], &mut out);
            let saved = serde_json::to_string(p.state()).unwrap();

            // Second run: restore the state and read from the stored offset.
            let state: ParserState = serde_json::from_str(&saved).unwrap();
            let offset = usize::try_from(state.offset).unwrap();
            let mut p = IncrementalParser::from_state(state);
            p.feed(&bytes[offset..], &mut out);
            same_events(&out, &expected)?;
        }
    }
}

/// The corpus with every third line ending in CRLF, plus a line over 1 MiB
/// made of multibyte characters. Reads split both lines and characters.
fn file_corpus() -> Vec<(SourceKind, Vec<u8>)> {
    let big_text = "é🚀日".repeat(120_000);
    corpus()
        .into_iter()
        .map(|(kind, bytes)| {
            let big = match kind {
                SourceKind::ClaudeCode => serde_json::json!({
                    "type": "user", "sessionId": "11111111-1111-4111-8111-111111111111",
                    "uuid": "big-1", "timestamp": "2026-01-01T00:00:00Z",
                    "message": {"role": "user", "content": big_text}
                }),
                SourceKind::Codex => serde_json::json!({
                    "timestamp": "2026-01-15T11:00:00Z", "type": "response_item",
                    "payload": {"type": "message", "role": "user",
                        "content": [{"type": "input_text", "text": big_text}]}
                }),
            };
            let mut lines: Vec<Vec<u8>> = bytes
                .split(|&b| b == b'\n')
                .filter(|l| !l.is_empty())
                .map(<[u8]>::to_vec)
                .collect();
            let mid = lines.len() / 2;
            lines.insert(mid, big.to_string().into_bytes());
            let mut out = Vec::new();
            for (i, line) in lines.iter().enumerate() {
                out.extend_from_slice(line);
                out.extend_from_slice(if i % 3 == 0 { b"\r\n" } else { b"\n" });
            }
            assert!(out.len() > (1 << 20) + 1000);
            (kind, out)
        })
        .collect()
}

/// Appends `chunks` to a file one at a time and reads it after each append,
/// as the watcher does. `truncate_after` empties the file after that chunk,
/// as when a log is replaced. Returns the events read and the bytes on disk.
fn read_in_chunks(
    kind: SourceKind,
    chunks: &[&[u8]],
    truncate_after: Option<usize>,
) -> (Vec<Event>, ParserState, Vec<u8>) {
    use flightlog_core::incremental::ReadOutcome;
    use std::io::Write;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.jsonl");
    std::fs::write(&path, b"").unwrap();
    let mut p = IncrementalParser::new(kind);
    let mut out = Vec::new();
    let mut on_disk = Vec::new();
    let read = |p: &mut IncrementalParser, out: &mut Vec<Event>| {
        if p.read_file(&path, out).unwrap() == ReadOutcome::Truncated {
            *p = IncrementalParser::new(kind);
            out.clear();
            p.read_file(&path, out).unwrap();
        }
    };
    for (i, c) in chunks.iter().enumerate() {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(c).unwrap();
        drop(f);
        on_disk.extend_from_slice(c);
        read(&mut p, &mut out);
        if truncate_after == Some(i) {
            std::fs::write(&path, b"").unwrap();
            on_disk.clear();
            read(&mut p, &mut out);
        }
    }
    (out, p.into_state(), on_disk)
}

/// Byte offsets that fall inside a multibyte character.
fn inside_chars(bytes: &[u8]) -> Vec<usize> {
    (0..bytes.len())
        .filter(|&i| bytes[i] & 0xC0 == 0x80)
        .collect()
}

#[test]
fn reading_a_file_in_one_append_equals_whole_file() {
    for (kind, bytes) in file_corpus() {
        let (expected, expected_state) = whole(kind, &bytes);
        let (out, state, _) = read_in_chunks(kind, &[&bytes], None);
        same_events(&out, &expected).unwrap();
        same_state(&state, &expected_state).unwrap();
        assert_eq!(state.offset, bytes.len() as u64);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// Reading a file through `read_file` after each append gives the same
    /// events and offsets as parsing what ends up on disk in one pass.
    #[test]
    fn reading_a_growing_file_equals_whole_file(
        cuts in prop::collection::vec(any::<usize>(), 0..24),
        mid_char in any::<prop::sample::Index>(),
        truncate_after in prop::option::of(any::<prop::sample::Index>()),
    ) {
        for (kind, bytes) in file_corpus() {
            let mut cuts = cuts.clone();
            cuts.push(*mid_char.get(&inside_chars(&bytes)));
            let parts = chunks(&bytes, &cuts);
            let truncate_after = truncate_after.as_ref().map(|t| t.index(parts.len()));
            let (out, state, on_disk) = read_in_chunks(kind, &parts, truncate_after);
            let (expected, expected_state) = whole(kind, &on_disk);
            same_events(&out, &expected)?;
            same_state(&state, &expected_state)?;
            prop_assert_eq!(state.offset, on_disk.len() as u64);
        }
    }
}

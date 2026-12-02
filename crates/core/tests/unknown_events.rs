//! Unknown event types are counted and skipped. They never stop a parse.

mod common;

use flightlog_core::incremental::parse_all;
use flightlog_core::model::{EventKind, SourceKind};

#[test]
fn claude_unknown_types_are_counted_not_fatal() {
    let (events, stats) = parse_all(
        SourceKind::ClaudeCode,
        &common::read(common::CLAUDE_UNKNOWN),
    );

    assert_eq!(stats.unknown.get("hologram"), Some(&2));
    assert_eq!(stats.unknown.get("system:quantum_sync"), Some(&1));
    assert_eq!(stats.unknown.get("<missing type>"), Some(&1));
    assert_eq!(stats.malformed, 1);
    assert_eq!(stats.lines, 7);

    // The known lines around them still parse, including a text block that
    // sits next to a content block type this version doesn't know.
    assert!(
        events.iter().any(
            |e| matches!(&e.kind, EventKind::UserPrompt { text } if text.contains("hologram"))
        )
    );
    assert!(events.iter().any(|e| matches!(&e.kind, EventKind::AssistantText { text } if text.contains("counted and skipped"))));
}

#[test]
fn codex_unknown_types_are_counted_not_fatal() {
    let (events, stats) = parse_all(SourceKind::Codex, &common::read(common::CODEX_WRAPPED));
    assert_eq!(stats.unknown.get("event_msg:telepathy_update"), Some(&1));
    assert_eq!(stats.unknown.get("response_item:ghost_snapshot"), Some(&1));
    assert_eq!(stats.malformed, 0);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::TurnEnd { .. }))
    );
}

#[test]
fn arbitrary_garbage_never_panics() {
    let garbage: &[&[u8]] = &[
        b"{}\n",
        b"[]\n",
        b"null\n",
        b"{\"type\":123}\n",
        b"{\"type\":\"assistant\",\"message\":{\"content\":{\"weird\":true}}}\n",
        b"{\"type\":\"user\",\"message\":{\"content\":[1,2,{\"type\":\"tool_result\"}]}}\n",
        b"{\"type\":\"response_item\",\"payload\":\"text\"}\n",
        b"{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"info\":null}}\n",
        b"\xff\xfe\xfd\n",
    ];
    for kind in [SourceKind::ClaudeCode, SourceKind::Codex] {
        for g in garbage {
            let (_, stats) = parse_all(kind, g);
            assert_eq!(stats.lines, 1, "{kind:?} {}", String::from_utf8_lossy(g));
        }
    }
}

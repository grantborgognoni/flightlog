-- One row per session. Aggregates are recomputed after each ingest.
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    project TEXT NOT NULL DEFAULT '',
    cwd TEXT,
    title TEXT,
    first_prompt TEXT,
    git_branch TEXT,
    format_version TEXT,
    started_at INTEGER,
    ended_at INTEGER,
    model TEXT,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0,
    cache_read_tokens INTEGER NOT NULL DEFAULT 0,
    cache_write_tokens INTEGER NOT NULL DEFAULT 0,
    cost_usd REAL NOT NULL DEFAULT 0,
    unpriced_tokens INTEGER NOT NULL DEFAULT 0,
    event_count INTEGER NOT NULL DEFAULT 0,
    prompt_count INTEGER NOT NULL DEFAULT 0,
    tool_calls INTEGER NOT NULL DEFAULT 0,
    error_count INTEGER NOT NULL DEFAULT 0,
    files_touched INTEGER NOT NULL DEFAULT 0,
    test_pass INTEGER NOT NULL DEFAULT 0,
    test_fail INTEGER NOT NULL DEFAULT 0,
    subagents INTEGER NOT NULL DEFAULT 0,
    outcome TEXT NOT NULL DEFAULT 'unknown',
    -- Why the session ended as it did, such as the error text.
    outcome_detail TEXT,
    -- Set when the session's events changed after its totals were summed.
    dirty INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX sessions_started ON sessions (started_at DESC);

-- One row per log file, with the parser state needed to resume it.
CREATE TABLE log_files (
    path TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    agent_id TEXT,
    source TEXT NOT NULL,
    state TEXT NOT NULL,
    agent_parent_call TEXT,
    agent_description TEXT,
    agent_type TEXT,
    -- Set on the logs of a deleted session that still exist: the file's
    -- size when the session was deleted. Ingest skips the file until it grows.
    deleted_size INTEGER
);
CREATE INDEX log_files_session ON log_files (session_id);

CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    session_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    file TEXT NOT NULL,
    agent_id TEXT,
    ts INTEGER,
    kind TEXT NOT NULL,
    call_id TEXT,
    tool_name TEXT,
    is_error INTEGER NOT NULL DEFAULT 0,
    test_status TEXT,
    summary TEXT,
    body TEXT NOT NULL,
    UNIQUE (session_id, seq)
);
CREATE INDEX events_call ON events (session_id, call_id);
CREATE INDEX events_file ON events (file);
CREATE INDEX events_kind ON events (kind, session_id);
-- Search reads the session and time of every match. This index holds both,
-- so ranking never reads the event rows themselves.
CREATE INDEX events_hit ON events (id, session_id, ts);

-- Token usage per model response. A response spans several lines that
-- repeat its usage, so ingest keeps the largest value per message.
CREATE TABLE usage (
    session_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    file TEXT NOT NULL,
    model TEXT NOT NULL,
    ts INTEGER,
    input INTEGER NOT NULL,
    output INTEGER NOT NULL,
    cache_read INTEGER NOT NULL,
    cache_write INTEGER NOT NULL,
    -- The part of `cache_write` cached for one hour, which is priced higher.
    cache_write_1h INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, message_id)
);
CREATE INDEX usage_ts ON usage (ts);

-- Full-text search. The rowid is events.id.
CREATE VIRTUAL TABLE events_fts USING fts5 (body, tokenize = 'unicode61 remove_diacritics 2');
-- Deleting a row removes its terms from the search index at once.
INSERT INTO events_fts (events_fts, rank) VALUES ('secure-delete', 1);

-- Index-wide settings and flags, such as the price table costs were
-- computed with.
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

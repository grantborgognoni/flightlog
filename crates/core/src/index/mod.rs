//! The SQLite index: ingest from log files, then query.
//!
//! The index keeps a full copy of every session it reads, and keeps it when
//! the log is later deleted. Each log file's parser state is stored beside
//! its events. A restart resumes from the last byte read.

mod query;
mod types;

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{
    SqliteAutoVacuum, SqliteConnectOptions, SqliteExecutor, SqliteJournalMode, SqlitePoolOptions,
    SqliteRow, SqliteSynchronous,
};
use sqlx::{ConnectOptions, Connection, Executor, Row, Sqlite, SqlitePool, Transaction};
use tokio::sync::Mutex;

pub use query::{MARK_CLOSE, MARK_OPEN};
pub use types::*;

use crate::cost::{PriceTable, Tokens};
use crate::discover::{SessionFile, log_is_gone};
use crate::error::Result;
use crate::fs_private;
use crate::incremental::{IncrementalParser, PARSER_VERSION, ParserState, ReadOutcome};
use crate::model::{Event, EventKind, NoticeLevel, SourceKind};
use crate::redact::truncate_clear_of_secrets;
use crate::source::{is_shell_tool, shell_command};
use crate::testrun::{self, TestStatus};
use crate::timeline::preview;

/// Stored tool input and output are cut to this many bytes.
const MAX_STORED_CHARS: usize = 64 * 1024;
/// Text indexed for search is cut to this many characters per event.
const MAX_FTS_CHARS: usize = 16 * 1024;
/// File edits keep at most this many diff lines.
const MAX_DIFF_LINES: usize = 4000;
/// How long a write waits for another process's write to finish. Unit tests
/// use a short wait, so a test can outlast it.
const BUSY_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
/// How many times a file is read again after a busy database or a file
/// another program holds open, before it is skipped until the next pass.
const INGEST_RETRIES: u32 = 4;
/// How long a checkpoint waits for readers before it is left for later.
const CHECKPOINT_WAIT: Duration = Duration::from_millis(250);
/// Checkpoints tried again on close.
const CLOSE_TRIES: usize = 4;

/// Sessions whose totals are stale: changed by an ingest that stopped
/// before summing them.
const STALE_SESSIONS: &str = "SELECT id FROM sessions WHERE dirty = 1";

/// `meta` key set from a delete until its cleanup has emptied the
/// write-ahead log.
const PURGE_OWED: &str = "purge_owed";
/// `meta` key set when a re-read or a large delete removed rows from the
/// search index without secure delete. Their terms stay in older segments
/// until it is optimized.
const SEARCH_TEXT_LEFT: &str = "search_text_left";
/// A delete that removes more events than this skips secure delete in the
/// search index and leaves the terms for the cleanup's optimize. Secure
/// delete does its work at commit, holding the write lock for seconds on a
/// large session.
const SECURE_DELETE_MAX_ROWS: i64 = 500;

/// A log's stored parser state and, for a deleted session, its size then.
type StoredLog = Option<(String, Option<i64>)>;

/// What reading one log found, before anything is written.
enum LogRead {
    /// Nothing new to store.
    Nothing,
    Lines {
        events: Vec<Event>,
        /// The parser state after the read, as JSON.
        state: String,
        /// The file was read again from the start.
        reset: bool,
        /// The log belongs to a deleted session and grew.
        revived: bool,
    },
}

pub struct Index {
    pool: SqlitePool,
    /// Ingest assigns sequence numbers. Writes run one at a time.
    write: Arc<Mutex<()>>,
}

impl Index {
    async fn connect(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            fs_private::create_dir(dir)?;
            fs_private::tighten_db_dir(dir, path)?;
        }
        let is_new = std::fs::metadata(path).map_or(true, |m| m.len() == 0);
        // SQLite gives its side files the database's mode.
        fs_private::make_private(path)?;
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(BUSY_TIMEOUT);
        let mut setup = opts.clone();
        // Setting it on an existing database takes the write lock, so it is
        // set only on a new one.
        if is_new {
            setup = setup.auto_vacuum(SqliteAutoVacuum::Incremental);
        }
        use_wal(setup).await?;
        Self::with_options(opts, 4).await
    }

    /// Opens the index at `path` like [`Index::open`], without summing
    /// totals left stale. Call [`Index::refresh_totals`] next, for example
    /// in the background.
    pub async fn open_stale(path: &Path) -> Result<Self> {
        Self::connect(path).await
    }

    /// Opens or creates the index at `path` and runs migrations. The index
    /// holds log content. On Unix the database files are readable only by
    /// the owner, and so is its directory unless that holds other files.
    pub async fn open(path: &Path) -> Result<Self> {
        let index = Self::connect(path).await?;
        index.refresh_totals().await?;
        Ok(index)
    }

    /// An index that lives in memory, for tests.
    pub async fn in_memory() -> Result<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?;
        // Every connection to :memory: is its own database. Use one.
        let index = Self::with_options(opts, 1).await?;
        index.refresh_totals().await?;
        Ok(index)
    }

    async fn with_options(opts: SqliteConnectOptions, max: u32) -> Result<Self> {
        // Deleted rows are overwritten on disk, not only unlinked.
        let opts = opts.pragma("secure_delete", "ON");
        // An in-memory database disappears with its last connection, so
        // connections are never retired.
        let pool = SqlitePoolOptions::new()
            .max_connections(max)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(opts)
            .await?;
        migrate(&pool).await?;
        Ok(Index {
            pool,
            write: Arc::new(Mutex::new(())),
        })
    }

    /// Reprices every session when the price table changed, sums the
    /// sessions an earlier run left stale, and finishes a delete's cleanup
    /// that an earlier run left owed.
    pub async fn refresh_totals(&self) -> Result<()> {
        refresh_costs(&self.pool).await?;
        self.refresh_stale().await?;
        self.purge().await?;
        Ok(())
    }

    fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Reads whatever is new in `file` and adds it to the index.
    pub async fn ingest(&self, file: &SessionFile) -> Result<IngestReport> {
        self.ingest_with(file, true).await
    }

    /// Ingests one file. With `refresh` unset the session's totals are
    /// left stale, for a bulk load to sum once per session.
    async fn ingest_with(&self, file: &SessionFile, refresh: bool) -> Result<IngestReport> {
        let (mut report, others) = self.ingest_retrying(file, refresh).await?;
        // A deleted session came back. Its other logs are read again now.
        for other in others {
            match self.ingest_retrying(&other, refresh).await {
                Ok((r, _)) => report.new_events += r.new_events,
                Err(e) => tracing::warn!(path = %other.path.display(), error = %e, "skipping file"),
            }
        }
        Ok(report)
    }

    /// [`Self::ingest_one`], tried again with a growing wait while another
    /// writer holds the database past [`BUSY_TIMEOUT`] or another program
    /// holds the file. A failed try stores nothing, so the file is read again
    /// from where it was.
    async fn ingest_retrying(
        &self,
        file: &SessionFile,
        refresh: bool,
    ) -> Result<(IngestReport, Vec<SessionFile>)> {
        let mut wait = Duration::from_millis(100);
        let mut tries = 0;
        loop {
            match self.ingest_one(file, refresh).await {
                Err(e) if tries < INGEST_RETRIES && is_transient(&e) => {
                    tries += 1;
                    tracing::debug!(path = %file.path.display(), error = %e, "trying the file again");
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(2));
                }
                other => return other,
            }
        }
    }

    /// Ingests one file. Also returns the session's other logs when the
    /// file brought a deleted session back.
    async fn ingest_one(
        &self,
        file: &SessionFile,
        refresh: bool,
    ) -> Result<(IngestReport, Vec<SessionFile>)> {
        let _guard = self.write.lock().await;
        let path = file.path.to_string_lossy().to_string();
        let nothing = || IngestReport {
            session_id: file.session_id.clone(),
            new_events: 0,
            reset: false,
        };
        // The log is parsed before taking the write lock, which another
        // process may share. If that process stored the same log meanwhile,
        // it is read again. After a few tries it is read under the lock.
        let mut seen = stored_log(self.pool(), &path).await?;
        let mut tries = 0;
        let (tx, read) = loop {
            tries += 1;
            let early = if tries <= 3 {
                match read_log(file, seen.clone())? {
                    LogRead::Nothing => return Ok((nothing(), Vec::new())),
                    read => Some(read),
                }
            } else {
                None
            };
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let now = stored_log(&mut *tx, &path).await?;
            match early {
                Some(read) if now == seen => break (tx, read),
                Some(_) => seen = now,
                None => break (tx, read_log(file, now)?),
            }
        };
        let LogRead::Lines {
            events,
            state,
            reset,
            revived,
        } = read
        else {
            return Ok((nothing(), Vec::new()));
        };
        let flags = StoreFlags {
            reset,
            revived,
            refresh,
        };
        let (new_events, others) = store_log(tx, file, &path, events, state, flags).await?;
        Ok((
            IngestReport {
                session_id: file.session_id.clone(),
                new_events,
                reset,
            },
            others,
        ))
    }

    /// Deletes a session: its events, search text, usage and summary.
    ///
    /// A log of the session that still exists is not read again while it
    /// keeps its current size. If it grows, the agent is still writing the
    /// session. It then comes back in full, read from the start.
    ///
    /// Free pages and the write-ahead log are cleared afterwards. See
    /// [`Index::purge`].
    pub async fn delete_session(&self, id: &str) -> Result<DeleteCounts> {
        let counts = {
            let _guard = self.write.lock().await;
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let counts = delete_sessions(&mut tx, &[id.to_owned()]).await?;
            tx.commit().await?;
            counts
        };
        self.purge_after_delete(counts.sessions).await;
        Ok(counts)
    }

    /// Ids of sessions none of whose log files exist any more, oldest first.
    /// A log under a folder that is missing or can't be read is not gone.
    pub async fn sessions_with_missing_logs(&self) -> Result<Vec<String>> {
        let mut conn = self.pool.acquire().await?;
        missing_log_sessions(&mut conn).await
    }

    /// Deletes every session none of whose log files exist any more.
    pub async fn delete_sessions_with_missing_logs(&self) -> Result<DeleteCounts> {
        let total = {
            let _guard = self.write.lock().await;
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            let ids = missing_log_sessions(&mut tx).await?;
            let total = delete_sessions(&mut tx, &ids).await?;
            tx.commit().await?;
            total
        };
        self.purge_after_delete(total.sessions).await;
        Ok(total)
    }

    /// Runs the cleanup after a delete that removed `sessions`. A failure
    /// leaves it owed for [`Index::purge`] to finish later.
    async fn purge_after_delete(&self, sessions: i64) {
        if sessions > 0
            && let Err(e) = self.purge().await
        {
            tracing::warn!(error = %e, "could not clear deleted text");
        }
    }

    /// Finishes the cleanup a delete left owed, if any: removes search text
    /// that re-reads left behind, returns free pages to the system and
    /// empties the write-ahead log, so no older copy of a deleted page stays
    /// on disk. Holds the write lock throughout, so ingest waits rather than
    /// interleaving with it. Returns true when nothing is owed. False means a
    /// reader kept the write-ahead log in use. Call it again when idle.
    pub async fn purge(&self) -> Result<bool> {
        if get_meta(self.pool(), PURGE_OWED).await?.is_none() {
            return Ok(true);
        }
        let _guard = self.write.lock().await;
        let mut conn = self.pool.acquire().await?;
        if get_meta(&mut *conn, SEARCH_TEXT_LEFT).await?.is_some() {
            // Rewrites the search index as one segment, without deleted terms.
            conn.execute("INSERT INTO events_fts (events_fts) VALUES ('optimize')")
                .await?;
            clear_meta(&mut *conn, SEARCH_TEXT_LEFT).await?;
        }
        conn.execute("PRAGMA incremental_vacuum").await?;
        let clean = checkpoint(&mut conn).await?;
        if clean {
            clear_meta(&mut *conn, PURGE_OWED).await?;
        }
        Ok(clean)
    }

    /// Tries an owed cleanup a few times, then closes the database. Returns
    /// true when no deleted text is left.
    pub async fn close(&self) -> Result<bool> {
        let mut clean = self.purge().await;
        for _ in 0..CLOSE_TRIES {
            if !matches!(clean, Ok(false)) {
                break;
            }
            tokio::time::sleep(CHECKPOINT_WAIT).await;
            clean = self.purge().await;
        }
        self.pool.close().await;
        clean
    }

    /// Ingests every file in order. Errors on one file are logged and skipped.
    pub async fn ingest_all(
        &self,
        files: &[SessionFile],
        mut progress: impl FnMut(usize, usize),
    ) -> Result<ScanReport> {
        // Sessions an earlier run stopped before summing.
        self.refresh_stale().await?;
        let mut report = ScanReport::default();
        for (i, f) in files.iter().enumerate() {
            match self.ingest_with(f, false).await {
                Ok(r) => report.new_events += r.new_events,
                Err(e) => {
                    report.skipped.push(f.path.clone());
                    tracing::warn!(path = %f.path.display(), error = %e, "skipping file");
                }
            }
            progress(i + 1, files.len());
        }
        // A session with many subagent files is summed once, not once per file.
        self.refresh_stale().await?;
        Ok(report)
    }

    /// Sums the totals of every stale session. A session that fails is
    /// logged and left stale for the next run.
    async fn refresh_stale(&self) -> Result<()> {
        let ids: Vec<String> = sqlx::query_scalar(STALE_SESSIONS)
            .fetch_all(self.pool())
            .await?;
        for sid in ids {
            let _guard = self.write.lock().await;
            if let Err(e) = self.refresh_one(&sid).await {
                tracing::warn!(session = %sid, error = %e, "could not sum session");
            }
        }
        Ok(())
    }

    async fn refresh_one(&self, sid: &str) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        refresh_session(&mut tx, sid).await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Copies the write-ahead log into the database and empties it. Returns
/// false when a reader using the log kept it from being emptied.
async fn checkpoint(conn: &mut sqlx::SqliteConnection) -> Result<bool> {
    let wait = i64::try_from(CHECKPOINT_WAIT.as_millis()).unwrap_or(i64::MAX);
    sqlx::query(sqlx::AssertSqlSafe(format!("PRAGMA busy_timeout = {wait}")))
        .execute(&mut *conn)
        .await?;
    // A passive checkpoint copies most of the log without blocking writers,
    // so the truncating one that follows blocks them only briefly.
    let busy = match sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
        .execute(&mut *conn)
        .await
    {
        Ok(_) => {
            sqlx::query_scalar::<_, i64>("PRAGMA wal_checkpoint(TRUNCATE)")
                .fetch_one(&mut *conn)
                .await
        }
        Err(e) => Err(e),
    };
    let restore = sqlx::query(sqlx::AssertSqlSafe(format!(
        "PRAGMA busy_timeout = {}",
        BUSY_TIMEOUT.as_millis()
    )))
    .execute(&mut *conn)
    .await;
    let clean = busy? == 0;
    restore?;
    Ok(clean)
}

/// Puts the database in write-ahead log mode, which it keeps. The switch
/// needs an exclusive lock, and SQLite fails it at once with SQLITE_BUSY
/// instead of waiting when another connection holds a lock. It is tried
/// again until [`BUSY_TIMEOUT`], on one connection, before the pool opens.
async fn use_wal(opts: SqliteConnectOptions) -> Result<()> {
    let opts = opts.journal_mode(SqliteJournalMode::Wal);
    let deadline = tokio::time::Instant::now() + BUSY_TIMEOUT;
    let mut wait = Duration::from_millis(5);
    loop {
        match opts.connect().await {
            Ok(conn) => {
                conn.close().await?;
                return Ok(());
            }
            Err(e) if is_busy(&e) && tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_millis(100));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Whether SQLite reported SQLITE_BUSY, with or without an extended code.
fn is_busy(error: &sqlx::Error) -> bool {
    const SQLITE_BUSY: i32 = 5;
    sqlite_code(error).is_some_and(|c| c & 0xff == SQLITE_BUSY)
}

fn sqlite_code(error: &sqlx::Error) -> Option<i32> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .and_then(|c| c.parse::<i32>().ok())
}

/// Errors that pass once another writer or program lets go: a busy or
/// locked database, and on Windows a file another program has open without
/// sharing (ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION).
fn is_transient(error: &crate::Error) -> bool {
    const SQLITE_LOCKED: i32 = 6;
    match error {
        crate::Error::Db(e) => {
            is_busy(e) || sqlite_code(e).is_some_and(|c| c & 0xff == SQLITE_LOCKED)
        }
        crate::Error::Io(e) => cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)),
        _ => false,
    }
}

/// Runs the migrations. Another process opening the same new index can
/// apply one first. This one then fails, and a second run finds it applied.
async fn migrate(pool: &SqlitePool) -> Result<()> {
    if sqlx::migrate!("./migrations").run(pool).await.is_err() {
        sqlx::migrate!("./migrations").run(pool).await?;
    }
    Ok(())
}

/// The value of a `meta` key.
async fn get_meta(conn: impl SqliteExecutor<'_>, key: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT value FROM meta WHERE key = ?")
        .bind(key)
        .fetch_optional(conn)
        .await?)
}

/// Sets a `meta` flag.
async fn set_meta(conn: impl SqliteExecutor<'_>, key: &str) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO meta (key, value) VALUES (?, '1')")
        .bind(key)
        .execute(conn)
        .await?;
    Ok(())
}

async fn clear_meta(conn: impl SqliteExecutor<'_>, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM meta WHERE key = ?")
        .bind(key)
        .execute(conn)
        .await?;
    Ok(())
}

/// The stored state of the log at `path`.
async fn stored_log(conn: impl SqliteExecutor<'_>, path: &str) -> Result<StoredLog> {
    Ok(
        sqlx::query_as("SELECT state, deleted_size FROM log_files WHERE path = ?")
            .bind(path)
            .fetch_optional(conn)
            .await?,
    )
}

/// Reads what is new in a log since `stored`. Writes nothing.
fn read_log(file: &SessionFile, stored: StoredLog) -> Result<LogRead> {
    let mut stored = stored;
    let mut revived = false;
    if let Some((_, Some(deleted_size))) = stored {
        let len = std::fs::metadata(&file.path).map_or(0, |m| m.len());
        if len <= u64::try_from(deleted_size).unwrap_or(0) {
            return Ok(LogRead::Nothing);
        }
        // The deleted session was written to again. It is read from the start.
        revived = true;
        stored = None;
    }
    // A state written by another parser version, or one that can't be
    // read, is dropped and the file is read again from the start.
    let (state, stale) = match stored.map(|(s, _)| s) {
        None => (ParserState::new(file.source), false),
        Some(s) => match serde_json::from_str::<ParserState>(&s) {
            Ok(st) if st.version == PARSER_VERSION => (st, false),
            _ => (ParserState::new(file.source), true),
        },
    };
    let is_new_file = state.offset == 0;
    let mut parser = IncrementalParser::from_state(state);
    let mut events = Vec::new();
    let mut outcome = parser.read_file(&file.path, &mut events)?;
    let mut reset = stale;
    if outcome == ReadOutcome::Truncated {
        reset = true;
        parser = IncrementalParser::new(file.source);
        events.clear();
        outcome = parser.read_file(&file.path, &mut events)?;
    }
    if outcome == ReadOutcome::Unchanged && !is_new_file && !reset {
        return Ok(LogRead::Nothing);
    }
    Ok(LogRead::Lines {
        events,
        state: serde_json::to_string(parser.state())?,
        reset,
        revived,
    })
}

/// How [`store_log`] stores a read.
struct StoreFlags {
    /// The log was read again from the start. Its old rows go first.
    reset: bool,
    /// The log belongs to a deleted session and grew.
    revived: bool,
    /// Sum the session's totals now, rather than mark them stale.
    refresh: bool,
}

/// Stores what [`read_log`] found and commits. Returns the number of events
/// added and, for a deleted session that came back, its other logs.
async fn store_log(
    mut tx: Transaction<'_, Sqlite>,
    file: &SessionFile,
    path: &str,
    events: Vec<Event>,
    state: String,
    flags: StoreFlags,
) -> Result<(usize, Vec<SessionFile>)> {
    let StoreFlags {
        reset,
        revived,
        refresh,
    } = flags;
    let mut others = Vec::new();
    if revived {
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT path, source, agent_id FROM log_files
             WHERE session_id = ? AND deleted_size IS NOT NULL AND path != ?",
        )
        .bind(&file.session_id)
        .bind(path)
        .fetch_all(&mut *tx)
        .await?;
        others = rows
            .into_iter()
            .filter_map(|(path, source, agent_id)| {
                Some(SessionFile {
                    path: path.into(),
                    source: SourceKind::parse(&source)?,
                    session_id: file.session_id.clone(),
                    agent_id,
                })
            })
            .collect();
        sqlx::query("DELETE FROM log_files WHERE session_id = ? AND deleted_size IS NOT NULL")
            .bind(&file.session_id)
            .execute(&mut *tx)
            .await?;
    }
    if reset {
        // The rows are read again with the same text, so their old terms
        // can stay in the search index until a user's delete optimizes it.
        // Removing each term at once makes a re-read many times slower.
        fts_secure_delete(&mut tx, false).await?;
        delete_file_rows(&mut tx, path).await?;
        fts_secure_delete(&mut tx, true).await?;
        set_meta(&mut *tx, SEARCH_TEXT_LEFT).await?;
        // The main log names the session. Its replacement names it again.
        if file.agent_id.is_none() {
            sqlx::query(
                "UPDATE sessions SET title = NULL, cwd = NULL, project = '', git_branch = NULL,
                   format_version = NULL WHERE id = ?",
            )
            .bind(&file.session_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    sqlx::query("INSERT OR IGNORE INTO sessions (id, source) VALUES (?, ?)")
        .bind(&file.session_id)
        .bind(file.source.as_str())
        .execute(&mut *tx)
        .await?;
    let new_events = insert_events(&mut tx, file, path, events).await?;

    let meta = file.agent_meta().unwrap_or_default();
    sqlx::query(
        "INSERT INTO log_files (path, session_id, agent_id, source, state, agent_parent_call, agent_description, agent_type)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (path) DO UPDATE SET state = excluded.state,
           agent_parent_call = COALESCE(excluded.agent_parent_call, agent_parent_call),
           agent_description = COALESCE(excluded.agent_description, agent_description),
           agent_type = COALESCE(excluded.agent_type, agent_type)",
    )
    .bind(path)
    .bind(&file.session_id)
    .bind(&file.agent_id)
    .bind(file.source.as_str())
    .bind(state)
    .bind(meta.tool_use_id)
    .bind(meta.description)
    .bind(meta.agent_type)
    .execute(&mut *tx)
    .await?;

    if refresh {
        refresh_session(&mut tx, &file.session_id).await?;
    } else {
        sqlx::query("UPDATE sessions SET dirty = 1 WHERE id = ?")
            .bind(&file.session_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok((new_events, others))
}

/// Ids of sessions none of whose logs exist any more, oldest first.
async fn missing_log_sessions(conn: &mut sqlx::SqliteConnection) -> Result<Vec<String>> {
    let rows: Vec<(String, Option<String>, Option<String>, bool)> = sqlx::query_as(
        "SELECT s.id, l.path, l.source, l.agent_id IS NOT NULL
         FROM sessions s LEFT JOIN log_files l ON l.session_id = s.id
         WHERE s.event_count > 0 ORDER BY s.started_at, s.id",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut ids: Vec<String> = Vec::new();
    let mut with_log: BTreeSet<String> = BTreeSet::new();
    for (id, path, source, subagent) in rows {
        if let (Some(path), Some(source)) = (path, source.as_deref().and_then(SourceKind::parse))
            && !log_is_gone(source, subagent, Path::new(&path))
        {
            with_log.insert(id.clone());
        }
        if ids.last() != Some(&id) {
            ids.push(id);
        }
    }
    ids.retain(|id| !with_log.contains(id));
    Ok(ids)
}

/// Turns the search index's secure delete on or off for this transaction's
/// next deletes. With it on, deleting a row removes its terms at once.
async fn fts_secure_delete(tx: &mut Transaction<'_, Sqlite>, on: bool) -> Result<()> {
    sqlx::query("INSERT INTO events_fts (events_fts, rank) VALUES ('secure-delete', ?)")
        .bind(i64::from(on))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn delete_file_rows(tx: &mut Transaction<'_, Sqlite>, path: &str) -> Result<()> {
    sqlx::query("DELETE FROM events_fts WHERE rowid IN (SELECT id FROM events WHERE file = ?)")
        .bind(path)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM events WHERE file = ?")
        .bind(path)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM usage WHERE file = ?")
        .bind(path)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Deletes the sessions' rows and marks the cleanup owed.
async fn delete_sessions(tx: &mut Transaction<'_, Sqlite>, ids: &[String]) -> Result<DeleteCounts> {
    let mut rows = 0;
    for id in ids {
        rows += sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM events WHERE session_id = ?")
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    }
    let large = rows > SECURE_DELETE_MAX_ROWS;
    if large {
        fts_secure_delete(tx, false).await?;
    }
    let mut total = DeleteCounts::default();
    for id in ids {
        let c = delete_session_rows(tx, id).await?;
        total.sessions += c.sessions;
        total.events += c.events;
    }
    if large {
        fts_secure_delete(tx, true).await?;
        set_meta(&mut **tx, SEARCH_TEXT_LEFT).await?;
    }
    if total.sessions > 0 {
        set_meta(&mut **tx, PURGE_OWED).await?;
    }
    Ok(total)
}

/// Deletes a session's rows. Its logs that still exist are marked with their
/// current size, and the others are forgotten.
async fn delete_session_rows(tx: &mut Transaction<'_, Sqlite>, id: &str) -> Result<DeleteCounts> {
    sqlx::query(
        "DELETE FROM events_fts WHERE rowid IN (SELECT id FROM events WHERE session_id = ?)",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    let events = sqlx::query("DELETE FROM events WHERE session_id = ?")
        .bind(id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM usage WHERE session_id = ?")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    let sessions = sqlx::query("DELETE FROM sessions WHERE id = ?")
        .bind(id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM log_files WHERE session_id = ?")
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
    for path in paths {
        match std::fs::metadata(&path) {
            Ok(m) => {
                sqlx::query("UPDATE log_files SET deleted_size = ? WHERE path = ?")
                    .bind(i64::try_from(m.len()).unwrap_or(i64::MAX))
                    .bind(&path)
                    .execute(&mut **tx)
                    .await?;
            }
            Err(_) => {
                sqlx::query("DELETE FROM log_files WHERE path = ?")
                    .bind(&path)
                    .execute(&mut **tx)
                    .await?;
            }
        }
    }
    let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    Ok(DeleteCounts {
        sessions: n(sessions),
        events: n(events),
    })
}

/// Cuts `s` to at most `max` bytes, on a character boundary and clear of
/// secrets, and notes how much was dropped.
fn clamp(s: &mut String, max: usize) {
    if s.len() > max {
        let chars = s[..s.floor_char_boundary(max)].chars().count();
        let kept = truncate_clear_of_secrets(s, chars).len();
        let dropped = s.len() - kept;
        s.truncate(kept);
        s.push_str(&format!("\n… [{dropped} more bytes not stored]"));
    }
}

/// The longest string inside a JSON value.
fn longest_string(v: &mut serde_json::Value) -> Option<&mut String> {
    use serde_json::Value;
    match v {
        Value::String(s) => Some(s),
        Value::Array(items) => items
            .iter_mut()
            .filter_map(longest_string)
            .max_by_key(|s| s.len()),
        Value::Object(map) => map
            .values_mut()
            .filter_map(longest_string)
            .max_by_key(|s| s.len()),
        _ => None,
    }
}

/// Cuts a tool input to at most `max` bytes and keeps it valid JSON, by
/// shortening its longest strings. Input that isn't JSON, or can't be made
/// to fit that way, is stored as one shortened JSON string.
fn clamp_json(input: &mut String, max: usize) {
    if input.len() <= max {
        return;
    }
    if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(input) {
        for _ in 0..32 {
            let text = v.to_string();
            if text.len() <= max {
                *input = text;
                return;
            }
            let over = text.len() - max;
            let Some(s) = longest_string(&mut v) else {
                break;
            };
            // Room for the note `clamp` adds, which escaping can lengthen.
            let target = s.len().saturating_sub(over + 64).min(s.len() / 2);
            clamp(s, target);
        }
    }
    // The note and the quotes and escapes of the string need room too.
    let original = std::mem::take(input);
    let mut budget = max.saturating_sub(64);
    loop {
        let mut text = original.clone();
        clamp(&mut text, budget);
        let quoted = serde_json::Value::String(text).to_string();
        if quoted.len() <= max || budget == 0 {
            *input = quoted;
            return;
        }
        budget /= 2;
    }
}

/// Text that search should match for an event.
fn fts_text(kind: &EventKind) -> String {
    let t = match kind {
        EventKind::UserPrompt { text }
        | EventKind::AssistantText { text }
        | EventKind::Thinking { text } => text.clone(),
        EventKind::ToolCall { name, input, .. } => format!("{name} {input}"),
        EventKind::ToolResult { output, .. } => output.clone(),
        EventKind::FileEdit { path, hunks, .. } => {
            let mut s = path.clone();
            for h in hunks {
                for l in &h.lines {
                    if l.kind != crate::model::LineKind::Context {
                        s.push('\n');
                        s.push_str(&l.text);
                    }
                }
            }
            s
        }
        EventKind::Notice { text, .. } => text.clone(),
        _ => String::new(),
    };
    truncate_clear_of_secrets(&t, MAX_FTS_CHARS).to_string()
}

/// The full command of a shell call, from its stored input. `None` for
/// other tools.
fn command_of(name: &str, input: &str) -> Option<String> {
    if !is_shell_tool(name) {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(input)
        .ok()
        .and_then(|v| shell_command(&v))
}

/// Fills in the session's working directory, project, branch and format
/// version from a main log's metadata, keeping values already set.
async fn upsert_meta(
    tx: &mut Transaction<'_, Sqlite>,
    sid: &str,
    cwd: Option<&str>,
    git_branch: Option<&str>,
    format_version: Option<&str>,
) -> Result<()> {
    let project = cwd
        .and_then(|c| Path::new(c).file_name())
        .map(|n| n.to_string_lossy().to_string());
    sqlx::query(
        "UPDATE sessions SET cwd = COALESCE(cwd, ?), project = COALESCE(NULLIF(project, ''), ?, ''),
           git_branch = COALESCE(git_branch, ?), format_version = COALESCE(format_version, ?)
         WHERE id = ?",
    )
    .bind(cwd)
    .bind(project)
    .bind(git_branch)
    .bind(format_version)
    .bind(sid)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Records one response's token usage. A message seen again keeps the
/// highest count of each kind.
async fn upsert_usage(
    tx: &mut Transaction<'_, Sqlite>,
    sid: &str,
    path: &str,
    ts: Option<i64>,
    message_id: &str,
    model: &str,
    t: Tokens,
) -> Result<()> {
    let i = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    sqlx::query(
        "INSERT INTO usage (session_id, message_id, file, model, ts, input, output, cache_read, cache_write, cache_write_1h)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (session_id, message_id) DO UPDATE SET
           input = MAX(input, excluded.input), output = MAX(output, excluded.output),
           cache_read = MAX(cache_read, excluded.cache_read), cache_write = MAX(cache_write, excluded.cache_write),
           cache_write_1h = MAX(cache_write_1h, excluded.cache_write_1h)",
    )
    .bind(sid)
    .bind(message_id)
    .bind(path)
    .bind(model)
    .bind(ts)
    .bind(i(t.input))
    .bind(i(t.output))
    .bind(i(t.cache_read))
    .bind(i(t.cache_write))
    .bind(i(t.cache_write_1h))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The test result in a shell call's output, when the call ran tests.
/// `commands` holds this batch's calls; earlier calls are read from the index.
async fn test_status_for(
    tx: &mut Transaction<'_, Sqlite>,
    sid: &str,
    commands: &HashMap<String, Option<String>>,
    call_id: &str,
    output: &str,
) -> Result<Option<TestStatus>> {
    let command = match commands.get(call_id) {
        Some(c) => c.clone(),
        None => sqlx::query_scalar::<_, String>(
            "SELECT body FROM events WHERE session_id = ? AND call_id = ? AND kind = 'tool_call' LIMIT 1",
        )
        .bind(sid)
        .bind(call_id)
        .fetch_optional(&mut **tx)
        .await?
        .and_then(|b| serde_json::from_str::<EventKind>(&b).ok())
        .and_then(|k| match k {
            EventKind::ToolCall { name, input, .. } => command_of(&name, &input),
            _ => None,
        }),
    };
    Ok(command
        .and_then(|c| testrun::detect(&c, output))
        .map(|run| run.status))
}

async fn insert_events(
    tx: &mut Transaction<'_, Sqlite>,
    file: &SessionFile,
    path: &str,
    events: Vec<Event>,
) -> Result<usize> {
    let sid = &file.session_id;
    let mut seq: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) FROM events WHERE session_id = ?")
            .bind(sid)
            .fetch_one(&mut **tx)
            .await?;
    // Every shell call in this batch by call id, with its command when it
    // is a test run, to read test results from its output.
    let mut commands: HashMap<String, Option<String>> = HashMap::new();
    let mut inserted = 0;

    for ev in events {
        if store_session_record(tx, file, path, &ev).await? {
            continue;
        }
        let mut kind = ev.kind;
        clamp_event(&mut kind);
        let test_status = match &kind {
            EventKind::ToolCall {
                call_id,
                name,
                input,
                ..
            } => {
                let command = command_of(name, input).filter(|c| testrun::is_test_command(c));
                commands.insert(call_id.clone(), command);
                None
            }
            EventKind::ToolResult {
                call_id, output, ..
            } => test_status_for(tx, sid, &commands, call_id, output).await?,
            _ => None,
        };
        let cols = row_columns(&kind);

        seq += 1;
        let body = serde_json::to_string(&kind)?;
        let row = sqlx::query(
            "INSERT INTO events (session_id, seq, file, agent_id, ts, kind, call_id, tool_name, is_error, test_status, summary, body)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(sid)
        .bind(seq)
        .bind(path)
        .bind(&file.agent_id)
        .bind(ev.ts)
        .bind(kind.name())
        .bind(cols.call_id)
        .bind(cols.tool_name)
        .bind(cols.is_error)
        .bind(test_status.map(TestStatus::as_str))
        .bind(cols.summary)
        .bind(body)
        .execute(&mut **tx)
        .await?;
        let text = fts_text(&kind);
        if !text.is_empty() {
            sqlx::query("INSERT INTO events_fts (rowid, body) VALUES (?, ?)")
                .bind(row.last_insert_rowid())
                .bind(text)
                .execute(&mut **tx)
                .await?;
        }
        inserted += 1;
    }
    Ok(inserted)
}

/// Stores an event that updates the session or its usage instead of adding
/// a timeline event. Returns false for every other event.
async fn store_session_record(
    tx: &mut Transaction<'_, Sqlite>,
    file: &SessionFile,
    path: &str,
    ev: &Event,
) -> Result<bool> {
    let sid = &file.session_id;
    let is_main = file.agent_id.is_none();
    match &ev.kind {
        EventKind::SessionMeta {
            cwd,
            git_branch,
            format_version,
            ..
        } => {
            if is_main {
                upsert_meta(
                    tx,
                    sid,
                    cwd.as_deref(),
                    git_branch.as_deref(),
                    format_version.as_deref(),
                )
                .await?;
            }
        }
        EventKind::Title { text } => {
            if is_main {
                sqlx::query("UPDATE sessions SET title = ? WHERE id = ?")
                    .bind(truncate_clear_of_secrets(text, 300))
                    .bind(sid)
                    .execute(&mut **tx)
                    .await?;
            }
        }
        EventKind::Usage {
            message_id,
            model,
            input,
            output,
            cache_read,
            cache_write,
            cache_write_1h,
        } => {
            let t = Tokens {
                input: *input,
                output: *output,
                cache_read: *cache_read,
                cache_write: *cache_write,
                cache_write_1h: *cache_write_1h,
            };
            upsert_usage(tx, sid, path, ev.ts, message_id, model, t).await?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Cuts tool input, tool output and diffs to the sizes the index stores.
fn clamp_event(kind: &mut EventKind) {
    match kind {
        EventKind::ToolCall { input, .. } => clamp_json(input, MAX_STORED_CHARS),
        EventKind::ToolResult { output, .. } => clamp(output, MAX_STORED_CHARS),
        EventKind::FileEdit { hunks, .. } => {
            let mut budget = MAX_DIFF_LINES;
            for h in hunks.iter_mut() {
                let keep = h.lines.len().min(budget);
                h.lines.truncate(keep);
                budget -= keep;
            }
            hunks.retain(|h| !h.lines.is_empty());
        }
        _ => {}
    }
}

/// The columns of an `events` row that are read from its kind.
struct RowColumns<'a> {
    call_id: Option<&'a str>,
    tool_name: Option<&'a str>,
    summary: Option<&'a str>,
    is_error: bool,
}

fn row_columns(kind: &EventKind) -> RowColumns<'_> {
    let none = RowColumns {
        call_id: None,
        tool_name: None,
        summary: None,
        is_error: false,
    };
    match kind {
        EventKind::ToolCall {
            call_id,
            name,
            summary,
            ..
        } => RowColumns {
            call_id: Some(call_id),
            tool_name: Some(name),
            summary: Some(summary),
            is_error: false,
        },
        EventKind::ToolResult {
            call_id, is_error, ..
        } => RowColumns {
            call_id: Some(call_id),
            is_error: *is_error,
            ..none
        },
        EventKind::FileEdit { call_id, path, .. } => RowColumns {
            call_id: call_id.as_deref(),
            summary: Some(path),
            ..none
        },
        EventKind::Notice { level, .. } => RowColumns {
            is_error: *level == NoticeLevel::Error,
            ..none
        },
        _ => none,
    }
}

/// Token sums per model, as `model, input, output, cache_read, cache_write,
/// cache_write_1h`. Callers add their own WHERE and GROUP BY.
const USAGE_SUMS: &str =
    "SUM(input), SUM(output), SUM(cache_read), SUM(cache_write), SUM(cache_write_1h)";

/// Reads the five token sums that start at column `at`.
fn tokens_at(r: &SqliteRow, at: usize) -> Result<Tokens> {
    let n = |i: usize| -> Result<u64> { Ok(r.try_get::<i64, _>(at + i)?.max(0) as u64) };
    Ok(Tokens {
        input: n(0)?,
        output: n(1)?,
        cache_read: n(2)?,
        cache_write: n(3)?,
        cache_write_1h: n(4)?,
    })
}

/// A session's usage, priced.
#[derive(Default)]
struct Priced {
    totals: TokenTotals,
    unpriced: i64,
    /// The model with the most output, and that output.
    top_model: Option<(String, i64)>,
}

impl Priced {
    fn add(&mut self, prices: &PriceTable, model: String, t: Tokens) {
        let mut row = TokenTotals::from(t);
        match prices.cost(&model, t) {
            Some(c) => row.cost_usd = c,
            None => self.unpriced += t.total() as i64,
        }
        self.totals.add(&row);
        let weight = row.output;
        if self.top_model.as_ref().is_none_or(|(_, w)| weight > *w) {
            self.top_model = Some((model, weight));
        }
    }
}

/// Recomputes every session's cost when the price table differs from the
/// one the index was last priced with.
async fn refresh_costs(pool: &SqlitePool) -> Result<()> {
    let table = PriceTable::builtin_text();
    // The write lock is taken only when the table changed.
    if get_meta(pool, "price_table").await?.as_deref() == Some(table) {
        return Ok(());
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    if get_meta(&mut *tx, "price_table").await?.as_deref() == Some(table) {
        return Ok(());
    }
    let prices = PriceTable::builtin();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT session_id, model, {USAGE_SUMS} FROM usage GROUP BY session_id, model"
    )))
    .fetch_all(&mut *tx)
    .await?;
    let mut by_session: HashMap<String, Priced> = HashMap::new();
    for r in rows {
        let t = tokens_at(&r, 2)?;
        by_session
            .entry(r.try_get(0)?)
            .or_default()
            .add(prices, r.try_get(1)?, t);
    }
    for (sid, p) in by_session {
        sqlx::query("UPDATE sessions SET cost_usd = ?, unpriced_tokens = ? WHERE id = ?")
            .bind(p.totals.cost_usd)
            .bind(p.unpriced)
            .bind(sid)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO meta (key, value) VALUES ('price_table', ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(table)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Recomputes a session's aggregates from its events and usage.
async fn refresh_session(tx: &mut Transaction<'_, Sqlite>, sid: &str) -> Result<()> {
    let prices = PriceTable::builtin();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT model, {USAGE_SUMS} FROM usage WHERE session_id = ? GROUP BY model"
    )))
    .bind(sid)
    .fetch_all(&mut **tx)
    .await?;
    let mut priced = Priced::default();
    for r in rows {
        let t = tokens_at(&r, 1)?;
        priced.add(prices, r.try_get(0)?, t);
    }
    let Priced {
        totals,
        unpriced,
        top_model,
    } = priced;

    let agg = sqlx::query(
        "SELECT MIN(ts), MAX(ts), COUNT(*),
           SUM(kind = 'user_prompt' AND agent_id IS NULL),
           SUM(kind = 'tool_call'),
           SUM(is_error),
           COUNT(DISTINCT CASE WHEN kind = 'file_edit' THEN summary END),
           SUM(test_status = 'pass'),
           SUM(test_status = 'fail')
         FROM events WHERE session_id = ?",
    )
    .bind(sid)
    .fetch_one(&mut **tx)
    .await?;

    let first_prompt: Option<String> = sqlx::query_scalar::<_, String>(
        "SELECT body FROM events WHERE session_id = ? AND agent_id IS NULL AND kind = 'user_prompt' ORDER BY seq LIMIT 1",
    )
    .bind(sid)
    .fetch_optional(&mut **tx)
    .await?
    .and_then(|b| serde_json::from_str::<EventKind>(&b).ok())
    .and_then(|k| match k {
        EventKind::UserPrompt { text } => {
            Some(truncate_clear_of_secrets(text.trim(), 300).to_string())
        }
        _ => None,
    });

    let subagents: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM log_files
         WHERE session_id = ? AND agent_id IS NOT NULL AND deleted_size IS NULL",
    )
    .bind(sid)
    .fetch_one(&mut **tx)
    .await?;

    let (outcome, outcome_detail) = outcome_of(tx, sid).await?;

    sqlx::query(
        "UPDATE sessions SET started_at = ?, ended_at = ?, event_count = ?, prompt_count = ?, tool_calls = ?,
           error_count = ?, files_touched = ?, test_pass = ?, test_fail = ?, first_prompt = ?, subagents = ?,
           input_tokens = ?, output_tokens = ?, cache_read_tokens = ?, cache_write_tokens = ?, cost_usd = ?,
           unpriced_tokens = ?, model = ?, outcome = ?, outcome_detail = ?, dirty = 0
         WHERE id = ?",
    )
    .bind(agg.try_get::<Option<i64>, _>(0)?)
    .bind(agg.try_get::<Option<i64>, _>(1)?)
    .bind(agg.try_get::<i64, _>(2)?)
    .bind(agg.try_get::<Option<i64>, _>(3)?.unwrap_or(0))
    .bind(agg.try_get::<Option<i64>, _>(4)?.unwrap_or(0))
    .bind(agg.try_get::<Option<i64>, _>(5)?.unwrap_or(0))
    .bind(agg.try_get::<i64, _>(6)?)
    .bind(agg.try_get::<Option<i64>, _>(7)?.unwrap_or(0))
    .bind(agg.try_get::<Option<i64>, _>(8)?.unwrap_or(0))
    .bind(first_prompt)
    .bind(subagents)
    .bind(totals.input)
    .bind(totals.output)
    .bind(totals.cache_read)
    .bind(totals.cache_write)
    .bind(totals.cost_usd)
    .bind(unpriced)
    .bind(top_model.map(|(m, _)| m))
    .bind(outcome.as_str())
    .bind(outcome_detail)
    .bind(sid)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Judges how a session ended from its last meaningful main-thread event,
/// with a short reason for an error or interruption.
async fn outcome_of(
    tx: &mut Transaction<'_, Sqlite>,
    sid: &str,
) -> Result<(Outcome, Option<String>)> {
    let last = sqlx::query(
        "SELECT kind, is_error, body, call_id FROM events
         WHERE session_id = ? AND agent_id IS NULL AND kind NOT IN ('turn_end', 'thinking', 'file_edit')
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(sid)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(last) = last else {
        return Ok((Outcome::Unknown, None));
    };
    let kind: String = last.try_get(0)?;
    let is_error: bool = last.try_get(1)?;
    let body: String = last.try_get(2)?;
    let reason = |text: &str| Some(preview(text)).filter(|t| !t.is_empty());
    Ok(match kind.as_str() {
        "assistant_text" => (Outcome::Completed, None),
        "notice" => match serde_json::from_str::<EventKind>(&body) {
            Ok(EventKind::Notice {
                level: NoticeLevel::Interrupted,
                text,
            }) => (Outcome::Interrupted, reason(&text)),
            Ok(EventKind::Notice {
                level: NoticeLevel::Error,
                text,
            }) => (Outcome::Errored, reason(&text)),
            _ => (Outcome::Unknown, None),
        },
        "tool_result" if is_error => {
            let detail = match serde_json::from_str::<EventKind>(&body) {
                Ok(EventKind::ToolResult { output, .. }) => {
                    let first = output
                        .lines()
                        .find(|l| !l.trim().is_empty() && !l.starts_with("Exit code"));
                    first.and_then(reason)
                }
                _ => None,
            };
            (Outcome::Errored, detail)
        }
        _ => (Outcome::Unknown, None),
    })
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::discover::{Roots, discover};

    fn fixture_copy() -> tempfile::TempDir {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let dir = tempfile::tempdir().unwrap();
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
        copy(&src, dir.path());
        dir
    }

    async fn count(index: &Index, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_one(index.pool())
            .await
            .unwrap()
    }

    const MAIN: &str = "claude_code:11111111-1111-4111-8111-111111111111";

    #[tokio::test]
    async fn files_read_by_an_older_parser_are_read_again() {
        let dir = fixture_copy();
        let roots = Roots::under(dir.path());
        let index = Index::in_memory().await.unwrap();
        index
            .ingest_all(&discover(&roots), |_, _| {})
            .await
            .unwrap();
        let events = count(&index, "SELECT COUNT(*) FROM events").await;
        let agent_rows = count(
            &index,
            "SELECT COUNT(*) FROM events WHERE agent_id IS NOT NULL",
        )
        .await;

        // An older parser left a wrong title. The subagent's log is gone.
        sqlx::query("UPDATE log_files SET state = json_set(state, '$.version', 0)")
            .execute(index.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE sessions SET title = 'stale'")
            .execute(index.pool())
            .await
            .unwrap();
        let agent = discover(&roots)
            .into_iter()
            .find(|f| f.agent_id.is_some())
            .unwrap();
        std::fs::remove_file(&agent.path).unwrap();

        index
            .ingest_all(&discover(&roots), |_, _| {})
            .await
            .unwrap();
        assert_eq!(count(&index, "SELECT COUNT(*) FROM events").await, events);
        assert_eq!(
            count(
                &index,
                "SELECT COUNT(*) FROM events WHERE agent_id IS NOT NULL"
            )
            .await,
            agent_rows,
            "rows from a log that is gone are kept"
        );
        let s = index.session(MAIN, false).await.unwrap();
        assert_eq!(s.title, "Ignore punctuation in wordcount");
    }

    /// Another process holding the write lock past the busy timeout, as a
    /// delete can on a slow disk, delays the scan instead of skipping files.
    #[tokio::test]
    async fn a_scan_waits_out_a_writer_that_holds_the_lock_past_the_timeout() {
        use sqlx::Connection;
        let dir = fixture_copy();
        let db = dir.path().join("index.db");
        let index = Index::open(&db).await.unwrap();
        let mut other = sqlx::SqliteConnection::connect(&format!("sqlite://{}", db.display()))
            .await
            .unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut other)
            .await
            .unwrap();
        let release = tokio::spawn(async move {
            tokio::time::sleep(BUSY_TIMEOUT + Duration::from_millis(500)).await;
            sqlx::query("COMMIT").execute(&mut other).await.unwrap();
        });

        let files = discover(&Roots::under(dir.path()));
        let report = index.ingest_all(&files, |_, _| {}).await.unwrap();
        release.await.unwrap();
        assert_eq!(report.skipped, Vec::<std::path::PathBuf>::new());
        assert!(report.new_events > 0);
        assert_eq!(
            index.stats().await.unwrap().files,
            i64::try_from(files.len()).unwrap()
        );
    }

    #[tokio::test]
    async fn a_new_price_table_refreshes_session_costs() {
        let dir = fixture_copy();
        let db = dir.path().join("index.db");
        let index = Index::open(&db).await.unwrap();
        index
            .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
            .await
            .unwrap();
        let cost = index.session(MAIN, false).await.unwrap().cost_usd;
        assert!(cost > 0.0);
        sqlx::query("UPDATE sessions SET cost_usd = 0")
            .execute(index.pool())
            .await
            .unwrap();
        sqlx::query("UPDATE meta SET value = 'older table' WHERE key = 'price_table'")
            .execute(index.pool())
            .await
            .unwrap();
        index.pool().close().await;
        drop(index);

        // Opening for the app leaves the sums to a later call.
        let index = Index::open_stale(&db).await.unwrap();
        assert_eq!(index.session(MAIN, false).await.unwrap().cost_usd, 0.0);
        index.refresh_totals().await.unwrap();
        let again = index.session(MAIN, false).await.unwrap().cost_usd;
        assert!((again - cost).abs() < 1e-12, "{again} vs {cost}");
    }

    #[tokio::test]
    async fn stats_skip_an_unreadable_parser_state() {
        let dir = fixture_copy();
        let roots = Roots::under(dir.path());
        let index = Index::in_memory().await.unwrap();
        index
            .ingest_all(&discover(&roots), |_, _| {})
            .await
            .unwrap();
        let before = index.stats().await.unwrap();
        sqlx::query(
            "UPDATE log_files SET state = 'not json' WHERE path = (SELECT MIN(path) FROM log_files)",
        )
        .execute(index.pool())
        .await
        .unwrap();
        let after = index.stats().await.unwrap();
        assert_eq!(after.files, before.files);
        assert!(after.lines < before.lines);

        // The file is read again from the start, not skipped.
        index
            .ingest_all(&discover(&roots), |_, _| {})
            .await
            .unwrap();
        assert_eq!(index.stats().await.unwrap(), before);
    }

    #[test]
    fn clamp_counts_bytes_not_characters() {
        let mut s = "é".repeat(100_000);
        clamp(&mut s, 1000);
        let kept = s.find('\n').unwrap();
        assert!(kept <= 1000, "{kept}");
        assert_eq!(
            &s[kept..],
            format!("\n… [{} more bytes not stored]", 200_000 - kept)
        );
    }

    #[test]
    fn a_clamped_input_that_is_not_json_notes_the_drop_once() {
        // Quoting doubles every character, so the text is cut more than once.
        let original = "\"".repeat(10_000);
        let mut s = original.clone();
        clamp_json(&mut s, 1000);
        assert!(s.len() <= 1000, "{}", s.len());
        let text: String = serde_json::from_str(&s).unwrap();
        assert_eq!(text.matches("not stored]").count(), 1, "{text}");
        let kept = text.find('\n').unwrap();
        assert_eq!(
            &text[kept..],
            format!("\n… [{} more bytes not stored]", original.len() - kept)
        );
    }

    #[tokio::test]
    async fn a_clamped_tool_input_stays_json() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("claude").join("-w-p");
        std::fs::create_dir_all(&project).unwrap();
        let command = format!("cargo test {}", "x".repeat(MAX_STORED_CHARS * 2));
        let line = serde_json::json!({
            "type": "assistant", "sessionId": "s", "uuid": "u", "timestamp": "2026-01-01T00:00:00Z",
            "message": {"id": "m", "model": "m", "content": [
                {"type": "tool_use", "id": "c1", "name": "Bash", "input": {"command": command, "description": "run"}}
            ]}
        });
        std::fs::write(project.join("s.jsonl"), format!("{line}\n")).unwrap();
        let index = Index::in_memory().await.unwrap();
        index
            .ingest_all(&discover(&Roots::under(dir.path())), |_, _| {})
            .await
            .unwrap();
        let body: String = sqlx::query_scalar("SELECT body FROM events WHERE kind = 'tool_call'")
            .fetch_one(index.pool())
            .await
            .unwrap();
        let Ok(EventKind::ToolCall { input, .. }) = serde_json::from_str(&body) else {
            panic!("not a tool call");
        };
        assert!(input.len() <= MAX_STORED_CHARS, "{}", input.len());
        let v: serde_json::Value = serde_json::from_str(&input).unwrap();
        assert_eq!(v["description"], "run");
        let cmd = v["command"].as_str().unwrap();
        assert!(cmd.starts_with("cargo test xxx"));
        assert!(cmd.ends_with("more bytes not stored]"));
    }

    #[test]
    fn shell_commands_are_read_from_command_or_cmd() {
        let cmd = |name, input| command_of(name, input).unwrap_or_default();
        assert_eq!(cmd("Bash", r#"{"command":"cargo test"}"#), "cargo test");
        assert_eq!(
            cmd("exec_command", r#"{"cmd":"go test ./..."}"#),
            "go test ./..."
        );
        assert_eq!(
            cmd("shell", r#"{"cmd":["bash","-lc","npm test"]}"#),
            "npm test"
        );
        assert_eq!(command_of("Read", r#"{"command":"cargo test"}"#), None);
    }
}

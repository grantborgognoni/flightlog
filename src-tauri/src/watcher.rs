//! Initial indexing, then live updates from the file system.
//!
//! The watcher batches file events for a short window, then ingests each
//! changed log. Ingest reads only the bytes appended since the last read.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use flightlog_core::discover::{Roots, SessionFile, classify, discover};
use flightlog_core::index::Index;
use flightlog_core::source::sat_u32;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_specta::Event;
use tokio::sync::{Mutex, mpsc};

use crate::state::IndexStatus;

/// Progress of the first full index.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct IndexProgress {
    pub done: u32,
    pub total: u32,
}

/// A session got new events.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct SessionUpdated {
    pub session_id: String,
    /// The log was truncated or replaced, and its rows were rebuilt from the
    /// start. Views must reload the session rather than append.
    pub reset: bool,
}

const DEBOUNCE: Duration = Duration::from_millis(150);
/// How often recently written files are checked for new lines.
const POLL: Duration = Duration::from_secs(1);
/// How long a file stays on that list after its last change.
const HOT_FOR: Duration = Duration::from_secs(10 * 60);
/// How often a log directory that did not exist is checked for again.
const ROOT_CHECK: Duration = Duration::from_secs(5);

/// Sums stale totals, indexes everything once, then watches the roots
/// until the app exits.
pub async fn run(app: AppHandle, index: Arc<Index>, roots: Roots, status: Arc<Mutex<IndexStatus>>) {
    if let Err(e) = index.refresh_totals().await {
        tracing::error!(error = %e, "could not sum session totals");
    }
    // Start watching first. Lines written during the initial index are then not missed.
    let (tx, rx) = mpsc::unbounded_channel::<PathBuf>();
    let mut watcher = start_watcher(tx);
    let mut watched: Vec<PathBuf> = Vec::new();
    watch_new_roots(watcher.as_mut(), &roots, &mut watched);

    let files = discover(&roots);
    let skipped = initial_index(&app, &index, &files, &status, watcher.is_some()).await;
    let live = Live {
        app,
        index,
        launch_roots: roots.clone(),
        roots,
        watcher,
        watched,
        hot: recently_written(&files, &skipped),
        root_checked: Instant::now(),
    };
    live.run(rx).await;
}

/// A watcher that sends every changed path to `tx`, or `None` when the
/// system refuses one.
fn start_watcher(tx: mpsc::UnboundedSender<PathBuf>) -> Option<RecommendedWatcher> {
    let watcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(event) => {
                for p in event.paths {
                    let _ = tx.send(p);
                }
            }
            Err(e) => tracing::warn!(error = %e, "watch error"),
        });
    match watcher {
        Ok(w) => Some(w),
        Err(e) => {
            tracing::error!(error = %e, "could not start the file watcher");
            None
        }
    }
}

/// Indexes `files`, reporting progress in `status` and with [`IndexProgress`].
async fn initial_index(
    app: &AppHandle,
    index: &Index,
    files: &[SessionFile],
    status: &Mutex<IndexStatus>,
    watching: bool,
) -> Vec<PathBuf> {
    let total = sat_u32(files.len());
    *status.lock().await = IndexStatus {
        indexing: true,
        done: 0,
        total,
        watching,
    };
    let mut last_emit = Instant::now();
    let progress = |done: usize, _all: usize| {
        let done = sat_u32(done);
        if let Ok(mut s) = status.try_lock() {
            s.done = done;
        }
        if last_emit.elapsed() > Duration::from_millis(100) || done == total {
            let _ = IndexProgress { done, total }.emit(app);
            last_emit = Instant::now();
        }
    };
    let skipped = match index.ingest_all(files, progress).await {
        Ok(report) => report.skipped,
        Err(e) => {
            tracing::error!(error = %e, "initial index failed");
            Vec::new()
        }
    };
    status.lock().await.indexing = false;
    let _ = IndexProgress { done: total, total }.emit(app);
    tracing::info!(
        files = files.len(),
        skipped = skipped.len(),
        "initial index done"
    );
    skipped
}

/// The logs among `files` written in the last [`HOT_FOR`], plus the ones the
/// first scan skipped.
fn recently_written(files: &[SessionFile], skipped: &[PathBuf]) -> HashMap<PathBuf, Instant> {
    let now = SystemTime::now();
    files
        .iter()
        .filter(|f| {
            std::fs::metadata(&f.path)
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).unwrap_or_default() < HOT_FOR)
        })
        .map(|f| f.path.clone())
        .chain(skipped.iter().cloned())
        .map(|p| (p, Instant::now()))
        .collect()
}

/// The live-update loop's state.
struct Live {
    app: AppHandle,
    index: Arc<Index>,
    roots: Roots,
    launch_roots: Roots,
    watcher: Option<RecommendedWatcher>,
    watched: Vec<PathBuf>,
    /// Logs written recently, with when each last changed.
    hot: HashMap<PathBuf, Instant>,
    root_checked: Instant,
}

impl Live {
    /// Ingests changed logs until the watcher's channel closes.
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<PathBuf>) {
        // File events can arrive late or coalesced (macOS FSEvents batches
        // repeated writes to one file). Files written recently are also
        // checked once a second. A check that finds nothing new costs one stat.
        let mut tick = tokio::time::interval(POLL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let mut batch: BTreeSet<PathBuf> = BTreeSet::new();
            tokio::select! {
                first = rx.recv() => {
                    let Some(first) = first else { break };
                    batch.insert(first);
                    debounce(&mut rx, &mut batch).await;
                }
                _ = tick.tick() => {
                    self.hot.retain(|_, seen| seen.elapsed() < HOT_FOR);
                    batch.extend(self.hot.keys().cloned());
                    batch.extend(self.logs_in_new_roots());
                    // A delete's cleanup that a reader held back.
                    if let Err(e) = self.index.purge().await {
                        tracing::warn!(error = %e, "could not finish clearing deleted text");
                    }
                }
            }
            self.ingest(&batch).await;
        }
    }

    /// Starts watching log directories created after launch, and returns
    /// the logs already in them. Checks at most every [`ROOT_CHECK`].
    fn logs_in_new_roots(&mut self) -> Vec<PathBuf> {
        if self.watched.len() >= configured(&self.launch_roots)
            || self.root_checked.elapsed() < ROOT_CHECK
        {
            return Vec::new();
        }
        self.root_checked = Instant::now();
        // A directory created after launch can now be resolved.
        self.roots = self.launch_roots.canonicalized();
        let added = watch_new_roots(self.watcher.as_mut(), &self.roots, &mut self.watched);
        if added.is_empty() {
            return Vec::new();
        }
        discover(&self.roots)
            .into_iter()
            .filter(|f| added.iter().any(|r| f.path.starts_with(r)))
            .map(|f| f.path)
            .collect()
    }

    /// Ingests the logs in `batch` and announces sessions that changed.
    async fn ingest(&mut self, batch: &BTreeSet<PathBuf>) {
        for f in ingest_order(&self.roots, batch) {
            if !f.path.is_file() {
                continue;
            }
            match self.index.ingest(&f).await {
                Ok(r) if r.new_events > 0 || r.reset => {
                    self.hot.insert(f.path.clone(), Instant::now());
                    tracing::debug!(path = %f.path.display(), new = r.new_events, "new events");
                    let _ = SessionUpdated {
                        session_id: r.session_id,
                        reset: r.reset,
                    }
                    .emit(&self.app);
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(path = %f.path.display(), error = %e, "ingest failed");
                    // Checked again on the next tick.
                    self.hot.insert(f.path.clone(), Instant::now());
                }
            }
        }
    }
}

/// Adds the paths that arrive in the next [`DEBOUNCE`] to `batch`.
async fn debounce(rx: &mut mpsc::UnboundedReceiver<PathBuf>, batch: &mut BTreeSet<PathBuf>) {
    let deadline = tokio::time::sleep(DEBOUNCE);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            p = rx.recv() => match p {
                Some(p) => { batch.insert(p); }
                None => break,
            },
        }
    }
}

/// How many log directories are configured, present or not.
fn configured(roots: &Roots) -> usize {
    usize::from(roots.claude.is_some()) + usize::from(roots.codex.is_some())
}

/// Starts watching each root that exists and is not in `watched` yet, and
/// returns those roots. A root the watcher refuses is tried again later.
fn watch_new_roots<W: Watcher>(
    mut watcher: Option<&mut W>,
    roots: &Roots,
    watched: &mut Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut added = Vec::new();
    for root in roots_to_watch(roots, watched) {
        if let Some(w) = watcher.as_deref_mut()
            && let Err(e) = w.watch(&root, RecursiveMode::Recursive)
        {
            tracing::error!(root = %root.display(), error = %e, "could not watch directory");
            continue;
        }
        watched.push(root.clone());
        added.push(root);
    }
    added
}

/// The roots that exist now and are not in `watched`.
fn roots_to_watch(roots: &Roots, watched: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .existing()
        .into_iter()
        .map(|(_, p)| p.to_path_buf())
        .filter(|p| !watched.contains(p))
        .collect()
}

/// The session logs among `paths`, main session files first: a subagent's
/// session row must exist before its events arrive.
fn ingest_order(roots: &Roots, paths: &BTreeSet<PathBuf>) -> Vec<SessionFile> {
    let mut files: Vec<SessionFile> = paths.iter().filter_map(|p| classify(roots, p)).collect();
    files.sort_by_key(|f| f.agent_id.is_some());
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_created_after_launch_is_picked_up() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::under(dir.path());
        let mut watched = Vec::new();
        assert!(roots_to_watch(&roots, &watched).is_empty());

        std::fs::create_dir_all(dir.path().join("codex")).unwrap();
        let found = roots_to_watch(&roots, &watched);
        assert_eq!(found, vec![dir.path().join("codex")]);
        watched.extend(found);
        assert!(roots_to_watch(&roots, &watched).is_empty());

        std::fs::create_dir_all(dir.path().join("claude")).unwrap();
        assert_eq!(
            roots_to_watch(&roots, &watched),
            vec![dir.path().join("claude")]
        );
    }

    #[test]
    fn watching_without_a_watcher_still_records_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::under(dir.path());
        std::fs::create_dir_all(dir.path().join("claude")).unwrap();
        let mut watched = Vec::new();
        let added = watch_new_roots::<notify::RecommendedWatcher>(None, &roots, &mut watched);
        assert_eq!(added, vec![dir.path().join("claude")]);
        assert_eq!(watched, added);
        assert!(
            watch_new_roots::<notify::RecommendedWatcher>(None, &roots, &mut watched).is_empty()
        );
    }

    #[test]
    fn main_session_files_are_ingested_before_subagents() {
        let root = PathBuf::from("/logs");
        let roots = Roots::under(&root);
        let claude = root.join("claude").join("-home-dev-app");
        let agent = claude.join("aaaa").join("subagents").join("agent-a1.jsonl");
        let main_b = claude.join("bbbb.jsonl");
        let main_a = claude.join("aaaa.jsonl");
        let codex = root.join("codex").join(
            "2026/01/15/rollout-2026-01-15T11-00-00-33333333-3333-4333-8333-333333333333.jsonl",
        );
        let paths: BTreeSet<PathBuf> = [
            agent.clone(),
            main_b.clone(),
            main_a.clone(),
            codex.clone(),
            claude.join("notes.txt"),
            PathBuf::from("/elsewhere/x.jsonl"),
        ]
        .into_iter()
        .collect();
        let order: Vec<PathBuf> = ingest_order(&roots, &paths)
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(order, vec![main_a, main_b, codex, agent]);
    }
}

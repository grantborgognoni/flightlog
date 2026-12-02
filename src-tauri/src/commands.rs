//! The commands the frontend calls. Each one is a thin call into the core
//! library. Secrets are masked unless `reveal` is true.

use flightlog_core::discover::{RootStatus, root_status};
use flightlog_core::index::{
    DeleteCounts, EventDetail, FileEditView, SearchResults, SessionFacets, SessionFilter,
    SessionSummary, TimelineDelta, TimelineRow, UsageReport,
};
use serde::Serialize;
use tauri::State;

use crate::error::CmdResult;
use crate::state::{AppState, IndexStatus, LaunchOptions};

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct AppInfo {
    pub version: String,
    pub claude_dir: Option<String>,
    pub codex_dir: Option<String>,
    pub db_path: String,
    pub prices_as_of: String,
    pub launch: LaunchOptions,
}

#[tauri::command]
#[specta::specta]
pub async fn app_info(state: State<'_, AppState>) -> CmdResult<AppInfo> {
    let show = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| p.display().to_string());
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        claude_dir: show(&state.roots.claude),
        codex_dir: show(&state.roots.codex),
        db_path: state.db_path.display().to_string(),
        prices_as_of: flightlog_core::cost::PriceTable::builtin().as_of.clone(),
        launch: state.launch.clone(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn index_status(state: State<'_, AppState>) -> CmdResult<IndexStatus> {
    Ok(state.status.lock().await.clone())
}

#[tauri::command]
#[specta::specta]
pub async fn list_sessions(
    state: State<'_, AppState>,
    filter: SessionFilter,
    reveal: bool,
) -> CmdResult<Vec<SessionSummary>> {
    Ok(state.index.list_sessions(&filter, reveal).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_session(
    state: State<'_, AppState>,
    id: String,
    reveal: bool,
) -> CmdResult<SessionSummary> {
    Ok(state.index.session(&id, reveal).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_timeline(
    state: State<'_, AppState>,
    id: String,
    reveal: bool,
) -> CmdResult<Vec<TimelineRow>> {
    Ok(state.index.timeline(&id, reveal).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_event(
    state: State<'_, AppState>,
    id: String,
    seq: u32,
    reveal: bool,
) -> CmdResult<EventDetail> {
    Ok(state.index.event_detail(&id, seq, reveal).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn get_edits(
    state: State<'_, AppState>,
    id: String,
    reveal: bool,
) -> CmdResult<Vec<FileEditView>> {
    Ok(state.index.edits(&id, reveal).await?)
}

/// The best match of each session, best first, with the number of sessions
/// that match.
#[tauri::command]
#[specta::specta]
pub async fn search_results(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
    reveal: bool,
) -> CmdResult<SearchResults> {
    Ok(state.index.search_results(&query, limit, reveal).await?)
}

/// Usage from `since`, in Unix milliseconds, or over all time.
#[tauri::command]
#[specta::specta]
pub async fn usage_report(
    state: State<'_, AppState>,
    since: Option<i64>,
) -> CmdResult<UsageReport> {
    Ok(state.index.usage_report(since).await?)
}

/// Rows added or changed after `after_seq`, for a session being written.
#[tauri::command]
#[specta::specta]
pub async fn get_timeline_since(
    state: State<'_, AppState>,
    id: String,
    after_seq: u32,
    reveal: bool,
) -> CmdResult<TimelineDelta> {
    Ok(state.index.timeline_since(&id, after_seq, reveal).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn session_facets(state: State<'_, AppState>) -> CmdResult<SessionFacets> {
    Ok(state.index.facets().await?)
}

/// Deletes one session from the index. A log of it that still exists is
/// read again only once it grows.
#[tauri::command]
#[specta::specta]
pub async fn delete_session(state: State<'_, AppState>, id: String) -> CmdResult<DeleteCounts> {
    Ok(state.index.delete_session(&id).await?)
}

/// Ids of the sessions whose log files are all gone.
#[tauri::command]
#[specta::specta]
pub async fn sessions_with_missing_logs(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    Ok(state.index.sessions_with_missing_logs().await?)
}

/// Deletes every session whose log files are all gone.
#[tauri::command]
#[specta::specta]
pub async fn delete_sessions_with_missing_logs(
    state: State<'_, AppState>,
) -> CmdResult<DeleteCounts> {
    Ok(state.index.delete_sessions_with_missing_logs().await?)
}

/// Whether each log directory exists, can be read and holds sessions.
#[tauri::command]
#[specta::specta]
pub async fn sources(state: State<'_, AppState>) -> CmdResult<Vec<RootStatus>> {
    let roots = state.roots.clone();
    tauri::async_runtime::spawn_blocking(move || root_status(&roots))
        .await
        .map_err(|e| crate::error::CommandError {
            message: e.to_string(),
        })
}

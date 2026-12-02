//! The Flightlog desktop app: a thin command layer over `flightlog-core`,
//! plus the file watcher that streams new events to the window.

mod commands;
mod error;
mod state;
mod watcher;

use std::sync::Arc;

use flightlog_core::discover::{Roots, default_db_path};
use flightlog_core::index::{Index, MARK_CLOSE, MARK_OPEN};
use tauri::Manager;
use tauri_specta::{Builder, collect_commands, collect_events};

use crate::state::{AppState, IndexStatus, LaunchOptions};

/// The command and event registry. `export_bindings` writes TypeScript from it.
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app_info,
            commands::index_status,
            commands::list_sessions,
            commands::session_facets,
            commands::sources,
            commands::get_session,
            commands::get_timeline,
            commands::get_timeline_since,
            commands::get_event,
            commands::get_edits,
            commands::search_results,
            commands::usage_report,
            commands::delete_session,
            commands::sessions_with_missing_logs,
            commands::delete_sessions_with_missing_logs,
        ])
        .events(collect_events![
            watcher::IndexProgress,
            watcher::SessionUpdated
        ])
        // The markers around matched terms in search snippets.
        .constant("MARK_OPEN", MARK_OPEN)
        .constant("MARK_CLOSE", MARK_CLOSE)
        // Counts and timestamps fit in a JavaScript number.
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=error".into()),
        )
        .init();

    let builder = specta_builder();
    let app = tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let db_path = default_db_path()?;
            // Totals are summed in the background, so the window shows at once.
            let index = tauri::async_runtime::block_on(Index::open_stale(&db_path))?;
            let index = Arc::new(index);
            let roots = Roots::from_env().canonicalized();
            let status = Arc::new(tokio::sync::Mutex::new(IndexStatus::default()));
            tracing::info!(db = %db_path.display(), ?roots, "starting");
            app.manage(AppState {
                index: index.clone(),
                roots: roots.clone(),
                db_path,
                launch: LaunchOptions::from_env(),
                status: status.clone(),
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(watcher::run(handle, index, roots, status));
            // The window starts hidden. Show it without forcing focus, so a
            // launch with `open -g` stays in the background.
            if let Some(window) = app.get_webview_window("main") {
                window.show()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            tracing::error!(error = %e, "the app exited with an error");
            std::process::exit(1);
        }
    };
    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event
            && let Some(state) = handle.try_state::<AppState>()
        {
            match tauri::async_runtime::block_on(state.index.close()) {
                Ok(true) => {}
                Ok(false) => tracing::warn!("a reader held back clearing deleted text"),
                Err(e) => tracing::warn!(error = %e, "could not close the index"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    /// Checks `src/lib/bindings.ts` against the commands and types. When the
    /// file is stale this test rewrites it and fails; commit the result.
    #[test]
    fn export_bindings() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts");
        let dir = tempfile::tempdir().expect("temp dir");
        let fresh = dir.path().join("bindings.ts");
        super::specta_builder()
            .export(specta_typescript::Typescript::default(), &fresh)
            .expect("bindings export");
        let fresh = std::fs::read_to_string(&fresh).expect("exported bindings");
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        if committed != fresh {
            std::fs::write(&path, &fresh).expect("write bindings");
            panic!(
                "{} was stale and has been rewritten. Commit it.",
                path.display()
            );
        }
    }
}

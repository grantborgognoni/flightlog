use std::path::PathBuf;
use std::sync::Arc;

use flightlog_core::discover::Roots;
use flightlog_core::index::Index;
use serde::Serialize;
use tokio::sync::Mutex;

/// Options read from the environment at launch.
#[derive(Debug, Clone, Default, Serialize, specta::Type)]
pub struct LaunchOptions {
    /// A route to open first, from `FLIGHTLOG_OPEN`, such as `/usage`.
    pub route: Option<String>,
    /// From `FLIGHTLOG_THEME`. Unset follows the system.
    pub theme: Option<Theme>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    Dark,
}

impl LaunchOptions {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        LaunchOptions {
            route: var("FLIGHTLOG_OPEN"),
            theme: match var("FLIGHTLOG_THEME").as_deref() {
                Some("light") => Some(Theme::Light),
                Some("dark") => Some(Theme::Dark),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, specta::Type)]
pub struct IndexStatus {
    pub indexing: bool,
    pub done: u32,
    pub total: u32,
    pub watching: bool,
}

pub struct AppState {
    pub index: Arc<Index>,
    pub roots: Roots,
    pub db_path: PathBuf,
    pub launch: LaunchOptions,
    pub status: Arc<Mutex<IndexStatus>>,
}

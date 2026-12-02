//! The error type for the core library.

/// Everything that can go wrong in the core library.
///
/// Parsing never fails on bad input, because bad lines are counted instead.
/// These errors come from the file system, the database and configuration.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("database migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("stored data is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("price table is not valid: {0}")]
    Prices(#[from] toml::de::Error),
    #[error("no session with id {0}")]
    SessionNotFound(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

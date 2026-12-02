use serde::Serialize;

/// The error every command returns. The frontend shows `message`.
#[derive(Debug, thiserror::Error, Serialize, specta::Type)]
#[error("{message}")]
pub struct CommandError {
    pub message: String,
}

impl From<flightlog_core::Error> for CommandError {
    fn from(e: flightlog_core::Error) -> Self {
        tracing::warn!(error = %e, "command failed");
        CommandError {
            message: e.to_string(),
        }
    }
}

pub type CmdResult<T> = Result<T, CommandError>;

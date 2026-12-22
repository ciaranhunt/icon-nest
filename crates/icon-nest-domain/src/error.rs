use thiserror::Error;
use uuid::Uuid;

/// Errors produced by domain validation, layout operations, and persistence.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    #[error("invalid fence name: {0}")]
    InvalidFenceName(String),

    #[error("invalid geometry: {0}")]
    InvalidGeometry(String),

    #[error("invalid fence appearance: {0}")]
    InvalidAppearance(String),

    #[error("invalid monitor: {0}")]
    InvalidMonitor(String),

    #[error("invalid assignment: {0}")]
    InvalidAssignment(String),

    #[error("invalid layout: {0}")]
    InvalidLayout(String),

    #[error("invalid takeover session: {0}")]
    InvalidSession(String),

    #[error("fence not found: {0}")]
    FenceNotFound(Uuid),

    #[error("item not found: {0}")]
    ItemNotFound(String),

    #[error("fence is locked: {0}")]
    FenceLocked(Uuid),

    #[error("operation not supported for item: {0}")]
    NotSupported(String),

    #[error("unsupported schema version: {0}")]
    UnsupportedSchema(u32),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("JSON error: {0}")]
    Json(String),
}

impl From<std::io::Error> for DomainError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl From<serde_json::Error> for DomainError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value.to_string())
    }
}

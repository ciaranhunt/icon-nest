use std::path::Path;

use icon_nest_domain::{TakeoverSession, TakeoverSessionStore, TakeoverStatus};
use icon_nest_platform::{DesktopHost, PlatformError, RestoreResult};

/// Inspect a takeover session file before deciding whether restoration is needed.
pub fn session_status_for_restore(
    session_path: &Path,
) -> Result<Option<TakeoverStatus>, PlatformError> {
    let store = TakeoverSessionStore::new(session_path);
    match store.load() {
        Ok(Some(session)) => Ok(Some(session.status)),
        Ok(None) => Ok(None),
        Err(error) => Err(PlatformError::Io(error.to_string())),
    }
}

/// Restore native desktop icons without initializing GPUI.
pub fn restore_without_ui(
    host: &dyn DesktopHost,
    session_path: Option<&Path>,
) -> Result<RestoreResult, PlatformError> {
    if let Some(path) = session_path
        && session_status_for_restore(path)? == Some(TakeoverStatus::Restored)
    {
        return Ok(RestoreResult::AlreadyRestored);
    }
    host.restore_native_desktop()
}

/// Parse a session file and return its status with a typed error for callers
/// that want to log recovery decisions.
pub fn load_session(path: &Path) -> Result<Option<TakeoverSession>, PlatformError> {
    TakeoverSessionStore::new(path)
        .load()
        .map_err(|error| PlatformError::Io(error.to_string()))
}

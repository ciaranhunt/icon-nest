use std::path::Path;
use std::thread;
use std::time::Duration;

use icon_nest_domain::{TakeoverSession, TakeoverSessionStore, TakeoverStatus, now_unix_ms};
use icon_nest_platform::{DesktopHost, PlatformError, RestoreResult};

/// Controls retry behavior when Explorer is not yet ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestorePolicy {
    pub attempts: u32,
    pub delay: Duration,
}

impl Default for RestorePolicy {
    fn default() -> Self {
        Self {
            attempts: 25,
            delay: Duration::from_millis(200),
        }
    }
}

/// Result of inspecting a takeover session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardRestoreOutcome {
    NoSession,
    AlreadyRestored,
    Restored(RestoreResult),
}

/// Failure to recover.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RestoreError {
    #[error("takeover session could not be read: {0}")]
    SessionRead(String),
    #[error("takeover session could not be written: {0}")]
    SessionWrite(String),
    #[error("native desktop restoration failed: {0}")]
    Platform(PlatformError),
}

/// Restore native desktop icons from a persisted takeover session.
///
/// The session is always written as `restoring` before touching the desktop,
/// and only becomes `restored` after the platform confirms restoration.
/// `native_icons_were_visible = false` is preserved by the platform layer,
/// which must keep the native layer hidden rather than forcing it visible.
pub fn restore_from_session_file(
    host: &dyn DesktopHost,
    session_file: &Path,
    policy: RestorePolicy,
) -> Result<GuardRestoreOutcome, RestoreError> {
    let store = TakeoverSessionStore::new(session_file);
    let Some(mut session) = store
        .load()
        .map_err(|error| RestoreError::SessionRead(error.to_string()))?
    else {
        return Ok(GuardRestoreOutcome::NoSession);
    };
    if session.status == TakeoverStatus::Restored {
        return Ok(GuardRestoreOutcome::AlreadyRestored);
    }

    session.transition(TakeoverStatus::Restoring, now_unix_ms());
    store
        .save(&session)
        .map_err(|error| RestoreError::SessionWrite(error.to_string()))?;

    match restore_with_retry(host, policy) {
        Ok(result) => {
            session.transition(TakeoverStatus::Restored, now_unix_ms());
            store
                .save(&session)
                .map_err(|error| RestoreError::SessionWrite(error.to_string()))?;
            Ok(GuardRestoreOutcome::Restored(result))
        }
        Err(error) => {
            session.transition(TakeoverStatus::RestoreFailed, now_unix_ms());
            let _ = store.save(&session);
            Err(RestoreError::Platform(error))
        }
    }
}

fn restore_with_retry(
    host: &dyn DesktopHost,
    policy: RestorePolicy,
) -> Result<RestoreResult, PlatformError> {
    let attempts = policy.attempts.max(1);
    let mut last_error = None;
    for attempt in 0..attempts {
        match host.restore_native_desktop() {
            Ok(result) => return Ok(result),
            Err(error) if error.is_retryable() && attempt + 1 < attempts => {
                last_error = Some(error);
                if !policy.delay.is_zero() {
                    thread::sleep(policy.delay);
                }
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        PlatformError::Timeout("native desktop restoration timed out".to_owned())
    }))
}

/// Watchdog flow: wait for the main process, then recover if it exited without
/// marking the session restored.
pub fn run_watchdog(
    host: &dyn DesktopHost,
    parent_pid: u32,
    session_file: &Path,
    policy: RestorePolicy,
) -> Result<GuardRestoreOutcome, RestoreError> {
    wait_for_process_exit(parent_pid);
    let store = TakeoverSessionStore::new(session_file);
    let session = store
        .load()
        .map_err(|error| RestoreError::SessionRead(error.to_string()))?;
    let Some(session) = session else {
        return Err(RestoreError::SessionRead(
            "takeover session file is missing".to_owned(),
        ));
    };
    if session.status == TakeoverStatus::Restored {
        return Ok(GuardRestoreOutcome::AlreadyRestored);
    }

    // Best-effort crash marker so diagnostics show why the guard acted.
    let crashed = TakeoverSession {
        status: TakeoverStatus::Crashed,
        updated_at_unix_ms: now_unix_ms(),
        ..session.clone()
    };
    let _ = store.save(&crashed);
    restore_from_session_file(host, session_file, policy)
}

#[cfg(target_os = "windows")]
fn wait_for_process_exit(parent_pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    unsafe {
        let handle = OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            parent_pid,
        );
        if let Ok(process) = handle {
            let _ = WaitForSingleObject(process, u32::MAX);
            let _ = CloseHandle(process);
        }
    }
}

#[cfg(unix)]
fn wait_for_process_exit(parent_pid: u32) {
    let proc_path = format!("/proc/{parent_pid}");
    if !Path::new(&proc_path).exists() {
        return;
    }
    loop {
        if !Path::new(&proc_path).exists() {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
fn wait_for_process_exit(_parent_pid: u32) {}

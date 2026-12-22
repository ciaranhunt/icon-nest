use std::path::Path;
use std::thread;
use std::time::Duration;

use icon_nest_domain::{TakeoverSessionStore, TakeoverStatus, now_unix_ms};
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
    Superseded,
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
    recover(&store, policy, host, None)
}

fn recover(
    store: &TakeoverSessionStore,
    policy: RestorePolicy,
    host: &dyn DesktopHost,
    parent: Option<(u32, &icon_nest_domain::TakeoverSession)>,
) -> Result<GuardRestoreOutcome, RestoreError> {
    let _lock = store
        .lock()
        .map_err(|error| RestoreError::SessionWrite(error.to_string()))?;
    let Some(mut session) = store
        .load()
        .map_err(|error| RestoreError::SessionRead(error.to_string()))?
    else {
        if parent.is_some() {
            return Err(RestoreError::SessionRead(
                "takeover session file is missing".to_owned(),
            ));
        }
        return Ok(GuardRestoreOutcome::NoSession);
    };
    if let Some((pid, original)) = parent
        && (session.session_id != original.session_id || !owned_by_watchdog(&session, pid))
    {
        return Ok(GuardRestoreOutcome::Superseded);
    }
    if session.status == TakeoverStatus::Restored {
        return Ok(GuardRestoreOutcome::AlreadyRestored);
    }

    if parent.is_some() {
        session.transition(TakeoverStatus::Crashed, now_unix_ms());
        let _ = store.save(&session);
    }
    session.transition(TakeoverStatus::Restoring, now_unix_ms());
    // A failed marker write must not leave the desktop hidden.
    let _ = store.save(&session);

    match restore_with_retry(host, session.native_icons_were_visible, policy) {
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
    visible: bool,
    policy: RestorePolicy,
) -> Result<RestoreResult, PlatformError> {
    let attempts = policy.attempts.max(1);
    let mut last_error = None;
    for attempt in 0..attempts {
        match host.restore_session_visibility(visible) {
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
    let store = TakeoverSessionStore::new(session_file);
    let original = store
        .load()
        .map_err(|e| RestoreError::SessionRead(e.to_string()))?
        .ok_or_else(|| RestoreError::SessionRead("takeover session file is missing".into()))?;
    let finished = || {
        store.load().ok().flatten().is_some_and(|session| {
            session.session_id != original.session_id
                || session.status.is_terminal()
                || !owned_by_watchdog(&session, parent_pid)
        })
    };
    if !finished() {
        wait_for_process_exit(parent_pid, finished)?;
    }
    recover(&store, policy, host, Some((parent_pid, &original)))
}

fn owned_by_watchdog(session: &icon_nest_domain::TakeoverSession, pid: u32) -> bool {
    session.main_pid == pid && session.guard_pid.is_none_or(|id| id == std::process::id())
}

#[cfg(target_os = "windows")]
fn wait_for_process_exit(parent_pid: u32, finished: impl Fn() -> bool) -> Result<(), RestoreError> {
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: A synchronization handle is sufficient to observe parent termination.
    let process = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) } {
        Ok(handle) => handle,
        Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Ok(()),
        Err(error) => return Err(RestoreError::Platform(PlatformError::Io(error.to_string()))),
    };
    let result = loop {
        // SAFETY: The handle remains open for the entire loop.
        match unsafe { WaitForSingleObject(process, 500) } {
            WAIT_OBJECT_0 => break Ok(()),
            WAIT_TIMEOUT if finished() => break Ok(()),
            WAIT_TIMEOUT => continue,
            _ => {
                break Err(RestoreError::Platform(PlatformError::Io(
                    std::io::Error::last_os_error().to_string(),
                )));
            }
        }
    };
    // SAFETY: We own the only local copy of this handle.
    unsafe {
        let _ = CloseHandle(process);
    }
    result
}

#[cfg(not(target_os = "windows"))]
fn wait_for_process_exit(parent_pid: u32, finished: impl Fn() -> bool) -> Result<(), RestoreError> {
    let proc_path = format!("/proc/{parent_pid}");
    while Path::new(&proc_path).exists() && !finished() {
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

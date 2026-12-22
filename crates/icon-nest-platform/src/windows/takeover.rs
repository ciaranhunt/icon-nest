//! Native desktop icon takeover, watchdog launch, and idempotent recovery.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use icon_nest_domain::{TakeoverSession, TakeoverStatus, now_unix_ms};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, IsWindow, IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE,
    ShowWindow,
};
use windows::core::{PCWSTR, w};
use windows_core::BOOL;

use crate::{PlatformError, RestoreResult, TakeoverHandle};

use super::WindowsDesktopHost;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DESKTOP_LISTVIEW_CLASS: PCWSTR = w!("SysListView32");
const SHELL_DEF_VIEW_CLASS: PCWSTR = w!("SHELLDLL_DefView");

pub(super) fn begin_takeover(
    host: &WindowsDesktopHost,
    _overlays: &[raw_window_handle::RawWindowHandle],
) -> Result<TakeoverHandle, PlatformError> {
    let mut state = host.lock_state();
    if let Some(session) = state.session.as_ref()
        && session.status.needs_restore()
    {
        rehide_current_desktop_icons(session.native_icons_were_visible)?;
        return Ok(handle_for(session));
    }

    let stale = host
        .session_store()
        .load()
        .map_err(|error| PlatformError::MarkerWriteFailed(error.to_string()))?;
    if stale
        .as_ref()
        .is_some_and(|session| session.status.needs_restore())
    {
        let _ = restore_locked(host, &mut state)?;
    }

    let listview = find_desktop_listview()?;
    let native_visible = is_window_visible(listview);
    let mut session = TakeoverSession::new(std::process::id(), native_visible, now_unix_ms());
    session.desktop_listview_hwnd = Some(hwnd_key(listview));
    session.transition(TakeoverStatus::Preparing, now_unix_ms());
    host.session_store()
        .save(&session)
        .map_err(|error| PlatformError::MarkerWriteFailed(error.to_string()))?;

    let guard_pid = match launch_guard(host.session_store().path()) {
        Ok(pid) => pid,
        Err(error) => {
            let _ = std::fs::remove_file(host.session_store().path());
            return Err(error);
        }
    };
    session.guard_pid = Some(guard_pid);

    show_window(listview, SW_HIDE);
    if is_window_visible(listview) {
        let _ = terminate_process(guard_pid);
        let _ = std::fs::remove_file(host.session_store().path());
        return Err(PlatformError::DesktopUnavailable(
            "could not hide the Explorer desktop icon layer".to_owned(),
        ));
    }

    session.transition(TakeoverStatus::Active, now_unix_ms());
    if let Err(error) = host.session_store().save(&session) {
        if native_visible {
            show_window(listview, SW_SHOWNOACTIVATE);
        }
        let _ = terminate_process(guard_pid);
        let _ = std::fs::remove_file(host.session_store().path());
        return Err(PlatformError::MarkerWriteFailed(error.to_string()));
    }

    state.session = Some(session.clone());
    state.guard_pid = Some(guard_pid);
    Ok(handle_for(&session))
}

pub(super) fn restore_native_desktop(
    host: &WindowsDesktopHost,
) -> Result<RestoreResult, PlatformError> {
    let mut state = host.lock_state();
    restore_locked(host, &mut state)
}

fn restore_locked(
    host: &WindowsDesktopHost,
    state: &mut super::HostState,
) -> Result<RestoreResult, PlatformError> {
    let stored = host
        .session_store()
        .load()
        .map_err(|error| PlatformError::MarkerWriteFailed(error.to_string()))?;
    let mut session = match state.session.clone().or(stored) {
        Some(session) => session,
        None => return Ok(RestoreResult::NothingToRestore),
    };

    if session.status == TakeoverStatus::Restored {
        state.session = Some(session);
        return Ok(RestoreResult::AlreadyRestored);
    }

    let listview = match find_desktop_listview() {
        Ok(hwnd) => hwnd,
        Err(error) => {
            if let Some(stored) = session.desktop_listview_hwnd {
                let candidate = hwnd_from_key(stored);
                if is_window(candidate) {
                    candidate
                } else {
                    mark_restore_failure(host, &mut session, state);
                    return Err(error);
                }
            } else {
                mark_restore_failure(host, &mut session, state);
                return Err(error);
            }
        }
    };
    if !is_window(listview) {
        mark_restore_failure(host, &mut session, state);
        return Err(PlatformError::DesktopUnavailable(
            "Explorer desktop list view is not available for restore".to_owned(),
        ));
    }

    session.transition(TakeoverStatus::Restoring, now_unix_ms());
    if let Err(error) = host.session_store().save(&session) {
        state.session = Some(session);
        return Err(PlatformError::MarkerWriteFailed(error.to_string()));
    }

    let target_command = if session.native_icons_were_visible {
        SW_SHOWNOACTIVATE
    } else {
        SW_HIDE
    };
    show_window(listview, target_command);
    let restored_visibility = is_window_visible(listview);
    if restored_visibility != session.native_icons_were_visible {
        mark_restore_failure(host, &mut session, state);
        return Err(PlatformError::DesktopUnavailable(
            "Explorer did not accept the requested native icon visibility".to_owned(),
        ));
    }

    session.transition(TakeoverStatus::Restored, now_unix_ms());
    if let Err(error) = host.session_store().save(&session) {
        session.transition(TakeoverStatus::RestoreFailed, now_unix_ms());
        let _ = host.session_store().save(&session);
        state.session = Some(session);
        return Err(PlatformError::MarkerWriteFailed(error.to_string()));
    }

    let guard_to_stop = state
        .guard_pid
        .or(session.guard_pid.filter(|pid| *pid != std::process::id()));
    if let Some(pid) = guard_to_stop {
        let _ = terminate_process(pid);
    }
    state.guard_pid = None;
    state.session = Some(session);
    Ok(RestoreResult::Restored)
}

fn mark_restore_failure(
    host: &WindowsDesktopHost,
    session: &mut TakeoverSession,
    state: &mut super::HostState,
) {
    session.transition(TakeoverStatus::RestoreFailed, now_unix_ms());
    let _ = host.session_store().save(session);
    state.session = Some(session.clone());
}

fn rehide_current_desktop_icons(native_icons_were_visible: bool) -> Result<(), PlatformError> {
    let listview = find_desktop_listview()?;
    show_window(listview, SW_HIDE);
    if is_window_visible(listview) && native_icons_were_visible {
        return Err(PlatformError::DesktopUnavailable(
            "could not hide Explorer desktop icons after reattach".to_owned(),
        ));
    }
    Ok(())
}

fn handle_for(session: &TakeoverSession) -> TakeoverHandle {
    TakeoverHandle {
        session_id: session.session_id,
        native_icons_were_visible: session.native_icons_were_visible,
        guard_pid: session.guard_pid,
    }
}

fn launch_guard(session_path: &std::path::Path) -> Result<u32, PlatformError> {
    let exe = std::env::current_exe()
        .map_err(|error| PlatformError::GuardLaunchFailed(error.to_string()))?;
    let guard = exe
        .parent()
        .map(|parent| parent.join("icon-nest-guard.exe"))
        .filter(|candidate| candidate.exists())
        .ok_or_else(|| {
            PlatformError::GuardLaunchFailed(format!(
                "recovery guard not found next to '{}'",
                exe.display()
            ))
        })?;
    let child = Command::new(guard)
        .arg("--watchdog")
        .arg("--parent-pid")
        .arg(std::process::id().to_string())
        .arg("--session-file")
        .arg(session_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| PlatformError::GuardLaunchFailed(error.to_string()))?;
    Ok(child.id())
}

fn terminate_process(pid: u32) -> Result<(), PlatformError> {
    // SAFETY: `OpenProcess` returns a handle owned by this function.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
        .map_err(|error| PlatformError::Io(format!("open guard process {pid}: {error}")))?;
    // SAFETY: Terminating the recovery guard is best effort after the session
    // has already been durably marked restored.
    let result = unsafe { TerminateProcess(handle, 0) }
        .map_err(|error| PlatformError::Io(format!("stop guard process {pid}: {error}")));
    // SAFETY: Balances `OpenProcess`.
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(handle);
    }
    result
}

pub(super) fn find_desktop_listview() -> Result<HWND, PlatformError> {
    if let Ok(progman) = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
        && let Some(listview) = find_listview_under(progman)
    {
        return Ok(listview);
    }

    let mut found: isize = 0;
    // SAFETY: The callback writes a HWND value into `found`; the callback stops
    // enumeration after the first match.
    let _ = unsafe {
        EnumWindows(
            Some(find_listview_window),
            LPARAM((&raw mut found).cast::<c_void>() as isize),
        )
    };
    if found != 0 {
        return Ok(HWND(found as *mut c_void));
    }
    Err(PlatformError::DesktopUnavailable(
        "Explorer desktop SysListView32 was not found".to_owned(),
    ))
}

pub(super) fn desktop_listview_key() -> Option<u64> {
    find_desktop_listview().ok().map(hwnd_key)
}

unsafe extern "system" fn find_listview_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if let Some(listview) = find_listview_under(hwnd) {
        // SAFETY: `lparam` points to the stack slot in `find_desktop_listview`.
        unsafe {
            *(lparam.0 as *mut isize) = listview.0 as isize;
        }
        return BOOL(0);
    }
    BOOL(1)
}

fn find_listview_under(parent: HWND) -> Option<HWND> {
    // SAFETY: `parent` is a candidate top-level Shell window.
    let def_view =
        unsafe { FindWindowExW(Some(parent), None, SHELL_DEF_VIEW_CLASS, PCWSTR::null()) }.ok()?;
    // SAFETY: `def_view` is the Shell desktop view discovered above.
    unsafe { FindWindowExW(Some(def_view), None, DESKTOP_LISTVIEW_CLASS, PCWSTR::null()) }.ok()
}

fn show_window(hwnd: HWND, command: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    // SAFETY: `hwnd` was validated by the caller as a live desktop window.
    unsafe {
        let _ = ShowWindow(hwnd, command);
    }
}

fn is_window(hwnd: HWND) -> bool {
    // SAFETY: `IsWindow` safely handles stale handles and returns false.
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

fn is_window_visible(hwnd: HWND) -> bool {
    // SAFETY: `IsWindowVisible` safely handles a stale handle.
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

fn hwnd_key(hwnd: HWND) -> u64 {
    hwnd.0 as usize as u64
}

fn hwnd_from_key(value: u64) -> HWND {
    HWND(value as usize as *mut c_void)
}

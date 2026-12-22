//! Native desktop icon takeover, watchdog launch, and idempotent recovery.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use icon_nest_domain::{TakeoverSession, TakeoverStatus, now_unix_ms};
use windows::Win32::Foundation::{HWND, LPARAM};

use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetShellWindow, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow,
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
    overlays: &[raw_window_handle::RawWindowHandle],
) -> Result<TakeoverHandle, PlatformError> {
    let mut state = host.lock_state();
    if overlays.is_empty()
        || overlays.iter().any(|&raw| {
            super::desktop_window::raw_to_hwnd(raw).map_or(true, |hwnd| {
                !state.overlays.contains(&(hwnd.0 as isize)) || !is_window(hwnd)
            })
        })
    {
        return Err(PlatformError::DesktopUnavailable("桌面画布尚未就绪".into()));
    }
    let _lock = host.session_store().lock()?;
    let stored = host.session_store().load()?;
    if let Some(session) = stored
        .as_ref()
        .filter(|session| session.status.needs_restore())
    {
        if state
            .session
            .as_ref()
            .is_some_and(|active| active.session_id == session.session_id)
            && session.status == TakeoverStatus::Active
        {
            let mut current = session.clone();
            let listview = find_desktop_listview()?;
            if desktop_icons_enabled() && is_window_visible(listview) {
                current.native_icons_were_visible = true;
            }
            current.desktop_listview_hwnd = Some(hwnd_key(listview));
            current.transition(TakeoverStatus::ExplorerRestarting, now_unix_ms());
            host.session_store().save(&current)?;
            if let Err(error) = restore_visibility(false) {
                mark_restore_failure(host, &mut current, &mut state);
                return Err(error);
            }
            current.transition(TakeoverStatus::Active, now_unix_ms());
            if let Err(error) = host.session_store().save(&current) {
                restore_locked(host, &mut state)?;
                return Err(PlatformError::MarkerWriteFailed(error.to_string()));
            }
            state.session = Some(current.clone());
            return Ok(handle_for(&current));
        }
        restore_locked(host, &mut state)?;
    }

    let listview = find_desktop_listview()?;
    let native_visible = desktop_icons_enabled() && is_window_visible(listview);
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
    state.session = Some(session.clone());

    show_window(listview, SW_HIDE);
    if !is_window(listview) || is_window_visible(listview) {
        restore_locked(host, &mut state)?;
        return Err(PlatformError::DesktopUnavailable(
            "could not hide the Explorer desktop icon layer".to_owned(),
        ));
    }

    session.transition(TakeoverStatus::Active, now_unix_ms());
    if let Err(error) = host.session_store().save(&session) {
        restore_locked(host, &mut state)?;
        return Err(PlatformError::MarkerWriteFailed(error.to_string()));
    }

    state.session = Some(session.clone());
    Ok(handle_for(&session))
}

pub(super) fn restore_native_desktop(
    host: &WindowsDesktopHost,
) -> Result<RestoreResult, PlatformError> {
    let mut state = host.lock_state();
    let _lock = host.session_store().lock()?;
    restore_locked(host, &mut state)
}

fn restore_locked(
    host: &WindowsDesktopHost,
    state: &mut super::HostState,
) -> Result<RestoreResult, PlatformError> {
    let mut session = match host.session_store().load() {
        Ok(Some(session)) => session,
        result => match state.session.clone() {
            Some(session) => session,
            None => {
                result?;
                return Ok(RestoreResult::NothingToRestore);
            }
        },
    };

    if session.status == TakeoverStatus::Restored {
        state.session = Some(session);
        return Ok(RestoreResult::AlreadyRestored);
    }

    session.transition(TakeoverStatus::Restoring, now_unix_ms());
    // A full disk must not prevent the actual desktop from being restored.
    let _ = host.session_store().save(&session);
    if let Err(error) = restore_visibility(session.native_icons_were_visible) {
        mark_restore_failure(host, &mut session, state);
        return Err(error);
    }

    session.transition(TakeoverStatus::Restored, now_unix_ms());
    if let Err(error) = host.session_store().save(&session) {
        session.transition(TakeoverStatus::RestoreFailed, now_unix_ms());
        let _ = host.session_store().save(&session);
        state.session = Some(session);
        return Err(PlatformError::MarkerWriteFailed(error.to_string()));
    }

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

pub(super) fn restore_visibility(visible: bool) -> Result<RestoreResult, PlatformError> {
    let listview = find_desktop_listview()?;
    let visible = visible && desktop_icons_enabled();
    show_window(listview, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    if !is_window(listview) || is_window_visible(listview) != visible {
        return Err(PlatformError::DesktopUnavailable(
            "无法确认桌面图标可见状态".into(),
        ));
    }
    Ok(RestoreResult::Restored)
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

pub(super) fn find_desktop_listview() -> Result<HWND, PlatformError> {
    // SAFETY: GetShellWindow returns the shell's desktop window or NULL.
    let shell = unsafe { GetShellWindow() };
    if shell.0.is_null() {
        return Err(PlatformError::DesktopUnavailable(
            "Explorer 尚未就绪".into(),
        ));
    }
    if let Some(view) = find_listview_under(shell) {
        return Ok(view);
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

/// Query Explorer's preference, not the list view hidden by our own takeover.
pub(super) fn desktop_icons_enabled() -> bool {
    use windows::Win32::UI::Shell::{SHELLFLAGSTATE, SHGetSettings, SSF_HIDEICONS};
    let mut flags = SHELLFLAGSTATE::default();
    // SAFETY: The output buffer is a valid SHELLFLAGSTATE; this API only reads.
    unsafe { SHGetSettings(&mut flags, SSF_HIDEICONS.0) };
    // fHideIcons is bit 12 of SHELLFLAGSTATE (not the SSF mask value).
    flags._bitfield & (1 << 12) == 0
}

pub(super) fn desktop_listview_key() -> Option<u64> {
    find_desktop_listview().ok().map(hwnd_key)
}

unsafe extern "system" fn find_listview_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut class = [0u16; 32];
    let mut owner = 0;
    let mut shell_owner = 0;
    // SAFETY: EnumWindows supplies the window and each output buffer is live.
    unsafe {
        GetClassNameW(hwnd, &mut class);
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell_owner));
    }
    let class = String::from_utf16_lossy(&class);
    if owner != 0
        && owner == shell_owner
        && matches!(class.trim_end_matches('\0'), "WorkerW" | "Progman")
        && let Some(listview) = find_listview_under(hwnd)
    {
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

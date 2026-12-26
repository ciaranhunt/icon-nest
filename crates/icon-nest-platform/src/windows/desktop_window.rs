//! Overlay placement and session-end handling.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use icon_nest_domain::MonitorSnapshot;
use raw_window_handle::{RawWindowHandle, Win32WindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HTCLIENT, HWND_BOTTOM, MA_NOACTIVATE,
    SPI_SETDESKWALLPAPER, SPI_SETHIGHCONTRAST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WM_ENDSESSION, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME,
};

use crate::{DesktopHost, PlatformError};

const SESSION_SUBCLASS_ID: usize = 0x4943_4e53;

type SessionHosts = HashMap<isize, Arc<dyn DesktopHost>>;
static SUBCLASS_DATA: Mutex<Option<SessionHosts>> = Mutex::new(None);

pub(super) fn raw_to_hwnd(raw: RawWindowHandle) -> Result<HWND, PlatformError> {
    let RawWindowHandle::Win32(Win32WindowHandle { hwnd, .. }) = raw else {
        return Err(PlatformError::InvalidInput(
            "expected a Win32 window handle".to_owned(),
        ));
    };
    Ok(HWND(hwnd.get() as *mut c_void))
}

pub(super) fn attach_overlay(hwnd: HWND, monitor: &MonitorSnapshot) -> Result<(), PlatformError> {
    if hwnd.0.is_null() {
        return Err(PlatformError::InvalidInput(
            "overlay HWND is null".to_owned(),
        ));
    }
    let area = monitor.work_area;
    if !area.is_valid() {
        return Err(PlatformError::InvalidInput(
            "monitor work area has non-positive size".to_owned(),
        ));
    }

    // SAFETY: `hwnd` is a live overlay window supplied by GPUI.
    let current_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let mut style = current_style;
    style &= !((WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0) as isize);
    style |= WS_EX_TOOLWINDOW.0 as isize;
    // SAFETY: `hwnd` is valid and the ex-style bit mask is well-formed.
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        // An overlapped top-level HWND may acquire a default caption/frame.
        // Only GPUI draws the fences. The shared monitor HWND has no chrome.
        let frame = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (frame & !((WS_CAPTION.0 | WS_THICKFRAME.0) as isize)) | WS_POPUP.0 as isize,
        );
    }

    // SAFETY: All handles are valid; `area` is in physical pixels and
    // `SetWindowPos` places the overlay over the monitor work area without
    // stealing focus. `HWND_BOTTOM` keeps it under ordinary application
    // windows.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            area.x,
            area.y,
            i32::try_from(area.width).unwrap_or(i32::MAX),
            i32::try_from(area.height).unwrap_or(i32::MAX),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    }
    .map_err(|error| PlatformError::Io(format!("SetWindowPos overlay failed: {error}")))
}

/// Activate an overlay for keyboard input while keeping it below normal apps.
///
/// `SetForegroundWindow` alone can raise the window above application windows.
/// Immediately placing it back at `HWND_BOTTOM` keeps the desktop canvas at
/// the desktop layer while still receiving keyboard input for rename/delete.
pub fn activate_overlay(window: RawWindowHandle) -> Result<(), PlatformError> {
    let hwnd = raw_to_hwnd(window)?;
    if hwnd.0.is_null() {
        return Err(PlatformError::InvalidInput(
            "overlay HWND is null".to_owned(),
        ));
    }
    // SAFETY: `hwnd` is a live overlay window on the calling thread.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )
    }
    .map_err(|error| PlatformError::Io(format!("activate overlay failed: {error}")))
}

/// Show or hide an overlay without activating it.
///
/// GPUI creates `WindowKind::PopUp` windows with `WS_EX_TOPMOST` on Windows.
/// `attach_overlay` clears that bit so a shown overlay stays below ordinary
/// applications; this helper is used by the tray visibility toggle to hide
/// the transparent input surface completely when fences are disabled.
pub fn set_overlay_visible(window: RawWindowHandle, visible: bool) -> Result<(), PlatformError> {
    let hwnd = raw_to_hwnd(window)?;
    if hwnd.0.is_null() {
        return Err(PlatformError::InvalidInput(
            "overlay HWND is null".to_owned(),
        ));
    }
    if visible {
        // SAFETY: `hwnd` is a live overlay window. Showing without activation
        // and keeping it at the bottom of the z-order avoids covering apps.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | SWP_SHOWWINDOW,
            )
        }
        .map_err(|error| PlatformError::Io(format!("show overlay failed: {error}")))?;
    } else {
        // SAFETY: `hwnd` is a live overlay window. A hidden window no longer
        // participates in hit-testing, so native desktop input passes through.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    Ok(())
}

pub(super) fn detach_overlay(hwnd: HWND) -> Result<(), PlatformError> {
    if hwnd.0.is_null() {
        return Ok(());
    }
    uninstall_session_subclass(hwnd);
    let mut state = subclass_map();
    if let Some(map) = state.as_mut() {
        map.remove(&(hwnd.0 as isize));
    }
    Ok(())
}

/// Install system session-end handling on one overlay.
///
/// `WM_QUERYENDSESSION` is allowed through (`TRUE`). When
/// `WM_ENDSESSION` reports that the session is actually ending (`wParam != 0`),
/// native icons are restored synchronously before Windows terminates the app.
pub fn install_session_subclass(
    window: RawWindowHandle,
    host: Arc<dyn DesktopHost>,
) -> Result<(), PlatformError> {
    let hwnd = raw_to_hwnd(window)?;
    let key = hwnd.0 as isize;
    let mut map_guard = subclass_map();
    let map = map_guard.get_or_insert_with(HashMap::new);
    if map.contains_key(&key) {
        return Ok(());
    }
    // Store the host by HWND. No pointer into a freed allocation can outlive
    // detach even if Windows fails to remove a subclass.
    map.insert(key, host);
    // SAFETY: This is a live overlay HWND on its owning thread.
    let installed =
        unsafe { SetWindowSubclass(hwnd, Some(session_subclass_proc), SESSION_SUBCLASS_ID, 0) };
    if !installed.as_bool() {
        map.remove(&key);
        return Err(PlatformError::Io("无法安装系统会话结束处理程序".into()));
    }
    Ok(())
}

fn uninstall_session_subclass(hwnd: HWND) {
    // SAFETY: This operation is idempotent and safe on a still-live window.
    unsafe {
        let _ = RemoveWindowSubclass(hwnd, Some(session_subclass_proc), SESSION_SUBCLASS_ID);
    }
}

unsafe extern "system" fn session_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid: usize,
    _refdata: usize,
) -> LRESULT {
    if uid == SESSION_SUBCLASS_ID {
        if let Some(result) = super::shell_menu::forward(hwnd, msg, wparam, lparam) {
            return result;
        }
        // One transparent, frameless client covers the entire work area.
        // The canvas owns edge drags and activates itself after receiving the press.
        match msg {
            WM_SETTINGCHANGE
                if wparam.0 == SPI_SETDESKWALLPAPER.0 as usize
                    || wparam.0 == SPI_SETHIGHCONTRAST.0 as usize =>
            {
                WALLPAPER_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            // GPUI counts DOWN messages itself. A CS_DBLCLKS class substitutes
            // DBLCLK for the second DOWN, so forward exactly one client press.
            WM_LBUTTONDBLCLK => {
                return unsafe { DefSubclassProc(hwnd, WM_LBUTTONDOWN, wparam, lparam) };
            }
            _ => {}
        }
        if msg == WM_QUERYENDSESSION {
            return LRESULT(1);
        }
        if msg == WM_ENDSESSION && wparam.0 != 0 {
            let host = subclass_map()
                .as_ref()
                .and_then(|map| map.get(&(hwnd.0 as isize)).cloned());
            if let Some(host) = host {
                let _ = host.restore_native_desktop();
            }
        }
    }
    // SAFETY: Forwarding to the next subclass/window procedure is required by
    // the Shell subclass contract.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

fn subclass_map() -> std::sync::MutexGuard<'static, Option<SessionHosts>> {
    SUBCLASS_DATA.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Read once per overlay render so changes apply without restarting Explorer.
pub fn high_contrast_enabled() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};

    let mut settings = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: SPI_GETHIGHCONTRAST writes one initialized, correctly sized
    // HIGHCONTRASTW synchronously. We only inspect the returned flags.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            Some((&raw mut settings).cast()),
            Default::default(),
        )
    };
    result.is_ok() && settings.dwFlags.contains(HCF_HIGHCONTRASTON)
}

// Coalesce broadcasts to every monitor HWND without doing COM or file I/O in WndProc.
static WALLPAPER_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn wallpaper_revision() -> u64 {
    WALLPAPER_REVISION.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFit {
    Fill,
    Stretch,
}

/// Only a static image common to all displays has an unambiguous mapping here.
pub fn static_wallpaper() -> Option<(std::path::PathBuf, WallpaperFit)> {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::{
        DSS_DISABLED_BY_REMOTE_SESSION, DSS_SLIDESHOW, DWPOS_FILL, DWPOS_STRETCH, DesktopWallpaper,
        IDesktopWallpaper,
    };
    use windows::core::PCWSTR;

    let _com = super::com::ComGuard::enter().ok()?;
    // SAFETY: COM remains initialized until the interface is released. The
    // Shell allocates the string, which is copied and freed on this thread.
    unsafe {
        let desktop: IDesktopWallpaper =
            CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        if desktop.GetStatus().ok()?.0 & (DSS_SLIDESHOW.0 | DSS_DISABLED_BY_REMOTE_SESSION.0) != 0 {
            return None;
        }
        let fit = match desktop.GetPosition().ok()? {
            DWPOS_FILL => WallpaperFit::Fill,
            DWPOS_STRETCH => WallpaperFit::Stretch,
            _ => return None,
        };
        let raw = desktop.GetWallpaper(PCWSTR::null()).ok()?;
        if raw.is_null() {
            return None;
        }
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        let path = std::path::PathBuf::from(path.ok()?);
        // Limit wallpaper loads to fixed drives, excluding mapped network shares.
        let Some(std::path::Component::Prefix(prefix)) = path.components().next() else {
            return None;
        };
        let std::path::Prefix::Disk(letter) = prefix.kind() else {
            return None;
        };
        let root = [letter as u16, 58, 92, 0];
        if !path.is_absolute()
            || windows::Win32::Storage::FileSystem::GetDriveTypeW(PCWSTR(root.as_ptr())) != 3
        {
            return None;
        }
        Some((path, fit))
    }
}

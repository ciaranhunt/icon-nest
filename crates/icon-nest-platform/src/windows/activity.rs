//! A small topmost client, separate from the full desktop input surface.
use super::desktop_window::raw_to_hwnd;
use raw_window_handle::RawWindowHandle;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn no_activate(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    // SAFETY: Forward unhandled messages on the same subclass chain.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub fn place(raw: RawWindowHandle, x: i32, y: i32, width: i32, height: i32) -> bool {
    let Ok(hwnd) = raw_to_hwnd(raw) else {
        return false;
    };
    // SAFETY: GPUI owns this popup on the calling thread. Override GPUI's
    // MA_ACTIVATE before showing, even for clicks on controls.
    unsafe {
        if !SetWindowSubclass(hwnd, Some(no_activate), 0x494e4143, 0).as_bool() {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            style | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize,
        );
        SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP.0 as isize);
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        )
        .is_ok()
    }
}

pub fn clip(raw: RawWindowHandle, left: i32, width: i32, height: i32, diameter: i32) -> bool {
    let Ok(hwnd) = raw_to_hwnd(raw) else {
        return false;
    };
    // SAFETY: Windows takes ownership only on successful SetWindowRgn.
    unsafe {
        let region = CreateRoundRectRgn(left, 0, left + width + 1, height + 1, diameter, diameter);
        if region.0.is_null() {
            return false;
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return false;
        }
    }
    true
}

#[derive(Clone, Copy)]
pub enum Command {
    Previous,
    Toggle,
    Next,
}

#[derive(Default, Clone, PartialEq)]
pub struct Media {
    pub title: String,
    pub playing: bool,
    pub previous: bool,
    pub toggle: bool,
    pub next: bool,
}

fn snapshot(manager: &Manager, command: Option<Command>) -> windows_core::Result<Media> {
    let session = manager.GetCurrentSession()?;
    if let Some(cmd) = command {
        let operation = match cmd {
            Command::Previous => session.TrySkipPreviousAsync(),
            Command::Toggle => session.TryTogglePlayPauseAsync(),
            Command::Next => session.TrySkipNextAsync(),
        }?;
        operation.join()?;
    }
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string_lossy();
    let artist = props.Artist()?.to_string_lossy();
    Ok(Media {
        title: if artist.is_empty() {
            title
        } else {
            format!("{title} · {artist}")
        },
        playing: info.PlaybackStatus()? == Status::Playing,
        previous: controls.IsPreviousEnabled()?,
        toggle: controls.IsPlayPauseToggleEnabled()?,
        next: controls.IsNextEnabled()?,
    })
}

/// One apartment per enabled service. No waits or COM objects on the UI thread.
pub fn listen() -> (SyncSender<Command>, Receiver<Media>) {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    let (tx, rx) = mpsc::sync_channel(1);
    let (publish, updates) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        // SAFETY: Fresh worker, with all WinRT objects dropped before teardown.
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        if let Ok(manager) = Manager::RequestAsync().and_then(|op| op.join()) {
            let mut command = None;
            loop {
                let _ = publish.try_send(snapshot(&manager, command).unwrap_or_default());
                command = match rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => break,
                };
            }
        }
        unsafe { RoUninitialize() };
    });
    (tx, updates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::Win32WindowHandle;
    use std::num::NonZeroIsize;
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion};
    use windows_core::w;

    #[test]
    fn popup_is_topmost_nonactivating_and_clipped_to_capsule() {
        // SAFETY: The test owns a disposable HWND on the current thread.
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Island test"),
                WS_POPUP,
                0,
                0,
                360,
                184,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let raw = RawWindowHandle::Win32(Win32WindowHandle::new(
                NonZeroIsize::new(hwnd.0 as isize).unwrap(),
            ));
            assert!(clip(raw, 80, 200, 36, 36));
            assert!(place(raw, 10, 10, 360, 184));
            let flags = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            for flag in [WS_EX_TOPMOST, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW] {
                assert_ne!(flags & flag.0, 0);
            }
            assert_eq!(
                SendMessageW(hwnd, WM_MOUSEACTIVATE, None, None).0,
                MA_NOACTIVATE as isize
            );
            let r = CreateRectRgn(0, 0, 0, 0);
            let _ = GetWindowRgn(hwnd, r);
            assert!(PtInRegion(r, 180, 18).as_bool());
            assert!(!PtInRegion(r, 180, 90).as_bool());
            assert!(clip(raw, 0, 360, 184, 36));
            let _ = GetWindowRgn(hwnd, r);
            assert!(PtInRegion(r, 180, 90).as_bool());
            let _ = DeleteObject(r.into());
            DestroyWindow(hwnd).unwrap();
        }
    }
}

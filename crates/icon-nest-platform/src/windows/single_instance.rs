//! Named-mutex single instance plus a message-only IPC window.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender, bounded};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, TranslateMessage,
    WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

use crate::{PlatformError, SingleInstanceGuard, SingleInstanceOutcome};

const IPC_CLASS: PCWSTR = w!("IconNest.Ipc");
const IPC_TITLE: PCWSTR = w!("IconNestIpc");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcMessage {
    Show,
    Restore,
}

static IPC_SENDER: OnceLock<Sender<IpcMessage>> = OnceLock::new();

/// Background listener for messages sent by a second process.
pub struct IpcServer {
    receiver: Receiver<IpcMessage>,
    window: Arc<AtomicIsize>,
}

impl IpcServer {
    pub fn start() -> Result<Self, PlatformError> {
        let (sender, receiver) = bounded(32);
        IPC_SENDER
            .set(sender)
            .map_err(|_| PlatformError::InvalidInput("IPC listener already started".to_owned()))?;
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<isize, String>>();
        let window = Arc::new(AtomicIsize::new(0));
        let thread_window = Arc::clone(&window);
        thread::Builder::new()
            .name("icon-nest-ipc".to_owned())
            .spawn(move || run_ipc_thread(&ready_tx, &thread_window))
            .map_err(|error| PlatformError::Io(format!("spawn IPC thread: {error}")))?;
        let hwnd = ready_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|error| PlatformError::Timeout(format!("IPC window startup: {error}")))?
            .map_err(PlatformError::Io)?;
        window.store(hwnd, Ordering::Release);
        Ok(Self { receiver, window })
    }

    pub fn receiver(&self) -> &Receiver<IpcMessage> {
        &self.receiver
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let raw = self.window.swap(0, Ordering::AcqRel);
        if raw != 0 {
            // SAFETY: The listener thread owns this window and remains alive
            // until it processes WM_CLOSE and exits its message loop.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

pub fn acquire_single_instance() -> Result<SingleInstanceOutcome, PlatformError> {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".to_owned());
    let sanitized: String = user
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let name = format!("Local\\IconNest-{sanitized}");
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 mutex name.
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) }
        .map_err(|error| PlatformError::Io(format!("create Icon Nest mutex: {error}")))?;
    // SAFETY: `GetLastError` is read immediately after `CreateMutexW`.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already_exists {
        // SAFETY: We own this duplicate handle and must close it.
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Ok(SingleInstanceOutcome::AlreadyRunning);
    }
    let raw_handle = handle.0 as isize;
    Ok(SingleInstanceOutcome::Primary(SingleInstanceGuard::new(
        move || {
            // SAFETY: The guard owns the mutex handle until drop.
            unsafe {
                let _ = CloseHandle(windows::Win32::Foundation::HANDLE(
                    raw_handle as *mut c_void,
                ));
            }
        },
    )))
}

pub fn broadcast_show() -> bool {
    broadcast(show_message())
}

pub fn broadcast_restore() -> bool {
    broadcast(restore_message())
}

fn broadcast(message: u32) -> bool {
    // SAFETY: The class and title are static NUL-terminated strings.
    match unsafe { FindWindowW(IPC_CLASS, IPC_TITLE) } {
        Ok(hwnd) => {
            // SAFETY: Posting to a validated window is non-blocking.
            unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)) }.is_ok()
        }
        Err(_) => false,
    }
}

fn run_ipc_thread(
    ready_tx: &std::sync::mpsc::Sender<Result<isize, String>>,
    window: &Arc<AtomicIsize>,
) {
    // SAFETY: `GetModuleHandleW(None)` returns the current executable module.
    let instance = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => HINSTANCE(module.0),
        Err(error) => {
            let _ = ready_tx.send(Err(format!("GetModuleHandleW failed: {error}")));
            return;
        }
    };
    let class = WNDCLASSW {
        lpfnWndProc: Some(ipc_window_proc),
        hInstance: instance,
        lpszClassName: IPC_CLASS,
        ..Default::default()
    };
    // SAFETY: The class structure and strings live for the duration of the
    // call. A duplicate class registration is harmless in this single process.
    let atom = unsafe { RegisterClassW(&class) };
    if atom == 0 {
        // SAFETY: Reading last error immediately after RegisterClassW.
        let last_error = unsafe { GetLastError() };
        if last_error.0 != 1410 {
            let _ = ready_tx.send(Err(format!(
                "RegisterClassW failed (Win32 error {})",
                last_error.0
            )));
            return;
        }
    }
    // SAFETY: The class is registered and the window is never shown.
    let hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            IPC_CLASS,
            IPC_TITLE,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(error) => {
            let _ = ready_tx.send(Err(format!("CreateWindowExW failed: {error}")));
            return;
        }
    };
    window.store(hwnd.0 as isize, Ordering::Release);
    let _ = ready_tx.send(Ok(hwnd.0 as isize));

    let mut message = MSG::default();
    loop {
        // SAFETY: The message structure is writable and no thread filter is
        // applied. GetMessageW returns 0 for WM_QUIT and -1 for errors.
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if !status.as_bool() {
            break;
        }
        // SAFETY: Standard Win32 message translation and dispatch.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn ipc_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == show_message() {
        if let Some(sender) = IPC_SENDER.get() {
            let _ = sender.try_send(IpcMessage::Show);
        }
        return LRESULT(0);
    }
    if msg == restore_message() {
        if let Some(sender) = IPC_SENDER.get() {
            let _ = sender.try_send(IpcMessage::Restore);
        }
        return LRESULT(0);
    }
    if msg == WM_CLOSE {
        // SAFETY: `hwnd` is the live IPC window.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    if msg == WM_DESTROY {
        // SAFETY: Ends this thread's message loop.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: Default handling for all other messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn show_message() -> u32 {
    // SAFETY: Static NUL-terminated message name; registration is idempotent.
    unsafe { RegisterWindowMessageW(w!("IconNest.ShowWindow")) }
}

fn restore_message() -> u32 {
    // SAFETY: Static NUL-terminated message name; registration is idempotent.
    unsafe { RegisterWindowMessageW(w!("IconNest.RestoreDesktop")) }
}

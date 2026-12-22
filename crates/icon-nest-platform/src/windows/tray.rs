//! Dedicated Win32 tray thread with all mandatory menu actions.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use async_channel::{TrySendError, bounded};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_QUIT,
};

use crate::{PlatformError, TrayEvent, TrayHandle, TrayMenuAction, TrayMenuSpec};

const TRAY_CHANNEL_CAPACITY: usize = 64;
const TRAY_ICON_SIZE: u32 = 32;

pub(super) fn start_tray(menu_spec: TrayMenuSpec) -> Result<TrayHandle, PlatformError> {
    if !menu_spec.has_required_items() {
        return Err(PlatformError::InvalidInput(
            "tray menu is missing mandatory actions".to_owned(),
        ));
    }
    let (sender, receiver) = bounded(TRAY_CHANNEL_CAPACITY);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();

    thread::Builder::new()
        .name("icon-nest-tray".to_owned())
        .spawn(move || run_tray_thread(menu_spec, sender, &ready_tx))
        .map_err(|error| PlatformError::Io(format!("spawn tray thread: {error}")))?;

    let thread_id = ready_rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|error| PlatformError::Timeout(format!("tray startup: {error}")))?
        .map_err(PlatformError::Io)?;

    Ok(TrayHandle::with_shutdown(receiver, move || {
        // SAFETY: Posting WM_QUIT wakes the tray thread's GetMessageW loop.
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }))
}

fn run_tray_thread(
    menu_spec: TrayMenuSpec,
    sender: async_channel::Sender<TrayEvent>,
    ready_tx: &std::sync::mpsc::Sender<Result<u32, String>>,
) {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let Some(action) = action_from_code(&event.id.0) else {
            return;
        };
        match sender.try_send(TrayEvent::Action(action)) {
            Ok(()) | Err(TrySendError::Closed(_)) => {}
            Err(TrySendError::Full(_)) => {
                let _ = sender.try_send(TrayEvent::Action(action));
            }
        }
    })));

    let menu = Menu::new();
    for item in &menu_spec.items {
        let menu_item = MenuItem::with_id(
            MenuId::new(action_code(item.action)),
            &item.label,
            item.enabled,
            None,
        );
        if let Err(error) = menu.append(&menu_item) {
            let _ = ready_tx.send(Err(format!("append tray menu item: {error}")));
            return;
        }
    }

    let icon = match Icon::from_rgba(tray_icon_rgba(), TRAY_ICON_SIZE, TRAY_ICON_SIZE) {
        Ok(icon) => icon,
        Err(error) => {
            let _ = ready_tx.send(Err(format!("create tray icon: {error}")));
            return;
        }
    };
    let tray = match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Icon Nest")
        .with_icon(icon)
        .with_menu_on_right_click(true)
        .build()
    {
        Ok(tray) => tray,
        Err(error) => {
            let _ = ready_tx.send(Err(format!("build tray icon: {error}")));
            return;
        }
    };
    // SAFETY: Returns the OS thread ID for the dedicated tray message loop.
    let thread_id = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    let _ = ready_tx.send(Ok(thread_id));

    let mut message = MSG::default();
    loop {
        // SAFETY: The message structure is writable and bound to this thread.
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if !status.as_bool() {
            break;
        }
        // SAFETY: Standard Win32 translation and dispatch.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    drop(tray);
}

const fn action_code(action: TrayMenuAction) -> &'static str {
    match action {
        TrayMenuAction::NewFence => "new-fence",
        TrayMenuAction::ToggleFencesVisible => "toggle-fences-visible",
        TrayMenuAction::ToggleCollapseAll => "toggle-collapse-all",
        TrayMenuAction::ToggleLockAll => "toggle-lock-all",
        TrayMenuAction::RestoreNativeDesktop => "restore-native-desktop",
        TrayMenuAction::Exit => "exit",
    }
}

fn action_from_code(code: &str) -> Option<TrayMenuAction> {
    match code {
        "new-fence" => Some(TrayMenuAction::NewFence),
        "toggle-fences-visible" => Some(TrayMenuAction::ToggleFencesVisible),
        "toggle-collapse-all" => Some(TrayMenuAction::ToggleCollapseAll),
        "toggle-lock-all" => Some(TrayMenuAction::ToggleLockAll),
        "restore-native-desktop" => Some(TrayMenuAction::RestoreNativeDesktop),
        "exit" => Some(TrayMenuAction::Exit),
        _ => None,
    }
}

fn tray_icon_rgba() -> Vec<u8> {
    let mut rgba = vec![0u8; (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize];
    for y in 4..28 {
        for x in 4..28 {
            let index = ((y * TRAY_ICON_SIZE + x) * 4) as usize;
            let rail = !(7..25).contains(&x) || !(7..25).contains(&y);
            let divider = (13..15).contains(&x) || (13..15).contains(&y);
            rgba[index..index + 4].copy_from_slice(if rail || divider {
                &[226, 232, 240, 255]
            } else {
                &[37, 99, 235, 255]
            });
        }
    }
    rgba
}

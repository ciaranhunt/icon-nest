//! Native Windows desktop host.
//!
//! This module owns every Win32/COM/Shell call behind `DesktopHost`:
//! monitor discovery, desktop Shell enumeration and item operations, icon
//! extraction, overlay placement, native icon takeover/recovery, tray, single
//! instance, and startup registration.

mod com;
mod desktop_window;
mod drag_out;
mod monitors;
mod shell_icons;
mod shell_items;
mod shell_menu;
mod shell_ops;
mod single_instance;
mod startup;
mod takeover;
mod tray;
mod watcher;
mod workers;

use std::sync::{Mutex, OnceLock, PoisonError};

use async_channel::{Receiver, bounded};
use icon_nest_domain::{
    DesktopEvent, DesktopItem, ItemId, MonitorSnapshot, TakeoverSession, TakeoverSessionStore,
    default_session_path,
};
use raw_window_handle::RawWindowHandle;

use crate::{
    DesktopHost, DragEffect, DragOutResult, IconBitmap, PlatformError, RestoreResult,
    TakeoverHandle, TrayHandle, TrayMenuSpec,
};

pub(crate) const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Windows implementation of [`DesktopHost`].
pub(crate) struct WindowsDesktopHost {
    event_receiver: OnceLock<Receiver<DesktopEvent>>,
    session_store: TakeoverSessionStore,
    state: Mutex<HostState>,
}

#[derive(Debug, Default)]
pub(super) struct HostState {
    pub session: Option<TakeoverSession>,
    pub overlays: Vec<isize>,
}

impl WindowsDesktopHost {
    pub(crate) fn new() -> Self {
        let session_path = default_session_path().unwrap_or_else(|| {
            std::env::temp_dir()
                .join("IconNest")
                .join("takeover-session.json")
        });
        Self {
            event_receiver: OnceLock::new(),
            session_store: TakeoverSessionStore::new(session_path),
            state: Mutex::new(HostState::default()),
        }
    }

    pub(super) fn lock_state(&self) -> std::sync::MutexGuard<'_, HostState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) const fn session_store(&self) -> &TakeoverSessionStore {
        &self.session_store
    }
}

impl DesktopHost for WindowsDesktopHost {
    fn monitors(&self) -> Result<Vec<MonitorSnapshot>, PlatformError> {
        monitors::enumerate_monitors()
    }

    fn enumerate_items(&self) -> Result<Vec<DesktopItem>, PlatformError> {
        workers::shell(5, shell_items::enumerate_desktop_items)
    }

    fn extract_icon(
        &self,
        item_id: &ItemId,
        size_px: u32,
        dpi: u32,
    ) -> Result<IconBitmap, PlatformError> {
        let id = item_id.clone();
        workers::icon(move || shell_icons::extract_icon(&id, size_px, dpi))
    }

    fn open_item(&self, item_id: &ItemId) -> Result<(), PlatformError> {
        let id = item_id.clone();
        workers::shell(10, move || shell_ops::open_item(&id))
    }

    fn rename_item(&self, item_id: &ItemId, new_name: &str) -> Result<DesktopItem, PlatformError> {
        let (id, name) = (item_id.clone(), new_name.to_owned());
        workers::shell(10, move || shell_ops::rename_item(&id, &name))
    }

    fn delete_items(&self, item_ids: &[ItemId]) -> Result<(), PlatformError> {
        let ids = item_ids.to_vec();
        workers::shell(10, move || shell_ops::delete_items(&ids))
    }

    fn import_external_paths(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<ItemId>, PlatformError> {
        let paths = paths.to_vec();
        workers::shell(60, move || shell_ops::import_external_paths(&paths))
    }

    fn start_drag_out(
        &self,
        window: RawWindowHandle,
        item_ids: &[ItemId],
        allowed_effect: DragEffect,
    ) -> Result<DragOutResult, PlatformError> {
        drag_out::start_drag_out(window, item_ids, allowed_effect)
    }

    fn attach_overlay(
        &self,
        window: RawWindowHandle,
        monitor: &MonitorSnapshot,
    ) -> Result<(), PlatformError> {
        let hwnd = desktop_window::raw_to_hwnd(window)?;
        desktop_window::attach_overlay(hwnd, monitor)?;
        let mut state = self.lock_state();
        let raw = hwnd.0 as isize;
        if !state.overlays.contains(&raw) {
            state.overlays.push(raw);
        }
        Ok(())
    }

    fn detach_overlay(&self, window: RawWindowHandle) -> Result<(), PlatformError> {
        let hwnd = desktop_window::raw_to_hwnd(window)?;
        desktop_window::detach_overlay(hwnd)?;
        let raw = hwnd.0 as isize;
        self.lock_state().overlays.retain(|value| *value != raw);
        Ok(())
    }

    fn begin_takeover(
        &self,
        overlays: &[RawWindowHandle],
    ) -> Result<TakeoverHandle, PlatformError> {
        takeover::begin_takeover(self, overlays)
    }

    fn end_takeover(&self) -> Result<(), PlatformError> {
        takeover::restore_native_desktop(self).map(|_| ())
    }

    fn restore_native_desktop(&self) -> Result<RestoreResult, PlatformError> {
        takeover::restore_native_desktop(self)
    }

    fn restore_session_visibility(&self, visible: bool) -> Result<RestoreResult, PlatformError> {
        takeover::restore_visibility(visible)
    }

    fn subscribe(&self) -> Receiver<DesktopEvent> {
        self.event_receiver
            .get_or_init(|| {
                let (sender, receiver) = bounded(EVENT_CHANNEL_CAPACITY);
                watcher::spawn(sender);
                receiver
            })
            .clone()
    }

    fn set_start_with_windows(&self, enabled: bool) -> Result<(), PlatformError> {
        startup::set_start_with_windows(enabled)
    }

    fn start_tray(&self, menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError> {
        tray::start_tray(menu)
    }
}

/// Elevated Explorer clients cannot reliably accept ordinary desktop drops.
pub fn running_elevated() -> bool {
    // SAFETY: This checks the current process token and changes no privileges.
    unsafe { ::windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

pub use desktop_window::{
    WallpaperFit, activate_overlay, high_contrast_enabled, install_session_subclass,
    set_overlay_visible, static_wallpaper, wallpaper_revision,
};
pub use shell_menu::{ShellMenuResult, show_shell_menu};
pub use single_instance::{
    IpcMessage, IpcServer, acquire_single_instance, broadcast_restore, broadcast_show,
};

/// Hide the console window created for a double-clicked GUI launch.
///
/// When the process shares a console with a terminal, the terminal is left
/// alone so command-line usage such as `--version` and `--restore` still works.
pub fn hide_console_window_if_owned() {
    use windows::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

    // SAFETY: These calls only inspect and hide the current process console.
    unsafe {
        let console = GetConsoleWindow();
        if console.0.is_null() {
            return;
        }
        let mut processes = [0u32; 2];
        let count = GetConsoleProcessList(&mut processes);
        if count <= 1 {
            let _ = ShowWindow(console, SW_HIDE);
        }
    }
}

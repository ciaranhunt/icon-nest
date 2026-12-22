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
mod shell_ops;
mod single_instance;
mod startup;
mod takeover;
mod tray;
mod watcher;

use std::sync::{Mutex, PoisonError};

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
    event_receiver: Receiver<DesktopEvent>,
    session_store: TakeoverSessionStore,
    state: Mutex<HostState>,
}

#[derive(Debug, Default)]
pub(super) struct HostState {
    pub session: Option<TakeoverSession>,
    pub guard_pid: Option<u32>,
    pub overlays: Vec<isize>,
}

impl WindowsDesktopHost {
    pub(crate) fn new() -> Self {
        let (event_sender, event_receiver) = bounded(EVENT_CHANNEL_CAPACITY);
        let session_path = default_session_path().unwrap_or_else(|| {
            std::env::temp_dir()
                .join("IconNest")
                .join("takeover-session.json")
        });
        watcher::spawn(event_sender.clone());
        Self {
            event_receiver,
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
        shell_items::enumerate_desktop_items()
    }

    fn extract_icon(
        &self,
        item_id: &ItemId,
        size_px: u32,
        dpi: u32,
    ) -> Result<IconBitmap, PlatformError> {
        shell_icons::extract_icon(item_id, size_px, dpi)
    }

    fn open_item(&self, item_id: &ItemId) -> Result<(), PlatformError> {
        shell_ops::open_item(item_id)
    }

    fn rename_item(&self, item_id: &ItemId, new_name: &str) -> Result<DesktopItem, PlatformError> {
        shell_ops::rename_item(item_id, new_name)
    }

    fn delete_items(&self, item_ids: &[ItemId]) -> Result<(), PlatformError> {
        shell_ops::delete_items(item_ids)
    }

    fn import_external_paths(
        &self,
        paths: &[std::path::PathBuf],
    ) -> Result<Vec<ItemId>, PlatformError> {
        shell_ops::import_external_paths(paths)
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

    fn subscribe(&self) -> Receiver<DesktopEvent> {
        self.event_receiver.clone()
    }

    fn set_start_with_windows(&self, enabled: bool) -> Result<(), PlatformError> {
        startup::set_start_with_windows(enabled)
    }

    fn start_tray(&self, menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError> {
        tray::start_tray(menu)
    }
}

pub use desktop_window::{install_session_subclass, set_overlay_visible};
pub use single_instance::{
    IpcMessage, IpcServer, acquire_single_instance, broadcast_restore, broadcast_show,
};

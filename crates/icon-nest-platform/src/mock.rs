use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_channel::{Receiver, Sender, bounded};
use icon_nest_domain::{
    DesktopEvent, DesktopItem, ItemCapabilities, ItemId, ItemType, MonitorSnapshot,
    TakeoverSession, TakeoverStatus, now_unix_ms,
};
use raw_window_handle::RawWindowHandle;
use uuid::Uuid;

use crate::{
    DesktopHost, DragEffect, DragOutResult, IconBitmap, PlatformError, RestoreResult,
    TakeoverHandle, TrayEvent, TrayHandle, TrayMenuSpec,
};

const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Controllable desktop host used by domain, UI, and CLI tests.
pub struct MockDesktopHost {
    state: Arc<Mutex<MockState>>,
    event_sender: Sender<DesktopEvent>,
    event_receiver: Receiver<DesktopEvent>,
    next_request_id: AtomicU64,
}

#[derive(Debug)]
struct MockState {
    monitors: Vec<MonitorSnapshot>,
    items: Vec<DesktopItem>,
    icons: HashMap<(ItemId, u32, u32), IconBitmap>,
    monitor_error: Option<PlatformError>,
    enumerate_error: Option<PlatformError>,
    open_error: Option<PlatformError>,
    rename_error: Option<PlatformError>,
    delete_error: Option<PlatformError>,
    import_error: Option<PlatformError>,
    import_result: Vec<ItemId>,
    drag_error: Option<PlatformError>,
    drag_result: DragOutResult,
    marker_error: Option<PlatformError>,
    guard_error: Option<PlatformError>,
    restore_error: Option<PlatformError>,
    startup_error: Option<PlatformError>,
    tray_error: Option<PlatformError>,
    session: Option<TakeoverSession>,
    last_restore_result: RestoreResult,
    start_with_windows: bool,
    last_tray_menu: Option<TrayMenuSpec>,
    tray_sender: Option<Sender<TrayEvent>>,
    calls: Vec<String>,
    overlays: Vec<String>,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            items: Vec::new(),
            icons: HashMap::new(),
            monitor_error: None,
            enumerate_error: None,
            open_error: None,
            rename_error: None,
            delete_error: None,
            import_error: None,
            import_result: Vec::new(),
            drag_error: None,
            drag_result: DragOutResult {
                effect: DragEffect::CopyOrMove,
                target: None,
            },
            marker_error: None,
            guard_error: None,
            restore_error: None,
            startup_error: None,
            tray_error: None,
            session: None,
            last_restore_result: RestoreResult::NothingToRestore,
            start_with_windows: false,
            last_tray_menu: None,
            tray_sender: None,
            calls: Vec::new(),
            overlays: Vec::new(),
        }
    }
}

impl MockDesktopHost {
    #[must_use]
    pub fn new() -> Self {
        let (event_sender, event_receiver) = bounded(EVENT_CHANNEL_CAPACITY);
        Self {
            state: Arc::new(Mutex::new(MockState::default())),
            event_sender,
            event_receiver,
            next_request_id: AtomicU64::new(1),
        }
    }

    pub fn set_monitors(&self, monitors: Vec<MonitorSnapshot>) {
        self.with_state(|state| state.monitors = monitors);
    }

    pub fn set_items(&self, items: Vec<DesktopItem>) {
        self.with_state(|state| state.items = items);
    }

    pub fn set_icon(&self, item_id: impl Into<ItemId>, size_px: u32, dpi: u32, icon: IconBitmap) {
        self.with_state(|state| {
            state.icons.insert((item_id.into(), size_px, dpi), icon);
        });
    }

    pub fn set_errors(&self, errors: MockErrors) {
        self.with_state(|state| {
            state.monitor_error = errors.monitor;
            state.enumerate_error = errors.enumerate;
            state.open_error = errors.open;
            state.rename_error = errors.rename;
            state.delete_error = errors.delete;
            state.import_error = errors.import;
            state.drag_error = errors.drag;
            state.marker_error = errors.marker;
            state.guard_error = errors.guard;
            state.restore_error = errors.restore;
            state.startup_error = errors.startup;
            state.tray_error = errors.tray;
        });
    }

    pub fn set_drag_result(&self, result: DragOutResult) {
        self.with_state(|state| state.drag_result = result);
    }

    pub fn set_import_result(&self, item_ids: Vec<ItemId>) {
        self.with_state(|state| state.import_result = item_ids);
    }

    pub fn set_restore_error(&self, error: Option<PlatformError>) {
        self.with_state(|state| state.restore_error = error);
    }

    pub fn emit_event(&self, event: DesktopEvent) {
        let _ = self.event_sender.try_send(event);
    }

    pub fn emit_tray_action(&self, event: TrayEvent) -> Result<(), PlatformError> {
        self.with_state(|state| {
            let sender = state.tray_sender.as_ref().ok_or_else(|| {
                PlatformError::InvalidInput("tray has not been started".to_owned())
            })?;
            sender
                .try_send(event)
                .map_err(|error| PlatformError::Io(error.to_string()))
        })
    }

    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.with_state(|state| state.calls.clone())
    }

    #[must_use]
    pub fn session(&self) -> Option<TakeoverSession> {
        self.with_state(|state| state.session.clone())
    }

    #[must_use]
    pub fn start_with_windows(&self) -> bool {
        self.with_state(|state| state.start_with_windows)
    }

    #[must_use]
    pub fn last_restore_result(&self) -> RestoreResult {
        self.with_state(|state| state.last_restore_result)
    }

    #[must_use]
    pub fn next_icon_request_id(&self) -> u64 {
        self.next_request_id.fetch_add(1, Ordering::Relaxed)
    }

    fn record(&self, call: impl Into<String>) {
        self.with_state(|state| state.calls.push(call.into()));
    }

    fn with_state<T>(&self, action: impl FnOnce(&mut MockState) -> T) -> T {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        action(&mut guard)
    }
}

impl Default for MockDesktopHost {
    fn default() -> Self {
        Self::new()
    }
}

/// Error injection bundle for `MockDesktopHost`.
#[derive(Debug, Clone, Default)]
pub struct MockErrors {
    pub monitor: Option<PlatformError>,
    pub enumerate: Option<PlatformError>,
    pub open: Option<PlatformError>,
    pub rename: Option<PlatformError>,
    pub delete: Option<PlatformError>,
    pub import: Option<PlatformError>,
    pub drag: Option<PlatformError>,
    pub marker: Option<PlatformError>,
    pub guard: Option<PlatformError>,
    pub restore: Option<PlatformError>,
    pub startup: Option<PlatformError>,
    pub tray: Option<PlatformError>,
}

impl DesktopHost for MockDesktopHost {
    fn monitors(&self) -> Result<Vec<MonitorSnapshot>, PlatformError> {
        self.record("monitors");
        self.with_state(|state| {
            if let Some(error) = &state.monitor_error {
                return Err(error.clone());
            }
            Ok(state.monitors.clone())
        })
    }

    fn enumerate_items(&self) -> Result<Vec<DesktopItem>, PlatformError> {
        self.record("enumerate_items");
        self.with_state(|state| {
            if let Some(error) = &state.enumerate_error {
                return Err(error.clone());
            }
            Ok(state.items.clone())
        })
    }

    fn extract_icon(
        &self,
        item_id: &ItemId,
        size_px: u32,
        dpi: u32,
    ) -> Result<IconBitmap, PlatformError> {
        self.record(format!("extract_icon:{item_id}:{size_px}:{dpi}"));
        self.with_state(|state| {
            state
                .icons
                .get(&(item_id.clone(), size_px, dpi))
                .cloned()
                .ok_or_else(|| PlatformError::ItemNotFound(item_id.clone()))
        })
    }

    fn open_item(&self, item_id: &ItemId) -> Result<(), PlatformError> {
        self.record(format!("open_item:{item_id}"));
        self.with_state(|state| {
            if let Some(error) = &state.open_error {
                return Err(error.clone());
            }
            if state.items.iter().any(|item| &item.id == item_id) {
                Ok(())
            } else {
                Err(PlatformError::ItemNotFound(item_id.clone()))
            }
        })
    }

    fn rename_item(&self, item_id: &ItemId, new_name: &str) -> Result<DesktopItem, PlatformError> {
        self.record(format!("rename_item:{item_id}:{new_name}"));
        self.with_state(|state| {
            if let Some(error) = &state.rename_error {
                return Err(error.clone());
            }
            let item = state
                .items
                .iter_mut()
                .find(|item| &item.id == item_id)
                .ok_or_else(|| PlatformError::ItemNotFound(item_id.clone()))?;
            if !item.capabilities.can_rename {
                return Err(PlatformError::NotSupported(
                    "item cannot be renamed".to_owned(),
                ));
            }
            if new_name.trim().is_empty() {
                return Err(PlatformError::InvalidInput(
                    "new name must not be empty".to_owned(),
                ));
            }
            item.display_name = new_name.trim().to_owned();
            Ok(item.clone())
        })
    }

    fn delete_items(&self, item_ids: &[ItemId]) -> Result<(), PlatformError> {
        self.record(format!("delete_items:{}", item_ids.join(",")));
        self.with_state(|state| {
            if let Some(error) = &state.delete_error {
                return Err(error.clone());
            }
            for item_id in item_ids {
                let Some(item) = state.items.iter().find(|item| &item.id == item_id) else {
                    return Err(PlatformError::ItemNotFound(item_id.clone()));
                };
                if !item.capabilities.can_delete {
                    return Err(PlatformError::NotSupported(format!(
                        "item '{item_id}' cannot be deleted"
                    )));
                }
            }
            state
                .items
                .retain(|item| !item_ids.iter().any(|id| id == &item.id));
            Ok(())
        })
    }

    fn import_external_paths(&self, paths: &[PathBuf]) -> Result<Vec<ItemId>, PlatformError> {
        self.record(format!(
            "import_external_paths:{}",
            paths
                .iter()
                .map(|path| path.to_string_lossy())
                .collect::<Vec<_>>()
                .join("|")
        ));
        self.with_state(|state| {
            if let Some(error) = &state.import_error {
                return Err(error.clone());
            }
            if !state.import_result.is_empty() {
                return Ok(state.import_result.clone());
            }
            let matched = paths
                .iter()
                .filter_map(|path| {
                    let path_text = path.to_string_lossy();
                    state
                        .items
                        .iter()
                        .find(|item| {
                            item.parsing_name.eq_ignore_ascii_case(&path_text)
                                || item.display_name.eq_ignore_ascii_case(
                                    path.file_name()
                                        .and_then(|name| name.to_str())
                                        .unwrap_or(""),
                                )
                        })
                        .map(|item| item.id.clone())
                })
                .collect();
            Ok(matched)
        })
    }

    fn start_drag_out(
        &self,
        _window: RawWindowHandle,
        item_ids: &[ItemId],
        allowed_effect: DragEffect,
    ) -> Result<DragOutResult, PlatformError> {
        self.record(format!("start_drag_out:{}", item_ids.join(",")));
        self.with_state(|state| {
            if let Some(error) = &state.drag_error {
                return Err(error.clone());
            }
            for item_id in item_ids {
                let Some(item) = state.items.iter().find(|item| &item.id == item_id) else {
                    return Err(PlatformError::ItemNotFound(item_id.clone()));
                };
                if !item.capabilities.can_drag_out {
                    return Err(PlatformError::NotSupported(format!(
                        "item '{item_id}' cannot be dragged out"
                    )));
                }
            }
            let mut result = state.drag_result.clone();
            if allowed_effect == DragEffect::Copy {
                result.effect = DragEffect::Copy;
            } else if allowed_effect == DragEffect::Move {
                result.effect = DragEffect::Move;
            }
            Ok(result)
        })
    }

    fn attach_overlay(
        &self,
        _window: RawWindowHandle,
        monitor: &MonitorSnapshot,
    ) -> Result<(), PlatformError> {
        self.record(format!("attach_overlay:{}", monitor.key));
        self.with_state(|state| {
            state.overlays.push(monitor.key.clone());
            Ok(())
        })
    }

    fn detach_overlay(&self, _window: RawWindowHandle) -> Result<(), PlatformError> {
        self.record("detach_overlay");
        self.with_state(|state| {
            state.overlays.clear();
            Ok(())
        })
    }

    fn begin_takeover(
        &self,
        overlays: &[RawWindowHandle],
    ) -> Result<TakeoverHandle, PlatformError> {
        self.record(format!("begin_takeover:{}", overlays.len()));
        self.with_state(|state| {
            if let Some(session) = &state.session
                && session.status.needs_restore()
            {
                return Ok(TakeoverHandle {
                    session_id: session.session_id,
                    native_icons_were_visible: session.native_icons_were_visible,
                    guard_pid: session.guard_pid,
                });
            }
            if let Some(error) = &state.marker_error {
                return Err(error.clone());
            }
            let mut session = TakeoverSession::new(std::process::id(), true, now_unix_ms());
            session.transition(TakeoverStatus::Preparing, now_unix_ms());
            if let Some(error) = &state.guard_error {
                return Err(error.clone());
            }
            session.guard_pid = Some(std::process::id().saturating_add(1));
            session.transition(TakeoverStatus::Active, now_unix_ms());
            let handle = TakeoverHandle {
                session_id: session.session_id,
                native_icons_were_visible: session.native_icons_were_visible,
                guard_pid: session.guard_pid,
            };
            state.session = Some(session);
            Ok(handle)
        })
    }

    fn end_takeover(&self) -> Result<(), PlatformError> {
        self.record("end_takeover");
        self.with_state(|state| {
            if let Some(error) = &state.restore_error {
                return Err(error.clone());
            }
            let Some(session) = state.session.as_mut() else {
                return Ok(());
            };
            if session.status.is_terminal() {
                return Ok(());
            }
            session.transition(TakeoverStatus::Restoring, now_unix_ms());
            session.transition(TakeoverStatus::Restored, now_unix_ms());
            Ok(())
        })
    }

    fn restore_native_desktop(&self) -> Result<RestoreResult, PlatformError> {
        self.record("restore_native_desktop");
        self.with_state(|state| {
            if let Some(error) = &state.restore_error {
                return Err(error.clone());
            }
            let result = match state.session.as_mut() {
                None => RestoreResult::NothingToRestore,
                Some(session) if session.status == TakeoverStatus::Restored => {
                    RestoreResult::AlreadyRestored
                }
                Some(session) => {
                    session.transition(TakeoverStatus::Restoring, now_unix_ms());
                    session.transition(TakeoverStatus::Restored, now_unix_ms());
                    RestoreResult::Restored
                }
            };
            state.last_restore_result = result;
            Ok(result)
        })
    }

    fn restore_session_visibility(&self, visible: bool) -> Result<RestoreResult, PlatformError> {
        self.record(format!("restore_session_visibility:{visible}"));
        self.with_state(|state| {
            if let Some(error) = &state.restore_error {
                return Err(error.clone());
            }
            Ok(RestoreResult::Restored)
        })
    }

    fn subscribe(&self) -> Receiver<DesktopEvent> {
        self.event_receiver.clone()
    }

    fn set_start_with_windows(&self, enabled: bool) -> Result<(), PlatformError> {
        self.record(format!("set_start_with_windows:{enabled}"));
        self.with_state(|state| {
            if let Some(error) = &state.startup_error {
                return Err(error.clone());
            }
            state.start_with_windows = enabled;
            Ok(())
        })
    }

    fn start_tray(&self, menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError> {
        self.record("start_tray");
        self.with_state(|state| {
            if let Some(error) = &state.tray_error {
                return Err(error.clone());
            }
            if !menu.has_required_items() {
                return Err(PlatformError::InvalidInput(
                    "tray menu is missing mandatory actions".to_owned(),
                ));
            }
            let (sender, receiver) = bounded(EVENT_CHANNEL_CAPACITY);
            state.tray_sender = Some(sender);
            state.last_tray_menu = Some(menu);
            Ok(TrayHandle::new(receiver))
        })
    }
}

/// Convenience constructor for deterministic mock items.
#[must_use]
pub fn mock_item(
    id: impl Into<ItemId>,
    name: impl Into<String>,
    item_type: ItemType,
) -> DesktopItem {
    DesktopItem {
        id: id.into(),
        display_name: name.into(),
        parsing_name: String::new(),
        item_type,
        capabilities: match item_type {
            ItemType::Virtual => ItemCapabilities::virtual_item(),
            _ => ItemCapabilities::filesystem(),
        },
        shortcut_target: String::new(),
        product_name: String::new(),
        icon_key: Uuid::nil().to_string(),
    }
}

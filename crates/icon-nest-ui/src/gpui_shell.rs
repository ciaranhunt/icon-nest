//! Windows GPUI shell for Icon Nest.
//!
//! This module owns the per-monitor transparent overlay windows, the desktop
//! interaction loop, persistence debounce, tray/IPC polling, and the Windows
//! takeover lifecycle. Rendering and pointer/keyboard hit-testing live in the
//! `overlay` child module.

mod activity;
mod material;
mod overlay;

use crate::rename::{
    RenameDraft, RenameTarget, normalize_utf16_index, utf16_len, utf16_to_byte_index,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AsyncApp, Bounds, Context, DisplayId, Entity, PlatformDisplay, RenderImage,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px,
    size,
};
use icon_nest_domain::{
    DEFAULT_FENCE_HEIGHT, DEFAULT_FENCE_NAME, DEFAULT_FENCE_WIDTH, DesktopEvent, DesktopItem,
    DomainCommand, DomainEffect, FENCE_PADDING, Fence, FenceAppearance, FenceId, ICON_CELL_HEIGHT,
    ICON_CELL_WIDTH, ItemId, LayoutStore, LoadedLayout, LogicalPoint, LogicalRect, LogicalSize,
    MonitorSnapshot, TITLE_BAR_HEIGHT, clamp_origin, clamp_size, icon_columns,
    icon_grid_content_height, icon_grid_step,
};
use icon_nest_platform::{
    DesktopHost, DragEffect, IconBitmap, IpcMessage, IpcServer, PlatformError, TrayEvent,
    TrayHandle, TrayMenuAction, install_session_subclass, set_overlay_visible,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::app::{self, LaunchOutcome, bridge_from_loaded};
use crate::bridge::{BridgeError, Toast, ToastKind, UiBridge};
use crate::desktop_view::{DesktopInteraction, DesktopInteractionController, FocusTarget};
use crate::i18n::{TextKey, domain_error_message, platform_error_message, text};
use crate::menus::{MenuAction, MenuKind};
use crate::theme::{ThemeMetrics, fence_visual_rect};

use overlay::OverlayView;

const SAVE_DEBOUNCE: Duration = Duration::from_millis(350);
const BACKGROUND_POLL_INTERVAL: Duration = Duration::from_millis(100);
const TOAST_LIFETIME: Duration = Duration::from_secs(6);
const STARTUP_REFRESH_ATTEMPTS: u32 = 25;
const STARTUP_REFRESH_DELAY: Duration = Duration::from_millis(200);
const MAX_ICON_WORKERS: usize = 8;

/// Launch the blocking Windows GPUI shell.
///
/// The caller must already hold the single-instance guard when the app is
/// running as the primary instance. The function returns only after the GPUI
/// event loop has exited and the native desktop has been restored.
pub fn run(
    loaded: LoadedLayout,
    layout_store: LayoutStore,
    host: Arc<dyn DesktopHost>,
) -> LaunchOutcome {
    let warnings = loaded.warnings.clone();
    let mut bridge = bridge_from_loaded(loaded, host);
    if icon_nest_platform::running_elevated() {
        bridge.push_toast(Toast::new(
            ToastKind::Warning,
            "当前以管理员权限运行，可能无法与资源管理器拖放。请以普通用户身份启动。",
        ));
    }
    for warning in warnings {
        bridge.push_toast(Toast::new(ToastKind::Warning, warning));
    }

    if let Err(error) = bridge.reload_monitors() {
        return LaunchOutcome::Fatal(format!("加载显示器失败：{}", bridge_error_message(&error)));
    }
    if bridge.state.layout.monitors.is_empty() {
        return LaunchOutcome::NoWindowDesktopUnavailable(
            "当前会话没有可用的显示器工作区".to_owned(),
        );
    }
    if let Err(error) = refresh_with_retry(&mut bridge) {
        return LaunchOutcome::Fatal(format!("枚举桌面项目失败：{error}"));
    }

    let outcome = Arc::new(Mutex::new(None));
    let outcome_for_app = Arc::clone(&outcome);

    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            let shell =
                cx.new(|_| AppShell::new(bridge, layout_store, Arc::clone(&outcome_for_app)));
            cx.spawn(async move |cx| {
                startup_shell(shell, cx).await;
            })
            .detach();
        });

    outcome
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
        .unwrap_or(LaunchOutcome::Exited)
}

fn refresh_with_retry(bridge: &mut UiBridge) -> Result<(), String> {
    for attempt in 0..STARTUP_REFRESH_ATTEMPTS {
        match bridge.refresh_from_host() {
            Ok(()) => return Ok(()),
            Err(error) => {
                let retryable = matches!(
                    &error,
                    BridgeError::Platform(platform_error) if platform_error.is_retryable()
                );
                if !retryable
                    || matches!(error, BridgeError::Platform(PlatformError::Timeout(_)))
                    || attempt + 1 >= STARTUP_REFRESH_ATTEMPTS
                {
                    return Err(bridge_error_message(&error));
                }
                std::thread::sleep(STARTUP_REFRESH_DELAY);
            }
        }
    }
    Err("桌面项目刷新超时".to_owned())
}

fn bridge_error_message(error: &BridgeError) -> String {
    match error {
        BridgeError::Domain(message) => message.clone(),
        BridgeError::Platform(platform_error) => platform_error_message(platform_error),
    }
}

#[derive(Debug, Clone)]
struct AppearanceDraft {
    fence_id: FenceId,
    appearance: FenceAppearance,
}

#[derive(Debug, Clone)]
struct ContextMenuState {
    monitor_key: String,
    position: LogicalPoint,
    kind: MenuKind,
    fence_id: Option<FenceId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct IconKey {
    item_id: ItemId,
    size_px: u32,
    dpi: u32,
}

#[derive(Debug, Clone)]
struct IconJob {
    key: IconKey,
    icon_key: String,
}

#[derive(Debug, Clone, PartialEq)]
enum DropTarget {
    Fence {
        fence_id: FenceId,
        insert_index: usize,
        locked: bool,
    },
    Free {
        monitor_key: String,
        position: LogicalPoint,
    },
}

struct OverlayInfo {
    monitor_key: String,
    window: WindowHandle<OverlayView>,
    raw: RawWindowHandle,
}

pub struct AppShell {
    material: material::Source,
    bridge: UiBridge,
    controller: DesktopInteractionController,
    layout_store: LayoutStore,
    icon_cache: HashMap<IconKey, Arc<RenderImage>>,
    icon_keys: HashMap<ItemId, String>,
    icon_queue: VecDeque<IconJob>,
    pending_icons: HashSet<IconKey>,
    icon_in_flight: usize,
    overlays: Vec<OverlayInfo>,
    tray: Option<TrayHandle>,
    ipc: Option<IpcServer>,
    scroll_offsets: HashMap<FenceId, f32>,
    pending_save: Option<Instant>,
    save_error_active: bool,
    rename_draft: Option<RenameDraft>,
    appearance_draft: Option<AppearanceDraft>,
    pending_delete_fence: Option<FenceId>,
    context_menu: Option<ContextMenuState>,
    hovered_fence: Option<FenceId>,
    hovered_item: Option<ItemId>,
    external_drag_position: Option<LogicalPoint>,
    interaction_monitor: Option<String>,
    external_drag_monitor: Option<String>,
    drag_out_pending: bool,
    mutation_pending: bool,
    item_revision: u64,
    exit_requested: bool,
    rebuilding_overlays: bool,
    pending_click_select: Option<ItemId>,
    locked_move_attempt: Option<(FenceId, LogicalPoint, bool)>,
    keyboard_item: Option<ItemId>,
    activity: activity::Live,
    desktop_content_hidden: bool,
    last_toast_count: usize,
    toast_deadline: Option<Instant>,
    outcome: Arc<Mutex<Option<LaunchOutcome>>>,
}

impl AppShell {
    fn new(
        bridge: UiBridge,
        layout_store: LayoutStore,
        outcome: Arc<Mutex<Option<LaunchOutcome>>>,
    ) -> Self {
        let metrics = bridge
            .state
            .layout
            .monitors
            .iter()
            .find(|monitor| monitor.is_primary)
            .or_else(|| bridge.state.layout.monitors.first())
            .map_or_else(ThemeMetrics::default, |monitor| {
                ThemeMetrics::for_scale_factor(monitor.scale_factor)
            });
        Self {
            material: Default::default(),
            bridge,
            controller: DesktopInteractionController::new(metrics),
            layout_store,
            icon_cache: HashMap::new(),
            icon_keys: HashMap::new(),
            icon_queue: VecDeque::new(),
            pending_icons: HashSet::new(),
            icon_in_flight: 0,
            overlays: Vec::new(),
            tray: None,
            ipc: None,
            scroll_offsets: HashMap::new(),
            pending_save: None,
            save_error_active: false,
            rename_draft: None,
            appearance_draft: None,
            pending_delete_fence: None,
            context_menu: None,
            hovered_fence: None,
            hovered_item: None,
            external_drag_position: None,
            interaction_monitor: None,
            external_drag_monitor: None,
            drag_out_pending: false,
            mutation_pending: false,
            item_revision: 0,
            exit_requested: false,
            rebuilding_overlays: false,
            pending_click_select: None,
            locked_move_attempt: None,
            keyboard_item: None,
            activity: Default::default(),
            desktop_content_hidden: false,
            last_toast_count: 0,
            toast_deadline: None,
            outcome,
        }
    }

    fn monitor(&self, monitor_key: &str) -> Option<&MonitorSnapshot> {
        self.bridge
            .state
            .layout
            .monitors
            .iter()
            .find(|monitor| monitor.key == monitor_key)
    }

    fn primary_monitor(&self) -> Option<&MonitorSnapshot> {
        self.bridge
            .state
            .layout
            .monitors
            .iter()
            .find(|monitor| monitor.is_primary)
            .or_else(|| self.bridge.state.layout.monitors.first())
    }

    fn primary_monitor_key(&self) -> Option<String> {
        self.primary_monitor().map(|monitor| monitor.key.clone())
    }

    fn metrics_for(&self, monitor: &MonitorSnapshot) -> ThemeMetrics {
        ThemeMetrics::for_scale_factor(monitor.scale_factor)
    }

    fn toggle_desktop_content_hidden(&mut self, cx: &mut Context<Self>) {
        self.desktop_content_hidden = !self.desktop_content_hidden;
        self.controller.selection.clear();
        self.controller.interaction = DesktopInteraction::Idle;
        self.context_menu = None;
        self.appearance_draft = None;
        self.pending_delete_fence = None;
        self.pending_click_select = None;
        self.hovered_fence = None;
        self.hovered_item = None;
        self.keyboard_item = None;
        self.notify_change(cx);
    }

    fn sync_selection(&mut self) {
        self.bridge.set_selection(self.controller.selection.ids());
    }

    fn sync_toast_timer(&mut self) {
        let count = self.bridge.toasts().len();
        if count == 0 {
            self.toast_deadline = None;
        } else if count != self.last_toast_count || self.toast_deadline.is_none() {
            self.toast_deadline = Some(Instant::now() + TOAST_LIFETIME);
        }
        self.last_toast_count = count;
    }

    fn cleanup_stale_state(&mut self) {
        let existing_fences: HashSet<FenceId> = self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .map(|fence| fence.id)
            .collect();
        self.controller
            .selection
            .retain(|id| self.bridge.state.items.contains_key(id));
        if let FocusTarget::Fence(fence_id) = self.controller.focus
            && !existing_fences.contains(&fence_id)
        {
            self.controller.focus = FocusTarget::Desktop;
        }
        if self
            .controller
            .editing_name
            .is_some_and(|fence_id| !existing_fences.contains(&fence_id))
        {
            self.controller.editing_name = None;
        }
        self.scroll_offsets
            .retain(|fence_id, _| existing_fences.contains(fence_id));
        self.hovered_fence = self
            .hovered_fence
            .filter(|fence_id| existing_fences.contains(fence_id));
        self.hovered_item = self
            .hovered_item
            .take()
            .filter(|item_id| self.bridge.state.items.contains_key(item_id));
        self.keyboard_item = self
            .keyboard_item
            .take()
            .filter(|item_id| self.bridge.state.items.contains_key(item_id));
        self.pending_click_select = self
            .pending_click_select
            .take()
            .filter(|item_id| self.bridge.state.items.contains_key(item_id));
        if self
            .pending_delete_fence
            .is_some_and(|fence_id| !existing_fences.contains(&fence_id))
        {
            self.pending_delete_fence = None;
        }
        if self
            .appearance_draft
            .as_ref()
            .is_some_and(|draft| !existing_fences.contains(&draft.fence_id))
        {
            self.appearance_draft = None;
            self.bridge.cancel_appearance_preview();
        }
        let rename_is_stale = self
            .rename_draft
            .as_ref()
            .is_some_and(|draft| match &draft.target {
                RenameTarget::Fence(fence_id) | RenameTarget::FenceIcon(fence_id) => {
                    !existing_fences.contains(fence_id)
                }
                RenameTarget::Item(item_id) => !self.bridge.state.items.contains_key(item_id),
            });
        if rename_is_stale {
            self.rename_draft = None;
            self.controller.editing_name = None;
            self.bridge.cancel_rename();
            self.bridge.clear_pending_fence_rename();
        }
        if self.context_menu.as_ref().is_some_and(|menu| {
            menu.fence_id
                .is_some_and(|id| !existing_fences.contains(&id))
        }) {
            self.context_menu = None;
        }
        if self
            .locked_move_attempt
            .is_some_and(|(fence_id, _, _)| !existing_fences.contains(&fence_id))
        {
            self.locked_move_attempt = None;
        }
        if self
            .external_drag_position
            .is_some_and(|position| !position.is_finite())
        {
            self.external_drag_position = None;
            self.external_drag_monitor = None;
        }
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.cleanup_stale_state();
        self.sync_selection();
        if self.bridge.state.dirty && !self.bridge.state.read_only {
            self.pending_save = Some(Instant::now() + SAVE_DEBOUNCE);
        }
        self.sync_toast_timer();
        self.sync_icon_requests(cx);
        cx.notify();
    }

    fn notify_change(&mut self, cx: &mut Context<Self>) {
        self.sync_selection();
        self.sync_toast_timer();
        cx.notify();
    }

    fn dismiss_toast_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.bridge.dismiss_toast_at(index).is_some() {
            let remaining = self.bridge.toasts().len();
            self.last_toast_count = remaining;
            self.toast_deadline = (remaining > 0).then(|| Instant::now() + TOAST_LIFETIME);
            cx.notify();
        }
    }

    fn flush_save(&mut self) -> Result<bool, String> {
        self.pending_save = None;
        if self.bridge.state.read_only || !self.bridge.state.dirty {
            return Ok(false);
        }
        match self
            .layout_store
            .save_and_stamp(&mut self.bridge.state.layout)
        {
            Ok(()) => {
                self.bridge.state.dirty = false;
                self.save_error_active = false;
                Ok(true)
            }
            Err(error) => {
                if !self.save_error_active {
                    self.save_error_active = true;
                    icon_nest_platform::diagnostics::Failure::LayoutSave.record();
                    self.bridge
                        .push_toast(Toast::new(ToastKind::Error, domain_error_message(&error)));
                }
                self.pending_save = Some(Instant::now() + Duration::from_secs(1));
                Err(error.to_string())
            }
        }
    }

    fn start_background_tasks(&mut self, cx: &mut Context<Self>) {
        activity::start(cx);
        let receiver = self.bridge.host().subscribe();
        let shell_for_events = cx.entity();
        cx.spawn(async move |_this, cx| {
            while let Ok(event) = receiver.recv().await {
                let rebuild =
                    shell_for_events.update(cx, |shell, cx| shell.handle_desktop_event(event, cx));
                if rebuild {
                    rebuild_overlays(shell_for_events.clone(), cx).await;
                }
            }
        })
        .detach();

        let shell_for_poll = cx.entity();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor()
                    .timer(BACKGROUND_POLL_INTERVAL)
                    .await;
                let keep_running = shell_for_poll.update(cx, |shell, cx| shell.poll_background(cx));
                if !keep_running {
                    break;
                }
            }
        })
        .detach();

        self.after_change(cx);
    }

    fn poll_background(&mut self, cx: &mut Context<Self>) -> bool {
        if self.exit_requested {
            return false;
        }

        self.refresh_wallpaper(cx);
        let mut tray_events = Vec::new();
        if let Some(tray) = &self.tray {
            while let Ok(event) = tray.try_recv() {
                tray_events.push(event);
            }
        }
        for event in tray_events {
            self.handle_tray_event(event, cx);
            if self.exit_requested {
                return false;
            }
        }

        let mut ipc_messages = Vec::new();
        if let Some(ipc) = &self.ipc {
            while let Ok(message) = ipc.receiver().try_recv() {
                ipc_messages.push(message);
            }
        }
        for message in ipc_messages {
            match message {
                IpcMessage::Show => self.show_from_ipc(cx),
                IpcMessage::Restore => {
                    self.begin_exit(cx);
                    return false;
                }
            }
        }

        if self
            .pending_save
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            let _ = self.flush_save();
            cx.notify();
        }

        if self
            .toast_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.bridge.dismiss_toast();
            let remaining = self.bridge.toasts().len();
            self.last_toast_count = remaining;
            self.toast_deadline = (remaining > 0).then(|| Instant::now() + TOAST_LIFETIME);
            cx.notify();
        }

        true
    }

    fn handle_tray_event(&mut self, event: TrayEvent, cx: &mut Context<Self>) {
        let TrayEvent::Action(action) = event;
        match action {
            TrayMenuAction::RestoreNativeDesktop | TrayMenuAction::Exit => {
                self.begin_exit(cx);
            }
            TrayMenuAction::NewFence => {
                let before = self.fence_ids();
                let _ = self.bridge.handle_menu_action(MenuAction::NewFence);
                if let Some(fence_id) = self.new_fence_since(&before) {
                    self.open_new_fence_rename(fence_id);
                    if let Some(monitor_key) = self.primary_monitor_key() {
                        self.focus_overlay(&monitor_key, true, cx);
                    }
                }
                self.after_change(cx);
            }
            TrayMenuAction::ToggleFencesVisible => {
                let _ = self
                    .bridge
                    .handle_menu_action(MenuAction::ToggleFencesVisible);
                self.sync_overlay_visibility();
                self.after_change(cx);
            }
            TrayMenuAction::ToggleCollapseAll => {
                let collapse = self
                    .bridge
                    .state
                    .layout
                    .fences
                    .iter()
                    .any(|fence| !fence.collapsed);
                let _ = self
                    .bridge
                    .handle_menu_action(MenuAction::CollapseAll(collapse));
                self.after_change(cx);
            }
            TrayMenuAction::ToggleLockAll => {
                let lock = self
                    .bridge
                    .state
                    .layout
                    .fences
                    .iter()
                    .any(|fence| !fence.locked);
                let _ = self.bridge.handle_menu_action(MenuAction::LockAll(lock));
                self.after_change(cx);
            }
        }
    }

    fn show_from_ipc(&mut self, cx: &mut Context<Self>) {
        if !self.bridge.fences_visible() {
            let _ = self.bridge.toggle_fences_visibility();
        }
        self.sync_overlay_visibility();
        if self.bridge.overlay_visible()
            && let Some(monitor_key) = self.primary_monitor_key()
        {
            self.focus_overlay(&monitor_key, true, cx);
        }
        self.after_change(cx);
    }

    fn begin_exit(&mut self, cx: &mut Context<Self>) {
        if self.exit_requested {
            return;
        }
        self.exit_requested = true;
        self.rename_draft = None;
        self.controller.editing_name = None;
        self.context_menu = None;
        self.appearance_draft = None;
        self.pending_delete_fence = None;
        self.pending_click_select = None;
        self.locked_move_attempt = None;
        self.bridge.cancel_appearance_preview();
        self.bridge.cancel_rename();

        let save_error = self.flush_save().err();
        let restore_error = self
            .bridge
            .restore_and_prepare_exit()
            .err()
            .map(|error| bridge_error_message(&error));

        if let Some(tray) = self.tray.take() {
            tray.close();
        }
        self.ipc.take();

        let overlays = std::mem::take(&mut self.overlays);
        for overlay in &overlays {
            let _ = self.bridge.host().detach_overlay(overlay.raw);
        }
        // Closing from a menu or window callback may still borrow that view.
        cx.defer(move |cx| {
            for overlay in overlays {
                let _ = overlay
                    .window
                    .update(cx, |_view, window, _cx| window.remove_window());
            }
            cx.quit();
        });

        let outcome = match (restore_error, save_error) {
            (Some(restore), Some(save)) => LaunchOutcome::Fatal(format!(
                "退出时恢复桌面失败：{restore}；保存布局失败：{save}"
            )),
            (Some(restore), None) => LaunchOutcome::Fatal(format!("退出时恢复桌面失败：{restore}")),
            (None, Some(save)) => LaunchOutcome::Fatal(format!("退出时保存布局失败：{save}")),
            (None, None) => LaunchOutcome::Exited,
        };
        self.set_outcome(outcome);
    }

    fn set_outcome(&self, outcome: LaunchOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
    }

    /// Apply the reducer on the foreground thread, but never wait for Shell
    /// enumeration or file operations while holding the GPUI entity borrow.
    fn dispatch_shell(&mut self, command: DomainCommand, cx: &mut Context<Self>) {
        let effects = match self.bridge.state.apply(command) {
            Ok(effects) => effects,
            Err(error) => {
                self.bridge
                    .push_toast(Toast::new(ToastKind::Error, domain_error_message(&error)));
                return;
            }
        };
        let mut opens = Vec::new();
        for effect in effects {
            match effect {
                DomainEffect::RefreshItems => self.refresh_items(cx),
                DomainEffect::OpenItem(id) => opens.push(id),
                DomainEffect::RenameItem { .. } | DomainEffect::DeleteItems(_) => {
                    if self.mutation_pending {
                        self.bridge
                            .push_toast(Toast::new(ToastKind::Warning, "请等待上一次文件操作完成"));
                        continue;
                    }
                    self.mutation_pending = true;
                    let host = self.bridge.host().clone();
                    cx.spawn(async move |shell, cx| {
                        let result = cx
                            .background_spawn(async move {
                                match effect {
                                    DomainEffect::RenameItem { item_id, new_name } => host
                                        .rename_item(&item_id, &new_name)
                                        .map(|item| Some((item_id, item))),
                                    DomainEffect::DeleteItems(ids) => {
                                        host.delete_items(&ids).map(|()| None)
                                    }
                                    _ => unreachable!(),
                                }
                            })
                            .await;
                        let _ = shell.update(cx, |shell, cx| {
                            shell.mutation_pending = false;
                            if shell.exit_requested {
                                return;
                            }
                            match result {
                                Ok(Some((old_id, item)))
                                    if shell.bridge.state.items.contains_key(&old_id) =>
                                {
                                    let mut changes = icon_nest_domain::ItemsChanged::default();
                                    if item.id == old_id {
                                        changes.updated.push(item);
                                    } else {
                                        changes.renamed.push(icon_nest_domain::ItemRename {
                                            old_id,
                                            new_id: item.id.clone(),
                                            item,
                                        });
                                    }
                                    shell.handle_desktop_event(
                                        DesktopEvent::ItemsChanged(changes),
                                        cx,
                                    );
                                }
                                Ok(_) => shell.refresh_items(cx),
                                Err(error) => shell.bridge.report_platform_error(&error),
                            }
                            shell.after_change(cx);
                        });
                    })
                    .detach();
                }
                local => {
                    let _ = self.bridge.execute_effect(local);
                }
            }
        }
        if !opens.is_empty() {
            let host = self.bridge.host().clone();
            cx.spawn(async move |shell, cx| {
                for id in opens {
                    let host = host.clone();
                    let result = cx
                        .background_spawn(async move { host.open_item(&id) })
                        .await;
                    if let Err(error) = result {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.bridge.report_platform_error(&error);
                            shell.notify_change(cx);
                        });
                    }
                }
            })
            .detach();
        }
    }

    fn refresh_items(&mut self, cx: &mut Context<Self>) {
        let host = self.bridge.host().clone();
        let revision = self.item_revision;
        cx.spawn(async move |shell, cx| {
            let result = cx
                .background_spawn(async move { host.enumerate_items() })
                .await;
            let _ = shell.update(cx, |shell, cx| {
                if shell.exit_requested {
                    return;
                }
                match result {
                    Ok(items) if revision == shell.item_revision => {
                        shell.item_revision = shell.item_revision.wrapping_add(1);
                        shell
                            .bridge
                            .state
                            .replace_items_after_full_enumeration(items);
                    }
                    Ok(_) => shell.refresh_items(cx),
                    Err(error) => shell.bridge.report_platform_error(&error),
                }
                shell.after_change(cx);
            });
        })
        .detach();
    }

    fn handle_desktop_event(&mut self, event: DesktopEvent, cx: &mut Context<Self>) -> bool {
        if self.exit_requested {
            return false;
        }
        let displays_changed = matches!(&event, DesktopEvent::DisplaysChanged);
        let explorer_restarted = matches!(&event, DesktopEvent::ExplorerRestarted);
        if let DesktopEvent::ItemsChanged(changes) = &event {
            self.item_revision = self.item_revision.wrapping_add(1);
            for rename in &changes.renamed {
                if self.controller.selection.contains(&rename.old_id) {
                    self.controller.selection.toggle(rename.old_id.clone());
                    if !self.controller.selection.contains(&rename.new_id) {
                        self.controller.selection.toggle(rename.new_id.clone());
                    }
                }
                if self.keyboard_item.as_ref() == Some(&rename.old_id) {
                    self.keyboard_item = Some(rename.new_id.clone());
                }
            }
        }
        let desktop_visibility = match &event {
            DesktopEvent::DesktopVisibilityChanged { visible } => Some(*visible),
            _ => None,
        };
        let reclaim_desktop = explorer_restarted || desktop_visibility == Some(true);

        self.dispatch_shell(DomainCommand::ApplyDesktopEvent { event }, cx);

        if reclaim_desktop && self.bridge.fences_visible() && !self.overlays.is_empty() {
            let raws: Vec<RawWindowHandle> =
                self.overlays.iter().map(|overlay| overlay.raw).collect();
            if let Err(error) = app::start_takeover(&mut self.bridge, &raws) {
                let _ = self.bridge.toggle_fences_visibility();
                self.bridge
                    .push_toast(Toast::new(ToastKind::Error, bridge_error_message(&error)));
            }
        }
        if desktop_visibility.is_some() || explorer_restarted {
            self.sync_overlay_visibility();
        }

        self.after_change(cx);
        displays_changed
    }

    fn apply_overlay_visibility(&self) -> Result<(), PlatformError> {
        let visible = self.bridge.overlay_visible();
        for overlay in &self.overlays {
            set_overlay_visible(overlay.raw, visible)?;
        }
        Ok(())
    }

    fn sync_overlay_visibility(&mut self) {
        if let Err(error) = self.apply_overlay_visibility() {
            if self.bridge.fences_visible() {
                let _ = self.bridge.toggle_fences_visibility();
                let _ = self.apply_overlay_visibility();
            }
            self.bridge
                .push_toast(Toast::new(ToastKind::Error, platform_error_message(&error)));
        }
    }

    fn focus_overlay(&self, monitor_key: &str, activate: bool, cx: &mut Context<Self>) {
        let Some(overlay) = self
            .overlays
            .iter()
            .find(|overlay| overlay.monitor_key == monitor_key)
        else {
            return;
        };
        if !self.bridge.overlay_visible() {
            return;
        }
        let handle = overlay.window;
        let raw = overlay.raw;
        cx.defer(move |cx| {
            if activate {
                let _ = icon_nest_platform::activate_overlay(raw);
            }
            let _ = handle.update(cx, |view, window, cx| {
                window.focus(&view.focus_handle, cx);
            });
        });
    }

    fn fence_ids(&self) -> HashSet<FenceId> {
        self.bridge
            .state
            .layout
            .fences
            .iter()
            .map(|fence| fence.id)
            .collect()
    }

    fn new_fence_since(&self, before: &HashSet<FenceId>) -> Option<FenceId> {
        self.bridge
            .state
            .layout
            .fences
            .iter()
            .find(|fence| !before.contains(&fence.id))
            .map(|fence| fence.id)
    }

    fn open_new_fence_rename(&mut self, fence_id: FenceId) {
        self.open_fence_rename_inner(fence_id, true);
    }

    fn open_fence_rename(&mut self, fence_id: FenceId) {
        self.open_fence_rename_inner(fence_id, false);
    }

    fn open_fence_rename_inner(&mut self, fence_id: FenceId, is_new_fence: bool) {
        let Some(fence) = self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .find(|fence| fence.id == fence_id)
        else {
            return;
        };
        self.rename_draft = Some(RenameDraft::new(
            RenameTarget::Fence(fence_id),
            fence.name.clone(),
            DEFAULT_FENCE_NAME.to_owned(),
            is_new_fence,
            is_new_fence,
        ));
        self.controller.editing_name = Some(fence_id);
        self.controller.focus = FocusTarget::Fence(fence_id);
        self.context_menu = None;
        self.appearance_draft = None;
        self.pending_delete_fence = None;
        self.bridge.cancel_appearance_preview();
    }

    fn open_fence_icon_editor(&mut self, fence_id: FenceId) {
        let Some(fence) = self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .find(|fence| fence.id == fence_id)
        else {
            return;
        };
        self.rename_draft = Some(RenameDraft::new(
            RenameTarget::FenceIcon(fence_id),
            fence.custom_icon.clone().unwrap_or_default(),
            "输入图标字符（如 ⭐）".to_owned(),
            true,
            false,
        ));
        self.controller.editing_name = Some(fence_id);
        self.controller.focus = FocusTarget::Fence(fence_id);
        self.context_menu = None;
        self.appearance_draft = None;
        self.pending_delete_fence = None;
        self.bridge.cancel_appearance_preview();
    }

    fn open_item_rename(&mut self, item_id: &str) {
        let Some(item) = self.bridge.state.items.get(item_id) else {
            return;
        };
        if !item.capabilities.can_rename {
            self.bridge
                .push_toast(Toast::new(ToastKind::Warning, "此项目不支持重命名"));
            return;
        }
        self.rename_draft = Some(RenameDraft::new(
            RenameTarget::Item(item_id.to_owned()),
            item.display_name.trim().to_owned(),
            text(TextKey::UnnamedItem).to_owned(),
            true,
            false,
        ));
        self.context_menu = None;
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.rename_draft.take() else {
            return;
        };
        self.controller.editing_name = None;
        self.bridge.cancel_rename();
        self.bridge.clear_pending_fence_rename();
        let trimmed = draft.text.trim();
        match draft.target {
            RenameTarget::Fence(fence_id) => {
                if draft.is_new_fence && trimmed.is_empty() {
                    // Keep the default name created by the domain layer.
                } else {
                    let _ = self.bridge.dispatch(DomainCommand::RenameFence {
                        id: fence_id,
                        name: trimmed.to_owned(),
                    });
                }
            }
            RenameTarget::FenceIcon(fence_id) => {
                let _ = self.bridge.dispatch(DomainCommand::SetFenceIcon {
                    id: fence_id,
                    icon: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
                });
            }
            RenameTarget::Item(item_id) => {
                let unchanged = self
                    .bridge
                    .state
                    .items
                    .get(&item_id)
                    .is_some_and(|item| item.display_name.trim() == trimmed);
                if !unchanged {
                    self.dispatch_shell(
                        DomainCommand::CommitRename {
                            item_id,
                            new_name: trimmed.to_owned(),
                        },
                        cx,
                    );
                }
            }
        }
        self.after_change(cx);
    }

    fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        if self.rename_draft.take().is_none() {
            return;
        }
        self.controller.editing_name = None;
        self.bridge.cancel_rename();
        self.bridge.clear_pending_fence_rename();
        self.notify_change(cx);
    }

    fn preview_appearance(&mut self, appearance: FenceAppearance, cx: &mut Context<Self>) {
        let Some(draft) = self.appearance_draft.as_mut() else {
            return;
        };
        if let Err(error) = appearance.validate() {
            self.bridge
                .push_toast(Toast::new(ToastKind::Error, domain_error_message(&error)));
            cx.notify();
            return;
        }
        draft.appearance = appearance.clone();
        let fence_id = draft.fence_id;
        let _ = self.bridge.preview_appearance(fence_id, appearance);
        cx.notify();
    }

    fn commit_appearance(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.appearance_draft.take() else {
            return;
        };
        let _ = self
            .bridge
            .commit_appearance_edit(draft.fence_id, draft.appearance);
        self.after_change(cx);
    }

    fn cancel_appearance(&mut self, cx: &mut Context<Self>) {
        self.appearance_draft = None;
        self.bridge.cancel_appearance_preview();
        cx.notify();
    }

    fn confirm_delete_fence(&mut self, cx: &mut Context<Self>) {
        let Some(fence_id) = self.pending_delete_fence.take() else {
            return;
        };
        let locked = self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .find(|fence| fence.id == fence_id)
            .is_some_and(|fence| fence.locked);
        if locked {
            self.bridge.push_toast(Toast::new(
                ToastKind::Warning,
                text(TextKey::LockedFenceHint),
            ));
            self.after_change(cx);
            return;
        }
        let _ = self
            .bridge
            .dispatch(DomainCommand::DeleteFence { id: fence_id });
        if self.controller.focus == FocusTarget::Fence(fence_id) {
            self.controller.focus = FocusTarget::Desktop;
        }
        self.after_change(cx);
    }

    fn cancel_delete_fence(&mut self, cx: &mut Context<Self>) {
        if self.pending_delete_fence.take().is_some() {
            cx.notify();
        }
    }

    fn run_menu_action(&mut self, action: MenuAction, cx: &mut Context<Self>) {
        let location = self
            .context_menu
            .take()
            .map(|menu| (menu.monitor_key, menu.position));
        self.handle_menu_action(action, location, cx);
    }

    fn handle_menu_action(
        &mut self,
        action: MenuAction,
        location: Option<(String, LogicalPoint)>,
        cx: &mut Context<Self>,
    ) {
        match action {
            MenuAction::RestoreNativeDesktop | MenuAction::Exit => {
                self.begin_exit(cx);
                return;
            }
            MenuAction::NewFence => {
                let before = self.fence_ids();
                let created = if let Some((monitor_key, position)) = location {
                    let Some(monitor) = self.monitor(&monitor_key) else {
                        self.after_change(cx);
                        return;
                    };
                    let work_area = monitor.logical_work_area();
                    let size = clamp_size(
                        LogicalSize::new(DEFAULT_FENCE_WIDTH, DEFAULT_FENCE_HEIGHT),
                        work_area,
                    );
                    let origin = clamp_origin(position, size, work_area);
                    self.bridge
                        .dispatch(DomainCommand::CreateFence {
                            monitor_key,
                            origin,
                            size,
                            name: None,
                        })
                        .is_ok()
                } else {
                    self.bridge.handle_menu_action(MenuAction::NewFence).is_ok()
                };
                if created && let Some(fence_id) = self.new_fence_since(&before) {
                    self.open_new_fence_rename(fence_id);
                }
            }
            MenuAction::RenameFence(fence_id) => {
                let _ = self
                    .bridge
                    .handle_menu_action(MenuAction::RenameFence(fence_id));
                let pending = self.bridge.pending_fence_rename();
                self.bridge.clear_pending_fence_rename();
                if let Some(fence_id) = pending {
                    self.open_fence_rename(fence_id);
                }
            }
            MenuAction::EditFenceIcon(fence_id) => {
                self.open_fence_icon_editor(fence_id);
            }
            MenuAction::EditFenceAppearance(fence_id) => {
                let _ = self
                    .bridge
                    .handle_menu_action(MenuAction::EditFenceAppearance(fence_id));
                if self.bridge.appearance_editor() == Some(fence_id)
                    && let Some(fence) = self
                        .bridge
                        .state
                        .layout
                        .fences
                        .iter()
                        .find(|fence| fence.id == fence_id)
                {
                    let appearance = self
                        .bridge
                        .appearance_preview(fence_id)
                        .cloned()
                        .unwrap_or_else(|| fence.appearance.clone());
                    self.appearance_draft = Some(AppearanceDraft {
                        fence_id,
                        appearance,
                    });
                }
            }
            MenuAction::DeleteFence(fence_id) => {
                let Some(fence) = self
                    .bridge
                    .state
                    .layout
                    .fences
                    .iter()
                    .find(|fence| fence.id == fence_id)
                else {
                    self.after_change(cx);
                    return;
                };
                if fence.locked {
                    self.bridge.push_toast(Toast::new(
                        ToastKind::Warning,
                        text(TextKey::LockedFenceHint),
                    ));
                } else if self.bridge.state.items_in_fence(fence_id).is_empty() {
                    let _ = self
                        .bridge
                        .dispatch(DomainCommand::DeleteFence { id: fence_id });
                } else {
                    self.pending_delete_fence = Some(fence_id);
                }
            }
            MenuAction::OpenItems => self.dispatch_shell(
                DomainCommand::OpenItems {
                    ids: self.controller.selection.ids(),
                },
                cx,
            ),
            MenuAction::DeleteSelected => self.dispatch_shell(
                DomainCommand::DeleteItems {
                    ids: self.controller.selection.ids(),
                },
                cx,
            ),
            MenuAction::RenameSelected => {
                let _ = self.bridge.handle_menu_action(MenuAction::RenameSelected);
                let pending = self.bridge.pending_rename().cloned();
                self.bridge.cancel_rename();
                if let Some(item_id) = pending {
                    self.open_item_rename(&item_id);
                }
            }
            MenuAction::ToggleDynamicIsland(enabled) => {
                if self
                    .bridge
                    .handle_menu_action(MenuAction::ToggleDynamicIsland(enabled))
                    .is_ok()
                    && !enabled
                    && self.desktop_content_hidden
                {
                    self.toggle_desktop_content_hidden(cx);
                }
            }
            MenuAction::ToggleFencesVisible => {
                let _ = self
                    .bridge
                    .handle_menu_action(MenuAction::ToggleFencesVisible);
                self.sync_overlay_visibility();
            }
            other => {
                let _ = self.bridge.handle_menu_action(other);
            }
        }
        self.after_change(cx);
    }

    fn handle_drag_out(
        &mut self,
        monitor_key: &str,
        item_ids: Vec<ItemId>,
        cx: &mut Context<Self>,
    ) {
        if self.drag_out_pending || self.exit_requested {
            return;
        }
        if self.source_items_locked(&item_ids) {
            self.bridge.push_toast(Toast::new(
                ToastKind::Warning,
                text(TextKey::LockedFenceHint),
            ));
            self.after_change(cx);
            return;
        }
        let draggable: Vec<ItemId> = item_ids
            .into_iter()
            .filter(|item_id| {
                self.bridge
                    .state
                    .items
                    .get(item_id)
                    .is_some_and(|item| item.capabilities.can_drag_out)
            })
            .collect();
        if draggable.is_empty() {
            self.bridge
                .push_toast(Toast::new(ToastKind::Warning, "虚拟项目不支持拖出桌面"));
            self.after_change(cx);
            return;
        }
        let Some(overlay) = self
            .overlays
            .iter()
            .find(|overlay| overlay.monitor_key == monitor_key)
        else {
            return;
        };
        let raw = overlay.raw;
        let host = self.bridge.host().clone();
        self.drag_out_pending = true;
        // OLE runs a nested message loop on the window thread. Release the
        // GPUI entity borrow before entering it so callbacks can re-enter.
        cx.spawn(async move |shell, cx| {
            let result = host.start_drag_out(raw, &draggable, DragEffect::CopyOrMove);
            let _ = shell.update(cx, |shell, cx| shell.finish_drag_out(result, cx));
        })
        .detach();
    }

    fn finish_drag_out(
        &mut self,
        result: Result<icon_nest_platform::DragOutResult, PlatformError>,
        cx: &mut Context<Self>,
    ) {
        self.drag_out_pending = false;
        if self.exit_requested {
            return;
        }
        match result {
            Ok(outcome) if outcome.effect == DragEffect::Move => {
                self.refresh_items(cx);
            }
            Ok(_) | Err(PlatformError::UserCancelled) => {}
            Err(error) => {
                self.bridge
                    .push_toast(Toast::new(ToastKind::Error, platform_error_message(&error)));
                if matches!(error, PlatformError::ItemNotFound(_)) {
                    self.refresh_items(cx);
                }
            }
        }
        self.after_change(cx);
    }

    fn import_external_drop(
        &mut self,
        paths: Vec<PathBuf>,
        target: DropTarget,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.exit_requested {
            return;
        }
        if self.bridge.state.read_only || matches!(target, DropTarget::Fence { locked: true, .. }) {
            let message = if self.bridge.state.read_only {
                "当前布局为只读，无法导入项目"
            } else {
                text(TextKey::LockedFenceHint)
            };
            self.bridge
                .push_toast(Toast::new(ToastKind::Warning, message));
            self.after_change(cx);
            return;
        }
        let host = self.bridge.host().clone();
        cx.spawn(async move |shell, cx| {
            let import_host = host.clone();
            let import_paths = paths.clone();
            let import_result = cx
                .background_spawn(async move { import_host.import_external_paths(&import_paths) })
                .await;
            let imported = match import_result {
                Ok(imported) => imported,
                Err(PlatformError::UserCancelled) => return,
                Err(error) => {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.bridge.push_toast(Toast::new(
                            ToastKind::Error,
                            platform_error_message(&error),
                        ));
                        shell.after_change(cx);
                    });
                    return;
                }
            };

            let enumerate_host = host.clone();
            let enumerate_result = cx
                .background_spawn(async move { enumerate_host.enumerate_items() })
                .await;
            let _ = shell.update(cx, |shell, cx| match enumerate_result {
                Ok(items) => {
                    shell.apply_external_drop(imported, items, &target, cx);
                }
                Err(error) => {
                    if error != PlatformError::UserCancelled {
                        shell.bridge.push_toast(Toast::new(
                            ToastKind::Error,
                            platform_error_message(&error),
                        ));
                    }
                    shell.after_change(cx);
                }
            });
        })
        .detach();
    }

    fn apply_external_drop(
        &mut self,
        imported: Vec<ItemId>,
        items: Vec<DesktopItem>,
        target: &DropTarget,
        cx: &mut Context<Self>,
    ) {
        if self.exit_requested {
            return;
        }
        // Import only the confirmed items. An older enumeration must not prune
        // unrelated files created while the copy was in progress.
        let added = items
            .into_iter()
            .filter(|item| imported.contains(&item.id))
            .collect();
        self.handle_desktop_event(
            DesktopEvent::ItemsChanged(icon_nest_domain::ItemsChanged {
                added,
                ..Default::default()
            }),
            cx,
        );
        let mut imported_ids = Vec::new();
        for item_id in imported {
            if self.bridge.state.items.contains_key(&item_id) && !imported_ids.contains(&item_id) {
                imported_ids.push(item_id);
            }
        }

        match target {
            DropTarget::Fence {
                fence_id, locked, ..
            } => {
                let current_locked = *locked
                    || self
                        .bridge
                        .state
                        .layout
                        .fences
                        .iter()
                        .find(|fence| fence.id == *fence_id)
                        .is_none_or(|fence| fence.locked);
                if current_locked {
                    self.bridge.push_toast(Toast::new(
                        ToastKind::Warning,
                        text(TextKey::LockedFenceHint),
                    ));
                } else {
                    let _ = self.bridge.dispatch(DomainCommand::AssignItems {
                        ids: imported_ids,
                        fence_id: *fence_id,
                        order: None,
                    });
                }
            }
            DropTarget::Free {
                monitor_key: target_monitor,
                position: anchor,
            } => {
                let target_monitor = target_monitor.clone();
                let anchor = *anchor;
                for (index, item_id) in imported_ids.into_iter().enumerate() {
                    let target_position = self.free_drop_position(&target_monitor, anchor, index);
                    let inside_fence = self
                        .bridge
                        .state
                        .layout
                        .assignments
                        .iter()
                        .find(|assignment| assignment.item_id == item_id)
                        .and_then(|assignment| assignment.fence_id);
                    if inside_fence.is_some() {
                        let _ = self.bridge.dispatch(DomainCommand::RemoveItemFromFence {
                            item_id,
                            monitor_key: Some(target_monitor.clone()),
                            position: Some(target_position),
                        });
                    } else if self.bridge.state.items.contains_key(&item_id) {
                        let _ = self.bridge.dispatch(DomainCommand::MoveFreeItem {
                            item_id,
                            monitor_key: target_monitor.clone(),
                            position: Some(target_position),
                        });
                    }
                }
            }
        }

        self.after_change(cx);
    }

    fn free_drop_position(
        &self,
        monitor_key: &str,
        anchor: LogicalPoint,
        index: usize,
    ) -> LogicalPoint {
        let Some(monitor) = self.monitor(monitor_key) else {
            return anchor;
        };
        let work_area = monitor.logical_work_area();
        let cell = LogicalSize::new(ICON_CELL_WIDTH, ICON_CELL_HEIGHT);
        let base = clamp_origin(anchor, cell, work_area);
        let columns = (((work_area.width - 2.0 * FENCE_PADDING) / ICON_CELL_WIDTH).floor()
            as usize)
            .clamp(1, 3);
        let column = index % columns;
        let row = index / columns;
        let candidate = LogicalPoint::new(
            base.x + column as f32 * ICON_CELL_WIDTH,
            base.y + row as f32 * ICON_CELL_HEIGHT,
        );
        clamp_origin(candidate, cell, work_area)
    }

    fn drop_target_at(
        &self,
        monitor_key: &str,
        point: LogicalPoint,
        dragged_items: &[ItemId],
    ) -> DropTarget {
        let Some(monitor) = self.monitor(monitor_key) else {
            return DropTarget::Free {
                monitor_key: monitor_key.to_owned(),
                position: point,
            };
        };
        let metrics = self.metrics_for(monitor);
        let mut fences: Vec<&Fence> = self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .filter(|fence| fence.monitor_key == monitor_key)
            .collect();
        fences.sort_by_key(|fence| fence.z_order);
        for fence in fences.into_iter().rev() {
            let rect = fence_visual_rect(fence.origin, fence.size, fence.collapsed, metrics);
            if rect.contains_point(point) {
                let raw_index = self.fence_drop_index(fence, point);
                let insert_index = self.adjust_insert_index(fence.id, raw_index, dragged_items);
                return DropTarget::Fence {
                    fence_id: fence.id,
                    insert_index,
                    locked: fence.locked,
                };
            }
        }
        let work_area = monitor.logical_work_area();
        let position = clamp_origin(
            point,
            LogicalSize::new(ICON_CELL_WIDTH, ICON_CELL_HEIGHT),
            work_area,
        );
        DropTarget::Free {
            monitor_key: monitor_key.to_owned(),
            position,
        }
    }

    fn scroll_for(&self, fence: &Fence) -> f32 {
        self.scroll_offsets
            .get(&fence.id)
            .copied()
            .unwrap_or_default()
            .clamp(0.0, self.max_scroll_for(fence))
    }

    fn fence_drop_index(&self, fence: &Fence, point: LogicalPoint) -> usize {
        let count = self.bridge.state.items_in_fence(fence.id).len();
        if fence.collapsed || point.y <= fence.origin.y + TITLE_BAR_HEIGHT {
            return count;
        }
        let scroll = self.scroll_for(fence);
        let columns = icon_columns(fence.size.width);
        let step = icon_grid_step(fence.size.width, fence.icon_alignment);
        let content_x = point.x - fence.origin.x - FENCE_PADDING;
        let content_y = point.y - (fence.origin.y + TITLE_BAR_HEIGHT) - FENCE_PADDING + scroll;
        let column = (content_x / step).floor() as isize;
        let row = (content_y / ICON_CELL_HEIGHT).floor().max(0.0) as usize;
        let column = column.clamp(0, columns.saturating_sub(1) as isize) as usize;
        (row.saturating_mul(columns) + column).min(count)
    }

    fn adjust_insert_index(
        &self,
        fence_id: FenceId,
        raw_index: usize,
        dragged_items: &[ItemId],
    ) -> usize {
        if dragged_items.is_empty() {
            return raw_index;
        }
        let current: Vec<&DesktopItem> = self.bridge.state.items_in_fence(fence_id);
        let moved_before = current
            .iter()
            .take(raw_index.min(current.len()))
            .filter(|item| dragged_items.contains(&item.id))
            .count();
        raw_index.saturating_sub(moved_before)
    }

    fn source_items_locked(&self, item_ids: &[ItemId]) -> bool {
        item_ids.iter().any(|item_id| {
            self.bridge
                .state
                .layout
                .assignments
                .iter()
                .find(|assignment| &assignment.item_id == item_id)
                .and_then(|assignment| assignment.fence_id)
                .and_then(|fence_id| {
                    self.bridge
                        .state
                        .layout
                        .fences
                        .iter()
                        .find(|fence| fence.id == fence_id)
                })
                .is_some_and(|fence| fence.locked)
        })
    }

    fn free_item_layouts(&self, monitor_key: &str) -> Vec<(ItemId, LogicalRect)> {
        let Some(monitor) = self.monitor(monitor_key) else {
            return Vec::new();
        };
        let work_area = monitor.logical_work_area();
        let primary_key = self.primary_monitor_key().unwrap_or_default();
        let mut explicit = Vec::new();
        let mut automatic = Vec::new();
        for item in self.bridge.state.free_items() {
            let assignment = self
                .bridge
                .state
                .layout
                .assignments
                .iter()
                .find(|assignment| assignment.item_id == item.id);
            let target_monitor = assignment
                .and_then(|assignment| assignment.monitor_key.clone())
                .unwrap_or_else(|| primary_key.clone());
            if target_monitor != monitor_key {
                continue;
            }
            if let Some(position) = assignment.and_then(|assignment| assignment.free_position) {
                explicit.push((
                    item.id.clone(),
                    LogicalRect::new(position.x, position.y, ICON_CELL_WIDTH, ICON_CELL_HEIGHT),
                ));
            } else {
                automatic.push(item.id.clone());
            }
        }

        if automatic.is_empty() {
            return explicit;
        }

        let start_x = work_area.x + FENCE_PADDING;
        let start_y = work_area.y + FENCE_PADDING;
        let usable_width = (work_area.width - 2.0 * FENCE_PADDING).max(0.0);
        let usable_height = (work_area.height - 2.0 * FENCE_PADDING).max(0.0);
        let columns = ((usable_width / ICON_CELL_WIDTH).floor() as usize).max(1);
        let rows = ((usable_height / ICON_CELL_HEIGHT).floor() as usize).max(1);
        let mut occupied = HashSet::new();

        let mark_rect = |rect: LogicalRect, occupied: &mut HashSet<(usize, usize)>| {
            let min_col = ((rect.x - start_x) / ICON_CELL_WIDTH).floor() as isize;
            let max_col = ((rect.right() - start_x) / ICON_CELL_WIDTH).ceil() as isize;
            let min_row = ((rect.y - start_y) / ICON_CELL_HEIGHT).floor() as isize;
            let max_row = ((rect.bottom() - start_y) / ICON_CELL_HEIGHT).ceil() as isize;
            for row in min_row.max(0)..=max_row.min(rows.saturating_sub(1) as isize) {
                for column in min_col.max(0)..=max_col.min(columns.saturating_sub(1) as isize) {
                    occupied.insert((row as usize, column as usize));
                }
            }
        };

        for (_, rect) in &explicit {
            mark_rect(*rect, &mut occupied);
        }
        let metrics = ThemeMetrics::for_scale_factor(monitor.scale_factor);
        for fence in self
            .bridge
            .state
            .layout
            .fences
            .iter()
            .filter(|fence| fence.monitor_key == monitor_key)
        {
            mark_rect(
                fence_visual_rect(fence.origin, fence.size, fence.collapsed, metrics),
                &mut occupied,
            );
        }

        let mut next_cell = 0usize;
        let total_cells = columns.saturating_mul(rows).max(1);
        for item_id in automatic {
            while next_cell < total_cells
                && occupied.contains(&(next_cell / columns, next_cell % columns))
            {
                next_cell += 1;
            }
            let cell = if next_cell < total_cells {
                next_cell
            } else {
                (next_cell + explicit.len()) % total_cells
            };
            let row = cell / columns;
            let column = cell % columns;
            occupied.insert((row, column));
            next_cell = cell.saturating_add(1);
            explicit.push((
                item_id,
                LogicalRect::new(
                    start_x + column as f32 * ICON_CELL_WIDTH,
                    start_y + row as f32 * ICON_CELL_HEIGHT,
                    ICON_CELL_WIDTH,
                    ICON_CELL_HEIGHT,
                ),
            ));
        }
        explicit
    }

    fn max_scroll_for(&self, fence: &Fence) -> f32 {
        if fence.collapsed {
            return 0.0;
        }
        let count = self.bridge.state.items_in_fence(fence.id).len();
        let content_height = (fence.size.height - TITLE_BAR_HEIGHT).max(0.0);
        (icon_grid_content_height(count, fence.size.width) - content_height).max(0.0)
    }

    fn item_monitor_key(&self, item_id: &str, primary: Option<&str>) -> String {
        if let Some(assignment) = self
            .bridge
            .state
            .layout
            .assignments
            .iter()
            .find(|assignment| assignment.item_id == item_id)
        {
            if let Some(fence_id) = assignment.fence_id
                && let Some(fence) = self
                    .bridge
                    .state
                    .layout
                    .fences
                    .iter()
                    .find(|fence| fence.id == fence_id)
            {
                return fence.monitor_key.clone();
            }
            if let Some(monitor_key) = &assignment.monitor_key {
                return monitor_key.clone();
            }
        }
        primary.unwrap_or("primary").to_owned()
    }

    fn desired_icon_key(&self, item_id: &str) -> Option<IconKey> {
        let primary = self.primary_monitor_key();
        let monitor_key = self.item_monitor_key(item_id, primary.as_deref());
        let monitor = self.monitor(&monitor_key)?;
        let (size_px, dpi) = icon_dimensions(monitor.scale_factor);
        Some(IconKey {
            item_id: item_id.to_owned(),
            size_px,
            dpi,
        })
    }

    fn is_icon_key_desired(&self, key: &IconKey) -> bool {
        self.desired_icon_key(&key.item_id).as_ref() == Some(key)
    }

    fn sync_icon_requests(&mut self, cx: &mut Context<Self>) {
        let current: Vec<(ItemId, String)> = self
            .bridge
            .state
            .items
            .iter()
            .map(|(item_id, item)| (item_id.clone(), item.icon_key.clone()))
            .collect();
        let current_ids: HashSet<ItemId> = current.iter().map(|(id, _)| id.clone()).collect();
        let mut changed = HashSet::new();
        self.icon_keys
            .retain(|item_id, _| current_ids.contains(item_id));
        for (item_id, icon_key) in &current {
            if self.icon_keys.get(item_id) != Some(icon_key) {
                self.icon_keys.insert(item_id.clone(), icon_key.clone());
                changed.insert(item_id.clone());
            }
        }
        if !changed.is_empty() {
            self.icon_cache
                .retain(|key, _| !changed.contains(&key.item_id));
            self.pending_icons
                .retain(|key| !changed.contains(&key.item_id));
            self.icon_queue
                .retain(|job| !changed.contains(&job.key.item_id));
        }
        self.icon_cache
            .retain(|key, _| current_ids.contains(&key.item_id));
        self.pending_icons
            .retain(|key| current_ids.contains(&key.item_id));
        self.icon_queue
            .retain(|job| current_ids.contains(&job.key.item_id));

        let mut desired = HashSet::new();
        for (item_id, _) in &current {
            if let Some(key) = self.desired_icon_key(item_id) {
                desired.insert(key);
            }
        }
        self.icon_cache.retain(|key, _| desired.contains(key));
        self.pending_icons.retain(|key| desired.contains(key));
        self.icon_queue.retain(|job| desired.contains(&job.key));

        let mut desired_keys: Vec<IconKey> = desired.into_iter().collect();
        desired_keys.sort_by(|left, right| {
            left.item_id
                .cmp(&right.item_id)
                .then(left.size_px.cmp(&right.size_px))
                .then(left.dpi.cmp(&right.dpi))
        });
        let mut queued: HashSet<IconKey> =
            self.icon_queue.iter().map(|job| job.key.clone()).collect();
        for key in desired_keys {
            if self.icon_cache.contains_key(&key)
                || self.pending_icons.contains(&key)
                || !queued.insert(key.clone())
            {
                continue;
            }
            if let Some(icon_key) = self.icon_keys.get(&key.item_id).cloned() {
                self.icon_queue.push_back(IconJob { key, icon_key });
            }
        }
        self.pump_icon_queue(cx);
    }

    fn pump_icon_queue(&mut self, cx: &mut Context<Self>) {
        while self.icon_in_flight < MAX_ICON_WORKERS {
            let Some(job) = self.icon_queue.pop_front() else {
                break;
            };
            if self.icon_cache.contains_key(&job.key)
                || self.pending_icons.contains(&job.key)
                || !self.is_icon_key_desired(&job.key)
            {
                continue;
            }
            self.pending_icons.insert(job.key.clone());
            self.icon_in_flight += 1;
            let host = self.bridge.host().clone();
            let task_job = job.clone();
            cx.spawn(async move |shell, cx| {
                let item_id = task_job.key.item_id.clone();
                let size_px = task_job.key.size_px;
                let dpi = task_job.key.dpi;
                let result = cx
                    .background_spawn(async move { host.extract_icon(&item_id, size_px, dpi) })
                    .await;
                let _ = shell.update(cx, |shell, cx| {
                    shell.finish_icon_job(task_job, result, cx);
                });
            })
            .detach();
        }
    }

    fn finish_icon_job(
        &mut self,
        job: IconJob,
        result: Result<IconBitmap, PlatformError>,
        cx: &mut Context<Self>,
    ) {
        let placeholder = IconBitmap::placeholder(job.key.size_px, job.key.dpi as f32 / 96.0);
        let bitmap = match result {
            Ok(bitmap) if bitmap.validate() => bitmap,
            Ok(_) | Err(_) => placeholder,
        };
        let desired = self.is_icon_key_desired(&job.key);
        let current_icon = self
            .icon_keys
            .get(&job.key.item_id)
            .is_some_and(|icon_key| icon_key == &job.icon_key);
        if desired && current_icon {
            self.pending_icons.remove(&job.key);
            if let Some(image) = bitmap_to_render_image(bitmap) {
                self.icon_cache.insert(job.key, Arc::new(image));
            }
        }
        self.icon_in_flight = self.icon_in_flight.saturating_sub(1);
        self.pump_icon_queue(cx);
        cx.notify();
    }
}

fn icon_dimensions(scale_factor: f32) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let size_px = (48.0 * scale).round().clamp(16.0, 512.0) as u32;
    let dpi = (96.0 * scale).round().clamp(48.0, 384.0) as u32;
    (size_px, dpi)
}

async fn startup_shell(shell: Entity<AppShell>, cx: &mut AsyncApp) {
    match try_startup_shell(shell.clone(), cx).await {
        Ok(()) => {
            shell.update(cx, |shell, cx| shell.start_background_tasks(cx));
        }
        Err(error) => {
            rollback_startup(shell.clone(), cx).await;
            shell.update(cx, |shell, cx| {
                shell.set_outcome(LaunchOutcome::Fatal(error));
                cx.quit();
            });
        }
    }
}

async fn try_startup_shell(shell: Entity<AppShell>, cx: &mut AsyncApp) -> Result<(), String> {
    let monitors = shell.read_with(cx, |shell, _| shell.bridge.state.layout.monitors.clone());
    if monitors.is_empty() {
        return Err("当前会话没有可用的显示器工作区".to_owned());
    }

    for monitor in monitors {
        let overlay = create_overlay(shell.clone(), monitor, cx).await?;
        shell.update(cx, |shell, _| {
            shell.overlays.push(overlay);
        });
    }

    shell.update(cx, |shell, _| match shell.bridge.start_tray() {
        Ok(tray) => shell.tray = Some(tray),
        Err(_) => {
            icon_nest_platform::diagnostics::Failure::Tray.record();
            shell.bridge.push_toast(Toast::new(
                ToastKind::Warning,
                "托盘不可用，可通过桌面右键菜单退出，或运行 icon-nest --restore 恢复桌面",
            ));
        }
    });

    match IpcServer::start() {
        Ok(ipc) => {
            shell.update(cx, |shell, _| {
                shell.ipc = Some(ipc);
            });
        }
        Err(error) => {
            return Err(platform_error_message(&error));
        }
    }
    let raws: Vec<RawWindowHandle> = shell.read_with(cx, |shell, _| {
        shell.overlays.iter().map(|overlay| overlay.raw).collect()
    });
    shell
        .update(cx, |shell, _| {
            shell.bridge.set_overlay_windows(raws.clone());
            app::start_takeover(&mut shell.bridge, &raws).map(|_| ())
        })
        .map_err(|error| bridge_error_message(&error))?;

    shell
        .update(cx, |shell, _| shell.apply_overlay_visibility())
        .map_err(|error| platform_error_message(&error))?;
    Ok(())
}

async fn create_overlay(
    shell: Entity<AppShell>,
    monitor: MonitorSnapshot,
    cx: &mut AsyncApp,
) -> Result<OverlayInfo, String> {
    let displays = cx.update(|cx| cx.displays());
    let display_id = match_display_id(&monitor, &displays);
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };
    let area = monitor.work_area;
    if area.width == 0 || area.height == 0 {
        return Err(format!("显示器 {} 的工作区尺寸无效", monitor.key));
    }
    let bounds = Bounds::new(
        point(px(area.x as f32 / scale), px(area.y as f32 / scale)),
        size(
            px(area.width as f32 / scale),
            px(area.height as f32 / scale),
        ),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_decorations: None,
        ..Default::default()
    };

    let monitor_key = monitor.key.clone();
    let shell_for_view = shell.clone();
    let open_task = cx.update(|cx| {
        cx.open_window(options, move |window, cx| {
            let shell_for_view = shell_for_view.clone();
            let shell_for_close = shell_for_view.clone();
            let view =
                cx.new(|cx| OverlayView::new(shell_for_view, monitor_key.clone(), window, cx));
            window.on_window_should_close(cx, move |_window, cx| {
                shell_for_close.update(cx, |shell, cx| shell.begin_exit(cx));
                false
            });
            view
        })
    });
    let window = open_task
        .await
        .map_err(|error| format!("创建桌面画布窗口失败：{error}"))?;

    let raw_result = window.update(cx, |_view, window, _cx| {
        let handle = HasWindowHandle::window_handle(window).map_err(|error| error.to_string())?;
        Ok::<RawWindowHandle, String>(handle.as_raw())
    });
    let raw = match raw_result {
        Ok(Ok(raw)) => raw,
        Ok(Err(error)) => {
            let _ = window.update(cx, |_view, window, _cx| window.remove_window());
            return Err(format!("读取桌面画布窗口句柄失败：{error}"));
        }
        Err(error) => {
            let _ = window.update(cx, |_view, window, _cx| window.remove_window());
            return Err(format!("读取桌面画布窗口句柄失败：{error}"));
        }
    };

    let host = shell.read_with(cx, |shell, _| shell.bridge.host().clone());
    if let Err(error) = host.attach_overlay(raw, &monitor) {
        let _ = window.update(cx, |_view, window, _cx| window.remove_window());
        return Err(platform_error_message(&error));
    }
    if let Err(error) = install_session_subclass(raw, host.clone()) {
        let _ = host.detach_overlay(raw);
        let _ = window.update(cx, |_view, window, _cx| window.remove_window());
        return Err(platform_error_message(&error));
    }
    Ok(OverlayInfo {
        monitor_key: monitor.key,
        window,
        raw,
    })
}

fn match_display_id(
    monitor: &MonitorSnapshot,
    displays: &[Rc<dyn PlatformDisplay>],
) -> Option<DisplayId> {
    let scale = if monitor.scale_factor.is_finite() && monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };
    let target_x = monitor.work_area.x as f32 / scale;
    let target_y = monitor.work_area.y as f32 / scale;
    let target_width = monitor.work_area.width as f32 / scale;
    let target_height = monitor.work_area.height as f32 / scale;
    displays
        .iter()
        .min_by(|left, right| {
            let left_bounds = left.visible_bounds();
            let right_bounds = right.visible_bounds();
            let left_score = (left_bounds.origin.x.as_f32() - target_x).abs()
                + (left_bounds.origin.y.as_f32() - target_y).abs()
                + (left_bounds.size.width.as_f32() - target_width).abs()
                + (left_bounds.size.height.as_f32() - target_height).abs();
            let right_score = (right_bounds.origin.x.as_f32() - target_x).abs()
                + (right_bounds.origin.y.as_f32() - target_y).abs()
                + (right_bounds.size.width.as_f32() - target_width).abs()
                + (right_bounds.size.height.as_f32() - target_height).abs();
            left_score.total_cmp(&right_score)
        })
        .filter(|display| {
            let bounds = display.visible_bounds();
            (bounds.origin.x.as_f32() - target_x).abs() <= 24.0
                && (bounds.origin.y.as_f32() - target_y).abs() <= 24.0
                && (bounds.size.width.as_f32() - target_width).abs() <= 24.0
                && (bounds.size.height.as_f32() - target_height).abs() <= 24.0
        })
        .map(|display| display.id())
}

async fn rollback_startup(shell: Entity<AppShell>, cx: &mut AsyncApp) {
    let overlays = shell.update(cx, |shell, _| {
        let overlays = std::mem::take(&mut shell.overlays);
        if let Some(tray) = shell.tray.take() {
            tray.close();
        }
        shell.ipc.take();
        shell.bridge.set_overlay_windows(Vec::new());
        overlays
    });

    let host = shell.read_with(cx, |shell, _| shell.bridge.host().clone());
    let _ = host.restore_native_desktop();
    for overlay in overlays {
        let _ = host.detach_overlay(overlay.raw);
        let _ = overlay
            .window
            .update(cx, |_view, window, _cx| window.remove_window());
    }
}

async fn rebuild_overlays(shell: Entity<AppShell>, cx: &mut AsyncApp) {
    let already_rebuilding = shell.update(cx, |shell, _| {
        if shell.rebuilding_overlays {
            true
        } else {
            shell.rebuilding_overlays = true;
            false
        }
    });
    if already_rebuilding {
        return;
    }

    let result = rebuild_overlays_inner(shell.clone(), cx).await;
    shell.update(cx, |shell, _| {
        shell.rebuilding_overlays = false;
    });
    if let Err(error) = result {
        shell.update(cx, |shell, cx| {
            shell.bridge.push_toast(Toast::new(
                ToastKind::Error,
                format!("重建显示器画布失败：{error}"),
            ));
            shell.begin_exit(cx);
            shell.set_outcome(LaunchOutcome::Fatal(format!("重建显示器画布失败：{error}")));
        });
    }
}

async fn rebuild_overlays_inner(shell: Entity<AppShell>, cx: &mut AsyncApp) -> Result<(), String> {
    let host = shell.read_with(cx, |shell, _| shell.bridge.host().clone());
    host.restore_native_desktop()
        .map_err(|error| platform_error_message(&error))?;
    let old_overlays = shell.update(cx, |shell, _| std::mem::take(&mut shell.overlays));
    for overlay in &old_overlays {
        let _ = host.detach_overlay(overlay.raw);
        let _ = overlay
            .window
            .update(cx, |_view, window, _cx| window.remove_window());
    }

    shell
        .update(cx, |shell, _| shell.bridge.reload_monitors())
        .map_err(|error| bridge_error_message(&error))?;
    let monitors = shell.read_with(cx, |shell, _| shell.bridge.state.layout.monitors.clone());
    if monitors.is_empty() {
        return Err("当前会话没有可用的显示器工作区".to_owned());
    }

    for monitor in monitors {
        let overlay = create_overlay(shell.clone(), monitor, cx).await?;
        shell.update(cx, |shell, _| {
            shell.overlays.push(overlay);
        });
    }

    let (raws, visible) = shell.read_with(cx, |shell, _| {
        (
            shell
                .overlays
                .iter()
                .map(|overlay| overlay.raw)
                .collect::<Vec<_>>(),
            shell.bridge.fences_visible(),
        )
    });
    shell
        .update(cx, |shell, _| {
            shell.bridge.set_overlay_windows(raws.clone());
            if visible {
                app::start_takeover(&mut shell.bridge, &raws).map(|_| ())
            } else {
                Ok(())
            }
        })
        .map_err(|error| bridge_error_message(&error))?;

    shell
        .update(cx, |shell, _| shell.apply_overlay_visibility())
        .map_err(|error| platform_error_message(&error))?;
    shell.update(cx, |shell, cx| shell.after_change(cx));
    Ok(())
}

fn bitmap_to_render_image(bitmap: IconBitmap) -> Option<RenderImage> {
    if !bitmap.validate() {
        return None;
    }
    let mut bgra = bitmap.rgba;
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bgra)?;
    Some(RenderImage::new(vec![image::Frame::new(image)]))
}

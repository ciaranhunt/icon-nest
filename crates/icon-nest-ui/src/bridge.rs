use std::collections::VecDeque;
use std::sync::Arc;

use icon_nest_domain::{
    AppState, DomainCommand, DomainEffect, FenceAppearance, FenceId, ItemId, Layout, NotifyLevel,
};
use icon_nest_platform::{DesktopHost, PlatformError, TrayEvent, TrayMenuAction};
use raw_window_handle::RawWindowHandle;

use crate::i18n::{domain_error_message, platform_error_message};
use crate::menus::{MenuAction, MenuContext, MenuKind, build_menu, tray_menu_spec};

const MAX_TOASTS: usize = 4;

/// Visual severity of a non-blocking notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Non-blocking toast shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
}

impl Toast {
    #[must_use]
    pub fn new(kind: ToastKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

/// Bridge failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    Domain(String),
    Platform(PlatformError),
}

impl From<icon_nest_domain::DomainError> for BridgeError {
    fn from(value: icon_nest_domain::DomainError) -> Self {
        Self::Domain(value.to_string())
    }
}

impl From<PlatformError> for BridgeError {
    fn from(value: PlatformError) -> Self {
        Self::Platform(value)
    }
}

/// Event bridge connecting UI state, the pure domain reducer, and `DesktopHost`.
pub struct UiBridge {
    pub state: AppState,
    host: Arc<dyn DesktopHost>,
    toasts: VecDeque<Toast>,
    pending_effects: VecDeque<DomainEffect>,
    fences_visible: bool,
    selected: Vec<ItemId>,
    pending_fence_rename: Option<FenceId>,
    pending_rename: Option<ItemId>,
    appearance_editor: Option<FenceId>,
    preview_appearance: Option<(FenceId, FenceAppearance)>,
    overlay_windows: Vec<RawWindowHandle>,
}

impl UiBridge {
    #[must_use]
    pub fn new(state: AppState, host: Arc<dyn DesktopHost>) -> Self {
        Self {
            state,
            host,
            toasts: VecDeque::new(),
            pending_effects: VecDeque::new(),
            fences_visible: true,
            selected: Vec::new(),
            pending_fence_rename: None,
            pending_rename: None,
            appearance_editor: None,
            preview_appearance: None,
            overlay_windows: Vec::new(),
        }
    }

    #[must_use]
    pub fn host(&self) -> &Arc<dyn DesktopHost> {
        &self.host
    }

    #[must_use]
    pub fn toasts(&self) -> Vec<Toast> {
        self.toasts.iter().cloned().collect()
    }

    pub fn dismiss_toast(&mut self) -> Option<Toast> {
        self.toasts.pop_front()
    }

    pub fn dismiss_toast_at(&mut self, index: usize) -> Option<Toast> {
        if index < self.toasts.len() {
            self.toasts.remove(index)
        } else {
            None
        }
    }

    pub fn push_toast(&mut self, toast: Toast) {
        if self.toasts.len() >= MAX_TOASTS {
            self.toasts.pop_front();
        }
        self.toasts.push_back(toast);
    }

    #[must_use]
    pub fn fences_visible(&self) -> bool {
        self.fences_visible
    }

    #[must_use]
    pub fn overlay_visible(&self) -> bool {
        self.fences_visible
            && self.state.desktop_visible
            && self.state.takeover_session.as_ref().is_some_and(|session| {
                session.status == icon_nest_domain::TakeoverStatus::Active
                    && session.native_icons_were_visible
            })
    }

    pub fn set_selection(&mut self, selected: Vec<ItemId>) {
        self.selected = selected;
    }

    #[must_use]
    pub fn selection(&self) -> &[ItemId] {
        &self.selected
    }

    #[must_use]
    pub fn pending_rename(&self) -> Option<&ItemId> {
        self.pending_rename.as_ref()
    }

    #[must_use]
    pub fn pending_fence_rename(&self) -> Option<FenceId> {
        self.pending_fence_rename
    }

    pub fn clear_pending_fence_rename(&mut self) {
        self.pending_fence_rename = None;
    }

    #[must_use]
    pub fn appearance_editor(&self) -> Option<FenceId> {
        self.appearance_editor
    }

    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.state.layout
    }

    /// Register the native overlay window handles used when takeover is
    /// resumed after it was temporarily hidden.
    pub fn set_overlay_windows(&mut self, handles: Vec<RawWindowHandle>) {
        self.overlay_windows = handles;
    }

    #[must_use]
    pub fn overlay_windows(&self) -> &[RawWindowHandle] {
        &self.overlay_windows
    }

    /// Apply a domain command, execute its effects, and convert failures to
    /// actionable toasts.
    pub fn dispatch(&mut self, command: DomainCommand) -> Result<Vec<DomainEffect>, BridgeError> {
        let startup = matches!(command, DomainCommand::SetStartWithWindows { .. }).then_some((
            self.state.layout.settings.start_with_windows,
            self.state.dirty,
        ));
        match self.state.apply(command) {
            Ok(effects) => {
                self.pending_effects.extend(effects.clone());
                if let Err(error) = self.drain_effects() {
                    if let Some((enabled, dirty)) = startup {
                        self.state.layout.settings.start_with_windows = enabled;
                        self.state.dirty = dirty;
                    }
                    return Err(error);
                }
                Ok(effects)
            }
            Err(error) => {
                self.push_toast(Toast::new(ToastKind::Error, domain_error_message(&error)));
                Err(BridgeError::Domain(error.to_string()))
            }
        }
    }

    /// Execute queued side effects. Platform errors are reported as toasts
    /// except for user cancellation, which is intentionally silent.
    pub fn drain_effects(&mut self) -> Result<(), BridgeError> {
        let mut first_error = None;
        while let Some(effect) = self.pending_effects.pop_front() {
            let result = self.execute_effect(effect);
            if let Err(error) = result {
                if let BridgeError::Platform(PlatformError::UserCancelled) = &error {
                    continue;
                }
                if let BridgeError::Platform(platform_error) = &error {
                    self.report_platform_error(platform_error);
                }
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        if let Some(error) = first_error {
            Err(error)
        } else {
            Ok(())
        }
    }

    pub(crate) fn execute_effect(&mut self, effect: DomainEffect) -> Result<(), BridgeError> {
        match effect {
            DomainEffect::PersistLayout => {
                // Persistence is intentionally scheduled by the app layer with
                // debounce; the bridge marks state dirty and exposes the layout.
            }
            DomainEffect::RefreshItems => {
                self.refresh_from_host_inner()?;
            }
            DomainEffect::OpenItem(item_id) => {
                self.host.open_item(&item_id)?;
            }
            DomainEffect::RenameItem { item_id, new_name } => {
                let updated = self.host.rename_item(&item_id, &new_name)?;
                if updated.id == item_id {
                    self.state.apply_desktop_event(
                        icon_nest_domain::DesktopEvent::ItemsChanged(
                            icon_nest_domain::ItemsChanged {
                                updated: vec![updated.clone()],
                                ..Default::default()
                            },
                        ),
                        &mut Vec::new(),
                    );
                } else {
                    if let Some(index) = self.selected.iter().position(|id| id == &item_id) {
                        self.selected[index] = updated.id.clone();
                    }
                    self.state.apply_desktop_event(
                        icon_nest_domain::DesktopEvent::ItemsChanged(
                            icon_nest_domain::ItemsChanged {
                                renamed: vec![icon_nest_domain::ItemRename {
                                    old_id: item_id,
                                    new_id: updated.id.clone(),
                                    item: updated,
                                }],
                                ..Default::default()
                            },
                        ),
                        &mut Vec::new(),
                    );
                }
            }
            DomainEffect::DeleteItems(item_ids) => {
                self.host.delete_items(&item_ids)?;
                self.refresh_from_host_inner()?;
            }
            DomainEffect::SetStartWithWindows(enabled) => {
                self.host.set_start_with_windows(enabled)?;
            }
            DomainEffect::Notify { level, message } => {
                self.push_toast(Toast::new(toast_kind(level), message));
            }
            DomainEffect::ItemDiscarded { item_id, .. } => {
                self.push_toast(Toast::new(
                    ToastKind::Warning,
                    format!("项目 {item_id} 不支持此操作"),
                ));
            }
            DomainEffect::FenceDeleted { .. } => {}
        }
        Ok(())
    }

    /// Enumerate desktop items and reconcile assignments after a completed
    /// full refresh. Enumeration failure preserves existing assignments.
    pub fn refresh_from_host(&mut self) -> Result<(), BridgeError> {
        self.refresh_from_host_inner().inspect_err(|error| {
            if let BridgeError::Platform(error) = error {
                self.report_platform_error(error);
            }
        })
    }

    fn refresh_from_host_inner(&mut self) -> Result<(), BridgeError> {
        match self.host.enumerate_items() {
            Ok(items) => {
                self.state.replace_items_after_full_enumeration(items);
                self.selected.retain(|id| self.state.items.contains_key(id));
                Ok(())
            }
            Err(error) => Err(BridgeError::Platform(error)),
        }
    }

    pub fn reload_monitors(&mut self) -> Result<(), BridgeError> {
        self.reload_monitors_inner().inspect_err(|error| {
            if let BridgeError::Platform(error) = error {
                self.report_platform_error(error);
            }
        })
    }

    fn reload_monitors_inner(&mut self) -> Result<(), BridgeError> {
        match self.host.monitors() {
            Ok(monitors) => {
                let reconciled =
                    icon_nest_domain::reconcile_monitors(self.state.layout.clone(), &monitors);
                if self.state.layout != reconciled.layout && !self.state.read_only {
                    self.state.dirty = true;
                }
                self.state.layout = reconciled.layout;
                for warning in reconciled.warnings {
                    self.push_toast(Toast::new(ToastKind::Warning, warning));
                }
                Ok(())
            }
            Err(error) => Err(BridgeError::Platform(error)),
        }
    }

    /// Build a context menu for the current focus and selection state.
    #[must_use]
    pub fn menu(&self, kind: MenuKind, fence_id: Option<FenceId>) -> Vec<crate::menus::MenuItem> {
        let fence =
            fence_id.and_then(|id| self.state.layout.fences.iter().find(|fence| fence.id == id));
        let selected_items: Vec<_> = self
            .selected
            .iter()
            .filter_map(|id| self.state.items.get(id))
            .collect();
        let selected_can_rename =
            selected_items.len() == 1 && selected_items[0].capabilities.can_rename;
        let selected_can_delete = !selected_items.is_empty()
            && selected_items
                .iter()
                .all(|item| item.capabilities.can_delete);
        let selected_in_fence = self.selected.iter().any(|id| {
            self.state
                .layout
                .assignments
                .iter()
                .any(|assignment| assignment.item_id == *id && assignment.fence_id.is_some())
        });
        build_menu(
            kind,
            &MenuContext {
                layout: &self.state.layout,
                fence,
                selected_count: selected_items.len(),
                selected_can_rename,
                selected_can_delete,
                selected_in_fence,
                fences_visible: self.fences_visible,
            },
        )
    }

    /// Dispatch a menu action through the domain layer.
    pub fn handle_menu_action(
        &mut self,
        action: MenuAction,
    ) -> Result<Vec<DomainEffect>, BridgeError> {
        let command = match action {
            MenuAction::NewFence => {
                if let Err(error) = self.reload_monitors() {
                    return match error {
                        BridgeError::Platform(error) => Err(BridgeError::Platform(error)),
                        other => Err(other),
                    };
                }
                let monitor = self
                    .state
                    .layout
                    .monitors
                    .iter()
                    .find(|monitor| monitor.is_primary)
                    .or_else(|| self.state.layout.monitors.first())
                    .cloned()
                    .unwrap_or_else(|| icon_nest_domain::MonitorSnapshot {
                        key: "primary".to_owned(),
                        device_name: "primary".to_owned(),
                        bounds: icon_nest_domain::PixelRect::new(0, 0, 1920, 1080),
                        work_area: icon_nest_domain::PixelRect::new(0, 0, 1920, 1040),
                        scale_factor: 1.0,
                        is_primary: true,
                    });
                let origin = if monitor.device_name.is_empty() {
                    icon_nest_domain::LogicalPoint::new(40.0, 40.0)
                } else {
                    crate::desktop_view::default_fence_origin(&monitor)
                };
                DomainCommand::CreateFence {
                    monitor_key: monitor.key,
                    origin,
                    size: icon_nest_domain::LogicalSize::new(
                        icon_nest_domain::DEFAULT_FENCE_WIDTH,
                        icon_nest_domain::DEFAULT_FENCE_HEIGHT,
                    ),
                    name: None,
                }
            }
            MenuAction::Refresh => {
                return self.refresh_from_host().map(|()| Vec::new());
            }
            MenuAction::RenameFence(id) => {
                if self.state.layout.fences.iter().any(|fence| fence.id == id) {
                    self.pending_fence_rename = Some(id);
                }
                return Ok(Vec::new());
            }
            MenuAction::ToggleFenceCollapsed(id, collapsed) => {
                DomainCommand::SetFenceCollapsed { id, collapsed }
            }
            MenuAction::ToggleFenceLocked(id, locked) => {
                DomainCommand::SetFenceLocked { id, locked }
            }
            MenuAction::EditFenceAppearance(id) => {
                self.appearance_editor = Some(id);
                return Ok(Vec::new());
            }
            MenuAction::SetFenceIcon(id, icon) => DomainCommand::SetFenceIcon { id, icon },
            MenuAction::EditFenceIcon(_) => return Ok(Vec::new()),
            MenuAction::SetFenceIconAlignment(id, alignment) => {
                DomainCommand::SetFenceIconAlignment { id, alignment }
            }
            MenuAction::DeleteFence(id) => DomainCommand::DeleteFence { id },
            MenuAction::CollapseAll(collapsed) => {
                DomainCommand::SetAllFencesCollapsed { collapsed }
            }
            MenuAction::LockAll(locked) => DomainCommand::SetAllFencesLocked { locked },
            MenuAction::OpenItems => DomainCommand::OpenItems {
                ids: self.selected.clone(),
            },
            MenuAction::RenameSelected => {
                let Some(item_id) = self.selected.first().cloned() else {
                    return Ok(Vec::new());
                };
                let Some(item) = self.state.items.get(&item_id) else {
                    return Ok(Vec::new());
                };
                if !item.capabilities.can_rename || self.selected.len() != 1 {
                    return Ok(Vec::new());
                }
                self.pending_rename = Some(item_id);
                return Ok(Vec::new());
            }
            MenuAction::DeleteSelected => DomainCommand::DeleteItems {
                ids: self.selected.clone(),
            },
            MenuAction::MoveSelectedToFence(fence_id) => DomainCommand::AssignItems {
                ids: self.selected.clone(),
                fence_id,
                order: None,
            },
            MenuAction::RemoveSelectedFromFence => DomainCommand::RemoveItemsFromFences {
                ids: self.selected.clone(),
            },
            MenuAction::ToggleFencesVisible => {
                return self.toggle_fences_visibility().map(|()| Vec::new());
            }
            MenuAction::AutoClassify => DomainCommand::AutoClassify,
            MenuAction::UndoAutoClassify => DomainCommand::UndoAutoClassify,
            MenuAction::RestoreNativeDesktop => {
                self.restore_and_prepare_exit()?;
                return Ok(Vec::new());
            }
            MenuAction::ToggleDynamicIsland(enabled) => DomainCommand::SetDynamicIsland { enabled },
            MenuAction::ToggleStartWithWindows(enabled) => {
                DomainCommand::SetStartWithWindows { enabled }
            }
            MenuAction::Exit => {
                return Ok(Vec::new());
            }
        };
        self.dispatch(command)
    }

    pub fn toggle_fences_visibility(&mut self) -> Result<(), BridgeError> {
        if self.fences_visible {
            match self.host.end_takeover() {
                Ok(()) => {
                    self.fences_visible = false;
                    if let Some(session) = &mut self.state.takeover_session {
                        session.transition(
                            icon_nest_domain::TakeoverStatus::Restored,
                            icon_nest_domain::now_unix_ms(),
                        );
                    }
                    self.push_toast(Toast::new(
                        ToastKind::Info,
                        crate::i18n::text(crate::i18n::TextKey::HiddenFences),
                    ));
                    Ok(())
                }
                Err(error) => {
                    self.report_platform_error(&error);
                    Err(BridgeError::Platform(error))
                }
            }
        } else {
            match self.host.begin_takeover(&self.overlay_windows) {
                Ok(handle) => {
                    self.fences_visible = true;
                    let mut session = icon_nest_domain::TakeoverSession::new(
                        std::process::id(),
                        handle.native_icons_were_visible,
                        icon_nest_domain::now_unix_ms(),
                    );
                    session.session_id = handle.session_id;
                    session.guard_pid = handle.guard_pid;
                    session.transition(
                        icon_nest_domain::TakeoverStatus::Active,
                        icon_nest_domain::now_unix_ms(),
                    );
                    self.state.set_takeover_session(Some(session));
                    self.push_toast(Toast::new(
                        ToastKind::Info,
                        crate::i18n::text(crate::i18n::TextKey::ShownFences),
                    ));
                    Ok(())
                }
                Err(error) => {
                    self.report_platform_error(&error);
                    Err(BridgeError::Platform(error))
                }
            }
        }
    }

    pub fn restore_and_prepare_exit(&mut self) -> Result<(), BridgeError> {
        match self.host.restore_native_desktop() {
            Ok(result) => {
                self.fences_visible = false;
                if let Some(session) = &mut self.state.takeover_session {
                    session.transition(
                        icon_nest_domain::TakeoverStatus::Restored,
                        icon_nest_domain::now_unix_ms(),
                    );
                }
                let message = match result {
                    icon_nest_platform::RestoreResult::NothingToRestore => {
                        crate::i18n::text(crate::i18n::TextKey::NothingToRestore)
                    }
                    icon_nest_platform::RestoreResult::Restored => {
                        crate::i18n::text(crate::i18n::TextKey::RestoreCompleted)
                    }
                    icon_nest_platform::RestoreResult::AlreadyRestored => {
                        crate::i18n::text(crate::i18n::TextKey::RestoreAlreadyComplete)
                    }
                };
                self.push_toast(Toast::new(ToastKind::Success, message));
                Ok(())
            }
            Err(error) => {
                self.report_platform_error(&error);
                Err(BridgeError::Platform(error))
            }
        }
    }

    /// Start the tray with all mandatory actions.
    pub fn start_tray(&mut self) -> Result<icon_nest_platform::TrayHandle, BridgeError> {
        let context = MenuContext {
            layout: &self.state.layout,
            fence: None,
            selected_count: self.selected.len(),
            selected_can_rename: false,
            selected_can_delete: false,
            selected_in_fence: false,
            fences_visible: self.fences_visible,
        };
        let spec = tray_menu_spec(&context);
        Ok(self.host.start_tray(spec)?)
    }

    /// Handle an event delivered by the platform tray.
    pub fn handle_tray_event(&mut self, event: TrayEvent) -> Result<(), BridgeError> {
        match event {
            TrayEvent::Action(TrayMenuAction::NewFence) => {
                self.handle_menu_action(MenuAction::NewFence)?;
            }
            TrayEvent::Action(TrayMenuAction::ToggleFencesVisible) => {
                self.handle_menu_action(MenuAction::ToggleFencesVisible)?;
            }
            TrayEvent::Action(TrayMenuAction::ToggleCollapseAll) => {
                let collapse = self
                    .state
                    .layout
                    .fences
                    .iter()
                    .any(|fence| !fence.collapsed);
                self.handle_menu_action(MenuAction::CollapseAll(collapse))?;
            }
            TrayEvent::Action(TrayMenuAction::ToggleLockAll) => {
                let lock = self.state.layout.fences.iter().any(|fence| !fence.locked);
                self.handle_menu_action(MenuAction::LockAll(lock))?;
            }
            TrayEvent::Action(TrayMenuAction::RestoreNativeDesktop) => {
                self.handle_menu_action(MenuAction::RestoreNativeDesktop)?;
            }
            TrayEvent::Action(TrayMenuAction::Exit) => {
                self.restore_and_prepare_exit()?;
            }
        }
        Ok(())
    }

    /// Start an appearance preview; dragging controls update the preview
    /// without mutating persisted state.
    pub fn preview_appearance(
        &mut self,
        fence_id: FenceId,
        appearance: FenceAppearance,
    ) -> Result<(), BridgeError> {
        appearance
            .validate()
            .map_err(|error| BridgeError::Domain(error.to_string()))?;
        self.preview_appearance = Some((fence_id, appearance));
        Ok(())
    }

    pub fn commit_appearance_preview(&mut self) -> Result<Vec<DomainEffect>, BridgeError> {
        let Some((fence_id, appearance)) = self.preview_appearance.take() else {
            return Ok(Vec::new());
        };
        self.dispatch(DomainCommand::SetFenceAppearance {
            id: fence_id,
            appearance,
        })
    }

    pub fn cancel_appearance_preview(&mut self) {
        self.preview_appearance = None;
        self.appearance_editor = None;
    }

    /// Commit an appearance edit, taking the current preview when present.
    pub fn commit_appearance_edit(
        &mut self,
        fence_id: FenceId,
        appearance: FenceAppearance,
    ) -> Result<Vec<DomainEffect>, BridgeError> {
        self.appearance_editor = None;
        self.preview_appearance = None;
        self.dispatch(DomainCommand::SetFenceAppearance {
            id: fence_id,
            appearance,
        })
    }

    /// Commit an inline item rename after the user confirms the editor.
    pub fn commit_rename(
        &mut self,
        item_id: &str,
        new_name: &str,
    ) -> Result<Vec<DomainEffect>, BridgeError> {
        self.pending_rename = None;
        self.dispatch(DomainCommand::CommitRename {
            item_id: item_id.to_owned(),
            new_name: new_name.to_owned(),
        })
    }

    pub fn cancel_rename(&mut self) {
        self.pending_rename = None;
    }

    #[must_use]
    pub fn appearance_preview(&self, fence_id: FenceId) -> Option<&FenceAppearance> {
        self.preview_appearance
            .as_ref()
            .filter(|(id, _)| *id == fence_id)
            .map(|(_, appearance)| appearance)
    }

    pub(crate) fn report_platform_error(&mut self, error: &PlatformError) {
        if *error == PlatformError::UserCancelled {
            return;
        }
        self.push_toast(Toast::new(ToastKind::Error, platform_error_message(error)));
    }
}

const fn toast_kind(level: NotifyLevel) -> ToastKind {
    match level {
        NotifyLevel::Info => ToastKind::Info,
        NotifyLevel::Warning => ToastKind::Warning,
        NotifyLevel::Error => ToastKind::Error,
    }
}

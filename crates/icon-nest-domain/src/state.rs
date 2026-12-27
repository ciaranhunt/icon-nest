use std::collections::BTreeMap;

use crate::commands::{DomainCommand, DomainEffect, NotifyLevel};
use crate::error::DomainError;
use crate::events::DesktopEvent;
use crate::layout_engine::{
    assign_item, bring_fence_to_front, create_fence, delete_fence, delete_items_assignments,
    ensure_free_assignments, migrate_item_id, move_fence, move_free_item, move_item,
    prune_assignments_after_full_enumeration, remove_item_from_fence, rename_fence,
    resize_fence_at, set_fence_appearance, set_fence_collapsed, set_fence_icon,
    set_fence_icon_alignment, set_fence_locked, set_free_item_position,
};
use crate::model::{
    DesktopItem, FenceId, ItemAssignment, ItemId, Layout, TakeoverSession, TakeoverStatus,
};

/// Mutable application state owned by the domain layer.
#[derive(Debug, Clone)]
pub struct AppState {
    pub layout: Layout,
    pub items: BTreeMap<ItemId, DesktopItem>,
    pub takeover_session: Option<TakeoverSession>,
    pub desktop_visible: bool,
    pub dirty: bool,
    pub read_only: bool,
    classification_undo: Option<Layout>,
}

impl AppState {
    #[must_use]
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            items: BTreeMap::new(),
            takeover_session: None,
            desktop_visible: true,
            dirty: false,
            read_only: false,
            classification_undo: None,
        }
    }

    #[must_use]
    pub fn can_undo_classification(&self) -> bool {
        self.classification_undo.is_some() && !self.read_only
    }

    #[must_use]
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    #[must_use]
    pub fn items_in_fence(&self, fence_id: FenceId) -> Vec<&DesktopItem> {
        let mut assignments: Vec<&ItemAssignment> = self
            .layout
            .assignments
            .iter()
            .filter(|assignment| assignment.fence_id == Some(fence_id))
            .collect();
        assignments.sort_by_key(|assignment| assignment.order);
        assignments
            .into_iter()
            .filter_map(|assignment| self.items.get(&assignment.item_id))
            .collect()
    }

    #[must_use]
    pub fn free_items(&self) -> Vec<&DesktopItem> {
        let mut assignments: Vec<&ItemAssignment> = self
            .layout
            .assignments
            .iter()
            .filter(|assignment| assignment.fence_id.is_none())
            .collect();
        assignments.sort_by_key(|assignment| assignment.order);
        assignments
            .into_iter()
            .filter_map(|assignment| self.items.get(&assignment.item_id))
            .collect()
    }

    /// Apply a domain command and return requested side effects.
    pub fn apply(&mut self, command: DomainCommand) -> Result<Vec<DomainEffect>, DomainError> {
        if self.read_only && command_mutates_layout(&command) {
            return Err(DomainError::InvalidLayout(
                "当前布局为只读，无法保存更改".to_owned(),
            ));
        }
        let mut effects = Vec::new();
        match command {
            DomainCommand::CreateFence {
                monitor_key,
                origin,
                size,
                name,
            } => {
                let fence = create_fence(
                    &mut self.layout,
                    &monitor_key,
                    origin,
                    size,
                    name.as_deref(),
                )?;
                self.mark_dirty(&mut effects);
                effects.push(DomainEffect::Notify {
                    level: NotifyLevel::Info,
                    message: format!("已创建分区“{}”", fence.name),
                });
            }
            DomainCommand::RenameFence { id, name } => {
                rename_fence(&mut self.layout, id, &name)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::MoveFence { id, origin } => {
                move_fence(&mut self.layout, id, origin)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::ResizeFence { id, origin, size } => {
                resize_fence_at(&mut self.layout, id, origin, size)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::DeleteFence { id } => {
                delete_fence(&mut self.layout, id)?;
                self.mark_dirty(&mut effects);
                effects.push(DomainEffect::FenceDeleted { fence_id: id });
            }
            DomainCommand::SetFenceCollapsed { id, collapsed } => {
                set_fence_collapsed(&mut self.layout, id, collapsed)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetFenceLocked { id, locked } => {
                set_fence_locked(&mut self.layout, id, locked)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetFenceAppearance { id, appearance } => {
                set_fence_appearance(&mut self.layout, id, appearance)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetFenceIcon { id, icon } => {
                set_fence_icon(&mut self.layout, id, icon.as_deref())?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetFenceIconAlignment { id, alignment } => {
                set_fence_icon_alignment(&mut self.layout, id, alignment)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::BringFenceToFront { id } => {
                bring_fence_to_front(&mut self.layout, id)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetAllFencesCollapsed { collapsed } => {
                for fence in &mut self.layout.fences {
                    fence.collapsed = collapsed;
                }
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetAllFencesLocked { locked } => {
                for fence in &mut self.layout.fences {
                    fence.locked = locked;
                }
                self.mark_dirty(&mut effects);
            }
            DomainCommand::AssignItems {
                ids,
                fence_id,
                order,
            } => {
                if let Some(missing) = ids.iter().find(|id| !self.items.contains_key(*id)) {
                    return Err(DomainError::ItemNotFound(missing.clone()));
                }
                crate::layout_engine::assign_items(&mut self.layout, &ids, fence_id, order)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::AssignItem {
                item_id,
                fence_id,
                order,
            } => {
                assign_item(&mut self.layout, &item_id, fence_id, order)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::MoveItem {
                item_id,
                fence_id,
                order,
            } => {
                move_item(&mut self.layout, &item_id, fence_id, order)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::SetFreeItemPosition { item_id, position } => {
                set_free_item_position(&mut self.layout, &item_id, position)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::MoveFreeItem {
                item_id,
                monitor_key,
                position,
            } => {
                move_free_item(&mut self.layout, &item_id, &monitor_key, position)?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::RemoveItemsFromFences { ids } => {
                // Apply to a draft so any locked source aborts the whole selection.
                let mut layout = self.layout.clone();
                for id in ids {
                    if layout
                        .assignments
                        .iter()
                        .any(|a| a.item_id == id && a.fence_id.is_some())
                    {
                        remove_item_from_fence(&mut layout, &id, None, None)?;
                    }
                }
                if layout != self.layout {
                    self.layout = layout;
                    self.mark_dirty(&mut effects);
                }
            }
            DomainCommand::RemoveItemFromFence {
                item_id,
                monitor_key,
                position,
            } => {
                remove_item_from_fence(
                    &mut self.layout,
                    &item_id,
                    monitor_key.as_deref(),
                    position,
                )?;
                self.mark_dirty(&mut effects);
            }
            DomainCommand::OpenItems { ids } => {
                for id in ids {
                    effects.push(DomainEffect::OpenItem(id));
                }
            }
            DomainCommand::CommitRename { item_id, new_name } => {
                if new_name.trim().is_empty() {
                    effects.push(DomainEffect::Notify {
                        level: NotifyLevel::Error,
                        message: "项目名称不能为空".to_owned(),
                    });
                } else {
                    effects.push(DomainEffect::RenameItem { item_id, new_name });
                }
            }
            DomainCommand::DeleteItems { ids } => {
                let mut deletable = Vec::new();
                for id in ids {
                    match self.items.get(&id) {
                        Some(item) if item.capabilities.can_delete => deletable.push(id),
                        Some(item) => effects.push(DomainEffect::ItemDiscarded {
                            item_id: id,
                            item_type: item.item_type,
                        }),
                        None => {}
                    }
                }
                if !deletable.is_empty() {
                    effects.push(DomainEffect::DeleteItems(deletable));
                }
            }
            DomainCommand::ApplyDesktopEvent { event } => {
                self.apply_desktop_event(event, &mut effects);
            }
            DomainCommand::SetDynamicIsland { enabled } => {
                if self.layout.settings.dynamic_island_enabled != enabled {
                    self.layout.settings.dynamic_island_enabled = enabled;
                    self.mark_dirty(&mut effects);
                }
            }
            DomainCommand::SetStartWithWindows { enabled } => {
                if self.layout.settings.start_with_windows != enabled {
                    self.layout.settings.start_with_windows = enabled;
                    self.mark_dirty(&mut effects);
                }
                effects.push(DomainEffect::SetStartWithWindows(enabled));
            }
            DomainCommand::AutoClassify => {
                let before = self.layout.clone();
                let outcome =
                    crate::classification::auto_classify(&mut self.layout, self.items.values())?;
                if self.layout != before {
                    self.classification_undo = Some(before);
                    self.mark_dirty(&mut effects);
                    effects.push(DomainEffect::Notify {
                        level: NotifyLevel::Info,
                        message: format!(
                            "已自动分类 {} 个项目，新建 {} 个分区",
                            outcome.moved_items, outcome.created_fences
                        ),
                    });
                } else {
                    effects.push(DomainEffect::Notify {
                        level: NotifyLevel::Info,
                        message: "无需移动，未识别的项目保留原位".to_owned(),
                    });
                }
            }
            DomainCommand::UndoAutoClassify => {
                if let Some(previous) = self.classification_undo.take() {
                    let existing: std::collections::HashSet<ItemId> =
                        self.items.keys().cloned().collect();
                    let mut restored = previous;
                    // Classification only changes grouping, never user preferences.
                    restored.settings = self.layout.settings.clone();
                    restored
                        .assignments
                        .retain(|assignment| existing.contains(&assignment.item_id));
                    self.layout = restored;
                    self.mark_dirty(&mut effects);
                    effects.push(DomainEffect::Notify {
                        level: NotifyLevel::Info,
                        message: "已撤销上次自动分类".to_owned(),
                    });
                } else {
                    effects.push(DomainEffect::Notify {
                        level: NotifyLevel::Warning,
                        message: "没有可撤销的自动分类".to_owned(),
                    });
                }
            }
        }
        Ok(effects)
    }

    /// Apply a platform event while preserving membership on partial or failed
    /// enumeration. Only `SnapshotInvalidated` represents a completed full refresh.
    pub fn apply_desktop_event(&mut self, event: DesktopEvent, effects: &mut Vec<DomainEffect>) {
        match event {
            DesktopEvent::ItemsChanged(changed) => {
                for id in &changed.removed {
                    self.items.remove(id);
                }
                if !changed.removed.is_empty()
                    && delete_items_assignments(&mut self.layout, &changed.removed) > 0
                {
                    self.mark_dirty(effects);
                }
                if ensure_free_assignments(&mut self.layout, &changed.added) > 0 {
                    self.mark_dirty(effects);
                }
                for item in changed.added.into_iter().chain(changed.updated) {
                    self.items.insert(item.id.clone(), item);
                }
                for rename in changed.renamed {
                    self.items.remove(&rename.old_id);
                    self.items.insert(rename.new_id.clone(), rename.item);
                    match migrate_item_id(&mut self.layout, &rename.old_id, &rename.new_id) {
                        Ok(crate::layout_engine::MigrateOutcome::Migrated) => {
                            self.mark_dirty(effects);
                        }
                        Ok(crate::layout_engine::MigrateOutcome::TargetAlreadyExists) => {
                            self.mark_dirty(effects);
                            effects.push(DomainEffect::Notify {
                                level: NotifyLevel::Warning,
                                message: "重命名后的项目已存在，已保留已有归属".to_owned(),
                            });
                        }
                        Ok(crate::layout_engine::MigrateOutcome::SourceMissing) => {}
                        Err(error) => effects.push(DomainEffect::Notify {
                            level: NotifyLevel::Warning,
                            message: format!("迁移项目归属失败：{error}"),
                        }),
                    }
                }
            }
            DesktopEvent::ExplorerRestarted => {
                effects.push(DomainEffect::RefreshItems);
            }
            DesktopEvent::DisplaysChanged => {
                effects.push(DomainEffect::PersistLayout);
                effects.push(DomainEffect::RefreshItems);
            }
            DesktopEvent::DesktopVisibilityChanged { visible } => {
                self.desktop_visible = visible;
            }
            DesktopEvent::SnapshotInvalidated => {
                effects.push(DomainEffect::RefreshItems);
            }
            DesktopEvent::ShellOperationFailed { operation, message } => {
                effects.push(DomainEffect::Notify {
                    level: NotifyLevel::Error,
                    message: format!("{operation}失败：{message}"),
                });
            }
        }
    }

    /// Replace all runtime items after a successful full enumeration.
    pub fn replace_items_after_full_enumeration(
        &mut self,
        items: Vec<DesktopItem>,
    ) -> Vec<DomainEffect> {
        let mut effects = Vec::new();
        let ids: Vec<ItemId> = items.iter().map(|item| item.id.clone()).collect();
        let added = ensure_free_assignments(&mut self.layout, &items);
        self.items = items
            .into_iter()
            .map(|item| (item.id.clone(), item))
            .collect();
        let removed = prune_assignments_after_full_enumeration(&mut self.layout, &ids);
        if added > 0 || removed > 0 {
            self.mark_dirty(&mut effects);
        }
        effects
    }

    /// Update the persisted takeover session in memory.
    pub fn set_takeover_session(&mut self, session: Option<TakeoverSession>) {
        self.takeover_session = session;
    }

    /// Advance the takeover status if a session exists.
    pub fn transition_takeover(&mut self, status: TakeoverStatus, now_unix_ms: u64) -> bool {
        if let Some(session) = &mut self.takeover_session
            && !session.status.is_terminal()
        {
            session.transition(status, now_unix_ms);
            return true;
        }
        false
    }

    fn mark_dirty(&mut self, effects: &mut Vec<DomainEffect>) {
        if self.read_only {
            return;
        }
        self.dirty = true;
        effects.push(DomainEffect::PersistLayout);
    }
}

fn command_mutates_layout(command: &DomainCommand) -> bool {
    !matches!(
        command,
        DomainCommand::OpenItems { .. }
            | DomainCommand::CommitRename { .. }
            | DomainCommand::DeleteItems { .. }
            | DomainCommand::ApplyDesktopEvent { .. }
    )
}

use uuid::Uuid;

use crate::events::DesktopEvent;
use crate::geometry::{FenceIconAlignment, LogicalPoint, LogicalSize};
use crate::model::{FenceAppearance, FenceId, ItemId, ItemType};

/// Commands accepted by the pure domain reducer.
#[derive(Debug, Clone, PartialEq)]
pub enum DomainCommand {
    CreateFence {
        monitor_key: String,
        origin: LogicalPoint,
        size: LogicalSize,
        name: Option<String>,
    },
    RenameFence {
        id: FenceId,
        name: String,
    },
    MoveFence {
        id: FenceId,
        origin: LogicalPoint,
    },
    ResizeFence {
        id: FenceId,
        origin: Option<LogicalPoint>,
        size: LogicalSize,
    },
    DeleteFence {
        id: FenceId,
    },
    SetFenceCollapsed {
        id: FenceId,
        collapsed: bool,
    },
    SetFenceLocked {
        id: FenceId,
        locked: bool,
    },
    SetFenceAppearance {
        id: FenceId,
        appearance: FenceAppearance,
    },
    SetFenceIcon {
        id: FenceId,
        icon: Option<String>,
    },
    SetFenceIconAlignment {
        id: FenceId,
        alignment: FenceIconAlignment,
    },
    BringFenceToFront {
        id: FenceId,
    },
    SetAllFencesCollapsed {
        collapsed: bool,
    },
    SetAllFencesLocked {
        locked: bool,
    },
    AssignItems {
        ids: Vec<ItemId>,
        fence_id: FenceId,
        order: Option<u32>,
    },
    AssignItem {
        item_id: ItemId,
        fence_id: FenceId,
        order: Option<u32>,
    },
    MoveItem {
        item_id: ItemId,
        fence_id: FenceId,
        order: u32,
    },
    SetFreeItemPosition {
        item_id: ItemId,
        position: Option<LogicalPoint>,
    },
    MoveFreeItem {
        item_id: ItemId,
        monitor_key: String,
        position: Option<LogicalPoint>,
    },
    RemoveItemsFromFences {
        ids: Vec<ItemId>,
    },
    RemoveItemFromFence {
        item_id: ItemId,
        monitor_key: Option<String>,
        position: Option<LogicalPoint>,
    },
    OpenItems {
        ids: Vec<ItemId>,
    },
    CommitRename {
        item_id: ItemId,
        new_name: String,
    },
    DeleteItems {
        ids: Vec<ItemId>,
    },
    ApplyDesktopEvent {
        event: DesktopEvent,
    },
    SetDynamicIsland {
        enabled: bool,
    },
    SetStartWithWindows {
        enabled: bool,
    },
    AutoClassify,
    UndoAutoClassify,
}

/// Severity used for non-blocking UI feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyLevel {
    Info,
    Warning,
    Error,
}

/// Side effects requested by the domain reducer.
#[derive(Debug, Clone, PartialEq)]
pub enum DomainEffect {
    PersistLayout,
    RefreshItems,
    OpenItem(ItemId),
    RenameItem {
        item_id: ItemId,
        new_name: String,
    },
    DeleteItems(Vec<ItemId>),
    SetStartWithWindows(bool),
    Notify {
        level: NotifyLevel,
        message: String,
    },
    ItemDiscarded {
        item_id: ItemId,
        item_type: ItemType,
    },
    FenceDeleted {
        fence_id: Uuid,
    },
}

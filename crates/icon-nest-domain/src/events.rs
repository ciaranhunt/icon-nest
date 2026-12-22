use crate::model::{DesktopItem, ItemId};

/// One item whose Shell identity changed, for example after an external rename.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRename {
    pub old_id: ItemId,
    pub new_id: ItemId,
    pub item: DesktopItem,
}

/// Incremental desktop item changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemsChanged {
    pub added: Vec<DesktopItem>,
    pub removed: Vec<ItemId>,
    pub updated: Vec<DesktopItem>,
    pub renamed: Vec<ItemRename>,
}

impl ItemsChanged {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.updated.is_empty()
            && self.renamed.is_empty()
    }
}

/// Events produced by the platform layer.
#[derive(Debug, Clone, PartialEq)]
pub enum DesktopEvent {
    ItemsChanged(ItemsChanged),
    ExplorerRestarted,
    DisplaysChanged,
    DesktopVisibilityChanged { visible: bool },
    SnapshotInvalidated,
    ShellOperationFailed { operation: String, message: String },
}

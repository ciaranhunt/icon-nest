//! Pure domain logic for Icon Nest.
//!
//! This crate intentionally has no Windows, Shell, GPUI, or filesystem-watching
//! dependencies. It owns persisted layout data, geometry, commands, state
//! reduction, and crash-safe persistence.

pub mod classification;
pub mod commands;
pub mod error;
pub mod events;
pub mod geometry;
pub mod layout;
pub mod layout_engine;
pub mod model;
pub mod persistence;
pub mod state;

use std::time::{SystemTime, UNIX_EPOCH};

pub use classification::{AutoClassifyOutcome, ItemCategory, auto_classify, classify_item};
pub use commands::{DomainCommand, DomainEffect, NotifyLevel};
pub use error::DomainError;
pub use events::{DesktopEvent, ItemRename, ItemsChanged};
pub use geometry::{
    DEFAULT_FENCE_HEIGHT, DEFAULT_FENCE_WIDTH, FENCE_PADDING, FenceIconAlignment, GRID_SIZE,
    ICON_CELL_HEIGHT, ICON_CELL_WIDTH, LogicalPoint, LogicalPx, LogicalRect, LogicalSize,
    MAX_FENCE_SIZE, MIN_FENCE_HEIGHT, MIN_FENCE_WIDTH, PixelRect, TITLE_BAR_HEIGHT, clamp_origin,
    clamp_size, icon_columns, icon_grid_content_height, icon_grid_position,
    icon_grid_position_with_alignment, icon_grid_step, snap_origin, snap_size, snap_to_grid,
    visual_fence_height,
};
pub use layout::{normalize_layout, validate_layout};
pub use layout_engine::{
    assign_item, bring_fence_to_front, create_fence, delete_fence, delete_items_assignments,
    ensure_free_assignments, hit_test_fence, migrate_item_id, move_fence, move_free_item,
    move_item, prune_assignments_after_full_enumeration, reconcile_monitors,
    remove_item_from_fence, rename_fence, resize_fence, resize_fence_at, set_fence_appearance,
    set_fence_collapsed, set_fence_icon, set_fence_icon_alignment, set_fence_locked,
    set_free_item_position,
};
pub use model::{
    AppSettings, DEFAULT_FENCE_NAME, DesktopItem, Fence, FenceAppearance, FenceId, ItemAssignment,
    ItemCapabilities, ItemId, ItemType, Layout, MAX_FENCE_ICON_CHARS, MonitorKey, MonitorSnapshot,
    TakeoverSession, TakeoverStatus, UNNAMED_ITEM_LABEL,
};
pub use persistence::{
    LayoutStore, LoadSource, LoadedLayout, TakeoverSessionStore, default_layout_path,
    default_log_dir, default_session_path,
};
pub use state::AppState;

/// Product name used in paths, messages, and logs.
pub const APP_NAME: &str = "Icon Nest";

/// Current persisted schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Current time in UTC milliseconds since the Unix epoch.
#[must_use]
pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        })
}

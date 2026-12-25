use std::collections::{BTreeMap, HashSet};

use crate::error::DomainError;
use crate::geometry::{
    DEFAULT_FENCE_WIDTH, FENCE_PADDING, ICON_CELL_WIDTH, LogicalPoint, LogicalRect, LogicalSize,
    MIN_FENCE_HEIGHT, MIN_FENCE_WIDTH, TITLE_BAR_HEIGHT, icon_grid_content_height,
    visual_fence_height,
};
use crate::layout::{find_monitor, primary_monitor};
use crate::layout_engine::{assign_items, create_fence};
use crate::model::{DesktopItem, FenceId, ItemId, ItemType, Layout};

/// Category used by automatic desktop classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemCategory {
    Folder,
    Program,
    Document,
    Image,
    Video,
    Audio,
    Archive,
    System,
    Other,
}

impl ItemCategory {
    #[must_use]
    pub const fn fence_name(self) -> &'static str {
        match self {
            Self::Folder => "文件夹",
            Self::Program => "程序",
            Self::Document => "文档",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音乐",
            Self::Archive => "压缩包",
            Self::System => "系统",
            Self::Other => "其他",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Folder => "📁",
            Self::Program => "🚀",
            Self::Document => "📄",
            Self::Image => "🖼",
            Self::Video => "🎬",
            Self::Audio => "🎵",
            Self::Archive => "📦",
            Self::System => "⚙",
            Self::Other => "⭐",
        }
    }
}

/// Result of one automatic classification pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutoClassifyOutcome {
    pub created_fences: usize,
    pub moved_items: usize,
}

/// Classify one desktop item by its Shell type and file extension.
#[must_use]
pub fn classify_item(item: &DesktopItem) -> ItemCategory {
    match item.item_type {
        ItemType::Folder => ItemCategory::Folder,
        ItemType::Shortcut => ItemCategory::Program,
        ItemType::Virtual => ItemCategory::System,
        ItemType::Unknown => ItemCategory::Other,
        ItemType::File => {
            let name = if item.parsing_name.trim().is_empty() {
                item.display_name.as_str()
            } else {
                item.parsing_name.as_str()
            };
            let extension = name
                .rsplit_once('.')
                .map(|(_, extension)| extension.to_ascii_lowercase())
                .unwrap_or_default();
            match extension.as_str() {
                "doc" | "docx" | "pdf" | "txt" | "md" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx"
                | "csv" | "odt" | "ods" | "odp" => ItemCategory::Document,
                "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif"
                | "tiff" | "heic" => ItemCategory::Image,
                "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" => {
                    ItemCategory::Video
                }
                "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" => ItemCategory::Audio,
                "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" => ItemCategory::Archive,
                "exe" | "msi" | "bat" | "cmd" | "ps1" | "lnk" | "appref-ms" => {
                    ItemCategory::Program
                }
                _ => ItemCategory::Other,
            }
        }
    }
}

/// Group desktop items into category fences on each monitor.
///
/// Items inside locked fences are left untouched. Existing unlocked fences with
/// the matching category name are reused; otherwise compact category fences are
/// created in free space on the same monitor.
pub fn auto_classify<'a>(
    layout: &mut Layout,
    items: impl IntoIterator<Item = &'a DesktopItem>,
) -> Result<AutoClassifyOutcome, DomainError> {
    let before_fences: BTreeMap<ItemId, Option<FenceId>> = layout
        .assignments
        .iter()
        .map(|assignment| (assignment.item_id.clone(), assignment.fence_id))
        .collect();
    let mut groups: BTreeMap<(String, ItemCategory), Vec<ItemId>> = BTreeMap::new();

    for item in items {
        let Some((monitor_key, source_fence)) = item_location(layout, &item.id) else {
            continue;
        };
        if source_fence.is_some_and(|fence_id| {
            layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .is_some_and(|fence| fence.locked)
        }) {
            continue;
        }
        groups
            .entry((monitor_key, classify_item(item)))
            .or_default()
            .push(item.id.clone());
    }

    let mut created_fences = 0usize;
    for ((monitor_key, category), ids) in groups {
        if ids.is_empty() {
            continue;
        }
        let work_area = work_area_for(layout, &monitor_key);
        let fence_id = if let Some(existing) = layout.fences.iter().find(|fence| {
            fence.monitor_key == monitor_key && !fence.locked && fence.name == category.fence_name()
        }) {
            let id = existing.id;
            if existing.custom_icon.is_none()
                && let Some(fence) = layout.fences.iter_mut().find(|fence| fence.id == id)
            {
                fence.custom_icon = Some(category.icon().to_owned());
            }
            id
        } else {
            let name = unique_fence_name(layout, &monitor_key, category.fence_name());
            let size = category_fence_size(ids.len(), work_area);
            let origin = free_origin(layout, &monitor_key, size, work_area);
            let created = create_fence(layout, &monitor_key, origin, size, Some(&name))?;
            if let Some(target) = layout
                .fences
                .iter_mut()
                .find(|fence| fence.id == created.id)
            {
                target.custom_icon = Some(category.icon().to_owned());
            }
            created_fences += 1;
            created.id
        };
        assign_items(layout, &ids, fence_id, None)?;
    }

    let moved_items = layout
        .assignments
        .iter()
        .filter(|assignment| {
            before_fences.get(&assignment.item_id).copied().flatten() != assignment.fence_id
        })
        .count();

    Ok(AutoClassifyOutcome {
        created_fences,
        moved_items,
    })
}

fn item_location(layout: &Layout, item_id: &str) -> Option<(String, Option<FenceId>)> {
    let assignment = layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == item_id);
    let source_fence = assignment.and_then(|assignment| assignment.fence_id);
    if let Some(fence_id) = source_fence {
        let fence = layout.fences.iter().find(|fence| fence.id == fence_id)?;
        return Some((fence.monitor_key.clone(), Some(fence_id)));
    }
    let monitor_key = assignment
        .and_then(|assignment| assignment.monitor_key.clone())
        .or_else(|| primary_monitor(&layout.monitors).map(|monitor| monitor.key.clone()))
        .unwrap_or_else(|| "primary".to_owned());
    Some((monitor_key, None))
}

fn work_area_for(layout: &Layout, monitor_key: &str) -> LogicalRect {
    find_monitor(&layout.monitors, monitor_key)
        .or_else(|| primary_monitor(&layout.monitors))
        .map(|monitor| monitor.logical_work_area())
        .unwrap_or_else(|| LogicalRect::new(0.0, 0.0, 1920.0, 1080.0))
}

fn category_fence_size(item_count: usize, work_area: LogicalRect) -> LogicalSize {
    let width = DEFAULT_FENCE_WIDTH
        .min(work_area.width)
        .max(MIN_FENCE_WIDTH.min(work_area.width));
    let columns = ((width - 2.0 * FENCE_PADDING) / ICON_CELL_WIDTH)
        .floor()
        .max(1.0) as usize;
    let rows = item_count.div_ceil(columns).max(1);
    let content_height = icon_grid_content_height(rows * columns, width);
    let height = (TITLE_BAR_HEIGHT + content_height)
        .max(MIN_FENCE_HEIGHT)
        .min(work_area.height);
    LogicalSize::new(width, height)
}

fn free_origin(
    layout: &Layout,
    monitor_key: &str,
    size: LogicalSize,
    work_area: LogicalRect,
) -> LogicalPoint {
    let occupied: Vec<LogicalRect> = layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
        .map(|fence| {
            LogicalRect::new(
                fence.origin.x,
                fence.origin.y,
                fence.size.width,
                visual_fence_height(fence.collapsed, fence.size.height),
            )
        })
        .collect();
    let margin = 24.0;
    let step = 24.0;
    let start_x = work_area.x + margin;
    let start_y = work_area.y + margin;
    let max_x = (work_area.right() - size.width).max(start_x);
    let max_y = (work_area.bottom() - size.height).max(start_y);
    let mut y = start_y;
    while y <= max_y {
        let mut x = start_x;
        while x <= max_x {
            let candidate = LogicalRect::new(x, y, size.width, size.height);
            if !occupied.iter().any(|rect| rect.intersects(candidate)) {
                return LogicalPoint::new(x, y);
            }
            x += step;
        }
        y += step;
    }
    LogicalPoint::new(start_x, start_y)
}

fn unique_fence_name(layout: &Layout, monitor_key: &str, base: &str) -> String {
    let existing: HashSet<&str> = layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
        .map(|fence| fence.name.as_str())
        .collect();
    if !existing.contains(base) {
        return base.to_owned();
    }
    for suffix in 2..=999 {
        let candidate = format!("{base} ({suffix})");
        if !existing.contains(candidate.as_str()) {
            return candidate;
        }
    }
    format!("{base} (2)")
}

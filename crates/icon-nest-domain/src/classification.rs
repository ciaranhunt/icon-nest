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
    Office,
    Development,
    Browser,
    Chat,
    Media,
    Games,
    Tools,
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
            Self::Office => "办公",
            Self::Development => "开发",
            Self::Browser => "浏览器",
            Self::Chat => "通讯",
            Self::Media => "影音",
            Self::Games => "游戏",
            Self::Tools => "工具",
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
            Self::Office => "▤",
            Self::Development => "⌨",
            Self::Browser => "◎",
            Self::Chat => "✉",
            Self::Media => "▶",
            Self::Games => "♟",
            Self::Tools => "⚒",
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

// Exact Latin tokens prevent false positives such as "steam" in "steamboat".
// Resolve the executable before its enclosing directory or user-visible alias.
const PURPOSES: &[(ItemCategory, &[&str])] = &[
    (
        ItemCategory::Office,
        &[
            "office",
            "winword",
            "excel",
            "powerpnt",
            "wps",
            "onenote",
            "libreoffice",
            "outlook",
            "办公",
            "会议纪要",
            "合同",
            "报表",
        ],
    ),
    (
        ItemCategory::Development,
        &[
            "code",
            "vscode",
            "devenv",
            "visual studio",
            "jetbrains",
            "idea64",
            "pycharm64",
            "git",
            "github",
            "docker",
            "rustup",
            "开发",
            "编程",
        ],
    ),
    (
        ItemCategory::Browser,
        &[
            "chrome",
            "msedge",
            "firefox",
            "brave",
            "browser",
            "vivaldi",
            "浏览器",
        ],
    ),
    (
        ItemCategory::Chat,
        &[
            "wechat", "weixin", "qq", "telegram", "slack", "teams", "discord", "dingtalk", "微信",
            "飞书", "钉钉",
        ],
    ),
    (
        ItemCategory::Media,
        &[
            "vlc",
            "spotify",
            "potplayer",
            "potplayermini64",
            "cloudmusic",
            "foobar2000",
            "播放器",
            "网易云音乐",
            "剪映",
        ],
    ),
    (
        ItemCategory::Games,
        &[
            "steam",
            "steamapps",
            "epicgameslauncher",
            "minecraft",
            "games",
            "游戏",
        ],
    ),
    (
        ItemCategory::Tools,
        &[
            "7zfm",
            "7zip",
            "winrar",
            "powertoys",
            "notepad",
            "everything",
            "snipaste",
            "工具",
        ],
    ),
];

fn signal(value: &str) -> Option<ItemCategory> {
    let value = value.to_lowercase();
    let mut result = None;
    for &(category, keys) in PURPOSES {
        if keys.iter().any(|key| {
            if key.is_ascii() && !key.contains(' ') {
                value
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| word == *key)
            } else {
                value.contains(key)
            }
        }) {
            if result.is_some() {
                return Some(ItemCategory::Other);
            }
            result = Some(category);
        }
    }
    result
}

#[must_use]
pub fn classify_item(item: &DesktopItem) -> ItemCategory {
    if item.item_type == ItemType::Virtual {
        return ItemCategory::System;
    }
    let path = if item.shortcut_target.is_empty() {
        &item.parsing_name
    } else {
        &item.shortcut_target
    };
    let (parent, leaf) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
    let leaf = if leaf.is_empty() {
        item.display_name.as_str()
    } else {
        leaf
    };
    let binary = leaf.to_ascii_lowercase().ends_with(".exe");
    if binary || item.item_type == ItemType::Shortcut {
        let product = signal(&item.product_name);
        let target = signal(leaf);
        if product.is_some() && target.is_some() && product != target {
            return ItemCategory::Other;
        }
        return product
            .or(target)
            .or_else(|| signal(parent))
            .or_else(|| signal(&item.display_name))
            .unwrap_or(ItemCategory::Other);
    }
    if let Some(category) = signal(&item.display_name) {
        return category;
    }
    match item.item_type {
        ItemType::Folder => ItemCategory::Folder,
        ItemType::File => {
            // A suffix alone is insufficient: require a matching name hint.
            let name = leaf.to_lowercase();
            let hints = |words: &[&str]| words.iter().any(|word| name.contains(word));
            let extension = name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_ascii_lowercase())
                .unwrap_or_default();
            match extension.as_str() {
                "doc" | "docx" | "pdf" | "txt" | "md" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx"
                | "csv" | "odt" | "ods" | "odp"
                    if hints(&[
                        "report", "invoice", "notes", "draft", "resume", "报告", "发票", "笔记",
                        "简历", "文档",
                    ]) =>
                {
                    ItemCategory::Document
                }
                "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif"
                | "tiff" | "heic"
                    if hints(&["img_", "dsc", "photo", "screenshot", "截图", "照片", "壁纸"]) =>
                {
                    ItemCategory::Image
                }
                "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v"
                    if hints(&["video", "recording", "movie", "录屏", "视频", "电影"]) =>
                {
                    ItemCategory::Video
                }
                "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma"
                    if hints(&["music", "song", "audio", "歌曲", "音乐", "录音"]) =>
                {
                    ItemCategory::Audio
                }
                "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso"
                    if hints(&["backup", "archive", "备份", "归档"]) =>
                {
                    ItemCategory::Archive
                }
                _ => ItemCategory::Other,
            }
        }
        _ => ItemCategory::Other,
    }
}

fn configured_category(layout: &Layout, item: &DesktopItem) -> ItemCategory {
    let overrides = &layout.settings.purpose_overrides;
    let Some(name) = overrides
        .get(&item.parsing_name)
        .filter(|_| !item.parsing_name.is_empty())
        .or_else(|| overrides.get(&item.display_name))
    else {
        return classify_item(item);
    };
    PURPOSES
        .iter()
        .find(|(category, _)| category.fence_name() == name)
        .map_or(ItemCategory::Other, |(category, _)| *category)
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
        let category = configured_category(layout, item);
        if category == ItemCategory::Other {
            continue;
        }
        groups
            .entry((monitor_key, category))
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

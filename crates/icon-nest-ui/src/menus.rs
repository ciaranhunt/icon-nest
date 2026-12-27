use icon_nest_domain::{Fence, FenceIconAlignment, FenceId, Layout, NotifyLevel};
use icon_nest_platform::TrayMenuSpec;

use crate::i18n::TextKey;
use crate::i18n::text;

/// Which context menu is being built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    FenceTitle,
    FenceIcons,
    Icon,
    DesktopBlank,
    Tray,
}

/// Actions that can be raised from menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    NewFence,
    Refresh,
    RenameFence(FenceId),
    ToggleFenceCollapsed(FenceId, bool),
    ToggleFenceLocked(FenceId, bool),
    EditFenceAppearance(FenceId),
    SetFenceIcon(FenceId, Option<String>),
    EditFenceIcon(FenceId),
    SetFenceIconAlignment(FenceId, FenceIconAlignment),
    DeleteFence(FenceId),
    CollapseAll(bool),
    LockAll(bool),
    OpenItems,
    RenameSelected,
    DeleteSelected,
    MoveSelectedToFence(FenceId),
    RemoveSelectedFromFence,
    ToggleFencesVisible,
    AutoClassify,
    UndoAutoClassify,
    RestoreNativeDesktop,
    ToggleDynamicIsland(bool),
    ToggleStartWithWindows(bool),
    Exit,
}

/// One enabled or disabled menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub action: Option<MenuAction>,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    pub children: Vec<MenuItem>,
}

impl MenuItem {
    #[must_use]
    fn action(label: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            action: Some(action),
            enabled: true,
            disabled_reason: None,
            children: Vec::new(),
        }
    }

    #[must_use]
    fn disabled(
        label: impl Into<String>,
        action: Option<MenuAction>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            label: label.into(),
            action,
            enabled: false,
            disabled_reason: Some(reason.into()),
            children: Vec::new(),
        }
    }
}

/// Context needed to build a menu.
#[derive(Debug, Clone)]
pub struct MenuContext<'a> {
    pub layout: &'a Layout,
    pub fence: Option<&'a Fence>,
    pub selected_count: usize,
    pub selected_can_rename: bool,
    pub selected_can_delete: bool,
    pub selected_in_fence: bool,
    pub fences_visible: bool,
}

#[must_use]
pub fn build_menu(kind: MenuKind, context: &MenuContext<'_>) -> Vec<MenuItem> {
    match kind {
        MenuKind::FenceTitle => fence_title_menu(context),
        MenuKind::FenceIcons => fence_icons_menu(context),
        MenuKind::Icon => icon_menu(context),
        MenuKind::DesktopBlank => desktop_blank_menu(context),
        MenuKind::Tray => tray_menu(context),
    }
}

fn fence_title_menu(context: &MenuContext<'_>) -> Vec<MenuItem> {
    let Some(fence) = context.fence else {
        return Vec::new();
    };
    let mut items = vec![
        MenuItem::action(text(TextKey::Rename), MenuAction::RenameFence(fence.id)),
        MenuItem::action(
            if fence.collapsed {
                text(TextKey::Expand)
            } else {
                text(TextKey::Collapse)
            },
            MenuAction::ToggleFenceCollapsed(fence.id, !fence.collapsed),
        ),
        MenuItem::action(
            if fence.locked {
                text(TextKey::Unlock)
            } else {
                text(TextKey::Lock)
            },
            MenuAction::ToggleFenceLocked(fence.id, !fence.locked),
        ),
        MenuItem::action(
            text(TextKey::Appearance),
            MenuAction::EditFenceAppearance(fence.id),
        ),
    ];

    if fence.locked {
        items.push(MenuItem::disabled(
            text(TextKey::DeleteFence),
            Some(MenuAction::DeleteFence(fence.id)),
            text(TextKey::LockedFenceHint),
        ));
    } else {
        items.push(MenuItem::action(
            text(TextKey::DeleteFence),
            MenuAction::DeleteFence(fence.id),
        ));
    }
    items
}

fn fence_icons_menu(context: &MenuContext<'_>) -> Vec<MenuItem> {
    let Some(fence) = context.fence else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let left_label = if fence.icon_alignment == FenceIconAlignment::Left {
        format!("✓ {}", text(TextKey::AlignLeft))
    } else {
        text(TextKey::AlignLeft).to_owned()
    };
    let fill_label = if fence.icon_alignment == FenceIconAlignment::Fill {
        format!("✓ {}", text(TextKey::AlignFill))
    } else {
        text(TextKey::AlignFill).to_owned()
    };
    items.push(MenuItem {
        label: text(TextKey::IconAlignment).to_owned(),
        action: None,
        enabled: true,
        disabled_reason: None,
        children: vec![
            MenuItem::action(
                left_label,
                MenuAction::SetFenceIconAlignment(fence.id, FenceIconAlignment::Left),
            ),
            MenuItem::action(
                fill_label,
                MenuAction::SetFenceIconAlignment(fence.id, FenceIconAlignment::Fill),
            ),
        ],
    });
    let mut icon_children = Vec::new();
    for (glyph, label) in [
        ("📁", "文件夹"),
        ("📄", "文档"),
        ("🖼", "图片"),
        ("🎵", "音乐"),
        ("🎬", "视频"),
        ("🚀", "程序"),
        ("🎮", "游戏"),
        ("💼", "工作"),
        ("⭐", "收藏"),
        ("📦", "压缩包"),
    ] {
        icon_children.push(MenuItem::action(
            format!("{glyph}  {label}"),
            MenuAction::SetFenceIcon(fence.id, Some(glyph.to_owned())),
        ));
    }
    icon_children.push(MenuItem::action(
        text(TextKey::ClearIcon),
        MenuAction::SetFenceIcon(fence.id, None),
    ));
    icon_children.push(MenuItem::action(
        "自定义…",
        MenuAction::EditFenceIcon(fence.id),
    ));
    items.push(MenuItem {
        label: text(TextKey::CustomIcon).to_owned(),
        action: None,
        enabled: true,
        disabled_reason: None,
        children: icon_children,
    });

    items
}

fn icon_menu(context: &MenuContext<'_>) -> Vec<MenuItem> {
    let has_selection = context.selected_count > 0;
    let mut items = Vec::new();
    if has_selection {
        items.push(MenuItem::action(text(TextKey::Open), MenuAction::OpenItems));
    } else {
        items.push(MenuItem::disabled(
            text(TextKey::Open),
            Some(MenuAction::OpenItems),
            "请先选择图标",
        ));
    }

    let rename_item = if context.selected_count == 1 && context.selected_can_rename {
        MenuItem::action(text(TextKey::Rename), MenuAction::RenameSelected)
    } else {
        let reason = if context.selected_count != 1 {
            "仅单选项目可重命名"
        } else {
            "此项目不支持重命名"
        };
        MenuItem::disabled(
            text(TextKey::Rename),
            Some(MenuAction::RenameSelected),
            reason,
        )
    };
    items.push(rename_item);

    let delete_item = if has_selection && context.selected_can_delete {
        MenuItem::action(
            text(TextKey::DeleteToRecycleBin),
            MenuAction::DeleteSelected,
        )
    } else {
        let reason = if !has_selection {
            "请先选择图标"
        } else {
            "此项目不支持删除到回收站"
        };
        MenuItem::disabled(
            text(TextKey::DeleteToRecycleBin),
            Some(MenuAction::DeleteSelected),
            reason,
        )
    };
    items.push(delete_item);

    let mut move_children = Vec::new();
    for fence in context.layout.fences.iter().filter(|fence| !fence.locked) {
        move_children.push(MenuItem::action(
            fence.name.clone(),
            MenuAction::MoveSelectedToFence(fence.id),
        ));
    }
    if move_children.is_empty() {
        items.push(MenuItem::disabled(
            text(TextKey::MoveToFence),
            None,
            "没有可用的未锁定分区",
        ));
    } else {
        items.push(MenuItem {
            label: text(TextKey::MoveToFence).to_owned(),
            action: None,
            enabled: true,
            disabled_reason: None,
            children: move_children,
        });
    }

    if context.selected_in_fence {
        items.push(MenuItem::action(
            text(TextKey::RemoveFromFence),
            MenuAction::RemoveSelectedFromFence,
        ));
    } else if has_selection {
        items.push(MenuItem::disabled(
            text(TextKey::RemoveFromFence),
            Some(MenuAction::RemoveSelectedFromFence),
            "所选项目当前位于自由桌面",
        ));
    }
    items
}

fn desktop_blank_menu(context: &MenuContext<'_>) -> Vec<MenuItem> {
    let all_collapsed = !context.layout.fences.is_empty()
        && context.layout.fences.iter().all(|fence| fence.collapsed);
    let all_locked =
        !context.layout.fences.is_empty() && context.layout.fences.iter().all(|fence| fence.locked);
    let start_with_windows = context.layout.settings.start_with_windows;
    vec![
        MenuItem::action(text(TextKey::NewFence), MenuAction::NewFence),
        MenuItem::action(text(TextKey::Refresh), MenuAction::Refresh),
        MenuItem::action(text(TextKey::AutoClassify), MenuAction::AutoClassify),
        MenuItem::action(
            text(TextKey::UndoAutoClassify),
            MenuAction::UndoAutoClassify,
        ),
        MenuItem::action(
            text(TextKey::CollapseExpandAll),
            MenuAction::CollapseAll(!all_collapsed),
        ),
        MenuItem::action(
            text(TextKey::LockUnlockAll),
            MenuAction::LockAll(!all_locked),
        ),
        MenuItem::action(
            text(TextKey::RestoreNativeDesktop),
            MenuAction::RestoreNativeDesktop,
        ),
        MenuItem::action(
            text(if context.layout.settings.dynamic_island_enabled {
                TextKey::DisableDynamicIsland
            } else {
                TextKey::EnableDynamicIsland
            }),
            MenuAction::ToggleDynamicIsland(!context.layout.settings.dynamic_island_enabled),
        ),
        MenuItem::action(
            if start_with_windows {
                text(TextKey::DisableStartWithWindows)
            } else {
                text(TextKey::EnableStartWithWindows)
            },
            MenuAction::ToggleStartWithWindows(!start_with_windows),
        ),
    ]
}

fn tray_menu(context: &MenuContext<'_>) -> Vec<MenuItem> {
    let all_collapsed = !context.layout.fences.is_empty()
        && context.layout.fences.iter().all(|fence| fence.collapsed);
    let all_locked =
        !context.layout.fences.is_empty() && context.layout.fences.iter().all(|fence| fence.locked);
    vec![
        MenuItem::action(text(TextKey::NewFence), MenuAction::NewFence),
        MenuItem::action(
            text(TextKey::ShowHideFences),
            MenuAction::ToggleFencesVisible,
        ),
        MenuItem::action(
            text(TextKey::CollapseExpandAll),
            MenuAction::CollapseAll(!all_collapsed),
        ),
        MenuItem::action(
            text(TextKey::LockUnlockAll),
            MenuAction::LockAll(!all_locked),
        ),
        MenuItem::action(
            text(TextKey::RestoreNativeDesktop),
            MenuAction::RestoreNativeDesktop,
        ),
        MenuItem::action(text(TextKey::Exit), MenuAction::Exit),
    ]
}

/// Convert a menu into the mandatory platform tray specification.
#[must_use]
pub fn tray_menu_spec(context: &MenuContext<'_>) -> TrayMenuSpec {
    use icon_nest_platform::{TrayMenuAction, TrayMenuItem};

    let items = tray_menu(context)
        .into_iter()
        .filter_map(|item| {
            let action = match item.action? {
                MenuAction::NewFence => TrayMenuAction::NewFence,
                MenuAction::ToggleFencesVisible => TrayMenuAction::ToggleFencesVisible,
                MenuAction::CollapseAll(_) => TrayMenuAction::ToggleCollapseAll,
                MenuAction::LockAll(_) => TrayMenuAction::ToggleLockAll,
                MenuAction::RestoreNativeDesktop => TrayMenuAction::RestoreNativeDesktop,
                MenuAction::Exit => TrayMenuAction::Exit,
                _ => return None,
            };
            Some(TrayMenuItem {
                action,
                label: item.label,
                enabled: item.enabled,
                disabled_reason: item.disabled_reason,
            })
        })
        .collect();
    TrayMenuSpec { items }
}

/// Human-readable notification for a menu outcome.
#[must_use]
pub fn menu_feedback(level: NotifyLevel, message: impl Into<String>) -> crate::bridge::Toast {
    let kind = match level {
        NotifyLevel::Info => crate::bridge::ToastKind::Info,
        NotifyLevel::Warning => crate::bridge::ToastKind::Warning,
        NotifyLevel::Error => crate::bridge::ToastKind::Error,
    };
    crate::bridge::Toast::new(kind, message)
}

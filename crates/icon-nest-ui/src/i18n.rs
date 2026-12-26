use icon_nest_domain::{DomainError, NotifyLevel};
use icon_nest_platform::PlatformError;

/// Strongly typed user-facing string keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKey {
    EnableDynamicIsland,
    DisableDynamicIsland,
    AppName,
    NewFence,
    Rename,
    Open,
    DeleteToRecycleBin,
    Collapse,
    Expand,
    Lock,
    Unlock,
    Appearance,
    CustomIcon,
    IconAlignment,
    AlignLeft,
    AlignFill,
    ClearIcon,
    AutoClassify,
    UndoAutoClassify,
    DeleteFence,
    MoveToFence,
    RemoveFromFence,
    Refresh,
    ShowHideFences,
    CollapseExpandAll,
    LockUnlockAll,
    RestoreNativeDesktop,
    Exit,
    EmptyFenceHint,
    DefaultFenceName,
    UnnamedItem,
    LockedFenceHint,
    InvalidName,
    ConflictName,
    LoadingIcons,
    NoDesktopItems,
    FenceHasItemsOnDelete,
    RestoreCompleted,
    RestoreAlreadyComplete,
    NothingToRestore,
    LayoutRecoveredFromBackup,
    LayoutRecoveredFromDefaults,
    LayoutNewerReadOnly,
    RestoredNativeDesktop,
    StartWithWindows,
    EnableStartWithWindows,
    DisableStartWithWindows,
    Settings,
    HiddenFences,
    ShownFences,
    Search,
    SelectAll,
    ClearSelection,
    Cancel,
    Confirm,
}

#[must_use]
pub const fn text(key: TextKey) -> &'static str {
    match key {
        TextKey::EnableDynamicIsland => "启用灵动岛",
        TextKey::DisableDynamicIsland => "关闭灵动岛",
        TextKey::AppName => "Icon Nest",
        TextKey::NewFence => "新建分区",
        TextKey::Rename => "重命名",
        TextKey::Open => "打开",
        TextKey::DeleteToRecycleBin => "删除到回收站",
        TextKey::Collapse => "折叠",
        TextKey::Expand => "展开",
        TextKey::Lock => "锁定",
        TextKey::Unlock => "解锁",
        TextKey::Appearance => "外观",
        TextKey::CustomIcon => "自定义图标",
        TextKey::IconAlignment => "图标对齐",
        TextKey::AlignLeft => "左对齐",
        TextKey::AlignFill => "铺满",
        TextKey::ClearIcon => "清除图标",
        TextKey::AutoClassify => "自动分类",
        TextKey::UndoAutoClassify => "撤销上次分类",
        TextKey::DeleteFence => "删除分区",
        TextKey::MoveToFence => "移到分区",
        TextKey::RemoveFromFence => "移出分区",
        TextKey::Refresh => "刷新",
        TextKey::ShowHideFences => "显示 / 隐藏分区",
        TextKey::CollapseExpandAll => "折叠 / 展开全部分区",
        TextKey::LockUnlockAll => "锁定 / 解锁全部",
        TextKey::RestoreNativeDesktop => "恢复原生桌面图标",
        TextKey::Exit => "退出",
        TextKey::EmptyFenceHint => "将图标拖到这里",
        TextKey::DefaultFenceName => "未命名分区",
        TextKey::UnnamedItem => "未命名项目",
        TextKey::LockedFenceHint => "分区已锁定，先解锁",
        TextKey::InvalidName => "名称无效：请输入 1 到 64 个字符",
        TextKey::ConflictName => "名称已存在，请换一个名称",
        TextKey::LoadingIcons => "正在加载图标…",
        TextKey::NoDesktopItems => "桌面上没有可显示的项目",
        TextKey::FenceHasItemsOnDelete => "删除分区后，其中的图标将返回自由桌面",
        TextKey::RestoreCompleted => "已恢复原生桌面图标",
        TextKey::RestoreAlreadyComplete => "原生桌面图标已恢复，无需重复操作",
        TextKey::NothingToRestore => "没有需要恢复的桌面接管",
        TextKey::LayoutRecoveredFromBackup => "已从布局备份恢复",
        TextKey::LayoutRecoveredFromDefaults => "布局损坏，已使用默认布局启动",
        TextKey::LayoutNewerReadOnly => "布局来自较新版本，本次以只读方式启动",
        TextKey::RestoredNativeDesktop => "已恢复原生桌面",
        TextKey::StartWithWindows => "随 Windows 启动",
        TextKey::EnableStartWithWindows => "启用随 Windows 启动",
        TextKey::DisableStartWithWindows => "关闭随 Windows 启动",
        TextKey::Settings => "设置",
        TextKey::HiddenFences => "已隐藏分区并恢复原生桌面",
        TextKey::ShownFences => "已重新显示分区",
        TextKey::Search => "搜索",
        TextKey::SelectAll => "全选",
        TextKey::ClearSelection => "清空选择",
        TextKey::Cancel => "取消",
        TextKey::Confirm => "确定",
    }
}

/// Format a message for a domain error in user-facing Chinese.
#[must_use]
pub fn domain_error_message(error: &DomainError) -> String {
    match error {
        DomainError::InvalidFenceName(_) => text(TextKey::InvalidName).to_owned(),
        DomainError::FenceLocked(_) => text(TextKey::LockedFenceHint).to_owned(),
        DomainError::FenceNotFound(_) | DomainError::ItemNotFound(_) => {
            "目标已不存在，请刷新后重试".to_owned()
        }
        DomainError::NotSupported(_) => "此项目不支持该操作".to_owned(),
        DomainError::UnsupportedSchema(version) => {
            format!("布局版本 {version} 不受支持，原文件已保留")
        }
        DomainError::InvalidGeometry(_) => "分区位置或尺寸无效".to_owned(),
        DomainError::InvalidAppearance(_) => "外观参数超出允许范围".to_owned(),
        DomainError::InvalidMonitor(_) => "显示器信息无效，请刷新显示器列表".to_owned(),
        DomainError::InvalidAssignment(_) => "图标归属无效，请拖入有效分区".to_owned(),
        DomainError::InvalidSession(_) => "接管会话文件无效，请运行恢复命令".to_owned(),
        DomainError::InvalidLayout(_) => "布局数据无效，请检查或恢复备份".to_owned(),
        DomainError::Io(message) | DomainError::Json(message) => {
            format!("保存或读取失败：{message}。请确认目录可写并查看日志")
        }
    }
}

/// Map platform failures to an actionable Chinese toast.
#[must_use]
pub fn platform_error_message(error: &PlatformError) -> String {
    #[cfg(target_os = "windows")]
    if let Some(failure) = icon_nest_platform::diagnostics::Failure::platform(error) {
        failure.record();
    }
    match error {
        PlatformError::DesktopUnavailable(_) => "桌面暂不可用，稍后会自动重试".to_owned(),
        PlatformError::MarkerWriteFailed(message) => {
            format!("无法写入接管标记：{message}。已保持原生桌面")
        }
        PlatformError::GuardLaunchFailed(message) => {
            format!("无法启动恢复守护进程：{message}。已恢复原生桌面")
        }
        PlatformError::ItemNotFound(_) => "找不到桌面项目，请等待桌面刷新后重试".to_owned(),
        PlatformError::NotSupported(message) => format!("不支持此操作：{message}"),
        PlatformError::AccessDenied(message) => {
            format!("权限不足：{message}。请检查受控文件夹访问设置")
        }
        PlatformError::Timeout(message) => {
            format!("操作超时：{message}。操作可能仍在进行，请先检查桌面再重试")
        }
        PlatformError::Shell { hresult, message } => {
            format!("Windows Shell 操作失败（0x{hresult:08X}）：{message}")
        }
        PlatformError::UserCancelled => String::new(),
        PlatformError::Io(message) => {
            format!("文件操作失败：{message}。请确认用户目录可写")
        }
        PlatformError::InvalidInput(message) => format!("输入无效：{message}"),
    }
}

#[must_use]
pub const fn notification_title(level: NotifyLevel) -> &'static str {
    match level {
        NotifyLevel::Info => "提示",
        NotifyLevel::Warning => "注意",
        NotifyLevel::Error => "错误",
    }
}

pub fn island_label(count: usize, hidden: bool, hovered: bool) -> String {
    if hidden {
        format!("{count} 项   ·   点击恢复桌面")
    } else if hovered {
        format!("{count} 项   ·   点击隐藏图标")
    } else {
        format!("桌面  {count} 项")
    }
}

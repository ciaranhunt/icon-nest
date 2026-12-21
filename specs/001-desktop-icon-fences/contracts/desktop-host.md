# Platform Contract: DesktopHost

**Feature**: `001-desktop-icon-fences` | **Version**: 1 | **Date**: 2026-12-21

`DesktopHost` 是 `icon-nest-ui` / `icon-nest-domain` 与 Windows 平台实现之间的唯一边界。
领域层与 UI 层不得直接调用 `windows` crate 的 Shell/Win32 API；所有 Shell COM、OLE、
窗口层级、托盘、单实例与恢复逻辑都封装在 `icon-nest-platform` 中。

## 1. Trait 概览

```rust
pub trait DesktopHost: Send + Sync {
    fn monitors(&self) -> Result<Vec<MonitorSnapshot>, PlatformError>;
    fn enumerate_items(&self) -> Result<Vec<DesktopItem>, PlatformError>;
    fn extract_icon(&self, item_id: &ItemId, size_px: u32, dpi: u32)
        -> Result<IconBitmap, PlatformError>;

    fn open_item(&self, item_id: &ItemId) -> Result<(), PlatformError>;
    fn rename_item(&self, item_id: &ItemId, new_name: &str)
        -> Result<DesktopItem, PlatformError>;
    fn delete_items(&self, item_ids: &[ItemId]) -> Result<(), PlatformError>;
    fn start_drag_out(&self, window: RawWindowHandle, item_ids: &[ItemId],
                      allowed_effect: DragEffect) -> Result<DragOutResult, PlatformError>;

    fn attach_overlay(&self, window: RawWindowHandle, monitor: &MonitorSnapshot)
        -> Result<(), PlatformError>;
    fn detach_overlay(&self, window: RawWindowHandle) -> Result<(), PlatformError>;
    fn begin_takeover(&self, overlays: &[RawWindowHandle])
        -> Result<TakeoverHandle, PlatformError>;
    fn end_takeover(&self) -> Result<(), PlatformError>;
    fn restore_native_desktop(&self) -> Result<RestoreResult, PlatformError>;

    fn subscribe(&self) -> async_channel::Receiver<DesktopEvent>;
    fn set_start_with_windows(&self, enabled: bool) -> Result<(), PlatformError>;
    fn start_tray(&self, menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError>;
}
```

> 说明：`RawWindowHandle` 来自 `raw-window-handle 0.6.2`；平台层在 Windows 上将其转换为
> `windows 0.62.2` 的 `HWND`。所有方法返回 `Result`，不得通过 panic 表示可恢复错误。

### 1.1 支持类型

```rust
pub struct TakeoverHandle {
    pub session_id: Uuid,
    pub native_icons_were_visible: bool,
    pub guard_pid: Option<u32>,
}

pub enum RestoreResult {
    NothingToRestore,
    Restored,
    AlreadyRestored,
}

pub enum DragEffect { Copy, Move, CopyOrMove }

pub struct DragOutResult {
    pub effect: DragEffect,
    pub target: Option<PathBuf>,
}

pub struct TrayMenuSpec { /* 至少包含第 6 节列出的菜单项 */ }
pub struct TrayHandle { /* 托盘线程句柄与菜单事件接收端 */ }
```

`PlatformError` 变体与 UI 处理方式见第 7 节。

## 2. 方法契约

| 方法 | 线程模型 | 超时 | 幂等/重试 | 错误语义 |
| --- | --- | --- | --- | --- |
| `monitors` | 工作线程 | 2s | 可重试 | `DesktopUnavailable` 表示 Explorer 未就绪 |
| `enumerate_items` | 工作线程（STA） | 5s | 可重试 | 失败时不得触发归属清理 |
| `extract_icon` | 工作线程（STA） | 2s/图标 | 可缓存 | 单图标失败返回占位或错误，不阻塞其他图标 |
| `open_item` | 工作线程（STA） | 10s | 非幂等（用户动作） | `ItemNotFound` / `NotSupported` / `Shell` |
| `rename_item` | 工作线程（STA） | 10s | 由 UI 防重入 | 冲突/非法名返回 `Shell` 并保留原名 |
| `delete_items` | 工作线程（STA） | 10s | 由 UI 防重入 | 仅进入回收站；失败不改变 UI 归属 |
| `start_drag_out` | 专用 OLE STA 线程或主线程可重入循环（Spike S6 决定） | 用户驱动 | 非幂等 | 仅文件系统项目；虚拟项目返回 `NotSupported` |
| `attach_overlay` | UI 线程 | 1s | 幂等 | 失败时不隐藏原生图标 |
| `detach_overlay` | UI 线程 | 1s | 幂等 | 已 detach 时返回成功 |
| `begin_takeover` | UI 线程 | 5s | 幂等 | 写标记或启动 guard 失败时不得隐藏图标 |
| `end_takeover` | UI 线程 | 5s | 幂等 | 恢复失败返回错误并保留会话标记 |
| `restore_native_desktop` | UI 线程或独立进程 | 5s | 幂等 | 无会话时成功；不得打开用户已关闭的图标 |
| `set_start_with_windows` | 工作线程 | 2s | 幂等 | 注册表写入失败返回 `Io` |
| `start_tray` | 专用托盘线程 | 2s | 幂等 | 失败不阻止桌面画布启动 |

### 2.1 线程与 COM 规则

- **UI 线程**：GPUI 事件循环所在线程。`attach_overlay` / `detach_overlay` /
  `begin_takeover` / `end_takeover` 必须在 UI 线程调用，或由平台层内部 marshal 到 UI 线程。
- **工作线程池**：`enumerate_items`、`extract_icon`、`open_item`、`rename_item`、
  `delete_items` 在 4-8 个 STA 工作线程执行；每个线程启动时调用
  `CoInitializeEx(None, COINIT_APARTMENTTHREADED)`，涉及 OLE 的线程调用 `OleInitialize`。
- **禁止**：不得在 GPUI 前景线程执行可能阻塞的 Shell COM 调用（枚举、图标提取、
  `IFileOperation`、`DoDragDrop`）。
- **超时**：Shell 调用可能被网络位置或第三方 Shell 扩展阻塞；超时后向 UI 返回
  `PlatformError::Timeout`，后台线程可继续清理，但不得阻塞后续操作。
- **取消**：图标请求携带递增 `request_id`；布局变化或项目刷新后丢弃过期结果。

### 2.2 事件契约

- `subscribe()` 返回单一 `async_channel::Receiver<DesktopEvent>`；平台层内部合并/去抖
  Shell 通知（150-250ms）。
- 通道采用有界容量（建议 256）；满时丢弃旧的可合并事件并发送
  `DesktopEvent::SnapshotInvalidated`（由 UI 触发一次全量刷新）。
- 收到 `ExplorerRestarted` 后，UI/平台必须重新枚举项目并恢复接管。
- 收到 `DisplaysChanged` 后，UI 必须重新读取 `monitors()`、重建/调整画布并钳制分区。
- `ShellOperationFailed` 必须包含用户可读的操作名与错误摘要，UI 以 toast 呈现。

## 3. 接管与恢复契约

会话文件中的 `status` 持久化值固定为小写 snake_case：
`preparing`、`active`、`explorer_restarting`、`restoring`、`restored`、`crashed`、`restore_failed`。
`RestoreResult::Restored` 等 PascalCase 名称是 Rust 枚举变体；写入 JSON 的 `status` 始终使用上述值。

### 3.1 `begin_takeover`

顺序不可交换：

1. 检查是否已有活动会话；有则返回现有 `TakeoverHandle`（幂等）。
2. 原子写入 `takeover-session.json`，`status = "preparing"`，
   记录 `native_icons_were_visible`（查询原生桌面图标层当前可见性）。
3. 启动 `icon-nest-guard.exe --watchdog --parent-pid <pid> --session-file <path>`。
4. 隐藏 `SysListView32`。
5. 更新会话文件为 `status = "active"`，记录 `guard_pid` 与 `desktop_listview_hwnd`。
6. 返回 `TakeoverHandle { session_id, native_icons_were_visible, guard_pid }`。

任一步失败：

- 若已修改原生图标可见性，立即恢复为接管前状态（`native_icons_were_visible`）；
- 更新/删除会话标记；
- 返回错误，UI 保持原生桌面并提示用户。

### 3.2 `end_takeover` / `restore_native_desktop`

- 正常退出或恢复时先写 `restoring`，再按 `native_icons_were_visible` 显示或保持隐藏原生
  `SysListView32`，不得擅自打开 Windows“显示桌面图标”。
- 成功后写 `restored` 并更新 `updated_at_unix_ms`（即接管结束时间），通知 guard 退出
  （命名事件或标记轮询），并等待最多 2 秒。
- 无活动会话时调用 `restore_native_desktop` 返回 `RestoreResult::NothingToRestore`。
- 恢复入口必须可在主程序无法启动、GPUI 初始化失败或布局损坏时独立工作。
- 主程序收到 `WM_QUERYENDSESSION` 时返回 `TRUE` 放行；收到 `WM_ENDSESSION` 且 `wParam` 非零时
  同步执行上述恢复时序，恢复原生图标、写 `restored` 并通知 guard，不阻止系统注销/关机。
  `WM_ENDSESSION` 的 `wParam` 为零表示会话结束被取消，保持当前接管状态。

### 3.3 Explorer 重启与桌面可见性

- 通过 `RegisterWindowMessageW("TaskbarCreated")` 与桌面窗口句柄检查检测 Explorer 重启；
  重启后重新查找 `Progman`/`WorkerW` → `SHELLDLL_DefView` → `SysListView32`，
  并重新挂接画布、隐藏新的原生图标层。
- Explorer 重启期间将会话状态写为 `explorer_restarting`；重新接管成功后写回 `active`，
  失败时写 `restore_failed`。
- Win+D、虚拟桌面切换、锁屏解锁由平台层监听并转发 `DesktopVisibilityChanged`；
  UI 据此显示/隐藏画布，但不得影响普通应用窗口。

## 4. 拖放契约

### 4.1 拖入（Explorer → 应用）

- GPUI 0.3.0 的 Windows `IDropTarget` 只接受 `CF_HDROP`，并固定返回 `DROPEFFECT_COPY`。
- 首版外部拖入按“复制到桌面”处理：
  - 源路径已在桌面目录：仅更新归属到落点分区/自由桌面；
  - 源路径不在桌面目录：在用户确认的拖放动作中通过 `IFileOperation` 复制到桌面目录，
    成功后把新项目归属到落点分区；取消或失败则不改变布局。
- 首版不支持从 Explorer 拖入虚拟 Shell 项目（如回收站）；UI 忽略并提示。

### 4.2 拖出（应用 → Explorer）

- 仅 `can_drag_out = true` 的文件系统项目可拖出；虚拟项目禁用。
- 平台层提供 `IDataObject`（`CF_HDROP` + `Preferred DropEffect`）、`IDropSource`，
  调用 `DoDragDrop`；效果由 `DragEffect { Copy, Move, CopyOrMove }` 与 Explorer 决定。
- 返回 `DragOutResult { effect: DragEffect, target: Option<PathBuf> }`；
  若返回 `Move`，文件已由 Shell 移动，UI 必须刷新桌面项目并清理原归属。
- 拖出过程不得由应用直接调用 `std::fs::rename` 或复制文件；必须由 Shell 完成。

## 5. 图标与显示器契约

```rust
pub struct IconBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,   // 行主序、左上原点、非预乘 RGBA8
    pub scale: f32,      // 取图时的 DPI 缩放
}
```

- `extract_icon` 返回的像素必须与请求的 `size_px`/`dpi` 匹配，超采样由平台层处理；
  失败返回 `PlatformError::Timeout` 或 `Shell`，由 UI 显示占位图。
- `attach_overlay` 将画布窗口定位到 `MonitorSnapshot.work_area`，处理 PerMonitorV2 DPI；
  画布不得覆盖任务栏。
- `MonitorSnapshot.key` 必须稳定：优先设备名 + EDID/设备路径哈希，无法取得时退化为
  设备名 + 分辨率。

## 6. 托盘与单实例契约

- `TrayMenuSpec` 至少包含：新建分区、显示/隐藏分区、折叠/展开全部分区、锁定/解锁全部、
  恢复原生桌面图标、退出。
- 托盘事件通过 `async_channel` 回到 UI；菜单点击“恢复原生桌面图标”时，UI 调用
  `end_takeover` 并正常退出应用。
- 单实例由平台层 `SingleInstanceGuard` 提供；主程序启动时获取，第二个实例广播
  `WM_ICON_NEST_SHOW` 后退出。

## 7. 错误映射

| `PlatformError` | 触发条件 | UI 行为 |
| --- | --- | --- |
| `DesktopUnavailable` | Explorer 未就绪/桌面层不存在 | 延迟重试（200ms 退避），不隐藏图标 |
| `MarkerWriteFailed` | 无法写 `takeover-session.json` | 中止接管，显示错误 |
| `GuardLaunchFailed` | 无法启动 `icon-nest-guard.exe` | 恢复接管前可见状态，显示错误 |
| `ItemNotFound` | PIDL 已失效 | 刷新项目列表，不重复提示 |
| `NotSupported` | 虚拟项目不支持重命名/删除/拖出 | 菜单项禁用并显示原因 |
| `AccessDenied` | 权限/受控文件夹访问 | toast 提示并保留原状态 |
| `Timeout` | Shell 调用超过时限 | toast 提示，后台清理，不冻结 UI |
| `Shell(hresult, msg)` | Shell/COM 失败 | 记录 HRESULT 与消息，toast 提示 |
| `UserCancelled` | 用户取消拖出/操作 | 静默恢复 UI |
| `Io(msg)` | 配置/注册表/文件写入失败 | toast 提示，保留旧数据 |

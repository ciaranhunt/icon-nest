# Research: Icon Nest 首版技术调研

**Date**: 2026-12-21

版本信息于 2026-12-21 通过 crates.io API 与 crates.io 发布的 crate 源码核对：
`gpui 0.3.0`、`gpui_platform 0.3.0`、`gpui_platform_windows 0.3.0`、
`gpui-tray 0.3.0`、`tray-icon 0.28.0`、`windows 0.101.0`（其中 `0.62.2` 为最新 0.62.x）。
行为结论需要在真实 Windows 10 22H2 / Windows 11 x64 机器上由 spike 复核。

## 1. Rust 与 GPUI 版本

- **Decision**: 使用最新 stable Rust（edition 2024），`gpui = "=0.3.0"`、
  `gpui_platform = "=0.3.0"`、`raw-window-handle = "0.6.2"`。
  `tray-icon 0.28.0` 要求 Rust 1.92+，因此工具链最低按 Rust 1.92 处理。
- **Rationale**: GPUI 0.3.0（2026-12-09 发布）的 Windows 后端由
  `gpui_platform_windows 0.3.0` 提供，默认启用 `d3d11`，使用 Win32 + Direct3D 11 +
  DirectWrite。GPUI README 明确说明不保证 MSRV、跟随最新 stable；其 Windows manifest
  已包含 `PerMonitorV2` DPI 感知、`asInvoker` 和 Common Controls v6。
  精确锁定版本可避免 GPUI 快速迭代导致的 API 漂移。
- **Verified capabilities**:
  - `WindowBackgroundAppearance` 支持 `Transparent`、`Blurred`、`MicaBackdrop`、
    `MicaAltBackdrop`，Windows 后端通过 `set_window_composition_attribute` / DWM 实现。
  - `gpui::Window` 实现 `raw_window_handle::HasWindowHandle`，可取得 Win32 `HWND`；
    注意 `Window::window_handle()` 固有方法返回 GPUI 自己的 `AnyWindowHandle`，
    调用 raw handle 时需使用 `HasWindowHandle::window_handle(window)`。
  - Windows 后端在平台初始化时调用 `OleInitialize`，并为每个窗口注册 `IDropTarget`；
    `FileDropEvent`/`ExternalPaths` 可接收 Explorer 拖入的 `CF_HDROP` 文件。
  - Windows 后端未实现 `start_external_drag`（`can_start_external_drag` 仍为默认
    `false`），因此拖出到 Explorer 需自行实现 OLE。
- **Alternatives considered**:
  - `gpui-component 1.1.0`：可提供现成组件，但首版界面简单，增加依赖面；暂不采用。
  - `gpui-tray 0.3.0`：默认依赖 `gpui 0.2.2`，与 `gpui 0.3.0` 不匹配；不采用。
  - 使用 git 版本 GPUI：更新不可控，与发布版行为可能不同；首版固定 crates.io 0.3.0。

## 2. Windows 绑定版本

- **Decision**: `icon-nest-platform` 与 `icon-nest-guard` 统一使用
  `windows = "=0.62.2"`（按需启用 `Win32_*` features），并直接依赖
  `raw-window-handle = "0.6.2"`。
- **Rationale**: `gpui_platform_windows 0.3.0` 依赖 `windows 0.62`。若本项目使用最新
  `windows 0.101.0`，依赖图中会同时存在两个 `windows` 版本，`HWND` 等类型不能直接互传，
  必须经裸指针转换并处理两套 API 差异。锁定 0.62.2 可避免这一层复杂度。
  `tray-icon` 内部使用 `windows-sys 0.60-0.61`，但托盘与主程序之间只传菜单事件，
  不共享 Win32 类型，因此可以共存。
- **Alternatives considered**:
  - `windows 0.101.0`：更新，但与 GPUI 0.3.0 的 `HWND` 不兼容；等 GPUI 升级后再跟进。
  - 全部使用 `windows-sys`：更轻量，但失去 `windows` crate 的 COM 包装与类型安全；
    本项目大量使用 Shell COM，保留 `windows` 更合适。

## 3. 桌面层窗口与输入

- **Decision**: 每台显示器的工作区创建一个透明 GPUI 窗口作为桌面画布。主方案是创建
  `WindowKind::Normal` + `titlebar.appears_transparent = true` +
  `WindowBackgroundAppearance::Transparent`，取得 `HWND` 后用 Win32 调整为无边框、
  `WS_EX_TOOLWINDOW`、移除 `WS_EX_APPWINDOW`，并尝试挂接 `WorkerW`/`Progman` 桌面层；
  若挂接导致 D3D11、输入或 Win+D 行为异常，则退化为置底工具窗口，并与桌面可见性同步。
  交互式桌面画布不使用 `WS_EX_NOACTIVATE`，以保证点击桌面时能正常激活/取消激活普通应用。
- **Rationale**: GPUI 默认 `WindowKind::Normal` 使用 `WS_EX_APPWINDOW` 与 `WS_SYSMENU`，
  会出现在任务栏/Alt+Tab 并被 Win+D 最小化；`WindowKind::PopUp` 使用
  `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`，始终置顶，不符合桌面层需求。因此必须在创建后
  通过 Win32 调整窗口样式与层级。具体行为由 Spike S1/S2 决定。
- **Hit-testing**: 首版采用每显示器一个覆盖工作区的透明画布，空白区域由应用接收，
  用于分区外空白桌面无修饰键拖拽创建分区、自由桌面 `Ctrl+拖拽` 框选和桌面右键菜单；若 Spike 发现需要让空白区域点击穿透，
  再用 `SetWindowRgn` 或 `WM_NCHITTEST` 返回 `HTTRANSPARENT` 处理。
- **Alternatives considered**:
  - 仅画半透明背景、保留原生图标：无法真正把图标归入分区和重排；拒绝。
  - 每个分区一个独立窗口：跨窗口拖拽、自由桌面图标和层级管理复杂；首版拒绝。
  - 把桌面文件移动到应用目录：违反宪法原则 I；拒绝。

## 4. 原生桌面图标接管与恢复

- **Decision**: 启动接管时先原子写入 `takeover-session.json`（`preparing`），记录原生图标层原始可见状态；
  启动 `icon-nest-guard.exe` watchdog 后再隐藏 `SHELLDLL_DefView` 下的 `SysListView32`，成功后写 `active`。
  正常退出时主程序恢复原生图标并通知 guard 退出；主进程崩溃或被强杀时由 guard 恢复。
  `icon-nest --restore` 与 `icon-nest-guard --restore` 都提供不依赖 GPUI 的恢复路径。
  Explorer 重启后重新查找 `Progman`/`WorkerW`/`SHELLDLL_DefView`/`SysListView32` 并恢复接管。
  系统注销/关机时在 `WM_QUERYENDSESSION` 返回 `TRUE` 放行，并在 `WM_ENDSESSION`
  （`wParam` 非零）中恢复原生图标，不阻止系统结束会话。
- **Rationale**: `ShowWindow(SW_HIDE)` 的状态在进程死亡后仍保留，进程内清理无法覆盖
  崩溃、强杀和断电；独立 guard 进程是无需驱动/Shell 扩展的可靠用户态恢复方式。
  不修改 Windows“显示桌面图标”设置，避免覆盖用户偏好。
- **Alternatives considered**:
  - 仅进程内 `Drop`/`atexit` 恢复：无法处理强杀；拒绝。
  - 内核驱动或 Shell 扩展：违反宪法原则 III；拒绝。
  - 保留原生图标只做覆盖层：无法实现 Fences 5 类体验；拒绝。
- **Spike S3 open questions**: Windows 10 22H2 与 Windows 11 上 `SysListView32` 的父窗口
  是 `Progman` 还是 `WorkerW`；隐藏后桌面右键、壁纸和 Win+D 是否正常；Explorer 重启
  通知的可靠触发方式；系统注销/关机时应用可用于恢复原生图标的时间窗口。

## 5. Shell 项目枚举与身份

- **Decision**: 通过桌面 Shell 命名空间枚举项目：使用
  `SHGetKnownFolderIDList(FOLDERID_Desktop)` 与 `SHBindToParent`（或 `SHGetDesktopFolder`）
  取得桌面 `IShellFolder`，调用 `EnumObjects`（`SHCONTF_FOLDERS | SHCONTF_NONFOLDERS`，
  是否包含隐藏项遵循 Shell 设置）。显示名用 `GetDisplayNameOf`（`SHGDN_NORMAL` /
  `SHGDN_INFOLDER`），解析名用 `SHGetNameFromIDList(SIGDN_DESKTOPABSOLUTEPARSING)` 或
  `SHGDN_FORPARSING`，能力位用 `GetAttributesOf`（`SFGAO_CANRENAME`、`SFGAO_CANDELETE`、
  `SFGAO_FOLDER`、`SFGAO_LINK`、`SFGAO_HIDDEN`）。
  稳定 `ItemId` 使用序列化 PIDL（`IPersistStream` / `ILSaveToStream`）的 Base64；
  解析名只作诊断，不用于身份匹配。
- **Rationale**: PIDL 同时覆盖文件系统项目和回收站、此电脑、网络等虚拟项目；
  解析名对虚拟项目不稳定，按名称匹配会在删除后重建同名文件时误关联。
  Shell 重命名通知会同时给出旧/新 PIDL，可用于更新归属。
- **Alternatives considered**:
  - `std::fs::read_dir`：只能看到文件系统项目，遗漏虚拟项目；拒绝。
  - 以路径/显示名作主键：虚拟项目无路径，且同名重建会误关联；拒绝。
  - 仅用 `SHGetFileInfo`：不提供稳定身份与完整属性；拒绝。

## 6. 图标提取与渲染

- **Decision**: 基础图标用 `IShellItemImageFactory::GetImage`（`SIIGBF_ICONONLY`、
  `SIIGBF_BIGGERSIZEOK`）按 DPI 取 48/64/96/256px 位图；覆盖标记（快捷方式箭头等）
  用 `SHGetFileInfo`（`SHGFI_ADDOVERLAYS`）或 `SHGetImageList` 补充。
  HBITMAP 用 `GetDIBits` 读出 BGRA，经 `bytemuck` 转 RGBA 后交给 GPUI `Image`。
  图标缓存按 `(ItemId, pixel_size, overlay_state)` 建内存 LRU；提取在受限工作池执行，
  单图标失败使用占位图。
- **Rationale**: 高 DPI 与覆盖标记是原生桌面观感的关键；1000 项场景必须异步、限流并缓存，
  避免阻塞 GPUI 主线程。
- **Alternatives considered**:
  - 只用 `SHGetFileInfo`：尺寸受限、256px 质量不足；作为覆盖标记补充而非主路径。
  - 在 UI 线程同步提取：会卡顿；拒绝。

## 7. Shell 操作

- **Decision**: 打开项目用 `ShellExecuteExW` + `SEE_MASK_INVOKEIDLIST` + PIDL（默认动词），
  可打开文件、文件夹、快捷方式及回收站/此电脑等虚拟项目。重命名和删除用
  `IFileOperation` 在独立 STA 工作线程执行：删除设置 `FOF_ALLOWUNDO`（进入回收站），
  配合 `FOF_NOCONFIRMATION | FOF_SILENT` 并在失败时向 UI 返回明确错误；
  重命名/删除前检查 `SFGAO_CANRENAME` / `SFGAO_CANDELETE`，不支持的项目禁用操作。
- **Rationale**: `IFileOperation` 是 Vista+ 推荐的 Shell 文件操作接口，支持回收站、
  进度/撤销语义与虚拟项目能力判断；`ShellExecuteExW` 通过 PIDL 打开虚拟项目最直接。
- **Alternatives considered**:
  - 直接 `std::fs::rename/remove_file`：绕过回收站与虚拟项目；违反原则 IV；拒绝。
  - 旧 `SHFileOperation`：已过时且对 PIDL/长路径支持较弱；拒绝。
- **Threading**: `IFileOperation` 必须在 STA 线程创建并调用；工作线程需
  `CoInitializeEx(COINIT_APARTMENTTHREADED)`，涉及 OLE 时再调用 `OleInitialize`。

## 8. 拖放

- **Decision**:
  - Explorer → 应用：使用 GPUI 内置 `FileDropEvent`（`CF_HDROP`），由 `ExternalPaths`
    取路径；在 `on_drop` 中按指针所在分区/自由桌面分配归属。
  - 应用内部：使用 GPUI `on_drag` / `on_drop` 实现图标在分区、自由桌面和顺序间的移动。
  - 应用 → Explorer：在 `icon-nest-platform` 实现 `IDataObject`（`CF_HDROP` +
    `Preferred DropEffect`）、`IDropSource` 与 `DoDragDrop`；由 Spike S6 决定在独立 STA
    线程还是主线程可重入消息循环中调用。首版仅文件系统项目可拖出，虚拟项目禁用拖出，
    除非 Spike 验证 `Shell IDList Array` 可用。
- **Rationale**: GPUI 0.3.0 的 Windows 后端已实现拖入和 OLE 初始化，但没有实现拖出；
  自建 OLE 避免维护 GPUI fork，且能精确控制 `CF_HDROP` 与拖放效果。
- **Alternatives considered**:
  - Fork GPUI 增加 `start_external_drag`：可作为后续向上游贡献，首版不维护 fork。
  - 手动复制文件到 Explorer 目标：绕过 Shell 语义；拒绝。

## 9. 桌面变化监听

- **Decision**: 使用 `SHChangeNotifyRegister` 在专用隐藏消息窗口监听 Shell 通知
  （`SHCNE_CREATE`、`SHCNE_DELETE`、`SHCNE_RENAMEITEM`、`SHCNE_UPDATEDIR`、
  `SHCNE_ASSOCCHANGED` 等），收到事件后 150-250ms 去抖再刷新；
  `SHCNE_RENAMEITEM` 使用旧/新 PIDL 更新图标归属。另用 `notify 9.0.1` 监听桌面目录作为
  文件系统兜底。Explorer 重启通过 `RegisterWindowMessageW("TaskbarCreated")` 与桌面窗口
  句柄轮询检测。
- **Rationale**: `SHChangeNotifyRegister` 能覆盖虚拟项目与 Shell 重命名；`notify` 在
  Shell 通知丢失时提供第二来源。去抖可避免批量复制文件时反复全量枚举。
- **Alternatives considered**:
  - 仅定时轮询：延迟高且浪费 CPU；拒绝。
  - 仅 `notify`：看不到回收站/此电脑等虚拟项目变化；拒绝。

## 10. 持久化与恢复

- **Decision**: 使用 `serde` + `serde_json`。
  - 布局：`%APPDATA%\IconNest\layout.json`（schema v1），同目录写 `layout.json.tmp`，
    `sync_all` 后把旧文件复制/保留为 `layout.json.bak`，再用 `fs::rename` 替换
    （Windows 上对应 `MoveFileExW` 替换语义）。
  - 损坏处理：解析失败时备份为 `layout.corrupt.<timestamp>.json`，尝试 `.bak`，
    再失败则使用默认布局并提示用户；遇到更高 `schema_version` 时备份后拒绝覆盖。
  - 接管会话：`%LOCALAPPDATA%\IconNest\takeover-session.json`，与布局分开，供 guard 读取。
- **Rationale**: 布局数据量小、单写者、需要可检查与可回退；JSON + 原子替换足够满足
  原则 VI，不需要数据库。
- **Alternatives considered**:
  - SQLite：引入 schema/迁移/并发复杂度，首版无必要；拒绝。
  - TOML：嵌套数组和对象表达不如 JSON 直观；拒绝。
  - Windows 注册表：不便于备份、检查和跨环境迁移；拒绝。

## 11. 托盘、单实例与开机启动

- **Decision**:
  - 托盘：`tray-icon 0.28.0` + `muda` 菜单，在专用线程创建并运行 Win32 消息循环，
    通过 `async-channel 2.5.0` 把菜单事件送回 GPUI。
  - 单实例：`CreateMutexW` 创建 `Local\IconNest-<user>` 互斥体；第二个实例通过隐藏
    message-only 窗口广播注册消息 `WM_ICON_NEST_SHOW` 唤醒已有实例后退出。
  - 开机启动：写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 的 `IconNest`
    值为 `"<exe>" --autostart`，默认关闭。
- **Rationale**: `tray-icon` 是成熟的 Windows 托盘实现，专用线程满足其消息循环要求；
  `single-instance 0.3.3` 自 2021 年未更新，直接实现互斥体与消息广播更可控；
  HKCU Run 只需普通用户权限。
- **Alternatives considered**:
  - `gpui-tray 0.3.0`：依赖 `gpui 0.2.2`，与 0.3.0 不兼容；拒绝。
  - 任务计划程序开机启动：可延迟/提权，但首版不需要；留作后续选项。

## 12. 多显示器与 DPI

- **Decision**: 用 `EnumDisplayMonitors` + `GetMonitorInfoW` 获取显示器边界与工作区，
  用 `GetDpiForMonitor`/`GetDpiForWindow` 取得缩放；`MonitorKey` 由设备名 + EDID/设备路径
  哈希构成，无法取得时退化为设备名 + 分辨率。分区坐标保存为相对所属显示器工作区的
  逻辑像素（96 DPI 基准），显示器变化时重新映射并钳制到可见工作区。
- **Rationale**: 相对逻辑坐标能适应任务栏高度、分辨率与 DPI 变化；稳定 MonitorKey
  可在显示器重新接入时恢复原分区位置。
- **Alternatives considered**:
  - 绝对虚拟桌面像素：DPI/排列变化后容易错位；拒绝。
  - 显示器序号：拔插后不稳定；拒绝。

## 13. 日志与隐私

- **Decision**: `tracing` + `tracing-subscriber` + `tracing-appender`，日志写入
  `%LOCALAPPDATA%\IconNest\logs\icon-nest.log`（按天滚动，保留最近 7 个文件）；
  不发送遥测；不记录文件内容，只记录路径、错误码和操作结果。
- **Rationale**: 本地排障需要结构化日志，同时避免泄露用户文件信息。

## 14. 测试策略

- **Decision**:
  - 领域层：`cargo test -p icon-nest-domain` 覆盖几何/吸附、归属移动、分区删除释放、
    持久化原子写/损坏恢复/schema 校验、状态转换，不依赖 Windows。
  - 平台层：用 `MockDesktopHost` 做契约测试；Windows Shell 集成测试仅在
    `ICON_NEST_RUN_SHELL_TESTS=1` 时运行，且首版只做非破坏性枚举/图标提取。
  - UI 层：Windows 上用 GPUI `test-support` 测试视图模型/状态更新；真实渲染与交互按
    `quickstart.md` 手动验证。
  - 系统级：手动验证接管/恢复、`taskkill /F`、Explorer 重启、系统注销/关机、Win+D、拖放、多显示器/DPI。
- **Rationale**: 真实桌面上自动执行重命名/删除会破坏用户数据；把核心逻辑放在领域层
  并用 mock/门控集成测试覆盖，能在安全前提下获得高置信度。
- **Alternatives considered**:
  - 在真实桌面上跑破坏性 UI 自动化：风险高且易碎；拒绝。
  - 只做领域测试：无法覆盖 Win32/OLE 风险；拒绝。

## 15. 本地化与界面文案

- **Decision**: 首版简体中文文案集中在 `icon-nest-ui/src/i18n.rs` 的强类型常量中，
  不引入 i18n 运行时依赖；所有用户可见字符串经该模块引用，便于后续替换为资源文件。
- **Rationale**: 首版单语言，避免额外依赖；集中管理便于审查和未来本地化。

## 16. 由 Spike 关闭的未决问题

以下问题不影响规格与计划结构，但必须在实现前由 spike 给出结论：

1. `SysListView32` 在 Windows 10 22H2 / Windows 11 上的实际父窗口与隐藏副作用，以及系统注销/关机消息时序（S3）。
2. `SetParent(WorkerW/Progman)` 与 GPUI D3D11 交换链、输入、Win+D、Explorer 重启的兼容性（S2/S3）。
3. `IShellItemImageFactory` 在高 DPI 与覆盖标记上的实际输出质量（S4）。
4. `IFileOperation` 在 STA 工作线程上的超时、取消和错误码行为（S5）。
5. `DoDragDrop` 在 GPUI 事件循环中的调用方式与退出时机（S6）。
6. `tray-icon` 专用线程与 GPUI 主线程消息循环的退出顺序（S7）。

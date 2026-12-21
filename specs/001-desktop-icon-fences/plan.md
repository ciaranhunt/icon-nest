# Implementation Plan: Icon Nest 首版桌面图标分区整理

**Branch**: `main`（规格目录 `001-desktop-icon-fences`） | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

**Note**: 本文件由 `$speckit-plan` 生成，作为 `$speckit-tasks` 和实现阶段的输入。

## Summary

Icon Nest 首版在 Windows 10 22H2 / Windows 11 x64 上提供 Fences 5 类桌面图标分区体验：
接管 Explorer 原生桌面图标层，用 GPUI 绘制每个显示器的透明桌面画布、分区和图标，
通过 Windows Shell 完成枚举、打开、重命名、删除到回收站和拖放，并用独立 watchdog
与 `--restore` 保证正常退出、崩溃或强制结束后都能恢复接管前的原生桌面状态。

技术方案采用五成员 Cargo workspace：`icon-nest-domain`（纯领域模型、布局、持久化）、
`icon-nest-platform`（Windows Shell/Win32 适配）、`icon-nest-ui`（GPUI 视图）、
`icon-nest-app`（主程序）和 `icon-nest-guard`（轻量恢复守护进程）。
GPUI 0.3.0 的 Windows 后端使用 Win32 + Direct3D 11 + DirectWrite；桌面层窗口、
图标接管、OLE 拖出和崩溃恢复先通过独立 spike 验证，再进入 P1 实现。

## Technical Context

**Language/Version**: Rust stable（edition 2024；GPUI 0.3.0 跟随最新 stable，`tray-icon` 0.28.0 要求 Rust 1.92+）

**Primary Dependencies**:

- UI：`gpui = "=0.3.0"`、`gpui_platform = "=0.3.0"`（Windows 后端 `gpui_platform_windows` 0.3.0，默认启用 D3D11）
- Windows：`windows = "=0.62.2"`（与 GPUI 0.3.0 使用的 `windows 0.62` 对齐）、
  `raw-window-handle = "0.6.2"`、`tray-icon = "0.28.0"`
- 领域与持久化：`serde = "1.0.230"`（derive）、`serde_json = "1.0.157"`、
  `directories = "6.0.0"`、`uuid = "1.29.3"`（v4 + serde）、`thiserror = "2.0.21"`
- 并发与事件：`async-channel = "2.5.0"`、`notify = "9.0.1"`（文件系统兜底）
- 日志：`tracing = "0.1.45"`、`tracing-subscriber = "0.3.24"`、`tracing-appender = "0.2.6"`
- 图像：`image = "0.25.10"`（图标像素转换）、`bytemuck = "1.25.2"`（BGRA/RGBA 转换）

**Storage**: `%APPDATA%\IconNest\layout.json`（schema v1，原子写入 + `.bak` 备份）；
`%LOCALAPPDATA%\IconNest\takeover-session.json`（接管会话标记）；
`%LOCALAPPDATA%\IconNest\logs\`（日志）；首版图标缓存仅内存 LRU，可选磁盘缓存。

**Testing**: `cargo test -p icon-nest-domain`（跨平台领域单元测试）；
`cargo test -p icon-nest-platform`（`MockDesktopHost` 契约测试）；
Windows 上 `cargo test --workspace`（GPUI `test-support` 视图模型测试 +
由 `ICON_NEST_RUN_SHELL_TESTS=1` 门控的 Shell 集成测试）；
真实桌面接管、拖放、Explorer 重启和崩溃恢复按 `quickstart.md` 手动验证。

**Target Platform**: Windows 10 22H2、Windows 11 x64（MSVC 工具链）；普通用户权限（asInvoker）；
PerMonitorV2 DPI（由 GPUI `windows-manifest` 提供）。

**Project Type**: desktop-app（Cargo workspace，5 个成员 + 1 个独立 spike crate）。

**Performance Goals**: 100 个桌面项目启动到可交互 ≤ 3 秒；1000 个项目启动 ≤ 10 秒且交互无
超过 200ms 的 UI 卡顿；桌面变化后 ≤ 1 秒刷新；正常或异常退出后恢复原生图标 ≤ 5 秒。

**Constraints**: 不移动用户桌面文件；不要求管理员权限；不安装驱动、Shell 扩展或系统服务；
单实例；接管状态可恢复；配置原子写入并可回退；首版简体中文；不引入未验证的第三方 GPUI 封装。

**Scale/Scope**: 单用户会话；1-4 台显示器；20+ 分区；1000+ 桌面项目；首版 5 个 P1 用户故事、
40 条 FR、9 条成功标准。

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| 原则 | 合规方式 | 结果 |
| --- | --- | --- |
| I. 真实桌面优先，不移动用户文件 | 分区只保存布局与归属；打开、重命名、删除和拖放全部走 Windows Shell；不把文件移入应用目录 | PASS |
| II. 接管图标层必须可恢复 | 接管前写会话标记；`icon-nest-guard` 监控主进程并在异常退出时恢复；提供 `--restore`；处理 Explorer 重启 | PASS |
| III. 用户空间与最小权限 | asInvoker；数据写入用户目录；不安装驱动、Shell 扩展或系统服务 | PASS |
| IV. 原生 Shell 行为一致 | 使用 PIDL 身份、`ShellExecuteExW`、`IFileOperation` 和 OLE 拖放；虚拟项目禁用不支持的操作 | PASS |
| V. 可验证的 Rust + GPUI 边界 | domain/platform/ui/app/guard 分层；domain 无 Windows 依赖；GPUI 0.3.0 精确锁定；spike 先行 | PASS |
| VI. 布局持久化与故障安全 | schema v1；原子写 + 备份；损坏回退；显示器/DPI 变化时钳制到可见工作区 | PASS |

**Gate result**: PASS。无宪法违规，不需要 Complexity Tracking 例外。

## Project Structure

### Documentation (this feature)

```text
specs/001-desktop-icon-fences/
├── plan.md              # 本文件
├── research.md          # Phase 0 技术调研与决策
├── data-model.md        # Phase 1 数据模型与状态转换
├── quickstart.md        # Phase 1 构建与验证指南
├── contracts/
│   ├── cli.md
│   ├── desktop-host.md
│   ├── layout-schema.md
│   └── ui-interactions.md
├── checklists/
│   └── requirements.md
└── tasks.md             # Phase 2 输出（$speckit-tasks 创建）
```

### Source Code (repository root)

```text
Cargo.toml                       # workspace 与共享 lint/依赖配置
rust-toolchain.toml              # stable toolchain
crates/
├── icon-nest-domain/            # 纯 Rust：模型、几何、布局、命令/状态、持久化
│   └── src/
│       ├── lib.rs
│       ├── model.rs
│       ├── layout.rs
│       ├── geometry.rs
│       ├── layout_engine.rs
│       ├── commands.rs
│       ├── state.rs
│       ├── persistence.rs
│       └── events.rs
├── icon-nest-platform/          # Windows Shell/Win32 适配；非 Windows 提供 stub
│   └── src/
│       ├── lib.rs
│       ├── mock.rs
│       └── windows/
│           ├── mod.rs
│           ├── shell_items.rs
│           ├── shell_icons.rs
│           ├── shell_ops.rs
│           ├── desktop_window.rs
│           ├── takeover.rs
│           ├── drag_out.rs
│           ├── watcher.rs
│           ├── monitors.rs
│           ├── tray.rs
│           ├── single_instance.rs
│           ├── startup.rs
│           └── logging.rs
├── icon-nest-ui/                # GPUI 视图与交互；Windows 目标依赖 gpui
│   └── src/
│       ├── lib.rs
│       ├── app.rs
│       ├── desktop_view.rs
│       ├── fence_view.rs
│       ├── icon_view.rs
│       ├── menus.rs
│       ├── theme.rs
│       └── bridge.rs
├── icon-nest-app/               # 主程序入口（icon-nest.exe）
│   └── src/main.rs
└── icon-nest-guard/             # 轻量 watchdog / --restore（icon-nest-guard.exe）
    └── src/main.rs
spikes/
└── desktop-layer-spike/         # 独立 spike crate（不加入发布 workspace）
    ├── Cargo.toml
    └── src/main.rs
```

**Structure Decision**: 采用五成员 workspace。`icon-nest-domain` 不依赖 Windows 或 GPUI，
保证布局、归属、持久化和状态转换可在任意主机测试；`icon-nest-platform` 隔离 Win32/Shell
与 COM；`icon-nest-ui` 只负责 GPUI 视图和交互；`icon-nest-guard` 不链接 GPUI，保证主程序
无法启动或被强杀时仍能恢复桌面；`spikes/desktop-layer-spike` 独立于发布 workspace，
验证结束后可保留为技术记录或删除。

## Phase 0: Outline & Research

完整决策见 [research.md](./research.md)。关键结论：

- **GPUI 0.3.0**：Windows 后端使用 Win32 + D3D11 + DirectWrite，支持透明窗口
  （`WindowBackgroundAppearance::Transparent`）和 `raw-window-handle`，内置 OLE 初始化与
  `CF_HDROP` 文件拖入；但 Windows 尚未实现拖出到 Explorer（`start_external_drag` 为默认
  `false`），需要自建 `IDataObject`/`IDropSource`/`DoDragDrop`。
- **Windows 绑定**：`gpui_platform_windows` 0.3.0 使用 `windows 0.62`，因此本项目锁定
  `windows = "=0.62.2"`，避免 HWND 类型跨版本不兼容；不采用依赖 `gpui 0.2.2` 的
  `gpui-tray` 0.3.0，托盘改用 `tray-icon` 0.28.0。
- **桌面层窗口**：主方案为每显示器工作区一个透明 GPUI 窗口，调整 Win32 样式并尝试挂到
  `WorkerW`/`Progman` 桌面层；备选为置底的 `WS_EX_TOOLWINDOW` 顶层窗口
  （不使用 `WS_EX_APPWINDOW`，交互时正常激活）。由 Spike 2 决定最终方案。
- **接管与恢复**：隐藏 `SysListView32` 前写接管标记；`icon-nest-guard` 等待主进程并在异常
  退出时恢复原生图标；`--restore` 不依赖 GPUI；Explorer 重启后重新查找桌面层并接管；
  系统注销/关机时在 `WM_QUERYENDSESSION` 返回 `TRUE` 放行，并在 `WM_ENDSESSION`
  （`wParam` 非零）中恢复原生图标。
- **Shell 身份与操作**：使用序列化 PIDL 作为 `ItemId`，解析名仅用于诊断；打开用
  `ShellExecuteExW`，重命名/删除用 `IFileOperation`（`FOF_ALLOWUNDO` 进回收站）；
  虚拟项目通过 `SFGAO_CANRENAME`/`SFGAO_CANDELETE` 禁用不支持操作。
- **持久化**：`layout.json`（schema v1）原子写入 + `.bak` 备份；损坏时备份原文件并回退默认；
  显示器布局使用稳定显示器标识 + 逻辑坐标，DPI/分辨率变化时钳制到工作区。

## Phase 1: Design & Contracts

完整设计见 [data-model.md](./data-model.md) 与 `contracts/`：

- 数据模型：`Fence`、`FenceAppearance`、`DesktopItem`、`ItemAssignment`、`Layout`、
  `MonitorSnapshot`、`TakeoverSession`、`DesktopEvent` 及不变量、状态转换、JSON schema。
- CLI 契约：[contracts/cli.md](./contracts/cli.md)（`icon-nest` 与 `icon-nest-guard` 的参数、
  退出码、单实例与恢复语义）。
- 平台边界契约：[contracts/desktop-host.md](./contracts/desktop-host.md)
  （`DesktopHost` 方法、线程规则、COM STA、事件通道、接管/恢复与拖出契约）。
- 持久化契约：[contracts/layout-schema.md](./contracts/layout-schema.md)
  （`layout.json` 与 `takeover-session.json` 字段、原子写、备份与迁移规则）。
- 交互契约：[contracts/ui-interactions.md](./contracts/ui-interactions.md)
  （鼠标、键盘、拖拽、焦点与选择规则）。
- 验证指南：[quickstart.md](./quickstart.md)（构建、测试、手动场景与性能检查）。

## Technical Spike Plan (Pre-Implementation Gate)

在开始对应 P1 实现前，必须完成并记录以下 spike 结果；未通过时先调整设计。

| Spike | 验证内容 | 通过标准 |
| --- | --- | --- |
| S1 GPUI 透明窗口 | 无边框、透明背景、PerMonitorV2、100%/150%/200% DPI、输入事件 | 壁纸透出、无任务栏/Alt+Tab 残留、缩放清晰、鼠标坐标正确 |
| S2 桌面层窗口 | `SetParent(WorkerW/Progman)` 与置底 tool window 两种方案；Win+D、虚拟桌面、锁屏、全屏应用 | 位于壁纸之上、普通窗口之下；Win+D 后与桌面一致；不遮挡普通应用 |
| S3 接管与恢复 | 隐藏/恢复 `SysListView32`、桌面右键、`taskkill /F`、Explorer 重启、系统注销/关机、`--restore` | 强制结束后 ≤ 5 秒由 guard 恢复；Explorer 重启后无双份图标；注销/关机时查询阶段放行、结束阶段恢复且不阻止系统结束会话；`--restore` 不启动 UI 即可恢复 |
| S4 Shell 枚举与图标 | 文件、文件夹、快捷方式、回收站、此电脑、网络；48/64/96/256px 图标与覆盖标记；100/1000 项耗时 | 全部项目可枚举；虚拟项目身份正确；1000 项枚举不阻塞 UI 且 ≤ 10 秒 |
| S5 Shell 操作 | 打开各类项目、重命名、删除到回收站、虚拟项目能力判断 | 操作由 Shell 完成；回收站可恢复；虚拟项目不支持的操作被禁用 |
| S6 拖放 | Explorer → 应用、应用 → Explorer、分区间拖拽、快速拖拽 | 拖入/拖出正确完成；无死锁；拖出后文件位置符合 Shell 语义 |
| S7 系统集成 | `tray-icon` 独立线程、命名互斥体单实例、HKCU 开机启动 | 托盘菜单可用；重复启动唤醒已有实例；开机启动不弹主窗口 |

## Post-Design Constitution Check

Phase 1 设计完成后重新核对：领域模型与平台边界满足原则 V；接管、watchdog 与 `--restore`
满足原则 II；Shell 操作与虚拟项目能力判断满足原则 IV；原子写、备份与显示器回退满足
原则 VI；所有数据位于用户目录且不请求管理员权限，满足原则 III；不移动用户文件满足原则 I。
**Re-check result: PASS。**

## Complexity Tracking

无宪法违规，无需例外。五成员拆分分别对应领域可测试性（原则 V）、Windows 隔离（原则 III/V）
和独立恢复路径（原则 II），不作为额外复杂度豁免。

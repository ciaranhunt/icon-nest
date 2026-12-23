# Icon Nest

[![Windows CI](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml/badge.svg)](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml)

Icon Nest 是一个面向 Windows 10/11 的桌面图标整理工具，目标体验对标 Fences 5。应用通过透明的 GPUI 桌面画布接管桌面项目，让用户用可移动、可缩放、可折叠、可锁定的分区整理图标，同时保留 Windows Shell 的原生打开、重命名、回收站和拖放语义。

项目使用 Rust 2024 edition 和 GPUI 0.3.0，按照 SDD（Spec-Driven Development）流程先定义规格、契约和数据模型，再实现代码。

## 当前能力

- 每个显示器工作区一个透明桌面画布，自由桌面图标和分区图标由同一套逻辑坐标与命中测试驱动。
- 创建、重命名、移动、缩放、折叠、锁定、置前和删除分区；支持网格、相邻边缘和工作区吸附。
- 背景色、透明度和圆角外观设置，支持实时预览、确认提交和取消恢复。
- 图标单选、Ctrl 多选、矩形框选、Ctrl+A、方向键导航、Enter 打开、F2 重命名、Delete 移入回收站。
- 图标在分区间、自由桌面与分区之间拖动，显示目标高亮和插入位置；支持与 Windows Explorer 之间的拖入和 OLE 拖出。
- Windows Shell PIDL 枚举、文件系统与虚拟项目能力位、高 DPI 图标提取及异步缓存，提取失败使用占位图标。
- 单实例互斥体与隐藏 IPC 窗口；正常启动唤醒已有实例，`--autostart` 重复启动静默退出，`--restore` 请求运行中实例恢复并在超时后回退到无界面恢复。
- 托盘菜单、桌面右键菜单中切换“随 Windows 启动”、接管会话标记、`icon-nest-guard` 恢复守护进程、Explorer 重启后重新接管、系统注销/关机时的会话子类恢复。
- 布局以 schema v1 持久化到用户配置目录，采用临时文件、同步写入、备份及损坏回退。

## 架构

工作区包含 5 个 crate：

| Crate | 职责 |
| --- | --- |
| `icon-nest-domain` | 纯 Rust 领域模型、几何与布局引擎、命令/事件 reducer、布局与会话原子持久化；不依赖 Windows 或 GPUI。 |
| `icon-nest-platform` | `DesktopHost` 平台边界、跨平台 `MockDesktopHost`，以及 Windows 下的 Win32/COM/Shell、图标、拖放、托盘、单实例、开机启动和接管恢复实现。 |
| `icon-nest-ui` | GPUI 桌面窗口壳与 `overlay` 渲染/交互层、`UiBridge`、纯 Rust 视图模型、菜单、主题和中文文案；非 Windows 主机也保留可测试的 UI 模型。 |
| `icon-nest-app` | `icon-nest.exe` 入口、CLI 解析、单实例和 IPC、无界面 `--restore`、布局加载与 GPUI 启动。 |
| `icon-nest-guard` | 不链接 GPUI 的 `icon-nest-guard.exe`，负责 watchdog 和崩溃后的原生桌面恢复。 |

## 环境要求

运行与完整构建：

- Windows 10 22H2 或 Windows 11 x64。
- Rust stable（workspace 声明的最低版本为 1.92；GPUI 跟随较新的 stable）。
- Visual Studio 2022 Build Tools，安装 MSVC v143 与 Windows 10/11 SDK。
- 普通用户权限运行；应用不会主动请求 UAC 提权。

在 Linux 或 macOS 上可以运行领域层、平台 mock 和 UI 视图模型测试，也可以安装 `x86_64-pc-windows-gnu` 目标与 MinGW 工具链进行 Windows 交叉 `check`/`build`。

## 构建与运行

在 Windows 上：

```powershell
cargo build --workspace
cargo run -p icon-nest-app

# 不初始化 GPUI，直接恢复原生桌面图标
cargo run -p icon-nest-app -- --restore
cargo run -p icon-nest-guard -- --restore

# CLI 信息
cargo run -p icon-nest-app -- --version
cargo run -p icon-nest-app -- --help

# 发布构建
cargo build --release -p icon-nest-app -p icon-nest-guard
```

发布产物位于 `target\release\icon-nest.exe` 和 `target\release\icon-nest-guard.exe`。布局文件位于 `%APPDATA%\IconNest\layout.json`，接管会话位于 `%LOCALAPPDATA%\IconNest\takeover-session.json`。

## 发布流程

推送与 workspace 版本匹配的标签（例如 `v0.1.0`）会触发 Windows 发布流程：`windows-2022` runner 完成格式检查、Clippy、测试和 MSVC Release 构建，生成包含 `icon-nest.exe` 与 `icon-nest-guard.exe` 的 `icon-nest-<version>-windows-x64.zip`，然后把压缩包发布到 GitHub Releases。

标签版本必须与 `Cargo.toml` 中的 `workspace.package.version` 一致，否则工作流会在构建前失败。重复运行同一标签的发布工作流会覆盖同名 Release 资产。

## 开发验证

```bash
cargo fmt --all --check
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo check --workspace --all-targets --offline

# 已安装 x86_64-pc-windows-gnu 目标时
cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu --offline -- -D warnings
cargo build --workspace --target x86_64-pc-windows-gnu --offline
```

实际执行结果、测试数量和仍需 Windows 实机确认的项目见 [验证记录](specs/001-desktop-icon-fences/verification.md)。当前实现已经能在 Linux 上完成自动测试，并能交叉构建 Windows PE 可执行文件；透明桌面层、原生图标接管、托盘、OLE 拖放、多显示器 DPI、真机恢复和性能指标仍需在 Windows 验证机上验收。

## SDD 文档索引

- [项目宪法](.specify/memory/constitution.md)
- [功能规格](specs/001-desktop-icon-fences/spec.md)
- [实现计划](specs/001-desktop-icon-fences/plan.md)
- [技术调研](specs/001-desktop-icon-fences/research.md)
- [数据模型](specs/001-desktop-icon-fences/data-model.md)
- [CLI 契约](specs/001-desktop-icon-fences/contracts/cli.md)
- [桌面主机契约](specs/001-desktop-icon-fences/contracts/desktop-host.md)
- [布局 Schema 契约](specs/001-desktop-icon-fences/contracts/layout-schema.md)
- [UI 交互契约](specs/001-desktop-icon-fences/contracts/ui-interactions.md)
- [任务清单](specs/001-desktop-icon-fences/tasks.md)
- [快速验收指南](specs/001-desktop-icon-fences/quickstart.md)
- [验证记录](specs/001-desktop-icon-fences/verification.md)

## 许可证

MIT

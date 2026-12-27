# Icon Nest

[![Windows CI](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml/badge.svg)](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml)

Icon Nest 是一个面向 Windows 10/11 的桌面图标整理工具，目标体验对标 Fences 5。应用通过透明的 GPUI 桌面画布接管桌面项目，让用户用可移动、可缩放、可折叠、可锁定的分区整理图标，同时保留 Windows Shell 的原生打开、重命名、回收站和拖放语义。

项目使用 Rust 2024 edition 和 GPUI 0.3.0，按照 SDD（Spec-Driven Development）流程先定义规格、契约和数据模型，再实现代码。

## 当前能力

- 每个显示器工作区一个透明桌面画布，自由桌面图标和分区图标由同一套逻辑坐标与命中测试驱动。
- 创建、重命名、移动、缩放、折叠、锁定、置前和删除分区；支持网格、相邻边缘和工作区吸附。
- [分区玻璃材质与预览](docs/glass.md) 支持本地静态壁纸折射，无法取样时保留透色高光。可实时预览、确认或取消背景色、透明度和圆角设置。
- 图标单选、Ctrl 多选、矩形框选、Ctrl+A、方向键导航、Enter 打开、F2 重命名、Delete 移入回收站。
- 图标在分区间、自由桌面与分区之间拖动，显示目标高亮和插入位置；支持与 Windows Explorer 之间的拖入和 OLE 拖出。
- Windows Shell PIDL 枚举、文件系统与虚拟项目能力位、高 DPI 图标提取及异步缓存，提取失败使用占位图标。
- 单实例互斥体与隐藏 IPC 窗口；正常启动唤醒已有实例，`--autostart` 重复启动静默退出，`--restore` 请求运行中实例恢复并在超时后回退到无界面恢复。
- 托盘菜单、桌面右键菜单的“Icon Nest…”中切换“随 Windows 启动”、接管会话标记、`icon-nest-guard` 恢复守护进程、Explorer 重启后重新接管、系统注销/关机时的会话子类恢复。
- 布局以 schema v1 持久化到用户配置目录，采用临时文件、同步写入、备份及损坏回退。

## 全局灵动岛

右键桌面空白处，选择“Icon Nest…” → “启用灵动岛”。默认关闭，已保存的开关继续生效。启用后，每块工作区足够大的屏幕顶部都有一枚独立胶囊，可覆盖普通最大化窗口。点击标题展开或收起。它会占用胶囊所在位置的鼠标输入，周围区域留给下层应用。

- 查看分区和自由项目数量，点击“清屏”临时隐藏所有桌面图标，再点“恢复”。“整理”和“撤销”沿用桌面分类。编辑、菜单和拖动期间桌面操作暂停。
- “计时 5 分”启动所有屏幕共享的倒计时。到时展开提示，点击“结束计时”取消或确认。关闭功能或退出会结束本次计时。
- 启用时在本机读取 Windows 当前媒体会话。播放时显示标题，展开可查看艺人、上下曲与播放暂停。是否可控取决于播放器提供的能力和系统授权。无可用会话时按钮变灰。计时优先占用紧凑标题。
- 点击“关闭岛”或从原菜单关闭，恢复已隐藏的内容。安全桌面、独占全屏和其他置顶窗口可能遮挡灵动岛。每屏至少需要 360 × 192 逻辑像素的工作区。

## 按用途自动分类

右键桌面空白 → “Icon Nest…” → “按用途自动分类”。规则读取本地快捷方式目标、程序产品名或文件描述、目标路径及名称，支持办公、开发、浏览器、通讯、影音、游戏、工具。不会启动目标、读取文档正文或上传内容。

例如指向 `Code.exe` 的“工作入口”归入开发，指向 `chrome.exe` 的“工作入口”归入浏览器。产品名与程序名冲突、陌生应用、仅有后缀的 `123.pdf` 留在原位。`会议纪要.pdf` 按名称归入办公，`report.pdf` 按名称和格式归入文档。虚拟图标和普通目录保留系统、文件夹类型回退。

锁定分区可保护已有归属。要添加例外，请先退出应用，备份 `%APPDATA%\IconNest\layout.json`，在原有 `settings` 内添加或修改以下字段，保留其他设置。完整路径优先于显示名称，键精确匹配。值可用上述七种用途或“保留原位”。删除对应键可恢复自动判断，下次执行整理时生效。

```json
"purpose_overrides": {
  "工作入口": "办公",
  "C:\\Users\\Public\\Desktop\\共享工具.lnk": "工具",
  "演示专用": "保留原位"
}
```

详见[规格](specs/003-global-island/spec.md)和[验收步骤](specs/003-global-island/quickstart.md)。

## 桌面操作

- 右键桌面和分区中的图标会请求 Windows Shell 的经典菜单，包含系统提供的文件、文件夹和虚拟项目命令，例如回收站的“清空回收站”。按住 Shift 右键可请求扩展命令。实际项目取决于系统、选择集及已安装的 Shell 扩展，可能与 Windows 11 的精简菜单不同。
- 右键桌面空白处可打开系统背景菜单，通过“Icon Nest…”进入新建分区、自动分类和启动设置。右键分区内空白处打开该分区设置。未锁定分区内的图标可以通过菜单移出，移动到其他分区可用拖放。应用不注册系统右键扩展。

- 单击选择图标，直接双击打开。双击桌面空白处隐藏或恢复内容。分区内部空白处不会切换桌面显示。
- 点击分区名称旁的图标（默认 ▦），可选择左对齐或铺满、更换分区图标，右侧齿轮可修改名称、外观、锁定状态或删除分区。
- 拖动顶栏中部移动分区，拖动上、下边缘调整高度。锁定后需要先解锁。折叠分区悬停展开后，调整高度会保持展开。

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

Windows CI 在 `windows-2022` 上执行格式检查、Clippy、测试和 MSVC Release 构建。分支构建提供为期 14 天的 Actions 产物。推送与 workspace 版本匹配的版本标签时，GitHub Releases 会同时提供以下两个文件。

- `icon-nest-<version>-windows-x64-setup.exe` 按当前用户安装到 `%LOCALAPPDATA%\Programs\Icon Nest`，创建开始菜单快捷方式。升级时如检测到运行中的程序，安装器会询问是否退出。完成页可选择启动 Icon Nest。卸载前请从托盘退出，卸载保留已有布局。
- `icon-nest-<version>-windows-x64.zip` 为便携包。请将主程序与守护进程解压到同一目录。

两种方式均包含 `icon-nest.exe` 和 `icon-nest-guard.exe`，共用当前用户的布局。CI 会校验两个程序的哈希和版本，执行安装、重装和卸载，并检查已有布局文件的哈希。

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

## 运行中升级与验收

- 点击安装时，选择 No 保留当前进程且不替换文件。选择 Yes 后，安装器请求主程序按正常退出流程保存布局并恢复桌面，然后等待主程序和安装目录中的 guard 释放文件。若进程无响应或文件仍被占用，安装器停止替换并提示手动退出后重试。安装完成后可取消勾选 “Start Icon Nest” 以保持退出。
- 静默安装默认不关闭进程、不启动程序。仅当部署者明确允许退出时使用 `/VERYSILENT /SUPPRESSMSGBOXES /EXITICONNEST=1`。静默安装遇到未获同意或未释放的占用会返回退出码 7。
- Windows CI 在独立用户环境中用测试主进程运行实际的单实例互斥锁和 IPC 服务，启动安装包自带的 guard，验证未授权关闭、仅 guard 文件被占用、授权退出和升级后程序哈希。测试主进程不启动 GPUI，不接管桌面。CI 只枚举虚拟项目的菜单，不执行清空或删除。
- 真机验收时，先在分区中移动图标、改变尺寸并保留设置。分别测试拒绝、同意退出和完成页的启动选项，核对重启后的布局和桌面恢复。检查回收站、此电脑、文件、文件夹、多选及桌面空白菜单，测试子菜单、Esc 取消、双击和跨分区拖放。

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

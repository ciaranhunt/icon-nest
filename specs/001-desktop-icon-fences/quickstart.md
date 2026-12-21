# Quickstart: Icon Nest 首版构建与验证

**Feature**: `001-desktop-icon-fences` | **Date**: 2026-12-21

本指南用于实现阶段验证首版功能。它描述如何构建、运行和逐项验收，不包含实现代码。
当前仓库位于 Linux/NAS 主机，无法编译 GPUI Windows UI；完整构建与桌面交互验证必须在
Windows 10 22H2 或 Windows 11 x64 机器上完成。纯领域 crate 可在任意安装 Rust 的主机上测试。

## 1. 前置条件

### Windows 验证机

- Windows 10 22H2 或 Windows 11 x64。
- Rust stable（`rustup update stable`；`tray-icon 0.28.0` 要求 Rust 1.92+，GPUI 跟随最新 stable）。
- Visual Studio 2022 Build Tools，安装 MSVC v143 与 Windows 10/11 SDK。
- Git；建议安装 `cargo-nextest`（可选）。
- 标准用户账号；验证时不要以管理员身份运行终端。

### 任意主机（领域测试）

- Rust stable（edition 2024）。
- 不需要 Windows SDK 或 GPUI 依赖，执行 `cargo test -p icon-nest-domain`。

## 2. 构建与运行

在 Windows 验证机的仓库根目录执行：

```powershell
cargo build --workspace
cargo run -p icon-nest-app
```

主程序与恢复入口：

```powershell
# 启动主程序（单实例；已有实例时唤醒已有窗口）
cargo run -p icon-nest-app --

# 恢复原生桌面图标（不启动 GPUI）
cargo run -p icon-nest-app -- --restore
cargo run -p icon-nest-guard -- --restore

# 查看版本/帮助
cargo run -p icon-nest-app -- --version
cargo run -p icon-nest-guard -- --help
```

发布构建：

```powershell
cargo build --release -p icon-nest-app -p icon-nest-guard
```

产物位于 `target\release\icon-nest.exe` 与 `target\release\icon-nest-guard.exe`。

## 3. 自动化测试

```powershell
# 任意主机：领域层单元测试
cargo test -p icon-nest-domain

# Windows：平台契约测试与 GPUI 视图模型测试
cargo test -p icon-nest-platform
cargo test --workspace

# 可选的 Windows Shell 非破坏性集成测试（只枚举/提取图标，不修改文件）
$env:ICON_NEST_RUN_SHELL_TESTS = "1"
cargo test -p icon-nest-platform -- --ignored
```

自动化测试不得在真实桌面上执行重命名、删除、拖出等破坏性操作；这些操作通过第 4 节手动验证。

## 4. 手动验收场景

准备一台测试机，桌面上放置：至少 10 个文件、2 个文件夹、2 个快捷方式，
并确认回收站、此电脑可见。按顺序执行：

### 4.1 创建分区与整理（User Story 1）

1. 启动应用，确认原生桌面图标被接管，画布显示全部桌面项目。
2. 在分区外空白桌面无修饰键拖拽创建分区；按 `Esc` 保留默认名，再重命名为“工作”。
3. 拖入 5 个图标，拖出 1 个到自由桌面，再拖入另一个分区；确认真实文件仍在原目录。
4. 拖动标题栏和边缘，验证吸附与工作区钳制。
5. 删除一个分区，确认其中图标回到自由桌面且文件未被删除。
6. 重启应用，确认分区位置、尺寸、名称、图标归属与顺序全部恢复。

**预期**：真实文件位置不变；重启后布局一致；删除分区不删除文件。

### 4.2 原生图标操作（User Story 2）

1. 双击文件/文件夹/快捷方式，确认通过 Windows 默认程序打开。
2. 选中文件按 `F2` 重命名，确认资源管理器中的真实名称更新；
   输入非法名称或已存在名称，确认报错并恢复原名。
3. 选中一个文件按 `Delete`，确认进入回收站并可从回收站还原；
   选中回收站/此电脑，确认重命名/删除菜单禁用。
4. 从资源管理器拖一个文件到分区，确认文件复制到桌面并归入分区；
   从分区把文件拖到资源管理器窗口，确认拖放完成且应用刷新。
5. 在应用运行时，用资源管理器在桌面创建/重命名/删除文件，确认 1 秒内刷新。
6. 在分区内容区空白处拖拽框选图标；在自由桌面按住 `Ctrl` 拖拽框选图标，确认不会创建新分区。

**预期**：Shell 行为与原生桌面一致；虚拟项目不支持的操作被禁用；不阻塞 UI。

### 4.3 接管与恢复（User Story 3）

1. 正常退出应用，确认原生桌面图标立即恢复。
2. 启动应用，用任务管理器强制结束 `icon-nest.exe`，确认 `icon-nest-guard.exe`
   在 5 秒内恢复原生桌面图标（或记录失败原因）。
3. 再次启动应用，在任务管理器中结束 `explorer.exe` 并重新启动，确认应用重新接管、
   无重复图标、无永久空白。
4. 在接管状态按 `Win+D`、切换虚拟桌面、锁屏再解锁，确认画布与桌面可见性一致，
   普通应用窗口不被遮挡。
5. 在 Windows 设置中关闭“显示桌面图标”，启动应用，确认不显示图标层；
   恢复后再次检查该设置未被修改。
6. 运行 `icon-nest --restore` 与 `icon-nest-guard --restore`，确认无需启动 GPUI 即可恢复。
7. 在接管状态注销或使用测试工具依次发送 `WM_QUERYENDSESSION` 与 `WM_ENDSESSION`（`wParam` 非零），
   确认查询阶段返回 `TRUE`、结束阶段恢复原生图标且不阻止注销/关机。

**预期**：任何退出/崩溃/注销/关机路径都不留下永久空白桌面；用户“显示桌面图标”设置不被篡改。

### 4.4 持久化与多显示器（User Story 4）

1. 在两个显示器上各创建一个分区，重启应用，确认位置恢复。
2. 断开第二台显示器，确认其分区移动到主显示器可见工作区；重新连接后恢复原位置。
3. 依次切换 100%/125%/150%/200% DPI，确认图标清晰、点击区域正确、分区不越界。
4. 备份 `layout.json` 后写入非法 JSON，启动应用，确认原文件被备份、
   应用从 `.bak` 或默认布局恢复并提示用户。
5. 在保存过程中强制结束进程，重启后确认 `layout.json` 仍可读取或回退到 `.bak`。

**预期**：布局不丢失、不半写坏；分区始终位于可见工作区。

### 4.5 折叠、锁定与外观（User Story 5）

1. 折叠/展开分区并重启，确认状态保持。
2. 锁定分区，尝试移动、缩放、删除、拖入图标，确认被阻止并给出提示；
   确认仍可打开图标和折叠/展开。
3. 修改背景颜色、透明度、圆角，重启确认外观保持。
4. 查看空分区，确认显示空状态提示且可正常操作。

**预期**：锁定状态稳定；外观与折叠状态持久化。

## 5. 性能检查

在参考 Windows 11 机器上记录：

- 100 个桌面项目：启动到可交互 ≤ 3 秒。
- 1000 个桌面项目：启动 ≤ 10 秒；滚动、选择、拖拽无超过 200ms 的 UI 卡顿。
- 外部创建/重命名/删除桌面文件：界面 ≤ 1 秒刷新。
- 强制结束主进程：≤ 5 秒恢复原生桌面图标。

记录结果到实现阶段的验证笔记；未达标时先分析枚举、图标提取和渲染路径。

## 6. 故障排查

| 现象 | 处理 |
| --- | --- |
| 桌面图标消失且应用无法启动 | 运行 `icon-nest-guard.exe --restore` 或 `icon-nest.exe --restore` |
| 恢复后桌面图标仍不可见 | 检查 Windows“显示桌面图标”设置；查看 `%LOCALAPPDATA%\IconNest\logs\` |
| 拖放无反应 | 确认未以管理员身份运行；检查 Explorer 是否响应；查看日志中的 HRESULT |
| 配置损坏提示 | 查看 `%APPDATA%\IconNest\layout.corrupt.*.json` 与 `layout.json.bak` |
| 多显示器错位 | 检查 `layout.json` 中 `monitors` 快照与 `monitor_key`，必要时删除布局备份后重启 |

## 7. 完成定义

- 第 4 节所有场景通过，并记录测试机 Windows 版本、DPI 与显示器配置。
- 领域层、平台契约测试通过；Windows Shell 非破坏性集成测试通过。
- 性能指标达到第 5 节要求。
- 代码审查确认符合 `.specify/memory/constitution.md` 的六条原则。

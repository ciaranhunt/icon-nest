# Verification: Icon Nest 首版实现

**Feature**: `001-desktop-icon-fences`

**验证日期**: 2026-12-22

**当前阶段**: 自动测试与 Windows 交叉构建通过，Windows 实机桌面验收待执行。

## 1. 验证环境

| 项目 | 值 |
| --- | --- |
| 宿主系统 | Linux 6.18.18 x86_64 |
| Rust | `rustc 1.100.1 (20ddd0171 2026-11-25)` |
| Cargo | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| 已安装目标 | `x86_64-unknown-linux-gnu`、`x86_64-pc-windows-gnu` |
| Windows 交叉链接器 | `x86_64-w64-mingw32-gcc` |
| Windows 验证机 | 尚未提供，所有真实桌面、Shell、托盘、DPI 和恢复行为均未在 Windows 上执行 |

## 2. 已执行的自动验证

以下命令均在仓库根目录实际执行并通过：

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all --check` | 通过 |
| 工作区测试 | `cargo test --workspace --offline` | 通过，共 44 项测试，0 失败 |
| Linux Clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 通过，0 警告 |
| Linux 全目标检查 | `cargo check --workspace --all-targets --offline` | 通过 |
| Windows Clippy | `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu --offline -- -D warnings` | 通过，0 警告 |
| Windows 全目标检查 | `cargo check --workspace --all-targets --target x86_64-pc-windows-gnu --offline` | 通过 |
| Windows 交叉构建 | `cargo build --workspace --target x86_64-pc-windows-gnu --offline` | 通过，生成 `icon-nest.exe` 与 `icon-nest-guard.exe` |
| CLI 冒烟 | `cargo run -q -p icon-nest-app -- --version`、`cargo run -q -p icon-nest-app -- --help` | 通过，输出版本和中文用法 |

### 2.1 测试分布

| 测试目标 | 数量 | 覆盖内容 |
| --- | ---: | --- |
| `icon-nest-domain` layout | 8 | 几何吸附/钳制、负坐标、分区增删改、折叠/锁定、多显示器、reducer 与归属迁移 |
| `icon-nest-domain` persistence | 7 | 原子保存与备份、损坏回退、较新 schema 只读保护、未知字段、会话往返 |
| `icon-nest-app` CLI | 3 | 参数矩阵/退出契约、无界面恢复跳过已恢复会话、读取错误传播 |
| `icon-nest-platform` mock contract | 6 | 事件订阅、Shell 能力门控、图标占位、托盘菜单、接管/恢复幂等性 |
| `icon-nest-guard` restore contract | 7 | CLI 校验、会话缺失/已恢复、状态顺序、隐藏偏好保护、重试与失败持久化 |
| `icon-nest-ui` interaction | 13 | 框选与创建阈值、Ctrl 选择、桥接命令与错误、布局/滚动/标签、接管可见性与菜单 |
| **合计** | **44** | 全部通过 |

### 2.2 交叉构建产物检查

- `target/x86_64-pc-windows-gnu/debug/icon-nest.exe`：`PE32+ executable (console) x86-64, for MS Windows`。
- `target/x86_64-pc-windows-gnu/debug/icon-nest-guard.exe`：`PE32+ executable (console) x86-64, for MS Windows`。
- `icon-nest.exe` 的导入表包含 `d3d11.dll`、`dcomp.dll`、`dwrite.dll`、`dxgi.dll`，符合 GPUI Windows 渲染路径。
- `icon-nest-guard.exe` 的导入表不包含上述图形 DLL，确认 guard 未链接 GPUI。

## 3. Windows 实机验收（待执行）

以下项目必须在 Windows 10 22H2 或 Windows 11 x64 验证机上以普通用户权限执行。当前不能将其标记为通过，也不据此修改 `tasks.md` 中的手动验收任务。

### 3.1 桌面层与接管

- [ ] 透明画布显示在壁纸之上、普通应用窗口之下，不拦截其他应用的正常点击。
- [ ] `SysListView32` 接管、隐藏与恢复正确；用户原本关闭“显示桌面图标”时，接管与恢复均保持关闭。
- [ ] Win+D、虚拟桌面切换、锁屏/解锁时，画布与桌面可见性一致，普通窗口不被遮挡。
- [ ] Explorer 重启后重新查找桌面层并恢复接管，无双份图标或永久空白。
- [ ] 多显示器断开、重连、分辨率与 100%/125%/150%/200% DPI 下，窗口定位、命中测试和图标清晰度正确。

### 3.2 交互与 Shell 操作

- [ ] 创建、移动、缩放、吸附、折叠、锁定、置前、外观预览/确认/取消和删除分区。
- [ ] 单选、Ctrl 多选、框选、Ctrl+A、方向键、Enter 打开、F2 重命名、Delete 回收站恢复。
- [ ] 回收站、此电脑、网络等虚拟项目只能执行原生支持的操作，禁用项显示原因。
- [ ] 分区间、自由桌面与分区之间拖动及插入位置预览；外部 Explorer 拖入复制与拖出 Copy/Move/Cancel。
- [ ] 外部程序创建、重命名、删除桌面文件后 1 秒内刷新；重命名后分区归属与顺序迁移正确。
- [ ] 托盘图标与全部 6 项菜单动作可用，重复启动、`--autostart` 和 `--restore` IPC 行为符合 CLI 契约。

### 3.3 恢复、退出与性能

- [ ] 正常退出与托盘退出立即恢复原生图标。
- [ ] `taskkill /F` 后 `icon-nest-guard.exe` 在 5 秒内恢复原生桌面图标。
- [ ] `WM_QUERYENDSESSION` 返回允许、`WM_ENDSESSION` 非零时同步恢复、取消结束时继续接管。
- [ ] `icon-nest --restore` 与 `icon-nest-guard --restore` 不启动 GPUI 即可恢复；已有实例无响应时 5 秒超时回退。
- [ ] 100 个桌面项目启动到可交互 ≤ 3 秒；1000 个项目启动 ≤ 10 秒，选择/滚动/拖拽无明显卡顿。
- [ ] 进度审计与日志路径、管理员权限提示在真实 Windows 环境下复核。

### 3.4 Quickstart 完成定义

- [ ] 按 `quickstart.md` 第 4 节在 Windows 真机完成 US1–US5 全部手动场景并记录版本、DPI 与显示器配置。
- [ ] 按 `quickstart.md` 第 5 节记录性能测量值。
- [ ] 按 `quickstart.md` 第 7 节完成至少 5 名首次使用者的 SC-008 可用性测试。

## 4. 结论

当前代码已形成可构建、可测试的 Rust + GPUI 首版工程：纯 Rust 领域层、跨平台 mock 契约、GPUI 视图与 Windows 平台代码均已完成类型检查，Windows 目标可交叉链接出主程序和 guard 两个 PE 可执行文件。Windows 真机交互、透明窗口层级、Shell/OLE 集成、恢复链路与性能指标仍未验收，不能视为生产发布完成。

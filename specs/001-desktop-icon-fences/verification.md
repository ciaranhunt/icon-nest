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
| 工作区测试 | `cargo test --workspace --locked --offline` | 通过，共 56 项测试，0 失败 |
| Linux Clippy | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | 通过，0 警告 |
| Linux 全目标检查 | `cargo check --workspace --all-targets --locked --offline` | 通过 |
| Windows Clippy | `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu --locked --offline -- -D warnings` | 通过，0 警告 |
| Windows 全目标检查 | `cargo check --workspace --all-targets --target x86_64-pc-windows-gnu --locked --offline` | 通过 |
| Windows 交叉构建 | `cargo build --workspace --target x86_64-pc-windows-gnu --locked --offline` | 通过，生成 `icon-nest.exe` 与 `icon-nest-guard.exe` |
| CLI 冒烟 | `cargo run -q -p icon-nest-app -- --version`、`cargo run -q -p icon-nest-app -- --help` | 通过，输出版本和中文用法 |

### 2.1 测试分布

| 测试目标 | 数量 | 覆盖内容 |
| --- | ---: | --- |
| `icon-nest-domain` layout | 9 | 几何吸附/钳制、负坐标、分区增删改、折叠/锁定、多显示器、reducer 与归属迁移 |
| `icon-nest-domain` persistence | 11 | 原子保存与备份、损坏回退、较新 schema 只读保护、未知字段、会话往返 |
| `icon-nest-app` CLI | 3 | 参数矩阵/退出契约、无界面恢复跳过已恢复会话、读取错误传播 |
| `icon-nest-platform` mock contract | 6 | 事件订阅、Shell 能力门控、图标占位、托盘菜单、接管/恢复幂等性 |
| `icon-nest-guard` restore contract | 8 | CLI 校验、会话缺失/已恢复、状态顺序、隐藏偏好保护、重试与失败持久化 |
| `icon-nest-ui` interaction | 17 | 框选与创建阈值、Ctrl 选择、桥接命令与错误、布局/滚动/标签、接管可见性与菜单 |
| icon-nest-platform diagnostics | 1 | 日志保留 HRESULT，不包含文件名，取消不计为失败 |
| UI rename | 1 | 拼音组合输入替换、emoji 的 UTF-16 边界 |
| **合计** | **56** | 全部通过 |

### 2.2 交叉构建产物检查

- `target/x86_64-pc-windows-gnu/debug/icon-nest.exe`：`PE32+ executable (console) x86-64, for MS Windows`。
- `target/x86_64-pc-windows-gnu/debug/icon-nest-guard.exe`：`PE32+ executable (console) x86-64, for MS Windows`。
- `icon-nest.exe` 的导入表包含 `d3d11.dll`、`dcomp.dll`、`dwrite.dll`、`dxgi.dll`，符合 GPUI Windows 渲染路径。
- `icon-nest-guard.exe` 的导入表不包含上述图形 DLL，确认 guard 未链接 GPUI。

### 2.3 代码审查与回归范围（US1–US5）

本轮对照项目宪章六项原则审查，新增 12 项宿主测试。Windows 专有代码仅完成交叉编译、链接和静态检查，以下代码路径仍须按第 3 节实测。

| 原则 | 已修复的问题与验证方式 |
| --- | --- |
| I 真实桌面 | 分区内重排和跨分区多选移动统一压缩顺序；混入锁定来源时整批撤销。用保存、重载及混合选择测试验证归属。外部拖入先检查锁定与只读状态。 |
| II 可恢复 | 主程序与 guard 用同一文件锁串行处理会话；恢复前检查会话 ID、主程序和守护进程 PID。停止按旧 PID 强杀进程。测试覆盖旧 guard、临时文件、恢复重试和隐藏偏好。 |
| III 最小权限 | 启动时检测提升权限，提示拖放限制；诊断日志仅记录时间、错误分类和可用的 HRESULT。测试确认敏感文件名不会落盘。 |
| IV 原生 Shell | 枚举 Shell 桌面根目录；按每项操作回调的路径确认复制和重命名结果，删除请求回收并保留系统警告。回调用于排除同名文件与无关的并发创建。 |
| V 平台边界 | 使用两组各 4 个 STA 工作线程分别处理 Shell 操作、缩略图，队列有界。枚举 5 秒、图标 2 秒、打开/重命名/删除 10 秒、导入 60 秒。OLE 拖出在窗口线程释放 GPUI 实体借用后执行。新增输入法、取消拖动、画布可见性测试。 |
| VI 持久化 | 主文件不可读或备份来自新版时只读启动；备份经同步、替换后再更新主文件。用读失败、未来版本备份、时间戳一致性和自启动注册失败回滚测试验证。 |

超时只停止等待，不能撤销已交给 Windows 的文件操作。超时后先确认资源管理器中的实际结果；已过期且尚未执行的队列任务会跳过。若第三方扩展长期阻塞全部工作线程，后续同类请求仍可能超时。

## 2.4 GitHub Actions Windows 构建

仓库已加入 `.github/workflows/windows.yml`。每次推送、针对 main 的 Pull Request 或手动触发都会在 `windows-2022` 上执行格式检查、Clippy、完整 workspace 测试和 MSVC release 构建。工作流会从 Windows SDK 定位 GPUI 所需的 `fxc.exe`，分别运行 `icon-nest.exe --version` 与 `icon-nest-guard.exe --version`，然后上传包含两个可执行文件及压缩包的 Windows x64 测试包，保留 14 天。

推送 `v*` 标签时，工作流会先校验标签与 `Cargo.toml` 中的 `workspace.package.version` 一致，再在 Windows 构建成功后生成 `icon-nest-<version>-windows-x64.zip`，并由独立发布作业创建或更新 GitHub Release。已有 Release 会覆盖同名资产，便于重跑失败任务。

该工作流验证构建、CLI 启动、自动化测试和发布资产生成，不代替透明桌面层、Shell、OLE 拖放、恢复和 DPI 的 Windows 实机验收。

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
- [ ] 在副屏用 F2 输入中文和 emoji，确认候选框、光标和最终名称；在偏离左上角的外观面板点击色块，确认命中正确。拖动按 Esc 后移动鼠标不再拖动，其他屏幕无重复预览。
- [ ] 将文件拖入只读或锁定分区，确认没有复制。向可写分区拖入同名文件，同时从另一程序新建桌面文件，确认只有实际复制成功的项目入组；重命名时验证同显示名、不同扩展名的项目互不影响。
- [ ] 用可丢弃的临时文件验证删除取消、回收站还原和不可回收警告；人为延迟 Shell 操作，确认仍可操作界面，超时及随后桌面刷新符合预期。

### 3.3 恢复、退出与性能

- [ ] 正常退出与托盘退出立即恢复原生图标。
- [ ] `taskkill /F` 后 `icon-nest-guard.exe` 在 5 秒内恢复原生桌面图标。
- [ ] `WM_QUERYENDSESSION` 返回允许、`WM_ENDSESSION` 非零时同步恢复、取消结束时继续接管。
- [ ] `icon-nest --restore` 与 `icon-nest-guard --restore` 不启动 GPUI 即可恢复；已有实例无响应时 5 秒超时回退。
- [ ] 100 个桌面项目启动到可交互 ≤ 3 秒；1000 个项目启动 ≤ 10 秒，选择/滚动/拖拽无明显卡顿。
- [ ] 快速反复切换显示/隐藏与重启，确认旧 guard 退出，新会话不被旧进程恢复。模拟 guard 缺失、画布创建失败、无法写入会话文件，确认原生图标仍可用。
- [ ] 复核管理员权限提示和本地日志。制造一次 Shell 失败，确认本地日志能定位错误类别且无用户路径、文件名和文件内容。

### 3.4 Quickstart 完成定义

- [ ] 按 `quickstart.md` 第 4 节在 Windows 真机完成 US1–US5 全部手动场景并记录版本、DPI 与显示器配置。
- [ ] 按 `quickstart.md` 第 5 节记录性能测量值。
- [ ] 按 `quickstart.md` 第 7 节完成至少 5 名首次使用者的 SC-008 可用性测试。

## 4. 结论

当前代码已形成可构建、可测试的 Rust + GPUI 首版工程：纯 Rust 领域层、跨平台 mock 契约、GPUI 视图与 Windows 平台代码均已完成类型检查，Windows 目标可交叉链接出主程序和 guard 两个 PE 可执行文件。Windows 真机交互、透明窗口层级、Shell/OLE 集成、恢复链路与性能指标仍未验收，不能视为生产发布完成。

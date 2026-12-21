# Tasks: Icon Nest 首版桌面图标分区整理

**Input**: Design documents from `/specs/001-desktop-icon-fences/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`, `.specify/memory/constitution.md`

**Tests**: 本任务清单包含领域单元测试、平台契约测试、门控 Windows Shell 集成测试和 quickstart 手动验收。真实桌面上的重命名、删除到回收站、拖出到 Explorer 等破坏性操作只在手动验收中执行，不在自动化测试中直接操作用户桌面。

**Organization**: 任务按 `spec.md` 的 5 个 P1 用户故事组织。每个用户故事都有独立目标、独立测试标准和可交付检查点。

## Format: `[ID] [P?] [Story] Description`

- **[P]**: 仅表示可与其他任务并行执行（不同文件、无未完成依赖）。
- **[Story]**: 仅用于用户故事阶段任务，取值为 US1、US2、US3、US4、US5。
- 每个任务都包含精确文件路径；涉及受限数据字段的任务显式引用 `data-model.md` 中对应的实体字段。

## Path Conventions

- Cargo workspace 根目录：`Cargo.toml`、`rust-toolchain.toml`
- 领域层：`crates/icon-nest-domain/src/`、`crates/icon-nest-domain/tests/`
- 平台层：`crates/icon-nest-platform/src/`、`crates/icon-nest-platform/tests/`
- UI 层：`crates/icon-nest-ui/src/`、`crates/icon-nest-ui/tests/`
- 主程序与恢复守护进程：`crates/icon-nest-app/src/`、`crates/icon-nest-guard/src/`、`crates/icon-nest-guard/tests/`
- 独立技术 spike：`spikes/desktop-layer-spike/`（不加入发布 workspace）
- 规格、契约与验证记录：`specs/001-desktop-icon-fences/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: 初始化 Cargo workspace、五个发布 crate 与独立 spike crate。

- [ ] T001 创建五成员 Cargo workspace、精确锁定依赖版本与共享 lint 配置，并写入 edition 2024 工具链约束到 `Cargo.toml` 和 `rust-toolchain.toml`
- [ ] T002 [P] 创建纯 Rust 领域 crate 的清单与模块入口，配置 serde、serde_json、uuid、thiserror、directories 依赖到 `crates/icon-nest-domain/Cargo.toml` 和 `crates/icon-nest-domain/src/lib.rs`
- [ ] T003 [P] 创建平台 crate 的清单与入口，配置 windows 0.62.2、raw-window-handle、tray-icon、async-channel 依赖及非 Windows stub 到 `crates/icon-nest-platform/Cargo.toml` 和 `crates/icon-nest-platform/src/lib.rs`
- [ ] T004 [P] 创建 UI crate 的清单与入口，配置 gpui 0.3.0、gpui_platform 0.3.0 精确依赖到 `crates/icon-nest-ui/Cargo.toml` 和 `crates/icon-nest-ui/src/lib.rs`
- [ ] T005 [P] 创建主程序 crate 的清单与入口，配置 `icon-nest` 二进制到 `crates/icon-nest-app/Cargo.toml` 和 `crates/icon-nest-app/src/main.rs`
- [ ] T006 [P] 创建恢复守护进程 crate 的清单与入口，配置不链接 GPUI 的 `icon-nest-guard` 二进制到 `crates/icon-nest-guard/Cargo.toml` 和 `crates/icon-nest-guard/src/main.rs`
- [ ] T007 [P] 创建独立技术 spike crate，加入 S1-S7 所需依赖并排除在发布 workspace 之外，写入 `spikes/desktop-layer-spike/Cargo.toml` 和 `spikes/desktop-layer-spike/src/main.rs`

**Checkpoint**: workspace 与所有 crate 骨架就绪，可以开始基础领域和平台层实现。

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: 完成所有用户故事共享的领域模型、几何与布局引擎、持久化、平台边界、技术 spike、桌面层/接管/Shell 基础能力，以及 UI 文案、主题和桥接层。

**⚠️ CRITICAL**: 在本阶段完成前，不得开始任何用户故事实现。Spike S1-S4 与 S7 必须先通过并记录结论，再实现依赖它们的平台代码。

### Domain Foundation

- [ ] T008 [P] 在 `crates/icon-nest-domain/src/geometry.rs` 实现 `LogicalPx`、`LogicalPoint`、`LogicalSize`、`PixelRect`、有限数校验、8 逻辑像素网格吸附、相邻边缘/工作区吸附、工作区钳制、矩形相交和图标网格布局辅助函数
- [ ] T009 在 `crates/icon-nest-domain/src/model.rs` 定义并校验 `Fence`、`FenceAppearance`、`DesktopItem`、`ItemCapabilities`、`ItemType`，覆盖 `data-model.md Fence.id`、`data-model.md Fence.name`、`data-model.md Fence.monitor_key`、`data-model.md Fence.origin`、`data-model.md Fence.size`、`data-model.md Fence.collapsed`、`data-model.md Fence.locked`、`data-model.md Fence.z_order`、`data-model.md Fence.appearance`、`data-model.md FenceAppearance.background_rgb`、`data-model.md FenceAppearance.opacity`、`data-model.md FenceAppearance.corner_radius`、`data-model.md DesktopItem.id`、`data-model.md DesktopItem.display_name`、`data-model.md DesktopItem.parsing_name`、`data-model.md DesktopItem.item_type`、`data-model.md DesktopItem.capabilities`、`data-model.md DesktopItem.icon_key`、`data-model.md ItemCapabilities.can_open`、`data-model.md ItemCapabilities.can_rename`、`data-model.md ItemCapabilities.can_delete`、`data-model.md ItemCapabilities.can_drag_out`、`data-model.md ItemCapabilities.can_accept_drop` 的字段类型、默认值与校验约束
- [ ] T010 在 `crates/icon-nest-domain/src/model.rs` 定义并校验 `ItemAssignment`、`MonitorSnapshot`、`AppSettings`、`Layout`，覆盖 `data-model.md ItemAssignment.item_id`、`data-model.md ItemAssignment.fence_id`、`data-model.md ItemAssignment.monitor_key`、`data-model.md ItemAssignment.order`、`data-model.md ItemAssignment.free_position`、`data-model.md MonitorSnapshot.key`、`data-model.md MonitorSnapshot.device_name`、`data-model.md MonitorSnapshot.bounds`、`data-model.md MonitorSnapshot.work_area`、`data-model.md MonitorSnapshot.scale_factor`、`data-model.md MonitorSnapshot.is_primary`、`data-model.md AppSettings.start_with_windows`、`data-model.md AppSettings.default_appearance`、`data-model.md AppSettings.language`、`data-model.md Layout.schema_version`、`data-model.md Layout.saved_at_unix_ms`、`data-model.md Layout.monitors`、`data-model.md Layout.fences`、`data-model.md Layout.assignments`、`data-model.md Layout.settings`、`data-model.md Layout.next_z_order` 的字段类型、默认值与校验约束
- [ ] T011 在 `crates/icon-nest-domain/src/model.rs` 定义 `TakeoverSession`、`TakeoverStatus` 及 JSON 状态值，覆盖 `data-model.md TakeoverSession.schema_version`、`data-model.md TakeoverSession.session_id`、`data-model.md TakeoverSession.main_pid`、`data-model.md TakeoverSession.guard_pid`、`data-model.md TakeoverSession.native_icons_were_visible`、`data-model.md TakeoverSession.desktop_listview_hwnd`、`data-model.md TakeoverSession.started_at_unix_ms`、`data-model.md TakeoverSession.updated_at_unix_ms`、`data-model.md TakeoverSession.status`
- [ ] T012 在 `crates/icon-nest-domain/src/layout.rs` 实现布局校验与归一化，包括去重、`z_order` 与同组 `order` 重排、孤儿归属降级、工作区钳制、主显示器修复和 `next_z_order` 更新，遵循 `contracts/layout-schema.md`
- [ ] T013 在 `crates/icon-nest-domain/src/events.rs` 定义 `DesktopEvent`、`ItemRename` 及 `ItemsChanged` 的增删改/重命名语义，供平台层与领域层事件转换使用
- [ ] T014 在 `crates/icon-nest-domain/src/commands.rs` 定义 `DomainCommand` 与 `DomainEffect`，覆盖分区创建/重命名/移动/缩放/删除/置前、归属移动/移出、自由位置、打开/重命名/删除和设置变更
- [ ] T015 在 `crates/icon-nest-domain/src/layout_engine.rs` 实现纯领域布局操作：分区创建与边界吸附、移动/缩放/删除、层级置前、图标归属与顺序调整、自由桌面位置写入，以及锁定/折叠状态检查
- [ ] T016 在 `crates/icon-nest-domain/src/state.rs` 实现领域 reducer，将 `DomainCommand` 与 `DesktopEvent` 转为新状态和 `DomainEffect`，并保持分区、归属和层级不变量
- [ ] T017 在 `crates/icon-nest-domain/src/persistence.rs` 实现 `LayoutStore` 与 `TakeoverSessionStore`，遵循 `contracts/layout-schema.md` 的 `%APPDATA%\IconNest\layout.json`、`%LOCALAPPDATA%\IconNest\takeover-session.json`、原子 tmp+sync_all+.bak+rename、损坏备份、残留 `.tmp` 清理、较新 schema 只读保护、损坏备份保留 5 份和会话文件读写
- [ ] T018 [P] 在 `crates/icon-nest-domain/tests/layout_tests.rs` 编写领域测试，覆盖几何/吸附、布局归一化、分区生命周期、归属移动/移出、自由位置、层级置前和孤儿清理
- [ ] T019 [P] 在 `crates/icon-nest-domain/tests/persistence_tests.rs` 编写持久化测试，覆盖原子写入、残留 `.tmp`、损坏回退 `.bak`、较新 schema 只读、备份保留数量和 `takeover-session.json` 往返

### Platform Foundation

- [ ] T020 在 `crates/icon-nest-platform/src/lib.rs` 定义 `DesktopHost` trait、`PlatformError`、`IconBitmap`、`TakeoverHandle`、`RestoreResult`、`DragEffect`、`DragOutResult`、`TrayMenuSpec`、`TrayHandle` 及方法契约，严格映射 `contracts/desktop-host.md`
- [ ] T021 在 `crates/icon-nest-platform/src/mock.rs` 实现 `MockDesktopHost`，提供可注入显示器、桌面项目、能力位、图标、Shell 操作结果、接管状态、拖放结果和托盘事件，供领域/UI 测试使用
- [ ] T022 在 `crates/icon-nest-platform/src/windows/mod.rs` 建立 Windows 模块分发、4-8 个 STA 工作线程池、`CoInitializeEx`/`OleInitialize`、有界超时、取消与过期请求丢弃基础设施，遵循 `contracts/desktop-host.md` 第 2.1 节
- [ ] T023 [P] 在 `crates/icon-nest-platform/src/windows/logging.rs` 实现本地滚动日志初始化与隐私安全格式，写入 `%LOCALAPPDATA%\IconNest\logs\`，保留最近 7 个文件且不记录文件内容或敏感信息
- [ ] T024 [P] 在 `crates/icon-nest-platform/src/windows/monitors.rs` 实现 `EnumDisplayMonitors`/`GetMonitorInfoW`/DPI 查询与稳定 `MonitorKey` 生成（设备名 + EDID/设备路径哈希，失败时退化为设备名 + 分辨率），覆盖 `data-model.md MonitorSnapshot.key`、`data-model.md MonitorSnapshot.device_name`、`data-model.md MonitorSnapshot.bounds`、`data-model.md MonitorSnapshot.work_area`、`data-model.md MonitorSnapshot.scale_factor`、`data-model.md MonitorSnapshot.is_primary`

### Technical Spikes S1-S4 and S7

- [ ] T025 [P] 在 `spikes/desktop-layer-spike/src/s1_transparent.rs` 实现 Spike S1：验证 GPUI 无边框透明窗口、PerMonitorV2、100%/150%/200% DPI、输入坐标和任务栏/Alt+Tab 行为
- [ ] T026 [P] 在 `spikes/desktop-layer-spike/src/s2_desktop_layer.rs` 实现 Spike S2：对比 `WorkerW`/`Progman` 挂接与置底 `WS_EX_TOOLWINDOW` 回退，验证 Win+D、虚拟桌面、锁屏和全屏应用下的层级
- [ ] T027 [P] 在 `spikes/desktop-layer-spike/src/s3_takeover.rs` 实现 Spike S3：验证 `SysListView32` 隐藏/恢复、接管标记、guard 启动、`taskkill /F`、Explorer 重启和独立 `--restore`
- [ ] T028 [P] 在 `spikes/desktop-layer-spike/src/s4_shell_items.rs` 实现 Spike S4：验证桌面 Shell 枚举、文件/文件夹/快捷方式/回收站/此电脑/网络身份、48/64/96/256px 图标、覆盖标记和 100/1000 项耗时
- [ ] T029 [P] 在 `spikes/desktop-layer-spike/src/s7_system_integration.rs` 实现 Spike S7：验证 `tray-icon` 专用线程、命名互斥体单实例和 HKCU 开机启动
- [ ] T030 在 `spikes/desktop-layer-spike/src/main.rs` 接入 S1-S4 与 S7 子命令，并将验证环境、步骤、结果、风险和最终选型记录到 `spikes/desktop-layer-spike/RESULTS.md`

### Platform Windows Foundation

- [ ] T031 在 `crates/icon-nest-platform/src/windows/desktop_window.rs` 实现桌面画布窗口附着：Win32 样式调整、移除 `WS_EX_APPWINDOW`、设置 `WS_EX_TOOLWINDOW`、WorkerW/Progman 挂接或置底回退、`attach_overlay`/`detach_overlay` 和 PerMonitorV2 DPI 处理，遵循 Spike S1/S2 结论与 `contracts/desktop-host.md`
- [ ] T032 在 `crates/icon-nest-platform/src/windows/takeover.rs` 实现接管/恢复核心流程：先写 `preparing`、启动 guard、隐藏 `SysListView32`、写 `active`、正常恢复与异常恢复，覆盖 `data-model.md TakeoverSession.schema_version`、`data-model.md TakeoverSession.session_id`、`data-model.md TakeoverSession.main_pid`、`data-model.md TakeoverSession.guard_pid`、`data-model.md TakeoverSession.native_icons_were_visible`、`data-model.md TakeoverSession.desktop_listview_hwnd`、`data-model.md TakeoverSession.started_at_unix_ms`、`data-model.md TakeoverSession.updated_at_unix_ms`、`data-model.md TakeoverSession.status`，遵循 `contracts/desktop-host.md` 第 3 节
- [ ] T033 在 `crates/icon-nest-platform/src/windows/shell_items.rs` 实现桌面 Shell 命名空间枚举、序列化 PIDL Base64 作为 `ItemId`、显示名/解析名、项目类型、能力位和稳定图标键，覆盖 `data-model.md DesktopItem.id`、`data-model.md DesktopItem.display_name`、`data-model.md DesktopItem.parsing_name`、`data-model.md DesktopItem.item_type`、`data-model.md DesktopItem.capabilities`、`data-model.md DesktopItem.icon_key`、`data-model.md ItemCapabilities.can_open`、`data-model.md ItemCapabilities.can_rename`、`data-model.md ItemCapabilities.can_delete`、`data-model.md ItemCapabilities.can_drag_out`、`data-model.md ItemCapabilities.can_accept_drop`
- [ ] T034 在 `crates/icon-nest-platform/src/windows/shell_icons.rs` 实现高 DPI 图标提取、快捷方式等覆盖标记、BGRA→RGBA 转换、内存 LRU 缓存、异步限流和单图标失败占位，遵循 `contracts/desktop-host.md` 第 5 节
- [ ] T035 在 `crates/icon-nest-platform/src/windows/mod.rs` 组装 Windows `DesktopHost`，接入显示器、枚举、图标、桌面层、接管、事件通道（容量 256）、事件合并去抖和 `PlatformError` 映射，遵循 `contracts/desktop-host.md` 第 2.2 与第 7 节
- [ ] T036 [P] 在 `crates/icon-nest-platform/tests/mock_contract.rs` 编写 `MockDesktopHost` 契约测试，覆盖显示器、枚举、图标、Shell 操作、拖放、接管、托盘和错误映射
- [ ] T037 [P] 在 `crates/icon-nest-platform/tests/windows_shell_smoke.rs` 编写受 `ICON_NEST_RUN_SHELL_TESTS=1` 门控的非破坏性 Windows Shell 测试，只验证枚举、虚拟项目身份和图标提取

### UI Foundation

- [ ] T038 [P] 在 `crates/icon-nest-ui/src/i18n.rs` 建立简体中文强类型文案目录，集中管理操作、错误、提示、菜单和无障碍标签，遵循 `contracts/ui-interactions.md` 第 10 节
- [ ] T039 [P] 在 `crates/icon-nest-ui/src/theme.rs` 实现颜色、圆角、透明度、8 逻辑像素网格、图标单元尺寸、标题栏高度和 DPI 缩放度量，遵循 `contracts/ui-interactions.md` 第 3/4 节
- [ ] T040 在 `crates/icon-nest-ui/src/bridge.rs` 实现 UI 与领域/平台的事件桥接，处理命令派发、效果执行、桌面事件合并、过期图标请求取消和错误/toast 映射，遵循 `contracts/desktop-host.md`

**Checkpoint**: 领域模型与持久化、`DesktopHost` 边界与 mock、S1-S4/S7 spike 结论、Windows 桌面层/接管/枚举/图标基础，以及 UI 文案/主题/桥接全部就绪。用户故事实现可以开始。

---

## Phase 3: User Story 1 - 创建分区并整理桌面图标 (Priority: P1) 🎯 MVP

**Goal**: 用户可以在桌面空白处或托盘创建分区，重命名、移动、缩放、删除和置前分区，并把图标拖入、拖出或在分区之间移动；未归入分区的图标保留在自由桌面，重启后布局恢复且真实文件不移动。

**Independent Test**: 在含文件、文件夹和快捷方式的 Windows 桌面上创建两个分区，拖入/拖出/分区间移动图标，移动、缩放、重命名、删除分区后重启应用，验证分区与归属恢复，并确认真实桌面文件路径未改变。

### Implementation for User Story 1

- [ ] T041 [P] [US1] 在 `crates/icon-nest-platform/src/windows/tray.rs` 实现 `tray-icon` 专用线程、菜单构建（含“新建分区”）、事件回传和 `TrayHandle`，遵循 `contracts/desktop-host.md` 第 6 节与 `contracts/ui-interactions.md` 第 7.4 节
- [ ] T042 [P] [US1] 在 `crates/icon-nest-ui/src/menus.rs` 实现托盘与桌面基础菜单结构及事件派发（新建分区、刷新、显示/隐藏分区、恢复原生桌面、退出；折叠/锁定菜单项仅建立入口，行为由 US5 T119 实现），遵循 `contracts/ui-interactions.md` 第 7 节
- [ ] T043 [US1] 在 `crates/icon-nest-ui/src/app.rs` 实现 GPUI 应用壳与每显示器透明画布窗口，使用 `WindowBackgroundAppearance::Transparent`、raw window handle、`attach_overlay`/`detach_overlay` 和桌面可见性基础同步，遵循 `contracts/desktop-host.md` 与 `contracts/ui-interactions.md` 第 1 节
- [ ] T044 [US1] 在 `crates/icon-nest-ui/src/desktop_view.rs` 实现根桌面画布：渲染自由桌面与分区、处理空白桌面焦点/选择清空和分区层级顺序，遵循 `contracts/ui-interactions.md` 第 1/2 节
- [ ] T045 [P] [US1] 在 `crates/icon-nest-ui/src/icon_view.rs` 实现图标视图：48px 逻辑图标、两行标签截断、完整名称 tooltip、占位图、悬停/选中视觉状态，遵循 `contracts/ui-interactions.md` 第 4/5 节
- [ ] T046 [P] [US1] 在 `crates/icon-nest-ui/src/fence_view.rs` 实现基础分区视图：标题栏、默认名称、内容区纵向滚动与固定标题栏、空状态占位、移动/缩放命中区域和置前焦点样式，遵循 `contracts/ui-interactions.md` 第 3/4 节
- [ ] T047 [US1] 在 `crates/icon-nest-ui/src/desktop_view.rs` 和 `crates/icon-nest-ui/src/fence_view.rs` 实现分区创建流程：分区外空白桌面无修饰键拖拽超过 8 逻辑像素创建分区（`Ctrl+拖拽` 保留给自由桌面框选）、托盘/右键默认尺寸创建、默认名“未命名分区”、内联命名、Enter 提交和 Esc 保留默认名，并覆盖 `data-model.md Fence.id`、`data-model.md Fence.name`、`data-model.md Fence.monitor_key`、`data-model.md Fence.origin`、`data-model.md Fence.size`、`data-model.md Fence.z_order`
- [ ] T048 [US1] 在 `crates/icon-nest-ui/src/fence_view.rs` 和 `crates/icon-nest-ui/src/desktop_view.rs` 实现分区重命名、标题栏移动、边缘/四角缩放、8px 网格与相邻边缘吸附、工作区钳制和删除入口，遵循 `contracts/ui-interactions.md` 第 3 节
- [ ] T049 [US1] 在 `crates/icon-nest-ui/src/desktop_view.rs` 和 `crates/icon-nest-ui/src/fence_view.rs` 实现重叠分区点击置前与层级更新，确保置前只改变 `data-model.md Fence.z_order`，不改变图标归属或数据
- [ ] T050 [US1] 在 `crates/icon-nest-ui/src/icon_view.rs` 和 `crates/icon-nest-ui/src/bridge.rs` 实现图标单选、Ctrl+单击切换、分区内容区空白拖拽或自由桌面 `Ctrl+拖拽` 框选、4 逻辑像素拖拽阈值、拖动预览、目标分区高亮/插入线、禁止光标和 Esc 取消内部拖拽，遵循 `contracts/ui-interactions.md` 第 1/5 节
- [ ] T051 [US1] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-ui/src/desktop_view.rs` 实现内部放置：拖入分区、分区间移动、分区内排序、拖出到自由桌面，原子更新两侧顺序并覆盖 `data-model.md ItemAssignment.item_id`、`data-model.md ItemAssignment.fence_id`、`data-model.md ItemAssignment.monitor_key`、`data-model.md ItemAssignment.order`、`data-model.md ItemAssignment.free_position`
- [ ] T052 [US1] 在 `crates/icon-nest-ui/src/desktop_view.rs` 和 `crates/icon-nest-domain/src/layout_engine.rs` 实现自由桌面图标流式布局与自由位置写入：未分配项目自动排列，拖动后写入 `data-model.md ItemAssignment.free_position`，保持 `data-model.md ItemAssignment.monitor_key` 一致
- [ ] T053 [US1] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-ui/src/fence_view.rs` 实现分区删除语义：非空分区确认提示、删除后其中图标按相对顺序回到自由桌面、仅移除分组且不删除或移动真实桌面文件，并保持 `data-model.md Fence.id` 与 `data-model.md ItemAssignment.fence_id`、`data-model.md ItemAssignment.order` 一致
- [ ] T054 [US1] 在 `crates/icon-nest-ui/src/app.rs` 和 `crates/icon-nest-app/src/main.rs` 接入布局加载与保存：启动时读取 `layout.json`，领域效果触发防抖保存，退出前保存，并覆盖 `data-model.md Layout.schema_version`、`data-model.md Layout.saved_at_unix_ms`、`data-model.md Layout.monitors`、`data-model.md Layout.fences`、`data-model.md Layout.assignments`、`data-model.md Layout.settings`、`data-model.md Layout.next_z_order`，遵循 `contracts/layout-schema.md`
- [ ] T055 [US1] 在 `crates/icon-nest-app/src/main.rs` 实现主程序默认启动与事件循环：初始化日志、加载布局、创建平台与 UI、启动托盘和桌面画布、正常退出时恢复接管前的原生图标状态
- [ ] T056 [P] [US1] 在 `crates/icon-nest-domain/tests/fence_flow_tests.rs` 编写领域测试，覆盖分区创建/重命名/移动/缩放/吸附/删除/置前、内部归属移动、自由桌面位置和重启布局往返
- [ ] T057 [P] [US1] 在 `crates/icon-nest-ui/tests/fence_view_tests.rs` 编写 UI 视图模型测试，覆盖 8px 创建阈值、分区外空白桌面创建与 `Ctrl+拖拽` 框选分流、4px 拖拽阈值、放置目标/插入线、置前和删除确认
- [ ] T058 [US1] 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.1 节执行 US1 手动验收（仅覆盖分区整理、内部拖拽、删除和重启恢复；折叠/锁定/外观由 US5 验收），并将 Windows 版本、DPI、显示器配置、布局恢复结果和真实文件路径未变结果记录到 `specs/001-desktop-icon-fences/verification.md`

**Checkpoint**: User Story 1 可独立演示和验收：分区整理、内部拖拽、自由桌面、重启恢复和真实文件不移动全部成立，构成 MVP。

---

## Phase 4: User Story 2 - 像 Windows 桌面一样操作图标 (Priority: P1)

**Goal**: 分区内图标支持 Windows 原生 Shell 操作：打开、选择、重命名、删除到回收站、与 Explorer 双向拖放，并在外部文件变化后 1 秒内刷新。

**Independent Test**: 使用文件、文件夹、快捷方式、回收站和此电脑，验证打开、F2 重命名、Delete 到回收站、从 Explorer 拖入、拖出到 Explorer、虚拟项目能力禁用和外部变化自动刷新。

### Spikes and Implementation for User Story 2

- [ ] T059 [P] [US2] 在 `spikes/desktop-layer-spike/src/s5_shell_ops.rs` 实现 Spike S5：验证 `ShellExecuteExW` 打开、`IFileOperation` 重命名、`FOF_ALLOWUNDO` 删除到回收站、虚拟项目能力判断、STA 线程与超时
- [ ] T060 [P] [US2] 在 `spikes/desktop-layer-spike/src/s6_drag_drop.rs` 实现 Spike S6：验证 Explorer→应用 `CF_HDROP`、应用→Explorer `IDataObject`/`IDropSource`/`DoDragDrop`、内部拖拽与无死锁退出
- [ ] T061 [US2] 在 `spikes/desktop-layer-spike/src/main.rs` 接入 S5/S6 子命令，并将验证结果、线程模型选型和风险追加到 `spikes/desktop-layer-spike/RESULTS.md`
- [ ] T062 [P] [US2] 在 `crates/icon-nest-platform/src/windows/shell_ops.rs` 实现 Shell 打开、重命名和删除到回收站：`ShellExecuteExW` + PIDL、`IFileOperation`、`FOF_ALLOWUNDO`、能力位检查和可读错误，遵循 `contracts/desktop-host.md` 第 2/4 节
- [ ] T063 [P] [US2] 在 `crates/icon-nest-platform/src/windows/watcher.rs` 实现 `SHChangeNotifyRegister` 与 `notify` 兜底监听、150-250ms 去抖、旧/新 PIDL 重命名事件和有界事件通道，遵循 `contracts/desktop-host.md` 第 2.2 节
- [ ] T064 [P] [US2] 在 `crates/icon-nest-platform/src/windows/drag_out.rs` 实现 OLE 拖出：`IDataObject`（`CF_HDROP` + `Preferred DropEffect`）、`IDropSource`、`DoDragDrop`、仅文件系统项目可拖出、返回效果和目标，遵循 `contracts/desktop-host.md` 第 4.2 节与 Spike S6 结论
- [ ] T065 [US2] 在 `crates/icon-nest-platform/src/windows/shell_ops.rs` 实现 Explorer→应用拖入辅助：同桌面路径只更新归属，非桌面路径经用户确认后通过 `IFileOperation` 复制到桌面目录并在成功后归入目标，取消/失败不改变布局，遵循 `contracts/desktop-host.md` 第 4.1 节
- [ ] T066 [US2] 在 `crates/icon-nest-platform/src/windows/mod.rs` 将 Shell 操作、拖入复制、拖出和变化监听接入 Windows `DesktopHost`，统一 STA 线程池、超时、取消、`PlatformError` 映射和 `DesktopEvent` 派发，遵循 `contracts/desktop-host.md`
- [ ] T067 [US2] 在 `crates/icon-nest-ui/src/desktop_view.rs` 和 `crates/icon-nest-ui/src/icon_view.rs` 实现图标选择与键盘/上下文操作：单击、Ctrl+单击、分区内空白拖拽框选、自由桌面 `Ctrl+拖拽` 框选、Ctrl+A、Esc、Enter、F2、Delete、焦点范围和方向键/空格基础支持，遵循 `contracts/ui-interactions.md` 第 1/5/8 节
- [ ] T068 [US2] 在 `crates/icon-nest-ui/src/icon_view.rs` 和 `crates/icon-nest-ui/src/bridge.rs` 实现打开、F2 内联重命名（Enter 或失焦提交、Esc 取消）和 Delete 到回收站流程，按 `data-model.md ItemCapabilities.can_open`、`data-model.md ItemCapabilities.can_rename`、`data-model.md ItemCapabilities.can_delete` 禁用不支持操作，失败时显示 toast 并恢复原名/原状态
- [ ] T069 [US2] 在 `crates/icon-nest-ui/src/desktop_view.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现 Explorer→应用外部拖入目标：处理 `FileDropEvent::Entered/Submit`、高亮分区或自由桌面、忽略虚拟项目并提示不支持、完成后刷新图标，遵循 `contracts/desktop-host.md` 第 4.1 节与 `contracts/ui-interactions.md` 第 6 节
- [ ] T070 [US2] 在 `crates/icon-nest-ui/src/icon_view.rs` 和 `crates/icon-nest-ui/src/bridge.rs` 实现应用→Explorer 拖出触发：拖动离开窗口且 `data-model.md ItemCapabilities.can_drag_out` 为真时调用平台拖出，处理 Copy/Move/Cancel，Move 后刷新并清理原归属，遵循 `contracts/desktop-host.md` 第 4.2 节与 `contracts/ui-interactions.md` 第 5/9 节
- [ ] T071 [US2] 在 `crates/icon-nest-ui/src/bridge.rs` 和 `crates/icon-nest-ui/src/desktop_view.rs` 实现桌面事件刷新：处理 `ItemsChanged`、`ExplorerRestarted`、`SnapshotInvalidated`、外部重命名 PIDL 迁移、1 秒内刷新、保留无关分区归属，并仅在成功全量枚举后清理不存在项目
- [ ] T072 [US2] 在 `crates/icon-nest-ui/src/icon_view.rs` 和 `crates/icon-nest-ui/src/bridge.rs` 实现图标异步加载、请求 ID 取消、缓存命中和超时/失败占位，确保枚举与图标提取不阻塞 UI 线程，遵循 `contracts/desktop-host.md` 第 2/5 节
- [ ] T073 [US2] 在 `crates/icon-nest-ui/src/menus.rs` 实现图标右键菜单：打开、重命名、删除到回收站、移到未锁定分区、移出分区，并按 `data-model.md ItemCapabilities.can_rename`、`data-model.md ItemCapabilities.can_delete` 禁用不支持项及说明原因，遵循 `contracts/ui-interactions.md` 第 7.2 节
- [ ] T074 [US2] 在 `crates/icon-nest-ui/src/app.rs` 和 `crates/icon-nest-ui/src/i18n.rs` 实现 `ShellOperationFailed` 与非阻塞 toast：说明失败动作、原因、下一步操作，并确保日志不包含文件内容，遵循 `contracts/ui-interactions.md` 第 9 节
- [ ] T075 [P] [US2] 在 `crates/icon-nest-platform/tests/shell_contract_tests.rs` 编写平台契约测试，覆盖 Shell 操作结果、能力禁用、超时、取消、拖入复制/同桌面归属、拖出 Copy/Move/Cancel 和错误映射
- [ ] T076 [P] [US2] 在 `crates/icon-nest-ui/tests/icon_ops_tests.rs` 编写 UI 视图模型测试，覆盖选择、键盘操作、重命名/删除能力门控、外部拖入目标和拖出结果处理
- [ ] T077 [US2] 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.2 节执行 US2 手动验收，并将打开、重命名、回收站恢复、Explorer 双向拖放和 1 秒刷新结果记录到 `specs/001-desktop-icon-fences/verification.md`

**Checkpoint**: User Story 2 可独立验收：图标操作由 Windows Shell 完成，虚拟项目能力被正确限制，Explorer 双向拖放和外部变化刷新可用。

---

## Phase 5: User Story 3 - 接管桌面后始终可安全恢复 (Priority: P1)

**Goal**: 应用隐藏原生桌面图标后，在正常退出、崩溃、强杀、系统注销/关机、Explorer 重启、Win+D、虚拟桌面切换和锁屏解锁等场景下都不会留下永久空白桌面；用户可随时通过托盘或命令行恢复原生图标，且不修改 Windows“显示桌面图标”设置。

**Independent Test**: 启动应用并确认接管，分别执行正常退出、`taskkill /F`、系统注销/关机、Explorer 重启、Win+D、虚拟桌面切换、锁屏解锁、关闭“显示桌面图标”后启动和 `--restore`，验证原生图标或接管视图始终可恢复且普通窗口不被遮挡。

### Implementation for User Story 3

- [ ] T078 [US3] 在 `crates/icon-nest-guard/src/main.rs` 实现 guard CLI 解析：`--watchdog --parent-pid`、`--restore`、`--session-file`、`--version`、`--help`、互斥参数校验、`--session-file` 绝对路径且位于当前用户目录校验和退出码 0/1/2，遵循 `contracts/cli.md` 第 2 节
- [ ] T079 [US3] 在 `crates/icon-nest-guard/src/main.rs` 实现 watchdog 与恢复逻辑：打开父进程句柄并等待、读取会话文件、按 `native_icons_were_visible` 决定是否显示 `SysListView32`、写入 `crashed`/`restored`、Explorer 未就绪时 5 秒内每 200ms 重试
- [ ] T080 [US3] 在 `crates/icon-nest-app/src/main.rs` 实现主程序 CLI 模式：无参数、`--restore`、`--autostart`、`--version`、`--help`、无效参数退出 2，遵循 `contracts/cli.md` 第 1.2/1.4 节
- [ ] T081 [US3] 在 `crates/icon-nest-platform/src/windows/single_instance.rs` 实现单实例互斥体 `Local\IconNest-<user>`、`IconNest.Ipc` 隐藏消息窗口和 `WM_ICON_NEST_SHOW`/`WM_ICON_NEST_RESTORE` 投递，遵循 `contracts/cli.md` 第 1.3 节
- [ ] T082 [US3] 在 `crates/icon-nest-app/src/main.rs` 接入单实例：第二实例发送显示消息后退出 0，`--autostart` 重复启动不广播唤醒，已有实例运行 `--restore` 时先请求恢复，遵循 `contracts/cli.md` 第 1.2/1.3 节
- [ ] T083 [US3] 在 `crates/icon-nest-platform/src/windows/startup.rs` 实现 HKCU Run 开机启动注册与移除，值为 `"<exe>" --autostart`，默认关闭且幂等，覆盖 `data-model.md AppSettings.start_with_windows`
- [ ] T084 [US3] 在 `crates/icon-nest-platform/src/windows/mod.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现管理员权限检测与警告：提示可能影响与 Explorer 拖放，不主动请求或提升权限，保持 asInvoker 运行
- [ ] T085 [US3] 在 `crates/icon-nest-platform/src/windows/takeover.rs` 和 `crates/icon-nest-platform/src/windows/watcher.rs` 实现 Explorer 重启检测与重新接管：监听 `TaskbarCreated`、写 `data-model.md TakeoverSession.status` 为 `explorer_restarting`、重新查找 `Progman`/`WorkerW`/`SHELLDLL_DefView`/`SysListView32`、重新挂接画布并隐藏新图标层，成功后写回 `active`、失败写 `restore_failed`，避免双份图标或永久空白
- [ ] T086 [US3] 在 `crates/icon-nest-platform/src/windows/desktop_window.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现 Win+D、虚拟桌面切换、锁屏/解锁的桌面可见性事件与画布显示/隐藏，确保普通应用窗口不被遮挡，遵循 `contracts/desktop-host.md` 第 3.3 节
- [ ] T087 [US3] 在 `crates/icon-nest-app/src/main.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现正常退出、托盘退出与系统注销/关机恢复时序（`WM_QUERYENDSESSION` 返回 `TRUE` 放行，`WM_ENDSESSION` 在 `wParam` 非零时同步恢复）：写 `restoring`、仅在 `data-model.md TakeoverSession.native_icons_were_visible` 为真时显示原生图标、写 `data-model.md TakeoverSession.status` 为 `restored` 并更新 `data-model.md TakeoverSession.updated_at_unix_ms`（接管结束时间）、通知 guard，正常退出时退出进程，注销/关机被取消（`wParam` 为零）时保持接管，遵循 `contracts/cli.md` 第 3 节
- [ ] T088 [US3] 在 `crates/icon-nest-platform/src/windows/takeover.rs` 和 `crates/icon-nest-guard/src/main.rs` 实现崩溃/强杀后的接管状态检测与恢复：识别 `preparing`/`active`/`explorer_restarting`/`restoring`/`crashed`/`restore_failed` 并恢复原生图标，识别 `restored` 时视为无需恢复，guard 在 5 秒内恢复、下次启动自动恢复或重新接管，并覆盖 `data-model.md TakeoverSession.session_id`、`data-model.md TakeoverSession.main_pid`、`data-model.md TakeoverSession.guard_pid`、`data-model.md TakeoverSession.status`
- [ ] T089 [US3] 在 `crates/icon-nest-app/src/main.rs` 和 `crates/icon-nest-platform/src/windows/takeover.rs` 实现不初始化 GPUI 的 `--restore` 回退：已有实例时等待最多 5 秒读取 `restored`，超时或实例不存在时直接恢复，失败返回退出码 1 且不修改用户“显示桌面图标”设置
- [ ] T090 [US3] 在 `crates/icon-nest-ui/src/menus.rs` 和 `crates/icon-nest-platform/src/windows/tray.rs` 实现托盘“恢复原生桌面图标并退出”和“显示/隐藏分区”动作，隐藏时恢复接管前的原生图标状态、再次显示时重新接管，避免双份图标，遵循 `contracts/ui-interactions.md` 第 7.4 节
- [ ] T091 [US3] 在 `crates/icon-nest-platform/src/windows/takeover.rs` 实现“显示桌面图标”偏好保护：接管前读取原生可见性，若用户原本关闭则 `data-model.md TakeoverSession.native_icons_were_visible` 为假，接管与恢复都保持隐藏且不重新打开系统设置
- [ ] T092 [US3] 在 `crates/icon-nest-app/src/main.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现 `--autostart` 无窗口启动流程：只显示托盘和桌面画布，不打开设置窗口，Explorer 未就绪时以 200ms 退避重试且不隐藏原生图标
- [ ] T093 [P] [US3] 在 `crates/icon-nest-guard/tests/restore_contract.rs` 编写 guard/CLI 契约测试，覆盖参数校验、退出码、会话缺失/已恢复/需恢复状态、`native_icons_were_visible = false` 和 5 秒重试边界
- [ ] T094 [P] [US3] 在 `crates/icon-nest-platform/tests/takeover_contract.rs` 编写平台接管测试，覆盖标记写入失败时不隐藏、guard 启动失败回滚、状态顺序（含 `explorer_restarting`、`restoring`、`restored`）、幂等 begin/end、恢复失败保留会话标记、Explorer 重启重建和系统注销/关机消息（查询阶段放行、结束阶段恢复、取消结束不恢复）
- [ ] T095 [US3] 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.3 节执行 US3 手动验收，并将正常退出、`taskkill /F`、Explorer 重启、Win+D、虚拟桌面、锁屏解锁、系统注销/关机（查询放行、结束恢复）、关闭“显示桌面图标”和 `--restore` 结果记录到 `specs/001-desktop-icon-fences/verification.md`
- [ ] T096 [US3] 在 Windows 验证机执行 5 次连续强杀主进程并重启的恢复压测，将每次恢复时间、桌面文件丢失数、配置可读性和恢复结果记录到 `specs/001-desktop-icon-fences/verification.md`，验证 SC-003 与 SC-007

**Checkpoint**: User Story 3 可独立验收：任何退出、注销/关机、崩溃、强杀、Explorer 重启和桌面可见性变化路径都不会留下永久空白桌面，且用户设置不被篡改。

---

## Phase 6: User Story 4 - 布局持久化与多显示器适配 (Priority: P1)

**Goal**: 分区、归属、顺序和设置可跨重启恢复；显示器拔插、分辨率与 DPI 变化后分区仍位于可见工作区；配置损坏或版本不兼容时安全回退且不覆盖用户文件。折叠、锁定与外观的恢复由 US5 验收。

**Independent Test**: 保存布局后重启，再模拟第二显示器断开/重连、分辨率变化、100%/125%/150%/200% DPI、非法 JSON、较新 schema 和写入中断，验证布局恢复、分区可见、回退提示和备份完整。

### Implementation for User Story 4

- [ ] T097 [US4] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-domain/src/layout.rs` 实现多显示器布局映射与钳制：按 `data-model.md MonitorSnapshot.key` 归属分区，显示器断开时将分区移入主显示器 `data-model.md MonitorSnapshot.work_area`，重连且原位置仍可用时恢复，保持 `data-model.md Fence.monitor_key`、`data-model.md Fence.origin`、`data-model.md Fence.size`、`data-model.md ItemAssignment.monitor_key`、`data-model.md ItemAssignment.free_position` 和 `data-model.md MonitorSnapshot.is_primary` 一致
- [ ] T098 [US4] 在 `crates/icon-nest-platform/src/windows/monitors.rs` 和 `crates/icon-nest-platform/src/windows/desktop_window.rs` 实现显示变化与 DPI 变化管线：监听显示设置变化、重新枚举显示器、重建/调整每显示器画布、按 PerMonitorV2 处理 100%/125%/150%/200% 缩放，遵循 `contracts/desktop-host.md` 第 2.2/5 节
- [ ] T099 [US4] 在 `crates/icon-nest-ui/src/app.rs` 和 `crates/icon-nest-ui/src/desktop_view.rs` 实现显示器变化 UI 集成：响应 `DisplaysChanged`，重新读取显示器、重建窗口、应用钳制后的布局并保持图标网格与点击区域一致，遵循 `contracts/ui-interactions.md` 第 3/4 节
- [ ] T100 [US4] 在 `crates/icon-nest-domain/src/layout.rs` 和 `crates/icon-nest-domain/src/model.rs` 实现 schema v1 序列化、新增字段默认值、版本大于 1 时只读/不覆盖处理和未知字段原始备份保护，遵循 `contracts/layout-schema.md` 第 2/5/6 节
- [ ] T101 [US4] 在 `crates/icon-nest-domain/src/persistence.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现布局加载恢复与用户提示：清理残留 `.tmp`、损坏文件备份为 `layout.corrupt.<unix_ms>.json`、尝试 `.bak`、再失败使用默认布局、保留最近 5 份损坏备份并显示一次恢复提示，遵循 `contracts/layout-schema.md` 第 4 节
- [ ] T102 [US4] 在 `crates/icon-nest-domain/src/persistence.rs` 和 `crates/icon-nest-app/src/main.rs` 实现保存防抖、退出强制保存、失败保留旧文件并重试：300-500ms 防抖、tmp+`sync_all`+`.bak`+替换、失败时不破坏旧 `layout.json` 并向 UI/日志报告，遵循 `contracts/layout-schema.md` 第 3 节
- [ ] T103 [US4] 在 `crates/icon-nest-app/src/main.rs` 和 `crates/icon-nest-ui/src/app.rs` 实现布局恢复：启动时恢复分区位置/尺寸/名称、图标归属/顺序/自由位置和全局设置，覆盖 `data-model.md Layout.schema_version`、`data-model.md Layout.saved_at_unix_ms`、`data-model.md Layout.monitors`、`data-model.md Layout.fences`、`data-model.md Layout.assignments`、`data-model.md Layout.settings`、`data-model.md Layout.next_z_order`；折叠、锁定与外观由 US5 T117 负责恢复
- [ ] T104 [US4] 在 `crates/icon-nest-ui/src/app.rs` 和 `crates/icon-nest-platform/src/windows/startup.rs` 实现持久化设置联动：同步 `data-model.md AppSettings.start_with_windows` 与 HKCU 注册表，新建分区使用 `data-model.md AppSettings.default_appearance`，界面语言使用 `data-model.md AppSettings.language`
- [ ] T105 [US4] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-domain/src/state.rs` 实现无效归属清理保护：仅在成功完成全量桌面枚举后移除不存在项目，枚举失败或 Explorer 未就绪时保留归属，孤儿 `fence_id` 降级为自由桌面并记录警告
- [ ] T106 [P] [US4] 在 `crates/icon-nest-domain/tests/monitor_layout_tests.rs` 编写多显示器/DPI 测试，覆盖负坐标、显示器断开/重连、分辨率与 100%/125%/150%/200% DPI、工作区钳制和自由位置
- [ ] T107 [P] [US4] 在 `crates/icon-nest-domain/tests/persistence_failure_tests.rs` 编写持久化故障测试，覆盖非法 JSON、schema 过新、`.tmp` 残留、写入/替换中断模拟、备份保留数量和失败后旧文件仍可读
- [ ] T108 [P] [US4] 在 `crates/icon-nest-domain/tests/schema_contract_tests.rs` 编写 schema v1 契约测试，使用 `contracts/layout-schema.md` 示例验证字段默认值、未知字段、归一化、较新 schema 只读和会话文件状态
- [ ] T109 [P] [US4] 在 `crates/icon-nest-platform/tests/monitor_contract.rs` 编写显示器契约测试，覆盖稳定 `MonitorKey`、bounds/work_area、scale_factor、主显示器修复和非 Windows stub
- [ ] T110 [US4] 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.4 节执行 US4 手动验收，并将双显示器断开/重连、100%/125%/150%/200% DPI、损坏配置回退和写入中断结果记录到 `specs/001-desktop-icon-fences/verification.md`

**Checkpoint**: User Story 4 可独立验收：布局跨重启恢复，显示器/DPI 变化不丢分区，损坏或较新配置不会覆盖用户数据且会提示恢复结果。

---

## Phase 7: User Story 5 - 折叠、锁定与基础外观 (Priority: P1)

**Goal**: 分区支持折叠/展开、锁定/解锁、背景颜色/透明度/圆角设置和空状态提示；锁定阻止布局与归属修改但允许打开图标，所有状态持久化。

**Independent Test**: 创建并放入图标后折叠/展开、锁定/解锁、修改颜色/透明度/圆角并重启；验证锁定阻止移动、缩放、删除和拖入，允许打开图标，外观与折叠状态保持。

### Implementation for User Story 5

- [ ] T111 [US5] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-ui/src/fence_view.rs` 实现折叠/展开：双击标题栏或点击折叠按钮切换、折叠后只保留约 36px 标题栏并隐藏图标、保留展开尺寸 `data-model.md Fence.size`、持久化 `data-model.md Fence.collapsed`，遵循 `contracts/ui-interactions.md` 第 3/4 节
- [ ] T112 [US5] 在 `crates/icon-nest-domain/src/layout_engine.rs` 和 `crates/icon-nest-domain/src/state.rs` 实现锁定/解锁守卫：锁定后阻止移动、缩放、删除、拖入和排序，允许打开、选择、折叠和改外观，并返回“分区已锁定，先解锁”提示，覆盖 `data-model.md Fence.locked`
- [ ] T113 [US5] 在 `crates/icon-nest-domain/src/model.rs` 和 `crates/icon-nest-domain/src/layout.rs` 实现外观校验与默认值：`data-model.md Fence.appearance`、`data-model.md FenceAppearance.background_rgb`、`data-model.md FenceAppearance.opacity`、`data-model.md FenceAppearance.corner_radius` 的 RGB、有限值、范围与默认值校验
- [ ] T114 [US5] 在 `crates/icon-nest-ui/src/fence_view.rs` 和 `crates/icon-nest-ui/src/theme.rs` 实现外观渲染：背景颜色、透明度、圆角、悬停/选中/锁定/折叠状态，并保证图标和文字对比度与可读性，遵循 `contracts/ui-interactions.md` 第 3/5 节
- [ ] T115 [US5] 在 `crates/icon-nest-ui/src/menus.rs` 实现外观菜单：背景颜色预设与自定义 RGB、透明度、圆角预设/自定义，修改后立即生效并派发持久化命令，遵循 `contracts/ui-interactions.md` 第 7.1 节
- [ ] T116 [US5] 在 `crates/icon-nest-ui/src/fence_view.rs` 实现空分区状态：显示“将图标拖到这里”弱提示，保持分区可移动、缩放、重命名、删除和作为拖放目标，遵循 `contracts/ui-interactions.md` 第 3 节
- [ ] T117 [US5] 在 `crates/icon-nest-domain/src/state.rs` 和 `crates/icon-nest-app/src/main.rs` 实现折叠、锁定和外观持久化与重启恢复（作为这三类状态恢复的归属任务），保持 `data-model.md Fence.collapsed`、`data-model.md Fence.locked`、`data-model.md Fence.appearance` 和 `data-model.md FenceAppearance.background_rgb`、`data-model.md FenceAppearance.opacity`、`data-model.md FenceAppearance.corner_radius` 一致
- [ ] T118 [US5] 在 `crates/icon-nest-ui/src/menus.rs` 实现分区标题栏右键菜单：重命名、折叠/展开、锁定/解锁、外观子菜单和删除分区，锁定状态下禁用删除并显示原因，遵循 `contracts/ui-interactions.md` 第 7.1 节
- [ ] T119 [US5] 在 `crates/icon-nest-ui/src/menus.rs` 和 `crates/icon-nest-ui/src/desktop_view.rs` 实现“折叠/展开全部分区”和“锁定/解锁全部”的托盘与桌面空白菜单动作，遵循 `contracts/ui-interactions.md` 第 7.3/7.4 节
- [ ] T120 [US5] 在 `crates/icon-nest-ui/src/fence_view.rs` 和 `crates/icon-nest-ui/src/bridge.rs` 实现外观实时预览与提交：拖动透明度/圆角时即时预览，确认后持久化，取消时恢复原外观
- [ ] T121 [P] [US5] 在 `crates/icon-nest-domain/tests/fence_state_tests.rs` 编写领域测试，覆盖折叠保留展开尺寸、锁定阻止所有禁止操作、外观边界/默认值和折叠/锁定/外观持久化往返
- [ ] T122 [P] [US5] 在 `crates/icon-nest-ui/tests/fence_appearance_tests.rs` 编写 UI 视图模型测试，覆盖折叠渲染、锁定禁用项与原因、外观控件、实时预览取消和空状态提示
- [ ] T123 [US5] 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.5 节执行 US5 手动验收，并将折叠/展开、锁定/解锁、颜色/透明度/圆角持久化和空分区操作结果记录到 `specs/001-desktop-icon-fences/verification.md`

**Checkpoint**: User Story 5 可独立验收：折叠、锁定和基础外观立即生效并跨重启保持，锁定状态不会误操作，空分区仍可正常管理。

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: 性能、隐私、文档、格式/静态检查、需求追踪、完整 quickstart 验证和发布构建检查。

- [ ] T124 [P] 优化 100/1000 桌面项目性能：异步枚举、图标工作池与 LRU、画布裁剪/按需渲染、启动与交互延迟测量，涉及 `crates/icon-nest-platform/src/windows/shell_items.rs`、`crates/icon-nest-platform/src/windows/shell_icons.rs`、`crates/icon-nest-ui/src/desktop_view.rs`，验证 SC-001/SC-009
- [ ] T125 [P] 审计日志隐私与用户可见错误：确保不记录文件内容/敏感信息、错误包含可执行下一步、所有界面文案来自 `crates/icon-nest-ui/src/i18n.rs`，涉及 `crates/icon-nest-platform/src/windows/logging.rs` 和 `crates/icon-nest-ui/src/i18n.rs`
- [ ] T126 [P] 在 `README.md` 编写项目简介、架构边界、构建/测试命令、spike 门禁、Windows 验证前提和规格文档索引
- [ ] T127 [P] 在 `Cargo.toml` 定义的 workspace 上执行 `cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`，修复格式、lint、未使用代码和跨平台条件编译问题
- [ ] T128 [P] 对照 `specs/001-desktop-icon-fences/spec.md`、`specs/001-desktop-icon-fences/plan.md`、`specs/001-desktop-icon-fences/data-model.md`、`specs/001-desktop-icon-fences/contracts/` 和 `specs/001-desktop-icon-fences/tasks.md` 完成 FR-001..FR-040、SC-001..SC-009、4 份契约和 7 个 spike 的追踪审计，并将结果写入 `specs/001-desktop-icon-fences/verification.md`
- [ ] T129 按 `specs/001-desktop-icon-fences/quickstart.md` 第 4-7 节在 Windows 10 22H2 或 Windows 11 x64 验证机执行完整手动验收、性能检查和 SC-008 可用性测试（至少 5 名首次使用者中 4 名在 1 分钟内完成创建分区并放入 5 个图标），并将测试机版本、DPI、显示器配置、启动/刷新/恢复耗时、可用性结果和结论记录到 `specs/001-desktop-icon-fences/verification.md`
- [ ] T130 执行发布构建与最终审查：验证 `Cargo.toml`、`crates/icon-nest-app/Cargo.toml`、`crates/icon-nest-guard/Cargo.toml` 生成的 `icon-nest.exe` 与 `icon-nest-guard.exe`、asInvoker manifest、guard 不链接 GPUI、依赖版本锁定和宪法六原则合规，并将结果记录到 `specs/001-desktop-icon-fences/verification.md`

**Checkpoint**: 所有用户故事、性能指标、隐私要求、文档和发布构建检查完成，可以进入发布评审。

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1, T001-T007)**: 无前置依赖；T001 完成后 T002-T007 可并行。
- **Foundational (Phase 2, T008-T040)**: 依赖 Setup 完成，阻塞所有用户故事。
- **Technical Spike Gate**: S1-S4 与 S7 在 T025-T030 完成并记录到 `spikes/desktop-layer-spike/RESULTS.md` 后，才能开始 T031-T035 的对应实现；S5/S6 在 T059-T061 完成并记录后，才能开始 T062-T066 的 Shell 操作与拖放实现。
- **User Story 1 (Phase 3, T041-T058)**: 依赖 Foundational 完成；不依赖 US2-US5，是 MVP。
- **User Story 2 (Phase 4, T059-T077)**: 依赖 Foundational 完成，并复用 US1 的分区/图标视图；S5/S6 先于 Shell 操作和拖放实现。
- **User Story 3 (Phase 5, T078-T096)**: 依赖 Foundational 的接管基础；guard/CLI 可在 Foundational 后启动，托盘和退出集成依赖 US1 的 app shell。
- **User Story 4 (Phase 6, T097-T110)**: 依赖 Foundational 的持久化与显示器基础，以及 US1 的布局接线；可与 US2/US3/US5 并行推进。
- **User Story 5 (Phase 7, T111-T123)**: 依赖 Foundational 和 US1 的分区视图；可与 US2/US3/US4 并行推进。
- **Polish (Phase 8, T124-T130)**: 依赖所有选定用户故事完成。

### User Story Dependencies

- **US1 (P1, MVP)**: Foundational 完成后即可开始，无其他故事依赖。
- **US2 (P1)**: 依赖 US1 的分区与图标渲染，但可通过 quickstart 4.2 独立验收 Shell 行为和 Explorer 拖放。
- **US3 (P1)**: 依赖 Foundational 的接管会话与 guard 基础，以及 US1 的应用壳；可通过 quickstart 4.3 独立验收恢复能力。
- **US4 (P1)**: 依赖 Foundational 的布局持久化和 US1 的布局保存接线；可通过 quickstart 4.4 独立验收多显示器、DPI 和配置恢复。
- **US5 (P1)**: 依赖 US1 的分区视图和领域操作；可通过 quickstart 4.5 独立验收折叠、锁定和外观。

### Within Each User Story

- Spike 必须先通过并记录结论，再实现依赖它的平台代码。
- 领域模型/布局引擎先于平台适配，平台适配先于 UI 集成。
- UI 交互先于手动验收；测试任务在对应实现完成后执行。
- 每个故事完成时更新 `specs/001-desktop-icon-fences/verification.md`，记录手动验收和已知风险。

### Parallel Opportunities

- Setup 阶段 T002-T007 可并行。
- Foundational 阶段 T008、T023、T024、T025-T029、T036-T039 可按依赖并行。
- US1 的 T041/T042、T044/T045、T056/T057 可并行。
- US2 的 T059/T060、T062/T063/T064、T075/T076 可并行。
- US3 的 T093/T094 可并行。
- US4 的 T106/T107/T108/T109 可并行。
- US5 的 T121/T122 可并行。
- Polish 阶段 T124-T128 可并行。

---

## Parallel Example: User Story 1

```text
Task: "T041 [P] [US1] 在 crates/icon-nest-platform/src/windows/tray.rs 实现托盘线程与菜单"
Task: "T042 [P] [US1] 在 crates/icon-nest-ui/src/menus.rs 实现托盘/桌面基础菜单结构及事件派发"
Task: "T044 [P] [US1] 在 crates/icon-nest-ui/src/desktop_view.rs 实现根桌面画布"
Task: "T045 [P] [US1] 在 crates/icon-nest-ui/src/icon_view.rs 实现图标视图"
Task: "T046 [P] [US1] 在 crates/icon-nest-ui/src/fence_view.rs 实现基础分区视图"
```

## Parallel Example: User Story 2

```text
Task: "T059 [P] [US2] 在 spikes/desktop-layer-spike/src/s5_shell_ops.rs 实现 Spike S5"
Task: "T060 [P] [US2] 在 spikes/desktop-layer-spike/src/s6_drag_drop.rs 实现 Spike S6"
Task: "T062 [P] [US2] 在 crates/icon-nest-platform/src/windows/shell_ops.rs 实现 Shell 操作"
Task: "T063 [P] [US2] 在 crates/icon-nest-platform/src/windows/watcher.rs 实现变化监听"
Task: "T064 [P] [US2] 在 crates/icon-nest-platform/src/windows/drag_out.rs 实现 OLE 拖出"
```

## Parallel Example: User Story 3

```text
Task: "T093 [P] [US3] 在 crates/icon-nest-guard/tests/restore_contract.rs 编写 guard/CLI 契约测试"
Task: "T094 [P] [US3] 在 crates/icon-nest-platform/tests/takeover_contract.rs 编写接管契约测试"
```

## Parallel Example: User Story 4

```text
Task: "T106 [P] [US4] 在 crates/icon-nest-domain/tests/monitor_layout_tests.rs 编写多显示器/DPI 测试"
Task: "T107 [P] [US4] 在 crates/icon-nest-domain/tests/persistence_failure_tests.rs 编写持久化故障测试"
Task: "T108 [P] [US4] 在 crates/icon-nest-domain/tests/schema_contract_tests.rs 编写 schema v1 契约测试"
Task: "T109 [P] [US4] 在 crates/icon-nest-platform/tests/monitor_contract.rs 编写显示器契约测试"
```

## Parallel Example: User Story 5

```text
Task: "T121 [P] [US5] 在 crates/icon-nest-domain/tests/fence_state_tests.rs 编写领域状态测试"
Task: "T122 [P] [US5] 在 crates/icon-nest-ui/tests/fence_appearance_tests.rs 编写 UI 外观与锁定测试"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. 完成 Phase 1：Setup（T001-T007）。
2. 完成 Phase 2：Foundational（T008-T040），包括 S1-S4/S7 spike 门禁。
3. 完成 Phase 3：User Story 1（T041-T058）。
4. **STOP and VALIDATE**：按 `specs/001-desktop-icon-fences/quickstart.md` 第 4.1 节独立验收 US1，并确认真实桌面文件路径未改变。
5. 作为 MVP 演示或交付。

### Incremental Delivery

1. Setup + Foundational → 基础就绪，spike 结论落盘。
2. 加入 US1 → 验证 → MVP（分区整理与布局恢复）。
3. 加入 US2 → 验证 → Windows 原生图标操作与 Explorer 拖放。
4. 加入 US3 → 验证 → 可恢复接管与系统集成。
5. 加入 US4 → 验证 → 多显示器、DPI 与故障安全持久化。
6. 加入 US5 → 验证 → 折叠、锁定与基础外观。
7. 执行 Polish → 性能、隐私、文档、完整 quickstart 和发布构建检查。

### Parallel Team Strategy

1. 团队共同完成 Setup 与 Foundational，并优先关闭 S1-S4/S7 spike。
2. Foundational 完成后：
   - 开发者 A：US1（MVP）与 US5 的分区视图扩展。
   - 开发者 B：US3 的 guard/CLI/恢复路径（先不依赖 US2）。
   - 开发者 C：US4 的领域持久化、显示器映射和测试。
3. US1 稳定后，再并行推进 US2 的 Shell 操作/拖放与 US3 的托盘/退出集成。
4. 每个故事完成后按 quickstart 对应章节独立验收，避免把问题拖到最终集成阶段。

### Spike Gate Decisions

- S1/S2 决定 `crates/icon-nest-platform/src/windows/desktop_window.rs` 的窗口附着策略；未通过前不得隐藏原生图标。
- S3 决定接管/guard 时序；未通过前不得把 T032 标记为完成。
- S4 决定 PIDL 枚举、图标提取和覆盖标记实现；未通过前不得完成 T033/T034。
- S5/S6 决定 Shell 操作与 OLE 拖出线程模型；未通过前不得完成 T062-T066。
- S7 决定托盘、单实例和开机启动实现；未通过前不得完成 T041/T081/T083。

---

## Notes

- `[P]` 任务必须在不同文件上工作，且不得依赖未完成的前置任务。
- 所有 `data-model.md` 字段引用均指向 `specs/001-desktop-icon-fences/data-model.md` 中的规范定义。
- 所有契约引用均指向 `specs/001-desktop-icon-fences/contracts/` 下的 `cli.md`、`desktop-host.md`、`layout-schema.md`、`ui-interactions.md`。
- 自动化测试不得在真实桌面上执行破坏性重命名、删除或拖出；这些场景只在 `specs/001-desktop-icon-fences/quickstart.md` 的手动验收中执行。
- 当前 Linux/NAS 主机没有 Rust/GPUI 编译环境；构建、测试、真实桌面接管、DPI、多显示器和性能验证必须在 Windows 10 22H2 / Windows 11 x64 验证机执行，领域测试可在安装 Rust 的任意主机执行。

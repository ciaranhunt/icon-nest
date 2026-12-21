# Data Model: Icon Nest 首版桌面图标分区整理

**Feature**: `001-desktop-icon-fences` | **Date**: 2026-12-21

本文件定义领域实体、持久化结构、不变量与状态转换。所有坐标使用 96-DPI 逻辑像素
（`LogicalPx`），相对所属显示器的工作区左上角；物理像素换算由平台层完成。

## 1. 标识与基础类型

| 类型 | 定义 | 说明 |
| --- | --- | --- |
| `FenceId` | `Uuid`（v4） | 分区唯一标识，持久化 |
| `ItemId` | `String`（不透明） | 由平台层提供的稳定桌面项目标识（Base64 序列化 PIDL）；领域层不解析 |
| `MonitorKey` | `String` | 稳定显示器标识：设备名 + EDID/设备路径哈希；无法取得时退化为设备名 + 分辨率 |
| `LogicalPx` | `f32` | 96-DPI 逻辑像素 |
| `LogicalPoint` | `{ x: f32, y: f32 }` | 相对显示器工作区原点 |
| `LogicalSize` | `{ width: f32, height: f32 }` | 逻辑尺寸 |
| `PixelRect` | `{ x: i32, y: i32, width: u32, height: u32 }` | 物理虚拟桌面坐标，用于显示器快照 |

`ItemId` 只在平台层与 PIDL 互转；领域层按不透明字符串比较，便于测试注入
`mock:file:1` 等假标识。持久化归属、重命名迁移和图标缓存键均以 `ItemId` 为准，
`parsing_name` 不参与身份匹配。

## 2. 实体

### 2.1 Fence（分区）

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `id` | `FenceId` | 是 | 唯一标识 |
| `name` | `String` | 是 | 标题栏名称，默认“未命名分区” |
| `monitor_key` | `MonitorKey` | 是 | 所属显示器 |
| `origin` | `LogicalPoint` | 是 | 相对工作区原点的位置 |
| `size` | `LogicalSize` | 是 | 展开状态下的尺寸；折叠时视觉高度由标题栏决定 |
| `collapsed` | `bool` | 是 | 是否折叠（Roll-up） |
| `locked` | `bool` | 是 | 是否锁定位置/尺寸/归属调整 |
| `z_order` | `u32` | 是 | 叠放顺序，值越大越靠前 |
| `appearance` | `FenceAppearance` | 是 | 背景、透明度、圆角 |

**FenceAppearance**

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `background_rgb` | `[u8; 3]` | `[30, 41, 59]` | 任意 RGB |
| `opacity` | `f32` | `0.72` | `0.10..=1.00`，有限值 |
| `corner_radius` | `f32` | `12.0` | `0.0..=32.0`，有限值 |

**校验规则**

- `name.trim()` 长度为 1..=64 个 Unicode 标量值，不含控制字符；保存前去除首尾空白。
- `origin`、`size` 必须为有限数；展开时最小 `200 x 120` 逻辑像素，最大 `10000 x 10000`。
- 折叠时只隐藏图标区域，`size` 保留展开尺寸，便于恢复；标题栏高度由主题固定（约 36px）。
- 分区至少与所属显示器工作区有交集；超出部分在加载/显示器变化时钳制。
- `z_order` 在加载时归一化为 `1..=N`，唯一。

### 2.2 DesktopItem（桌面项目，运行时实体）

`DesktopItem` 由平台层在每次枚举/刷新时生成，不直接持久化；持久化只保存 `ItemId` 与归属。

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | `ItemId` | 稳定标识（PIDL） |
| `display_name` | `String` | Shell 显示名称 |
| `parsing_name` | `String` | Shell 解析名，仅用于诊断/日志 |
| `item_type` | `ItemType` | `File` / `Folder` / `Shortcut` / `Virtual` / `Unknown` |
| `capabilities` | `ItemCapabilities` | 可执行操作集合 |
| `icon_key` | `String` | 平台图标缓存键（含 PIDL 哈希与覆盖状态） |

**ItemCapabilities**

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `can_open` | `bool` | 支持 Shell 默认打开 |
| `can_rename` | `bool` | 对应 `SFGAO_CANRENAME` |
| `can_delete` | `bool` | 对应 `SFGAO_CANDELETE`，且支持回收站 |
| `can_drag_out` | `bool` | 首版仅文件系统项目为 `true` |
| `can_accept_drop` | `bool` | 首版图标不作为拖放目标 |

**校验规则**

- `id` 在一次桌面快照中唯一。
- `display_name` 为空时使用“未命名项目”；`parsing_name` 仅用于诊断/日志，不参与 UI 回退或身份匹配。
- `can_rename` / `can_delete` 为 `false` 时，UI 必须禁用对应操作。

### 2.3 ItemAssignment（图标归属）

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `item_id` | `ItemId` | 是 | 被分配的项目 |
| `fence_id` | `Option<FenceId>` | 是 | `None` 表示自由桌面 |
| `monitor_key` | `Option<MonitorKey>` | 否 | `fence_id = None` 时表示自由图标所属显示器；`fence_id = Some` 时必须为 `None` |
| `order` | `u32` | 是 | 所属分组内的顺序（从 0 开始） |
| `free_position` | `Option<LogicalPoint>` | 否 | 仅自由桌面项目使用；`None` 表示自动流式排列 |

**校验规则**

- 每个 `ItemId` 只能出现一次。
- `fence_id = Some(id)` 时，`id` 必须指向存在的分区，`monitor_key` 与 `free_position` 必须为 `None`。
- `fence_id = None` 时，`monitor_key` 缺失则回退到主显示器；`free_position` 相对该显示器工作区。
- 同一分区（或自由桌面）内的 `order` 唯一且在加载时归一化为 `0..N-1`。
- `free_position` 必须为有限数，加载时钳制到所属显示器工作区。
- 项目被删除时移除其归属；项目从其他程序重命名时，用 `SHCNE_RENAMEITEM`
  的旧/新 PIDL 迁移归属。
- 只有在**成功完成全量枚举**后才清理不存在的归属；枚举失败或 Explorer 尚未就绪时不得误删。

### 2.4 MonitorSnapshot（显示器快照）

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `key` | `MonitorKey` | 稳定显示器标识 |
| `device_name` | `String` | 例如 `\\.\DISPLAY1` |
| `bounds` | `PixelRect` | 物理边界 |
| `work_area` | `PixelRect` | 扣除任务栏后的工作区 |
| `scale_factor` | `f32` | 1.0 = 96 DPI；例如 1.5 = 150% |
| `is_primary` | `bool` | 是否主显示器 |

`monitors` 是保存时的快照，用于诊断与回退；分区归属以 `monitor_key` 为准。

### 2.5 AppSettings（全局设置）

| 字段 | 类型 | 默认 | 说明 |
| --- | --- | --- | --- |
| `start_with_windows` | `bool` | `false` | 开机启动开关 |
| `default_appearance` | `FenceAppearance` | 见 2.1 | 新建分区默认外观 |
| `language` | `String` | `"zh-CN"` | 界面语言 |

### 2.6 Layout（持久化根对象）

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `schema_version` | `u32` | 当前为 `1` |
| `saved_at_unix_ms` | `u64` | 最后保存时间（UTC 毫秒） |
| `monitors` | `Vec<MonitorSnapshot>` | 保存时显示器快照 |
| `fences` | `Vec<Fence>` | 全部分区 |
| `assignments` | `Vec<ItemAssignment>` | 全部分配；内存中用 `BTreeMap<ItemId, ItemAssignment>` |
| `settings` | `AppSettings` | 全局设置 |
| `next_z_order` | `u32` | 下一个可用层级，必须大于最大 `z_order` |

### 2.7 TakeoverSession（接管会话，独立标记文件）

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `schema_version` | `u32` | 当前为 `1` |
| `session_id` | `Uuid` | 本次接管唯一标识 |
| `main_pid` | `u32` | 主进程 PID |
| `guard_pid` | `Option<u32>` | watchdog 进程 PID |
| `native_icons_were_visible` | `bool` | 接管前原生桌面图标层是否可见 |
| `desktop_listview_hwnd` | `Option<u64>` | 原生 `SysListView32` 句柄，仅诊断用 |
| `started_at_unix_ms` | `u64` | 接管开始时间 |
| `updated_at_unix_ms` | `u64` | 最后状态更新时间；状态为 `restored` 时表示接管结束时间 |
| `status` | `TakeoverStatus` | 见 3.3；持久化 JSON 使用小写 snake_case |

### 2.8 DesktopEvent（平台 → 领域/UI 事件）

```text
DesktopEvent
├── ItemsChanged { added: Vec<DesktopItem>, removed: Vec<ItemId>,
│                  updated: Vec<DesktopItem>, renamed: Vec<ItemRename> }
├── ExplorerRestarted
├── DisplaysChanged
├── DesktopVisibilityChanged { visible: bool }
├── SnapshotInvalidated
└── ShellOperationFailed { operation: String, message: String }

ItemRename { old_id: ItemId, new_id: ItemId, item: DesktopItem }
```

## 3. 状态转换

### 3.1 分区生命周期

| 当前状态 | 事件 | 下一状态 | 副作用 |
| --- | --- | --- | --- |
| 不存在 | 创建分区 | 展开 + 未锁定 | 分配新 `FenceId`、`z_order = next_z_order++` |
| 展开 | 折叠 | 折叠 | 持久化 `collapsed = true` |
| 折叠 | 展开 | 展开 | 持久化 `collapsed = false` |
| 任意 | 锁定 | 锁定 | 阻止移动/缩放/删除/图标归属调整；允许打开、选择、折叠、改外观 |
| 锁定 | 解锁 | 解锁 | 恢复布局编辑 |
| 展开/折叠（未锁定） | 删除 | 已删除 | 归属该分区的项目变为自由桌面，保留相对顺序 |
| 已锁定 | 删除 | 拒绝 | 返回“先解锁”提示 |

### 3.2 图标归属生命周期

| 当前状态 | 事件 | 下一状态 | 说明 |
| --- | --- | --- | --- |
| 新发现 | 全量枚举 | 自由桌面 | 新项目默认不自动归入分区 |
| 自由桌面 | 拖入分区 / 移动到分区 | 分区内 | 更新 `fence_id`、`order`、清空 `free_position` |
| 分区内 | 拖出到自由桌面 | 自由桌面 | 清空 `fence_id`，按落点设置 `free_position` 或自动流式 |
| 分区 A | 拖入分区 B | 分区 B | 原子更新归属与两侧顺序 |
| 任意 | 项目删除 | 已移除 | 移除归属；不删除真实文件以外的数据 |
| 任意 | 外部重命名（旧/新 PIDL） | 同一归属的新 `ItemId` | 迁移归属与顺序；若新 ID 已存在则保留已有项并记录警告 |
| 已移除 | 同名项目重建 | 新项目（自由桌面） | 新 PIDL 不继承旧归属，避免误关联 |

### 3.3 接管生命周期

```text
无活动会话（仅内存）
  └─(写 takeover-session.json: preparing)→ preparing
       ├─(写标记失败)→ 无活动会话（不隐藏原生图标）
       └─(记录原生可见性、启动 guard、隐藏 SysListView32)→ active
            ├─(正常退出/注销/关机)→ restoring → 显示原生图标 → restored（终态）
            ├─(主进程崩溃/强杀)→ crashed（由 guard 检测）
            │    └─(guard 恢复)→ restoring → 显示原生图标 → restored（终态）
            ├─(Explorer 重启)→ explorer_restarting
            │    ├─(重新接管成功)→ active
            │    └─(重新接管失败)→ restore_failed
            └─(恢复失败)→ restore_failed
restore_failed
  └─(guard/用户重试)→ restoring → 显示原生图标 → restored（终态）
```

持久化 JSON 的 `status` 只使用小写 snake_case 值：
`preparing`、`active`、`explorer_restarting`、`restoring`、`restored`、`crashed`、`restore_failed`。
`restored` 为终态；`updated_at_unix_ms` 在状态为 `restored` 时表示接管结束时间。
上图中的“显示原生图标”仅在 `native_icons_were_visible = true` 时执行；为 `false` 时保持隐藏。

**规则**

- `preparing` 阶段失败时不得隐藏原生图标，且不得保留活动会话。
- `active` 状态下 guard 必须持有主进程句柄；主进程正常退出前先写入 `restoring`，
  恢复原生图标后写入 `restored` 并通知 guard，避免误恢复。
- Explorer 重启期间写入 `explorer_restarting`，重新找到桌面层并隐藏新 `SysListView32`
  后写回 `active`；重新接管失败时写入 `restore_failed` 并交由 guard/用户恢复。
- 系统注销或关机时，主程序在 `WM_QUERYENDSESSION` 返回 `TRUE` 放行；收到
  `WM_ENDSESSION` 且 `wParam` 非零时按正常退出路径同步恢复原生图标并写入
  `restoring`/`restored`，不得阻止系统结束会话。`wParam` 为零表示注销/关机被取消，
  保持当前接管状态。
- 每次状态转换更新 `updated_at_unix_ms`；状态为 `restored` 时该字段即接管结束时间。
- `--restore` 读取标记并直接恢复原生图标，不依赖 GPUI；恢复前写 `restoring`，
  恢复后标记置为 `restored`。
- 若用户原本关闭了“显示桌面图标”，`native_icons_were_visible = false`，恢复时不得打开。

### 3.4 持久化生命周期

```text
Clean ─(命令)→ Dirty ─(防抖保存)→ Saving
Saving ─(写 tmp + sync_all 成功)→ Backup（保留旧 layout.json 为 .bak）
Backup ─(fs::rename tmp → layout.json 成功)→ Clean
Saving/Backup ─(失败)→ Dirty（保留旧文件与 .bak，向 UI 报错，稍后重试）
加载失败 → 备份 corrupt 文件 → 尝试 .bak → 成功则 Clean，否则 Defaults + 用户提示
```

## 4. 命令与副作用

领域 reducer 接收 `DomainCommand`，返回 `Vec<DomainEffect>`，不直接调用 Windows API。

| 命令 | 主要字段 | 产生的副作用 |
| --- | --- | --- |
| `CreateFence` | `monitor_key`, `origin`, `size`, `name?` | `PersistLayout` |
| `RenameFence` | `id`, `name` | `PersistLayout` |
| `MoveFence` / `ResizeFence` | `id`, `origin` / `size` | `PersistLayout` |
| `DeleteFence` | `id` | `PersistLayout` |
| `SetFenceCollapsed` / `SetFenceLocked` | `id`, `bool` | `PersistLayout` |
| `SetFenceAppearance` | `id`, `appearance` | `PersistLayout` |
| `BringFenceToFront` | `id` | `PersistLayout` |
| `AssignItem` / `MoveItem` | `item_id`, `fence_id`, `order` | `PersistLayout` |
| `SetFreeItemPosition` | `item_id`, `position` | `PersistLayout` |
| `RemoveItemFromFence` | `item_id` | `PersistLayout` |
| `OpenItems` | `ids` | `OpenItem(id)`（平台执行） |
| `CommitRename` | `item_id`, `new_name` | `RenameItem(id, new_name)` |
| `DeleteItems` | `ids` | `DeleteItems(ids)` |
| `ApplyDesktopEvent` | `DesktopEvent` | 可能 `PersistLayout`、`RefreshItems` |
| `SetStartWithWindows` | `bool` | `PersistLayout` + 平台注册表副作用 |

## 5. 持久化示例（schema v1）

完整字段约束见 [contracts/layout-schema.md](./contracts/layout-schema.md)。

```json
{
  "schema_version": 1,
  "saved_at_unix_ms": 1797897600000,
  "monitors": [
    {
      "key": "monitor:display1:edid-a1b2c3",
      "device_name": "\\\\.\\DISPLAY1",
      "bounds": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
      "work_area": { "x": 0, "y": 0, "width": 1920, "height": 1040 },
      "scale_factor": 1.0,
      "is_primary": true
    }
  ],
  "fences": [
    {
      "id": "7d1f3a52-2a4b-4e7d-9f01-3c5b8e9a1d20",
      "name": "工作",
      "monitor_key": "monitor:display1:edid-a1b2c3",
      "origin": { "x": 40.0, "y": 40.0 },
      "size": { "width": 420.0, "height": 320.0 },
      "collapsed": false,
      "locked": false,
      "z_order": 1,
      "appearance": {
        "background_rgb": [30, 41, 59],
        "opacity": 0.72,
        "corner_radius": 12.0
      }
    }
  ],
  "assignments": [
    {
      "item_id": "pidl-base64-example",
      "fence_id": "7d1f3a52-2a4b-4e7d-9f01-3c5b8e9a1d20",
      "monitor_key": null,
      "order": 0,
      "free_position": null
    }
  ],
  "settings": {
    "start_with_windows": false,
    "default_appearance": {
      "background_rgb": [30, 41, 59],
      "opacity": 0.72,
      "corner_radius": 12.0
    },
    "language": "zh-CN"
  },
  "next_z_order": 2
}
```

## 6. 迁移与兼容性

- `schema_version = 1` 是首版；加载时 `version == 1` 直接使用，`version < 1` 视为无效，
  `version > 1` 先备份并拒绝覆盖，使用只读/默认状态启动。
- 新增字段必须提供默认值（`serde(default)`），保证旧版本文件可读。
- 未知字段忽略但保留原始文件备份，避免升级后丢失用户数据。
- 每次成功保存后更新 `saved_at_unix_ms` 与 `layout.json.bak`；`layout.json.tmp`
  仅在写入过程中存在，启动时若发现残留 `.tmp` 直接清理。

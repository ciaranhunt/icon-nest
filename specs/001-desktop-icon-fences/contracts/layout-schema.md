# Persistence Contract: Layout & Takeover Session

**Feature**: `001-desktop-icon-fences` | **Version**: 1 | **Date**: 2026-12-21

本契约定义 Icon Nest 的用户配置与接管标记文件格式、原子写入流程、损坏恢复和迁移规则。
所有文件使用 UTF-8 编码（无 BOM）和 JSON 格式。

## 1. 文件位置

| 文件 | 默认路径 | 用途 |
| --- | --- | --- |
| 布局 | `%APPDATA%\IconNest\layout.json` | 分区、归属、设置 |
| 布局备份 | `%APPDATA%\IconNest\layout.json.bak` | 上一个有效布局 |
| 写入临时文件 | `%APPDATA%\IconNest\layout.json.tmp` | 原子写入中间文件 |
| 损坏备份 | `%APPDATA%\IconNest\layout.corrupt.<unix_ms>.json` | 解析/校验失败的原文件 |
| 接管会话 | `%LOCALAPPDATA%\IconNest\takeover-session.json` | 接管/恢复状态，guard 读取 |
| 日志 | `%LOCALAPPDATA%\IconNest\logs\icon-nest.log` | 本地诊断日志 |

目录不存在时由应用创建；文件权限使用当前用户默认权限，不写入系统目录。

## 2. `layout.json`（schema v1）

### 2.1 根对象

| 字段 | 类型 | 必填 | 默认 | 约束 |
| --- | --- | --- | --- | --- |
| `schema_version` | `u32` | 是 | `1` | 必须为 `1`；大于 1 时按第 5 节处理 |
| `saved_at_unix_ms` | `u64` | 是 | 当前时间 | UTC 毫秒 |
| `monitors` | `MonitorSnapshot[]` | 是 | `[]` | `key` 唯一 |
| `fences` | `Fence[]` | 是 | `[]` | `id` 唯一，`z_order` 唯一 |
| `assignments` | `ItemAssignment[]` | 是 | `[]` | `item_id` 唯一 |
| `settings` | `AppSettings` | 是 | 见 2.6 | 缺失字段使用默认值 |
| `next_z_order` | `u32` | 是 | `1` | 必须大于所有 `fence.z_order` |

### 2.2 `MonitorSnapshot`

| 字段 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `key` | `string` | 是 | 非空，稳定显示器标识 |
| `device_name` | `string` | 是 | 例如 `\\.\DISPLAY1` |
| `bounds` | `PixelRect` | 是 | `width > 0 && height > 0` |
| `work_area` | `PixelRect` | 是 | 位于 `bounds` 内 |
| `scale_factor` | `number` | 是 | `0.5..=4.0`，1.0 = 96 DPI |
| `is_primary` | `boolean` | 是 | 至少一个为 `true`（加载时修复） |

`PixelRect = { x: i32, y: i32, width: u32, height: u32 }`。

### 2.3 `Fence`

| 字段 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `id` | `string`（UUID） | 是 | 唯一，非 nil |
| `name` | `string` | 是 | trim 后 1..=64 字符，无控制字符 |
| `monitor_key` | `string` | 是 | 指向 `monitors` 或已知显示器；缺失时回退主显示器 |
| `origin` | `{ x: f32, y: f32 }` | 是 | 有限数，相对工作区原点 |
| `size` | `{ width: f32, height: f32 }` | 是 | 展开最小 `200 x 120`，最大 `10000 x 10000` |
| `collapsed` | `boolean` | 是 | 默认 `false` |
| `locked` | `boolean` | 是 | 默认 `false` |
| `z_order` | `u32` | 是 | 唯一；加载时归一化为 `1..=N` |
| `appearance` | `FenceAppearance` | 是 | 缺失时使用默认外观 |

`FenceAppearance = { background_rgb: [u8; 3], opacity: f32 (0.10..=1.00), corner_radius: f32 (0.0..=32.0) }`。
默认值：`background_rgb = [30, 41, 59]`、`opacity = 0.72`、`corner_radius = 12.0`。

### 2.4 `ItemAssignment`

| 字段 | 类型 | 必填 | 约束 |
| --- | --- | --- | --- |
| `item_id` | `string` | 是 | 非空，唯一；平台层不透明 PIDL 标识 |
| `fence_id` | `string \| null` | 是 | `null` = 自由桌面；非空必须指向存在的分区 |
| `monitor_key` | `string \| null` | 否 | `fence_id = null` 时表示自由图标显示器；`fence_id` 非空时必须为 `null` |
| `order` | `u32` | 是 | 同一分组内唯一；加载时归一化为 `0..N-1` |
| `free_position` | `{ x: f32, y: f32 } \| null` | 否 | 仅自由桌面；`null` 表示自动流式排列 |

加载时若 `fence_id` 指向不存在的分区，将该归属降级为自由桌面并记录警告；
若同一 `item_id` 重复，保留第一个并记录警告。

### 2.5 `AppSettings`

| 字段 | 类型 | 默认 | 约束 |
| --- | --- | --- | --- |
| `start_with_windows` | `boolean` | `false` | 与注册表状态同步 |
| `default_appearance` | `FenceAppearance` | 见 2.3 | 新建分区默认外观 |
| `language` | `string` | `"zh-CN"` | 首版仅支持 `zh-CN` |

### 2.6 完整示例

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
    },
    {
      "item_id": "pidl-base64-free-example",
      "fence_id": null,
      "monitor_key": "monitor:display1:edid-a1b2c3",
      "order": 0,
      "free_position": { "x": 1240.0, "y": 80.0 }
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

## 3. 原子写入协议

1. 序列化完整布局到内存；序列化失败则中止，不触碰现有文件。
2. 写入同目录 `layout.json.tmp`，调用 `flush` + `sync_all`。
3. 若 `layout.json` 存在且可读，将其复制为 `layout.json.bak`（覆盖旧备份）。
4. 用 `std::fs::rename("layout.json.tmp", "layout.json")` 替换；
   Windows 上该调用使用 `MoveFileExW` 的替换语义。
5. 任一步失败：删除/保留 `.tmp` 供诊断，保留原 `layout.json` 与 `.bak`，向 UI 返回错误并稍后重试。
6. 保存采用 300-500ms 防抖；退出前强制完成一次保存。

## 4. 加载与恢复协议

1. 若存在 `layout.json.tmp`，视为上次写入中断，删除该临时文件。
2. 读取 `layout.json`：
   - 不存在：尝试 `layout.json.bak`；仍不存在则使用默认布局。
   - 解析或校验失败：重命名为 `layout.corrupt.<unix_ms>.json`，尝试 `layout.json.bak`；
     `.bak` 也失败则使用默认布局，并通过 UI 提示“已从备份/默认布局恢复”。
3. 校验 `schema_version`：
   - `== 1`：执行字段校验与归一化。
   - `> 1`：复制为 `layout.newer.<unix_ms>.json`，以默认布局只读启动，**不得覆盖**原文件。
   - 其他值：按损坏处理。
4. 归一化：
   - 去重 `fences.id`、`assignments.item_id`、`monitors.key`；
   - `z_order` 重排为 `1..=N`，`next_z_order = N + 1`；
   - 同组 `order` 重排为 `0..=N-1`；
   - 钳制分区/自由图标到所属显示器工作区；
   - 移除引用不存在分区的归属（降级为自由桌面）；
   - 确保至少一个显示器 `is_primary = true`。
5. 仅在成功完成一次桌面全量枚举后，才清理“当前桌面不存在”的项目归属；
   枚举失败时保留归属，避免临时错误导致布局丢失。
6. 损坏备份文件最多保留最近 5 个，超出时删除最旧的。

## 5. `takeover-session.json`（schema v1）

```json
{
  "schema_version": 1,
  "session_id": "2f6c1b1e-6a3f-4d6e-9a0b-1c2d3e4f5a6b",
  "main_pid": 12345,
  "guard_pid": 12346,
  "native_icons_were_visible": true,
  "desktop_listview_hwnd": 197632,
  "started_at_unix_ms": 1797897600000,
  "updated_at_unix_ms": 1797897605000,
  "status": "active"
}
```

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `schema_version` | `u32` | 是 | 当前为 `1` |
| `session_id` | `string`（UUID） | 是 | 本次接管唯一标识 |
| `main_pid` | `u32` | 是 | 主进程 PID |
| `guard_pid` | `u32 \| null` | 是 | watchdog PID，启动前为 `null` |
| `native_icons_were_visible` | `boolean` | 是 | 接管前原生图标是否可见 |
| `desktop_listview_hwnd` | `u64 \| null` | 否 | 诊断用句柄 |
| `started_at_unix_ms` | `u64` | 是 | 接管开始时间 |
| `updated_at_unix_ms` | `u64` | 是 | 最后状态更新时间；`status = restored` 时表示接管结束时间 |
| `status` | `"preparing" \| "active" \| "explorer_restarting" \| "restoring" \| "restored" \| "crashed" \| "restore_failed"` | 是 | 接管状态（小写 snake_case） |

**写入规则**

- 接管前先写 `preparing`，启动 guard 并隐藏原生图标后写 `active`。
- Explorer 重启期间写 `explorer_restarting`，重新接管成功后写回 `active`；失败写 `restore_failed`。
- 正常退出、系统注销/关机或 `--restore` 在恢复前写 `restoring`，按原始可见性恢复后写 `restored`。
- guard 发现主进程异常退出时写 `crashed`（尽力而为），恢复前写 `restoring`，恢复后写 `restored`。
- 系统注销/关机时，`WM_QUERYENDSESSION` 返回 `TRUE` 放行；`WM_ENDSESSION` 仅在 `wParam` 非零时执行恢复。
- `restore_failed` 可由 guard 或 `--restore` 重试；重试前写 `restoring`，成功后写 `restored`。
- 会话文件采用与 `layout.json` 相同的临时文件 + 替换协议。
- 每次状态写入都更新 `updated_at_unix_ms`；状态为 `restored` 时该字段表示接管结束时间。
- `status = "restored"` 时 `--restore` 与 guard 均视为“无需恢复”，退出 0。

## 6. 迁移策略

- 首版只有 `schema_version = 1`。
- 后续新增字段必须使用默认值并保持向后兼容；删除/重命名字段必须提升主版本并提供迁移函数。
- 读取旧版本时先在内存中迁移到当前版本，保存前保留 `.bak`。
- 任何迁移失败都不得删除或覆盖原文件，必须备份并进入安全默认布局。

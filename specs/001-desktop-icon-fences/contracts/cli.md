# CLI Contract: Icon Nest

**Feature**: `001-desktop-icon-fences` | **Version**: 1 | **Date**: 2026-12-21

本契约定义 `icon-nest.exe`（主程序）与 `icon-nest-guard.exe`（恢复守护进程）的命令行参数、
退出码、单实例行为和恢复语义。两个程序都必须以普通用户权限运行，不得触发 UAC 提权。

## 1. `icon-nest.exe`

### 1.1 用法

```text
icon-nest [--restore] [--autostart] [--version] [--help]
```

### 1.2 模式

| 参数组合 | 行为 |
| --- | --- |
| 无参数 | 启动单实例；若已有实例，发送 `WM_ICON_NEST_SHOW` 后退出 0；否则初始化日志、加载布局、启动托盘与桌面画布、开始接管 |
| `--autostart` | 与无参数相同，但由开机启动使用；不得打开设置窗口；已有实例时直接退出 0，不广播唤醒 |
| `--restore` | 恢复原生桌面图标并退出；不初始化 GPUI；若已有实例，先请求其恢复并退出，超时则直接恢复 |
| `--version` | 输出 `icon-nest <semver>` 到 stdout，退出 0 |
| `--help` / `-h` | 输出用法到 stdout，退出 0 |
| 其他参数 | 输出错误与用法到 stderr，退出 2 |

### 1.3 单实例与 IPC

- 互斥体名称：`Local\IconNest-<user>`，`<user>` 为当前用户 SID 的稳定哈希（或用户名），
  保证同一会话同一用户只有一个主实例。
- 隐藏 message-only 窗口类名：`IconNest.Ipc`；注册消息：
  - `WM_ICON_NEST_SHOW`：显示/置前托盘与分区（不打开设置窗口）。
  - `WM_ICON_NEST_RESTORE`：请求运行中的实例恢复原生桌面图标并正常退出。
- 第二实例通过 `PostMessageW(HWND_BROADCAST, message, 0, 0)` 或找到 `IconNest.Ipc`
  窗口后投递消息；不得强制结束已有实例。
- `--restore` 在已有实例运行时最多等待 5 秒读取 `takeover-session.json` 的 `restored`
  状态；超时后由当前进程直接恢复原生图标，避免依赖无响应的主进程。

### 1.4 退出码

| 退出码 | 含义 |
| --- | --- |
| `0` | 成功；或 `--restore` 时原生图标已恢复/无需恢复 |
| `1` | 运行失败（接管失败、恢复失败、布局无法保存等） |
| `2` | 参数无效 |

`--restore` 的 `1` 表示无法确认原生图标已恢复；此时不得修改用户“显示桌面图标”设置。

## 2. `icon-nest-guard.exe`

### 2.1 用法

```text
icon-nest-guard --watchdog --parent-pid <pid> [--session-file <path>]
icon-nest-guard --restore [--session-file <path>]
icon-nest-guard --version
icon-nest-guard --help
```

### 2.2 Watchdog 模式

1. 打开父进程句柄（`PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION`）；
   若进程已不存在，直接进入恢复判断。
2. 等待父进程退出（`WaitForSingleObject`）。
3. 读取会话文件（默认 `%LOCALAPPDATA%\IconNest\takeover-session.json`）：
   - `status` 为 `restored`：父进程已正常恢复，guard 退出 0，不再修改桌面。
   - `status` 为 `preparing` / `active` / `explorer_restarting` / `restoring` / `crashed` / `restore_failed`：执行恢复：
     恢复前写 `restoring`；若 `native_icons_were_visible = true`，显示桌面 `SysListView32`；
     若为 `false`，保持隐藏；随后把会话状态写为 `restored` 并退出 0。
   - 会话文件缺失或无法解析：只记录日志并退出 1，不擅自显示用户已关闭的图标。
4. 恢复失败时记录日志并退出 1；下次启动或 `--restore` 可重试。

### 2.3 Restore 模式

- 不链接 GPUI，不启动托盘或桌面画布。
- 读取会话文件：若不存在或状态为 `restored`，输出“无需恢复”并退出 0。
- 恢复前写 `restoring`；若 `native_icons_were_visible = true`，查找 `Progman`/`WorkerW` 下的
  `SHELLDLL_DefView` → `SysListView32` 并显示；若为 `false`，不显示。
- 成功后写回 `status = "restored"` 与 `updated_at_unix_ms`（接管结束时间），退出 0；失败时保留可重试标记
  （可写时更新为 `restore_failed`）并退出 1。
- 允许在 Explorer 尚未就绪时重试最多 5 秒（每 200ms 一次），仍失败则退出 1。

### 2.4 参数校验与退出码

- `--parent-pid` 必须为正整数；`--session-file` 必须是绝对路径且位于当前用户目录下；
  不满足时退出 2。
- `--watchdog` 与 `--restore` 互斥。
- 退出码：`0` 成功/无需恢复，`1` 恢复失败或会话不可读，`2` 参数无效。

## 3. 启动与退出时序

```text
icon-nest 启动
  → 单实例检查
  → 初始化日志与平台
  → 加载/校验 layout.json
  → 创建显示器画布与托盘
  → 写 takeover-session.json (preparing)
  → 启动 icon-nest-guard --watchdog --parent-pid <pid>
  → 记录原生图标可见性并隐藏 SysListView32
  → 写 takeover-session.json (active)
  → 进入 GPUI 事件循环

正常退出
  → 写 restoring
  → 显示原生图标（仅当原本可见）
  → 写 restored 与 updated_at_unix_ms（接管结束时间）
  → 通知 guard 退出
  → 退出 GPUI

系统注销/关机
  → 收到 WM_QUERYENDSESSION，返回 TRUE 放行
  → 收到 WM_ENDSESSION（wParam 非零时确认会话结束）
  → 写 restoring
  → 显示原生图标（仅当原本可见）
  → 写 restored 与 updated_at_unix_ms（接管结束时间）
  → 通知 guard 退出
```

`WM_ENDSESSION` 的 `wParam` 为零表示注销/关机被取消，此时不恢复并继续接管。
任何一步失败都必须恢复接管前的原生图标可见状态（`native_icons_were_visible`），
并向用户报告可执行的下一步。

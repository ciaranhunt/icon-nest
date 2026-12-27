# Implementation Plan: 桌面灵动岛

2026-12-26 · [需求](spec.md) · origin/main f43d6d9（本地 main 滞后）

## Summary

在现有桌面画布上增加可选胶囊与桌面菜单开关，复用 AppShell 全局清屏状态。每次渲染使用现有自由图标布局和分区矩形寻找最近的顶部空隙，缓存实际命中框。无定时器、额外枚举或新窗口。

## Technical Context

Rust stable 2024，GPUI 0.3.0，Windows 10 22H2 / 11 x64，schema v1。跨平台模型与 mock 测试、GNU Windows 构建、实机步骤见 [quickstart](quickstart.md)。每屏一个岛，计数 O(1)，顶部障碍排序 O(k log k)，只在启用时计算。

## Constitution Check

设计前后均通过，实机验证待执行。
I/IV 只读现有项目索引，保持文件和虚拟项目身份，避开可操作内容。
II/III 保留桌面层、托盘、守护进程、普通用户权限和恢复协议。001 已有桌面集成，未修改接管、枚举或 OLE，无新 spike。
V 纯模型负责定位，GPUI 使用现有窗口与主题，无新增 API 或依赖。
VI 默认关闭并复用原子保存、备份和故障回退，逻辑坐标随画布更新。

## Project Structure

### Documentation (this feature)

spec.md、research.md、data-model.md、contracts/island.md、quickstart.md、tasks.md 和 verification.md。

### Source Code (repository root)

crates/icon-nest-domain/src 的 model、commands、state 管理开关。crates/icon-nest-ui/src 的 island、menus、i18n、bridge、gpui_shell 和 overlay 负责显示、命中与交互。

## Complexity Tracking

无例外。沿用现有桌面窗口层级，避免全屏探测、额外焦点与跨屏状态同步机制。

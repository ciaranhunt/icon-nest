# 灵动岛验证记录

2026-12-26，Linux x86_64，Rust 1.100.1。工作树基线为本地跟踪的 origin/main f43d6d9。仓库无 AGENTS.md，沿用 Spec Kit 1.5.1 和章程 1.0.0。

## SDD 追踪

按 specify → clarify → plan → tasks → analyze → implement 执行。规格质量清单 4/4，既有桌面清屏与菜单可解释交互，无阻塞歧义。Spec Kit 路径、计划、任务模板及两次先决检查通过。实现前交叉检查覆盖 6/6 条功能需求、3/3 条成功标准和两个故事，无章程冲突。实现复查补充清屏时阻止选择和操作隐藏项目。任务 T001–T008 完成，T009 待实机。

| 范围 | 任务 | 自动证据 | Windows 验收 |
| --- | --- | --- | --- |
| FR-001、SC-001 | T002/003/007 | 旧布局、保存往返、幂等、分类撤销、菜单和托盘隔离 | 升级与重启 |
| FR-002/003、SC-002 | T004/005 | 空计数文案、三种缩放、重叠障碍和空间不足 | 多屏计数刷新与热插拔 |
| FR-004/005、SC-003 | T005/006 | 展开中心稳定、恢复提示、开关命令 | 十轮清屏、禁用恢复、键盘 |
| FR-006 | T006/008/009 | Windows 输入优先级测试通过交叉类型检查，既有 mock 和守护测试通过 | 焦点、全屏、拖放、恢复、安装更新 |

## 可复现命令

以下最终检查全部通过。首次预编译与源文件修改重叠，UI 引用了旧领域产物而失败，源文件稳定后重新构建通过。

```bash
export CARGO_PROFILE_DEV_DEBUG=0
cargo fmt --all --check
cargo test --workspace --locked --offline
cargo check --workspace --all-targets --locked --offline
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu --locked --offline -- -D warnings
cargo build --workspace --target x86_64-pc-windows-gnu --locked --offline
file target/x86_64-pc-windows-gnu/debug/icon-nest*.exe
git diff --check
```

Linux 共 75 项通过、0 失败，含新增 7 项。两个目标 Clippy 无警告。Windows GNU dev 主程序和守护程序均为 PE32+ x86-64。新增 Windows 专属输入优先级测试仅编译检查，未运行。未执行 MSVC Release、安装器或 Windows UI，未采集截图。[实机清单](quickstart.md) 含操作和预期结果。未修改安装、托盘、接管或更新实现。

## 0.1.6 发布复核

2026-12-27 重新获取 origin/main 和标签，基线 f43d6d9，上一版 v0.1.5。更新工作区及五个本地包版本后重新通过格式检查、75 项 Linux 测试和 Linux / Windows GNU 双目标 Clippy。Windows MSVC Release 及打包结果见 [标签工作流](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml?query=branch%3Av0.1.6) 和 [发布记录](https://github.com/ciaranhunt/icon-nest/releases/tag/v0.1.6)。自动烟测不覆盖 T009 实机清单。

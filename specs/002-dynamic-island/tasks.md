# Tasks — 桌面灵动岛

## Phase 1 Setup
- [x] T001 核对基线与章程，记录 specs/002-dynamic-island/research.md
## Phase 2 Foundational
- [x] T002 在 crates/icon-nest-domain/src/{model,commands,state}.rs 增加兼容开关与撤销保护 FR-001
## Phase 3 US1 P1 概况
独立检查开启、计数和位置，见 quickstart.md 第一、二项。
- [x] T003 [P] [US1] 在 crates/icon-nest-ui/src/{menus,i18n,bridge}.rs 接入桌面设置 FR-001
- [x] T004 [P] [US1] 在 crates/icon-nest-ui/src/island.rs 实现避让和尺寸测试 FR-002/003
- [x] T005 [US1] 在 crates/icon-nest-ui/src/gpui_shell/overlay.rs 绘制响应悬停的逐屏岛 FR-002/003/004
## Phase 4 US2 P2 清屏
独立检查切换及禁用恢复，见 quickstart.md 第三、四项。
- [x] T006 [US2] 在 crates/icon-nest-ui/src/gpui_shell.rs 及 gpui_shell/overlay.rs 接入清屏、输入优先级与禁用恢复 FR-004/005/006
## Phase 5 Polish
- [x] T007 在 crates/icon-nest-ui/tests/interaction_tests.rs 及领域测试验证开关兼容、菜单与布局 SC-001
- [x] T008 更新 README.md 和 specs/002-dynamic-island/verification.md，执行本机测试与 Windows 交叉构建 SC-001/002/003
- [ ] T009 在 Windows 按 specs/002-dynamic-island/quickstart.md 验收 SC-001/002/003
## Dependencies & Execution Order
T001 → T002 → T003 与 T004 可并行 → T005（MVP）→ T006 → T007–T009。先验证显示，再验证清屏及回归。

# 调研与澄清

- README 和 AppShell::toggle_desktop_content_hidden 已定义临时清屏，托盘隐藏会恢复原生层。选择前者，可在原画布恢复。现有语义可解决本次范围，未留阻塞问题。
- 选择 desktop_blank_menu，与启动设置同入口。沿用 AppSettings 的 serde(default) 和 dirty 保存。分类撤销会恢复整个旧布局，需要保留当前开关。
- 复用 OverlayView 当前逻辑坐标和鼠标捕获。独立置顶窗口可能遮挡全屏应用，固定居中会盖住图标。预留展开宽度，选择最近空隙，避免悬停时跳位。
- 计数取 state.items 的唯一键数量，避免重复枚举和跨屏重复计算。视觉采用现有深色半透明底、强调色和高对比回退。

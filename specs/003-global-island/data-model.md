# 数据与状态

| 字段 | 生命周期与约束 |
| --- | --- |
| AppSettings.dynamic_island_enabled | 延续 v1 的布尔值，缺失默认为 false。禁用时解除清屏，关闭独立窗口。 |
| AppSettings.purpose_overrides | v1 内可选的字符串映射，默认空。解析路径优先于显示名，精确匹配。值为办公、开发、浏览器、通讯、影音、游戏或保留原位，未知值也保留原位。撤销分类保留当前设置。 |
| DesktopItem.shortcut_target / product_name | 运行时属性，缺失时为空串。不会写入布局。 |
| Live.timer / clock | 会话共享的单调时钟截止时间与显示值。空闲 → 五分钟倒计时 → 到期等待确认，点击结束或禁用恢复空闲。 |
| Live.media / channel | 单一媒体工作线程通过有界通道发布标题、播放状态和按钮能力。未授权或无会话时为空。禁用后丢弃通道，不保存媒体信息。 |
| Island.progress / expanded | 每屏独立，0 至 1 映射紧凑和展开。用户点击反转方向，计时到期触发一次展开。 |

# 数据模型

- AppSettings.dynamic_island_enabled 为布尔值，缺省 false，沿用 schema v1。仅变化时标脏，撤销分类保留当前值。
- AppShell.desktop_content_hidden 为会话布尔值，初始 false。左击和空白双击切换，禁用岛时恢复 false。
- OverlayView 缓存本帧可选逻辑矩形，指针悬停只影响本屏。禁用或没有位置时清除。项目数由全局索引推导，不写入磁盘。

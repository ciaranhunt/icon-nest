# 调研与取舍

## 启动路径

1. 已发布 v0.1.6 ZIP 内的 icon-nest.exe 经 x86_64-w64-mingw32-objdump -p 检查为 Subsystem 3 (Windows CUI)。旧修复 3e5fb86 在参数解析后通过 GetConsoleWindow 和 ShowWindow 隐藏已有控制台。操作系统创建控制台发生在 main 之前，仍可能闪窗。
2. packaging/icon-nest.iss 的完成页和开始菜单直接运行 icon-nest.exe，windows/startup.rs 写入 HKCU Run 的带引号绝对路径和 --autostart。均未经过 cmd、PowerShell 或启动脚本。
3. windows/takeover.rs 启动同目录 guard 时已有 CREATE_NO_WINDOW。保留该标志。upgrade_fixture 仅供 CI，生产启动链没有这个子进程。
4. 两个 exe 使用 Windows GUI 子系统。版本和帮助命令保留重定向管道，未继承输出时仅尝试附加已有终端。CI 使用 ProcessStartInfo 显式等待与读取版本号，避免 PowerShell 过早关闭 GUI 程序输出管道。

## 本地用途信号

使用 Shell IShellItem2 查询快捷方式目标、产品名称及文件描述，限定固定盘路径，沿用带超时的 STA 工作队列。无需启动、解析命令行参数或修复快捷方式。命中规则和覆盖表示例见 README。多义和未命中保留原位。用户可锁定分区，覆盖表与布局一起备份。

## 覆盖与媒体

桌面画布强制位于 HWND_BOTTOM，直接置顶会拦截整个工作区。每屏独立顶层窗口通过 SetWindowRgn 裁剪，兼顾动画和输入，WM_MOUSEACTIVATE 覆盖 GPUI 默认激活策略。全局指当前用户会话，未安装 Windows 服务。GSMTC 读取系统当前会话，控制仅限提供的能力，当前不提供会话选择。每屏共享计时和媒体，切换显示器时重建视图。

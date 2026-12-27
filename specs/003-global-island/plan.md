# Implementation Plan
## Summary
Rust 2024，Windows 10/11 x64。按 US1–4 交付，独立私有开发分支执行 Windows CI，不打标签。
## Technical Context
主程序和 guard 使用 GUI subsystem。平台 crate 使用现有 windows 0.62.2 Shell 属性、非激活置顶 HWND 和 WinRT GSMTC。GPUI 新建每屏独立小窗口，使用裁剪区限制命中，按需动画。媒体在独立线程限频查询，关闭通道退出。分类复用枚举线程，纯规则与计时可在 Linux 测试。
## Constitution Check
I–IV 不动文件、接管、用户权限和 Shell 身份。V 沿用平台边界，新增 Windows 特性用于目标属性、媒体控制与焦点隔离。VI 兼容 v1 和原保存与恢复链。手工验收见 quickstart.md。
## Project Structure
domain 规则，platform 窗口和媒体，ui 交互，app/guard 入口，packaging 烟测。

# 003 验证记录

2026-12-27，基线 origin/main fb7ac77，功能 f66f14b，验证修复 8354387。以下开发分支验证使用 0.1.6 版本号。正式发布版本为 0.1.7。

## 自动验证

- 本地 Linux，CARGO_PROFILE_DEV_DEBUG=0。cargo fmt --all --check、cargo test --workspace --locked --offline（75 通过）、cargo clippy --workspace --all-targets --locked --offline -- -D warnings 通过。Clippy 同样通过 x86_64-pc-windows-gnu。cargo build --workspace --locked --offline --target x86_64-pc-windows-gnu 成功。objdump -p 检查主程序及 guard 均为 Windows GUI (2)。v0.1.6 已发布 ZIP 的主程序为 Windows CUI (3)。
- [首次 Windows 运行](https://github.com/ciaranhunt/icon-nest/actions/runs/52069246832) 通过原生测试和编译，版本检查遇到 Windows 错误 232。PowerShell 的直接调用在 GUI 程序输出前关闭管道。改为显式重定向并等待进程，保留退出码、版本一致性检查，超时 15 秒。
- [开发分支 Windows 复验](https://github.com/ciaranhunt/icon-nest/actions/runs/52070430625) 通过。windows-2022、x86_64-pc-windows-msvc、Release 工作区 84 项通过。另执行虚拟项目菜单检查。原生测试建立真实快捷方式并验证目标及非空产品属性，创建临时 HWND 验证置顶、工具窗、非激活消息和展开前后区域。
- CI 创建 Setup、ZIP，检查主程序和守护程序的 PE 子系统、哈希与版本。安装、重装、锁占用阻止替换、无同意拒绝升级、授权退出、恢复标记、卸载及布局哈希检查通过。运行升级场景使用替代主程序和真实 IPC、guard。
- [私有开发构建 31](https://github.com/ciaranhunt/icon-nest/actions/runs/52070430625/artifacts/17960970640) 预计 2027-01-10 06:52 UTC 到期。与正式版同名，请按构建号及 SHA-256 区分。

```text
c3e4b2eaef5bcbfa1dbd949824d54057b2e587267083cb4f29360ff8169a7404  icon-nest-0.1.6-windows-x64-setup.exe
004bfdcffd01fb341ebd432e971be6dc170f9c178fd943f0747855276ccaf6f3  icon-nest-0.1.6-windows-x64.zip
```

## 实机待验

T001–T006 已完成。[T007 清单](quickstart.md) 尚待真实 Windows 桌面执行。未目视安装后启动和登录黑窗，未验证真实 GPUI 画面、最大化应用持续键入、混合 DPI 热插拔、跨应用拖放、播放器能力与权限、强杀及 Explorer 重启、真实用户升级交互。未生成或下载音乐。系统安全桌面、独占全屏及竞争置顶窗口可能遮挡岛。

## 0.1.7 发布追踪

版本更新仅涉及工作区和五个本地包。正式包以 [v0.1.7 发布页](https://github.com/ciaranhunt/icon-nest/releases/tag/v0.1.7) 的构建提交、附件及 SHA-256 为准。[标签工作流](https://github.com/ciaranhunt/icon-nest/actions/workflows/windows.yml?query=branch%3Av0.1.7) 重新执行 Windows MSVC Release、原生测试、安装与升级烟测。T007 保留为待验。

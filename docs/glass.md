# Icon Nest 分区材质验收

![深浅合成壁纸上的分区、悬停与高对比度折叠态，浏览器示意](glass-preview.png)

这张图由浏览器绘制，使用合成背景和占位图标。运行 `cargo run --locked -q -p icon-nest-ui --example glass_preview > preview.html` 可生成相同的示意页面，预览视口为 960 × 553。示例复用分区的 Rust 配色、透明度、文字衬底和圆角计算。排版、抗锯齿和阴影由 CSS 近似，无法验证 GPUI、D3D11 或桌面窗口合成。

## 实现边界

参考 [WWDC25 Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) 与 [Materials](https://developer.apple.com/design/human-interface-guidelines/materials) 的层级原则。分区共用一层透色表面，控件悬停即时改变亮度，菜单和外观面板加深底色。没有循环动画、跟随指针的位移或额外刷新定时器。高对比度开启后，下次重绘会切换分区和浮层面板的实色背景。

每台显示器共用一个透明 GPUI 窗口。GPUI 0.3 的 Windows 后端在整个 HWND 上设置模糊或 Mica，分区只是一组绘制元素。这里保留 Transparent，交给 Windows 合成下方画面。壁纸颜色能透过表面，图案不会发生折射、位移或模糊。应用没有获取背景纹理，也不采集、存储或上传桌面画面。文字衬底按用户配色和最亮或最暗可能背景计算。单元测试覆盖合成背景下静止及悬停时的标签对比度，不能替代实机测量。

## Windows x64 复验

使用当前开发分支 Windows CI 的 Actions 构件，解压后将两个 exe 保持在同一目录。也可在安装 MSVC v143、Windows SDK 和 stable Rust 的 Windows 10/11 上运行以下 PowerShell 命令。

```powershell
$env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-msvc'
$env:GPUI_FXC_PATH = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\fxc.exe" | Sort-Object FullName -Descending | Select-Object -First 1).FullName
cargo test --workspace --locked --release
cargo build --locked --release -p icon-nest-app -p icon-nest-guard --bins
Set-Location target\x86_64-pc-windows-msvc\release
.\icon-nest.exe --version
.\icon-nest-guard.exe --version
.\icon-nest.exe
```

在测试账户中用肉眼检查以下行为，无需录屏。Linux 交叉调试构建默认嵌入空着色器，仅用于编译和链接验证。

1. 用明暗分界清晰的测试壁纸，分区透明度设为 40%，将分区拖过分界。应看到分界线连续穿过分区，外部桌面保持原样。切换壁纸并确认透色随之更新。改为 90% 后底图应更弱。
2. 测试浅色和深色自定义 RGB、0 和 24 圆角、折叠和展开、空分区、长文件名、重命名输入及外观取消。开启系统对比度主题和关闭动画，检查字形、焦点、悬停、拖放有效与无效边框。
3. 在 100%、150%、200% 和混合 DPI 下复验移动、缩放、锁定、滚动、跨区及 Explorer 拖放、铺满与左对齐。检查空白处和隐藏时的点击穿透行为与基线一致。退出重开后核对布局与外观。
4. 检查托盘退出、桌面图标恢复和普通应用遮挡。必要时运行 `.\icon-nest.exe --restore`。

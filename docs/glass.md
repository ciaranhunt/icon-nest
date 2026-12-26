# Icon Nest 分区玻璃材质

![深浅合成背景下的折射、降级和高对比度](glass-preview.png)

运行 `cargo run --locked -q -p icon-nest-ui --example glass_preview > preview.html`，以 960 × 676 视口查看。示例在 Rust 中调用与应用相同的 `Glass::pixel`，用合成色带模拟已模糊的壁纸。浏览器负责显示像素、裁剪和排版。图片用于对比材质，Windows 合成和输入需单独验收。

## 窗口和库的选择

项目锁定 `gpui` 和 `gpui_platform` 0.3.0，以及 `windows` 0.62.2。每台显示器的工作区共用一个透明 GPUI PopUp。平台层把无边框顶层窗口放在 HWND_BOTTOM。WorkerW 或 Progman 用于查找原生图标列表，画布没有通过 SetParent 嵌入它们。每个分区在同一场景内绘制，没有独立 HWND。

| 方案 | 核查结果 |
| --- | --- |
| [window-vibrancy 0.9.0](https://docs.rs/window-vibrancy/0.9.0/window_vibrancy/fn.apply_acrylic.html) | [发布源码](https://docs.rs/crate/window-vibrancy/0.9.0/source/src/windows.rs) 在 build 22523 起尝试 DWM，早期系统走旧 Accent API。文档的移动和缩放性能警告针对旧路径。分区拖动只改变绘制几何，所以警告不能直接证明本应用会卡顿。两条路径都传入整个 HWND。 |
| [GPUI Windows 0.3.0](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/src/window.rs) | Blurred 仍用旧 Accent 状态 4，Transparent 用状态 2。D3D11 默认启用 DirectComposition 和 WS_EX_NOREDIRECTIONBITMAP。[上游问题 221](https://github.com/zed-industries/gpui/issues/221) 报告旧 Acrylic 在提交合成表面后消失。项目具备相关条件，本次未在真机复现。 |
| [DWM Desktop Acrylic](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type) | 官方最低版本为 Windows 11 build 22621。现有 windows crate 可启用 Dwm 模块调用 DWMSBT_TRANSIENTWINDOW。其作用范围覆盖整个 HWND，连空白桌面也会磨砂，无法按分区限定。 |
| [Windows Composition](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush) 和自定义着色器 | 需要能取得背景和控制合成树、裁剪、层序及设备恢复。当前 GPUI Windows 渲染器自己维护交换链。另建特效窗口还需同步显示隐藏、定位和输入穿透。[egui_glass](https://docs.rs/egui_glass/0.2.0/egui_glass/) 依赖 egui-wgpu 回调，无法直接装进 GPUI 的 D3D11 场景。 |

因此保留透明窗口和现有命中逻辑，使用分区材质贴图。没有新增依赖、全屏模糊、辅助窗口或网页运行时。

## 数据来源和降级

- 通过 [IDesktopWallpaper::GetWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getwallpaper) 读取各屏共用的静态壁纸，仅支持固定盘上的 JPEG、PNG、BMP 和[填充或拉伸](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-desktop_wallpaper_position)。后台解码限制为文件 48 MiB、每边 8192 像素、解码分配预算 144 MiB。应用内只缓存最长边 1024 像素的模糊缩略图及分区材质，不截屏、不保存或上传壁纸。
- 按显示器物理边界、任务栏偏移和 DPI 计算坐标。沿圆角矩形的法线向内偏移样本，在中心保持对齐。颜色与用户设置的透明度共同决定混合比例，保留部分桌面透色。只有静态壁纸参与折射，桌面图标、其他窗口、动态壁纸和重叠分区不会被实时折射。
- 每个分区保留一张最大 384 × 384 的贴图，在位置、大小、光照状态或壁纸变化时重算。GPUI 在原始显示分辨率下按圆角裁剪贴图。壁纸更换通过 WM_SETTINGCHANGE 通知刷新，第三方动态背景可能仍返回系统底图。
- 分屏不同壁纸、幻灯片、非支持布局、不可读文件或解码失败时，保留同样的透明色调、方向高光和文字衬底。高对比度使用纯黑白，不采样。没有外描边，也没有持续动画。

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

1. 用明暗分界清晰的测试壁纸，分区透明度设为 40%，将分区拖过分界。使用填充模式的本地 PNG，检查分界线在分区边缘弯曲、中心位置对齐，外部桌面保持原样。切换到平铺模式，检查界面回到透色高光。切回填充模式。切换壁纸并确认透色随之更新。改为 90% 后底图应更弱。
2. 测试浅色和深色自定义 RGB、0 和 24 圆角、折叠和展开、空分区、长文件名、重命名输入及外观取消。开启系统对比度主题和关闭动画，检查字形、焦点、悬停、拖放有效与无效指示条。
3. 在 100%、150%、200% 和混合 DPI 下复验移动、缩放、锁定、滚动、跨区及 Explorer 拖放、铺满与左对齐。分别拖动上边缘、下边缘和顶栏，确认相对边锚定、位置和高度。直接双击未选中的图标打开，双击分区空白不隐藏，双击桌面空白隐藏和恢复。退出重开后核对布局与外观。
4. 检查托盘退出、桌面图标恢复和普通应用遮挡。必要时运行 `.\icon-nest.exe --restore`。

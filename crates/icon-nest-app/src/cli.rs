//! CLI parsing extracted so it can be tested without launching a desktop UI.

use std::ffi::OsString;

/// Version shown by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Main program operating mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Normal,
    Autostart,
    Restore,
    Version,
    Help,
}

/// Parse command-line arguments according to `contracts/cli.md`.
pub fn parse_args<I>(args: I) -> Result<AppMode, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter().skip(1);
    let Some(first) = args.next() else {
        return Ok(AppMode::Normal);
    };
    if args.next().is_some() {
        return Err(CliError::InvalidArguments("只允许指定一个参数".to_owned()));
    }
    match first.to_str() {
        Some("--autostart") => Ok(AppMode::Autostart),
        Some("--restore") => Ok(AppMode::Restore),
        Some("--version") => Ok(AppMode::Version),
        Some("--help" | "-h") => Ok(AppMode::Help),
        Some(other) => Err(CliError::InvalidArguments(format!("未知参数：{other}"))),
        None => Err(CliError::InvalidArguments(
            "参数不是有效的 UTF-8 字符串".to_owned(),
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    InvalidArguments(String),
}

#[must_use]
pub fn usage() -> &'static str {
    "用法：icon-nest [--restore] [--autostart] [--version] [--help]\n\n\
     模式：\n\
       （无参数）       启动桌面分区应用（单实例）\n\
       --autostart      开机启动模式，不打开设置窗口\n\
       --restore        恢复原生桌面图标并退出，不初始化 GPUI\n\
       --version        输出版本并退出\n\
       --help, -h       显示本帮助并退出\n"
}

#[must_use]
pub fn version_line() -> String {
    format!("icon-nest {VERSION}")
}

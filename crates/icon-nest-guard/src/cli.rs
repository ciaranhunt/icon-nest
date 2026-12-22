use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// Guard version output.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Guard operating mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardMode {
    Watchdog {
        parent_pid: u32,
        session_file: PathBuf,
    },
    Restore {
        session_file: PathBuf,
    },
    Version,
    Help,
}

/// CLI parsing errors for the guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardCliError {
    InvalidArguments(String),
}

/// Parse guard arguments according to `contracts/cli.md` section 2.
pub fn parse_args<I>(args: I) -> Result<GuardMode, GuardCliError>
where
    I: IntoIterator<Item = OsString>,
{
    let args: Vec<OsString> = args.into_iter().skip(1).collect();
    if args.is_empty() {
        return Err(GuardCliError::InvalidArguments(
            "缺少 --watchdog 或 --restore".to_owned(),
        ));
    }

    let mut watchdog = false;
    let mut restore = false;
    let mut parent_pid: Option<u32> = None;
    let mut session_file: Option<PathBuf> = None;
    let mut version = false;
    let mut help = false;

    let mut index = 0;
    while index < args.len() {
        let argument = args[index].to_str().ok_or_else(|| {
            GuardCliError::InvalidArguments("参数不是有效的 UTF-8 字符串".to_owned())
        })?;
        match argument {
            "--watchdog" => {
                if watchdog {
                    return Err(GuardCliError::InvalidArguments(
                        "--watchdog 不能重复指定".to_owned(),
                    ));
                }
                watchdog = true;
            }
            "--restore" => {
                if restore {
                    return Err(GuardCliError::InvalidArguments(
                        "--restore 不能重复指定".to_owned(),
                    ));
                }
                restore = true;
            }
            "--parent-pid" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    GuardCliError::InvalidArguments("--parent-pid 缺少数值".to_owned())
                })?;
                let value = value.to_str().ok_or_else(|| {
                    GuardCliError::InvalidArguments("--parent-pid 必须是正整数".to_owned())
                })?;
                let parsed = value.parse::<u32>().map_err(|_| {
                    GuardCliError::InvalidArguments("--parent-pid 必须是正整数".to_owned())
                })?;
                if parsed == 0 {
                    return Err(GuardCliError::InvalidArguments(
                        "--parent-pid 必须大于 0".to_owned(),
                    ));
                }
                parent_pid = Some(parsed);
            }
            "--session-file" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    GuardCliError::InvalidArguments("--session-file 缺少路径".to_owned())
                })?;
                let path = PathBuf::from(value);
                validate_session_file_path(&path)?;
                session_file = Some(path);
            }
            "--version" => version = true,
            "--help" | "-h" => help = true,
            other => {
                return Err(GuardCliError::InvalidArguments(format!(
                    "未知参数：{other}"
                )));
            }
        }
        index += 1;
    }

    if help {
        return Ok(GuardMode::Help);
    }
    if version {
        return Ok(GuardMode::Version);
    }
    if watchdog && restore {
        return Err(GuardCliError::InvalidArguments(
            "--watchdog 与 --restore 互斥".to_owned(),
        ));
    }

    let session_file = match session_file {
        Some(path) => path,
        None => icon_nest_domain::default_session_path().ok_or_else(|| {
            GuardCliError::InvalidArguments("无法确定当前用户的会话文件目录".to_owned())
        })?,
    };

    if watchdog {
        let parent_pid = parent_pid.ok_or_else(|| {
            GuardCliError::InvalidArguments("--watchdog 需要 --parent-pid".to_owned())
        })?;
        Ok(GuardMode::Watchdog {
            parent_pid,
            session_file,
        })
    } else if restore {
        if parent_pid.is_some() {
            return Err(GuardCliError::InvalidArguments(
                "--parent-pid 仅用于 --watchdog".to_owned(),
            ));
        }
        Ok(GuardMode::Restore { session_file })
    } else {
        Err(GuardCliError::InvalidArguments(
            "必须指定 --watchdog 或 --restore".to_owned(),
        ))
    }
}

fn validate_session_file_path(path: &Path) -> Result<(), GuardCliError> {
    if !path.is_absolute() {
        return Err(GuardCliError::InvalidArguments(
            "--session-file 必须是绝对路径".to_owned(),
        ));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(GuardCliError::InvalidArguments(
            "--session-file 不得包含 ..".to_owned(),
        ));
    }
    let user_root = current_user_root()
        .ok_or_else(|| GuardCliError::InvalidArguments("无法确定当前用户目录".to_owned()))?;
    if !path.starts_with(&user_root) {
        return Err(GuardCliError::InvalidArguments(
            "--session-file 必须位于当前用户目录下".to_owned(),
        ));
    }
    Ok(())
}

fn current_user_root() -> Option<PathBuf> {
    for key in ["USERPROFILE", "HOME"] {
        if let Some(value) = std::env::var_os(key)
            && !value.is_empty()
        {
            return Some(PathBuf::from(value));
        }
    }
    icon_nest_domain::default_session_path().and_then(|path| path.parent().map(Path::to_path_buf))
}

#[must_use]
pub fn usage() -> &'static str {
    "用法：\n\
       icon-nest-guard --watchdog --parent-pid <pid> [--session-file <path>]\n\
       icon-nest-guard --restore [--session-file <path>]\n\
       icon-nest-guard --version\n\
       icon-nest-guard --help\n"
}

#[must_use]
pub fn version_line() -> String {
    format!("icon-nest-guard {VERSION}")
}

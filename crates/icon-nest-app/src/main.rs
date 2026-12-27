#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Write;
use std::process::ExitCode;

use icon_nest_app::cli::{AppMode, CliError, parse_args, usage, version_line};

#[cfg(target_os = "windows")]
use std::path::Path;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use icon_nest_app::restore::{restore_without_ui, session_status_for_restore};
#[cfg(target_os = "windows")]
use icon_nest_domain::{LayoutStore, TakeoverStatus, default_layout_path, default_session_path};
#[cfg(target_os = "windows")]
use icon_nest_platform::{
    SingleInstanceGuard, SingleInstanceOutcome, acquire_single_instance, broadcast_restore,
    broadcast_show, diagnostics::Failure, native_host,
};
#[cfg(target_os = "windows")]
use icon_nest_ui::LaunchOutcome;

#[cfg(target_os = "windows")]
const RESTORE_TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(target_os = "windows")]
const RESTORE_POLL_INTERVAL: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    match parse_args(args) {
        Ok(AppMode::Help) => {
            icon_nest_platform::prepare_cli_output();
            let _ = std::io::stdout().write_all(usage().as_bytes());
            ExitCode::SUCCESS
        }
        Ok(AppMode::Version) => {
            icon_nest_platform::prepare_cli_output();
            let _ = writeln!(std::io::stdout(), "{}", version_line());
            ExitCode::SUCCESS
        }
        Ok(AppMode::Restore) => {
            icon_nest_platform::prepare_cli_output();
            run_restore()
        }
        Ok(AppMode::Normal) => run_application(false),
        Ok(AppMode::Autostart) => run_application(true),
        Err(CliError::InvalidArguments(message)) => {
            eprintln!("错误：{message}\n\n{}", usage());
            ExitCode::from(2)
        }
    }
}

#[cfg(target_os = "windows")]
fn run_restore() -> ExitCode {
    match acquire_single_instance() {
        Ok(SingleInstanceOutcome::AlreadyRunning) => {
            let session_path = default_session_path();
            if request_running_instance_restore(session_path.as_deref()) {
                println!("原生桌面图标已恢复");
                ExitCode::SUCCESS
            } else {
                restore_native_now(session_path.as_deref())
            }
        }
        Ok(SingleInstanceOutcome::Primary(guard)) => {
            let session_path = default_session_path();
            let exit_code = restore_native_now(session_path.as_deref());
            drop(guard);
            exit_code
        }
        Err(error) => {
            Failure::Restore.record();
            eprintln!("恢复失败：{error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(target_os = "windows")]
fn request_running_instance_restore(session_path: Option<&Path>) -> bool {
    let deadline = Instant::now() + RESTORE_TIMEOUT;
    let mut message_posted = false;
    loop {
        if !message_posted {
            message_posted = broadcast_restore();
        }
        if message_posted
            && session_path.is_some_and(|path| {
                matches!(
                    session_status_for_restore(path),
                    Ok(Some(TakeoverStatus::Restored))
                )
            })
        {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep(RESTORE_POLL_INTERVAL.min(deadline - now));
    }
}

#[cfg(target_os = "windows")]
fn restore_native_now(session_path: Option<&Path>) -> ExitCode {
    let host = native_host();
    match restore_without_ui(host.as_ref(), session_path) {
        Ok(result) => {
            use icon_nest_platform::RestoreResult;

            match result {
                RestoreResult::NothingToRestore => println!("无需恢复"),
                RestoreResult::Restored | RestoreResult::AlreadyRestored => {
                    println!("原生桌面图标已恢复");
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            Failure::Restore.record();
            eprintln!("恢复失败：{error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(target_os = "windows")]
fn run_application(autostart: bool) -> ExitCode {
    match acquire_single_instance() {
        Ok(SingleInstanceOutcome::AlreadyRunning) => {
            if !autostart {
                let _ = broadcast_show();
            }
            ExitCode::SUCCESS
        }
        Ok(SingleInstanceOutcome::Primary(guard)) => run_primary_application(&guard),
        Err(error) => {
            Failure::Startup.record();
            eprintln!("启动失败：无法建立单实例锁：{error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(target_os = "windows")]
fn run_primary_application(_guard: &SingleInstanceGuard) -> ExitCode {
    // Recovery must precede fallible layout parsing, display discovery and
    // GPUI startup. A failed launch must not strand a previous hidden desktop.
    let host = native_host();
    if let Err(error) = host.restore_native_desktop() {
        Failure::Startup.record();
        eprintln!("启动失败：无法恢复上次桌面会话：{error}");
        return ExitCode::from(1);
    }
    let Some(layout_path) = default_layout_path() else {
        Failure::Startup.record();
        eprintln!("启动失败：无法确定用户配置目录");
        return ExitCode::from(1);
    };
    let layout_store = LayoutStore::new(layout_path);
    let loaded = match layout_store.load() {
        Ok(loaded) => loaded,
        Err(error) => {
            Failure::LayoutLoad.record();
            eprintln!("启动失败：无法加载布局：{error}");
            return ExitCode::from(1);
        }
    };

    match icon_nest_ui::gpui_shell::run(loaded, layout_store, host) {
        LaunchOutcome::Exited => ExitCode::SUCCESS,
        LaunchOutcome::NoWindowDesktopUnavailable(message) => {
            Failure::Startup.record();
            eprintln!("启动失败：{message}");
            ExitCode::from(1)
        }
        LaunchOutcome::Fatal(message) => {
            Failure::Runtime.record();
            eprintln!("运行失败：{message}");
            ExitCode::from(1)
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn run_restore() -> ExitCode {
    unsupported_platform()
}

#[cfg(not(target_os = "windows"))]
fn run_application(_autostart: bool) -> ExitCode {
    unsupported_platform()
}

#[cfg(not(target_os = "windows"))]
fn unsupported_platform() -> ExitCode {
    eprintln!("Icon Nest 仅支持 Windows 10 22H2 或更高版本");
    ExitCode::from(1)
}

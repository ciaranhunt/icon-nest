#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

use icon_nest_guard::{
    GuardMode, RestorePolicy, parse_args, restore_from_session_file, run_watchdog, usage,
    version_line,
};
use icon_nest_platform::native_host;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let mode = match parse_args(args) {
        Ok(mode) => mode,
        Err(error) => {
            eprintln!("错误：{error:?}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };

    match mode {
        GuardMode::Help => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        GuardMode::Version => {
            println!("{}", version_line());
            ExitCode::SUCCESS
        }
        GuardMode::Restore { session_file } => {
            let host = native_host();
            run_restore(&*host, &session_file)
        }
        GuardMode::Watchdog {
            parent_pid,
            session_file,
        } => {
            let host = native_host();
            match run_watchdog(&*host, parent_pid, &session_file, RestorePolicy::default()) {
                Ok(outcome) => {
                    println!("{outcome:?}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    icon_nest_platform::diagnostics::Failure::Watchdog.record();
                    eprintln!("恢复失败：{error}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

fn run_restore(host: &dyn icon_nest_platform::DesktopHost, session_file: &Path) -> ExitCode {
    match restore_from_session_file(host, session_file, RestorePolicy::default()) {
        Ok(outcome) => {
            println!("{outcome:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            icon_nest_platform::diagnostics::Failure::Restore.record();
            eprintln!("恢复失败：{error}");
            ExitCode::from(1)
        }
    }
}

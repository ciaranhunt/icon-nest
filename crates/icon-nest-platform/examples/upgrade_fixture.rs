//! Windows CI only. Exercise production IPC and the installed watchdog without
//! taking over the runner's desktop or starting a GPU session.
#[cfg(windows)]
fn main() {
    use icon_nest_domain::{TakeoverSession, TakeoverSessionStore, TakeoverStatus, now_unix_ms};
    use icon_nest_platform::{
        IpcMessage, IpcServer, SingleInstanceOutcome, acquire_single_instance,
    };
    let SingleInstanceOutcome::Primary(_instance) = acquire_single_instance().unwrap() else {
        panic!("expected clean profile");
    };
    let server = IpcServer::start().unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
    let marker = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap())
        .join("upgrade-session.json");
    let store = TakeoverSessionStore::new(&marker);
    let pid = std::process::id();
    let mut session = TakeoverSession::new(pid, true, now_unix_ms());
    session.status = TakeoverStatus::Active;
    store.save(&session).unwrap();
    let mut guard = std::process::Command::new(
        std::env::current_exe()
            .unwrap()
            .with_file_name("icon-nest-guard.exe"),
    )
    .args([
        "--watchdog",
        "--parent-pid",
        &pid.to_string(),
        "--session-file",
    ])
    .arg(marker)
    .spawn()
    .unwrap();
    std::fs::write(dir.join("upgrade-ready"), guard.id().to_string()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut requested = false;
    while std::time::Instant::now() < deadline {
        if let Ok(IpcMessage::Restore) = server.receiver().try_recv() {
            requested = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(guard.try_wait().unwrap().is_none());
    session.status = TakeoverStatus::Restored;
    store.save(&session).unwrap();
    assert!(requested, "no graceful exit message");
    // Leave guard alive across process exit, as in the real takeover lifecycle.
}

#[cfg(not(windows))]
fn main() {}

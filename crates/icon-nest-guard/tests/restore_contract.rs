use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use icon_nest_domain::{TakeoverSession, TakeoverSessionStore, TakeoverStatus};
use icon_nest_guard::{
    GuardMode, GuardRestoreOutcome, RestorePolicy, parse_args, restore_from_session_file,
};
use icon_nest_platform::{MockDesktopHost, PlatformError, RestoreResult, mock::MockErrors};

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn temp_session_file(label: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "icon-nest-guard-{label}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let file = root.join("takeover-session.json");
    (root, file)
}

fn session(status: TakeoverStatus, native_visible: bool) -> TakeoverSession {
    let mut session = TakeoverSession::new(1234, native_visible, 1000);
    session.status = status;
    session.updated_at_unix_ms = 1000;
    session
}

#[test]
fn cli_parses_watchdog_restore_version_and_help() {
    let user_root = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let file = user_root.join("icon-nest-test-session.json");
    let file_str = file.to_str().unwrap();

    assert_eq!(
        parse_args(args(&[
            "icon-nest-guard",
            "--watchdog",
            "--parent-pid",
            "42",
            "--session-file",
            file_str
        ]))
        .unwrap(),
        GuardMode::Watchdog {
            parent_pid: 42,
            session_file: file.clone(),
        }
    );
    assert_eq!(
        parse_args(args(&[
            "icon-nest-guard",
            "--restore",
            "--session-file",
            file_str
        ]))
        .unwrap(),
        GuardMode::Restore { session_file: file }
    );
    assert_eq!(
        parse_args(args(&["icon-nest-guard", "--version"])).unwrap(),
        GuardMode::Version
    );
    assert_eq!(
        parse_args(args(&["icon-nest-guard", "--help"])).unwrap(),
        GuardMode::Help
    );
}

#[test]
fn cli_rejects_invalid_arguments() {
    for invalid in [
        vec!["icon-nest-guard"],
        vec!["icon-nest-guard", "--watchdog", "--restore"],
        vec!["icon-nest-guard", "--watchdog"],
        vec!["icon-nest-guard", "--watchdog", "--parent-pid", "0"],
        vec!["icon-nest-guard", "--watchdog", "--parent-pid", "-1"],
        vec!["icon-nest-guard", "--restore", "--parent-pid", "12"],
        vec![
            "icon-nest-guard",
            "--restore",
            "--session-file",
            "relative.json",
        ],
        vec!["icon-nest-guard", "--unknown"],
    ] {
        assert!(
            parse_args(args(&invalid)).is_err(),
            "expected rejection for {invalid:?}"
        );
    }
}

#[test]
fn restore_skips_missing_and_already_restored_sessions() {
    let (root, file) = temp_session_file("skip");
    let host = MockDesktopHost::new();
    let policy = RestorePolicy {
        attempts: 1,
        delay: Duration::ZERO,
    };

    assert_eq!(
        restore_from_session_file(&host, &file, policy).unwrap(),
        GuardRestoreOutcome::NoSession
    );
    TakeoverSessionStore::new(&file)
        .save(&session(TakeoverStatus::Restored, true))
        .unwrap();
    assert_eq!(
        restore_from_session_file(&host, &file, policy).unwrap(),
        GuardRestoreOutcome::AlreadyRestored
    );
    assert!(host.calls().is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restore_writes_restoring_then_restored_for_active_session() {
    let (root, file) = temp_session_file("active");
    let host = MockDesktopHost::new();
    let store = TakeoverSessionStore::new(&file);
    store.save(&session(TakeoverStatus::Active, true)).unwrap();

    let outcome = restore_from_session_file(
        &host,
        &file,
        RestorePolicy {
            attempts: 1,
            delay: Duration::ZERO,
        },
    )
    .unwrap();
    assert_eq!(
        outcome,
        GuardRestoreOutcome::Restored(RestoreResult::Restored)
    );
    let final_session = store.load().unwrap().unwrap();
    assert_eq!(final_session.status, TakeoverStatus::Restored);
    assert!(final_session.updated_at_unix_ms >= final_session.started_at_unix_ms);
    assert!(
        host.calls()
            .iter()
            .any(|call| call == "restore_session_visibility:true")
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restore_retries_retryable_errors_then_succeeds() {
    let (root, file) = temp_session_file("retry");
    let host = Arc::new(MockDesktopHost::new());
    host.set_restore_error(Some(PlatformError::DesktopUnavailable(
        "Explorer restarting".to_owned(),
    )));
    let store = TakeoverSessionStore::new(&file);
    store.save(&session(TakeoverStatus::Active, false)).unwrap();

    let host_for_thread = Arc::clone(&host);
    let clearer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        host_for_thread.set_restore_error(None);
    });
    let outcome = restore_from_session_file(
        host.as_ref(),
        &file,
        RestorePolicy {
            attempts: 10,
            delay: Duration::from_millis(10),
        },
    )
    .unwrap();
    clearer.join().unwrap();
    assert_eq!(
        outcome,
        GuardRestoreOutcome::Restored(RestoreResult::Restored)
    );
    assert_eq!(
        store.load().unwrap().unwrap().status,
        TakeoverStatus::Restored
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restore_failure_persists_retryable_restore_failed_status() {
    let (root, file) = temp_session_file("failure");
    let host = MockDesktopHost::new();
    host.set_errors(MockErrors {
        restore: Some(PlatformError::Shell {
            hresult: -2147467259,
            message: "failed".to_owned(),
        }),
        ..Default::default()
    });
    let store = TakeoverSessionStore::new(&file);
    store.save(&session(TakeoverStatus::Crashed, true)).unwrap();

    let result = restore_from_session_file(
        &host,
        &file,
        RestorePolicy {
            attempts: 2,
            delay: Duration::ZERO,
        },
    );
    assert!(result.is_err());
    let persisted = store.load().unwrap().unwrap();
    assert_eq!(persisted.status, TakeoverStatus::RestoreFailed);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restore_preserves_native_hidden_preference_in_session() {
    let (root, file) = temp_session_file("hidden");
    let host = MockDesktopHost::new();
    let store = TakeoverSessionStore::new(&file);
    store.save(&session(TakeoverStatus::Active, false)).unwrap();
    restore_from_session_file(
        &host,
        &file,
        RestorePolicy {
            attempts: 1,
            delay: Duration::ZERO,
        },
    )
    .unwrap();
    let persisted = store.load().unwrap().unwrap();
    assert!(!persisted.native_icons_were_visible);
    assert_eq!(host.calls(), ["restore_session_visibility:false"]);
    assert_eq!(persisted.status, TakeoverStatus::Restored);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn delayed_watchdog_leaves_new_session_untouched() {
    let (root, file) = temp_session_file("superseded");
    let store = TakeoverSessionStore::new(&file);
    let host = MockDesktopHost::new();
    let mut active = session(TakeoverStatus::Active, true);
    active.guard_pid = Some(std::process::id() + 1);
    store.save(&active).unwrap();
    for pid in [active.main_pid, active.main_pid + 1] {
        assert_eq!(
            icon_nest_guard::run_watchdog(&host, pid, &file, RestorePolicy::default()).unwrap(),
            GuardRestoreOutcome::Superseded
        );
        assert_eq!(store.load().unwrap().as_ref(), Some(&active));
    }
    assert!(host.calls().is_empty());
    fs::remove_dir_all(root).unwrap();
}

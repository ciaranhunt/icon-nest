use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use icon_nest_app::cli::{AppMode, parse_args, usage, version_line};
use icon_nest_app::restore::{restore_without_ui, session_status_for_restore};
use icon_nest_domain::{TakeoverSession, TakeoverSessionStore, TakeoverStatus};
use icon_nest_platform::{MockDesktopHost, PlatformError, RestoreResult};

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

fn temp_file() -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "icon-nest-app-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let path = root.join("takeover-session.json");
    (root, path)
}

#[test]
fn cli_mode_matrix_matches_contract() {
    assert_eq!(parse_args(args(&["icon-nest"])).unwrap(), AppMode::Normal);
    assert_eq!(
        parse_args(args(&["icon-nest", "--autostart"])).unwrap(),
        AppMode::Autostart
    );
    assert_eq!(
        parse_args(args(&["icon-nest", "--restore"])).unwrap(),
        AppMode::Restore
    );
    assert_eq!(
        parse_args(args(&["icon-nest", "--version"])).unwrap(),
        AppMode::Version
    );
    assert_eq!(
        parse_args(args(&["icon-nest", "--help"])).unwrap(),
        AppMode::Help
    );
    assert_eq!(
        parse_args(args(&["icon-nest", "-h"])).unwrap(),
        AppMode::Help
    );

    for invalid in [
        vec!["icon-nest", "--restore", "--autostart"],
        vec!["icon-nest", "--unknown"],
        vec!["icon-nest", "--version", "extra"],
    ] {
        assert!(
            parse_args(args(&invalid)).is_err(),
            "expected error: {invalid:?}"
        );
    }
    assert!(usage().contains("--restore"));
    assert!(usage().contains("--autostart"));
    assert!(version_line().starts_with("icon-nest "));
}

#[test]
fn restore_without_ui_skips_restored_session_and_restores_active_session() {
    let (root, path) = temp_file();
    let host = MockDesktopHost::new();

    assert_eq!(session_status_for_restore(&path).unwrap(), None);
    assert_eq!(
        restore_without_ui(&host, Some(&path)).unwrap(),
        RestoreResult::NothingToRestore
    );

    let store = TakeoverSessionStore::new(&path);
    let mut session = TakeoverSession::new(1, true, 100);
    session.status = TakeoverStatus::Restored;
    session.updated_at_unix_ms = 100;
    store.save(&session).unwrap();
    assert_eq!(
        session_status_for_restore(&path).unwrap(),
        Some(TakeoverStatus::Restored)
    );
    let calls_before = host.calls().len();
    assert_eq!(
        restore_without_ui(&host, Some(&path)).unwrap(),
        RestoreResult::AlreadyRestored
    );
    assert_eq!(host.calls().len(), calls_before);

    session.status = TakeoverStatus::Active;
    store.save(&session).unwrap();
    assert_eq!(
        restore_without_ui(&host, Some(&path)).unwrap(),
        RestoreResult::NothingToRestore
    );
    assert!(
        host.calls()
            .iter()
            .any(|call| call == "restore_native_desktop")
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restore_without_ui_propagates_session_parse_errors() {
    let (root, path) = temp_file();
    fs::write(&path, b"{bad").unwrap();
    let host = MockDesktopHost::new();
    let result = restore_without_ui(&host, Some(&path));
    assert!(matches!(result, Err(PlatformError::Io(_))));
    let _ = fs::remove_dir_all(root);
}

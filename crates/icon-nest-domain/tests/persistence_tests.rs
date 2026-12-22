use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use icon_nest_domain::{
    FenceAppearance, Layout, LayoutStore, LoadSource, LogicalPoint, LogicalSize, MonitorSnapshot,
    PixelRect, TakeoverSession, TakeoverSessionStore, TakeoverStatus,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> std::path::PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("icon-nest-{label}-{}-{unique}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_layout() -> Layout {
    let mut layout = Layout {
        monitors: vec![MonitorSnapshot {
            key: "monitor:primary".to_owned(),
            device_name: "\\\\.\\DISPLAY1".to_owned(),
            bounds: PixelRect::new(0, 0, 1920, 1080),
            work_area: PixelRect::new(0, 0, 1920, 1040),
            scale_factor: 1.0,
            is_primary: true,
        }],
        ..Layout::default()
    };
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "monitor:primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(420.0, 320.0),
        Some("工作"),
    )
    .unwrap();
    icon_nest_domain::layout_engine::set_fence_appearance(
        &mut layout,
        fence.id,
        FenceAppearance {
            background_rgb: [12, 34, 56],
            opacity: 0.66,
            corner_radius: 18.0,
        },
    )
    .unwrap();
    icon_nest_domain::layout_engine::assign_item(&mut layout, "mock:file:1", fence.id, None)
        .unwrap();
    layout
}

#[test]
fn save_round_trip_and_backup_creation() {
    let root = temp_dir("roundtrip");
    let path = root.join("layout.json");
    let store = LayoutStore::new(&path);
    let first = sample_layout();
    store.save(&first).unwrap();

    assert!(path.exists());
    assert!(!store.backup_path().exists());
    let loaded = store.load().unwrap();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(!loaded.read_only);
    assert_eq!(loaded.layout.fences.len(), 1);
    assert_eq!(loaded.layout.fences[0].name, "工作");
    assert_eq!(loaded.layout.assignments.len(), 1);
    assert!(loaded.layout.saved_at_unix_ms > 0);

    let mut second = loaded.layout.clone();
    second.fences.first_mut().unwrap().appearance.opacity = 0.8;
    store.save(&second).unwrap();
    assert!(store.backup_path().exists());
    let backup: Layout =
        serde_json::from_str(&fs::read_to_string(store.backup_path()).unwrap()).unwrap();
    assert!(backup.saved_at_unix_ms > 0);
    assert_eq!(backup.fences.len(), 1);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn stale_tmp_is_cleaned_and_corrupt_layout_falls_back_to_backup() {
    let root = temp_dir("corrupt");
    let path = root.join("layout.json");
    let store = LayoutStore::new(&path);
    let layout = sample_layout();
    store.save(&layout).unwrap();
    store.save(&layout).unwrap();
    assert!(store.backup_path().exists());

    fs::write(store.temp_path(), b"{partial").unwrap();
    fs::write(&path, b"{ definitely not json").unwrap();

    let loaded = store.load().unwrap();
    assert!(!store.temp_path().exists());
    assert_eq!(loaded.source, LoadSource::Backup);
    assert_eq!(loaded.layout.fences.len(), 1);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|warning| warning.contains("备份"))
    );
    let corrupt_files: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("layout.corrupt.")
        })
        .collect();
    assert_eq!(corrupt_files.len(), 1);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn corrupt_backups_are_retained_to_five() {
    let root = temp_dir("retention");
    let path = root.join("layout.json");
    let store = LayoutStore::new(&path);
    for _ in 0..7 {
        fs::write(&path, b"bad json").unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.source, LoadSource::Defaults);
    }
    let count = fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("layout.corrupt.")
        })
        .count();
    assert_eq!(count, 5);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn newer_schema_is_backed_up_and_loaded_read_only_without_overwriting() {
    let root = temp_dir("newer");
    let path = root.join("layout.json");
    let original = r#"{"schema_version": 99, "fences": [], "assignments": []}"#;
    fs::write(&path, original).unwrap();

    let store = LayoutStore::new(&path);
    let loaded = store.load().unwrap();
    assert_eq!(loaded.source, LoadSource::NewerReadOnly);
    assert!(loaded.read_only);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let newer_backup = fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("layout.newer.")
        })
        .expect("newer schema backup should exist");
    assert_eq!(fs::read_to_string(newer_backup.path()).unwrap(), original);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn unknown_fields_are_ignored_and_optional_defaults_are_applied() {
    let root = temp_dir("defaults");
    let path = root.join("layout.json");
    let json = r#"{
        "schema_version": 1,
        "saved_at_unix_ms": 123,
        "unknown_top_level": {"keep": true},
        "monitors": [{
            "key": "m1",
            "device_name": "\\\\.\\DISPLAY1",
            "bounds": {"x": 0, "y": 0, "width": 1920, "height": 1080},
            "work_area": {"x": 0, "y": 0, "width": 1920, "height": 1040},
            "scale_factor": 1.25,
            "is_primary": true
        }],
        "fences": [{
            "id": "7d1f3a52-2a4b-4e7d-9f01-3c5b8e9a1d20",
            "name": "默认",
            "monitor_key": "m1",
            "origin": {"x": 20.0, "y": 30.0},
            "size": {"width": 420.0, "height": 320.0},
            "z_order": 4
        }]
    }"#;
    fs::write(&path, json).unwrap();

    let loaded = LayoutStore::new(&path).load().unwrap();
    assert_eq!(loaded.source, LoadSource::Primary);
    assert!(!loaded.layout.fences[0].collapsed);
    assert!(!loaded.layout.fences[0].locked);
    assert_eq!(
        loaded.layout.fences[0].appearance,
        FenceAppearance::default()
    );
    assert_eq!(loaded.layout.fences[0].z_order, 1);
    assert_eq!(loaded.layout.next_z_order, 2);
    assert_eq!(loaded.layout.settings.language, "zh-CN");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn takeover_session_round_trips_with_snake_case_statuses() {
    let root = temp_dir("session");
    let path = root.join("takeover-session.json");
    let store = TakeoverSessionStore::new(&path);

    let mut session = TakeoverSession::new(1234, true, 1000);
    session.guard_pid = Some(1235);
    session.transition(TakeoverStatus::ExplorerRestarting, 1500);
    store.save(&session).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.contains("\"status\": \"explorer_restarting\""));
    assert!(!raw.contains("ExplorerRestarting"));

    session.transition(TakeoverStatus::Restored, 2000);
    store.save(&session).unwrap();
    let loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.status, TakeoverStatus::Restored);
    assert_eq!(loaded.updated_at_unix_ms, 2000);

    for (status, expected) in [
        (TakeoverStatus::Preparing, "preparing"),
        (TakeoverStatus::Active, "active"),
        (TakeoverStatus::ExplorerRestarting, "explorer_restarting"),
        (TakeoverStatus::Restoring, "restoring"),
        (TakeoverStatus::Restored, "restored"),
        (TakeoverStatus::Crashed, "crashed"),
        (TakeoverStatus::RestoreFailed, "restore_failed"),
    ] {
        assert_eq!(status.as_str(), expected);
        let json = serde_json::to_value(status).unwrap();
        assert_eq!(json, serde_json::Value::String(expected.to_owned()));
    }
    let _ = fs::remove_dir_all(root);
}

#[test]
fn read_only_state_rejects_layout_mutation() {
    let mut state = icon_nest_domain::AppState::new(Layout::default()).with_read_only(true);
    let result =
        state.apply(icon_nest_domain::DomainCommand::SetAllFencesCollapsed { collapsed: true });
    assert!(result.is_err());
}

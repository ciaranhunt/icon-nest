use std::path::PathBuf;

use icon_nest_domain::{
    DesktopEvent, DesktopItem, ItemCapabilities, ItemType, MonitorSnapshot, PixelRect,
    TakeoverStatus,
};
use icon_nest_platform::{
    DesktopHost, DragEffect, DragOutResult, IconBitmap, MockDesktopHost, PlatformError,
    RestoreResult, TrayMenuSpec, mock::MockErrors, mock_item,
};
use raw_window_handle::{RawWindowHandle, Win32WindowHandle};

fn fake_window() -> RawWindowHandle {
    let mut handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(1).unwrap());
    handle.hwnd = std::num::NonZeroIsize::new(1).unwrap();
    RawWindowHandle::Win32(handle)
}

fn monitor() -> MonitorSnapshot {
    MonitorSnapshot {
        key: "monitor:primary".to_owned(),
        device_name: "\\\\.\\DISPLAY1".to_owned(),
        bounds: PixelRect::new(0, 0, 1920, 1080),
        work_area: PixelRect::new(0, 0, 1920, 1040),
        scale_factor: 1.5,
        is_primary: true,
    }
}

fn file_item(id: &str) -> DesktopItem {
    mock_item(id, "Example", ItemType::File)
}

fn virtual_item(id: &str) -> DesktopItem {
    mock_item(id, "Recycle Bin", ItemType::Virtual)
}

#[test]
fn mock_host_exposes_monitors_items_icons_and_errors() {
    let host = MockDesktopHost::new();
    host.set_monitors(vec![monitor()]);
    host.set_items(vec![file_item("file:1")]);
    host.set_icon("file:1", 48, 144, IconBitmap::placeholder(48, 1.5));

    assert_eq!(host.monitors().unwrap().len(), 1);
    assert_eq!(host.enumerate_items().unwrap().len(), 1);
    let icon = host.extract_icon(&"file:1".to_owned(), 48, 144).unwrap();
    assert!(icon.validate());
    assert_eq!(icon.width, 48);
    assert_eq!(
        host.extract_icon(&"missing".to_owned(), 48, 144),
        Err(PlatformError::ItemNotFound("missing".to_owned()))
    );

    host.set_errors(MockErrors {
        monitor: Some(PlatformError::DesktopUnavailable(
            "Explorer not ready".to_owned(),
        )),
        enumerate: Some(PlatformError::Timeout("enumeration".to_owned())),
        ..Default::default()
    });
    assert!(host.monitors().unwrap_err().is_retryable());
    assert!(host.enumerate_items().unwrap_err().is_retryable());
}

#[test]
fn shell_operation_capabilities_and_drag_effects_are_enforced() {
    let host = MockDesktopHost::new();
    host.set_items(vec![file_item("file:1"), virtual_item("virtual:recycle")]);

    host.open_item(&"file:1".to_owned()).unwrap();
    let renamed = host.rename_item(&"file:1".to_owned(), "Renamed").unwrap();
    assert_eq!(renamed.display_name, "Renamed");
    assert_eq!(
        host.rename_item(&"virtual:recycle".to_owned(), "No"),
        Err(PlatformError::NotSupported(
            "item cannot be renamed".to_owned()
        ))
    );

    let window = fake_window();
    assert_eq!(
        host.start_drag_out(window, &["virtual:recycle".to_owned()], DragEffect::Copy),
        Err(PlatformError::NotSupported(
            "item 'virtual:recycle' cannot be dragged out".to_owned()
        ))
    );
    host.set_drag_result(DragOutResult {
        effect: DragEffect::Move,
        target: Some(PathBuf::from("C:\\Users\\test\\Desktop")),
    });
    let result = host
        .start_drag_out(window, &["file:1".to_owned()], DragEffect::CopyOrMove)
        .unwrap();
    assert_eq!(result.effect, DragEffect::Move);
    assert!(result.target.is_some());

    assert_eq!(
        host.delete_items(&["virtual:recycle".to_owned()]),
        Err(PlatformError::NotSupported(
            "item 'virtual:recycle' cannot be deleted".to_owned()
        ))
    );
    host.delete_items(&["file:1".to_owned()]).unwrap();
    assert_eq!(host.enumerate_items().unwrap().len(), 1);
    assert_eq!(host.enumerate_items().unwrap()[0].id, "virtual:recycle");
}

#[test]
fn takeover_lifecycle_is_idempotent_and_restoration_skips_disabled_icons() {
    let host = MockDesktopHost::new();
    let window = fake_window();
    let handle = host.begin_takeover(&[window]).unwrap();
    assert_eq!(host.session().unwrap().status, TakeoverStatus::Active);
    assert_eq!(
        host.begin_takeover(&[window]).unwrap().session_id,
        handle.session_id
    );
    assert_eq!(
        host.restore_native_desktop().unwrap(),
        RestoreResult::Restored
    );
    assert_eq!(
        host.restore_native_desktop().unwrap(),
        RestoreResult::AlreadyRestored
    );
    assert_eq!(host.session().unwrap().status, TakeoverStatus::Restored);

    host.set_errors(MockErrors {
        marker: Some(PlatformError::MarkerWriteFailed("disk full".to_owned())),
        ..Default::default()
    });
    assert!(matches!(
        host.begin_takeover(&[window]),
        Err(PlatformError::MarkerWriteFailed(_))
    ));

    let clean = MockDesktopHost::new();
    assert_eq!(
        clean.restore_native_desktop().unwrap(),
        RestoreResult::NothingToRestore
    );
}

#[test]
fn tray_menu_requires_all_actions_and_events_reach_ui_channel() {
    let host = MockDesktopHost::new();
    let mut menu = TrayMenuSpec::default_menu();
    assert!(menu.has_required_items());
    let tray = host.start_tray(menu.clone()).unwrap();
    assert_eq!(
        tray.receiver().try_recv(),
        Err(async_channel::TryRecvError::Empty)
    );

    host.emit_tray_action(icon_nest_platform::TrayEvent::Action(
        icon_nest_platform::TrayMenuAction::NewFence,
    ))
    .unwrap();
    let event = tray.try_recv().unwrap();
    assert_eq!(
        event,
        icon_nest_platform::TrayEvent::Action(icon_nest_platform::TrayMenuAction::NewFence)
    );

    menu.items
        .retain(|item| item.action != icon_nest_platform::TrayMenuAction::NewFence);
    assert!(!menu.has_required_items());
    assert!(matches!(
        host.start_tray(menu),
        Err(PlatformError::InvalidInput(_))
    ));
}

#[test]
fn platform_events_are_delivered_through_subscription() {
    let host = MockDesktopHost::new();
    let receiver = host.subscribe();
    host.emit_event(DesktopEvent::ExplorerRestarted);
    assert_eq!(
        receiver.try_recv().unwrap(),
        DesktopEvent::ExplorerRestarted
    );
}

#[test]
fn virtual_items_default_to_disabled_capabilities() {
    let item = mock_item("virtual:pc", "This PC", ItemType::Virtual);
    assert_eq!(item.capabilities, ItemCapabilities::virtual_item());
    assert!(!item.capabilities.can_delete);
    assert!(!item.capabilities.can_drag_out);
}

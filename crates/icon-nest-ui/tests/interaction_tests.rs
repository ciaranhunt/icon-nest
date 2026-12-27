use std::sync::Arc;

use icon_nest_domain::{
    AppState, DomainCommand, FenceAppearance, FenceIconAlignment, Layout, LogicalPoint,
    LogicalRect, LogicalSize, MonitorSnapshot, PixelRect, TakeoverStatus,
};
use icon_nest_platform::{MockDesktopHost, mock_item};
use icon_nest_ui::desktop_view::{
    BoxSelectionScope, DesktopInteraction, FocusTarget, ResizeEdge, icon_rect_in_fence,
    icon_rect_in_fence_with_alignment,
};
use icon_nest_ui::{
    DesktopInteractionController, FenceViewModel, FenceVisualState, MenuAction, MenuContext,
    MenuKind, SelectionState, ThemeMetrics, ThemePalette, UiBridge, build_menu,
    truncated_label_lines,
};

fn monitor() -> MonitorSnapshot {
    MonitorSnapshot {
        key: "primary".to_owned(),
        device_name: "\\\\.\\DISPLAY1".to_owned(),
        bounds: PixelRect::new(0, 0, 1920, 1080),
        work_area: PixelRect::new(0, 0, 1920, 1040),
        scale_factor: 1.0,
        is_primary: true,
    }
}

fn layout() -> Layout {
    Layout {
        monitors: vec![monitor()],
        ..Layout::default()
    }
}

#[test]
fn selection_follows_single_ctrl_and_select_all_rules() {
    let mut controller = DesktopInteractionController::default();
    controller.click_icon("a", false, None);
    assert_eq!(controller.selection.ids(), vec!["a".to_owned()]);
    assert_eq!(controller.focus, FocusTarget::Desktop);

    controller.click_icon("b", true, None);
    assert!(controller.selection.contains("a"));
    assert!(controller.selection.contains("b"));
    controller.click_icon("a", true, None);
    assert!(!controller.selection.contains("a"));

    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("A"),
    )
    .unwrap();
    icon_nest_domain::layout_engine::assign_item(&mut layout, "in-fence", fence.id, None).unwrap();
    controller.click_fence_blank(fence.id);
    controller.select_all(&layout, &["in-fence".to_owned(), "free".to_owned()]);
    assert_eq!(controller.selection.ids(), vec!["in-fence".to_owned()]);

    controller.click_desktop_blank();
    controller.select_all(&layout, &["in-fence".to_owned(), "free".to_owned()]);
    assert_eq!(controller.selection.len(), 2);
}

#[test]
fn blank_desktop_drag_creates_fence_only_after_eight_pixel_threshold() {
    let mut controller = DesktopInteractionController::default();
    let monitor = monitor();
    let work_area = monitor.logical_work_area();

    controller.begin_blank_drag("primary", LogicalPoint::new(100.0, 100.0), false, None);
    controller.update_pointer(LogicalPoint::new(105.0, 100.0));
    assert_eq!(
        controller.finish_pointer(work_area, None),
        None,
        "a short drag is treated as a click"
    );

    controller.begin_blank_drag("primary", LogicalPoint::new(100.0, 100.0), false, None);
    controller.update_pointer(LogicalPoint::new(180.0, 160.0));
    let command = controller.finish_pointer(work_area, None).unwrap();
    let DomainCommand::CreateFence {
        monitor_key,
        origin,
        size,
        name,
    } = command
    else {
        panic!("expected CreateFence");
    };
    assert_eq!(monitor_key, "primary");
    assert_eq!(origin, LogicalPoint::new(100.0, 100.0));
    assert_eq!(size, LogicalSize::new(200.0, 120.0));
    assert!(name.is_none());
}

#[test]
fn ctrl_blank_drag_box_selects_and_fence_blank_drag_box_selects_without_creation() {
    let mut controller = DesktopInteractionController::default();
    let work_area = monitor().logical_work_area();
    let fence_id = uuid::Uuid::new_v4();

    controller.begin_blank_drag("primary", LogicalPoint::new(100.0, 100.0), true, None);
    match &controller.interaction {
        DesktopInteraction::Selecting(selection) => {
            assert_eq!(selection.scope, BoxSelectionScope::DesktopFreeItems);
        }
        other => panic!("expected box selection, got {other:?}"),
    }
    controller.update_pointer(LogicalPoint::new(300.0, 250.0));
    assert_eq!(controller.finish_pointer(work_area, None), None);

    controller.begin_blank_drag(
        "primary",
        LogicalPoint::new(50.0, 40.0),
        false,
        Some(fence_id),
    );
    match &controller.interaction {
        DesktopInteraction::Selecting(selection) => {
            assert_eq!(selection.scope, BoxSelectionScope::Fence(fence_id));
        }
        other => panic!("expected fence box selection, got {other:?}"),
    }
    assert_eq!(controller.finish_pointer(work_area, None), None);
}

#[test]
fn fence_move_and_resize_clamp_to_work_area_and_respect_collapsed_height() {
    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("A"),
    )
    .unwrap();
    let mut controller = DesktopInteractionController::default();
    let work_area = monitor().logical_work_area();

    controller.begin_fence_move(
        fence.id,
        LogicalPoint::new(100.0, 100.0),
        LogicalPoint::new(10.0, 10.0),
    );
    controller.update_pointer(LogicalPoint::new(5000.0, 5000.0));
    let command = controller.finish_fence_move(&layout, work_area).unwrap();
    let DomainCommand::MoveFence { origin, .. } = command else {
        panic!("expected MoveFence");
    };
    assert!(origin.x + 360.0 <= 1920.0);
    assert!(origin.y + 260.0 <= 1040.0);

    icon_nest_domain::layout_engine::set_fence_collapsed(&mut layout, fence.id, true).unwrap();
    controller.begin_fence_resize(
        fence.id,
        ResizeEdge::Right,
        LogicalPoint::new(400.0, 50.0),
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
    );
    controller.update_pointer(LogicalPoint::new(700.0, 50.0));
    let command = controller.finish_fence_resize(&layout, work_area).unwrap();
    let DomainCommand::ResizeFence { size, .. } = command else {
        panic!("expected ResizeFence");
    };
    assert!(size.width > 360.0);
    assert_eq!(size.height, 260.0, "collapsed resize keeps expanded height");
}

#[test]
fn fence_context_menu_disables_delete_when_locked_and_icon_menu_gates_capabilities() {
    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("锁定"),
    )
    .unwrap();
    icon_nest_domain::layout_engine::set_fence_locked(&mut layout, fence.id, true).unwrap();
    let locked_fence = layout
        .fences
        .iter()
        .find(|item| item.id == fence.id)
        .unwrap();
    let context = MenuContext {
        layout: &layout,
        fence: Some(locked_fence),
        selected_count: 0,
        selected_can_rename: false,
        selected_can_delete: false,
        selected_in_fence: false,
        fences_visible: true,
    };
    let items = build_menu(MenuKind::FenceTitle, &context);
    let delete = items
        .iter()
        .find(|item| matches!(item.action, Some(MenuAction::DeleteFence(_))))
        .unwrap();
    assert!(!delete.enabled);
    assert!(delete.disabled_reason.as_deref().unwrap().contains("锁定"));
    assert!(
        items
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::ToggleFenceCollapsed(_, true))))
    );
    assert!(
        items
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::EditFenceAppearance(_))))
    );
    assert!(items.iter().all(|item| item.children.is_empty()));
    let items = build_menu(MenuKind::FenceIcons, &context);
    assert!(items.iter().all(|item| item.action.is_none()));
    assert!(
        items
            .iter()
            .flat_map(|item| &item.children)
            .any(|item| matches!(item.action, Some(MenuAction::EditFenceIcon(_))))
    );
    assert_eq!(items[0].children.len(), 2);
    for (child, alignment) in items[0]
        .children
        .iter()
        .zip([FenceIconAlignment::Left, FenceIconAlignment::Fill])
    {
        assert_eq!(
            child.action,
            Some(MenuAction::SetFenceIconAlignment(
                locked_fence.id,
                alignment
            ))
        );
    }

    let icon_items = build_menu(
        MenuKind::Icon,
        &MenuContext {
            layout: &layout,
            fence: None,
            selected_count: 1,
            selected_can_rename: false,
            selected_can_delete: false,
            selected_in_fence: false,
            fences_visible: true,
        },
    );
    let rename = icon_items
        .iter()
        .find(|item| matches!(item.action, Some(MenuAction::RenameSelected)))
        .unwrap();
    assert!(!rename.enabled);
    let delete = icon_items
        .iter()
        .find(|item| matches!(item.action, Some(MenuAction::DeleteSelected)))
        .unwrap();
    assert!(!delete.enabled);
}

#[test]
fn tray_menu_and_desktop_menu_include_required_actions() {
    let layout = layout();
    let context = MenuContext {
        layout: &layout,
        fence: None,
        selected_count: 0,
        selected_can_rename: false,
        selected_can_delete: false,
        selected_in_fence: false,
        fences_visible: true,
    };
    let tray = build_menu(MenuKind::Tray, &context);
    for expected in [
        "新建分区",
        "显示 / 隐藏分区",
        "折叠 / 展开全部分区",
        "锁定 / 解锁全部",
        "恢复原生桌面图标",
        "退出",
    ] {
        assert!(
            tray.iter().any(|item| item.label == expected),
            "missing {expected}"
        );
    }
    let desktop = build_menu(MenuKind::DesktopBlank, &context);
    assert!(
        desktop
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::NewFence)))
    );
    assert!(
        desktop
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::Refresh)))
    );
    assert!(
        desktop
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::AutoClassify)))
    );
    assert!(
        desktop
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::UndoAutoClassify)))
    );
    assert!(
        desktop
            .iter()
            .any(|item| matches!(item.action, Some(MenuAction::ToggleStartWithWindows(true))))
    );
}

#[test]
fn fence_view_model_handles_collapsed_empty_scroll_and_label_truncation() {
    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("空分区"),
    )
    .unwrap();
    let view = FenceViewModel::from_fence(
        &fence,
        &layout,
        Some(&monitor()),
        ThemeMetrics::default(),
        ThemePalette::default(),
        FenceVisualState::default(),
        Vec::new(),
    );
    assert_eq!(view.empty_hint, Some("将图标拖到这里"));
    assert_eq!(view.rect.height, 260.0);

    let mut collapsed_fence = fence.clone();
    collapsed_fence.collapsed = true;
    let collapsed = FenceViewModel::from_fence(
        &collapsed_fence,
        &layout,
        Some(&monitor()),
        ThemeMetrics::default(),
        ThemePalette::default(),
        FenceVisualState {
            collapsed: true,
            locked: true,
            ..Default::default()
        },
        Vec::new(),
    );
    assert_eq!(collapsed.rect.height, icon_nest_domain::TITLE_BAR_HEIGHT);
    assert_eq!(collapsed.expanded_size, LogicalSize::new(360.0, 260.0));
    assert_eq!(collapsed.empty_hint, None);
    assert!(collapsed.locked_reason.is_some());

    let lines = truncated_label_lines("这是一个非常非常非常长的桌面项目名称用来测试省略号");
    assert_eq!(lines[0].chars().count(), 10);
    assert!(lines[1].ends_with('…'));
    assert!(lines[1].chars().count() <= 10);
}

#[test]
fn fence_icon_coordinates_apply_padding_exactly_once() {
    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(96.0, 96.0),
        LogicalSize::new(360.0, 260.0),
        Some("坐标"),
    )
    .unwrap();
    let metrics = ThemeMetrics::default();
    let view = FenceViewModel::from_fence(
        &fence,
        &layout,
        Some(&monitor()),
        metrics,
        ThemePalette::default(),
        FenceVisualState::default(),
        Vec::new(),
    );

    assert_eq!(
        view.content_rect,
        LogicalRect::new(96.0, 132.0, 360.0, 224.0)
    );
    assert_eq!(view.icon_position(0), LogicalPoint::new(108.0, 144.0));
    assert_eq!(
        icon_rect_in_fence(fence.origin, view.content_rect, 0, metrics,),
        LogicalRect::new(108.0, 144.0, 88.0, 96.0)
    );
}

#[test]
fn fence_fill_alignment_spreads_icon_columns_across_width() {
    let mut layout = layout();
    let fence = icon_nest_domain::layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(96.0, 96.0),
        LogicalSize::new(360.0, 260.0),
        Some("铺满"),
    )
    .unwrap();
    icon_nest_domain::layout_engine::set_fence_icon_alignment(
        &mut layout,
        fence.id,
        FenceIconAlignment::Fill,
    )
    .unwrap();
    let fence = layout
        .fences
        .iter()
        .find(|candidate| candidate.id == fence.id)
        .unwrap();
    let metrics = ThemeMetrics::default();
    let view = FenceViewModel::from_fence(
        fence,
        &layout,
        Some(&monitor()),
        metrics,
        ThemePalette::default(),
        FenceVisualState::default(),
        Vec::new(),
    );
    assert_eq!(view.icon_position(0).x, 108.0);
    assert_eq!(view.icon_position(1).x, 232.0);
    assert_eq!(view.icon_position(2).x, 356.0);
    assert_eq!(
        icon_rect_in_fence_with_alignment(
            fence.origin,
            view.content_rect,
            2,
            metrics,
            FenceIconAlignment::Fill,
        ),
        LogicalRect::new(356.0, 144.0, 88.0, 96.0)
    );
}

#[test]
fn bridge_dispatches_commands_handles_errors_and_appearance_preview() {
    let host = Arc::new(MockDesktopHost::new());
    host.set_monitors(vec![monitor()]);
    host.set_items(vec![mock_item(
        "file:1",
        "Report",
        icon_nest_domain::ItemType::File,
    )]);
    let mut bridge = UiBridge::new(AppState::new(layout()), host.clone());
    bridge.reload_monitors().unwrap();
    bridge.refresh_from_host().unwrap();

    let effects = bridge
        .dispatch(DomainCommand::CreateFence {
            monitor_key: "primary".to_owned(),
            origin: LogicalPoint::new(40.0, 40.0),
            size: LogicalSize::new(360.0, 260.0),
            name: Some("工作".to_owned()),
        })
        .unwrap();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, icon_nest_domain::DomainEffect::PersistLayout))
    );
    let fence_id = bridge.layout().fences[0].id;

    bridge
        .dispatch(DomainCommand::SetFenceLocked {
            id: fence_id,
            locked: true,
        })
        .unwrap();
    assert!(
        bridge
            .dispatch(DomainCommand::MoveFence {
                id: fence_id,
                origin: LogicalPoint::new(200.0, 200.0),
            })
            .is_err()
    );
    assert!(!bridge.toasts().is_empty());

    bridge
        .dispatch(DomainCommand::SetFenceLocked {
            id: fence_id,
            locked: false,
        })
        .unwrap();
    bridge.set_selection(vec!["file:1".to_owned()]);
    bridge
        .handle_menu_action(MenuAction::MoveSelectedToFence(fence_id))
        .unwrap();
    assert_eq!(bridge.layout().assignments[0].fence_id, Some(fence_id));

    bridge
        .handle_menu_action(MenuAction::ToggleStartWithWindows(true))
        .unwrap();
    assert!(bridge.layout().settings.start_with_windows);
    assert!(host.start_with_windows());

    let preview = FenceAppearance {
        background_rgb: [1, 2, 3],
        opacity: 0.5,
        corner_radius: 4.0,
    };
    bridge
        .preview_appearance(fence_id, preview.clone())
        .unwrap();
    assert_eq!(bridge.appearance_preview(fence_id), Some(&preview));
    assert_ne!(bridge.layout().fences[0].appearance, preview);
    bridge.cancel_appearance_preview();
    assert!(bridge.appearance_preview(fence_id).is_none());
    assert_ne!(bridge.layout().fences[0].appearance, preview);

    bridge
        .preview_appearance(fence_id, preview.clone())
        .unwrap();
    bridge.commit_appearance_preview().unwrap();
    assert_eq!(bridge.layout().fences[0].appearance, preview);
}

#[test]
fn bridge_menu_auto_classifies_and_undoes_last_classification() {
    let host = Arc::new(MockDesktopHost::new());
    host.set_monitors(vec![monitor()]);
    host.set_items(vec![
        mock_item(
            "file:report",
            "report.pdf",
            icon_nest_domain::ItemType::File,
        ),
        mock_item(
            "folder:projects",
            "Projects",
            icon_nest_domain::ItemType::Folder,
        ),
        mock_item(
            "shortcut:browser",
            "Browser",
            icon_nest_domain::ItemType::Shortcut,
        ),
    ]);
    let mut bridge = UiBridge::new(AppState::new(layout()), host);
    bridge.reload_monitors().unwrap();
    bridge.refresh_from_host().unwrap();
    let before = bridge.layout().clone();

    bridge.handle_menu_action(MenuAction::AutoClassify).unwrap();
    assert!(
        bridge
            .layout()
            .fences
            .iter()
            .any(|fence| fence.name == "文档")
    );
    assert!(
        bridge
            .layout()
            .fences
            .iter()
            .any(|fence| fence.custom_icon.is_some())
    );

    bridge
        .handle_menu_action(MenuAction::UndoAutoClassify)
        .unwrap();
    assert_eq!(bridge.layout(), &before);
}

#[test]
fn bridge_refresh_failure_preserves_existing_assignments() {
    let host = Arc::new(MockDesktopHost::new());
    host.set_monitors(vec![monitor()]);
    host.set_items(vec![mock_item(
        "file:1",
        "Report",
        icon_nest_domain::ItemType::File,
    )]);
    let mut bridge = UiBridge::new(AppState::new(layout()), host.clone());
    bridge.refresh_from_host().unwrap();
    assert_eq!(bridge.layout().assignments.len(), 1);

    host.set_errors(icon_nest_platform::mock::MockErrors {
        enumerate: Some(icon_nest_platform::PlatformError::Timeout(
            "slow".to_owned(),
        )),
        ..Default::default()
    });
    assert!(bridge.refresh_from_host().is_err());
    assert_eq!(bridge.layout().assignments.len(), 1);
    assert_eq!(
        bridge.toasts().len(),
        1,
        "a failed refresh must report one actionable toast"
    );
    assert!(
        bridge
            .toasts()
            .iter()
            .any(|toast| toast.message.contains("超时"))
    );
}

#[test]
fn bridge_takeover_visibility_and_restore_update_session() {
    let host = Arc::new(MockDesktopHost::new());
    host.set_monitors(vec![monitor()]);
    let mut bridge = UiBridge::new(AppState::new(layout()), host.clone());
    icon_nest_ui::app::start_takeover(&mut bridge, &[]).unwrap();
    assert_eq!(
        bridge.state.takeover_session.as_ref().unwrap().status,
        TakeoverStatus::Active
    );

    bridge.toggle_fences_visibility().unwrap();
    assert!(!bridge.fences_visible());
    bridge.toggle_fences_visibility().unwrap();
    assert!(bridge.fences_visible());

    bridge.restore_and_prepare_exit().unwrap();
    assert!(!bridge.fences_visible());
}

#[test]
fn selection_retains_only_existing_ids_after_full_refresh() {
    let mut selection = SelectionState::new();
    selection.select_many(["a".to_owned(), "b".to_owned()]);
    selection.retain(|id| id != "a");
    assert_eq!(selection.ids(), vec!["b".to_owned()]);
}

#[test]
fn metrics_scale_and_selection_rect_are_stable() {
    let metrics = ThemeMetrics::for_scale_factor(1.5);
    assert_eq!(metrics.scale_factor, 1.5);
    assert_eq!(metrics.physical_px(48.0), 72.0);
    let rect = metrics.selection_rect(
        LogicalPoint::new(200.0, 180.0),
        LogicalPoint::new(100.0, 80.0),
    );
    assert_eq!(rect, LogicalRect::new(100.0, 80.0, 100.0, 100.0));
}

#[test]
fn failed_startup_registration_preserves_settings_and_pending_edits() {
    let host = Arc::new(MockDesktopHost::new());
    host.set_errors(icon_nest_platform::mock::MockErrors {
        startup: Some(icon_nest_platform::PlatformError::AccessDenied(
            "Run".into(),
        )),
        ..Default::default()
    });
    let mut bridge = UiBridge::new(AppState::new(layout()), host.clone());
    for dirty in [false, true] {
        bridge.state.dirty = dirty;
        assert!(
            bridge
                .handle_menu_action(MenuAction::ToggleStartWithWindows(true))
                .is_err()
        );
        assert_eq!(bridge.state.dirty, dirty);
        assert!(!bridge.layout().settings.start_with_windows);
        assert!(!host.start_with_windows());
    }
}

#[test]
fn escape_ends_drag_without_clearing_selection() {
    let mut controller = DesktopInteractionController::default();
    controller.selection.select_only("file");
    controller.begin_icon_drag(vec!["file".into()], LogicalPoint::new(0.0, 0.0), None);
    controller.update_pointer(LogicalPoint::new(40.0, 40.0));
    assert!(controller.cancel());
    assert_eq!(controller.interaction, DesktopInteraction::Idle);
    assert!(controller.selection.contains("file"));
}

#[test]
fn overlay_requires_an_active_session_and_visible_desktop() {
    let mut bridge = UiBridge::new(AppState::new(layout()), Arc::new(MockDesktopHost::new()));
    assert!(!bridge.overlay_visible());
    icon_nest_ui::app::start_takeover(&mut bridge, &[]).unwrap();
    assert!(bridge.overlay_visible());
    bridge.state.desktop_visible = false;
    assert!(!bridge.overlay_visible());
    bridge.state.desktop_visible = true;
    bridge
        .state
        .takeover_session
        .as_mut()
        .unwrap()
        .native_icons_were_visible = false;
    assert!(!bridge.overlay_visible());
    bridge
        .state
        .takeover_session
        .as_mut()
        .unwrap()
        .native_icons_were_visible = true;
    icon_nest_ui::app::stop_takeover(&mut bridge).unwrap();
    assert!(!bridge.overlay_visible());
}

#[test]
fn removing_a_mixed_selection_is_atomic_and_skips_free_items() {
    use icon_nest_domain::layout_engine::{assign_item, create_fence};
    let mut layout = layout();
    for (index, id) in ["a", "b"].into_iter().enumerate() {
        let fence = create_fence(
            &mut layout,
            "primary",
            LogicalPoint::new(400.0 * index as f32, 0.0),
            LogicalSize::new(360.0, 260.0),
            None,
        )
        .unwrap();
        assign_item(&mut layout, id, fence.id, None).unwrap();
    }
    layout
        .assignments
        .push(icon_nest_domain::ItemAssignment::free(
            "free",
            Some("primary".into()),
            0,
            None,
        ));
    layout.fences[1].locked = true;
    let mut bridge = UiBridge::new(
        AppState::new(layout.clone()),
        Arc::new(MockDesktopHost::new()),
    );
    bridge.set_selection(vec!["a".into(), "free".into(), "b".into()]);
    assert!(
        bridge
            .handle_menu_action(MenuAction::RemoveSelectedFromFence)
            .is_err()
    );
    assert_eq!(bridge.state.layout, layout);
    assert!(!bridge.state.dirty);
    bridge.state.layout.fences[1].locked = false;
    bridge
        .handle_menu_action(MenuAction::RemoveSelectedFromFence)
        .unwrap();
    assert!(
        bridge
            .state
            .layout
            .assignments
            .iter()
            .all(|a| a.fence_id.is_none())
    );
    icon_nest_domain::validate_layout(&bridge.state.layout).unwrap();
}

#[test]
fn vertical_resize_and_move_survive_layout_reload() {
    let mut state = AppState::new(layout());
    let fence = icon_nest_domain::create_fence(
        &mut state.layout,
        "primary",
        LogicalPoint::new(80.0, 160.0),
        LogicalSize::new(320.0, 240.0),
        Some("A"),
    )
    .unwrap();
    let mut controller = DesktopInteractionController::default();
    let area = monitor().logical_work_area();
    for (edge, y, dy, expected_y, height) in [
        (ResizeEdge::Top, 161.0, -47.0, 112.0, 288.0),
        (ResizeEdge::Bottom, 399.0, 64.0, 112.0, 352.0),
        (ResizeEdge::Bottom, 463.0, 900.0, 112.0, 928.0),
        (ResizeEdge::Bottom, 1039.0, -576.0, 112.0, 352.0),
    ] {
        let current = &state.layout.fences[0];
        controller.begin_fence_resize(
            fence.id,
            edge,
            LogicalPoint::new(200.0, y),
            current.origin,
            current.size,
        );
        controller.update_pointer(LogicalPoint::new(200.0, y + dy));
        state
            .apply(controller.finish_fence_resize(&state.layout, area).unwrap())
            .unwrap();
        assert_eq!(state.layout.fences[0].origin.y, expected_y);
        assert_eq!(state.layout.fences[0].size.height, height);
    }
    controller.begin_fence_move(
        fence.id,
        LogicalPoint::new(240.0, 128.0),
        LogicalPoint::new(160.0, 16.0),
    );
    controller.update_pointer(LogicalPoint::new(240.0, 224.0));
    state
        .apply(controller.finish_fence_move(&state.layout, area).unwrap())
        .unwrap();
    let path = std::env::temp_dir().join(format!("icon-nest-{}.json", fence.id));
    let store = icon_nest_domain::LayoutStore::new(&path);
    store.save(&state.layout).unwrap();
    let loaded = store.load().unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        loaded.layout.fences[0].origin,
        LogicalPoint::new(80.0, 208.0)
    );
    assert_eq!(loaded.layout.fences[0].size, LogicalSize::new(320.0, 352.0));
}

#[test]
fn desktop_menu_toggles_island_without_touching_startup_or_tray() {
    let host = Arc::new(MockDesktopHost::new());
    let mut bridge = UiBridge::new(AppState::new(layout()), host.clone());
    let tray = bridge.menu(MenuKind::Tray, None);
    for (label, enabled) in [("启用灵动岛", true), ("关闭灵动岛", false)] {
        let item = bridge
            .menu(MenuKind::DesktopBlank, None)
            .into_iter()
            .find(|item| item.label == label)
            .unwrap();
        assert!(item.enabled);
        assert_eq!(item.action, Some(MenuAction::ToggleDynamicIsland(enabled)));
        bridge.handle_menu_action(item.action.unwrap()).unwrap();
        assert_eq!(bridge.layout().settings.dynamic_island_enabled, enabled);
        assert_eq!(bridge.menu(MenuKind::Tray, None), tray);
        assert!(!host.start_with_windows());
    }
}

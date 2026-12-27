use icon_nest_domain::{
    DesktopItem, DomainCommand, DomainError, FENCE_PADDING, FenceAppearance, FenceIconAlignment,
    ICON_CELL_WIDTH, ItemAssignment, ItemCapabilities, ItemType, Layout, LogicalPoint, LogicalRect,
    LogicalSize, MonitorSnapshot, PixelRect, geometry, icon_grid_position,
    icon_grid_position_with_alignment, layout_engine, normalize_layout, validate_layout,
};

fn monitor(key: &str, primary: bool, x: i32, y: i32, width: u32, height: u32) -> MonitorSnapshot {
    MonitorSnapshot {
        key: key.to_owned(),
        device_name: format!("\\\\.\\DISPLAY-{key}"),
        bounds: PixelRect::new(x, y, width, height),
        work_area: PixelRect::new(x, y, width, height.saturating_sub(40)),
        scale_factor: 1.0,
        is_primary: primary,
    }
}

fn layout_with_monitors() -> Layout {
    Layout {
        monitors: vec![
            monitor("primary", true, 0, 0, 1920, 1080),
            monitor("secondary", false, -1920, 0, 1920, 1080),
        ],
        ..Layout::default()
    }
}

fn item(id: &str, item_type: ItemType) -> DesktopItem {
    DesktopItem {
        id: id.to_owned(),
        display_name: id.to_owned(),
        parsing_name: String::new(),
        item_type,
        capabilities: if item_type == ItemType::Virtual {
            ItemCapabilities::virtual_item()
        } else {
            ItemCapabilities::filesystem()
        },
        shortcut_target: String::new(),
        product_name: String::new(),
        icon_key: format!("icon:{id}"),
    }
}

#[test]
fn geometry_snaps_clamps_and_supports_negative_monitor_coordinates() {
    let work_area = LogicalRect::new(-1920.0, 0.0, 1920.0, 1040.0);
    assert_eq!(geometry::snap_to_grid(11.9), 8.0);
    assert_eq!(geometry::snap_to_grid(-13.9), -16.0);

    let point = geometry::clamp_origin(
        LogicalPoint::new(-4000.0, 2000.0),
        LogicalSize::new(400.0, 300.0),
        work_area,
    );
    assert_eq!(point, LogicalPoint::new(-1920.0, 740.0));

    let size = geometry::clamp_size(LogicalSize::new(50.0, 50.0), work_area);
    assert_eq!(size, LogicalSize::new(200.0, 120.0));
}

#[test]
fn create_move_resize_and_delete_fence_preserve_items_and_bounds() {
    let mut layout = layout_with_monitors();
    let fence = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(31.0, 47.0),
        LogicalSize::new(420.0, 320.0),
        None,
    )
    .expect("fence should be created");
    assert_eq!(fence.name, "未命名分区");
    assert_eq!(fence.origin, LogicalPoint::new(32.0, 48.0));
    assert_eq!(fence.z_order, 1);
    assert_eq!(layout.next_z_order, 2);

    layout_engine::assign_item(&mut layout, "item-a", fence.id, None).unwrap();
    layout_engine::assign_item(&mut layout, "item-b", fence.id, None).unwrap();

    layout_engine::rename_fence(&mut layout, fence.id, "  工作  ").unwrap();
    assert_eq!(layout.fences[0].name, "工作");

    layout_engine::move_fence(&mut layout, fence.id, LogicalPoint::new(5000.0, 5000.0)).unwrap();
    assert!(layout.fences[0].origin.x + layout.fences[0].size.width <= 1920.0);
    assert!(layout.fences[0].origin.y + layout.fences[0].size.height <= 1040.0);

    layout_engine::resize_fence(&mut layout, fence.id, LogicalSize::new(10.0, 10.0)).unwrap();
    assert_eq!(layout.fences[0].size, LogicalSize::new(200.0, 120.0));

    layout_engine::delete_fence(&mut layout, fence.id).unwrap();
    assert!(layout.fences.is_empty());
    assert_eq!(layout.assignments.len(), 2);
    assert!(
        layout
            .assignments
            .iter()
            .all(|assignment| assignment.is_free())
    );
    assert!(
        layout
            .assignments
            .iter()
            .all(|assignment| assignment.monitor_key.as_deref() == Some("primary"))
    );
    validate_layout(&layout).unwrap();
}

#[test]
fn locked_fence_rejects_mutation_but_allows_collapse_appearance_and_open() {
    let mut layout = layout_with_monitors();
    let fence = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("锁定区"),
    )
    .unwrap();
    layout_engine::set_fence_locked(&mut layout, fence.id, true).unwrap();

    assert_eq!(
        layout_engine::move_fence(&mut layout, fence.id, LogicalPoint::new(100.0, 100.0)),
        Err(DomainError::FenceLocked(fence.id))
    );
    assert_eq!(
        layout_engine::resize_fence(&mut layout, fence.id, LogicalSize::new(500.0, 400.0)),
        Err(DomainError::FenceLocked(fence.id))
    );
    assert_eq!(
        layout_engine::delete_fence(&mut layout, fence.id),
        Err(DomainError::FenceLocked(fence.id))
    );
    assert_eq!(
        layout_engine::assign_item(&mut layout, "item-a", fence.id, None),
        Err(DomainError::FenceLocked(fence.id))
    );

    layout_engine::set_fence_collapsed(&mut layout, fence.id, true).unwrap();
    assert!(layout.fences[0].collapsed);
    assert_eq!(layout.fences[0].size, LogicalSize::new(360.0, 260.0));
    let appearance = FenceAppearance {
        background_rgb: [12, 34, 56],
        opacity: 0.5,
        corner_radius: 20.0,
    };
    layout_engine::set_fence_appearance(&mut layout, fence.id, appearance.clone()).unwrap();
    assert_eq!(layout.fences[0].appearance, appearance);
}

#[test]
fn item_move_out_and_rename_migration_keep_unique_orders() {
    let mut layout = layout_with_monitors();
    let first = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("A"),
    )
    .unwrap();
    let second = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(480.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("B"),
    )
    .unwrap();

    layout_engine::assign_item(&mut layout, "one", first.id, None).unwrap();
    layout_engine::assign_item(&mut layout, "two", first.id, None).unwrap();
    layout_engine::assign_item(&mut layout, "three", first.id, None).unwrap();
    layout_engine::move_item(&mut layout, "three", first.id, 0).unwrap();

    let mut ordered: Vec<(&str, u32)> = layout
        .assignments
        .iter()
        .filter(|assignment| assignment.fence_id == Some(first.id))
        .map(|assignment| (assignment.item_id.as_str(), assignment.order))
        .collect();
    ordered.sort_by_key(|(_, order)| *order);
    assert_eq!(ordered, vec![("three", 0), ("one", 1), ("two", 2)]);

    layout_engine::assign_item(&mut layout, "one", second.id, Some(0)).unwrap();
    assert_eq!(
        layout_engine::migrate_item_id(&mut layout, "two", "two-renamed"),
        Ok(layout_engine::MigrateOutcome::Migrated)
    );
    assert_eq!(
        layout_engine::remove_item_from_fence(
            &mut layout,
            "three",
            Some("primary"),
            Some(LogicalPoint::new(9999.0, 9999.0)),
        ),
        Ok(())
    );
    validate_layout(&layout).unwrap();
}

#[test]
fn auto_classify_groups_items_sets_icons_and_undo_restores_layout() {
    let layout = layout_with_monitors();
    let mut state = icon_nest_domain::AppState::new(layout);
    let mut report = item("report.pdf", ItemType::File);
    report.display_name = "report.pdf".to_owned();
    report.parsing_name = "report.pdf".to_owned();
    let mut photo = item("photo.png", ItemType::File);
    photo.display_name = "photo.png".to_owned();
    photo.parsing_name = "photo.png".to_owned();
    let folder = item("Projects", ItemType::Folder);
    let shortcut = item("Browser", ItemType::Shortcut);
    state.replace_items_after_full_enumeration(vec![report, photo, folder, shortcut]);
    let before = state.layout.clone();

    let effects = state.apply(DomainCommand::AutoClassify).unwrap();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, icon_nest_domain::DomainEffect::PersistLayout))
    );
    assert!(state.layout.fences.iter().any(|fence| fence.name == "文档"));
    assert!(state.layout.fences.iter().any(|fence| fence.name == "图片"));
    assert!(
        state
            .layout
            .fences
            .iter()
            .any(|fence| fence.name == "文件夹")
    );
    assert!(
        state
            .layout
            .fences
            .iter()
            .any(|fence| fence.name == "浏览器")
    );
    assert!(
        state
            .layout
            .fences
            .iter()
            .any(|fence| fence.custom_icon.is_some())
    );

    state.apply(DomainCommand::UndoAutoClassify).unwrap();
    assert_eq!(state.layout, before);
    let no_undo = state.apply(DomainCommand::UndoAutoClassify).unwrap();
    assert!(no_undo.iter().any(|effect| matches!(
        effect,
        icon_nest_domain::DomainEffect::Notify {
            level: icon_nest_domain::NotifyLevel::Warning,
            ..
        }
    )));
}

#[test]
fn fill_alignment_distributes_icon_columns_across_fence_width() {
    let left = icon_grid_position(1, 360.0);
    assert_eq!(left.x, FENCE_PADDING + ICON_CELL_WIDTH);

    let fill = icon_grid_position_with_alignment(1, 360.0, FenceIconAlignment::Fill);
    assert_eq!(fill.x, 136.0);
    let last = icon_grid_position_with_alignment(2, 360.0, FenceIconAlignment::Fill);
    assert_eq!(last.x, 260.0);
    assert_eq!(last.x + ICON_CELL_WIDTH + FENCE_PADDING, 360.0);
}

#[test]
fn custom_fence_icon_validates_and_persists_in_layout() {
    let mut layout = layout_with_monitors();
    let fence = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("图标"),
    )
    .unwrap();
    layout_engine::set_fence_icon(&mut layout, fence.id, Some("⭐")).unwrap();
    assert_eq!(layout.fences[0].custom_icon.as_deref(), Some("⭐"));
    assert!(layout_engine::set_fence_icon(&mut layout, fence.id, Some("123456789")).is_err());
    layout_engine::set_fence_icon(&mut layout, fence.id, None).unwrap();
    assert_eq!(layout.fences[0].custom_icon, None);
    validate_layout(&layout).unwrap();
}

#[test]
fn normalize_repairs_duplicates_orphans_orders_and_primary_monitor() {
    let mut layout = layout_with_monitors();
    layout.monitors[0].is_primary = false;
    let fence_id = uuid::Uuid::new_v4();
    let mut fence = icon_nest_domain::Fence::new(
        fence_id,
        "   ",
        "secondary",
        LogicalPoint::new(9999.0, 9999.0),
        LogicalSize::new(400.0, 300.0),
        10,
        FenceAppearance::default(),
    );
    fence.collapsed = true;
    layout.fences.push(fence.clone());
    layout.fences.push(fence);
    layout
        .assignments
        .push(ItemAssignment::in_fence("dup", fence_id, 5));
    layout
        .assignments
        .push(ItemAssignment::in_fence("dup", fence_id, 7));
    layout.assignments.push(ItemAssignment {
        item_id: "orphan".to_owned(),
        fence_id: Some(uuid::Uuid::new_v4()),
        monitor_key: None,
        order: 99,
        free_position: Some(LogicalPoint::new(-9999.0, -9999.0)),
    });

    let normalized = normalize_layout(layout);
    assert!(normalized.warnings.len() >= 3);
    assert!(normalized.layout.monitors[0].is_primary);
    assert_eq!(normalized.layout.fences.len(), 1);
    assert_eq!(normalized.layout.fences[0].z_order, 1);
    assert_eq!(normalized.layout.next_z_order, 2);
    assert_eq!(normalized.layout.assignments.len(), 2);
    let orphan = normalized
        .layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == "orphan")
        .unwrap();
    assert!(orphan.is_free());
    assert_eq!(orphan.monitor_key.as_deref(), Some("primary"));
    validate_layout(&normalized.layout).unwrap();
}

#[test]
fn monitor_disconnect_displaces_fence_and_reconnect_restores_it() {
    let mut layout = layout_with_monitors();
    let fence = layout_engine::create_fence(
        &mut layout,
        "secondary",
        LogicalPoint::new(120.0, 80.0),
        LogicalSize::new(400.0, 300.0),
        Some("副屏"),
    )
    .unwrap();

    let disconnected = layout_engine::reconcile_monitors(
        layout.clone(),
        &[monitor("primary", true, 0, 0, 1920, 1080)],
    )
    .layout;
    let displaced = &disconnected.fences[0];
    assert_eq!(displaced.monitor_key, "primary");
    assert_eq!(
        displaced.preferred_monitor_key.as_deref(),
        Some("secondary")
    );
    assert_eq!(
        displaced.preferred_origin,
        Some(LogicalPoint::new(120.0, 80.0))
    );
    assert!(displaced.origin.x >= 0.0 && displaced.origin.y >= 0.0);

    let reconnected = layout_engine::reconcile_monitors(disconnected, &layout.monitors).layout;
    let restored = reconnected
        .fences
        .iter()
        .find(|item| item.id == fence.id)
        .unwrap();
    assert_eq!(restored.monitor_key, "secondary");
    assert_eq!(restored.origin, LogicalPoint::new(120.0, 80.0));
    assert!(restored.preferred_monitor_key.is_none());
}

#[test]
fn reducer_emits_effects_and_partial_enumeration_never_prunes_assignments() {
    let mut layout = layout_with_monitors();
    let state_items = vec![item("mock:file:1", ItemType::File)];
    let mut state = icon_nest_domain::AppState::new(layout.clone());
    layout = state.layout.clone();
    let _ = layout;

    let effects = state.replace_items_after_full_enumeration(state_items.clone());
    assert_eq!(state.layout.assignments.len(), 1);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, icon_nest_domain::DomainEffect::PersistLayout))
    );

    let mut effects = Vec::new();
    state.apply_desktop_event(
        icon_nest_domain::DesktopEvent::ShellOperationFailed {
            operation: "enumerate".to_owned(),
            message: "timeout".to_owned(),
        },
        &mut effects,
    );
    assert_eq!(state.layout.assignments.len(), 1);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        icon_nest_domain::DomainEffect::Notify {
            level: icon_nest_domain::NotifyLevel::Error,
            ..
        }
    )));

    let fence = layout_engine::create_fence(
        &mut state.layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 260.0),
        Some("测试"),
    )
    .unwrap();
    let effects = state
        .apply(DomainCommand::OpenItems {
            ids: vec!["mock:file:1".to_owned()],
        })
        .unwrap();
    assert_eq!(
        effects,
        vec![icon_nest_domain::DomainEffect::OpenItem(
            "mock:file:1".to_owned()
        )]
    );

    let effects = state
        .apply(DomainCommand::DeleteItems {
            ids: vec!["mock:file:1".to_owned()],
        })
        .unwrap();
    assert_eq!(
        effects,
        vec![icon_nest_domain::DomainEffect::DeleteItems(vec![
            "mock:file:1".to_owned()
        ])]
    );

    let effects = state
        .apply(DomainCommand::DeleteItems {
            ids: vec![fence.id.to_string()],
        })
        .unwrap();
    assert!(effects.is_empty());
}

#[test]
fn hit_test_respects_collapsed_height_and_z_order() {
    let mut layout = layout_with_monitors();
    let lower = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(40.0, 40.0),
        LogicalSize::new(360.0, 300.0),
        Some("lower"),
    )
    .unwrap();
    let upper = layout_engine::create_fence(
        &mut layout,
        "primary",
        LogicalPoint::new(60.0, 60.0),
        LogicalSize::new(360.0, 300.0),
        Some("upper"),
    )
    .unwrap();
    assert_eq!(
        layout_engine::hit_test_fence(&layout, "primary", LogicalPoint::new(100.0, 100.0)),
        Some(upper.id)
    );
    layout_engine::set_fence_collapsed(&mut layout, upper.id, true).unwrap();
    assert_eq!(
        layout_engine::hit_test_fence(&layout, "primary", LogicalPoint::new(100.0, 200.0)),
        Some(lower.id)
    );
}

#[test]
fn incremental_arrival_uses_monitor_local_order_and_keeps_entire_cell_visible() {
    let mut state = icon_nest_domain::AppState::new(layout_with_monitors());
    state.replace_items_after_full_enumeration(vec![
        item("a", ItemType::File),
        item("b", ItemType::File),
    ]);
    for id in ["a", "b"] {
        layout_engine::move_free_item(
            &mut state.layout,
            id,
            "secondary",
            Some(LogicalPoint::new(4000., 3000.)),
        )
        .unwrap();
    }
    state
        .apply(DomainCommand::ApplyDesktopEvent {
            event: icon_nest_domain::DesktopEvent::ItemsChanged(icon_nest_domain::ItemsChanged {
                added: vec![item("c", ItemType::File)],
                ..Default::default()
            }),
        })
        .unwrap();
    validate_layout(&state.layout).unwrap();
    assert_eq!(
        state.layout.assignments[0].free_position,
        Some(LogicalPoint::new(1832., 944.))
    );
}

#[test]
fn island_setting_is_idempotent_and_survives_classification_undo() {
    let mut state = icon_nest_domain::AppState::new(layout_with_monitors());
    state.replace_items_after_full_enumeration(vec![item("Projects", ItemType::Folder)]);
    let mut expected = state.layout.clone();
    state.apply(DomainCommand::AutoClassify).unwrap();
    assert_ne!(state.layout.fences, expected.fences);
    let enable = DomainCommand::SetDynamicIsland { enabled: true };
    assert_eq!(
        state.apply(enable.clone()).unwrap(),
        vec![icon_nest_domain::DomainEffect::PersistLayout]
    );
    assert!(state.apply(enable).unwrap().is_empty());
    state.apply(DomainCommand::UndoAutoClassify).unwrap();
    expected.settings.dynamic_island_enabled = true;
    assert_eq!(state.layout, expected);
}

#[test]
fn purpose_uses_local_signals_before_alias_and_requires_consistent_evidence() {
    use icon_nest_domain::classify_item;
    for (target, product, alias, expected) in [
        ("WINWORD.EXE", "", "文档", "办公"),
        ("Code.exe", "Visual Studio Code", "Chrome", "开发"),
        ("chrome.exe", "Google Chrome", "工作入口", "浏览器"),
        ("app.exe", "微信", "聊天", "通讯"),
        ("vlc.exe", "", "视频", "影音"),
        (r"Steam\steamapps\common\title.exe", "", "游戏入口", "游戏"),
        ("opaque.exe", "", "PowerToys", "工具"),
        ("unknown.exe", "", "steamboat", "其他"),
        ("chrome.exe", "Visual Studio Code", "Chrome", "其他"),
    ] {
        let mut input = item(alias, ItemType::Shortcut);
        input.shortcut_target = format!(r"C:\Apps\{target}");
        input.product_name = product.to_owned();
        assert_eq!(classify_item(&input).fence_name(), expected, "{target}");
    }
    assert_eq!(
        classify_item(&item("会议纪要.pdf", ItemType::File)).fence_name(),
        "办公"
    );
}

#[test]
fn unknown_apps_stay_put_and_overrides_yield_to_locked_fences() {
    let mut layout = layout_with_monitors();
    let unknown = item("unknown.exe", ItemType::File);
    assert_eq!(
        icon_nest_domain::classify_item(&item("123.pdf", ItemType::File)),
        icon_nest_domain::ItemCategory::Other
    );
    let before = layout.clone();
    icon_nest_domain::auto_classify(&mut layout, [&unknown]).unwrap();
    assert_eq!(layout, before);
    layout
        .settings
        .purpose_overrides
        .insert(unknown.display_name.clone(), "工具".into());
    icon_nest_domain::auto_classify(&mut layout, [&unknown]).unwrap();
    assert_eq!(layout.fences[0].name, "工具");
    layout.fences[0].locked = true;
    layout
        .settings
        .purpose_overrides
        .insert(unknown.display_name.clone(), "办公".into());
    let before = layout.clone();
    icon_nest_domain::auto_classify(&mut layout, [&unknown]).unwrap();
    assert_eq!(layout, before);
}

use std::collections::HashSet;

use uuid::Uuid;

use crate::error::DomainError;
use crate::geometry::{
    FenceIconAlignment, LogicalPoint, LogicalRect, LogicalSize, TITLE_BAR_HEIGHT, clamp_origin,
    clamp_size, snap_origin, snap_size,
};
use crate::layout::{
    NormalizedLayout, find_monitor, normalize_layout_with_monitors, primary_monitor,
};
use crate::model::{
    DEFAULT_FENCE_NAME, DesktopItem, Fence, FenceAppearance, FenceId, ItemAssignment, ItemId,
    Layout, MonitorKey, MonitorSnapshot, validate_custom_icon, validate_fence_name,
};

/// Fallback work area used only when a layout has no monitor snapshots yet.
const FALLBACK_WORK_AREA: LogicalRect = LogicalRect::new(0.0, 0.0, 1920.0, 1080.0);
/// Edge snapping threshold for pointer-driven move and resize operations.
pub const EDGE_SNAP_THRESHOLD: f32 = 8.0;

/// Outcome of migrating an assignment after a Shell item rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrateOutcome {
    Migrated,
    SourceMissing,
    TargetAlreadyExists,
}

/// Create a new expanded, unlocked fence and append it to the top layer.
pub fn create_fence(
    layout: &mut Layout,
    monitor_key: &str,
    origin: LogicalPoint,
    size: LogicalSize,
    name: Option<&str>,
) -> Result<Fence, DomainError> {
    if monitor_key.trim().is_empty() {
        return Err(DomainError::InvalidMonitor(
            "monitor_key must not be empty".to_owned(),
        ));
    }
    if !origin.is_finite() || !size.is_finite() {
        return Err(DomainError::InvalidGeometry(
            "fence origin and size must be finite".to_owned(),
        ));
    }

    let resolved_key = resolve_monitor_key(layout, Some(monitor_key));
    let work_area = work_area_for(layout, &resolved_key);
    let clamped_size = clamp_size(size, work_area);
    let neighbors = neighbor_rects(layout, &resolved_key, None);
    let snapped = snap_origin(
        origin,
        clamped_size,
        &neighbors,
        work_area,
        EDGE_SNAP_THRESHOLD,
    );
    let snapped = clamp_origin(snapped, clamped_size, work_area);

    let raw_name = name.unwrap_or(DEFAULT_FENCE_NAME);
    let trimmed = raw_name.trim();
    validate_fence_name(trimmed)?;

    let z_order = next_z_order(layout);
    let fence = Fence::new(
        Uuid::new_v4(),
        trimmed,
        resolved_key,
        snapped,
        clamped_size,
        z_order,
        layout.settings.default_appearance.clone(),
    );
    fence.validate()?;
    layout.fences.push(fence.clone());
    layout.next_z_order = z_order.saturating_add(1);
    Ok(fence)
}

/// Rename a fence after validating and trimming the new name.
pub fn rename_fence(layout: &mut Layout, id: FenceId, name: &str) -> Result<(), DomainError> {
    let trimmed = name.trim();
    validate_fence_name(trimmed)?;
    let fence = fence_mut(layout, id)?;
    fence.name = trimmed.to_owned();
    fence.validate()
}

/// Move a fence, snapping to neighboring fences and clamping to its work area.
pub fn move_fence(
    layout: &mut Layout,
    id: FenceId,
    origin: LogicalPoint,
) -> Result<(), DomainError> {
    if !origin.is_finite() {
        return Err(DomainError::InvalidGeometry(
            "fence origin must be finite".to_owned(),
        ));
    }
    let (monitor_key, size, locked) = {
        let fence = fence(layout, id)?;
        (fence.monitor_key.clone(), fence.size, fence.locked)
    };
    if locked {
        return Err(DomainError::FenceLocked(id));
    }
    let work_area = work_area_for(layout, &monitor_key);
    let neighbors = neighbor_rects(layout, &monitor_key, Some(id));
    let snapped = snap_origin(origin, size, &neighbors, work_area, EDGE_SNAP_THRESHOLD);
    let clamped = clamp_origin(snapped, size, work_area);

    let fence = fence_mut(layout, id)?;
    fence.origin = clamped;
    fence.preferred_monitor_key = None;
    fence.preferred_origin = None;
    Ok(())
}

/// Resize a fence, snapping to the grid and neighbors while respecting lock and
/// collapsed state constraints.
pub fn resize_fence(
    layout: &mut Layout,
    id: FenceId,
    size: LogicalSize,
) -> Result<(), DomainError> {
    resize_fence_at(layout, id, None, size)
}

/// Resize a fence and optionally move its origin so left/top edge drags stay
/// anchored at the opposite edge.
pub fn resize_fence_at(
    layout: &mut Layout,
    id: FenceId,
    requested_origin: Option<LogicalPoint>,
    size: LogicalSize,
) -> Result<(), DomainError> {
    if !size.is_finite() {
        return Err(DomainError::InvalidGeometry(
            "fence size must be finite".to_owned(),
        ));
    }
    if requested_origin.is_some_and(|origin| !origin.is_finite()) {
        return Err(DomainError::InvalidGeometry(
            "fence origin must be finite".to_owned(),
        ));
    }
    let (monitor_key, mut origin, collapsed, locked, expanded_height) = {
        let fence = fence(layout, id)?;
        (
            fence.monitor_key.clone(),
            fence.origin,
            fence.collapsed,
            fence.locked,
            fence.size.height,
        )
    };
    if locked {
        return Err(DomainError::FenceLocked(id));
    }
    let previous_origin = origin;
    if let Some(requested_origin) = requested_origin {
        origin = requested_origin;
    }

    let requested = if collapsed {
        LogicalSize::new(size.width, expanded_height)
    } else {
        size
    };
    let work_area = work_area_for(layout, &monitor_key);
    let neighbors = neighbor_rects(layout, &monitor_key, Some(id));
    let snapped = snap_size(
        origin,
        requested,
        &neighbors,
        work_area,
        EDGE_SNAP_THRESHOLD,
    );
    let clamped = clamp_size(snapped, work_area);
    // Grid snapping changes the extent. Keep the far edge fixed when
    // the user grabbed the top or left instead of translating the fence.
    if origin.y != previous_origin.y && !collapsed {
        origin.y += requested.height - clamped.height;
    }
    if origin.x != previous_origin.x {
        origin.x += requested.width - clamped.width;
    }
    origin = clamp_origin(origin, clamped, work_area);

    let fence = fence_mut(layout, id)?;
    fence.size = clamped;
    fence.origin = origin;
    fence.preferred_monitor_key = None;
    fence.preferred_origin = None;
    Ok(())
}

/// Delete a fence and return its items to the free desktop on the same monitor.
pub fn delete_fence(layout: &mut Layout, id: FenceId) -> Result<(), DomainError> {
    let index = layout
        .fences
        .iter()
        .position(|fence| fence.id == id)
        .ok_or(DomainError::FenceNotFound(id))?;
    if layout.fences[index].locked {
        return Err(DomainError::FenceLocked(id));
    }
    let monitor_key = layout.fences[index].monitor_key.clone();
    layout.fences.remove(index);

    let mut released: Vec<ItemAssignment> = layout
        .assignments
        .iter()
        .filter(|assignment| assignment.fence_id == Some(id))
        .cloned()
        .collect();
    released.sort_by_key(|assignment| assignment.order);

    let next_order = next_free_order(layout, &monitor_key);
    layout
        .assignments
        .retain(|assignment| assignment.fence_id != Some(id));
    for (offset, mut assignment) in released.into_iter().enumerate() {
        assignment.fence_id = None;
        assignment.monitor_key = Some(monitor_key.clone());
        assignment.free_position = None;
        assignment.order = next_order.saturating_add(offset as u32);
        layout.assignments.push(assignment);
    }

    normalize_orders(layout);
    compress_z_orders(layout);
    Ok(())
}

/// Toggle or explicitly set the collapsed state. Allowed while locked.
pub fn set_fence_collapsed(
    layout: &mut Layout,
    id: FenceId,
    collapsed: bool,
) -> Result<(), DomainError> {
    let fence = fence_mut(layout, id)?;
    fence.collapsed = collapsed;
    Ok(())
}

/// Toggle or explicitly set the locked state.
pub fn set_fence_locked(layout: &mut Layout, id: FenceId, locked: bool) -> Result<(), DomainError> {
    let fence = fence_mut(layout, id)?;
    fence.locked = locked;
    Ok(())
}

/// Update fence appearance. Allowed while locked; validates before mutation.
pub fn set_fence_appearance(
    layout: &mut Layout,
    id: FenceId,
    appearance: FenceAppearance,
) -> Result<(), DomainError> {
    appearance.validate()?;
    let fence = fence_mut(layout, id)?;
    fence.appearance = appearance;
    Ok(())
}

/// Update a fence's optional custom title icon. Allowed while locked.
pub fn set_fence_icon(
    layout: &mut Layout,
    id: FenceId,
    icon: Option<&str>,
) -> Result<(), DomainError> {
    let normalized = icon.map(str::trim).filter(|icon| !icon.is_empty());
    if let Some(icon) = normalized {
        validate_custom_icon(icon)?;
    }
    let fence = fence_mut(layout, id)?;
    fence.custom_icon = normalized.map(str::to_owned);
    Ok(())
}

/// Update a fence's horizontal icon alignment. Allowed while locked.
pub fn set_fence_icon_alignment(
    layout: &mut Layout,
    id: FenceId,
    alignment: FenceIconAlignment,
) -> Result<(), DomainError> {
    let fence = fence_mut(layout, id)?;
    fence.icon_alignment = alignment;
    Ok(())
}

/// Move a fence to the highest layer without changing assignments.
pub fn bring_fence_to_front(layout: &mut Layout, id: FenceId) -> Result<(), DomainError> {
    let mut ordered: Vec<Fence> = layout.fences.to_vec();
    ordered.sort_by_key(|fence| fence.z_order);
    let Some(position) = ordered.iter().position(|fence| fence.id == id) else {
        return Err(DomainError::FenceNotFound(id));
    };
    let selected = ordered.remove(position);
    ordered.push(selected);
    for (index, fence) in ordered.into_iter().enumerate() {
        if let Some(target) = layout.fences.iter_mut().find(|item| item.id == fence.id) {
            target.z_order = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }
    }
    layout.next_z_order = u32::try_from(layout.fences.len().saturating_add(1)).unwrap_or(u32::MAX);
    Ok(())
}

/// Assign or move an item into a fence.
pub fn assign_item(
    layout: &mut Layout,
    item_id: &str,
    fence_id: FenceId,
    order: Option<u32>,
) -> Result<(), DomainError> {
    assign_items(layout, &[item_id.to_owned()], fence_id, order)
}

/// Validate the whole selection before removing any source assignments. The
/// insertion index counts only items that remain in the destination.
pub fn assign_items(
    layout: &mut Layout,
    ids: &[ItemId],
    fence_id: FenceId,
    order: Option<u32>,
) -> Result<(), DomainError> {
    if fence(layout, fence_id)?.locked {
        return Err(DomainError::FenceLocked(fence_id));
    }
    let mut selected = HashSet::new();
    for id in ids {
        selected.insert(validate_item_id(id)?);
    }
    let mut moved = Vec::new();
    let mut remaining = Vec::new();
    for assignment in &layout.assignments {
        if selected.remove(assignment.item_id.as_str()) {
            if let Some(source) = assignment.fence_id
                && fence(layout, source)?.locked
            {
                return Err(DomainError::FenceLocked(source));
            }
            if order.is_some() || assignment.fence_id != Some(fence_id) {
                moved.push(assignment.clone());
                continue;
            }
        }
        if assignment.fence_id == Some(fence_id) {
            remaining.push(assignment.clone());
        }
    }
    moved.sort_by_key(|item| item.order);
    for id in ids {
        if selected.remove(id.as_str()) {
            moved.push(ItemAssignment::in_fence(id.clone(), fence_id, 0));
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    remaining.sort_by_key(|item| item.order);
    let index = order.map_or(remaining.len(), |value| {
        (value as usize).min(remaining.len())
    });
    let moved_ids: HashSet<_> = moved.iter().map(|item| item.item_id.as_str()).collect();
    layout.assignments.retain(|item| {
        item.fence_id != Some(fence_id) && !moved_ids.contains(item.item_id.as_str())
    });
    remaining.splice(index..index, moved);
    layout.assignments.extend(
        remaining
            .into_iter()
            .enumerate()
            .map(|(index, item)| ItemAssignment::in_fence(item.item_id, fence_id, index as u32)),
    );
    normalize_orders(layout);
    Ok(())
}

/// Move an item to an explicit order inside a fence.
pub fn move_item(
    layout: &mut Layout,
    item_id: &str,
    fence_id: FenceId,
    order: u32,
) -> Result<(), DomainError> {
    assign_item(layout, item_id, fence_id, Some(order))
}

/// Detach an item from its fence and place it on the free desktop.
pub fn remove_item_from_fence(
    layout: &mut Layout,
    item_id: &str,
    monitor_key: Option<&str>,
    position: Option<LogicalPoint>,
) -> Result<(), DomainError> {
    let item_id = validate_item_id(item_id)?;
    let Some(existing) = layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == item_id)
        .cloned()
    else {
        return Err(DomainError::ItemNotFound(item_id.to_owned()));
    };

    let Some(source_fence_id) = existing.fence_id else {
        return Err(DomainError::InvalidAssignment(format!(
            "item '{item_id}' is not inside a fence"
        )));
    };
    let source_fence = fence(layout, source_fence_id)?;
    if source_fence.locked {
        return Err(DomainError::FenceLocked(source_fence_id));
    }
    let source_monitor = Some(source_fence.monitor_key.clone());

    let target_monitor = resolve_monitor_key(layout, monitor_key.or(source_monitor.as_deref()));
    let clamped_position = position
        .map(|point| {
            if point.is_finite() {
                Ok(clamp_origin(
                    point,
                    crate::geometry::ICON_CELL_SIZE,
                    work_area_for(layout, &target_monitor),
                ))
            } else {
                Err(DomainError::InvalidAssignment(
                    "free_position must be finite".to_owned(),
                ))
            }
        })
        .transpose()?;

    let next_order = next_free_order(layout, &target_monitor);
    let assignment = layout
        .assignments
        .iter_mut()
        .find(|assignment| assignment.item_id == item_id)
        .ok_or_else(|| DomainError::ItemNotFound(item_id.to_owned()))?;
    assignment.fence_id = None;
    assignment.monitor_key = Some(target_monitor);
    assignment.free_position = clamped_position;
    assignment.order = next_order;
    normalize_orders(layout);
    Ok(())
}

/// Set or clear the explicit position of a free-desktop item.
pub fn set_free_item_position(
    layout: &mut Layout,
    item_id: &str,
    position: Option<LogicalPoint>,
) -> Result<(), DomainError> {
    let item_id = validate_item_id(item_id)?;
    let existing = layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == item_id)
        .cloned()
        .ok_or_else(|| DomainError::ItemNotFound(item_id.to_owned()))?;
    if existing.fence_id.is_some() {
        return Err(DomainError::InvalidAssignment(format!(
            "item '{item_id}' is inside a fence and cannot have a free position"
        )));
    }
    let monitor_key = resolve_monitor_key(layout, existing.monitor_key.as_deref());
    let clamped = position
        .map(|point| {
            if point.is_finite() {
                Ok(clamp_origin(
                    point,
                    crate::geometry::ICON_CELL_SIZE,
                    work_area_for(layout, &monitor_key),
                ))
            } else {
                Err(DomainError::InvalidAssignment(
                    "free_position must be finite".to_owned(),
                ))
            }
        })
        .transpose()?;
    let assignment = layout
        .assignments
        .iter_mut()
        .find(|assignment| assignment.item_id == item_id)
        .ok_or_else(|| DomainError::ItemNotFound(item_id.to_owned()))?;
    assignment.monitor_key = Some(monitor_key);
    assignment.free_position = clamped;
    Ok(())
}

/// Move a free-desktop item to a specific monitor and optional free position.
pub fn move_free_item(
    layout: &mut Layout,
    item_id: &str,
    monitor_key: &str,
    position: Option<LogicalPoint>,
) -> Result<(), DomainError> {
    let item_id = validate_item_id(item_id)?;
    let existing = layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == item_id)
        .cloned()
        .ok_or_else(|| DomainError::ItemNotFound(item_id.to_owned()))?;
    if existing.fence_id.is_some() {
        return Err(DomainError::InvalidAssignment(format!(
            "item '{item_id}' is inside a fence and cannot be moved as a free item"
        )));
    }
    if monitor_key.trim().is_empty() {
        return Err(DomainError::InvalidMonitor(
            "monitor_key must not be empty".to_owned(),
        ));
    }
    let resolved_monitor = resolve_monitor_key(layout, Some(monitor_key));
    let clamped = position
        .map(|point| {
            if point.is_finite() {
                Ok(clamp_origin(
                    point,
                    crate::geometry::ICON_CELL_SIZE,
                    work_area_for(layout, &resolved_monitor),
                ))
            } else {
                Err(DomainError::InvalidAssignment(
                    "free_position must be finite".to_owned(),
                ))
            }
        })
        .transpose()?;
    let assignment = layout
        .assignments
        .iter_mut()
        .find(|assignment| assignment.item_id == item_id)
        .ok_or_else(|| DomainError::ItemNotFound(item_id.to_owned()))?;
    assignment.monitor_key = Some(resolved_monitor);
    assignment.free_position = clamped;
    normalize_orders(layout);
    Ok(())
}

/// Remove assignments for deleted items and compact the remaining group orders.
pub fn delete_items_assignments(layout: &mut Layout, item_ids: &[ItemId]) -> usize {
    let ids: HashSet<&str> = item_ids.iter().map(String::as_str).collect();
    let before = layout.assignments.len();
    layout
        .assignments
        .retain(|assignment| !ids.contains(assignment.item_id.as_str()));
    normalize_orders(layout);
    before.saturating_sub(layout.assignments.len())
}

/// Migrate an existing assignment when Shell reports an external rename.
pub fn migrate_item_id(
    layout: &mut Layout,
    old_id: &str,
    new_id: &str,
) -> Result<MigrateOutcome, DomainError> {
    let old_id = validate_item_id(old_id)?;
    let new_id = validate_item_id(new_id)?;
    if old_id == new_id {
        return Ok(MigrateOutcome::SourceMissing);
    }
    let Some(source_index) = layout
        .assignments
        .iter()
        .position(|assignment| assignment.item_id == old_id)
    else {
        return Ok(MigrateOutcome::SourceMissing);
    };
    if layout
        .assignments
        .iter()
        .any(|assignment| assignment.item_id == new_id)
    {
        layout.assignments.remove(source_index);
        normalize_orders(layout);
        return Ok(MigrateOutcome::TargetAlreadyExists);
    }

    layout.assignments[source_index].item_id = new_id.to_owned();
    Ok(MigrateOutcome::Migrated)
}

/// Ensure newly enumerated items have free-desktop assignments.
pub fn ensure_free_assignments(layout: &mut Layout, items: &[DesktopItem]) -> usize {
    let primary_key = resolve_monitor_key(layout, None);
    let mut added = 0;
    let mut order = next_free_order(layout, &primary_key);
    let mut existing: HashSet<_> = layout
        .assignments
        .iter()
        .map(|a| a.item_id.clone())
        .collect();
    for item in items {
        if item.id.trim().is_empty() || !existing.insert(item.id.clone()) {
            continue;
        }
        layout.assignments.push(ItemAssignment::free(
            item.id.clone(),
            Some(primary_key.clone()),
            order,
            None,
        ));
        added += 1;
        order = order.saturating_add(1);
    }
    if added > 0 {
        normalize_orders(layout);
    }
    added
}

/// Drop assignments for items absent from a completed full enumeration.
pub fn prune_assignments_after_full_enumeration(
    layout: &mut Layout,
    existing_item_ids: &[ItemId],
) -> usize {
    let existing: HashSet<&str> = existing_item_ids.iter().map(String::as_str).collect();
    let before = layout.assignments.len();
    layout
        .assignments
        .retain(|assignment| existing.contains(assignment.item_id.as_str()));
    normalize_orders(layout);
    before.saturating_sub(layout.assignments.len())
}

/// Reconcile persisted fences and free positions with live monitors.
///
/// A fence on a disconnected monitor is displaced to the primary monitor while
/// retaining its preferred monitor and origin. When that monitor reconnects,
/// the original placement is restored if it still fits the new work area.
#[must_use]
pub fn reconcile_monitors(layout: Layout, monitors: &[MonitorSnapshot]) -> NormalizedLayout {
    normalize_layout_with_monitors(layout, monitors)
}

/// Return the topmost fence at a logical point on the given monitor.
#[must_use]
pub fn hit_test_fence(layout: &Layout, monitor_key: &str, point: LogicalPoint) -> Option<FenceId> {
    if !point.is_finite() {
        return None;
    }
    layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
        .filter(|fence| {
            let height = if fence.collapsed {
                TITLE_BAR_HEIGHT
            } else {
                fence.size.height
            };
            LogicalRect::new(fence.origin.x, fence.origin.y, fence.size.width, height)
                .contains_point(point)
        })
        .max_by_key(|fence| fence.z_order)
        .map(|fence| fence.id)
}

fn fence(layout: &Layout, id: FenceId) -> Result<&Fence, DomainError> {
    layout
        .fences
        .iter()
        .find(|fence| fence.id == id)
        .ok_or(DomainError::FenceNotFound(id))
}

fn fence_mut(layout: &mut Layout, id: FenceId) -> Result<&mut Fence, DomainError> {
    layout
        .fences
        .iter_mut()
        .find(|fence| fence.id == id)
        .ok_or(DomainError::FenceNotFound(id))
}

fn validate_item_id(item_id: &str) -> Result<&str, DomainError> {
    if item_id.trim().is_empty() {
        return Err(DomainError::InvalidAssignment(
            "item_id must not be empty".to_owned(),
        ));
    }
    Ok(item_id)
}

fn resolve_monitor_key(layout: &Layout, requested: Option<&str>) -> MonitorKey {
    if let Some(requested) = requested
        && !requested.trim().is_empty()
        && (layout.monitors.is_empty() || find_monitor(&layout.monitors, requested).is_some())
    {
        return requested.to_owned();
    }
    primary_monitor(&layout.monitors)
        .map(|monitor| monitor.key.clone())
        .or_else(|| requested.map(str::to_owned))
        .unwrap_or_else(|| "primary".to_owned())
}

fn work_area_for(layout: &Layout, monitor_key: &str) -> LogicalRect {
    find_monitor(&layout.monitors, monitor_key)
        .or_else(|| primary_monitor(&layout.monitors))
        .map(MonitorSnapshot::logical_work_area)
        .unwrap_or(FALLBACK_WORK_AREA)
}

fn neighbor_rects(
    layout: &Layout,
    monitor_key: &str,
    exclude: Option<FenceId>,
) -> Vec<LogicalRect> {
    layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
        .filter(|fence| Some(fence.id) != exclude)
        .map(|fence| {
            LogicalRect::new(
                fence.origin.x,
                fence.origin.y,
                fence.size.width,
                if fence.collapsed {
                    TITLE_BAR_HEIGHT
                } else {
                    fence.size.height
                },
            )
        })
        .collect()
}

fn next_z_order(layout: &Layout) -> u32 {
    let after_existing = layout
        .fences
        .iter()
        .map(|fence| fence.z_order)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    after_existing.max(layout.next_z_order.max(1))
}

fn compress_z_orders(layout: &mut Layout) {
    let mut ordered: Vec<(u32, usize)> = layout
        .fences
        .iter()
        .enumerate()
        .map(|(index, fence)| (fence.z_order, index))
        .collect();
    ordered.sort_by_key(|&(z_order, index)| (z_order, index));
    for (rank, (_, index)) in ordered.into_iter().enumerate() {
        layout.fences[index].z_order = u32::try_from(rank + 1).unwrap_or(u32::MAX);
    }
    layout.next_z_order = u32::try_from(layout.fences.len().saturating_add(1)).unwrap_or(u32::MAX);
}

fn next_free_order(layout: &Layout, monitor_key: &str) -> u32 {
    layout
        .assignments
        .iter()
        .filter(|assignment| {
            assignment.fence_id.is_none() && assignment.monitor_key.as_deref() == Some(monitor_key)
        })
        .map(|assignment| assignment.order)
        .max()
        .map_or(0, |order| order.saturating_add(1))
}

fn normalize_orders(layout: &mut Layout) {
    crate::layout::normalize_group_orders(&mut layout.assignments);
}

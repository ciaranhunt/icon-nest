use std::collections::{BTreeMap, HashSet};

use uuid::Uuid;

use crate::SCHEMA_VERSION;
use crate::error::DomainError;
use crate::geometry::{
    LogicalRect, MAX_FENCE_SIZE, MIN_FENCE_HEIGHT, MIN_FENCE_WIDTH, clamp_origin, clamp_size,
};
use crate::model::{
    Fence, FenceAppearance, ItemAssignment, Layout, MonitorSnapshot, sanitize_custom_icon,
    sanitize_fence_name, validate_fence_name,
};

/// Result of normalizing a loaded layout, including human-readable diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedLayout {
    pub layout: Layout,
    pub warnings: Vec<String>,
}

impl NormalizedLayout {
    #[must_use]
    pub fn into_layout(self) -> Layout {
        self.layout
    }
}

#[must_use]
pub fn primary_monitor(monitors: &[MonitorSnapshot]) -> Option<&MonitorSnapshot> {
    monitors
        .iter()
        .find(|monitor| monitor.is_primary)
        .or_else(|| monitors.first())
}

pub fn find_monitor<'a>(monitors: &'a [MonitorSnapshot], key: &str) -> Option<&'a MonitorSnapshot> {
    monitors.iter().find(|monitor| monitor.key == key)
}

/// Normalize a layout using the monitor snapshot stored inside it.
///
/// Normalization is intentionally tolerant: duplicate records, orphaned
/// assignments, invalid names, missing primaries, and out-of-bounds geometry
/// are repaired while preserving as much user data as possible.
#[must_use]
pub fn normalize_layout(mut layout: Layout) -> NormalizedLayout {
    let mut warnings = Vec::new();
    if layout.schema_version != SCHEMA_VERSION {
        warnings.push(format!(
            "layout schema_version {} does not match supported version {SCHEMA_VERSION}",
            layout.schema_version
        ));
    }

    layout.monitors = normalize_monitors(std::mem::take(&mut layout.monitors), &mut warnings);
    layout.fences = normalize_fences(
        std::mem::take(&mut layout.fences),
        &layout.monitors,
        &mut warnings,
    );
    layout.assignments = normalize_assignments(
        std::mem::take(&mut layout.assignments),
        &layout.monitors,
        &layout.fences,
        &mut warnings,
    );
    normalize_settings(&mut layout.settings, &mut warnings);
    layout.next_z_order = layout
        .fences
        .iter()
        .map(|fence| fence.z_order)
        .max()
        .unwrap_or(0)
        .saturating_add(1);

    NormalizedLayout { layout, warnings }
}

/// Normalize a layout against a freshly enumerated set of live monitors.
#[must_use]
pub fn normalize_layout_with_monitors(
    mut layout: Layout,
    monitors: &[MonitorSnapshot],
) -> NormalizedLayout {
    layout.monitors = monitors.to_vec();
    normalize_layout(layout)
}

fn normalize_monitors(
    monitors: Vec<MonitorSnapshot>,
    warnings: &mut Vec<String>,
) -> Vec<MonitorSnapshot> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(monitors.len());
    for monitor in monitors {
        if let Err(error) = monitor.validate() {
            warnings.push(format!(
                "dropped invalid monitor snapshot '{}': {error}",
                monitor.key
            ));
            continue;
        }
        if !seen.insert(monitor.key.clone()) {
            warnings.push(format!("dropped duplicate monitor '{}'", monitor.key));
            continue;
        }
        normalized.push(monitor);
    }

    if !normalized.is_empty() && !normalized.iter().any(|monitor| monitor.is_primary) {
        warnings.push("no primary monitor was marked; selected the first monitor".to_owned());
        normalized[0].is_primary = true;
    }

    normalized
}

fn normalize_fences(
    fences: Vec<Fence>,
    monitors: &[MonitorSnapshot],
    warnings: &mut Vec<String>,
) -> Vec<Fence> {
    let mut seen_ids = HashSet::new();
    let mut normalized = Vec::with_capacity(fences.len());
    let primary_key = primary_monitor(monitors).map(|monitor| monitor.key.clone());
    let monitor_keys: HashSet<&str> = monitors
        .iter()
        .map(|monitor| monitor.key.as_str())
        .collect();

    for mut fence in fences {
        if fence.id.is_nil() {
            warnings.push("dropped fence with nil id".to_owned());
            continue;
        }
        if !seen_ids.insert(fence.id) {
            warnings.push(format!("dropped duplicate fence {}", fence.id));
            continue;
        }

        let sanitized = sanitize_fence_name(&fence.name);
        if sanitized != fence.name {
            warnings.push(format!(
                "sanitized fence '{}' name from '{}' to '{}'",
                fence.id, fence.name, sanitized
            ));
            fence.name = sanitized;
        }

        let mut resolved_monitor_key = fence.monitor_key.clone();
        let preferred_available = fence
            .preferred_monitor_key
            .as_deref()
            .filter(|key| monitor_keys.contains(key))
            .map(str::to_owned);
        if let Some(preferred_key) = preferred_available {
            let mut candidate = fence.clone();
            candidate.monitor_key = preferred_key.clone();
            if let Some(origin) = fence.preferred_origin {
                candidate.origin = origin;
            }
            if let Some(monitor) = find_monitor(monitors, &preferred_key) {
                let area = monitor.logical_work_area();
                if origin_fits(candidate.origin, candidate.size, area) {
                    fence.monitor_key = preferred_key.clone();
                    fence.origin = candidate.origin;
                    fence.preferred_monitor_key = None;
                    fence.preferred_origin = None;
                    resolved_monitor_key = preferred_key;
                    warnings.push(format!(
                        "restored fence '{}' to reconnected monitor '{}'",
                        fence.id, fence.monitor_key
                    ));
                } else {
                    warnings.push(format!(
                        "fence '{}' did not fit on reconnected monitor '{}'; kept on '{}'",
                        fence.id, preferred_key, fence.monitor_key
                    ));
                    resolved_monitor_key = fence.monitor_key.clone();
                }
            }
        }

        if !monitors.is_empty() && !monitor_keys.contains(resolved_monitor_key.as_str()) {
            let fallback = primary_key
                .clone()
                .unwrap_or_else(|| resolved_monitor_key.clone());
            if fence.preferred_monitor_key.is_none() {
                fence.preferred_monitor_key = Some(resolved_monitor_key);
                fence.preferred_origin = Some(fence.origin);
            }
            fence.monitor_key = fallback.clone();
            resolved_monitor_key = fallback;
            warnings.push(format!(
                "fence '{}' referenced missing monitor; moved to '{}'",
                fence.id, fence.monitor_key
            ));
        }

        if let Some(monitor) = find_monitor(monitors, &resolved_monitor_key) {
            let work_area = monitor.logical_work_area();
            fence.size = clamp_size(fence.size, work_area);
            fence.origin = clamp_origin(fence.origin, fence.size, work_area);
        } else {
            if !fence.origin.is_finite() {
                fence.origin = Default::default();
            }
            if !fence.size.is_finite() {
                fence.size = crate::geometry::LogicalSize::new(
                    crate::geometry::DEFAULT_FENCE_WIDTH,
                    crate::geometry::DEFAULT_FENCE_HEIGHT,
                );
            }
            fence.size.width = fence.size.width.clamp(MIN_FENCE_WIDTH, MAX_FENCE_SIZE);
            fence.size.height = fence.size.height.clamp(MIN_FENCE_HEIGHT, MAX_FENCE_SIZE);
        }

        if fence.appearance.validate().is_err() {
            warnings.push(format!("reset invalid appearance on fence '{}'", fence.id));
            fence.appearance = FenceAppearance::default();
        }
        if let Some(icon) = fence.custom_icon.as_deref() {
            let sanitized = sanitize_custom_icon(Some(icon));
            if sanitized.as_deref() != Some(icon) {
                warnings.push(format!("sanitized custom icon on fence '{}'", fence.id));
                fence.custom_icon = sanitized;
            }
        }

        normalized.push(fence);
    }

    let mut order: Vec<usize> = (0..normalized.len()).collect();
    order.sort_by_key(|&index| (normalized[index].z_order, index));
    for (rank, &index) in order.iter().enumerate() {
        normalized[index].z_order = u32::try_from(rank + 1).unwrap_or(u32::MAX);
    }

    normalized
}

fn normalize_assignments(
    assignments: Vec<ItemAssignment>,
    monitors: &[MonitorSnapshot],
    fences: &[Fence],
    warnings: &mut Vec<String>,
) -> Vec<ItemAssignment> {
    let fence_ids: HashSet<Uuid> = fences.iter().map(|fence| fence.id).collect();
    let fence_monitors: BTreeMap<Uuid, String> = fences
        .iter()
        .map(|fence| (fence.id, fence.monitor_key.clone()))
        .collect();
    let primary = primary_monitor(monitors);
    let mut seen_items = HashSet::new();
    let mut normalized = Vec::with_capacity(assignments.len());

    for mut assignment in assignments {
        if assignment.item_id.trim().is_empty() {
            warnings.push("dropped assignment with empty item_id".to_owned());
            continue;
        }
        if !seen_items.insert(assignment.item_id.clone()) {
            warnings.push(format!(
                "dropped duplicate assignment for item '{}'",
                assignment.item_id
            ));
            continue;
        }

        if let Some(fence_id) = assignment.fence_id
            && !fence_ids.contains(&fence_id)
        {
            warnings.push(format!(
                "assignment for item '{}' referenced missing fence '{}'; downgraded to free desktop",
                assignment.item_id, fence_id
            ));
            assignment.fence_id = None;
            assignment.monitor_key = Some(
                assignment
                    .monitor_key
                    .take()
                    .or_else(|| fence_monitors.get(&fence_id).cloned())
                    .or_else(|| primary.map(|monitor| monitor.key.clone()))
                    .unwrap_or_default(),
            )
            .filter(|key| !key.is_empty());
            assignment.free_position = None;
        }

        if assignment.fence_id.is_some() {
            assignment.monitor_key = None;
            assignment.free_position = None;
        } else {
            assignment.monitor_key = normalize_free_monitor(
                assignment.monitor_key,
                monitors,
                &assignment.item_id,
                warnings,
            );
            assignment.free_position = normalize_free_position(
                assignment.free_position,
                assignment.monitor_key.as_deref(),
                monitors,
                &assignment.item_id,
                warnings,
            );
        }

        normalized.push(assignment);
    }

    normalize_group_orders(&mut normalized);
    normalized
}

fn normalize_free_monitor(
    monitor_key: Option<String>,
    monitors: &[MonitorSnapshot],
    item_id: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    let primary = primary_monitor(monitors);
    match monitor_key {
        Some(key) if find_monitor(monitors, &key).is_some() => Some(key),
        Some(key) if !monitors.is_empty() => {
            warnings.push(format!(
                "free item '{item_id}' referenced missing monitor '{key}'; moved to primary"
            ));
            primary.map(|monitor| monitor.key.clone())
        }
        Some(key) => Some(key),
        None => primary.map(|monitor| monitor.key.clone()),
    }
}

fn normalize_free_position(
    position: Option<crate::geometry::LogicalPoint>,
    monitor_key: Option<&str>,
    monitors: &[MonitorSnapshot],
    item_id: &str,
    warnings: &mut Vec<String>,
) -> Option<crate::geometry::LogicalPoint> {
    let position = position?;
    if !position.is_finite() {
        warnings.push(format!(
            "cleared non-finite free position for item '{item_id}'"
        ));
        return None;
    }
    let work_area: Option<LogicalRect> = monitor_key
        .and_then(|key| find_monitor(monitors, key))
        .or_else(|| primary_monitor(monitors))
        .map(MonitorSnapshot::logical_work_area);
    let Some(work_area) = work_area else {
        return Some(position);
    };
    let clamped = clamp_origin(position, crate::geometry::ICON_CELL_SIZE, work_area);
    if clamped != position {
        warnings.push(format!(
            "clamped free position for item '{item_id}' into its monitor work area"
        ));
    }
    Some(clamped)
}

pub(crate) fn normalize_group_orders(assignments: &mut [ItemAssignment]) {
    let mut groups: BTreeMap<(Option<Uuid>, Option<String>), Vec<usize>> = BTreeMap::new();
    for (index, assignment) in assignments.iter().enumerate() {
        let key = if let Some(fence_id) = assignment.fence_id {
            (Some(fence_id), None)
        } else {
            (None, assignment.monitor_key.clone())
        };
        groups.entry(key).or_default().push(index);
    }

    for mut indices in groups.into_values() {
        indices.sort_by_key(|&index| (assignments[index].order, index));
        for (order, index) in indices.into_iter().enumerate() {
            assignments[index].order = u32::try_from(order).unwrap_or(u32::MAX);
        }
    }
}

fn normalize_settings(settings: &mut crate::model::AppSettings, warnings: &mut Vec<String>) {
    if let Err(error) = settings.default_appearance.validate() {
        warnings.push(format!("reset invalid default fence appearance: {error}"));
        settings.default_appearance = FenceAppearance::default();
    }
    if settings.language != "zh-CN" {
        warnings.push(format!(
            "unsupported language '{}'; reset to zh-CN",
            settings.language
        ));
        settings.language = "zh-CN".to_owned();
    }
}

fn origin_fits(
    origin: crate::geometry::LogicalPoint,
    size: crate::geometry::LogicalSize,
    area: LogicalRect,
) -> bool {
    origin.is_finite()
        && size.is_finite()
        && origin.x >= area.x
        && origin.y >= area.y
        && origin.x + size.width <= area.right()
        && origin.y + size.height <= area.bottom()
}

/// Validate that a layout satisfies the schema invariants without repairing it.
pub fn validate_layout(layout: &Layout) -> Result<(), DomainError> {
    if layout.schema_version != SCHEMA_VERSION {
        return Err(DomainError::UnsupportedSchema(layout.schema_version));
    }
    layout.settings.validate()?;

    let mut monitor_keys = HashSet::new();
    for monitor in &layout.monitors {
        monitor.validate()?;
        if !monitor_keys.insert(monitor.key.as_str()) {
            return Err(DomainError::InvalidLayout(format!(
                "duplicate monitor key '{}'",
                monitor.key
            )));
        }
    }
    if !layout.monitors.is_empty() && !layout.monitors.iter().any(|monitor| monitor.is_primary) {
        return Err(DomainError::InvalidLayout(
            "at least one monitor must be primary".to_owned(),
        ));
    }

    let mut fence_ids = HashSet::new();
    let mut z_orders = HashSet::new();
    let mut max_z_order = 0_u32;
    for fence in &layout.fences {
        fence.validate()?;
        if !fence_ids.insert(fence.id) {
            return Err(DomainError::InvalidLayout(format!(
                "duplicate fence id '{}'",
                fence.id
            )));
        }
        if !layout.monitors.is_empty() && !monitor_keys.contains(fence.monitor_key.as_str()) {
            return Err(DomainError::InvalidMonitor(format!(
                "fence '{}' references unknown monitor '{}'",
                fence.id, fence.monitor_key
            )));
        }
        if !z_orders.insert(fence.z_order) {
            return Err(DomainError::InvalidLayout(format!(
                "duplicate fence z_order {}",
                fence.z_order
            )));
        }
        max_z_order = max_z_order.max(fence.z_order);
    }
    if layout.next_z_order <= max_z_order {
        return Err(DomainError::InvalidLayout(format!(
            "next_z_order {} must exceed max z_order {max_z_order}",
            layout.next_z_order
        )));
    }

    let mut item_ids = HashSet::new();
    let mut groups: BTreeMap<(Option<Uuid>, Option<String>), Vec<u32>> = BTreeMap::new();
    for assignment in &layout.assignments {
        assignment.validate()?;
        if !item_ids.insert(assignment.item_id.as_str()) {
            return Err(DomainError::InvalidAssignment(format!(
                "duplicate assignment for item '{}'",
                assignment.item_id
            )));
        }
        let key = if let Some(fence_id) = assignment.fence_id {
            if !fence_ids.contains(&fence_id) {
                return Err(DomainError::InvalidAssignment(format!(
                    "assignment for item '{}' references unknown fence '{}'",
                    assignment.item_id, fence_id
                )));
            }
            (Some(fence_id), None)
        } else {
            if let Some(monitor_key) = assignment.monitor_key.as_deref()
                && !layout.monitors.is_empty()
                && !monitor_keys.contains(monitor_key)
            {
                return Err(DomainError::InvalidMonitor(format!(
                    "free item '{}' references unknown monitor '{}'",
                    assignment.item_id, monitor_key
                )));
            }
            (None, assignment.monitor_key.clone())
        };
        groups.entry(key).or_default().push(assignment.order);
    }

    for (_, mut orders) in groups {
        orders.sort_unstable();
        let expected: Vec<u32> = (0..orders.len())
            .map(|order| u32::try_from(order).unwrap_or(u32::MAX))
            .collect();
        if orders != expected {
            return Err(DomainError::InvalidLayout(
                "assignment orders in each group must be contiguous from zero".to_owned(),
            ));
        }
    }

    for fence in &layout.fences {
        validate_fence_name(&fence.name)?;
    }

    Ok(())
}

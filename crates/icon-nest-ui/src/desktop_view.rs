use std::collections::BTreeSet;

use icon_nest_domain::{
    DomainCommand, FenceIconAlignment, FenceId, ItemId, Layout, LogicalPoint, LogicalRect,
    LogicalSize, MonitorSnapshot, TITLE_BAR_HEIGHT, clamp_origin, clamp_size,
};

use crate::theme::ThemeMetrics;

/// Keyboard focus owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FocusTarget {
    #[default]
    Desktop,
    Fence(FenceId),
}

/// Selection state for desktop items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionState {
    selected: BTreeSet<ItemId>,
}

impl SelectionState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn contains(&self, item_id: &str) -> bool {
        self.selected.contains(item_id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    #[must_use]
    pub fn ids(&self) -> Vec<ItemId> {
        self.selected.iter().cloned().collect()
    }

    pub fn clear(&mut self) {
        self.selected.clear();
    }

    pub fn select_only(&mut self, item_id: impl Into<ItemId>) {
        self.selected.clear();
        self.selected.insert(item_id.into());
    }

    pub fn toggle(&mut self, item_id: impl Into<ItemId>) {
        let item_id = item_id.into();
        if !self.selected.remove(&item_id) {
            self.selected.insert(item_id);
        }
    }

    pub fn select_many(&mut self, item_ids: impl IntoIterator<Item = ItemId>) {
        self.selected.extend(item_ids);
    }

    pub fn retain(&mut self, existing: impl Fn(&str) -> bool) {
        self.selected.retain(|id| existing(id));
    }

    #[must_use]
    pub fn all_for_focus(layout: &Layout, focus: FocusTarget, all_items: &[ItemId]) -> Vec<ItemId> {
        match focus {
            FocusTarget::Desktop => all_items.to_vec(),
            FocusTarget::Fence(fence_id) => layout
                .assignments
                .iter()
                .filter(|assignment| assignment.fence_id == Some(fence_id))
                .map(|assignment| assignment.item_id.clone())
                .collect(),
        }
    }
}

/// Which edge or corner of a fence is being resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A live rubber-band selection rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxSelection {
    pub scope: BoxSelectionScope,
    pub origin: LogicalPoint,
    pub current: LogicalPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxSelectionScope {
    DesktopFreeItems,
    Fence(FenceId),
}

impl BoxSelection {
    #[must_use]
    pub fn rect(self, metrics: ThemeMetrics) -> LogicalRect {
        metrics.selection_rect(self.origin, self.current)
    }

    #[must_use]
    pub fn is_active(self) -> bool {
        self.origin.distance(self.current) > 0.0
    }
}

/// An internal icon drag that has not yet crossed into an external OLE drag.
#[derive(Debug, Clone, PartialEq)]
pub struct DragSession {
    pub item_ids: Vec<ItemId>,
    pub origin: LogicalPoint,
    pub current: LogicalPoint,
    pub source_fence: Option<FenceId>,
    pub hovered_fence: Option<FenceId>,
    pub hovered_free_desktop: bool,
    pub target_monitor: Option<String>,
    pub target_valid: bool,
    pub insert_index: Option<usize>,
    pub started: bool,
    pub external_drag_requested: bool,
}

impl DragSession {
    #[must_use]
    pub fn new(item_ids: Vec<ItemId>, origin: LogicalPoint, source_fence: Option<FenceId>) -> Self {
        Self {
            item_ids,
            origin,
            current: origin,
            source_fence,
            hovered_fence: None,
            hovered_free_desktop: source_fence.is_none(),
            target_monitor: None,
            target_valid: true,
            insert_index: None,
            started: false,
            external_drag_requested: false,
        }
    }

    pub fn update(&mut self, current: LogicalPoint, threshold: f32) {
        self.current = current;
        if self.origin.distance(current) > threshold {
            self.started = true;
        }
    }

    #[must_use]
    pub fn is_started(&self) -> bool {
        self.started
    }

    pub fn cancel(&mut self) {
        self.item_ids.clear();
        self.started = false;
        self.hovered_fence = None;
        self.hovered_free_desktop = false;
        self.target_monitor = None;
        self.target_valid = false;
        self.external_drag_requested = false;
    }
}

/// High-level desktop interaction mode.
#[derive(Debug, Clone, PartialEq)]
pub enum DesktopInteraction {
    Idle,
    CreatingFence {
        monitor_key: String,
        origin: LogicalPoint,
        current: LogicalPoint,
        started: bool,
    },
    Selecting(BoxSelection),
    Dragging(DragSession),
    MovingFence {
        fence_id: FenceId,
        grab_offset: LogicalPoint,
    },
    ResizingFence {
        fence_id: FenceId,
        edge: ResizeEdge,
        start_pointer: LogicalPoint,
        original_origin: LogicalPoint,
        original_size: LogicalSize,
    },
}

/// Pure interaction state machine for the desktop canvas.
#[derive(Debug, Clone)]
pub struct DesktopInteractionController {
    pub metrics: ThemeMetrics,
    pub focus: FocusTarget,
    pub selection: SelectionState,
    pub interaction: DesktopInteraction,
    pub context_menu: Option<(LogicalPoint, crate::menus::MenuKind)>,
    pub editing_name: Option<FenceId>,
    pub dragged_fence_ids: Vec<ItemId>,
    pub last_pointer: LogicalPoint,
}

impl Default for DesktopInteractionController {
    fn default() -> Self {
        Self::new(ThemeMetrics::default())
    }
}

impl DesktopInteractionController {
    #[must_use]
    pub fn new(metrics: ThemeMetrics) -> Self {
        Self {
            metrics,
            focus: FocusTarget::Desktop,
            selection: SelectionState::new(),
            interaction: DesktopInteraction::Idle,
            context_menu: None,
            editing_name: None,
            dragged_fence_ids: Vec::new(),
            last_pointer: LogicalPoint::default(),
        }
    }

    pub fn click_icon(&mut self, item_id: &str, ctrl: bool, fence_id: Option<FenceId>) {
        if ctrl {
            self.selection.toggle(item_id);
        } else {
            self.selection.select_only(item_id);
        }
        self.focus = fence_id.map_or(FocusTarget::Desktop, FocusTarget::Fence);
        self.interaction = DesktopInteraction::Idle;
    }

    pub fn click_fence_blank(&mut self, fence_id: FenceId) {
        self.selection.clear();
        self.focus = FocusTarget::Fence(fence_id);
        self.interaction = DesktopInteraction::Idle;
    }

    pub fn click_desktop_blank(&mut self) {
        self.selection.clear();
        self.focus = FocusTarget::Desktop;
        self.interaction = DesktopInteraction::Idle;
        self.context_menu = None;
    }

    pub fn select_all(&mut self, layout: &Layout, all_items: &[ItemId]) {
        let ids = SelectionState::all_for_focus(layout, self.focus, all_items);
        self.selection.clear();
        self.selection.select_many(ids);
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Start a primary-button press on an empty desktop area.
    ///
    /// Outside fences: unprefixed drag creates a fence and Ctrl+drag box-selects
    /// free icons. Inside a fence's content area: direct drag box-selects icons.
    pub fn begin_blank_drag(
        &mut self,
        monitor_key: &str,
        point: LogicalPoint,
        ctrl: bool,
        inside_fence: Option<FenceId>,
    ) {
        match inside_fence {
            Some(fence_id) => {
                self.focus = FocusTarget::Fence(fence_id);
                self.selection.clear();
                self.interaction = DesktopInteraction::Selecting(BoxSelection {
                    scope: BoxSelectionScope::Fence(fence_id),
                    origin: point,
                    current: point,
                });
            }
            None if ctrl => {
                self.focus = FocusTarget::Desktop;
                self.selection.clear();
                self.interaction = DesktopInteraction::Selecting(BoxSelection {
                    scope: BoxSelectionScope::DesktopFreeItems,
                    origin: point,
                    current: point,
                });
            }
            None => {
                self.focus = FocusTarget::Desktop;
                self.selection.clear();
                self.interaction = DesktopInteraction::CreatingFence {
                    monitor_key: monitor_key.to_owned(),
                    origin: point,
                    current: point,
                    started: false,
                };
            }
        }
    }

    pub fn update_pointer(&mut self, point: LogicalPoint) {
        self.last_pointer = point;
        match &mut self.interaction {
            DesktopInteraction::CreatingFence {
                origin,
                current,
                started,
                ..
            } => {
                *current = point;
                *started = origin.distance(point) > self.metrics.creation_drag_threshold;
            }
            DesktopInteraction::Selecting(selection) => {
                selection.current = point;
            }
            DesktopInteraction::Dragging(drag) => {
                drag.update(point, self.metrics.icon_drag_threshold);
            }
            DesktopInteraction::Idle
            | DesktopInteraction::MovingFence { .. }
            | DesktopInteraction::ResizingFence { .. } => {}
        }
    }

    /// Finish the current pointer gesture. Returns a create-fence command when
    /// an unprefixed blank-desktop drag exceeded the creation threshold.
    pub fn finish_pointer(
        &mut self,
        work_area: LogicalRect,
        layout: Option<&Layout>,
    ) -> Option<DomainCommand> {
        let interaction = std::mem::replace(&mut self.interaction, DesktopInteraction::Idle);
        match interaction {
            DesktopInteraction::CreatingFence {
                monitor_key,
                origin,
                current,
                started,
            } if started => {
                let rect = self.metrics.selection_rect(origin, current);
                let width = rect.width.max(self.metrics.minimum_fence_size.width);
                let height = rect.height.max(self.metrics.minimum_fence_size.height);
                let size =
                    LogicalSize::new(width.min(work_area.width), height.min(work_area.height));
                let _ = layout;
                let origin = clamp_origin(LogicalPoint::new(rect.x, rect.y), size, work_area);
                Some(DomainCommand::CreateFence {
                    monitor_key,
                    origin,
                    size,
                    name: None,
                })
            }
            DesktopInteraction::Selecting(selection) => {
                self.apply_box_selection(selection);
                None
            }
            _ => None,
        }
    }

    /// Finish a fence move gesture and return the snapped/clamped command.
    pub fn finish_fence_move(
        &mut self,
        layout: &Layout,
        work_area: LogicalRect,
    ) -> Option<DomainCommand> {
        let interaction = std::mem::replace(&mut self.interaction, DesktopInteraction::Idle);
        let DesktopInteraction::MovingFence {
            fence_id,
            grab_offset,
        } = interaction
        else {
            return None;
        };
        let fence = layout.fences.iter().find(|fence| fence.id == fence_id)?;
        let neighbors: Vec<LogicalRect> = layout
            .fences
            .iter()
            .filter(|other| other.monitor_key == fence.monitor_key && other.id != fence.id)
            .map(|other| {
                crate::theme::fence_visual_rect(
                    other.origin,
                    other.size,
                    other.collapsed,
                    self.metrics,
                )
            })
            .collect();
        let origin = LogicalPoint::new(
            self.last_pointer.x - grab_offset.x,
            self.last_pointer.y - grab_offset.y,
        );
        let snapped = icon_nest_domain::snap_origin(
            origin,
            fence.size,
            &neighbors,
            work_area,
            self.metrics.edge_snap_threshold,
        );
        Some(DomainCommand::MoveFence {
            id: fence_id,
            origin: clamp_origin(snapped, fence.size, work_area),
        })
    }

    /// Finish a fence resize gesture and return the snapped/clamped command.
    pub fn finish_fence_resize(
        &mut self,
        layout: &Layout,
        work_area: LogicalRect,
    ) -> Option<DomainCommand> {
        let interaction = std::mem::replace(&mut self.interaction, DesktopInteraction::Idle);
        let DesktopInteraction::ResizingFence {
            fence_id,
            edge,
            start_pointer,
            original_origin,
            original_size,
            ..
        } = interaction
        else {
            return None;
        };
        layout.fences.iter().find(|fence| fence.id == fence_id)?;
        let (origin, size) = self.resize_geometry(
            edge,
            start_pointer,
            original_origin,
            original_size,
            work_area,
        );
        Some(DomainCommand::ResizeFence {
            id: fence_id,
            origin: (origin != original_origin).then_some(origin),
            size,
        })
    }

    pub(crate) fn resize_geometry(
        &self,
        edge: ResizeEdge,
        start_pointer: LogicalPoint,
        original_origin: LogicalPoint,
        original_size: LogicalSize,
        work_area: LogicalRect,
    ) -> (LogicalPoint, LogicalSize) {
        let mut left = original_origin.x;
        let mut top = original_origin.y;
        let mut right = original_origin.x + original_size.width;
        let mut bottom = original_origin.y + original_size.height;
        let dx = self.last_pointer.x - start_pointer.x;
        let dy = self.last_pointer.y - start_pointer.y;
        match edge {
            ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => {
                left = (left + dx).min(right - self.metrics.minimum_fence_size.width);
            }
            ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight => {
                right = (right + dx).max(left + self.metrics.minimum_fence_size.width);
            }
            ResizeEdge::Top | ResizeEdge::Bottom => {}
        }
        match edge {
            ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => {
                top = (top + dy).min(bottom - self.metrics.minimum_fence_size.height);
            }
            ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => {
                bottom = (bottom + dy).max(top + self.metrics.minimum_fence_size.height);
            }
            ResizeEdge::Left | ResizeEdge::Right => {}
        }
        // Clamp the dragged edge before computing the size. Clamping the
        // origin afterwards alone would move the opposite edge on overshoot.
        left = left.max(work_area.x);
        top = top.max(work_area.y);
        right = right.min(work_area.right());
        bottom = bottom.min(work_area.bottom());
        let size = clamp_size(LogicalSize::new(right - left, bottom - top), work_area);
        let origin = clamp_origin(LogicalPoint::new(left, top), size, work_area);
        (origin, size)
    }

    pub fn cancel(&mut self) -> bool {
        let was_active = !matches!(self.interaction, DesktopInteraction::Idle);
        self.interaction = DesktopInteraction::Idle;
        if !was_active {
            self.selection.clear();
        }
        was_active
    }

    pub fn begin_icon_drag(
        &mut self,
        item_ids: Vec<ItemId>,
        point: LogicalPoint,
        source_fence: Option<FenceId>,
    ) {
        self.interaction =
            DesktopInteraction::Dragging(DragSession::new(item_ids, point, source_fence));
    }

    pub fn begin_fence_move(
        &mut self,
        fence_id: FenceId,
        point: LogicalPoint,
        grab_offset: LogicalPoint,
    ) {
        self.last_pointer = point;
        self.focus = FocusTarget::Fence(fence_id);
        self.interaction = DesktopInteraction::MovingFence {
            fence_id,
            grab_offset,
        };
    }

    pub fn begin_fence_resize(
        &mut self,
        fence_id: FenceId,
        edge: ResizeEdge,
        point: LogicalPoint,
        original_origin: LogicalPoint,
        original_size: LogicalSize,
    ) {
        self.last_pointer = point;
        self.focus = FocusTarget::Fence(fence_id);
        self.interaction = DesktopInteraction::ResizingFence {
            fence_id,
            edge,
            start_pointer: point,
            original_origin,
            original_size,
        };
    }

    fn apply_box_selection(&mut self, selection: BoxSelection) {
        // Hit-testing icon rectangles requires the rendered fence scroll and
        // grid offsets. The view layer calls `select_in_rect` with those
        // rectangles; this method handles the empty selection gesture.
        if !selection.is_active() {
            self.selection.clear();
        }
    }

    /// Select the items whose rendered rectangles intersect the given bounds
    /// within the current box-selection scope.
    pub fn select_in_rect(
        &mut self,
        rect: LogicalRect,
        scope: BoxSelectionScope,
        layout: &Layout,
        items: impl IntoIterator<Item = (ItemId, LogicalRect)>,
    ) {
        self.selection.clear();
        self.selection.select_many(
            items
                .into_iter()
                .filter(|(item_id, _)| {
                    let assignment = layout
                        .assignments
                        .iter()
                        .find(|assignment| &assignment.item_id == item_id);
                    match scope {
                        BoxSelectionScope::DesktopFreeItems => {
                            assignment.is_some_and(|assignment| assignment.fence_id.is_none())
                        }
                        BoxSelectionScope::Fence(fence_id) => assignment
                            .is_some_and(|assignment| assignment.fence_id == Some(fence_id)),
                    }
                })
                .filter(|(_, item_rect)| rect.intersects(*item_rect))
                .map(|(id, _)| id),
        );
    }
}

/// Pure hit-test helpers shared by views and tests.
#[must_use]
pub fn title_bar_contains(origin: LogicalPoint, width: f32, point: LogicalPoint) -> bool {
    point.x >= origin.x
        && point.x <= origin.x + width
        && point.y >= origin.y
        && point.y <= origin.y + TITLE_BAR_HEIGHT
}

#[must_use]
pub fn icon_rect_in_fence(
    fence_origin: LogicalPoint,
    content_rect: LogicalRect,
    index: usize,
    metrics: ThemeMetrics,
) -> LogicalRect {
    icon_rect_in_fence_with_alignment(
        fence_origin,
        content_rect,
        index,
        metrics,
        FenceIconAlignment::Left,
    )
}

#[must_use]
pub fn icon_rect_in_fence_with_alignment(
    _fence_origin: LogicalPoint,
    content_rect: LogicalRect,
    index: usize,
    metrics: ThemeMetrics,
    alignment: FenceIconAlignment,
) -> LogicalRect {
    let grid =
        icon_nest_domain::icon_grid_position_with_alignment(index, content_rect.width, alignment);
    LogicalRect::new(
        content_rect.x + grid.x,
        content_rect.y + grid.y,
        metrics.icon_cell_width,
        metrics.icon_cell_height,
    )
}

#[must_use]
pub fn default_fence_origin(monitor: &MonitorSnapshot) -> LogicalPoint {
    let area = monitor.logical_work_area();
    LogicalPoint::new(
        area.x + (area.width - icon_nest_domain::DEFAULT_FENCE_WIDTH).max(0.0) / 2.0,
        area.y + (area.height - icon_nest_domain::DEFAULT_FENCE_HEIGHT).max(0.0) / 2.0,
    )
}

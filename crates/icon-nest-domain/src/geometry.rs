use serde::{Deserialize, Serialize};

/// Logical pixels at 96 DPI.
pub type LogicalPx = f32;

/// Grid step in logical pixels.
pub const GRID_SIZE: f32 = 8.0;
/// Minimum expanded fence width.
pub const MIN_FENCE_WIDTH: f32 = 200.0;
/// Minimum expanded fence height.
pub const MIN_FENCE_HEIGHT: f32 = 120.0;
/// Maximum expanded fence width or height.
pub const MAX_FENCE_SIZE: f32 = 10_000.0;
/// Default fence width for menu-created fences.
pub const DEFAULT_FENCE_WIDTH: f32 = 360.0;
/// Default fence height for menu-created fences.
pub const DEFAULT_FENCE_HEIGHT: f32 = 260.0;
/// Icon grid cell width.
pub const ICON_CELL_WIDTH: f32 = 88.0;
/// Icon grid cell height.
pub const ICON_CELL_HEIGHT: f32 = 96.0;
pub const ICON_CELL_SIZE: LogicalSize = LogicalSize::new(ICON_CELL_WIDTH, ICON_CELL_HEIGHT);
/// Padding inside a fence.
pub const FENCE_PADDING: f32 = 12.0;
/// Fixed title-bar height.
pub const TITLE_BAR_HEIGHT: f32 = 36.0;

/// How icons are aligned horizontally inside a fence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FenceIconAlignment {
    /// Pack icon columns from the left edge with the normal cell width.
    #[default]
    Left,
    /// Distribute icon columns evenly across the full content width.
    Fill,
}

/// A point relative to its monitor's work-area origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct LogicalPoint {
    pub x: LogicalPx,
    pub y: LogicalPx,
}

impl LogicalPoint {
    #[must_use]
    pub const fn new(x: LogicalPx, y: LogicalPx) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

/// A size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct LogicalSize {
    pub width: LogicalPx,
    pub height: LogicalPx,
}

impl LogicalSize {
    #[must_use]
    pub const fn new(width: LogicalPx, height: LogicalPx) -> Self {
        Self { width, height }
    }

    #[must_use]
    pub fn is_finite(self) -> bool {
        self.width.is_finite() && self.height.is_finite()
    }
}

/// A logical rectangle. For monitor work areas, the origin is `(0, 0)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct LogicalRect {
    pub x: LogicalPx,
    pub y: LogicalPx,
    pub width: LogicalPx,
    pub height: LogicalPx,
}

impl LogicalRect {
    #[must_use]
    pub const fn new(x: LogicalPx, y: LogicalPx, width: LogicalPx, height: LogicalPx) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub const fn from_size(width: LogicalPx, height: LogicalPx) -> Self {
        Self::new(0.0, 0.0, width, height)
    }

    #[must_use]
    pub fn right(self) -> LogicalPx {
        self.x + self.width
    }

    #[must_use]
    pub fn bottom(self) -> LogicalPx {
        self.y + self.height
    }

    #[must_use]
    pub fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    #[must_use]
    pub fn contains_point(self, point: LogicalPoint) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

/// Physical virtual-desktop rectangle used for monitor snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    #[must_use]
    pub fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    #[must_use]
    pub fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }

    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        other.is_valid()
            && i64::from(other.x) >= i64::from(self.x)
            && i64::from(other.y) >= i64::from(self.y)
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    #[must_use]
    pub fn logical_size(self, scale_factor: f32) -> LogicalSize {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        LogicalSize::new(self.width as f32 / scale, self.height as f32 / scale)
    }

    #[must_use]
    pub fn logical_work_area(self, scale_factor: f32) -> LogicalRect {
        let size = self.logical_size(scale_factor);
        LogicalRect::from_size(size.width, size.height)
    }
}

/// Snap a scalar to the 8 logical-pixel grid.
#[must_use]
pub fn snap_to_grid(value: LogicalPx) -> LogicalPx {
    if !value.is_finite() {
        return 0.0;
    }
    (value / GRID_SIZE).round() * GRID_SIZE
}

/// Snap a point to the 8 logical-pixel grid.
#[must_use]
pub fn snap_point_to_grid(point: LogicalPoint) -> LogicalPoint {
    LogicalPoint::new(snap_to_grid(point.x), snap_to_grid(point.y))
}

/// Clamp a fence size to valid bounds and the current work area.
#[must_use]
pub fn clamp_size(size: LogicalSize, work_area: LogicalRect) -> LogicalSize {
    let width = if size.width.is_finite() {
        size.width.clamp(MIN_FENCE_WIDTH, MAX_FENCE_SIZE)
    } else {
        DEFAULT_FENCE_WIDTH
    };
    let height = if size.height.is_finite() {
        size.height.clamp(MIN_FENCE_HEIGHT, MAX_FENCE_SIZE)
    } else {
        DEFAULT_FENCE_HEIGHT
    };
    let max_width = work_area.width.max(1.0);
    let max_height = work_area.height.max(1.0);
    LogicalSize::new(width.min(max_width), height.min(max_height))
}

/// Clamp a fence origin so its full rectangle remains inside the work area.
#[must_use]
pub fn clamp_origin(
    origin: LogicalPoint,
    size: LogicalSize,
    work_area: LogicalRect,
) -> LogicalPoint {
    let width = if size.width.is_finite() {
        size.width.clamp(0.0, work_area.width.max(0.0))
    } else {
        DEFAULT_FENCE_WIDTH.min(work_area.width.max(0.0))
    };
    let height = if size.height.is_finite() {
        size.height.clamp(0.0, work_area.height.max(0.0))
    } else {
        DEFAULT_FENCE_HEIGHT.min(work_area.height.max(0.0))
    };
    let min_x = work_area.x;
    let min_y = work_area.y;
    let max_x = (work_area.right() - width).max(min_x);
    let max_y = (work_area.bottom() - height).max(min_y);
    let x = if origin.x.is_finite() {
        origin.x
    } else {
        min_x
    };
    let y = if origin.y.is_finite() {
        origin.y
    } else {
        min_y
    };
    LogicalPoint::new(x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Snap an origin to the grid, nearby fence edges, and work-area edges.
#[must_use]
pub fn snap_origin(
    origin: LogicalPoint,
    size: LogicalSize,
    neighbors: &[LogicalRect],
    work_area: LogicalRect,
    threshold: LogicalPx,
) -> LogicalPoint {
    let grid = snap_point_to_grid(origin);
    let x_candidates = edge_candidates(grid.x, size.width, neighbors, work_area, Axis::Horizontal);
    let y_candidates = edge_candidates(grid.y, size.height, neighbors, work_area, Axis::Vertical);
    let x = nearest_within(grid.x, x_candidates, threshold);
    let y = nearest_within(grid.y, y_candidates, threshold);
    clamp_origin(LogicalPoint::new(x, y), size, work_area)
}

/// Snap a resized fence size to the grid and nearby edges, then clamp it.
#[must_use]
pub fn snap_size(
    origin: LogicalPoint,
    size: LogicalSize,
    neighbors: &[LogicalRect],
    work_area: LogicalRect,
    threshold: LogicalPx,
) -> LogicalSize {
    let clamped = clamp_size(size, work_area);
    let mut snapped = LogicalSize::new(
        snap_to_grid(clamped.width).clamp(MIN_FENCE_WIDTH, MAX_FENCE_SIZE),
        snap_to_grid(clamped.height).clamp(MIN_FENCE_HEIGHT, MAX_FENCE_SIZE),
    );
    let right_edges = neighbors
        .iter()
        .map(|rect| rect.x)
        .chain(std::iter::once(work_area.right()));
    let bottom_edges = neighbors
        .iter()
        .map(|rect| rect.y)
        .chain(std::iter::once(work_area.bottom()));
    if let Some(edge) = nearest_candidate_within(origin.x + snapped.width, right_edges, threshold) {
        snapped.width = (edge - origin.x).clamp(MIN_FENCE_WIDTH, MAX_FENCE_SIZE);
    }
    if let Some(edge) = nearest_candidate_within(origin.y + snapped.height, bottom_edges, threshold)
    {
        snapped.height = (edge - origin.y).clamp(MIN_FENCE_HEIGHT, MAX_FENCE_SIZE);
    }
    clamp_size(snapped, work_area)
}

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

fn edge_candidates(
    _value: f32,
    extent: f32,
    neighbors: &[LogicalRect],
    work_area: LogicalRect,
    axis: Axis,
) -> Vec<f32> {
    let (start, end) = match axis {
        Axis::Horizontal => (work_area.x, work_area.right()),
        Axis::Vertical => (work_area.y, work_area.bottom()),
    };
    let mut candidates = vec![start, end - extent];
    for rect in neighbors {
        match axis {
            Axis::Horizontal => {
                candidates.push(rect.x);
                candidates.push(rect.right());
                candidates.push(rect.x - extent);
                candidates.push(rect.right() - extent);
            }
            Axis::Vertical => {
                candidates.push(rect.y);
                candidates.push(rect.bottom());
                candidates.push(rect.y - extent);
                candidates.push(rect.bottom() - extent);
            }
        }
    }
    candidates
        .into_iter()
        .filter(|candidate| candidate.is_finite())
        .collect()
}

fn nearest_within<I>(value: f32, candidates: I, threshold: f32) -> f32
where
    I: IntoIterator<Item = f32>,
{
    nearest_candidate_within(value, candidates, threshold).unwrap_or(value)
}

fn nearest_candidate_within<I>(value: f32, candidates: I, threshold: f32) -> Option<f32>
where
    I: IntoIterator<Item = f32>,
{
    candidates
        .into_iter()
        .filter(|candidate| (candidate - value).abs() <= threshold.abs())
        .min_by(|left, right| (left - value).abs().total_cmp(&(right - value).abs()))
}

/// Compute the visual height of a fence, accounting for the collapsed state.
#[must_use]
pub fn visual_fence_height(collapsed: bool, expanded_height: LogicalPx) -> LogicalPx {
    if collapsed {
        TITLE_BAR_HEIGHT
    } else {
        expanded_height
    }
}

/// Number of icon columns that fit inside a fence content width.
#[must_use]
pub fn icon_columns(content_width: LogicalPx) -> usize {
    let usable = (content_width - 2.0 * FENCE_PADDING).max(0.0);
    ((usable / ICON_CELL_WIDTH).floor() as usize).max(1)
}

/// Position of an icon in the fence's flow grid.
#[must_use]
pub fn icon_grid_position(index: usize, content_width: LogicalPx) -> LogicalPoint {
    icon_grid_position_with_alignment(index, content_width, FenceIconAlignment::Left)
}

/// Horizontal distance between adjacent icon columns for an alignment mode.
#[must_use]
pub fn icon_grid_step(content_width: LogicalPx, alignment: FenceIconAlignment) -> LogicalPx {
    let columns = icon_columns(content_width);
    if alignment == FenceIconAlignment::Left || columns <= 1 {
        return ICON_CELL_WIDTH;
    }
    let usable = (content_width - 2.0 * FENCE_PADDING).max(0.0);
    let extra = (usable - columns as f32 * ICON_CELL_WIDTH).max(0.0);
    ICON_CELL_WIDTH + extra / (columns - 1) as f32
}

/// Position of an icon in the fence's flow grid using an explicit alignment.
#[must_use]
pub fn icon_grid_position_with_alignment(
    index: usize,
    content_width: LogicalPx,
    alignment: FenceIconAlignment,
) -> LogicalPoint {
    let columns = icon_columns(content_width);
    let row = index / columns;
    let column = index % columns;
    let step = match alignment {
        FenceIconAlignment::Left => ICON_CELL_WIDTH,
        FenceIconAlignment::Fill => icon_grid_step(content_width, alignment),
    };
    LogicalPoint::new(
        FENCE_PADDING + column as f32 * step,
        FENCE_PADDING + row as f32 * ICON_CELL_HEIGHT,
    )
}

/// Height needed to lay out `item_count` icons in the flow grid.
#[must_use]
pub fn icon_grid_content_height(item_count: usize, content_width: LogicalPx) -> LogicalPx {
    if item_count == 0 {
        return 2.0 * FENCE_PADDING;
    }
    let columns = icon_columns(content_width);
    let rows = item_count.div_ceil(columns);
    2.0 * FENCE_PADDING + rows as f32 * ICON_CELL_HEIGHT
}

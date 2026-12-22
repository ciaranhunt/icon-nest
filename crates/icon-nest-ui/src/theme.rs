use icon_nest_domain::{
    FENCE_PADDING, FenceAppearance, GRID_SIZE, ICON_CELL_HEIGHT, ICON_CELL_WIDTH, LogicalPoint,
    LogicalPx, LogicalRect, LogicalSize, TITLE_BAR_HEIGHT, snap_to_grid,
};

/// Colors used by the desktop canvas and fences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub accent: [u8; 4],
    pub text_primary: [u8; 4],
    pub text_secondary: [u8; 4],
    pub text_inverse: [u8; 4],
    pub surface: [u8; 4],
    pub surface_hover: [u8; 4],
    pub selection_fill: [u8; 4],
    pub selection_border: [u8; 4],
    pub drop_target: [u8; 4],
    pub drop_invalid: [u8; 4],
    pub toast_info: [u8; 4],
    pub toast_warning: [u8; 4],
    pub toast_error: [u8; 4],
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self {
            accent: [96, 165, 250, 255],
            text_primary: [241, 245, 249, 255],
            text_secondary: [203, 213, 225, 220],
            text_inverse: [15, 23, 42, 255],
            surface: [15, 23, 42, 184],
            surface_hover: [30, 41, 59, 210],
            selection_fill: [59, 130, 246, 64],
            selection_border: [147, 197, 253, 255],
            drop_target: [34, 197, 94, 96],
            drop_invalid: [239, 68, 68, 96],
            toast_info: [30, 64, 175, 235],
            toast_warning: [180, 83, 9, 235],
            toast_error: [185, 28, 28, 235],
        }
    }
}

/// DPI-aware logical metrics shared by all views.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeMetrics {
    pub grid_step: LogicalPx,
    pub icon_cell_width: LogicalPx,
    pub icon_cell_height: LogicalPx,
    pub icon_size: LogicalPx,
    pub fence_padding: LogicalPx,
    pub title_bar_height: LogicalPx,
    pub minimum_fence_size: LogicalSize,
    pub creation_drag_threshold: LogicalPx,
    pub icon_drag_threshold: LogicalPx,
    pub resize_handle_size: LogicalPx,
    pub edge_snap_threshold: LogicalPx,
    pub scale_factor: f32,
}

impl Default for ThemeMetrics {
    fn default() -> Self {
        Self::for_scale_factor(1.0)
    }
}

impl ThemeMetrics {
    #[must_use]
    pub fn for_scale_factor(scale_factor: f32) -> Self {
        let scale = if scale_factor.is_finite() && (0.5..=4.0).contains(&scale_factor) {
            scale_factor
        } else {
            1.0
        };
        Self {
            grid_step: GRID_SIZE,
            icon_cell_width: ICON_CELL_WIDTH,
            icon_cell_height: ICON_CELL_HEIGHT,
            icon_size: 48.0,
            fence_padding: FENCE_PADDING,
            title_bar_height: TITLE_BAR_HEIGHT,
            minimum_fence_size: LogicalSize::new(200.0, 120.0),
            creation_drag_threshold: 8.0,
            icon_drag_threshold: 4.0,
            resize_handle_size: 8.0,
            edge_snap_threshold: 8.0,
            scale_factor: scale,
        }
    }

    #[must_use]
    pub fn snap(self, value: LogicalPx) -> LogicalPx {
        snap_to_grid(value)
    }

    #[must_use]
    pub fn physical_px(self, logical: LogicalPx) -> f32 {
        logical * self.scale_factor
    }

    #[must_use]
    pub fn selection_rect(self, start: LogicalPoint, end: LogicalPoint) -> LogicalRect {
        let left = start.x.min(end.x);
        let top = start.y.min(end.y);
        let right = start.x.max(end.x);
        let bottom = start.y.max(end.y);
        LogicalRect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
    }
}

/// Resolve the on-screen height of a fence, preserving the expanded height in
/// persisted state while collapsing to the title bar.
#[must_use]
pub fn fence_visual_rect(
    origin: LogicalPoint,
    size: LogicalSize,
    collapsed: bool,
    metrics: ThemeMetrics,
) -> LogicalRect {
    LogicalRect::new(
        origin.x,
        origin.y,
        size.width,
        if collapsed {
            metrics.title_bar_height
        } else {
            size.height
        },
    )
}

/// Choose foreground text color based on the perceived brightness of a fence
/// background. This keeps labels readable across user-selected RGB values.
#[must_use]
pub fn readable_text_color(appearance: &FenceAppearance, palette: ThemePalette) -> [u8; 4] {
    let [red, green, blue] = appearance.background_rgb;
    let luminance = 0.2126 * f32::from(red) + 0.7152 * f32::from(green) + 0.0722 * f32::from(blue);
    if luminance > 150.0 {
        palette.text_inverse
    } else {
        palette.text_primary
    }
}

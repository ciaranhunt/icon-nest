use icon_nest_domain::{
    Fence, FenceAppearance, FenceIconAlignment, FenceId, ItemAssignment, Layout, LogicalPoint,
    LogicalRect, LogicalSize, MonitorSnapshot, TITLE_BAR_HEIGHT, icon_grid_position_with_alignment,
    visual_fence_height,
};

use crate::icon_view::IconViewModel;
use crate::theme::{ThemeMetrics, ThemePalette, fence_visual_rect, readable_text_color};

/// Presentation states that must remain visually distinguishable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FenceVisualState {
    pub focused: bool,
    pub hovered: bool,
    pub locked: bool,
    pub collapsed: bool,
    pub drop_target: bool,
    pub drop_invalid: bool,
    pub dragging: bool,
    pub resizing: bool,
}

/// Complete view model for one fence.
#[derive(Debug, Clone)]
pub struct FenceViewModel {
    pub fence_id: FenceId,
    pub name: String,
    pub monitor_key: String,
    pub rect: LogicalRect,
    pub content_rect: LogicalRect,
    pub expanded_size: LogicalSize,
    pub appearance: FenceAppearance,
    pub icon_alignment: FenceIconAlignment,
    pub text_color: [u8; 4],
    pub state: FenceVisualState,
    pub icons: Vec<IconViewModel>,
    pub scroll_offset_y: f32,
    pub empty_hint: Option<&'static str>,
    pub locked_reason: Option<&'static str>,
}

impl FenceViewModel {
    #[must_use]
    pub fn from_fence(
        fence: &Fence,
        layout: &Layout,
        monitor: Option<&MonitorSnapshot>,
        metrics: ThemeMetrics,
        palette: ThemePalette,
        state: FenceVisualState,
        icons: Vec<IconViewModel>,
    ) -> Self {
        let rect = fence_visual_rect(fence.origin, fence.size, fence.collapsed, metrics);
        let content_top = fence.origin.y + TITLE_BAR_HEIGHT;
        let content_height = if fence.collapsed {
            0.0
        } else {
            (fence.size.height - TITLE_BAR_HEIGHT).max(0.0)
        };
        // `icon_grid_position` owns the internal fence padding. Keeping the
        // content rectangle at the fence origin prevents that padding from
        // being applied twice when an icon is positioned or hit-tested.
        let content_rect = LogicalRect::new(
            fence.origin.x,
            content_top,
            fence.size.width,
            content_height,
        );
        let empty_hint = if icons.is_empty() && !fence.collapsed {
            Some(crate::i18n::text(crate::i18n::TextKey::EmptyFenceHint))
        } else {
            None
        };
        let is_locked = fence.locked || state.locked;
        let locked_reason =
            is_locked.then(|| crate::i18n::text(crate::i18n::TextKey::LockedFenceHint));
        let _ = (monitor, layout);

        Self {
            fence_id: fence.id,
            name: fence.name.clone(),
            monitor_key: fence.monitor_key.clone(),
            rect,
            content_rect,
            expanded_size: fence.size,
            appearance: fence.appearance.clone(),
            icon_alignment: fence.icon_alignment,
            text_color: readable_text_color(&fence.appearance, palette),
            state: FenceVisualState {
                focused: state.focused,
                hovered: state.hovered,
                locked: is_locked,
                collapsed: state.collapsed || fence.collapsed,
                ..state
            },
            icons,
            scroll_offset_y: 0.0,
            empty_hint,
            locked_reason,
        }
    }

    #[must_use]
    pub fn visual_height(&self) -> f32 {
        visual_fence_height(self.state.collapsed, self.expanded_size.height)
    }

    #[must_use]
    pub fn icon_position(&self, index: usize) -> LogicalPoint {
        let local =
            icon_grid_position_with_alignment(index, self.content_rect.width, self.icon_alignment);
        LogicalPoint::new(
            self.content_rect.x + local.x,
            self.content_rect.y + local.y - self.scroll_offset_y,
        )
    }

    #[must_use]
    pub fn item_count(&self) -> usize {
        self.icons.len()
    }

    #[must_use]
    pub fn assignments_for<'a>(&self, layout: &'a Layout) -> Vec<&'a ItemAssignment> {
        layout
            .assignments
            .iter()
            .filter(|assignment| assignment.fence_id == Some(self.fence_id))
            .collect()
    }
}

//! Per-monitor transparent GPUI canvas.
//!
//! Rendering is intentionally flat: every visible element is absolutely
//! positioned and pointer hit-testing is performed against the same geometry.
//! This keeps overlay windows transparent to the desktop while allowing the
//! entire work area to receive drag, selection, keyboard, and IME input.

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, ElementInputHandler, Entity, ExternalPaths,
    FileDropEvent, FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels, Render, Rgba,
    ScrollEvent, Subscription, UTF16Selection, Window, canvas, div, img, point, px, size,
};
use icon_nest_domain::{
    DesktopItem, DomainCommand, FENCE_PADDING, Fence, FenceId, ICON_CELL_HEIGHT, ICON_CELL_WIDTH,
    ItemId, LogicalPoint, LogicalRect, LogicalSize, MonitorSnapshot, TITLE_BAR_HEIGHT,
    clamp_origin, icon_columns, icon_grid_position_with_alignment, snap_origin,
};
use raw_window_handle::HasWindowHandle;

use crate::bridge::{Toast, ToastKind};
use crate::desktop_view::{
    BoxSelectionScope, DesktopInteraction, DragSession, FocusTarget, ResizeEdge,
};
use crate::glass::{Color, Glass};
use crate::i18n::{TextKey, text};
use crate::menus::{MenuAction, MenuItem, MenuKind};
use crate::theme::{ThemeMetrics, ThemePalette, fence_visual_rect};

use super::{
    AppShell, AppearanceDraft, ContextMenuState, DropTarget, RenameDraft, RenameTarget,
    normalize_utf16_index, utf16_len, utf16_to_byte_index,
};

const TITLE_TEXT_SIZE: f32 = 13.0;
const ICON_IMAGE_SIZE: f32 = 48.0;
const MENU_WIDTH: f32 = 280.0;
const MENU_ROW_HEIGHT: f32 = 32.0;
const MENU_PADDING: f32 = 6.0;
const APPEARANCE_PANEL_WIDTH: f32 = 320.0;
const APPEARANCE_PANEL_HEIGHT: f32 = 336.0;
const CONFIRM_WIDTH: f32 = 400.0;
const CONFIRM_HEIGHT: f32 = 160.0;
const TOAST_WIDTH: f32 = 320.0;
const TOAST_HEIGHT: f32 = 52.0;
const TOAST_GAP: f32 = 8.0;
const RGB_STEP: u8 = 16;

const COLOR_SWATCHES: [[u8; 3]; 8] = [
    [30, 41, 59],
    [15, 23, 42],
    [51, 65, 85],
    [71, 85, 105],
    [120, 53, 15],
    [22, 101, 52],
    [88, 28, 135],
    [127, 29, 29],
];
const OPACITY_PRESETS: [f32; 4] = [0.40, 0.60, 0.75, 0.90];
const RADIUS_PRESETS: [f32; 5] = [0.0, 8.0, 12.0, 16.0, 24.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppearanceControl {
    Swatch(usize),
    RgbMinus(u8),
    RgbPlus(u8),
    Opacity(usize),
    Radius(usize),
    Cancel,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConfirmButton {
    Cancel,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HoverControl {
    Island,
    MenuRow(usize),
    Appearance(AppearanceControl),
    Confirm(ConfirmButton),
    Toast(usize),
    Settings(FenceId, MenuKind),
    CollapseButton(FenceId),
    ResizeHandle(FenceId),
}

#[derive(Debug, Clone)]
struct HoverResult {
    control: Option<HoverControl>,
    hovered_fence: Option<FenceId>,
    hovered_item: Option<ItemId>,
    cursor: CursorStyle,
}

impl HoverResult {
    fn empty() -> Self {
        Self {
            control: None,
            hovered_fence: None,
            hovered_item: None,
            cursor: CursorStyle::Arrow,
        }
    }
}

#[derive(Debug, Clone)]
enum OverlayClick {
    DismissToast(usize),
    Confirm(ConfirmButton),
    Appearance(AppearanceControl),
    CancelAppearance,
    CloseMenu,
    MenuAction(MenuAction),
    Consume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CanvasHit {
    Settings {
        fence_id: FenceId,
        kind: MenuKind,
    },
    Icon {
        item_id: ItemId,
        fence_id: Option<FenceId>,
    },
    FenceResize {
        fence_id: FenceId,
        edge: ResizeEdge,
    },
    FenceCollapse {
        fence_id: FenceId,
    },
    FenceTitle {
        fence_id: FenceId,
    },
    FenceContent {
        fence_id: FenceId,
    },
    DesktopBlank,
}

#[derive(Debug, Clone)]
struct MenuRow {
    label: String,
    action: Option<MenuAction>,
    enabled: bool,
    disabled_reason: Option<String>,
    indentation: f32,
}

enum ReleaseKind {
    CreateOrSelect,
    InternalDrag {
        item_ids: Vec<ItemId>,
        started: bool,
    },
    MoveFence(FenceId),
    ResizeFence(FenceId),
    Idle,
}

type TitleIcons = std::collections::HashMap<FenceId, LogicalRect>;

pub(super) struct OverlayView {
    island: Option<LogicalRect>,
    title_icons: std::rc::Rc<std::cell::RefCell<TitleIcons>>,
    materials: super::material::Materials,
    pub(super) shell: Entity<AppShell>,
    pub(super) monitor_key: String,
    pub(super) focus_handle: FocusHandle,
    _shell_subscription: Subscription,
    _window_subscriptions: Vec<Subscription>,
    hover_control: Option<HoverControl>,
    press_ctrl: bool,
    previous_press: Option<CanvasHit>,
    right_press: Option<CanvasHit>,
}

impl OverlayView {
    pub(super) fn new(
        shell: Entity<AppShell>,
        monitor_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let shell_subscription = cx.observe(&shell, |_view, _shell, cx| cx.notify());
        let blur_subscription = cx.on_blur(&focus_handle, window, |view, _window, cx| {
            view.shell.update(cx, |shell, cx| {
                if shell.rename_draft.is_some() {
                    shell.commit_rename(cx);
                }
            });
        });

        Self {
            shell,
            monitor_key,
            focus_handle,
            _shell_subscription: shell_subscription,
            _window_subscriptions: vec![blur_subscription],
            island: None,
            title_icons: Default::default(),
            hover_control: None,
            press_ctrl: false,
            previous_press: None,
            right_press: None,
            materials: Default::default(),
        }
    }
}

impl Focusable for OverlayView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view_entity = cx.entity();
        let focus_handle = self.focus_handle.clone();
        let root = div()
            .id("icon-nest-desktop-overlay")
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up_out))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_exit(cx.listener(Self::on_mouse_exit))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_drop::<ExternalPaths>(cx.listener(Self::on_external_drop))
            .on_file_drop_exit(cx.listener(Self::on_file_drop_exit));

        let children = self.build_children(cx);
        let press = cx.listener(Self::on_any_mouse_down);
        let input_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // The transparent client owns the entire work area. Use the
                // current press coordinates even before GPUI has a hovered
                // hitbox (first click after activation or keyboard input).
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture && bounds.contains(&event.position) {
                        press(event, window, cx);
                    }
                });
                window.handle_input(
                    &focus_handle,
                    ElementInputHandler::new(bounds, view_entity.clone()),
                    cx,
                );
            },
        )
        .absolute()
        .size_full();

        root.children(children).child(input_canvas)
    }
}

impl OverlayView {
    fn build_children(&mut self, cx: &App) -> Vec<AnyElement> {
        let shell = self.shell.read(cx);
        let contrast = icon_nest_platform::high_contrast_enabled();
        self.title_icons.borrow_mut().clear();
        self.materials.retain(shell);
        let mut children = Vec::new();
        let work_area = monitor_work_area(shell, &self.monitor_key);
        let metrics = monitor_metrics(shell, &self.monitor_key);

        let show_island = island_available(shell);
        let mut obstacles = Vec::new();
        if !shell.desktop_content_hidden || show_island {
            for (item_id, rect) in shell.free_item_layouts(&self.monitor_key) {
                if show_island {
                    obstacles.push(rect);
                }
                if shell.desktop_content_hidden {
                    continue;
                }
                if let Some(item) = shell.bridge.state.items.get(&item_id) {
                    children.push(render_icon_cell_in_parent(
                        shell,
                        item,
                        rect.x,
                        rect.y,
                        ThemePalette::default().text_primary,
                        if contrast {
                            [0, 0, 0, 255]
                        } else {
                            [0, 0, 0, 155]
                        },
                    ));
                }
            }

            let mut fences: Vec<&Fence> = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .filter(|fence| fence.monitor_key == self.monitor_key)
                .collect();
            fences.sort_by_key(|fence| fence.z_order);
            for fence in fences {
                if show_island {
                    obstacles.push(fence_visual_rect(
                        fence.origin,
                        fence.size,
                        fence_is_visually_collapsed(shell, fence),
                        metrics,
                    ));
                }
                if !shell.desktop_content_hidden {
                    children.push(self.render_fence(shell, fence, metrics, contrast));
                }
            }
        }

        if !shell.desktop_content_hidden {
            self.append_preview_elements(&mut children, shell, metrics, work_area);

            if let Some(item_id) = shell.hovered_item.as_ref()
                && !matches!(
                    shell.controller.interaction,
                    DesktopInteraction::Dragging(ref drag) if drag.started
                )
                && let Some((label, rect)) =
                    item_tooltip_geometry(shell, &self.monitor_key, item_id)
            {
                children.push(render_tooltip(&label, rect, work_area));
            }
        }

        let hovered = self.hover_control == Some(HoverControl::Island);
        self.island = if show_island {
            if !shell.bridge.toasts().is_empty()
                && shell.primary_monitor_key().as_deref() == Some(&self.monitor_key)
            {
                obstacles.push(toast_rect(work_area, 0));
            }
            crate::island::island_rect(
                work_area,
                obstacles,
                hovered || shell.desktop_content_hidden,
            )
        } else {
            None
        };
        if let Some(rect) = self.island {
            let palette = ThemePalette::default();
            let label = crate::i18n::island_label(
                shell.bridge.state.items.len(),
                shell.desktop_content_hidden,
                hovered,
            );
            let dot = if contrast {
                [255; 4]
            } else if shell.desktop_content_hidden {
                palette.text_secondary
            } else {
                palette.accent
            };
            children.push(
                floating_panel(rect, contrast)
                    .rounded(px(rect.height / 2.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(9.0))
                    .text_size(px(TITLE_TEXT_SIZE))
                    .text_color(rgba(palette.text_primary))
                    .child(div().size(px(7.0)).rounded(px(4.0)).bg(rgba(dot)))
                    .child(label)
                    .into_any_element(),
            );
        }

        if let Some(menu) = shell
            .context_menu
            .as_ref()
            .filter(|menu| menu.monitor_key == self.monitor_key)
        {
            let menu_items = shell.bridge.menu(menu.kind, menu.fence_id);
            children.push(render_context_menu(
                &menu_items,
                menu.position,
                work_area,
                self.hover_control,
                contrast,
            ));
        }

        if let Some(draft) = shell.appearance_draft.as_ref()
            && fence_monitor(shell, draft.fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            let fence_name = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == draft.fence_id)
                .map_or_else(
                    || text(TextKey::Appearance).to_owned(),
                    |fence| fence.name.clone(),
                );
            let fence = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == draft.fence_id);
            let panel_rect = fence.map_or_else(
                || centered_rect(work_area, APPEARANCE_PANEL_WIDTH, APPEARANCE_PANEL_HEIGHT),
                |fence| appearance_panel_rect(fence, work_area, metrics),
            );
            children.push(render_appearance_panel(
                &fence_name,
                draft,
                panel_rect,
                self.hover_control,
                contrast,
            ));
        }

        if let Some(fence_id) = shell.pending_delete_fence
            && fence_monitor(shell, fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            let fence_name = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .map_or_else(
                    || text(TextKey::DeleteFence).to_owned(),
                    |fence| fence.name.clone(),
                );
            children.push(render_delete_confirmation(
                &fence_name,
                work_area,
                self.hover_control,
            ));
        }

        if shell.primary_monitor_key().as_deref() == Some(self.monitor_key.as_str()) {
            let toasts = shell.bridge.toasts();
            if !toasts.is_empty() {
                for (index, toast) in toasts.iter().enumerate() {
                    let rect = toast_rect(work_area, index);
                    children.push(render_toast(toast, index, rect, self.hover_control));
                }
            }
        }

        children
    }

    fn render_fence(
        &self,
        shell: &AppShell,
        fence: &Fence,
        metrics: ThemeMetrics,
        contrast: bool,
    ) -> AnyElement {
        let appearance = shell
            .bridge
            .appearance_preview(fence.id)
            .unwrap_or(&fence.appearance);
        let (origin, size) = preview_fence_geometry(shell, fence, metrics);
        let visually_collapsed = fence_is_visually_collapsed(shell, fence);
        let rect = fence_visual_rect(origin, size, visually_collapsed, metrics);
        let palette = ThemePalette::default();
        let items = shell.bridge.state.items_in_fence(fence.id);
        let scroll = shell.scroll_for(fence);
        let focused = shell.controller.focus == FocusTarget::Fence(fence.id);
        let hovered = shell.hovered_fence == Some(fence.id)
            || matches!(
                self.hover_control,
                Some(HoverControl::CollapseButton(id) | HoverControl::ResizeHandle(id))
                    if id == fence.id
            );
        let moving_or_resizing = matches!(
            shell.controller.interaction,
            DesktopInteraction::MovingFence { fence_id, .. }
                | DesktopInteraction::ResizingFence { fence_id, .. }
                if fence_id == fence.id
        );
        let dragged_from_here = matches!(
            &shell.controller.interaction,
            DesktopInteraction::Dragging(drag)
                if drag.started && drag.source_fence == Some(fence.id)
        );
        let drop_state = drop_state_for_fence(shell, &self.monitor_key, fence.id);
        let locked_attempt = shell
            .locked_move_attempt
            .is_some_and(|(fence_id, _, _)| fence_id == fence.id);

        let glass = Glass::fence(
            appearance,
            rect.height,
            hovered || moving_or_resizing,
            contrast,
        );
        let text_color = glass.ink;
        let indicator = if let Some((valid, _)) = drop_state {
            Some(if valid {
                [34, 197, 94, 255]
            } else {
                [239, 68, 68, 255]
            })
        } else if locked_attempt {
            Some([245, 158, 11, 255])
        } else if focused || moving_or_resizing || dragged_from_here {
            Some(palette.accent)
        } else {
            None
        };

        let mut container = div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.width))
            .h(px(rect.height))
            .rounded(px(glass.radius))
            .overflow_hidden();
        container = if contrast {
            container.bg(rgba(glass.face[0]))
        } else {
            container.child(self.materials.surface(
                fence.id,
                glass,
                rect,
                shell.monitor(&self.monitor_key),
                &shell.material,
            ))
        };
        // GPUI masks descendants to a rectangle. Keep every child inside
        // the curved face, including the partially scrolled last row.
        if let Some(color) = indicator {
            container = container.child(
                div()
                    .absolute()
                    .left(px(rect.width / 2.0 - 18.0))
                    .top(px(1.0))
                    .w(px(36.0))
                    .h(px(2.0))
                    .rounded(px(1.0))
                    .bg(rgba(color)),
            );
        }

        let button = |control: HoverControl| {
            let active = self.hover_control == Some(control)
                || matches!(control,
                HoverControl::Settings(id, kind) if shell.context_menu.as_ref().is_some_and(|m| m.fence_id == Some(id) && m.kind == kind));
            let button = div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .min_w(px(24.0))
                .h(px(24.0))
                .rounded(px(8.0));
            if active {
                button.bg(rgba(glass.ink)).text_color(rgba([
                    glass.backing[0],
                    glass.backing[1],
                    glass.backing[2],
                    255,
                ]))
            } else {
                button.text_color(rgba(text_color))
            }
        };
        let mut title_bar = div()
            .absolute()
            .left(px(0.0))
            .top(px(0.0))
            .w(px(rect.width))
            .h(px(TITLE_BAR_HEIGHT))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .pl(px(64.0))
            .pr(px(64.0));

        let editing_this_fence = shell.rename_draft.as_ref().is_some_and(|draft| {
            draft.target == RenameTarget::Fence(fence.id)
                || draft.target == RenameTarget::FenceIcon(fence.id)
        });
        if editing_this_fence && let Some(draft) = shell.rename_draft.as_ref() {
            let editor_width = (rect.width - 128.0).clamp(72.0, 280.0);
            title_bar = title_bar.child(render_rename_editor(draft, editor_width));
        } else {
            let mut title_content = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .max_w(px((rect.width - 128.0).max(0.0)));
            // Measure the rendered control: both custom glyphs and translated
            // titles can change the centered group's width and position.
            let icons = self.title_icons.clone();
            let id = fence.id;
            let measure = canvas(
                |_, _, _| (),
                move |bounds, _, _, _| {
                    let p = logical_point(bounds.origin);
                    icons.borrow_mut().insert(
                        id,
                        LogicalRect::new(
                            p.x,
                            p.y,
                            bounds.size.width.into(),
                            bounds.size.height.into(),
                        ),
                    );
                },
            )
            .absolute()
            .size_full();
            title_content = title_content.child(
                button(HoverControl::Settings(id, MenuKind::FenceIcons))
                    .relative()
                    .max_w(px(((rect.width - 128.0) * 0.4).max(24.0)))
                    .text_size(px(15.0))
                    .child(
                        div()
                            .truncate()
                            .child(fence.custom_icon.clone().unwrap_or_else(|| "▦".to_owned())),
                    )
                    .child(measure),
            );
            title_content = title_content.child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(TITLE_TEXT_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(text_color))
                    .child(fence.name.clone()),
            );
            if fence.locked {
                title_content = title_content.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .text_color(rgba(text_color))
                        .child(if rect.width < 260.0 {
                            "🔒"
                        } else {
                            "已锁定"
                        }),
                );
            }
            title_bar = title_bar.child(title_content);
        }

        let gear = gear_rect(rect);
        let collapse = collapse_button_rect(rect);
        title_bar = title_bar
            .child(
                button(HoverControl::Settings(fence.id, MenuKind::FenceTitle))
                    .absolute()
                    .left(px(gear.x - rect.x))
                    .top(px(gear.y - rect.y))
                    .w(px(gear.width))
                    .text_size(px(17.0))
                    .child("⚙"),
            )
            .child(
                button(HoverControl::CollapseButton(fence.id))
                    .absolute()
                    .left(px(collapse.x - rect.x))
                    .top(px(collapse.y - rect.y))
                    .w(px(collapse.width))
                    .text_size(px(13.0))
                    .child(if visually_collapsed { "▸" } else { "▾" }),
            );
        container = container.child(title_bar);

        if !visually_collapsed {
            let content_height = (rect.height - TITLE_BAR_HEIGHT - 8.0).max(0.0);
            let mut content = div()
                .absolute()
                .left(px(0.0))
                .top(px(TITLE_BAR_HEIGHT))
                .w(px(rect.width))
                .h(px(content_height))
                .overflow_hidden();

            if items.is_empty() {
                content = content.child(
                    div()
                        .absolute()
                        .left(px(FENCE_PADDING))
                        .top(px(FENCE_PADDING))
                        .w(px((rect.width - 2.0 * FENCE_PADDING).max(0.0)))
                        .h(px((content_height - 2.0 * FENCE_PADDING).max(0.0)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.0))
                        .child(
                            div()
                                .rounded(px(5.0))
                                .px(px(5.0))
                                .bg(rgba(glass.backing))
                                .text_color(rgba(text_color))
                                .child(text(TextKey::EmptyFenceHint)),
                        ),
                );
            } else {
                for (index, item) in items.iter().enumerate() {
                    let local =
                        icon_grid_position_with_alignment(index, size.width, fence.icon_alignment);
                    let y = local.y - scroll;
                    if y + ICON_CELL_HEIGHT < 0.0 || y > content_height {
                        continue;
                    }
                    content = content.child(render_icon_cell_in_parent(
                        shell,
                        item,
                        local.x,
                        y,
                        text_color,
                        glass.backing,
                    ));
                }
            }
            container = container.child(content);
        }

        if (hovered || moving_or_resizing) && !visually_collapsed && !fence.locked {
            container = container.child(
                div()
                    .absolute()
                    .left(px(rect.width / 2.0 - 16.0))
                    .top(px(rect.height - 5.0))
                    .w(px(32.0))
                    .h(px(3.0))
                    .rounded(px(1.5))
                    .bg(rgba(glass.rim)),
            );
        }
        container.into_any_element()
    }

    fn append_preview_elements(
        &self,
        children: &mut Vec<AnyElement>,
        shell: &AppShell,
        metrics: ThemeMetrics,
        work_area: LogicalRect,
    ) {
        if shell.interaction_monitor.as_ref() == Some(&self.monitor_key) {
            match &shell.controller.interaction {
                DesktopInteraction::CreatingFence {
                    origin,
                    current,
                    started,
                    ..
                } if *started => {
                    let rect = metrics.selection_rect(*origin, *current);
                    children.push(
                        div()
                            .absolute()
                            .left(px(rect.x))
                            .top(px(rect.y))
                            .w(px(rect.width))
                            .h(px(rect.height))
                            .rounded(px(4.0))
                            .bg(rgba(ThemePalette::default().selection_fill))
                            .border_1()
                            .border_color(rgba(ThemePalette::default().selection_border))
                            .into_any_element(),
                    );
                }
                DesktopInteraction::Selecting(selection) if selection.is_active() => {
                    let rect = selection.rect(metrics);
                    children.push(
                        div()
                            .absolute()
                            .left(px(rect.x))
                            .top(px(rect.y))
                            .w(px(rect.width))
                            .h(px(rect.height))
                            .rounded(px(2.0))
                            .bg(rgba(ThemePalette::default().selection_fill))
                            .border_1()
                            .border_color(rgba(ThemePalette::default().selection_border))
                            .into_any_element(),
                    );
                }
                DesktopInteraction::Dragging(drag) if drag.started => {
                    self.append_drag_preview(children, shell, drag, work_area);
                }
                _ => {}
            }
        }
        if shell
            .external_drag_monitor
            .as_deref()
            .is_some_and(|monitor| monitor == self.monitor_key)
            && let Some(position) = shell.external_drag_position
        {
            let target = shell.drop_target_at(&self.monitor_key, position, &[]);
            let label = match target {
                DropTarget::Fence {
                    fence_id, locked, ..
                } => {
                    let name = shell
                        .bridge
                        .state
                        .layout
                        .fences
                        .iter()
                        .find(|fence| fence.id == fence_id)
                        .map_or_else(|| "分区".to_owned(), |fence| fence.name.clone());
                    if locked {
                        format!("无法放入已锁定分区「{name}」")
                    } else {
                        format!("放入「{name}」")
                    }
                }
                DropTarget::Free { .. } => "放入自由桌面".to_owned(),
            };
            children.push(render_floating_hint(position, &label, work_area));
        }
    }

    fn append_drag_preview(
        &self,
        children: &mut Vec<AnyElement>,
        shell: &AppShell,
        drag: &DragSession,
        work_area: LogicalRect,
    ) {
        let palette = ThemePalette::default();
        if let Some(fence_id) = drag.hovered_fence
            && drag.target_valid
            && let Some(fence) = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
            && !fence.collapsed
        {
            let count = shell.bridge.state.items_in_fence(fence.id).len();
            let insert_index = drag.insert_index.unwrap_or(count).min(count);
            let scroll = shell.scroll_for(fence);
            let line = drop_insert_line(fence, insert_index, count, scroll);
            let content_top = fence.origin.y + TITLE_BAR_HEIGHT + 4.0;
            let content_bottom = fence.origin.y + fence.size.height - 4.0;
            let y = line
                .y
                .clamp(content_top, (content_bottom - 8.0).max(content_top));
            let height = line.height.min((content_bottom - y).max(8.0));
            children.push(
                div()
                    .absolute()
                    .left(px(line.x - 2.0))
                    .top(px(y))
                    .w(px(4.0))
                    .h(px(height))
                    .rounded(px(2.0))
                    .bg(rgba([34, 197, 94, 245]))
                    .border_1()
                    .border_color(rgba([187, 247, 208, 255]))
                    .into_any_element(),
            );
        }

        let ghost_x = (drag.current.x - ICON_IMAGE_SIZE / 2.0 - 8.0).clamp(
            work_area.x,
            (work_area.right() - ICON_CELL_WIDTH).max(work_area.x),
        );
        let ghost_y = (drag.current.y - ICON_IMAGE_SIZE / 2.0 - 8.0).clamp(
            work_area.y,
            (work_area.bottom() - ICON_CELL_HEIGHT).max(work_area.y),
        );
        let mut ghost = div()
            .absolute()
            .left(px(ghost_x))
            .top(px(ghost_y))
            .w(px(ICON_CELL_WIDTH))
            .h(px(ICON_CELL_HEIGHT))
            .rounded(px(6.0))
            .opacity(0.78);
        if let Some(item_id) = drag.item_ids.first()
            && let Some(item) = shell.bridge.state.items.get(item_id)
        {
            if let Some(image) = icon_image_for_item(shell, item) {
                ghost = ghost.child(
                    img(image.clone())
                        .absolute()
                        .left(px(20.0))
                        .top(px(4.0))
                        .w(px(48.0))
                        .h(px(48.0))
                        .object_fit(ObjectFit::Contain),
                );
            } else {
                ghost = ghost.child(
                    div()
                        .absolute()
                        .left(px(20.0))
                        .top(px(4.0))
                        .w(px(48.0))
                        .h(px(48.0))
                        .rounded(px(6.0))
                        .bg(rgba([71, 85, 105, 230]))
                        .border_1()
                        .border_color(rgba([148, 163, 184, 230])),
                );
            }
            let label = if drag.item_ids.len() > 1 {
                format!("{} 项", drag.item_ids.len())
            } else {
                item.effective_display_name()
            };
            let label_color = if drag.target_valid {
                palette.text_primary
            } else {
                [254, 202, 202, 255]
            };
            ghost = ghost.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(56.0))
                    .w(px(ICON_CELL_WIDTH))
                    .h(px(28.0))
                    .rounded(px(4.0))
                    .bg(Rgba {
                        r: 0.02,
                        g: 0.03,
                        b: 0.06,
                        a: 0.88,
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(rgba(label_color))
                    .truncate()
                    .child(label),
            );
        }
        children.push(ghost.into_any_element());

        if drag.hovered_free_desktop {
            let label = if drag.target_valid {
                "放到自由桌面"
            } else {
                "来源分区已锁定"
            };
            children.push(render_floating_hint(drag.current, label, work_area));
        }
    }

    fn hover_at(&self, shell: &AppShell, point: LogicalPoint) -> HoverResult {
        let work_area = monitor_work_area(shell, &self.monitor_key);
        let metrics = monitor_metrics(shell, &self.monitor_key);

        if let Some(draft) = shell.rename_draft.as_ref()
            && rename_editor_rect(shell, draft, metrics, &self.monitor_key)
                .is_some_and(|rect| rect.contains_point(point))
        {
            return HoverResult {
                cursor: CursorStyle::IBeam,
                ..HoverResult::empty()
            };
        }

        if let Some(fence_id) = shell.pending_delete_fence
            && fence_monitor(shell, fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            let dialog = confirm_dialog_rect(work_area);
            let cancel = confirm_button_rect(dialog, ConfirmButton::Cancel);
            let confirm = confirm_button_rect(dialog, ConfirmButton::Confirm);
            if cancel.contains_point(point) {
                return HoverResult {
                    control: Some(HoverControl::Confirm(ConfirmButton::Cancel)),
                    cursor: CursorStyle::PointingHand,
                    ..HoverResult::empty()
                };
            }
            if confirm.contains_point(point) {
                return HoverResult {
                    control: Some(HoverControl::Confirm(ConfirmButton::Confirm)),
                    cursor: CursorStyle::PointingHand,
                    ..HoverResult::empty()
                };
            }
            return HoverResult::empty();
        }

        if let Some(draft) = shell.appearance_draft.as_ref()
            && fence_monitor(shell, draft.fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            let fence = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == draft.fence_id);
            let panel_rect = fence.map_or_else(
                || centered_rect(work_area, APPEARANCE_PANEL_WIDTH, APPEARANCE_PANEL_HEIGHT),
                |fence| appearance_panel_rect(fence, work_area, metrics),
            );
            let control = appearance_control_at(panel_rect, point);
            return HoverResult {
                control: control.map(HoverControl::Appearance),
                cursor: if control.is_some() {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::Arrow
                },
                ..HoverResult::empty()
            };
        }

        if let Some(menu) = shell.context_menu.as_ref()
            && menu.monitor_key == self.monitor_key
        {
            let items = shell.bridge.menu(menu.kind, menu.fence_id);
            let rows = menu_rows(&items);
            let rect = menu_rect(menu.position, rows.len(), work_area);
            if let Some(index) = menu_row_at(rect, rows.len(), point) {
                let enabled = rows.get(index).is_some_and(|row| row.enabled);
                return HoverResult {
                    control: Some(HoverControl::MenuRow(index)),
                    cursor: if enabled {
                        CursorStyle::PointingHand
                    } else {
                        CursorStyle::Arrow
                    },
                    ..HoverResult::empty()
                };
            }
            return HoverResult::empty();
        }

        if shell.primary_monitor_key().as_deref() == Some(self.monitor_key.as_str()) {
            let count = shell.bridge.toasts().len();
            for index in 0..count {
                if toast_rect(work_area, index).contains_point(point) {
                    return HoverResult {
                        control: Some(HoverControl::Toast(index)),
                        cursor: CursorStyle::PointingHand,
                        ..HoverResult::empty()
                    };
                }
            }
        }

        if island_available(shell) && self.island.is_some_and(|rect| rect.contains_point(point)) {
            return HoverResult {
                control: Some(HoverControl::Island),
                cursor: CursorStyle::PointingHand,
                ..HoverResult::empty()
            };
        }
        if shell.desktop_content_hidden {
            return HoverResult::empty();
        }

        match hit_test_canvas(shell, &self.monitor_key, point, &self.title_icons.borrow()) {
            CanvasHit::Icon { item_id, fence_id } => HoverResult {
                control: None,
                hovered_fence: fence_id,
                hovered_item: Some(item_id),
                cursor: CursorStyle::PointingHand,
            },
            CanvasHit::FenceResize { fence_id, edge } => {
                let locked = fence_is_locked(shell, fence_id);
                HoverResult {
                    control: Some(HoverControl::ResizeHandle(fence_id)),
                    hovered_fence: Some(fence_id),
                    hovered_item: None,
                    cursor: if locked {
                        CursorStyle::OperationNotAllowed
                    } else {
                        resize_cursor(edge)
                    },
                }
            }
            CanvasHit::Settings { fence_id, kind } => HoverResult {
                control: Some(HoverControl::Settings(fence_id, kind)),
                hovered_fence: Some(fence_id),
                hovered_item: None,
                cursor: CursorStyle::PointingHand,
            },
            CanvasHit::FenceCollapse { fence_id } => HoverResult {
                control: Some(HoverControl::CollapseButton(fence_id)),
                hovered_fence: Some(fence_id),
                hovered_item: None,
                cursor: CursorStyle::PointingHand,
            },
            CanvasHit::FenceTitle { fence_id } => {
                let locked = fence_is_locked(shell, fence_id);
                HoverResult {
                    control: None,
                    hovered_fence: Some(fence_id),
                    hovered_item: None,
                    cursor: if locked {
                        CursorStyle::OperationNotAllowed
                    } else {
                        CursorStyle::OpenHand
                    },
                }
            }
            CanvasHit::FenceContent { fence_id } => HoverResult {
                control: None,
                hovered_fence: Some(fence_id),
                hovered_item: None,
                cursor: CursorStyle::Arrow,
            },
            CanvasHit::DesktopBlank => HoverResult::empty(),
        }
    }

    fn overlay_click_at(
        &self,
        shell: &AppShell,
        point: LogicalPoint,
        button: MouseButton,
    ) -> Option<OverlayClick> {
        let work_area = monitor_work_area(shell, &self.monitor_key);
        let metrics = monitor_metrics(shell, &self.monitor_key);

        if shell.primary_monitor_key().as_deref() == Some(self.monitor_key.as_str()) {
            let count = shell.bridge.toasts().len();
            for index in 0..count {
                if toast_rect(work_area, index).contains_point(point) {
                    return Some(if button == MouseButton::Left {
                        OverlayClick::DismissToast(index)
                    } else {
                        OverlayClick::Consume
                    });
                }
            }
        }

        if let Some(fence_id) = shell.pending_delete_fence
            && fence_monitor(shell, fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            if button != MouseButton::Left {
                return Some(OverlayClick::Consume);
            }
            let dialog = confirm_dialog_rect(work_area);
            if confirm_button_rect(dialog, ConfirmButton::Confirm).contains_point(point) {
                return Some(OverlayClick::Confirm(ConfirmButton::Confirm));
            }
            if confirm_button_rect(dialog, ConfirmButton::Cancel).contains_point(point) {
                return Some(OverlayClick::Confirm(ConfirmButton::Cancel));
            }
            return Some(OverlayClick::Confirm(ConfirmButton::Cancel));
        }

        if let Some(draft) = shell.appearance_draft.as_ref()
            && fence_monitor(shell, draft.fence_id).as_deref() == Some(self.monitor_key.as_str())
        {
            let fence = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == draft.fence_id);
            let panel_rect = fence.map_or_else(
                || centered_rect(work_area, APPEARANCE_PANEL_WIDTH, APPEARANCE_PANEL_HEIGHT),
                |fence| appearance_panel_rect(fence, work_area, metrics),
            );
            if !panel_rect.contains_point(point) {
                return Some(if button == MouseButton::Left {
                    OverlayClick::CancelAppearance
                } else {
                    OverlayClick::Consume
                });
            }
            if button != MouseButton::Left {
                return Some(OverlayClick::Consume);
            }
            return Some(
                appearance_control_at(panel_rect, point)
                    .map_or(OverlayClick::Consume, OverlayClick::Appearance),
            );
        }

        if let Some(menu) = shell.context_menu.as_ref() {
            if menu.monitor_key == self.monitor_key {
                let items = shell.bridge.menu(menu.kind, menu.fence_id);
                let rows = menu_rows(&items);
                let rect = menu_rect(menu.position, rows.len(), work_area);
                if rect.contains_point(point) {
                    if button != MouseButton::Left {
                        return Some(OverlayClick::Consume);
                    }
                    return Some(menu_row_at(rect, rows.len(), point).map_or(
                        OverlayClick::Consume,
                        |index| match rows.get(index) {
                            Some(row) if row.enabled => match row.action.clone() {
                                Some(action) => OverlayClick::MenuAction(action),
                                None => OverlayClick::Consume,
                            },
                            _ => OverlayClick::Consume,
                        },
                    ));
                }
            }
            if button == MouseButton::Left {
                return Some(OverlayClick::CloseMenu);
            }
        }

        None
    }

    fn execute_overlay_click(&mut self, click: OverlayClick, cx: &mut Context<Self>) {
        match click {
            OverlayClick::DismissToast(index) => {
                self.shell
                    .update(cx, |shell, cx| shell.dismiss_toast_at(index, cx));
            }
            OverlayClick::Confirm(ConfirmButton::Confirm) => {
                self.shell
                    .update(cx, |shell, cx| shell.confirm_delete_fence(cx));
            }
            OverlayClick::Confirm(ConfirmButton::Cancel) => {
                self.shell
                    .update(cx, |shell, cx| shell.cancel_delete_fence(cx));
            }
            OverlayClick::Appearance(control) => self.handle_appearance_control(control, cx),
            OverlayClick::CancelAppearance => {
                self.shell
                    .update(cx, |shell, cx| shell.cancel_appearance(cx));
            }
            OverlayClick::CloseMenu => {
                self.shell.update(cx, |shell, cx| {
                    shell.context_menu = None;
                    cx.notify();
                });
            }
            OverlayClick::MenuAction(action) => {
                self.shell
                    .update(cx, |shell, cx| shell.run_menu_action(action, cx));
            }
            OverlayClick::Consume => {}
        }
        self.hover_control = None;
        cx.notify();
    }

    fn handle_appearance_control(&mut self, control: AppearanceControl, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| {
            let Some(draft) = shell.appearance_draft.as_mut() else {
                return;
            };
            let mut appearance = draft.appearance.clone();
            match control {
                AppearanceControl::Swatch(index) => {
                    if let Some(rgb) = COLOR_SWATCHES.get(index) {
                        appearance.background_rgb = *rgb;
                    }
                }
                AppearanceControl::RgbMinus(channel) => {
                    if let Some(value) = appearance.background_rgb.get_mut(channel as usize) {
                        *value = value.saturating_sub(RGB_STEP);
                    }
                }
                AppearanceControl::RgbPlus(channel) => {
                    if let Some(value) = appearance.background_rgb.get_mut(channel as usize) {
                        *value = value.saturating_add(RGB_STEP);
                    }
                }
                AppearanceControl::Opacity(index) => {
                    if let Some(value) = OPACITY_PRESETS.get(index) {
                        appearance.opacity = *value;
                    }
                }
                AppearanceControl::Radius(index) => {
                    if let Some(value) = RADIUS_PRESETS.get(index) {
                        appearance.corner_radius = *value;
                    }
                }
                AppearanceControl::Cancel => {
                    shell.cancel_appearance(cx);
                    return;
                }
                AppearanceControl::Confirm => {
                    shell.commit_appearance(cx);
                    return;
                }
            }
            shell.preview_appearance(appearance, cx);
        });
    }

    fn on_any_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.right_press = None;
        let previous = self.previous_press.take();
        cx.stop_propagation();
        if cx.has_active_drag() {
            return;
        }
        let point = logical_point(event.position);
        let monitor_key = self.monitor_key.clone();
        let metrics = monitor_metrics(self.shell.read(cx), &monitor_key);

        // Consume only painted left presses, before activating the desktop window.
        if event.button == MouseButton::Left
            && island_available(self.shell.read(cx))
            && self.island.is_some_and(|rect| rect.contains_point(point))
        {
            self.shell
                .update(cx, |shell, cx| shell.toggle_desktop_content_hidden(cx));
            return;
        }

        let editing = self.shell.read(cx).rename_draft.is_some();
        if editing {
            let inside_editor = {
                let shell = self.shell.read(cx);
                shell
                    .rename_draft
                    .as_ref()
                    .and_then(|draft| rename_editor_rect(shell, draft, metrics, &self.monitor_key))
                    .is_some_and(|rect| rect.contains_point(point))
            };
            if inside_editor {
                if event.button == MouseButton::Left {
                    window.focus(&self.focus_handle, cx);
                    self.set_rename_caret_from_point(point, cx);
                }
                return;
            }
            self.shell.update(cx, |shell, cx| shell.commit_rename(cx));
        }

        if let Ok(handle) = HasWindowHandle::window_handle(window) {
            let _ = icon_nest_platform::activate_overlay(handle.as_raw());
        }
        window.focus(&self.focus_handle, cx);

        let overlay_click = {
            let shell = self.shell.read(cx);
            self.overlay_click_at(shell, point, event.button)
        };
        if let Some(click) = overlay_click {
            self.execute_overlay_click(click, cx);
            return;
        }

        if event.button == MouseButton::Right {
            // GPUI releases Win32 capture on button-up. Do not enter the
            // native popup loop before then or consume a control's release.
            self.right_press = Some(hit_test_canvas(
                self.shell.read(cx),
                &monitor_key,
                point,
                &self.title_icons.borrow(),
            ));
            self.hover_control = None;
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }

        let hit = hit_test_canvas(
            self.shell.read(cx),
            &monitor_key,
            point,
            &self.title_icons.borrow(),
        );
        let double = pair_press(previous, &hit, event.click_count);
        if !double {
            self.previous_press = Some(hit.clone());
        }
        self.press_ctrl = event.modifiers.control;
        self.shell.update(cx, |shell, cx| {
            shell.interaction_monitor = Some(monitor_key.clone());
            handle_canvas_left_down(
                shell,
                &monitor_key,
                point,
                hit,
                double,
                event.modifiers.control,
                cx,
            );
        });
        self.hover_control = None;
        cx.notify();
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left {
            self.finish_pointer(event.position, cx);
        } else if event.button == MouseButton::Right
            && let Some(hit) = self.right_press.take()
        {
            cx.stop_propagation();
            let point = logical_point(event.position);
            let shell = self.shell.read(cx);
            if hit_test_canvas(shell, &self.monitor_key, point, &self.title_icons.borrow()) != hit
                || self.overlay_click_at(shell, point, event.button).is_some()
            {
                return;
            }
            let Ok(handle) = HasWindowHandle::window_handle(window) else {
                return;
            };
            self.shell.update(cx, |shell, cx| {
                open_context_menu_at(
                    shell,
                    &self.monitor_key,
                    point,
                    hit,
                    handle.as_raw(),
                    event.modifiers.shift,
                    cx,
                );
            });
        }
    }

    fn on_mouse_up_out(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left {
            self.finish_pointer(event.position, cx);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let point = logical_point(event.position);
        let monitor_key = self.monitor_key.clone();

        if cx.has_active_drag() {
            let target_valid = self.shell.update(cx, |shell, cx| {
                shell.external_drag_position = Some(point);
                shell.external_drag_monitor = Some(monitor_key.clone());
                let target = shell.drop_target_at(&monitor_key, point, &[]);
                let valid = match &target {
                    DropTarget::Fence {
                        fence_id, locked, ..
                    } => {
                        shell.hovered_fence = Some(*fence_id);
                        shell.hovered_item = None;
                        !*locked
                    }
                    DropTarget::Free { .. } => {
                        shell.hovered_fence = None;
                        shell.hovered_item = None;
                        true
                    }
                };
                cx.notify();
                valid
            });
            window.set_window_cursor_style(if target_valid {
                CursorStyle::DragCopy
            } else {
                CursorStyle::OperationNotAllowed
            });
            return;
        }

        let active_interaction = {
            let shell = self.shell.read(cx);
            !matches!(shell.controller.interaction, DesktopInteraction::Idle)
        };

        if !active_interaction {
            let hover = {
                let shell = self.shell.read(cx);
                self.hover_at(shell, point)
            };
            let hovered_changed = {
                let shell = self.shell.read(cx);
                shell.hovered_fence != hover.hovered_fence
                    || shell.hovered_item != hover.hovered_item
            };
            if hovered_changed {
                self.shell.update(cx, |shell, _cx| {
                    shell.hovered_fence = hover.hovered_fence;
                    shell.hovered_item = hover.hovered_item;
                });
            }
            if self.hover_control != hover.control || hovered_changed {
                self.hover_control = hover.control;
                cx.notify();
            }
            window.set_window_cursor_style(hover.cursor);
            return;
        }

        let cursor = self.shell.update(cx, |shell, cx| {
            shell.interaction_monitor = Some(monitor_key.clone());
            shell.controller.update_pointer(point);
            let interaction_cursor = match &shell.controller.interaction {
                DesktopInteraction::Dragging(drag) if drag.started => {
                    let item_ids = drag.item_ids.clone();
                    let current = drag.current;
                    let target = shell.drop_target_at(&monitor_key, current, &item_ids);
                    let source_locked = shell.source_items_locked(&item_ids);
                    let mut cursor = CursorStyle::ClosedHand;
                    if let DesktopInteraction::Dragging(drag) = &mut shell.controller.interaction {
                        match target {
                            DropTarget::Fence {
                                fence_id,
                                insert_index,
                                locked,
                            } => {
                                drag.hovered_fence = Some(fence_id);
                                drag.hovered_free_desktop = false;
                                drag.target_monitor = None;
                                drag.insert_index = Some(insert_index);
                                drag.target_valid = !locked && !source_locked;
                            }
                            DropTarget::Free {
                                monitor_key,
                                position: _,
                            } => {
                                drag.hovered_fence = None;
                                drag.hovered_free_desktop = true;
                                drag.target_monitor = Some(monitor_key);
                                drag.insert_index = None;
                                drag.target_valid = !source_locked;
                            }
                        }
                        cursor = if drag.target_valid {
                            CursorStyle::ClosedHand
                        } else {
                            CursorStyle::OperationNotAllowed
                        };
                        shell.hovered_fence = drag.hovered_fence;
                        shell.hovered_item = None;
                    }
                    cursor
                }
                DesktopInteraction::Dragging(drag) => {
                    shell.hovered_fence = drag.source_fence;
                    shell.hovered_item = None;
                    CursorStyle::OpenHand
                }
                DesktopInteraction::CreatingFence { .. } | DesktopInteraction::Selecting(_) => {
                    shell.hovered_fence = None;
                    shell.hovered_item = None;
                    CursorStyle::Crosshair
                }
                DesktopInteraction::MovingFence { fence_id, .. } => {
                    shell.hovered_fence = Some(*fence_id);
                    shell.hovered_item = None;
                    CursorStyle::ClosedHand
                }
                DesktopInteraction::ResizingFence { fence_id, edge, .. } => {
                    shell.hovered_fence = Some(*fence_id);
                    shell.hovered_item = None;
                    resize_cursor(*edge)
                }
                DesktopInteraction::Idle => CursorStyle::Arrow,
            };
            cx.notify();
            interaction_cursor
        });
        self.hover_control = None;
        window.set_window_cursor_style(cursor);
        cx.notify();
    }

    fn on_mouse_exit(
        &mut self,
        event: &gpui::MouseExitEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let monitor_key = self.monitor_key.clone();
        let point = logical_point(event.position);
        let (drag_ids, drag_started) = {
            let shell = self.shell.read(cx);
            match &shell.controller.interaction {
                DesktopInteraction::Dragging(drag) => (Some(drag.item_ids.clone()), drag.started),
                _ => (None, false),
            }
        };

        if let Some(item_ids) = drag_ids {
            if drag_started {
                self.shell.update(cx, |shell, cx| {
                    shell.controller.interaction = DesktopInteraction::Idle;
                    shell.pending_click_select = None;
                    shell.handle_drag_out(&monitor_key, item_ids, cx);
                });
            } else {
                self.shell.update(cx, |shell, cx| {
                    shell.interaction_monitor = Some(monitor_key.clone());
                    shell.controller.update_pointer(point);
                    shell.controller.interaction = DesktopInteraction::Idle;
                    shell.pending_click_select = None;
                    cx.notify();
                });
            }
        } else if !matches!(
            self.shell.read(cx).controller.interaction,
            DesktopInteraction::Idle
        ) {
            self.shell.update(cx, |shell, _cx| {
                shell.interaction_monitor = Some(monitor_key.clone());
                shell.controller.update_pointer(point);
            });
        }

        self.shell.update(cx, |shell, _cx| {
            shell.hovered_fence = None;
            shell.hovered_item = None;
        });
        self.hover_control = None;
        window.set_window_cursor_style(CursorStyle::Arrow);
        cx.notify();
    }

    fn finish_pointer(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        let point = logical_point(position);
        let monitor_key = self.monitor_key.clone();
        let press_ctrl = self.press_ctrl;
        if let Some(hit) = &self.previous_press {
            let shell = self.shell.read(cx);
            if hit_test_canvas(shell, &monitor_key, point, &self.title_icons.borrow()) != *hit
                || matches!(&shell.controller.interaction, DesktopInteraction::Dragging(drag) if drag.started)
                || matches!(
                    &shell.controller.interaction,
                    DesktopInteraction::CreatingFence { started: true, .. }
                )
            {
                self.previous_press = None;
            }
        }

        self.shell.update(cx, |shell, cx| {
            shell.interaction_monitor = Some(monitor_key.clone());
            shell.controller.update_pointer(point);
            let release = match &shell.controller.interaction {
                DesktopInteraction::CreatingFence { .. } | DesktopInteraction::Selecting(_) => {
                    ReleaseKind::CreateOrSelect
                }
                DesktopInteraction::Dragging(drag) => ReleaseKind::InternalDrag {
                    item_ids: drag.item_ids.clone(),
                    started: drag.started,
                },
                DesktopInteraction::MovingFence { fence_id, .. } => {
                    ReleaseKind::MoveFence(*fence_id)
                }
                DesktopInteraction::ResizingFence { fence_id, .. } => {
                    ReleaseKind::ResizeFence(*fence_id)
                }
                DesktopInteraction::Idle => ReleaseKind::Idle,
            };

            match release {
                ReleaseKind::CreateOrSelect => {
                    finish_create_or_select(shell, &monitor_key, point, cx);
                }
                ReleaseKind::InternalDrag { item_ids, started } => {
                    shell.controller.interaction = DesktopInteraction::Idle;
                    if started {
                        complete_internal_drop(shell, &monitor_key, point, &item_ids, cx);
                    } else {
                        finish_icon_click(shell, press_ctrl, cx);
                    }
                }
                ReleaseKind::MoveFence(fence_id) => {
                    finish_fence_move(shell, fence_id, cx);
                }
                ReleaseKind::ResizeFence(fence_id) => {
                    finish_fence_resize(shell, fence_id, cx);
                }
                ReleaseKind::Idle => {}
            }
        });
        self.hover_control = None;
        cx.notify();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        let point = logical_point(event.position);
        let delta = event.delta.pixel_delta(px(24.0)).y.as_f32();
        let monitor_key = self.monitor_key.clone();
        let changed = self.shell.update(cx, |shell, cx| {
            if shell.pending_delete_fence.is_some()
                || shell.appearance_draft.is_some()
                || shell.context_menu.is_some()
            {
                return false;
            }
            let metrics = monitor_metrics(shell, &monitor_key);
            let mut fences: Vec<&Fence> = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .filter(|fence| fence.monitor_key == monitor_key && !fence.collapsed)
                .collect();
            fences.sort_by_key(|fence| fence.z_order);
            for fence in fences.into_iter().rev() {
                let rect = fence_visual_rect(fence.origin, fence.size, false, metrics);
                let content_top = fence.origin.y + TITLE_BAR_HEIGHT;
                if point.x >= rect.x
                    && point.x <= rect.right()
                    && point.y >= content_top
                    && point.y <= rect.bottom()
                {
                    let max_scroll = shell.max_scroll_for(fence);
                    if max_scroll <= 0.0 {
                        return false;
                    }
                    let current = shell.scroll_offsets.get(&fence.id).copied().unwrap_or(0.0);
                    let next = (current - delta).clamp(0.0, max_scroll);
                    if (next - current).abs() <= f32::EPSILON {
                        return false;
                    }
                    shell.scroll_offsets.insert(fence.id, next);
                    cx.notify();
                    return true;
                }
            }
            false
        });
        if changed {
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let editing = self.shell.read(cx).rename_draft.is_some();

        if editing {
            let changed = self.shell.update(cx, |shell, cx| {
                let draft = shell.rename_draft.as_mut()?;
                match key.as_str() {
                    "enter" => {
                        shell.commit_rename(cx);
                        Some((true, true))
                    }
                    "escape" => {
                        shell.cancel_rename(cx);
                        Some((false, true))
                    }
                    "backspace" => {
                        let (changed, _, _) = draft.backspace();
                        Some((changed, false))
                    }
                    "delete" => {
                        let (changed, _, _) = draft.delete_forward();
                        Some((changed, false))
                    }
                    "left" => {
                        if modifiers.control {
                            draft.move_home(modifiers.shift);
                        } else {
                            draft.move_left(modifiers.shift);
                        }
                        Some((true, false))
                    }
                    "right" => {
                        if modifiers.control {
                            draft.move_end(modifiers.shift);
                        } else {
                            draft.move_right(modifiers.shift);
                        }
                        Some((true, false))
                    }
                    "home" => {
                        draft.move_home(modifiers.shift);
                        Some((true, false))
                    }
                    "end" => {
                        draft.move_end(modifiers.shift);
                        Some((true, false))
                    }
                    "a" if modifiers.control => {
                        draft.select_all();
                        Some((true, false))
                    }
                    _ => Some((false, false)),
                }
            });
            if let Some((true, commit)) = changed {
                if !commit {
                    window.notify_text_input_changed(&self.focus_handle);
                    window.notify_text_selection_changed(&self.focus_handle);
                }
                cx.notify();
            }
            return;
        }

        let monitor_key = self.monitor_key.clone();
        self.shell.update(cx, |shell, cx| {
            if key == "escape" {
                if shell.pending_delete_fence.is_some() {
                    shell.cancel_delete_fence(cx);
                } else if shell.appearance_draft.is_some() {
                    shell.cancel_appearance(cx);
                } else if shell.context_menu.is_some() {
                    shell.context_menu = None;
                    cx.notify();
                } else if matches!(
                    shell.controller.interaction,
                    DesktopInteraction::Dragging(_)
                ) {
                    shell.controller.interaction = DesktopInteraction::Idle;
                    shell.pending_click_select = None;
                    shell.notify_change(cx);
                } else if !matches!(shell.controller.interaction, DesktopInteraction::Idle) {
                    shell.controller.cancel();
                    shell.notify_change(cx);
                } else {
                    shell.controller.selection.clear();
                    shell.sync_selection();
                    shell.notify_change(cx);
                }
                return;
            }

            if shell.pending_delete_fence.is_some() {
                if key == "enter" {
                    shell.confirm_delete_fence(cx);
                }
                return;
            }
            if shell.appearance_draft.is_some() {
                if key == "enter" {
                    shell.commit_appearance(cx);
                }
                return;
            }
            // Hidden icons must not be selectable or actionable via shortcuts.
            if shell.context_menu.is_some() || shell.desktop_content_hidden {
                return;
            }

            if key == "enter" {
                let ids = shell.controller.selection.ids();
                if !ids.is_empty() {
                    shell.dispatch_shell(DomainCommand::OpenItems { ids }, cx);
                    shell.after_change(cx);
                }
                return;
            }
            if key == "f2" {
                if shell.controller.selection.len() == 1
                    && let Some(item_id) = shell.controller.selection.ids().into_iter().next()
                {
                    shell.open_item_rename(&item_id);
                    cx.notify();
                }
                return;
            }
            if key == "delete" {
                let ids = shell.controller.selection.ids();
                if !ids.is_empty() {
                    shell.dispatch_shell(DomainCommand::DeleteItems { ids }, cx);
                    shell.after_change(cx);
                }
                return;
            }
            if key == "a" && modifiers.control {
                let all_items: Vec<ItemId> = shell.bridge.state.items.keys().cloned().collect();
                shell
                    .controller
                    .select_all(&shell.bridge.state.layout, &all_items);
                shell.sync_selection();
                shell.notify_change(cx);
                return;
            }
            if matches!(key.as_str(), "left" | "right" | "up" | "down" | "space") {
                navigate_keyboard_selection(shell, &monitor_key, &key, cx);
            }
        });
        cx.notify();
    }

    fn on_external_drop(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = paths.paths().to_vec();
        if paths.is_empty() {
            return;
        }
        let monitor_key = self.monitor_key.clone();
        self.shell.update(cx, |shell, cx| {
            let position = shell
                .external_drag_position
                .take()
                .unwrap_or(shell.controller.last_pointer);
            shell.external_drag_monitor = None;
            shell.hovered_fence = None;
            shell.hovered_item = None;
            let target = shell.drop_target_at(&monitor_key, position, &[]);
            shell.import_external_drop(paths, target, cx);
        });
        self.hover_control = None;
        window.set_window_cursor_style(CursorStyle::Arrow);
        cx.notify();
    }

    fn on_file_drop_exit(
        &mut self,
        _event: &FileDropEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let monitor_key = self.monitor_key.clone();
        self.shell.update(cx, |shell, cx| {
            if shell.external_drag_monitor.as_deref() == Some(monitor_key.as_str()) {
                shell.external_drag_position = None;
                shell.external_drag_monitor = None;
                shell.hovered_fence = None;
                cx.notify();
            }
        });
        self.hover_control = None;
        window.set_window_cursor_style(CursorStyle::Arrow);
        cx.notify();
    }

    fn set_rename_caret_from_point(&mut self, point: LogicalPoint, cx: &mut Context<Self>) {
        let metrics = {
            let shell = self.shell.read(cx);
            monitor_metrics(shell, &self.monitor_key)
        };
        self.shell.update(cx, |shell, _cx| {
            let Some(rect) = shell
                .rename_draft
                .as_ref()
                .and_then(|draft| rename_editor_rect(shell, draft, metrics, &self.monitor_key))
            else {
                return;
            };
            let Some(draft) = shell.rename_draft.as_mut() else {
                return;
            };
            let index = utf16_index_for_x(&draft.text, rect.width, point.x - rect.x);
            draft.set_caret(index);
        });
    }
}

impl gpui::EntityInputHandler for OverlayView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let shell = self.shell.read(cx);
        let draft = shell.rename_draft.as_ref()?;
        let start = normalize_utf16_index(&draft.text, range.start);
        let end = normalize_utf16_index(&draft.text, range.end).max(start);
        *adjusted_range = Some(start..end);
        let byte_start = utf16_to_byte_index(&draft.text, start);
        let byte_end = utf16_to_byte_index(&draft.text, end);
        Some(draft.text[byte_start..byte_end].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let shell = self.shell.read(cx);
        let draft = shell.rename_draft.as_ref()?;
        let range = draft.selected_range();
        Some(UTF16Selection {
            reversed: draft.head < draft.anchor,
            range,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.shell
            .read(cx)
            .rename_draft
            .as_ref()
            .and_then(|draft| draft.marked_range.clone())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.shell.update(cx, |shell, _cx| {
            let Some(draft) = shell.rename_draft.as_mut() else {
                return false;
            };
            draft.marked_range.take().is_some()
        });
        if changed {
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.shell.update(cx, |shell, cx| {
            let Some(draft) = shell.rename_draft.as_mut() else {
                return false;
            };
            let (changed, _, _) = draft.replace(range, replacement, None, false);
            if changed {
                cx.notify();
            }
            changed
        });
        if changed {
            window.notify_text_input_changed(&self.focus_handle);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.shell.update(cx, |shell, cx| {
            let Some(draft) = shell.rename_draft.as_mut() else {
                return false;
            };
            let (changed, _, _) = draft.replace(range, new_text, new_selected_range, true);
            if changed {
                cx.notify();
            }
            changed
        });
        if changed {
            window.notify_text_input_changed(&self.focus_handle);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let shell = self.shell.read(cx);
        let draft = shell.rename_draft.as_ref()?;
        let metrics = monitor_metrics(shell, &self.monitor_key);
        let rect = rename_editor_rect(shell, draft, metrics, &self.monitor_key)?;
        let len = utf16_len(&draft.text).max(1);
        let ratio = range_utf16.start.min(len) as f32 / len as f32;
        let x = (rect.x + rect.width * ratio).clamp(rect.x, rect.right());
        Some(Bounds::new(
            point(px(x), px(rect.y)),
            size(px(2.0), px(rect.height)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let shell = self.shell.read(cx);
        let draft = shell.rename_draft.as_ref()?;
        let metrics = monitor_metrics(shell, &self.monitor_key);
        let rect = rename_editor_rect(shell, draft, metrics, &self.monitor_key)?;
        let local_x = point.x.as_f32() - rect.x;
        Some(utf16_index_for_x(&draft.text, rect.width, local_x))
    }

    fn text_length_utf16(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        self.shell
            .read(cx)
            .rename_draft
            .as_ref()
            .map(|draft| utf16_len(&draft.text))
    }

    fn accepts_text_input(&self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.shell.read(cx).rename_draft.is_some()
    }

    fn text_input_editable_range(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let shell = self.shell.read(cx);
        let draft = shell.rename_draft.as_ref()?;
        Some(0..utf16_len(&draft.text))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.shell.update(cx, |shell, _cx| {
            let Some(draft) = shell.rename_draft.as_mut() else {
                return false;
            };
            let before = draft.selected_range();
            draft.set_selection(range_utf16.start, range_utf16.end);
            draft.selected_range() != before
        });
        if changed {
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }
}

fn logical_point(position: gpui::Point<Pixels>) -> LogicalPoint {
    LogicalPoint::new(position.x.as_f32(), position.y.as_f32())
}

fn rgba(bytes: [u8; 4]) -> Rgba {
    Rgba {
        r: f32::from(bytes[0]) / 255.0,
        g: f32::from(bytes[1]) / 255.0,
        b: f32::from(bytes[2]) / 255.0,
        a: f32::from(bytes[3]) / 255.0,
    }
}

fn island_available(shell: &AppShell) -> bool {
    shell.bridge.state.layout.settings.dynamic_island_enabled
        && shell.rename_draft.is_none()
        && shell.appearance_draft.is_none()
        && shell.pending_delete_fence.is_none()
        && shell.context_menu.is_none()
        && shell.external_drag_position.is_none()
        && !shell.drag_out_pending
        && matches!(shell.controller.interaction, DesktopInteraction::Idle)
}

fn monitor_work_area(shell: &AppShell, monitor_key: &str) -> LogicalRect {
    shell.monitor(monitor_key).map_or_else(
        || LogicalRect::from_size(1920.0, 1080.0),
        MonitorSnapshot::logical_work_area,
    )
}

fn monitor_metrics(shell: &AppShell, monitor_key: &str) -> ThemeMetrics {
    shell
        .monitor(monitor_key)
        .map_or_else(ThemeMetrics::default, |monitor| shell.metrics_for(monitor))
}

fn fence_monitor(shell: &AppShell, fence_id: FenceId) -> Option<String> {
    shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .find(|fence| fence.id == fence_id)
        .map(|fence| fence.monitor_key.clone())
}

fn fence_is_locked(shell: &AppShell, fence_id: FenceId) -> bool {
    shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .find(|fence| fence.id == fence_id)
        .is_some_and(|fence| fence.locked)
}

fn fence_item_layouts(shell: &AppShell, fence: &Fence) -> Vec<(ItemId, LogicalRect)> {
    if fence_is_visually_collapsed(shell, fence) {
        return Vec::new();
    }
    let scroll = shell.scroll_for(fence);
    let content_top = fence.origin.y + TITLE_BAR_HEIGHT;
    let content_bottom = fence.origin.y + fence.size.height;
    let mut rects = Vec::new();
    for (index, item) in shell
        .bridge
        .state
        .items_in_fence(fence.id)
        .into_iter()
        .enumerate()
    {
        let local =
            icon_grid_position_with_alignment(index, fence.size.width, fence.icon_alignment);
        let rect = LogicalRect::new(
            fence.origin.x + local.x,
            content_top + local.y - scroll,
            ICON_CELL_WIDTH,
            ICON_CELL_HEIGHT,
        );
        if rect.bottom() > content_top && rect.y < content_bottom {
            rects.push((item.id.clone(), rect));
        }
    }
    rects
}

fn fence_is_visually_collapsed(shell: &AppShell, fence: &Fence) -> bool {
    fence.collapsed && shell.hovered_fence != Some(fence.id)
}

fn hit_test_canvas(
    shell: &AppShell,
    monitor_key: &str,
    point: LogicalPoint,
    icons: &TitleIcons,
) -> CanvasHit {
    if shell.desktop_content_hidden {
        return CanvasHit::DesktopBlank;
    }
    let metrics = monitor_metrics(shell, monitor_key);
    let mut fences: Vec<&Fence> = shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
        .collect();
    fences.sort_by_key(|fence| fence.z_order);

    for fence in fences.into_iter().rev() {
        let visually_collapsed = fence_is_visually_collapsed(shell, fence);
        let rect = fence_visual_rect(fence.origin, fence.size, visually_collapsed, metrics);
        if !rect.contains_point(point) {
            continue;
        }
        if icons
            .get(&fence.id)
            .is_some_and(|icon| icon.contains_point(point))
        {
            return CanvasHit::Settings {
                fence_id: fence.id,
                kind: MenuKind::FenceIcons,
            };
        }
        if gear_rect(rect).contains_point(point) {
            return CanvasHit::Settings {
                fence_id: fence.id,
                kind: MenuKind::FenceTitle,
            };
        }
        if collapse_button_rect(rect).contains_point(point) {
            return CanvasHit::FenceCollapse { fence_id: fence.id };
        }
        if let Some(edge) = resize_edge_at(rect, visually_collapsed, point, metrics) {
            return CanvasHit::FenceResize {
                fence_id: fence.id,
                edge,
            };
        }
        if fence_is_visually_collapsed(shell, fence) || point.y <= fence.origin.y + TITLE_BAR_HEIGHT
        {
            return CanvasHit::FenceTitle { fence_id: fence.id };
        }
        let content_rect = LogicalRect::new(
            fence.origin.x,
            fence.origin.y + TITLE_BAR_HEIGHT,
            fence.size.width,
            (fence.size.height - TITLE_BAR_HEIGHT).max(0.0),
        );
        for (item_id, item_rect) in fence_item_layouts(shell, fence) {
            if content_rect.contains_point(point) && item_rect.contains_point(point) {
                return CanvasHit::Icon {
                    item_id,
                    fence_id: Some(fence.id),
                };
            }
        }
        return CanvasHit::FenceContent { fence_id: fence.id };
    }

    // The last painted overlapping free icon is the visible target.
    for (item_id, rect) in shell.free_item_layouts(monitor_key).into_iter().rev() {
        if rect.contains_point(point) {
            return CanvasHit::Icon {
                item_id,
                fence_id: None,
            };
        }
    }

    CanvasHit::DesktopBlank
}

fn bring_fence_to_front(shell: &mut AppShell, fence_id: FenceId) {
    let Some(fence) = shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .find(|fence| fence.id == fence_id)
    else {
        return;
    };
    let top_z = shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .filter(|other| other.monitor_key == fence.monitor_key)
        .map(|other| other.z_order)
        .max();
    if top_z == Some(fence.z_order) {
        return;
    }
    let _ = shell
        .bridge
        .dispatch(DomainCommand::BringFenceToFront { id: fence_id });
}

// GPUI supplies system timing and spatial tolerance, but counts clicks
// across different targets. Consume each matching pair only once.
fn pair_press(previous: Option<CanvasHit>, hit: &CanvasHit, count: usize) -> bool {
    count >= 2
        && previous.as_ref() == Some(hit)
        && matches!(
            hit,
            CanvasHit::Icon { .. } | CanvasHit::FenceTitle { .. } | CanvasHit::DesktopBlank
        )
}

fn handle_canvas_left_down(
    shell: &mut AppShell,
    monitor_key: &str,
    point: LogicalPoint,
    hit: CanvasHit,
    double: bool,
    ctrl: bool,
    cx: &mut Context<AppShell>,
) {
    shell.pending_click_select = None;
    shell.locked_move_attempt = None;

    match hit {
        CanvasHit::Settings { fence_id, kind } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Fence(fence_id);
            shell.sync_selection();
            shell.context_menu = Some(ContextMenuState {
                monitor_key: monitor_key.to_owned(),
                position: LogicalPoint::new(point.x, point.y + 20.0),
                kind,
                fence_id: Some(fence_id),
            });
            cx.notify();
        }
        CanvasHit::FenceResize { fence_id, edge } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Fence(fence_id);
            let Some(fence) = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .cloned()
            else {
                return;
            };
            if fence.locked {
                shell.locked_move_attempt = Some((fence_id, point, true));
                shell.bridge.push_toast(Toast::new(
                    ToastKind::Warning,
                    text(TextKey::LockedFenceHint),
                ));
                shell.sync_selection();
                shell.notify_change(cx);
                return;
            }
            shell
                .controller
                .begin_fence_resize(fence_id, edge, point, fence.origin, fence.size);
            shell.sync_selection();
            shell.notify_change(cx);
        }
        CanvasHit::FenceCollapse { fence_id } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Fence(fence_id);
            let collapsed = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .map(|fence| !fence.collapsed);
            if let Some(collapsed) = collapsed {
                let _ = shell.bridge.dispatch(DomainCommand::SetFenceCollapsed {
                    id: fence_id,
                    collapsed,
                });
            }
            shell.after_change(cx);
        }
        CanvasHit::FenceTitle { fence_id } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Fence(fence_id);
            let Some(fence) = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .cloned()
            else {
                return;
            };
            if double {
                let _ = shell.bridge.dispatch(DomainCommand::SetFenceCollapsed {
                    id: fence_id,
                    collapsed: !fence.collapsed,
                });
                shell.after_change(cx);
                return;
            }
            if fence.locked {
                shell.locked_move_attempt = Some((fence_id, point, false));
                shell.bridge.push_toast(Toast::new(
                    ToastKind::Warning,
                    text(TextKey::LockedFenceHint),
                ));
                shell.sync_selection();
                shell.notify_change(cx);
                return;
            }
            shell.controller.begin_fence_move(
                fence_id,
                point,
                LogicalPoint::new(point.x - fence.origin.x, point.y - fence.origin.y),
            );
            shell.sync_selection();
            shell.notify_change(cx);
        }
        CanvasHit::FenceContent { fence_id } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.click_fence_blank(fence_id);
            shell
                .controller
                .begin_blank_drag(monitor_key, point, false, Some(fence_id));
            shell.sync_selection();
            shell.notify_change(cx);
        }
        CanvasHit::Icon { item_id, fence_id } => {
            if let Some(fence_id) = fence_id {
                bring_fence_to_front(shell, fence_id);
            }
            shell.controller.focus = fence_id.map_or(FocusTarget::Desktop, FocusTarget::Fence);
            shell.keyboard_item = Some(item_id.clone());
            if double {
                shell.controller.selection.select_only(item_id.clone());
                shell.controller.interaction = DesktopInteraction::Idle;
                shell.sync_selection();
                shell.dispatch_shell(DomainCommand::OpenItems { ids: vec![item_id] }, cx);
                shell.after_change(cx);
                return;
            }
            if ctrl {
                if shell.controller.selection.contains(&item_id) {
                    shell.pending_click_select = Some(item_id.clone());
                } else {
                    shell.controller.click_icon(&item_id, true, fence_id);
                }
            } else if shell.controller.selection.contains(&item_id) {
                if shell.controller.selection.len() > 1 {
                    shell.pending_click_select = Some(item_id.clone());
                }
            } else {
                shell.controller.click_icon(&item_id, false, fence_id);
            }
            let selected = shell.controller.selection.ids();
            shell.controller.begin_icon_drag(selected, point, fence_id);
            shell.sync_selection();
            shell.notify_change(cx);
        }
        CanvasHit::DesktopBlank => {
            if double {
                // The island supplies its own feedback. Only background double
                // clicks need a toast explaining the recovery gesture.
                let message = if shell.desktop_content_hidden {
                    "已显示桌面图标"
                } else {
                    "已隐藏桌面图标，双击空白桌面恢复"
                };
                shell
                    .bridge
                    .push_toast(Toast::new(ToastKind::Info, message));
                shell.toggle_desktop_content_hidden(cx);
                return;
            }
            if shell.desktop_content_hidden {
                return;
            }
            shell.controller.focus = FocusTarget::Desktop;
            shell.controller.selection.clear();
            shell
                .controller
                .begin_blank_drag(monitor_key, point, ctrl, None);
            shell.sync_selection();
            shell.notify_change(cx);
        }
    }
}

fn open_context_menu_at(
    shell: &mut AppShell,
    monitor_key: &str,
    point: LogicalPoint,
    hit: CanvasHit,
    raw: raw_window_handle::RawWindowHandle,
    extended: bool,
    cx: &mut Context<AppShell>,
) {
    use icon_nest_platform::ShellMenuResult;
    shell.pending_click_select = None;
    shell.locked_move_attempt = None;
    shell.context_menu = None;
    let (ids, allow_remove) = match hit {
        CanvasHit::Icon { item_id, fence_id } => {
            if let Some(fence_id) = fence_id {
                bring_fence_to_front(shell, fence_id);
            }
            shell.controller.focus = fence_id.map_or(FocusTarget::Desktop, FocusTarget::Fence);
            if !shell.controller.selection.contains(&item_id) {
                shell.controller.selection.select_only(item_id.clone());
            }
            shell.keyboard_item = Some(item_id);
            let ids = shell.controller.selection.ids();
            let remove = fence_id.is_some() && !shell.source_items_locked(&ids);
            (ids, remove)
        }
        CanvasHit::DesktopBlank => {
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Desktop;
            (Vec::new(), false)
        }
        CanvasHit::Settings { fence_id, .. }
        | CanvasHit::FenceTitle { fence_id }
        | CanvasHit::FenceCollapse { fence_id }
        | CanvasHit::FenceResize { fence_id, .. }
        | CanvasHit::FenceContent { fence_id } => {
            bring_fence_to_front(shell, fence_id);
            shell.controller.selection.clear();
            shell.controller.focus = FocusTarget::Fence(fence_id);
            shell.sync_selection();
            shell.context_menu = Some(ContextMenuState {
                monitor_key: monitor_key.to_owned(),
                position: point,
                kind: if let CanvasHit::Settings { kind, .. } = hit {
                    kind
                } else {
                    MenuKind::FenceTitle
                },
                fence_id: Some(fence_id),
            });
            cx.notify();
            return;
        }
    };
    shell.sync_selection();
    cx.notify();
    let monitor_key = monitor_key.to_owned();
    // Like OLE drag-out, popup tracking pumps window messages. Release the
    // entity borrow and stay on the window thread for the whole COM call.
    cx.spawn(async move |shell, cx| {
        let result = icon_nest_platform::show_shell_menu(raw, &ids, allow_remove, extended);
        let _ = shell.update(cx, |shell, cx| {
            if shell.exit_requested {
                return;
            }
            match result {
                Ok(ShellMenuResult::DesktopSettings) => {
                    shell.context_menu = Some(ContextMenuState {
                        monitor_key,
                        position: point,
                        kind: MenuKind::DesktopBlank,
                        fence_id: None,
                    });
                }
                Ok(ShellMenuResult::Rename | ShellMenuResult::RemoveFromFence)
                    if ids == shell.controller.selection.ids() =>
                {
                    let action = if matches!(result, Ok(ShellMenuResult::Rename)) {
                        MenuAction::RenameSelected
                    } else {
                        MenuAction::RemoveSelectedFromFence
                    };
                    shell.run_menu_action(action, cx);
                }
                Ok(ShellMenuResult::Invoked) => shell.refresh_items(cx),
                Err(error) => shell.bridge.report_platform_error(&error),
                _ => {}
            }
            cx.notify();
        });
    })
    .detach();
}

fn finish_create_or_select(
    shell: &mut AppShell,
    monitor_key: &str,
    point: LogicalPoint,
    cx: &mut Context<AppShell>,
) {
    let work_area = monitor_work_area(shell, monitor_key);
    let active_selection = match &shell.controller.interaction {
        DesktopInteraction::Selecting(selection) if selection.is_active() => Some(*selection),
        _ => None,
    };
    let before = shell.fence_ids();
    let layout = shell.bridge.state.layout.clone();
    let command = shell.controller.finish_pointer(work_area, Some(&layout));

    if let Some(command) = command {
        let _ = shell.bridge.dispatch(command);
        if let Some(fence_id) = shell.new_fence_since(&before) {
            shell.open_new_fence_rename(fence_id);
        }
        shell.after_change(cx);
        return;
    }

    if let Some(selection) = active_selection {
        let rect = selection.rect(shell.controller.metrics);
        let items = match selection.scope {
            BoxSelectionScope::DesktopFreeItems => shell.free_item_layouts(monitor_key),
            BoxSelectionScope::Fence(fence_id) => shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == fence_id)
                .map_or_else(Vec::new, |fence| fence_item_layouts(shell, fence)),
        };
        shell
            .controller
            .select_in_rect(rect, selection.scope, &shell.bridge.state.layout, items);
        shell.controller.last_pointer = point;
    }
    shell.sync_selection();
    shell.notify_change(cx);
}

fn finish_icon_click(shell: &mut AppShell, press_ctrl: bool, cx: &mut Context<AppShell>) {
    if let Some(item_id) = shell.pending_click_select.take() {
        if press_ctrl {
            shell.controller.selection.toggle(item_id);
        } else {
            shell.controller.selection.select_only(item_id);
        }
    }
    shell.sync_selection();
    shell.notify_change(cx);
}

fn complete_internal_drop(
    shell: &mut AppShell,
    monitor_key: &str,
    point: LogicalPoint,
    item_ids: &[ItemId],
    cx: &mut Context<AppShell>,
) {
    if item_ids.is_empty() {
        shell.notify_change(cx);
        return;
    }
    if shell.source_items_locked(item_ids) {
        shell.bridge.push_toast(Toast::new(
            ToastKind::Warning,
            text(TextKey::LockedFenceHint),
        ));
        shell.after_change(cx);
        return;
    }

    let target = shell.drop_target_at(monitor_key, point, item_ids);
    match target {
        DropTarget::Fence {
            fence_id,
            insert_index,
            locked,
        } => {
            if locked {
                shell.bridge.push_toast(Toast::new(
                    ToastKind::Warning,
                    text(TextKey::LockedFenceHint),
                ));
            } else {
                let _ = shell.bridge.dispatch(DomainCommand::AssignItems {
                    ids: item_ids.to_vec(),
                    fence_id,
                    order: Some(insert_index as u32),
                });
            }
        }
        DropTarget::Free {
            monitor_key: target_monitor,
            position: anchor,
        } => {
            for (index, item_id) in item_ids.iter().enumerate() {
                let target_position = shell.free_drop_position(&target_monitor, anchor, index);
                let inside_fence = shell
                    .bridge
                    .state
                    .layout
                    .assignments
                    .iter()
                    .find(|assignment| assignment.item_id == *item_id)
                    .and_then(|assignment| assignment.fence_id)
                    .is_some();
                if inside_fence {
                    let _ = shell.bridge.dispatch(DomainCommand::RemoveItemFromFence {
                        item_id: item_id.clone(),
                        monitor_key: Some(target_monitor.clone()),
                        position: Some(target_position),
                    });
                } else if shell.bridge.state.items.contains_key(item_id) {
                    let _ = shell.bridge.dispatch(DomainCommand::MoveFreeItem {
                        item_id: item_id.clone(),
                        monitor_key: target_monitor.clone(),
                        position: Some(target_position),
                    });
                }
            }
        }
    }
    shell.after_change(cx);
}

fn finish_fence_move(shell: &mut AppShell, fence_id: FenceId, cx: &mut Context<AppShell>) {
    let monitor_key = fence_monitor(shell, fence_id).unwrap_or_default();
    let work_area = monitor_work_area(shell, &monitor_key);
    let layout = shell.bridge.state.layout.clone();
    let command = shell.controller.finish_fence_move(&layout, work_area);
    if let Some(command) = command {
        let changed = match &command {
            DomainCommand::MoveFence { id, origin } => layout
                .fences
                .iter()
                .find(|fence| fence.id == *id)
                .is_some_and(|fence| fence.origin != *origin),
            _ => true,
        };
        if changed {
            let _ = shell.bridge.dispatch(command);
            shell.after_change(cx);
            return;
        }
    }
    shell.notify_change(cx);
}

fn finish_fence_resize(shell: &mut AppShell, fence_id: FenceId, cx: &mut Context<AppShell>) {
    let monitor_key = fence_monitor(shell, fence_id).unwrap_or_default();
    let work_area = monitor_work_area(shell, &monitor_key);
    let layout = shell.bridge.state.layout.clone();
    let command = shell.controller.finish_fence_resize(&layout, work_area);
    if let Some(command) = command {
        let changed = match &command {
            DomainCommand::ResizeFence { id, origin, size } => layout
                .fences
                .iter()
                .find(|fence| fence.id == *id)
                .is_some_and(|fence| {
                    fence.size != *size || origin.is_some_and(|o| o != fence.origin)
                }),
            _ => true,
        };
        if changed {
            // A collapsed fence temporarily expands on hover. Commit the
            // expansion only for an actual height change, never a side drag.
            if let DomainCommand::ResizeFence { id, size, .. } = &command
                && layout
                    .fences
                    .iter()
                    .any(|f| f.id == *id && f.collapsed && f.size.height != size.height)
            {
                let _ = shell.bridge.dispatch(DomainCommand::SetFenceCollapsed {
                    id: *id,
                    collapsed: false,
                });
            }
            let _ = shell.bridge.dispatch(command);
            shell.after_change(cx);
            return;
        }
    }
    shell.notify_change(cx);
}

fn navigate_keyboard_selection(
    shell: &mut AppShell,
    monitor_key: &str,
    key: &str,
    cx: &mut Context<AppShell>,
) {
    let mut items: Vec<(ItemId, LogicalRect, Option<FenceId>)> = shell
        .free_item_layouts(monitor_key)
        .into_iter()
        .map(|(item_id, rect)| (item_id, rect, None))
        .collect();
    for fence in shell
        .bridge
        .state
        .layout
        .fences
        .iter()
        .filter(|fence| fence.monitor_key == monitor_key)
    {
        for (item_id, rect) in fence_item_layouts(shell, fence) {
            items.push((item_id, rect, Some(fence.id)));
        }
    }
    if items.is_empty() {
        return;
    }

    let current_id = shell
        .keyboard_item
        .clone()
        .filter(|id| items.iter().any(|(item_id, _, _)| item_id == id))
        .or_else(|| {
            shell
                .controller
                .selection
                .ids()
                .into_iter()
                .find(|id| items.iter().any(|(item_id, _, _)| item_id == id))
        })
        .unwrap_or_else(|| items[0].0.clone());

    if key == "space" {
        let selected_fence = items
            .iter()
            .find(|(item_id, _, _)| item_id == &current_id)
            .and_then(|(_, _, fence_id)| *fence_id);
        shell.keyboard_item = Some(current_id.clone());
        shell.controller.selection.toggle(current_id);
        shell.controller.focus = selected_fence.map_or(FocusTarget::Desktop, FocusTarget::Fence);
        shell.sync_selection();
        shell.notify_change(cx);
        return;
    }

    let Some((_, current_rect, _)) = items
        .iter()
        .find(|(item_id, _, _)| item_id == &current_id)
        .cloned()
    else {
        return;
    };
    let current_center = (
        current_rect.x + current_rect.width / 2.0,
        current_rect.y + current_rect.height / 2.0,
    );
    let mut best: Option<(ItemId, LogicalRect, Option<FenceId>, f32)> = None;
    for (item_id, rect, fence_id) in &items {
        if item_id == &current_id {
            continue;
        }
        let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let dx = center.0 - current_center.0;
        let dy = center.1 - current_center.1;
        let (primary, secondary) = match key {
            "left" if dx < -2.0 => (-dx, dy.abs()),
            "right" if dx > 2.0 => (dx, dy.abs()),
            "up" if dy < -2.0 => (-dy, dx.abs()),
            "down" if dy > 2.0 => (dy, dx.abs()),
            _ => continue,
        };
        let score = primary + secondary * 1.5;
        if best
            .as_ref()
            .is_none_or(|(_, _, _, best_score)| score < *best_score)
        {
            best = Some((item_id.clone(), *rect, *fence_id, score));
        }
    }
    if let Some((item_id, _, fence_id, _)) = best {
        shell.keyboard_item = Some(item_id.clone());
        shell.controller.selection.select_only(item_id);
        shell.controller.focus = fence_id.map_or(FocusTarget::Desktop, FocusTarget::Fence);
        shell.sync_selection();
        shell.notify_change(cx);
    }
}

fn preview_fence_geometry(
    shell: &AppShell,
    fence: &Fence,
    metrics: ThemeMetrics,
) -> (LogicalPoint, LogicalSize) {
    let work_area = monitor_work_area(shell, &fence.monitor_key);
    match &shell.controller.interaction {
        DesktopInteraction::MovingFence {
            fence_id,
            grab_offset,
        } if *fence_id == fence.id => {
            let pointer = shell.controller.last_pointer;
            let origin = LogicalPoint::new(pointer.x - grab_offset.x, pointer.y - grab_offset.y);
            let mut neighbors: Vec<LogicalRect> = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .filter(|other| other.monitor_key == fence.monitor_key && other.id != fence.id)
                .map(|other| fence_visual_rect(other.origin, other.size, other.collapsed, metrics))
                .collect();
            neighbors.sort_by_key(|rect| (rect.y as i64, rect.x as i64));
            let snapped = snap_origin(
                origin,
                fence.size,
                &neighbors,
                work_area,
                metrics.edge_snap_threshold,
            );
            (clamp_origin(snapped, fence.size, work_area), fence.size)
        }
        DesktopInteraction::ResizingFence {
            fence_id,
            edge,
            start_pointer,
            original_origin,
            original_size,
        } if *fence_id == fence.id => shell.controller.resize_geometry(
            *edge,
            *start_pointer,
            *original_origin,
            *original_size,
            work_area,
        ),
        _ => (fence.origin, fence.size),
    }
}

fn drop_state_for_fence(
    shell: &AppShell,
    monitor_key: &str,
    fence_id: FenceId,
) -> Option<(bool, Option<usize>)> {
    if let DesktopInteraction::Dragging(drag) = &shell.controller.interaction
        && drag.started
    {
        let target = shell.drop_target_at(monitor_key, drag.current, &drag.item_ids);
        if let DropTarget::Fence {
            fence_id: target_id,
            insert_index,
            locked,
        } = target
            && target_id == fence_id
        {
            let valid = !locked && !shell.source_items_locked(&drag.item_ids);
            return Some((valid, Some(insert_index)));
        }
    }
    if shell.external_drag_monitor.as_deref() == Some(monitor_key)
        && let Some(position) = shell.external_drag_position
    {
        let target = shell.drop_target_at(monitor_key, position, &[]);
        if let DropTarget::Fence {
            fence_id: target_id,
            locked,
            ..
        } = target
            && target_id == fence_id
        {
            return Some((!locked, None));
        }
    }
    None
}

fn drop_insert_line(
    fence: &Fence,
    insert_index: usize,
    item_count: usize,
    scroll: f32,
) -> LogicalRect {
    let columns = icon_columns(fence.size.width);
    let index = insert_index.min(item_count);
    let (column, row) = if item_count == 0 {
        (0, 0)
    } else if index >= item_count {
        (item_count % columns, item_count / columns)
    } else {
        (index % columns, index / columns)
    };
    let local = icon_grid_position_with_alignment(column, fence.size.width, fence.icon_alignment);
    let x = fence.origin.x + local.x;
    let y =
        fence.origin.y + TITLE_BAR_HEIGHT + FENCE_PADDING + row as f32 * ICON_CELL_HEIGHT - scroll;
    LogicalRect::new(x, y, 4.0, ICON_CELL_HEIGHT - 8.0)
}

fn resize_edge_at(
    rect: LogicalRect,
    collapsed: bool,
    point: LogicalPoint,
    metrics: ThemeMetrics,
) -> Option<ResizeEdge> {
    let handle = metrics.resize_handle_size.max(1.0);
    let left = point.x <= rect.x + handle;
    let right = point.x >= rect.right() - handle;
    let top = !collapsed && point.y <= rect.y + handle;
    let bottom = !collapsed && point.y >= rect.bottom() - handle;
    match (top, bottom, left, right) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (true, _, _, true) => Some(ResizeEdge::TopRight),
        (_, true, true, _) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, false, false) => Some(ResizeEdge::Top),
        (_, true, false, false) => Some(ResizeEdge::Bottom),
        (false, false, true, false) => Some(ResizeEdge::Left),
        (false, false, false, true) => Some(ResizeEdge::Right),
        _ => None,
    }
}

fn resize_cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpRightDownLeft,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpLeftDownRight,
    }
}

fn collapse_button_rect(fence_rect: LogicalRect) -> LogicalRect {
    LogicalRect::new(fence_rect.right() - 34.0, fence_rect.y + 6.0, 24.0, 24.0)
}

fn gear_rect(rect: LogicalRect) -> LogicalRect {
    LogicalRect::new(rect.right() - 60.0, rect.y + 6.0, 24.0, 24.0)
}

fn icon_image_for_item<'a>(
    shell: &'a AppShell,
    item: &DesktopItem,
) -> Option<&'a Arc<gpui::RenderImage>> {
    let key = shell.desired_icon_key(&item.id)?;
    shell.icon_cache.get(&key)
}

fn render_icon_cell_in_parent(
    shell: &AppShell,
    item: &DesktopItem,
    x: f32,
    y: f32,
    text_color: [u8; 4],
    mut backing: Color,
) -> AnyElement {
    let palette = ThemePalette::default();
    let selected = shell.controller.selection.contains(&item.id);
    let hovered = shell.hovered_item.as_deref() == Some(item.id.as_str());
    if selected || hovered {
        backing[3] = backing[3].max(155);
    }
    let dragging = matches!(
        &shell.controller.interaction,
        DesktopInteraction::Dragging(drag)
            if drag.started && drag.item_ids.contains(&item.id)
    );
    let mut cell = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(ICON_CELL_WIDTH))
        .h(px(ICON_CELL_HEIGHT))
        .rounded(px(5.0));
    if selected {
        cell = cell
            .bg(rgba(palette.selection_fill))
            .border_1()
            .border_color(rgba(palette.selection_border));
    } else if hovered {
        cell = cell.bg(rgba([30, 41, 59, 150]));
    }
    if dragging {
        cell = cell.opacity(0.45);
    }

    let icon = if let Some(image) = icon_image_for_item(shell, item) {
        img(image.clone())
            .w(px(ICON_IMAGE_SIZE))
            .h(px(ICON_IMAGE_SIZE))
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else {
        let initial = item
            .effective_display_name()
            .chars()
            .next()
            .unwrap_or('•')
            .to_string();
        div()
            .w(px(ICON_IMAGE_SIZE))
            .h(px(ICON_IMAGE_SIZE))
            .rounded(px(6.0))
            .bg(rgba([71, 85, 105, 255]))
            .border_1()
            .border_color(rgba([148, 163, 184, 210]))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(20.0))
            .text_color(rgba([226, 232, 240, 255]))
            .child(initial)
            .into_any_element()
    };
    let icon_box = div()
        .absolute()
        .left(px((ICON_CELL_WIDTH - ICON_IMAGE_SIZE) / 2.0))
        .top(px(4.0))
        .w(px(ICON_IMAGE_SIZE))
        .h(px(ICON_IMAGE_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .child(icon);

    if let Some(draft) = &shell.rename_draft
        && matches!(&draft.target, RenameTarget::Item(id) if id == &item.id)
    {
        let editor = div()
            .absolute()
            .left(px(2.0))
            .top(px(54.0))
            .child(render_rename_editor(draft, ICON_CELL_WIDTH - 4.0));
        return cell.child(icon_box).child(editor).into_any_element();
    }
    let label = item.effective_display_name();
    let lines = crate::icon_view::truncated_label_lines(&label);
    let mut label_box = div()
        .absolute()
        .left(px(0.0))
        .top(px(54.0))
        .w(px(ICON_CELL_WIDTH))
        .h(px(38.0))
        .rounded(px(4.0))
        .flex()
        .flex_col()
        .items_center();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        label_box = label_box.child(
            div()
                .max_w(px(ICON_CELL_WIDTH))
                .px(px(3.0))
                .rounded(px(4.0))
                .bg(rgba(backing))
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_center()
                .text_color(rgba(text_color))
                .truncate()
                .child(line),
        );
    }
    cell.child(icon_box).child(label_box).into_any_element()
}

fn render_rename_editor(draft: &RenameDraft, width: f32) -> AnyElement {
    let text_color = ThemePalette::default().text_primary;
    let palette = ThemePalette::default();
    let selected = draft.selected_range();
    let byte_start = utf16_to_byte_index(&draft.text, selected.start);
    let byte_end = utf16_to_byte_index(&draft.text, selected.end);
    let before = draft.text[..byte_start].to_owned();
    let middle = draft.text[byte_start..byte_end].to_owned();
    let after = draft.text[byte_end..].to_owned();
    let placeholder = draft.text.is_empty();

    let mut editor = div()
        .w(px(width))
        .h(px(26.0))
        .px(px(6.0))
        .rounded(px(4.0))
        .bg(Rgba {
            r: 0.02,
            g: 0.04,
            b: 0.08,
            a: 0.96,
        })
        .border_1()
        .border_color(rgba(palette.accent))
        .flex()
        .flex_row()
        .items_center()
        .text_size(px(13.0))
        .text_color(rgba(text_color))
        .overflow_hidden();

    if placeholder {
        editor = editor.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(div().w(px(1.0)).h(px(17.0)).bg(rgba(text_color)))
                .child(
                    div()
                        .ml(px(2.0))
                        .text_color(rgba([148, 163, 184, 180]))
                        .child(draft.placeholder.clone()),
                ),
        );
    } else {
        if !before.is_empty() {
            editor = editor.child(div().whitespace_nowrap().child(before));
        }
        if !middle.is_empty() {
            editor = editor.child(
                div()
                    .bg(rgba(palette.selection_fill))
                    .text_color(rgba(palette.text_primary))
                    .whitespace_nowrap()
                    .child(middle),
            );
        }
        if selected.is_empty() {
            editor = editor.child(div().w(px(1.0)).h(px(17.0)).bg(rgba(text_color)));
        }
        if !after.is_empty() {
            editor = editor.child(div().whitespace_nowrap().child(after));
        }
    }
    editor.into_any_element()
}

fn rename_editor_rect(
    shell: &AppShell,
    draft: &RenameDraft,
    metrics: ThemeMetrics,
    monitor_key: &str,
) -> Option<LogicalRect> {
    match &draft.target {
        RenameTarget::Fence(fence_id) | RenameTarget::FenceIcon(fence_id) => {
            let fence = shell
                .bridge
                .state
                .layout
                .fences
                .iter()
                .find(|fence| fence.id == *fence_id && fence.monitor_key == monitor_key)?;
            let rect = fence_visual_rect(fence.origin, fence.size, fence.collapsed, metrics);
            let width = (rect.width - 128.0).clamp(72.0, 280.0);
            Some(LogicalRect::new(
                rect.x + (rect.width - width) / 2.0,
                rect.y + 5.0,
                width,
                26.0,
            ))
        }
        RenameTarget::Item(item_id) => {
            if shell.item_monitor_key(item_id, shell.primary_monitor_key().as_deref())
                != monitor_key
            {
                return None;
            }
            let rect = if let Some(fence) = shell
                .bridge
                .state
                .layout
                .assignments
                .iter()
                .find(|assignment| assignment.item_id == *item_id)
                .and_then(|assignment| assignment.fence_id)
                .and_then(|fence_id| {
                    shell
                        .bridge
                        .state
                        .layout
                        .fences
                        .iter()
                        .find(|fence| fence.id == fence_id)
                }) {
                fence_item_layouts(shell, fence)
                    .into_iter()
                    .find(|(id, _)| id == item_id)
                    .map(|(_, rect)| rect)?
            } else {
                shell
                    .free_item_layouts(monitor_key)
                    .into_iter()
                    .find(|(id, _)| id == item_id)
                    .map(|(_, rect)| rect)?
            };
            Some(LogicalRect::new(
                rect.x + 2.0,
                rect.y + 54.0,
                ICON_CELL_WIDTH - 4.0,
                26.0,
            ))
        }
    }
}

fn item_tooltip_geometry(
    shell: &AppShell,
    monitor_key: &str,
    item_id: &str,
) -> Option<(String, LogicalRect)> {
    let item = shell.bridge.state.items.get(item_id)?;
    let assignment = shell
        .bridge
        .state
        .layout
        .assignments
        .iter()
        .find(|assignment| assignment.item_id == item_id);
    let rect = if let Some(fence_id) = assignment.and_then(|assignment| assignment.fence_id) {
        let fence = shell
            .bridge
            .state
            .layout
            .fences
            .iter()
            .find(|fence| fence.id == fence_id && fence.monitor_key == monitor_key)?;
        fence_item_layouts(shell, fence)
            .into_iter()
            .find(|(id, _)| id == item_id)
            .map(|(_, rect)| rect)?
    } else {
        shell
            .free_item_layouts(monitor_key)
            .into_iter()
            .find(|(id, _)| id == item_id)
            .map(|(_, rect)| rect)?
    };
    Some((item.effective_display_name(), rect))
}

fn render_tooltip(label: &str, item_rect: LogicalRect, work_area: LogicalRect) -> AnyElement {
    let width = ((label.chars().count() as f32) * 8.0 + 24.0).clamp(96.0, 360.0);
    let x = item_rect.x.clamp(
        work_area.x + 8.0,
        (work_area.right() - width - 8.0).max(work_area.x + 8.0),
    );
    let below = item_rect.bottom() + 6.0;
    let y = if below + 28.0 <= work_area.bottom() - 8.0 {
        below
    } else {
        (item_rect.y - 34.0).max(work_area.y + 8.0)
    };
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .h(px(28.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .bg(Rgba {
            r: 0.02,
            g: 0.03,
            b: 0.06,
            a: 0.96,
        })
        .border_1()
        .border_color(rgba([100, 116, 139, 210]))
        .text_size(px(12.0))
        .text_color(rgba([241, 245, 249, 255]))
        .truncate()
        .child(label.to_owned())
        .into_any_element()
}

fn render_floating_hint(position: LogicalPoint, label: &str, work_area: LogicalRect) -> AnyElement {
    let width = ((label.chars().count() as f32) * 12.0 + 24.0).clamp(100.0, 280.0);
    let x = (position.x + 16.0).clamp(
        work_area.x + 8.0,
        (work_area.right() - width - 8.0).max(work_area.x + 8.0),
    );
    let y = (position.y + 20.0).clamp(
        work_area.y + 8.0,
        (work_area.bottom() - 34.0).max(work_area.y + 8.0),
    );
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width))
        .h(px(28.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .bg(Rgba {
            r: 0.02,
            g: 0.04,
            b: 0.08,
            a: 0.92,
        })
        .border_1()
        .border_color(rgba([96, 165, 250, 220]))
        .text_size(px(12.0))
        .text_color(rgba([219, 234, 254, 255]))
        .truncate()
        .child(label.to_owned())
        .into_any_element()
}

fn menu_rows(items: &[MenuItem]) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    for item in items {
        rows.push(MenuRow {
            label: item.label.clone(),
            action: item.action.clone(),
            enabled: item.enabled,
            disabled_reason: item.disabled_reason.clone(),
            indentation: 0.0,
        });
        for child in &item.children {
            rows.push(MenuRow {
                label: child.label.clone(),
                action: child.action.clone(),
                enabled: child.enabled,
                disabled_reason: child.disabled_reason.clone(),
                indentation: 18.0,
            });
        }
    }
    rows
}

fn menu_rect(position: LogicalPoint, row_count: usize, work_area: LogicalRect) -> LogicalRect {
    let height = MENU_PADDING * 2.0 + row_count as f32 * MENU_ROW_HEIGHT;
    let x = position.x.clamp(
        work_area.x + 4.0,
        (work_area.right() - MENU_WIDTH - 4.0).max(work_area.x + 4.0),
    );
    let y = position.y.clamp(
        work_area.y + 4.0,
        (work_area.bottom() - height - 4.0).max(work_area.y + 4.0),
    );
    LogicalRect::new(x, y, MENU_WIDTH, height)
}

fn menu_row_at(menu: LogicalRect, row_count: usize, point: LogicalPoint) -> Option<usize> {
    if !menu.contains_point(point) {
        return None;
    }
    let local_y = point.y - (menu.y + MENU_PADDING);
    if local_y < 0.0 {
        return None;
    }
    let index = (local_y / MENU_ROW_HEIGHT).floor() as usize;
    (index < row_count).then_some(index)
}

fn gradient(angle: f32, colors: [Color; 2]) -> gpui::Background {
    gpui::linear_gradient(
        angle,
        gpui::linear_color_stop(rgba(colors[0]), 0.0),
        gpui::linear_color_stop(rgba(colors[1]), 1.0),
    )
}

fn floating_panel(rect: LogicalRect, contrast: bool) -> gpui::Div {
    let panel = div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
        .rounded(px(15.0))
        .border_1()
        .overflow_hidden();
    if contrast {
        panel.bg(rgba([0, 0, 0, 255])).border_color(rgba([255; 4]))
    } else {
        panel
            .bg(gradient(155.0, [[46, 59, 78, 238], [11, 17, 30, 231]]))
            .border_color(rgba([230, 245, 255, 125]))
            .shadow_lg()
    }
}

fn render_context_menu(
    items: &[MenuItem],
    position: LogicalPoint,
    work_area: LogicalRect,
    hover_control: Option<HoverControl>,
    contrast: bool,
) -> AnyElement {
    let rows = menu_rows(items);
    let rect = menu_rect(position, rows.len(), work_area);
    let palette = ThemePalette::default();
    let mut menu = floating_panel(rect, contrast);

    for (index, row) in rows.iter().enumerate() {
        let hovered = hover_control == Some(HoverControl::MenuRow(index));
        let mut label = row.label.clone();
        if !row.enabled
            && let Some(reason) = row.disabled_reason.as_ref()
        {
            label = format!("{label} · {reason}");
        }
        let mut row_div = div()
            .absolute()
            .left(px(0.0))
            .top(px(MENU_PADDING + index as f32 * MENU_ROW_HEIGHT))
            .w(px(rect.width))
            .h(px(MENU_ROW_HEIGHT))
            .pl(px(12.0 + row.indentation))
            .pr(px(10.0))
            .flex()
            .items_center()
            .text_size(px(13.0))
            .truncate()
            .child(label)
            .text_color(rgba(if row.enabled {
                palette.text_primary
            } else {
                [148, 163, 184, 150]
            }));
        if hovered && row.enabled {
            row_div = row_div.bg(rgba([59, 130, 246, 110]));
        }
        menu = menu.child(row_div);
    }
    menu.into_any_element()
}

fn appearance_panel_rect(
    fence: &Fence,
    work_area: LogicalRect,
    metrics: ThemeMetrics,
) -> LogicalRect {
    let fence_rect = fence_visual_rect(fence.origin, fence.size, fence.collapsed, metrics);
    let x = (fence_rect.right() - APPEARANCE_PANEL_WIDTH).clamp(
        work_area.x + 8.0,
        (work_area.right() - APPEARANCE_PANEL_WIDTH - 8.0).max(work_area.x + 8.0),
    );
    let y = (fence_rect.y + TITLE_BAR_HEIGHT + 4.0).clamp(
        work_area.y + 8.0,
        (work_area.bottom() - APPEARANCE_PANEL_HEIGHT - 8.0).max(work_area.y + 8.0),
    );
    LogicalRect::new(x, y, APPEARANCE_PANEL_WIDTH, APPEARANCE_PANEL_HEIGHT)
}

fn appearance_control_rect(panel: LogicalRect, control: AppearanceControl) -> LogicalRect {
    match control {
        AppearanceControl::Swatch(index) => LogicalRect::new(
            panel.x + 16.0 + index as f32 * 36.0,
            panel.y + 62.0,
            28.0,
            28.0,
        ),
        AppearanceControl::RgbMinus(channel) => LogicalRect::new(
            panel.x + 64.0,
            panel.y + 100.0 + f32::from(channel) * 28.0 + 2.0,
            26.0,
            24.0,
        ),
        AppearanceControl::RgbPlus(channel) => LogicalRect::new(
            panel.x + 176.0,
            panel.y + 100.0 + f32::from(channel) * 28.0 + 2.0,
            26.0,
            24.0,
        ),
        AppearanceControl::Opacity(index) => LogicalRect::new(
            panel.x + 16.0 + index as f32 * 72.0,
            panel.y + 208.0,
            64.0,
            26.0,
        ),
        AppearanceControl::Radius(index) => LogicalRect::new(
            panel.x + 16.0 + index as f32 * 58.0,
            panel.y + 260.0,
            50.0,
            26.0,
        ),
        AppearanceControl::Cancel => LogicalRect::new(panel.x + 112.0, panel.y + 296.0, 88.0, 28.0),
        AppearanceControl::Confirm => {
            LogicalRect::new(panel.x + 212.0, panel.y + 296.0, 92.0, 28.0)
        }
    }
}

fn appearance_control_at(panel: LogicalRect, point: LogicalPoint) -> Option<AppearanceControl> {
    let mut controls = Vec::new();
    for index in 0..COLOR_SWATCHES.len() {
        controls.push(AppearanceControl::Swatch(index));
    }
    for channel in 0..3 {
        controls.push(AppearanceControl::RgbMinus(channel));
        controls.push(AppearanceControl::RgbPlus(channel));
    }
    for index in 0..OPACITY_PRESETS.len() {
        controls.push(AppearanceControl::Opacity(index));
    }
    for index in 0..RADIUS_PRESETS.len() {
        controls.push(AppearanceControl::Radius(index));
    }
    controls.push(AppearanceControl::Cancel);
    controls.push(AppearanceControl::Confirm);
    controls
        .into_iter()
        .find(|control| appearance_control_rect(panel, *control).contains_point(point))
}

fn render_appearance_panel(
    fence_name: &str,
    draft: &AppearanceDraft,
    panel: LogicalRect,
    hover_control: Option<HoverControl>,
    contrast: bool,
) -> AnyElement {
    let palette = ThemePalette::default();
    let appearance = &draft.appearance;
    let mut root = floating_panel(panel, contrast);

    root = root.child(
        div()
            .absolute()
            .left(px(16.0))
            .top(px(10.0))
            .w(px(panel.width - 32.0))
            .h(px(24.0))
            .text_size(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgba(palette.text_primary))
            .truncate()
            .child(format!("外观 · {fence_name}")),
    );

    // Child positions are relative to the panel; hit tests use window coordinates.
    let panel = LogicalRect::from_size(panel.width, panel.height);
    root = root.child(panel_label(panel, 42.0, 16.0, "背景颜色"));
    for (index, rgb) in COLOR_SWATCHES.iter().enumerate() {
        let rect = appearance_control_rect(panel, AppearanceControl::Swatch(index));
        let selected = appearance.background_rgb == *rgb;
        let hovered =
            hover_control == Some(HoverControl::Appearance(AppearanceControl::Swatch(index)));
        let mut swatch = div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.width))
            .h(px(rect.height))
            .rounded(px(6.0))
            .bg(Rgba {
                r: f32::from(rgb[0]) / 255.0,
                g: f32::from(rgb[1]) / 255.0,
                b: f32::from(rgb[2]) / 255.0,
                a: 1.0,
            })
            .border_color(rgba(if selected || hovered {
                palette.selection_border
            } else {
                [148, 163, 184, 110]
            }));
        swatch = if selected || hovered {
            swatch.border_2()
        } else {
            swatch.border_1()
        };
        root = root.child(swatch);
    }

    for channel in 0..3u8 {
        let y = 100.0 + f32::from(channel) * 28.0;
        root = root.child(panel_label(
            panel,
            y + 3.0,
            16.0,
            ["R", "G", "B"][channel as usize],
        ));
        root = root.child(render_panel_button(
            panel,
            appearance_control_rect(panel, AppearanceControl::RgbMinus(channel)),
            "−",
            false,
            hover_control
                == Some(HoverControl::Appearance(AppearanceControl::RgbMinus(
                    channel,
                ))),
        ));
        root = root.child(
            div()
                .absolute()
                .left(px(panel.x + 98.0))
                .top(px(panel.y + y + 2.0))
                .w(px(66.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(rgba([15, 23, 42, 220]))
                .text_size(px(12.0))
                .text_color(rgba(palette.text_primary))
                .child(appearance.background_rgb[channel as usize].to_string()),
        );
        root = root.child(render_panel_button(
            panel,
            appearance_control_rect(panel, AppearanceControl::RgbPlus(channel)),
            "+",
            false,
            hover_control
                == Some(HoverControl::Appearance(AppearanceControl::RgbPlus(
                    channel,
                ))),
        ));
    }

    root = root.child(panel_label(panel, 188.0, 16.0, "透明度"));
    for (index, opacity) in OPACITY_PRESETS.iter().enumerate() {
        let selected = (appearance.opacity - *opacity).abs() < 0.005;
        let hovered =
            hover_control == Some(HoverControl::Appearance(AppearanceControl::Opacity(index)));
        root = root.child(render_panel_button(
            panel,
            appearance_control_rect(panel, AppearanceControl::Opacity(index)),
            &format!("{}%", (opacity * 100.0).round() as i32),
            selected,
            hovered,
        ));
    }

    root = root.child(panel_label(panel, 240.0, 16.0, "圆角"));
    for (index, radius) in RADIUS_PRESETS.iter().enumerate() {
        let selected = (appearance.corner_radius - *radius).abs() < 0.005;
        let hovered =
            hover_control == Some(HoverControl::Appearance(AppearanceControl::Radius(index)));
        root = root.child(render_panel_button(
            panel,
            appearance_control_rect(panel, AppearanceControl::Radius(index)),
            &format!("{radius:.0}"),
            selected,
            hovered,
        ));
    }

    root = root.child(render_panel_button(
        panel,
        appearance_control_rect(panel, AppearanceControl::Cancel),
        text(TextKey::Cancel),
        false,
        hover_control == Some(HoverControl::Appearance(AppearanceControl::Cancel)),
    ));
    root = root.child(render_panel_button(
        panel,
        appearance_control_rect(panel, AppearanceControl::Confirm),
        text(TextKey::Confirm),
        true,
        hover_control == Some(HoverControl::Appearance(AppearanceControl::Confirm)),
    ));
    root.into_any_element()
}

fn panel_label(panel: LogicalRect, y: f32, _left: f32, label: &str) -> AnyElement {
    div()
        .absolute()
        .left(px(panel.x + 16.0))
        .top(px(panel.y + y))
        .h(px(16.0))
        .text_size(px(11.0))
        .text_color(rgba([148, 163, 184, 230]))
        .child(label.to_owned())
        .into_any_element()
}

fn render_panel_button(
    _panel: LogicalRect,
    rect: LogicalRect,
    label: &str,
    selected: bool,
    hovered: bool,
) -> AnyElement {
    let palette = ThemePalette::default();
    let mut button = div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(rgba(if selected {
            palette.text_inverse
        } else {
            palette.text_primary
        }))
        .border_1()
        .border_color(rgba(if selected {
            palette.accent
        } else if hovered {
            palette.selection_border
        } else {
            [71, 85, 105, 210]
        }))
        .child(label.to_owned());
    if selected {
        button = button.bg(rgba(palette.accent));
    } else if hovered {
        button = button.bg(rgba(palette.surface_hover));
    } else {
        button = button.bg(rgba([30, 41, 59, 200]));
    }
    button.into_any_element()
}

fn centered_rect(work_area: LogicalRect, width: f32, height: f32) -> LogicalRect {
    LogicalRect::new(
        work_area.x + (work_area.width - width).max(0.0) / 2.0,
        work_area.y + (work_area.height - height).max(0.0) / 2.0,
        width.min(work_area.width),
        height.min(work_area.height),
    )
}

fn confirm_dialog_rect(work_area: LogicalRect) -> LogicalRect {
    centered_rect(work_area, CONFIRM_WIDTH, CONFIRM_HEIGHT)
}

fn confirm_button_rect(dialog: LogicalRect, button: ConfirmButton) -> LogicalRect {
    match button {
        ConfirmButton::Cancel => LogicalRect::new(dialog.x + 48.0, dialog.y + 108.0, 140.0, 34.0),
        ConfirmButton::Confirm => LogicalRect::new(dialog.x + 212.0, dialog.y + 108.0, 140.0, 34.0),
    }
}

fn render_delete_confirmation(
    fence_name: &str,
    work_area: LogicalRect,
    hover_control: Option<HoverControl>,
) -> AnyElement {
    let palette = ThemePalette::default();
    let dialog = confirm_dialog_rect(work_area);
    let cancel = confirm_button_rect(dialog, ConfirmButton::Cancel);
    let confirm = confirm_button_rect(dialog, ConfirmButton::Confirm);
    let backdrop = div()
        .absolute()
        .left(px(work_area.x))
        .top(px(work_area.y))
        .w(px(work_area.width))
        .h(px(work_area.height))
        .bg(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.36,
        });
    let mut card = div()
        .absolute()
        .left(px(dialog.x))
        .top(px(dialog.y))
        .w(px(dialog.width))
        .h(px(dialog.height))
        .rounded(px(10.0))
        .bg(Rgba {
            r: 0.06,
            g: 0.08,
            b: 0.13,
            a: 0.99,
        })
        .border_1()
        .border_color(rgba([100, 116, 139, 220]))
        .child(
            div()
                .absolute()
                .left(px(22.0))
                .top(px(18.0))
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(palette.text_primary))
                .child(text(TextKey::DeleteFence)),
        )
        .child(
            div()
                .absolute()
                .left(px(22.0))
                .top(px(50.0))
                .w(px(dialog.width - 44.0))
                .text_size(px(13.0))
                .line_height(px(20.0))
                .text_color(rgba(palette.text_secondary))
                .child(format!(
                    "确定删除分区「{fence_name}」吗？{}\n图标本身不会被删除。",
                    text(TextKey::FenceHasItemsOnDelete)
                )),
        );

    let cancel_hovered = hover_control == Some(HoverControl::Confirm(ConfirmButton::Cancel));
    let confirm_hovered = hover_control == Some(HoverControl::Confirm(ConfirmButton::Confirm));
    let mut cancel_button = div()
        .absolute()
        .left(px(cancel.x - dialog.x))
        .top(px(cancel.y - dialog.y))
        .w(px(cancel.width))
        .h(px(cancel.height))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgba([71, 85, 105, 230]))
        .text_size(px(13.0))
        .text_color(rgba(palette.text_primary))
        .child(text(TextKey::Cancel));
    if cancel_hovered {
        cancel_button = cancel_button.bg(rgba(palette.surface_hover));
    } else {
        cancel_button = cancel_button.bg(rgba([30, 41, 59, 220]));
    }
    let mut confirm_button = div()
        .absolute()
        .left(px(confirm.x - dialog.x))
        .top(px(confirm.y - dialog.y))
        .w(px(confirm.width))
        .h(px(confirm.height))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(rgba([239, 68, 68, 255]))
        .text_size(px(13.0))
        .text_color(rgba([254, 242, 242, 255]))
        .child(text(TextKey::Confirm));
    confirm_button = confirm_button.bg(rgba(if confirm_hovered {
        [220, 38, 38, 255]
    } else {
        [185, 28, 28, 240]
    }));

    card = card.child(cancel_button).child(confirm_button);
    div()
        .absolute()
        .left(px(work_area.x))
        .top(px(work_area.y))
        .w(px(work_area.width))
        .h(px(work_area.height))
        .child(backdrop)
        .child(card)
        .into_any_element()
}

fn toast_rect(work_area: LogicalRect, index: usize) -> LogicalRect {
    LogicalRect::new(
        work_area.right() - TOAST_WIDTH - 16.0,
        work_area.y + 16.0 + index as f32 * (TOAST_HEIGHT + TOAST_GAP),
        TOAST_WIDTH,
        TOAST_HEIGHT,
    )
}

fn render_toast(
    toast: &Toast,
    index: usize,
    rect: LogicalRect,
    hover_control: Option<HoverControl>,
) -> AnyElement {
    let palette = ThemePalette::default();
    let color = match toast.kind {
        ToastKind::Info => palette.toast_info,
        ToastKind::Success => [21, 128, 61, 235],
        ToastKind::Warning => palette.toast_warning,
        ToastKind::Error => palette.toast_error,
    };
    let hovered = hover_control == Some(HoverControl::Toast(index));
    let mut toast_div = div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
        .px(px(14.0))
        .pr(px(30.0))
        .flex()
        .items_center()
        .rounded(px(8.0))
        .bg(rgba(color))
        .border_1()
        .border_color(rgba(if hovered {
            [255, 255, 255, 210]
        } else {
            [255, 255, 255, 70]
        }))
        .text_size(px(13.0))
        .text_color(rgba([248, 250, 252, 255]))
        .child(
            div()
                .w(px(rect.width - 44.0))
                .truncate()
                .child(toast.message.clone()),
        );
    if hovered {
        toast_div = toast_div.opacity(0.94);
    }
    toast_div
        .child(
            div()
                .absolute()
                .right(px(8.0))
                .top(px(14.0))
                .w(px(24.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(16.0))
                .text_color(rgba([248, 250, 252, 230]))
                .child("×"),
        )
        .into_any_element()
}

fn utf16_index_for_x(text: &str, width: f32, local_x: f32) -> usize {
    if width <= 0.0 || local_x <= 0.0 {
        return 0;
    }
    let mut units = 0usize;
    let mut cursor = 0.0;
    for character in text.chars() {
        let char_width = if character.is_ascii() { 8.0 } else { 14.0 };
        if cursor + char_width * 0.5 >= local_x {
            return units;
        }
        cursor += char_width;
        units += character.len_utf16();
        if cursor >= width {
            break;
        }
    }
    utf16_len(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn island_yields_to_desktop_interactions_but_can_restore_hidden_content() {
        use icon_nest_domain::{AppState, Layout, LayoutStore};
        use icon_nest_platform::MockDesktopHost;

        let mut shell = AppShell::new(
            crate::UiBridge::new(
                AppState::new(Layout::default()),
                Arc::new(MockDesktopHost::new()),
            ),
            LayoutStore::new("unused.json"),
            Default::default(),
        );
        assert!(!island_available(&shell));
        shell
            .bridge
            .handle_menu_action(MenuAction::ToggleDynamicIsland(true))
            .unwrap();
        assert!(island_available(&shell));
        shell
            .controller
            .begin_blank_drag("primary", LogicalPoint::default(), false, None);
        assert!(!island_available(&shell));
        shell.controller.cancel();
        shell.external_drag_position = Some(LogicalPoint::default());
        assert!(!island_available(&shell));
        shell.external_drag_position = None;
        shell.context_menu = Some(ContextMenuState {
            monitor_key: "primary".into(),
            position: LogicalPoint::default(),
            kind: MenuKind::DesktopBlank,
            fence_id: None,
        });
        assert!(!island_available(&shell));
        shell.context_menu = None;
        shell.desktop_content_hidden = true;
        assert!(island_available(&shell));
    }

    #[test]
    fn first_press_hits_unselected_icons_at_scaled_monitor_coordinates() {
        use icon_nest_domain::{AppState, ItemType, Layout, LayoutStore, PixelRect};
        use icon_nest_platform::{MockDesktopHost, mock_item};
        let monitor = MonitorSnapshot {
            key: "primary".into(),
            device_name: "test".into(),
            bounds: PixelRect::new(0, 0, 1920, 1080),
            work_area: PixelRect::new(0, 0, 1920, 1040),
            scale_factor: 1.5,
            is_primary: true,
        };
        let mut layout = Layout {
            monitors: vec![monitor],
            ..Layout::default()
        };
        let fence = icon_nest_domain::create_fence(
            &mut layout,
            "primary",
            LogicalPoint::new(240.0, 160.0),
            LogicalSize::new(320.0, 240.0),
            None,
        )
        .unwrap();
        let items = [
            mock_item("free", "Free", ItemType::File),
            mock_item("inside", "Inside", ItemType::Shortcut),
        ];
        icon_nest_domain::ensure_free_assignments(&mut layout, &items);
        icon_nest_domain::assign_item(&mut layout, "inside", fence.id, None).unwrap();
        let mut state = AppState::new(layout);
        for item in items {
            state.items.insert(item.id.clone(), item);
        }
        let shell = AppShell::new(
            crate::UiBridge::new(state, Arc::new(MockDesktopHost::new())),
            LayoutStore::new("unused.json"),
            Default::default(),
        );
        let icons = TitleIcons::from([(fence.id, LogicalRect::new(350.0, 166.0, 24.0, 24.0))]);
        let hit = |x, y| hit_test_canvas(&shell, "primary", LogicalPoint::new(x, y), &icons);
        assert!(matches!(hit(260.0, 178.0), CanvasHit::FenceTitle { .. }));
        assert!(shell.controller.selection.is_empty());
        for (x, y, item_id, fence_id) in [
            (48.0, 40.0, "free", None),
            (288.0, 232.0, "inside", Some(fence.id)),
        ] {
            let first = hit(x, y);
            assert_eq!(
                first,
                CanvasHit::Icon {
                    item_id: item_id.into(),
                    fence_id
                }
            );
            assert!(pair_press(Some(first), &hit(x + 1.0, y), 2));
        }
        assert!(matches!(hit(480.0, 320.0), CanvasHit::FenceContent { .. }));
        assert!(matches!(
            hit(360.0, 178.0),
            CanvasHit::Settings {
                kind: MenuKind::FenceIcons,
                ..
            }
        ));
        assert!(matches!(
            hit(510.0, 178.0),
            CanvasHit::Settings {
                kind: MenuKind::FenceTitle,
                ..
            }
        ));
        assert!(matches!(
            hit(400.0, 161.0),
            CanvasHit::FenceResize {
                edge: ResizeEdge::Top,
                ..
            }
        ));
        assert!(matches!(
            hit(400.0, 399.0),
            CanvasHit::FenceResize {
                edge: ResizeEdge::Bottom,
                ..
            }
        ));
        assert_eq!(hit(800.0, 440.0), CanvasHit::DesktopBlank);
    }

    #[test]
    fn pair_only_identical_targets_and_never_controls() {
        let id = FenceId::new_v4();
        for fence_id in [None, Some(id)] {
            let icon = CanvasHit::Icon {
                item_id: "app".into(),
                fence_id,
            };
            assert!(!pair_press(None, &icon, 1));
            assert!(pair_press(Some(icon.clone()), &icon, 2));
            assert!(!pair_press(Some(icon.clone()), &CanvasHit::DesktopBlank, 2));
            assert!(!pair_press(Some(CanvasHit::DesktopBlank), &icon, 2));
        }
        for hit in [
            CanvasHit::FenceContent { fence_id: id },
            CanvasHit::FenceCollapse { fence_id: id },
            CanvasHit::Settings {
                fence_id: id,
                kind: MenuKind::FenceIcons,
            },
            CanvasHit::FenceResize {
                fence_id: id,
                edge: ResizeEdge::Top,
            },
        ] {
            assert!(!pair_press(Some(hit.clone()), &hit, 2));
            assert!(!pair_press(Some(hit), &CanvasHit::DesktopBlank, 2));
        }
        assert!(pair_press(
            Some(CanvasHit::DesktopBlank),
            &CanvasHit::DesktopBlank,
            2
        ));
    }

    #[test]
    fn vertical_handles_and_title_controls_fit_minimum_width() {
        let rect = LogicalRect::new(20.0, 20.0, 200.0, 120.0);
        let metrics = ThemeMetrics::default();
        for (y, edge) in [(21.0, ResizeEdge::Top), (139.0, ResizeEdge::Bottom)] {
            let point = LogicalPoint::new(120.0, y);
            assert_eq!(resize_edge_at(rect, false, point, metrics), Some(edge));
            assert_eq!(resize_edge_at(rect, true, point, metrics), None);
        }
        assert!(gear_rect(rect).x > 120.0);
        assert!(gear_rect(rect).right() < collapse_button_rect(rect).x);
    }
}

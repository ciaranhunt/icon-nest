//! UI models, localization, menus, bridge, and the Windows GPUI entry layer.
//!
//! Interaction and layout view models are pure Rust so they can be tested on
//! any host. The GPUI window layer is compiled only for Windows.

pub mod app;
pub mod bridge;
pub mod desktop_view;
pub mod fence_view;
pub mod glass;
#[cfg(target_os = "windows")]
pub mod gpui_shell;
pub mod i18n;
pub mod icon_view;
pub mod island;
pub mod menus;
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod rename;
pub mod theme;

pub use app::{AppLaunchOptions, LaunchOutcome, launch};
pub use bridge::{BridgeError, Toast, ToastKind, UiBridge};
pub use desktop_view::{
    BoxSelection, DesktopInteraction, DesktopInteractionController, DragSession, FocusTarget,
    ResizeEdge, SelectionState,
};
pub use fence_view::{FenceViewModel, FenceVisualState};
pub use icon_view::{IconViewModel, truncated_label_lines};
pub use menus::{MenuAction, MenuContext, MenuItem, MenuKind, build_menu};
pub use theme::{ThemeMetrics, ThemePalette};

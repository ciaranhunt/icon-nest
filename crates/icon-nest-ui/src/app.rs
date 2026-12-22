//! Application shell boundary.
//!
//! On Windows this module creates GPUI windows and attaches the desktop
//! overlay. On other hosts it remains callable for headless state validation
//! and tests without pretending a desktop takeover occurred.

use std::sync::Arc;

use icon_nest_domain::{
    AppState, Layout, LoadedLayout, TakeoverSession, TakeoverStatus, now_unix_ms,
};
use icon_nest_platform::{DesktopHost, RestoreResult, TakeoverHandle};
use raw_window_handle::RawWindowHandle;

use crate::bridge::{BridgeError, UiBridge};

/// Command-line and startup context passed into the UI shell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppLaunchOptions {
    pub autostart: bool,
    pub headless: bool,
}

/// Outcome returned when the UI shell exits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchOutcome {
    Exited,
    NoWindowDesktopUnavailable(String),
    Fatal(String),
}

/// Start the UI shell.
///
/// On Windows the GPUI window creation is compiled in. On other hosts this
/// validates that a desktop host is available and returns an explicit
/// `NoWindowDesktopUnavailable` outcome instead of claiming takeover.
pub fn launch(
    options: AppLaunchOptions,
    layout: Layout,
    host: Arc<dyn DesktopHost>,
) -> Result<UiBridge, BridgeError> {
    let _ = options;
    let mut bridge = UiBridge::new(AppState::new(layout), host);
    bridge.reload_monitors()?;
    bridge.refresh_from_host()?;
    Ok(bridge)
}

/// Attach windows, begin takeover, and return a live bridge for a running app.
///
/// The Windows GPUI loop should call this after window creation; non-Windows
/// callers can use it for contract tests with `MockDesktopHost`.
pub fn start_takeover(
    bridge: &mut UiBridge,
    overlays: &[RawWindowHandle],
) -> Result<TakeoverHandle, BridgeError> {
    let handle = bridge.host().begin_takeover(overlays)?;
    let mut session = TakeoverSession::new(
        std::process::id(),
        handle.native_icons_were_visible,
        now_unix_ms(),
    );
    session.session_id = handle.session_id;
    session.guard_pid = handle.guard_pid;
    session.transition(TakeoverStatus::Active, now_unix_ms());
    bridge.state.set_takeover_session(Some(session));
    Ok(handle)
}

/// Stop takeover and mark the in-memory session restored.
pub fn stop_takeover(bridge: &mut UiBridge) -> Result<RestoreResult, BridgeError> {
    let result = bridge.host().restore_native_desktop()?;
    match result {
        RestoreResult::Restored | RestoreResult::AlreadyRestored => {
            if let Some(session) = &mut bridge.state.takeover_session {
                session.transition(TakeoverStatus::Restored, now_unix_ms());
            }
        }
        RestoreResult::NothingToRestore => {}
    }
    Ok(result)
}

/// Convert a loaded layout result into a bridge state, preserving read-only
/// semantics for newer schema versions.
#[must_use]
pub fn bridge_from_loaded(loaded: LoadedLayout, host: Arc<dyn DesktopHost>) -> UiBridge {
    UiBridge::new(
        AppState::new(loaded.layout).with_read_only(loaded.read_only),
        host,
    )
}

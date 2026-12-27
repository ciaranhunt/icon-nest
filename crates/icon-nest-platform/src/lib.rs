//! Platform boundary between the pure domain/UI layers and Windows Shell/Win32.
//!
//! The trait and mock implementation are cross-platform so domain and UI
//! behavior can be tested on any host. Native Windows integration lives behind
//! `cfg(target_os = "windows")`; other hosts get an explicit unavailable stub.

pub mod diagnostics;
pub mod mock;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::{
    IpcMessage, IpcServer, ShellMenuResult, WallpaperFit, acquire_single_instance,
    activate_overlay, activity, broadcast_restore, broadcast_show, high_contrast_enabled,
    install_session_subclass, running_elevated, set_overlay_visible, show_shell_menu,
    static_wallpaper, wallpaper_revision,
};

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use async_channel::Receiver;
use icon_nest_domain::{DesktopEvent, DesktopItem, ItemId, MonitorSnapshot};
use raw_window_handle::RawWindowHandle;
use thiserror::Error;
use uuid::Uuid;

pub use mock::{MockDesktopHost, mock_item};

/// Errors returned by the platform boundary.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlatformError {
    #[error("desktop is unavailable: {0}")]
    DesktopUnavailable(String),

    #[error("could not write takeover marker: {0}")]
    MarkerWriteFailed(String),

    #[error("could not launch recovery guard: {0}")]
    GuardLaunchFailed(String),

    #[error("desktop item not found: {0}")]
    ItemNotFound(String),

    #[error("operation is not supported: {0}")]
    NotSupported(String),

    #[error("access denied: {0}")]
    AccessDenied(String),

    #[error("operation timed out: {0}")]
    Timeout(String),

    #[error("Shell operation failed (HRESULT 0x{hresult:08X}): {message}")]
    Shell { hresult: i32, message: String },

    #[error("operation cancelled by user")]
    UserCancelled,

    #[error("I/O error: {0}")]
    Io(String),

    #[error("invalid platform input: {0}")]
    InvalidInput(String),
}

impl PlatformError {
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        matches!(self, Self::UserCancelled)
    }

    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::DesktopUnavailable(_) | Self::Timeout(_))
    }
}

impl From<std::io::Error> for PlatformError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl From<icon_nest_domain::DomainError> for PlatformError {
    fn from(value: icon_nest_domain::DomainError) -> Self {
        match value {
            icon_nest_domain::DomainError::UnsupportedSchema(version) => {
                Self::InvalidInput(format!("unsupported schema version {version}"))
            }
            other => Self::Io(other.to_string()),
        }
    }
}

/// Decoded RGBA8 icon bitmap, row-major with top-left origin and straight alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct IconBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub scale: f32,
}

impl IconBitmap {
    #[must_use]
    pub fn placeholder(size_px: u32, scale: f32) -> Self {
        let size = size_px.max(1);
        let pixel_count = usize::try_from(size.saturating_mul(size)).unwrap_or(0);
        let mut rgba = Vec::with_capacity(pixel_count.saturating_mul(4));
        for index in 0..pixel_count {
            let x = index % size as usize;
            let y = index / size as usize;
            let edge = x < 2 || y < 2 || x + 2 >= size as usize || y + 2 >= size as usize;
            if edge {
                rgba.extend_from_slice(&[148, 163, 184, 255]);
            } else {
                rgba.extend_from_slice(&[71, 85, 105, 255]);
            }
        }
        Self {
            width: size,
            height: size,
            rgba,
            scale,
        }
    }

    #[must_use]
    pub fn validate(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.scale.is_finite()
            && self.scale > 0.0
            && self.rgba.len()
                == usize::try_from(self.width.saturating_mul(self.height).saturating_mul(4))
                    .unwrap_or(usize::MAX)
    }
}

/// Handle returned by `begin_takeover`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverHandle {
    pub session_id: Uuid,
    pub native_icons_were_visible: bool,
    pub guard_pid: Option<u32>,
}

/// Result of an explicit native desktop restore request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreResult {
    NothingToRestore,
    Restored,
    AlreadyRestored,
}

/// Drag effect requested or reported by Shell/OLE drag-and-drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragEffect {
    Copy,
    Move,
    CopyOrMove,
}

/// Result returned after a drag-out to Explorer finishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragOutResult {
    pub effect: DragEffect,
    pub target: Option<PathBuf>,
}

/// Menu actions that every tray menu must expose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayMenuAction {
    NewFence,
    ToggleFencesVisible,
    ToggleCollapseAll,
    ToggleLockAll,
    RestoreNativeDesktop,
    Exit,
}

impl TrayMenuAction {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NewFence => "新建分区",
            Self::ToggleFencesVisible => "显示 / 隐藏分区",
            Self::ToggleCollapseAll => "折叠 / 展开全部分区",
            Self::ToggleLockAll => "锁定 / 解锁全部",
            Self::RestoreNativeDesktop => "恢复原生桌面图标",
            Self::Exit => "退出",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub action: TrayMenuAction,
    pub label: String,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

/// Tray menu specification. `default_menu` contains all mandatory entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuSpec {
    pub items: Vec<TrayMenuItem>,
}

impl TrayMenuSpec {
    #[must_use]
    pub fn default_menu() -> Self {
        let actions = [
            TrayMenuAction::NewFence,
            TrayMenuAction::ToggleFencesVisible,
            TrayMenuAction::ToggleCollapseAll,
            TrayMenuAction::ToggleLockAll,
            TrayMenuAction::RestoreNativeDesktop,
            TrayMenuAction::Exit,
        ];
        Self {
            items: actions
                .into_iter()
                .map(|action| TrayMenuItem {
                    action,
                    label: action.label().to_owned(),
                    enabled: true,
                    disabled_reason: None,
                })
                .collect(),
        }
    }

    #[must_use]
    pub fn has_required_items(&self) -> bool {
        [
            TrayMenuAction::NewFence,
            TrayMenuAction::ToggleFencesVisible,
            TrayMenuAction::ToggleCollapseAll,
            TrayMenuAction::ToggleLockAll,
            TrayMenuAction::RestoreNativeDesktop,
            TrayMenuAction::Exit,
        ]
        .into_iter()
        .all(|required| self.items.iter().any(|item| item.action == required))
    }
}

/// Tray event delivered back to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    Action(TrayMenuAction),
}

/// Handle to a running tray integration.
pub struct TrayHandle {
    receiver: Receiver<TrayEvent>,
    shutdown: Option<Box<dyn FnOnce() + Send>>,
}

impl TrayHandle {
    #[must_use]
    pub fn new(receiver: Receiver<TrayEvent>) -> Self {
        Self {
            receiver,
            shutdown: None,
        }
    }

    #[must_use]
    pub fn with_shutdown(
        receiver: Receiver<TrayEvent>,
        shutdown: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            receiver,
            shutdown: Some(Box::new(shutdown)),
        }
    }

    #[must_use]
    pub fn receiver(&self) -> &Receiver<TrayEvent> {
        &self.receiver
    }

    pub fn try_recv(&self) -> Result<TrayEvent, async_channel::TryRecvError> {
        self.receiver.try_recv()
    }

    pub async fn recv(&self) -> Result<TrayEvent, async_channel::RecvError> {
        self.receiver.recv().await
    }

    /// Signal the tray thread to stop.
    pub fn close(mut self) {
        self.receiver.close();
        if let Some(shutdown) = self.shutdown.take() {
            shutdown();
        }
    }
}

impl fmt::Debug for TrayHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TrayHandle")
            .field("closed", &self.receiver.is_closed())
            .finish_non_exhaustive()
    }
}

/// Single-instance acquisition result used by main and mock platform tests.
pub enum SingleInstanceOutcome {
    Primary(SingleInstanceGuard),
    AlreadyRunning,
}

/// Opaque guard that releases the single-instance mutex on drop.
pub struct SingleInstanceGuard {
    released: Arc<dyn Fn() + Send + Sync>,
}

impl SingleInstanceGuard {
    #[must_use]
    pub fn new(release: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            released: Arc::new(release),
        }
    }
}

impl fmt::Debug for SingleInstanceGuard {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SingleInstanceGuard")
            .finish_non_exhaustive()
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        (self.released)();
    }
}

/// The only boundary exposed to the UI and application layers for desktop work.
pub trait DesktopHost: Send + Sync {
    fn monitors(&self) -> Result<Vec<MonitorSnapshot>, PlatformError>;
    fn enumerate_items(&self) -> Result<Vec<DesktopItem>, PlatformError>;
    fn extract_icon(
        &self,
        item_id: &ItemId,
        size_px: u32,
        dpi: u32,
    ) -> Result<IconBitmap, PlatformError>;

    fn open_item(&self, item_id: &ItemId) -> Result<(), PlatformError>;
    fn rename_item(&self, item_id: &ItemId, new_name: &str) -> Result<DesktopItem, PlatformError>;
    fn delete_items(&self, item_ids: &[ItemId]) -> Result<(), PlatformError>;
    fn import_external_paths(&self, paths: &[PathBuf]) -> Result<Vec<ItemId>, PlatformError>;
    fn start_drag_out(
        &self,
        window: RawWindowHandle,
        item_ids: &[ItemId],
        allowed_effect: DragEffect,
    ) -> Result<DragOutResult, PlatformError>;

    fn attach_overlay(
        &self,
        window: RawWindowHandle,
        monitor: &MonitorSnapshot,
    ) -> Result<(), PlatformError>;
    fn detach_overlay(&self, window: RawWindowHandle) -> Result<(), PlatformError>;
    fn begin_takeover(&self, overlays: &[RawWindowHandle])
    -> Result<TakeoverHandle, PlatformError>;
    fn end_takeover(&self) -> Result<(), PlatformError>;
    fn restore_native_desktop(&self) -> Result<RestoreResult, PlatformError>;

    /// Apply the preference from a session already locked by the recovery guard.
    fn restore_session_visibility(&self, visible: bool) -> Result<RestoreResult, PlatformError>;

    fn subscribe(&self) -> Receiver<DesktopEvent>;
    fn set_start_with_windows(&self, enabled: bool) -> Result<(), PlatformError>;
    fn start_tray(&self, menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError>;
}

/// Build the platform host appropriate for the current target.
///
/// The native Windows Shell implementation is added behind this function as
/// the platform spikes complete; on non-Windows hosts the host reports
/// `DesktopUnavailable` instead of pretending desktop takeover succeeded.
#[must_use]
pub fn native_host() -> Arc<dyn DesktopHost> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows::WindowsDesktopHost::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(UnsupportedDesktopHost)
    }
}

/// Cross-platform stub used on hosts that cannot implement Windows Shell.
#[derive(Debug, Default)]
pub struct UnsupportedDesktopHost;

impl DesktopHost for UnsupportedDesktopHost {
    fn monitors(&self) -> Result<Vec<MonitorSnapshot>, PlatformError> {
        Err(PlatformError::DesktopUnavailable(
            "Windows desktop host is only available on Windows".to_owned(),
        ))
    }

    fn enumerate_items(&self) -> Result<Vec<DesktopItem>, PlatformError> {
        Err(PlatformError::DesktopUnavailable(
            "Windows Shell enumeration is only available on Windows".to_owned(),
        ))
    }

    fn extract_icon(
        &self,
        _item_id: &ItemId,
        _size_px: u32,
        _dpi: u32,
    ) -> Result<IconBitmap, PlatformError> {
        Err(PlatformError::NotSupported(
            "icon extraction requires Windows Shell".to_owned(),
        ))
    }

    fn open_item(&self, _item_id: &ItemId) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported(
            "opening desktop items requires Windows Shell".to_owned(),
        ))
    }

    fn rename_item(
        &self,
        _item_id: &ItemId,
        _new_name: &str,
    ) -> Result<DesktopItem, PlatformError> {
        Err(PlatformError::NotSupported(
            "renaming desktop items requires Windows Shell".to_owned(),
        ))
    }

    fn delete_items(&self, _item_ids: &[ItemId]) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported(
            "deleting desktop items requires Windows Shell".to_owned(),
        ))
    }

    fn import_external_paths(&self, _paths: &[PathBuf]) -> Result<Vec<ItemId>, PlatformError> {
        Err(PlatformError::NotSupported(
            "importing dropped files requires Windows Shell".to_owned(),
        ))
    }

    fn start_drag_out(
        &self,
        _window: RawWindowHandle,
        _item_ids: &[ItemId],
        _allowed_effect: DragEffect,
    ) -> Result<DragOutResult, PlatformError> {
        Err(PlatformError::NotSupported(
            "OLE drag-out requires Windows".to_owned(),
        ))
    }

    fn attach_overlay(
        &self,
        _window: RawWindowHandle,
        _monitor: &MonitorSnapshot,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported(
            "desktop overlay requires Windows".to_owned(),
        ))
    }

    fn detach_overlay(&self, _window: RawWindowHandle) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported(
            "desktop overlay requires Windows".to_owned(),
        ))
    }

    fn begin_takeover(
        &self,
        _overlays: &[RawWindowHandle],
    ) -> Result<TakeoverHandle, PlatformError> {
        Err(PlatformError::DesktopUnavailable(
            "desktop takeover requires Windows".to_owned(),
        ))
    }

    fn end_takeover(&self) -> Result<(), PlatformError> {
        Err(PlatformError::DesktopUnavailable(
            "desktop restoration requires Windows".to_owned(),
        ))
    }

    fn restore_native_desktop(&self) -> Result<RestoreResult, PlatformError> {
        Err(PlatformError::DesktopUnavailable(
            "native desktop restoration requires Windows".to_owned(),
        ))
    }

    fn restore_session_visibility(&self, _visible: bool) -> Result<RestoreResult, PlatformError> {
        self.restore_native_desktop()
    }

    fn subscribe(&self) -> Receiver<DesktopEvent> {
        let (_sender, receiver) = async_channel::bounded(1);
        receiver
    }

    fn set_start_with_windows(&self, _enabled: bool) -> Result<(), PlatformError> {
        Err(PlatformError::NotSupported(
            "startup registration requires Windows".to_owned(),
        ))
    }

    fn start_tray(&self, _menu: TrayMenuSpec) -> Result<TrayHandle, PlatformError> {
        Err(PlatformError::NotSupported(
            "tray integration requires Windows".to_owned(),
        ))
    }
}

/// GUI binaries have no implicit console. Reuse the caller's console only
/// for explicit CLI requests, without replacing an inherited stdout pipe.
pub fn prepare_cli_output() {
    #[cfg(windows)]
    {
        use ::windows::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        // SAFETY: Only attaches to an existing console. Never creates one.
        unsafe {
            if GetStdHandle(STD_OUTPUT_HANDLE).is_err() {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    }
}

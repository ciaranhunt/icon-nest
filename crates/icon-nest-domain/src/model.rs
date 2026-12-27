use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::SCHEMA_VERSION;
use crate::error::DomainError;
use crate::geometry::{
    FenceIconAlignment, LogicalPoint, LogicalRect, LogicalSize, MAX_FENCE_SIZE, MIN_FENCE_HEIGHT,
    MIN_FENCE_WIDTH, PixelRect,
};

pub type FenceId = Uuid;
pub type ItemId = String;
pub type MonitorKey = String;

/// Default fence name.
pub const DEFAULT_FENCE_NAME: &str = "未命名分区";
/// Fallback label for an item whose Shell display name is empty.
pub const UNNAMED_ITEM_LABEL: &str = "未命名项目";

/// Maximum characters allowed for a custom fence icon.
pub const MAX_FENCE_ICON_CHARS: usize = 8;

/// Visual appearance of a fence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FenceAppearance {
    pub background_rgb: [u8; 3],
    pub opacity: f32,
    pub corner_radius: f32,
}

impl Default for FenceAppearance {
    fn default() -> Self {
        Self {
            background_rgb: [30, 41, 59],
            opacity: 0.72,
            corner_radius: 12.0,
        }
    }
}

impl FenceAppearance {
    pub fn validate(&self) -> Result<(), DomainError> {
        if !self.opacity.is_finite() || !(0.10..=1.00).contains(&self.opacity) {
            return Err(DomainError::InvalidAppearance(
                "opacity must be finite and within 0.10..=1.00".to_owned(),
            ));
        }
        if !self.corner_radius.is_finite() || !(0.0..=32.0).contains(&self.corner_radius) {
            return Err(DomainError::InvalidAppearance(
                "corner_radius must be finite and within 0.0..=32.0".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Persisted desktop fence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fence {
    pub id: FenceId,
    pub name: String,
    pub monitor_key: MonitorKey,
    pub origin: LogicalPoint,
    pub size: LogicalSize,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub z_order: u32,
    #[serde(default)]
    pub appearance: FenceAppearance,
    /// Optional short glyph/emoji shown in the fence title bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_icon: Option<String>,
    /// Horizontal icon alignment inside the fence content area.
    #[serde(default)]
    pub icon_alignment: FenceIconAlignment,
    /// Monitor to restore to after a temporarily disconnected monitor returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_monitor_key: Option<MonitorKey>,
    /// Last origin on `preferred_monitor_key`, retained while displaced to the primary monitor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_origin: Option<LogicalPoint>,
}

impl Fence {
    #[must_use]
    pub fn new(
        id: FenceId,
        name: impl Into<String>,
        monitor_key: impl Into<String>,
        origin: LogicalPoint,
        size: LogicalSize,
        z_order: u32,
        appearance: FenceAppearance,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            monitor_key: monitor_key.into(),
            origin,
            size,
            collapsed: false,
            locked: false,
            z_order,
            appearance,
            custom_icon: None,
            icon_alignment: FenceIconAlignment::Left,
            preferred_monitor_key: None,
            preferred_origin: None,
        }
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.id.is_nil() {
            return Err(DomainError::InvalidFenceName(
                "fence id must not be nil".to_owned(),
            ));
        }
        validate_fence_name(&self.name)?;
        if self.monitor_key.trim().is_empty() {
            return Err(DomainError::InvalidMonitor(
                "fence monitor_key must not be empty".to_owned(),
            ));
        }
        if !self.origin.is_finite() || !self.size.is_finite() {
            return Err(DomainError::InvalidGeometry(
                "fence origin and size must be finite".to_owned(),
            ));
        }
        if !(MIN_FENCE_WIDTH..=MAX_FENCE_SIZE).contains(&self.size.width)
            || !(MIN_FENCE_HEIGHT..=MAX_FENCE_SIZE).contains(&self.size.height)
        {
            return Err(DomainError::InvalidGeometry(format!(
                "fence size must be within {MIN_FENCE_WIDTH}x{MIN_FENCE_HEIGHT}..={MAX_FENCE_SIZE}x{MAX_FENCE_SIZE}"
            )));
        }
        if self.z_order == 0 {
            return Err(DomainError::InvalidLayout(
                "fence z_order must be greater than zero".to_owned(),
            ));
        }
        if let Some(preferred_monitor_key) = self.preferred_monitor_key.as_deref()
            && preferred_monitor_key.trim().is_empty()
        {
            return Err(DomainError::InvalidMonitor(
                "preferred_monitor_key must not be empty when present".to_owned(),
            ));
        }
        if let Some(preferred_origin) = self.preferred_origin
            && !preferred_origin.is_finite()
        {
            return Err(DomainError::InvalidGeometry(
                "preferred_origin must be finite when present".to_owned(),
            ));
        }
        if let Some(icon) = self.custom_icon.as_deref() {
            validate_custom_icon(icon)?;
        }
        self.appearance.validate()
    }
}

/// Validate a fence name according to the persisted contract.
pub fn validate_fence_name(name: &str) -> Result<(), DomainError> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if !(1..=64).contains(&count) || trimmed.chars().any(char::is_control) {
        return Err(DomainError::InvalidFenceName(
            "name must contain 1..=64 non-control characters after trimming".to_owned(),
        ));
    }
    Ok(())
}

/// Validate an optional custom fence icon.
pub fn validate_custom_icon(icon: &str) -> Result<(), DomainError> {
    let trimmed = icon.trim();
    let count = trimmed.chars().count();
    if !(1..=MAX_FENCE_ICON_CHARS).contains(&count) || trimmed.chars().any(char::is_control) {
        return Err(DomainError::InvalidAppearance(
            "custom icon must contain 1..=8 non-control characters after trimming".to_owned(),
        ));
    }
    Ok(())
}

/// Sanitize a loaded custom icon without failing the whole layout.
#[must_use]
pub fn sanitize_custom_icon(icon: Option<&str>) -> Option<String> {
    let cleaned: String = icon?
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_FENCE_ICON_CHARS)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Sanitize a loaded fence name without failing the whole layout.
#[must_use]
pub fn sanitize_fence_name(name: &str) -> String {
    let cleaned: String = name.trim().chars().filter(|ch| !ch.is_control()).collect();
    if cleaned.is_empty() {
        return DEFAULT_FENCE_NAME.to_owned();
    }
    cleaned.chars().take(64).collect()
}

/// Kind of a desktop item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemType {
    File,
    Folder,
    Shortcut,
    Virtual,
    Unknown,
}

/// Operations supported by a desktop item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ItemCapabilities {
    pub can_open: bool,
    pub can_rename: bool,
    pub can_delete: bool,
    pub can_drag_out: bool,
    pub can_accept_drop: bool,
}

impl ItemCapabilities {
    #[must_use]
    pub const fn filesystem() -> Self {
        Self {
            can_open: true,
            can_rename: true,
            can_delete: true,
            can_drag_out: true,
            can_accept_drop: false,
        }
    }

    #[must_use]
    pub const fn virtual_item() -> Self {
        Self {
            can_open: true,
            can_rename: false,
            can_delete: false,
            can_drag_out: false,
            can_accept_drop: false,
        }
    }
}

/// Runtime desktop item supplied by the platform layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopItem {
    pub id: ItemId,
    pub display_name: String,
    #[serde(default)]
    pub parsing_name: String,
    #[serde(default)]
    pub shortcut_target: String,
    #[serde(default)]
    pub product_name: String,
    pub item_type: ItemType,
    #[serde(default)]
    pub capabilities: ItemCapabilities,
    pub icon_key: String,
}

impl DesktopItem {
    #[must_use]
    pub fn effective_display_name(&self) -> String {
        let trimmed = self.display_name.trim();
        if trimmed.is_empty() {
            UNNAMED_ITEM_LABEL.to_owned()
        } else {
            trimmed.to_owned()
        }
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.id.trim().is_empty() {
            return Err(DomainError::InvalidLayout(
                "desktop item id must not be empty".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Persisted assignment of a desktop item to a fence or free desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemAssignment {
    pub item_id: ItemId,
    pub fence_id: Option<FenceId>,
    #[serde(default)]
    pub monitor_key: Option<MonitorKey>,
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub free_position: Option<LogicalPoint>,
}

impl ItemAssignment {
    #[must_use]
    pub fn in_fence(item_id: impl Into<String>, fence_id: FenceId, order: u32) -> Self {
        Self {
            item_id: item_id.into(),
            fence_id: Some(fence_id),
            monitor_key: None,
            order,
            free_position: None,
        }
    }

    #[must_use]
    pub fn free(
        item_id: impl Into<String>,
        monitor_key: Option<MonitorKey>,
        order: u32,
        free_position: Option<LogicalPoint>,
    ) -> Self {
        Self {
            item_id: item_id.into(),
            fence_id: None,
            monitor_key,
            order,
            free_position,
        }
    }

    #[must_use]
    pub fn is_free(&self) -> bool {
        self.fence_id.is_none()
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.item_id.trim().is_empty() {
            return Err(DomainError::InvalidAssignment(
                "item_id must not be empty".to_owned(),
            ));
        }
        if self.fence_id.is_some() && (self.monitor_key.is_some() || self.free_position.is_some()) {
            return Err(DomainError::InvalidAssignment(
                "fenced items must not set monitor_key or free_position".to_owned(),
            ));
        }
        if let Some(position) = self.free_position
            && !position.is_finite()
        {
            return Err(DomainError::InvalidAssignment(
                "free_position must be finite".to_owned(),
            ));
        }
        if self
            .monitor_key
            .as_deref()
            .is_some_and(|key| key.trim().is_empty())
        {
            return Err(DomainError::InvalidAssignment(
                "monitor_key must not be empty when present".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Snapshot of a monitor as persisted for diagnostics and fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MonitorSnapshot {
    pub key: MonitorKey,
    pub device_name: String,
    pub bounds: PixelRect,
    pub work_area: PixelRect,
    pub scale_factor: f32,
    pub is_primary: bool,
}

impl MonitorSnapshot {
    #[must_use]
    pub fn logical_work_area(&self) -> LogicalRect {
        self.work_area.logical_work_area(self.scale_factor)
    }

    #[must_use]
    pub fn logical_bounds(&self) -> LogicalRect {
        self.bounds.logical_work_area(self.scale_factor)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.key.trim().is_empty() || self.device_name.trim().is_empty() {
            return Err(DomainError::InvalidMonitor(
                "monitor key and device_name must not be empty".to_owned(),
            ));
        }
        if !self.bounds.is_valid() {
            return Err(DomainError::InvalidMonitor(
                "monitor bounds must have positive width and height".to_owned(),
            ));
        }
        if !self.bounds.contains(self.work_area) {
            return Err(DomainError::InvalidMonitor(
                "monitor work_area must be contained by bounds".to_owned(),
            ));
        }
        if !self.scale_factor.is_finite() || !(0.5..=4.0).contains(&self.scale_factor) {
            return Err(DomainError::InvalidMonitor(
                "scale_factor must be finite and within 0.5..=4.0".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Global application settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub purpose_overrides: std::collections::BTreeMap<String, String>,
    pub dynamic_island_enabled: bool,
    pub start_with_windows: bool,
    pub default_appearance: FenceAppearance,
    pub language: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            purpose_overrides: Default::default(),
            dynamic_island_enabled: false,
            start_with_windows: false,
            default_appearance: FenceAppearance::default(),
            language: "zh-CN".to_owned(),
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), DomainError> {
        self.default_appearance.validate()?;
        if self.language != "zh-CN" {
            return Err(DomainError::InvalidLayout(
                "only zh-CN is supported in the first release".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Persisted root layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub schema_version: u32,
    #[serde(default)]
    pub saved_at_unix_ms: u64,
    #[serde(default)]
    pub monitors: Vec<MonitorSnapshot>,
    #[serde(default)]
    pub fences: Vec<Fence>,
    #[serde(default)]
    pub assignments: Vec<ItemAssignment>,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default = "default_next_z_order")]
    pub next_z_order: u32,
}

const fn default_next_z_order() -> u32 {
    1
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            saved_at_unix_ms: 0,
            monitors: Vec::new(),
            fences: Vec::new(),
            assignments: Vec::new(),
            settings: AppSettings::default(),
            next_z_order: 1,
        }
    }
}

/// Persisted takeover status values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakeoverStatus {
    Preparing,
    Active,
    ExplorerRestarting,
    Restoring,
    Restored,
    Crashed,
    RestoreFailed,
}

impl TakeoverStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Active => "active",
            Self::ExplorerRestarting => "explorer_restarting",
            Self::Restoring => "restoring",
            Self::Restored => "restored",
            Self::Crashed => "crashed",
            Self::RestoreFailed => "restore_failed",
        }
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Restored)
    }

    #[must_use]
    pub const fn needs_restore(self) -> bool {
        !self.is_terminal()
    }
}

/// Persisted takeover marker used by the guard and `--restore`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TakeoverSession {
    pub schema_version: u32,
    pub session_id: Uuid,
    pub main_pid: u32,
    #[serde(default)]
    pub guard_pid: Option<u32>,
    pub native_icons_were_visible: bool,
    #[serde(default)]
    pub desktop_listview_hwnd: Option<u64>,
    pub started_at_unix_ms: u64,
    pub updated_at_unix_ms: u64,
    pub status: TakeoverStatus,
}

impl TakeoverSession {
    #[must_use]
    pub fn new(main_pid: u32, native_icons_were_visible: bool, now_unix_ms: u64) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            session_id: Uuid::new_v4(),
            main_pid,
            guard_pid: None,
            native_icons_were_visible,
            desktop_listview_hwnd: None,
            started_at_unix_ms: now_unix_ms,
            updated_at_unix_ms: now_unix_ms,
            status: TakeoverStatus::Preparing,
        }
    }

    pub fn transition(&mut self, status: TakeoverStatus, now_unix_ms: u64) {
        self.status = status;
        self.updated_at_unix_ms = now_unix_ms;
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(DomainError::UnsupportedSchema(self.schema_version));
        }
        if self.main_pid == 0 {
            return Err(DomainError::InvalidSession(
                "main_pid must be positive".to_owned(),
            ));
        }
        if self.guard_pid == Some(0) {
            return Err(DomainError::InvalidSession(
                "guard_pid must be positive when present".to_owned(),
            ));
        }
        if self.started_at_unix_ms > self.updated_at_unix_ms {
            return Err(DomainError::InvalidSession(
                "updated_at_unix_ms must not precede started_at_unix_ms".to_owned(),
            ));
        }
        Ok(())
    }
}

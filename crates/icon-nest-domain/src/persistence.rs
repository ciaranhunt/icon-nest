use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "windows"))]
use directories::ProjectDirs;
use serde_json::Value;

use crate::error::DomainError;
use crate::layout::{normalize_layout, validate_layout};
use crate::model::{Layout, TakeoverSession};
use crate::now_unix_ms;

/// Maximum number of corrupt layout backups retained on disk.
pub const MAX_CORRUPT_BACKUPS: usize = 5;
/// Default project directory name.
const PROJECT_DIR_NAME: &str = "IconNest";
/// Default layout file name.
const LAYOUT_FILE_NAME: &str = "layout.json";
/// Takeover session file name.
const SESSION_FILE_NAME: &str = "takeover-session.json";

/// Return the default `%APPDATA%\IconNest\layout.json` path when a user config
/// directory is available.
#[must_use]
pub fn default_layout_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        non_empty_env_path("APPDATA").map(|root| root.join(PROJECT_DIR_NAME).join(LAYOUT_FILE_NAME))
    }
    #[cfg(not(target_os = "windows"))]
    {
        ProjectDirs::from("", "", PROJECT_DIR_NAME)
            .map(|dirs| dirs.config_dir().join(LAYOUT_FILE_NAME))
    }
}

/// Return the default `%LOCALAPPDATA%\IconNest\takeover-session.json` path.
#[must_use]
pub fn default_session_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        non_empty_env_path("LOCALAPPDATA")
            .map(|root| root.join(PROJECT_DIR_NAME).join(SESSION_FILE_NAME))
    }
    #[cfg(not(target_os = "windows"))]
    {
        ProjectDirs::from("", "", PROJECT_DIR_NAME)
            .map(|dirs| dirs.data_local_dir().join(SESSION_FILE_NAME))
    }
}

/// Return the default `%LOCALAPPDATA%\IconNest\logs` directory.
#[must_use]
pub fn default_log_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        non_empty_env_path("LOCALAPPDATA").map(|root| root.join(PROJECT_DIR_NAME).join("logs"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        ProjectDirs::from("", "", PROJECT_DIR_NAME).map(|dirs| dirs.data_local_dir().join("logs"))
    }
}

#[cfg(target_os = "windows")]
fn non_empty_env_path(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Origin of a loaded layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadSource {
    Primary,
    Backup,
    Defaults,
    NewerReadOnly,
}

/// Result of loading and normalizing a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedLayout {
    pub layout: Layout,
    pub source: LoadSource,
    pub read_only: bool,
    pub warnings: Vec<String>,
}

/// Crash-safe layout file store.
#[derive(Debug, Clone)]
pub struct LayoutStore {
    path: PathBuf,
}

impl LayoutStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn backup_path(&self) -> PathBuf {
        append_suffix(&self.path, ".bak")
    }

    #[must_use]
    pub fn temp_path(&self) -> PathBuf {
        append_suffix(&self.path, ".tmp")
    }

    /// Remove a leftover temporary file from an interrupted write.
    pub fn cleanup_stale_tmp(&self) -> Result<bool, DomainError> {
        let temp = self.temp_path();
        match fs::remove_file(&temp) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(DomainError::Io(format!(
                "failed to remove stale temporary layout '{}': {error}",
                temp.display()
            ))),
        }
    }

    /// Atomically persist a validated layout using temp + sync + backup + rename.
    pub fn save(&self, layout: &Layout) -> Result<(), DomainError> {
        let mut to_save = layout.clone();
        to_save.saved_at_unix_ms = now_unix_ms();
        self.write_layout(&to_save)
    }

    fn write_layout(&self, to_save: &Layout) -> Result<(), DomainError> {
        validate_layout(to_save)?;

        let parent = self
            .path
            .parent()
            .ok_or_else(|| DomainError::Io("layout path has no parent directory".to_owned()))?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(&to_save)?;
        let temp = self.temp_path();
        write_synced(&temp, &bytes)?;

        if self.path.try_exists()? {
            let backup = self.backup_path();
            let backup_temp = append_suffix(&backup, ".tmp");
            if let Err(error) = fs::read(&self.path)
                .map_err(DomainError::from)
                .and_then(|bytes| write_synced(&backup_temp, &bytes))
                .and_then(|()| fs::rename(&backup_temp, &backup).map_err(DomainError::from))
            {
                let _ = fs::remove_file(&backup_temp);
                let _ = fs::remove_file(&temp);
                return Err(DomainError::Io(format!(
                    "failed to back up existing layout to '{}': {error}",
                    backup.display()
                )));
            }
        }

        if let Err(error) = fs::rename(&temp, &self.path) {
            let _ = fs::remove_file(&temp);
            return Err(DomainError::Io(format!(
                "failed to replace layout '{}': {error}",
                self.path.display()
            )));
        }
        sync_parent_directory(parent);
        Ok(())
    }

    /// Persist a layout and update its `saved_at_unix_ms` stamp in place.
    pub fn save_and_stamp(&self, layout: &mut Layout) -> Result<(), DomainError> {
        let stamp = now_unix_ms();
        let previous = layout.saved_at_unix_ms;
        layout.saved_at_unix_ms = stamp;
        if let Err(error) = self.write_layout(layout) {
            layout.saved_at_unix_ms = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Load and normalize the layout, recovering from a corrupt primary via its
    /// backup and protecting layouts written by a newer schema.
    pub fn load(&self) -> Result<LoadedLayout, DomainError> {
        let mut warnings = Vec::new();
        if let Err(error) = self.cleanup_stale_tmp() {
            warnings.push(error.to_string());
        }

        let mut read_only = false;
        match self.path.try_exists() {
            Ok(true) => match self.load_primary(&mut warnings) {
                Ok(Some(loaded)) => return Ok(loaded),
                Ok(None) => {}
                Err(error) => {
                    warnings.push(format!("无法安全读取主布局，已切换为只读：{error}"));
                    read_only = true;
                }
            },
            Ok(false) => {}
            Err(error) => {
                warnings.push(format!("无法检查主布局，已切换为只读：{error}"));
                read_only = true;
            }
        }

        let backup = self.backup_path();
        if backup.try_exists()? {
            match self.load_file(&backup) {
                Ok(mut loaded) => {
                    loaded.source = LoadSource::Backup;
                    loaded.read_only = read_only;
                    loaded.warnings.extend(warnings);
                    loaded.warnings.push("已从布局备份恢复".to_owned());
                    return Ok(loaded);
                }
                Err(error @ (DomainError::Io(_) | DomainError::UnsupportedSchema(_))) => {
                    warnings.push(format!("无法安全读取布局备份，已切换为只读：{error}"));
                    read_only = true;
                }
                Err(error) => {
                    warnings.push(format!("backup layout is invalid: {error}"));
                    if let Err(error) =
                        self.backup_corrupt_file(&backup, "layout.bak.corrupt", &mut warnings)
                    {
                        warnings.push(format!("无法保留布局备份，已切换为只读：{error}"));
                        read_only = true;
                    }
                }
            }
        }
        Ok(LoadedLayout {
            layout: Layout::default(),
            source: LoadSource::Defaults,
            read_only,
            warnings,
        })
    }

    fn load_primary(
        &self,
        warnings: &mut Vec<String>,
    ) -> Result<Option<LoadedLayout>, DomainError> {
        let raw = fs::read_to_string(&self.path).map_err(|error| {
            DomainError::Io(format!(
                "failed to read layout '{}': {error}",
                self.path.display()
            ))
        })?;

        let value: Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(error) => {
                warnings.push(format!("primary layout is not valid JSON: {error}"));
                self.backup_corrupt_file(&self.path, "layout.corrupt", warnings)?;
                return Ok(None);
            }
        };

        if value
            .get("schema_version")
            .and_then(Value::as_u64)
            .is_some_and(|version| version > u64::from(crate::SCHEMA_VERSION))
        {
            self.copy_newer_backup(warnings);
            return Ok(Some(LoadedLayout {
                layout: Layout::default(),
                source: LoadSource::NewerReadOnly,
                read_only: true,
                warnings: std::mem::take(warnings),
            }));
        }

        let layout: Layout = match serde_json::from_value(value) {
            Ok(layout) => layout,
            Err(error) => {
                warnings.push(format!("primary layout failed schema validation: {error}"));
                self.backup_corrupt_file(&self.path, "layout.corrupt", warnings)?;
                return Ok(None);
            }
        };

        let mut normalized = normalize_layout(layout);
        if let Err(error) = validate_layout(&normalized.layout) {
            warnings.push(format!(
                "primary layout failed validation after normalization: {error}"
            ));
            self.backup_corrupt_file(&self.path, "layout.corrupt", warnings)?;
            return Ok(None);
        }
        normalized.warnings.append(warnings);
        Ok(Some(LoadedLayout {
            layout: normalized.layout,
            source: LoadSource::Primary,
            read_only: false,
            warnings: normalized.warnings,
        }))
    }

    fn load_file(&self, path: &Path) -> Result<LoadedLayout, DomainError> {
        let raw = fs::read_to_string(path)?;
        let value: Value = serde_json::from_str(&raw)?;
        if let Some(version) = value.get("schema_version").and_then(Value::as_u64)
            && version > u64::from(crate::SCHEMA_VERSION)
        {
            return Err(DomainError::UnsupportedSchema(
                u32::try_from(version).unwrap_or(u32::MAX),
            ));
        }
        let layout: Layout = serde_json::from_value(value)?;
        if layout.schema_version != crate::SCHEMA_VERSION {
            return Err(DomainError::UnsupportedSchema(layout.schema_version));
        }
        let normalized = normalize_layout(layout);
        validate_layout(&normalized.layout)?;
        Ok(LoadedLayout {
            layout: normalized.layout,
            source: LoadSource::Primary,
            read_only: false,
            warnings: normalized.warnings,
        })
    }

    fn backup_corrupt_file(
        &self,
        source: &Path,
        prefix: &str,
        warnings: &mut Vec<String>,
    ) -> Result<(), DomainError> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        let backup = move_to_unique_backup(source, parent, prefix)?;
        warnings.push(format!("已备份损坏配置到 {}", backup.display()));
        cleanup_old_backups(parent, prefix, MAX_CORRUPT_BACKUPS);
        Ok(())
    }

    fn copy_newer_backup(&self, warnings: &mut Vec<String>) {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        match copy_to_unique_backup(&self.path, parent, "layout.newer") {
            Ok(backup) => warnings.push(format!(
                "布局来自较新的 schema，已只读启动并备份到 {}",
                backup.display()
            )),
            Err(error) => warnings.push(format!(
                "failed to copy newer layout backup: {error}; original file was left untouched"
            )),
        }
    }
}

/// Atomic store for `takeover-session.json`.
#[derive(Debug, Clone)]
pub struct TakeoverSessionStore {
    path: PathBuf,
}

impl TakeoverSessionStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn temp_path(&self) -> PathBuf {
        append_suffix(&self.path, ".tmp")
    }

    /// Serialize takeover and restore transactions between the app and guard.
    pub fn lock(&self) -> Result<File, DomainError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(append_suffix(&self.path, ".lock"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
                Err(error) => return Err(DomainError::Io(format!("session lock: {error}"))),
            }
        }
    }

    pub fn save(&self, session: &TakeoverSession) -> Result<(), DomainError> {
        session.validate()?;
        let parent = self.path.parent().ok_or_else(|| {
            DomainError::Io("takeover session path has no parent directory".to_owned())
        })?;
        fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec_pretty(session)?;
        let temp = self.temp_path();
        write_synced(&temp, &bytes)?;
        if let Err(error) = fs::rename(&temp, &self.path) {
            let _ = fs::remove_file(&temp);
            return Err(DomainError::Io(format!(
                "failed to replace takeover session '{}': {error}",
                self.path.display()
            )));
        }
        sync_parent_directory(parent);
        Ok(())
    }

    pub fn load(&self) -> Result<Option<TakeoverSession>, DomainError> {
        // A concurrent writer may be preparing the next atomic replacement.
        match fs::read_to_string(&self.path) {
            Ok(raw) => {
                let session: TakeoverSession = serde_json::from_str(&raw).map_err(|error| {
                    DomainError::Json(format!(
                        "invalid takeover session '{}': {error}",
                        self.path.display()
                    ))
                })?;
                session.validate()?;
                Ok(Some(session))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(DomainError::Io(format!(
                "failed to read takeover session '{}': {error}",
                self.path.display()
            ))),
        }
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    let mut file = File::create(path).map_err(|error| {
        DomainError::Io(format!(
            "failed to create temporary file '{}': {error}",
            path.display()
        ))
    })?;
    file.write_all(bytes).map_err(|error| {
        DomainError::Io(format!(
            "failed to write temporary file '{}': {error}",
            path.display()
        ))
    })?;
    file.flush().map_err(|error| {
        DomainError::Io(format!(
            "failed to flush temporary file '{}': {error}",
            path.display()
        ))
    })?;
    file.sync_all().map_err(|error| {
        DomainError::Io(format!(
            "failed to sync temporary file '{}': {error}",
            path.display()
        ))
    })?;
    Ok(())
}

#[cfg(unix)]
fn sync_parent_directory(parent: &Path) {
    if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_directory(_parent: &Path) {}

fn move_to_unique_backup(
    source: &Path,
    parent: &Path,
    prefix: &str,
) -> Result<PathBuf, DomainError> {
    let target = unique_backup_path(parent, prefix, "json");
    match fs::rename(source, &target) {
        Ok(()) => {
            sync_parent_directory(parent);
            Ok(target)
        }
        Err(rename_error) => {
            fs::copy(source, &target).map_err(|copy_error| {
                DomainError::Io(format!(
                    "rename failed ({rename_error}); copy failed ({copy_error})"
                ))
            })?;
            fs::remove_file(source)?;
            Ok(target)
        }
    }
}

fn copy_to_unique_backup(
    source: &Path,
    parent: &Path,
    prefix: &str,
) -> Result<PathBuf, DomainError> {
    let target = unique_backup_path(parent, prefix, "json");
    fs::copy(source, &target)?;
    Ok(target)
}

fn unique_backup_path(parent: &Path, prefix: &str, extension: &str) -> PathBuf {
    let timestamp = now_unix_ms();
    let mut candidate = parent.join(format!("{prefix}.{timestamp}.{extension}"));
    let mut counter = 1_u32;
    while candidate.exists() {
        candidate = parent.join(format!("{prefix}.{timestamp}-{counter}.{extension}"));
        counter = counter.saturating_add(1);
    }
    candidate
}

fn cleanup_old_backups(parent: &Path, prefix: &str, retain: usize) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut backups: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_backup_for_prefix(path, prefix))
        .collect();
    if backups.len() <= retain {
        return;
    }
    backups.sort();
    let remove_count = backups.len().saturating_sub(retain);
    for path in backups.into_iter().take(remove_count) {
        let _ = fs::remove_file(path);
    }
}

fn is_backup_for_prefix(path: &Path, prefix: &str) -> bool {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    name.starts_with(&format!("{prefix}.")) && name.ends_with(".json")
}

/// Best-effort atomic writer used by tests and simple settings files.
pub fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), DomainError> {
    let parent = path
        .parent()
        .ok_or_else(|| DomainError::Io("path has no parent directory".to_owned()))?;
    fs::create_dir_all(parent)?;
    let temp = append_suffix(path, ".tmp");
    let bytes = serde_json::to_vec_pretty(value)?;
    write_synced(&temp, &bytes)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(DomainError::Io(format!(
            "failed to replace '{}': {error}",
            path.display()
        )));
    }
    sync_parent_directory(parent);
    Ok(())
}

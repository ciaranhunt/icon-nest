//! Best-effort local diagnostics. Never persist error strings, file names or PIDLs.
use crate::PlatformError;
use std::io::Write;

#[derive(Clone, Copy, Debug)]
pub enum Failure {
    Startup,
    LayoutLoad,
    LayoutSave,
    Restore,
    Watchdog,
    Tray,
    Runtime,
    Shell(i32),
    Timeout,
    AccessDenied,
    Platform,
}

impl Failure {
    pub fn record(self) {
        if let Some(dir) = icon_nest_domain::default_log_dir() {
            let _ = self.append(&dir);
        }
    }

    fn append(self, dir: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let log = dir.join("icon-nest.log");
        if log.metadata().is_ok_and(|meta| meta.len() >= 1024 * 1024) {
            std::fs::rename(&log, dir.join("icon-nest.log.1"))?;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)?;
        let line = format!("{} {self:?}\n", icon_nest_domain::now_unix_ms());
        file.write_all(line.as_bytes())
    }

    pub fn platform(error: &PlatformError) -> Option<Self> {
        match error {
            PlatformError::UserCancelled => None,
            PlatformError::Shell { hresult, .. } => Some(Self::Shell(*hresult)),
            PlatformError::Timeout(_) => Some(Self::Timeout),
            PlatformError::AccessDenied(_) => Some(Self::AccessDenied),
            _ => Some(Self::Platform),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_log_keeps_code_but_never_file_details() {
        let dir = std::env::temp_dir().join(format!("icon-nest-log-{}", uuid::Uuid::new_v4()));
        let error = PlatformError::Shell {
            hresult: -42,
            message: "private-name.txt".into(),
        };
        Failure::platform(&error).unwrap().append(&dir).unwrap();
        let line = std::fs::read_to_string(dir.join("icon-nest.log")).unwrap();
        assert!(line.contains("Shell(-42)"));
        assert!(!line.contains("private-name"));
        assert!(Failure::platform(&PlatformError::UserCancelled).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

//! Application configuration and strict portable mode resolution.
//!
//! If `portable.mode` or a `config/` directory exists next to the executable,
//! all settings and logs stay strictly local beside the binary. Otherwise,
//! `%APPDATA%\photo-resizer-renamer` (Windows) or `$XDG_CONFIG_HOME/photo-resizer-renamer` (Linux)
//! is used.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePaths {
    pub portable: bool,
    pub config_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl StoragePaths {
    /// Detects portable mode from the current executable's directory.
    pub fn detect() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::detect_from_exe_dir(&exe_dir)
    }

    /// Pure detection helper (testable without spawning a process).
    pub fn detect_from_exe_dir(exe_dir: &Path) -> Self {
        let portable_marker = exe_dir.join("portable.mode");
        let local_config_dir = exe_dir.join("config");

        if portable_marker.exists() || local_config_dir.is_dir() {
            return Self {
                portable: true,
                config_dir: local_config_dir,
                logs_dir: exe_dir.join("logs"),
            };
        }

        let base = default_user_config_dir();
        Self {
            portable: false,
            config_dir: base.join("config"),
            logs_dir: base.join("logs"),
        }
    }
}

fn default_user_config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("photo-resizer-renamer");
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("photo-resizer-renamer");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("photo-resizer-renamer");
        }
    }

    PathBuf::from(".").join("photo-resizer-renamer")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_mode_triggered_by_marker_file() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("portable.mode"), b"").unwrap();
        let paths = StoragePaths::detect_from_exe_dir(tmp.path());
        assert!(paths.portable);
        assert_eq!(paths.config_dir, tmp.path().join("config"));
        assert_eq!(paths.logs_dir, tmp.path().join("logs"));
    }

    #[test]
    fn portable_mode_triggered_by_local_config_dir() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("config")).unwrap();
        let paths = StoragePaths::detect_from_exe_dir(tmp.path());
        assert!(paths.portable);
        assert_eq!(paths.config_dir, tmp.path().join("config"));
    }
}

//! Opt-in GitHub Releases updater with mandatory SHA-256 verification against `SHA256SUMS.txt`.
//!
//! Offline by default: no network request is ever sent unless the user clicks
//! "Check for updates" or explicitly enables periodic update checks.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const REPO_OWNER: &str = "furcy75";
pub const REPO_NAME: &str = "photo-resizer-renamer";
pub const SPONSOR_URL: &str = "https://github.com/sponsors/furcy75";
pub const RELEASES_PAGE_URL: &str = "https://github.com/furcy75/photo-resizer-renamer/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/furcy75/photo-resizer-renamer/releases/latest";

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("Invalid release payload: {0}")]
    Parse(String),
    #[error("Missing SHA256SUMS.txt in release assets")]
    MissingChecksums,
    #[error("No matching asset for this platform in release")]
    MissingAsset,
    #[error("SHA-256 mismatch for {filename}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        filename: String,
        expected: String,
        actual: String,
    },
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributionKind {
    WindowsInstaller,
    WindowsPortable,
    LinuxAppImage,
    LinuxTarGz,
}

impl DistributionKind {
    pub fn detect(portable_mode: bool) -> Self {
        #[cfg(target_os = "windows")]
        {
            if portable_mode {
                Self::WindowsPortable
            } else {
                Self::WindowsInstaller
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = portable_mode;
            if std::env::var_os("APPIMAGE").is_some() {
                Self::LinuxAppImage
            } else {
                Self::LinuxTarGz
            }
        }
    }

    pub fn supports_auto_apply(self) -> bool {
        matches!(
            self,
            Self::WindowsInstaller | Self::WindowsPortable | Self::LinuxAppImage
        )
    }

    pub fn expected_asset_suffix(self) -> &'static str {
        match self {
            Self::WindowsInstaller => "-setup-x64.exe",
            Self::WindowsPortable => "-windows-x64.zip",
            Self::LinuxAppImage => ".AppImage",
            Self::LinuxTarGz => "-linux-x64.tar.gz",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate { current: String },
    UpdateAvailable { current: String, release: ReleaseInfo },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate { version: String },
    Available { release: ReleaseInfo },
    Downloading,
    ReadyToRestart { downloaded_path: PathBuf },
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Checks GitHub Releases for a newer version than `CURRENT_VERSION`.
pub fn check_latest_release(dist: DistributionKind) -> Result<UpdateCheckOutcome, UpdateError> {
    let resp = ureq::get(LATEST_RELEASE_API)
        .set(
            "User-Agent",
            &format!("{REPO_NAME}/{CURRENT_VERSION} (+{RELEASES_PAGE_URL})"),
        )
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| UpdateError::Http(e.to_string()))?;

    let gh: GithubRelease = resp
        .into_json()
        .map_err(|e| UpdateError::Parse(e.to_string()))?;

    let latest_version = gh.tag_name.trim_start_matches('v').to_string();
    if !is_newer_version(CURRENT_VERSION, &latest_version) {
        return Ok(UpdateCheckOutcome::UpToDate {
            current: CURRENT_VERSION.to_string(),
        });
    }

    let suffix = dist.expected_asset_suffix();
    let matching_asset = gh.assets.iter().find(|a| a.name.ends_with(suffix));
    let checksums = gh.assets.iter().find(|a| a.name == "SHA256SUMS.txt");

    Ok(UpdateCheckOutcome::UpdateAvailable {
        current: CURRENT_VERSION.to_string(),
        release: ReleaseInfo {
            version: latest_version,
            html_url: gh.html_url,
            asset_name: matching_asset.map(|a| a.name.clone()),
            asset_download_url: matching_asset.map(|a| a.browser_download_url.clone()),
            checksums_url: checksums.map(|a| a.browser_download_url.clone()),
        },
    })
}

/// Downloads the release asset, verifies its SHA-256 against `SHA256SUMS.txt`,
/// and stages/applies it according to `DistributionKind`.
pub fn download_and_verify_update(
    release: &ReleaseInfo,
    dist: DistributionKind,
) -> Result<PathBuf, UpdateError> {
    let checksums_url = release
        .checksums_url
        .as_deref()
        .ok_or(UpdateError::MissingChecksums)?;
    let asset_name = release
        .asset_name
        .as_deref()
        .ok_or(UpdateError::MissingAsset)?;
    let asset_url = release
        .asset_download_url
        .as_deref()
        .ok_or(UpdateError::MissingAsset)?;

    let sums_text = ureq::get(checksums_url)
        .set("User-Agent", &format!("{REPO_NAME}/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| UpdateError::Http(e.to_string()))?
        .into_string()
        .map_err(|e| UpdateError::Parse(e.to_string()))?;

    let expected_hash = find_sha256_for_file(&sums_text, asset_name)
        .ok_or(UpdateError::MissingChecksums)?;

    let target_path = staging_path_for(dist, asset_name)?;
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let resp = ureq::get(asset_url)
        .set("User-Agent", &format!("{REPO_NAME}/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| UpdateError::Http(e.to_string()))?;

    let mut reader = resp.into_reader();
    let mut file = File::create(&target_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    file.flush()?;
    drop(file);

    let actual_hash = hex_encode(&hasher.finalize());
    if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        let _ = fs::remove_file(&target_path);
        return Err(UpdateError::ChecksumMismatch {
            filename: asset_name.to_string(),
            expected: expected_hash,
            actual: actual_hash,
        });
    }

    apply_verified_update(&target_path, dist)?;
    Ok(target_path)
}

fn staging_path_for(dist: DistributionKind, asset_name: &str) -> Result<PathBuf, UpdateError> {
    match dist {
        DistributionKind::LinuxAppImage => {
            if let Some(appimage) = std::env::var_os("APPIMAGE") {
                let current = PathBuf::from(appimage);
                let parent = current.parent().unwrap_or_else(|| Path::new("."));
                return Ok(parent.join(format!("{asset_name}.new")));
            }
            Ok(std::env::temp_dir().join(asset_name))
        }
        _ => Ok(std::env::temp_dir()
            .join("photo-resizer-renamer-update")
            .join(asset_name)),
    }
}

fn apply_verified_update(staged_path: &Path, dist: DistributionKind) -> Result<(), UpdateError> {
    match dist {
        DistributionKind::LinuxAppImage => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut perms = fs::metadata(staged_path)?.permissions();
                perms.set_mode(0o755);
                fs::set_permissions(staged_path, perms)?;
                if let Some(appimage) = std::env::var_os("APPIMAGE") {
                    fs::rename(staged_path, PathBuf::from(appimage))?;
                }
            }
            let _ = staged_path;
            Ok(())
        }
        DistributionKind::WindowsInstaller => {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new(staged_path).spawn()?;
            }
            let _ = staged_path;
            Ok(())
        }
        DistributionKind::WindowsPortable | DistributionKind::LinuxTarGz => {
            // Verified archive is ready on disk; user can extract/restart safely.
            let _ = staged_path;
            Ok(())
        }
    }
}

/// Parses a standard `SHA256SUMS.txt` file (`<hex>  <filename>`) and returns the hash for `target`.
pub fn find_sha256_for_file(checksums_text: &str, target_filename: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name == target_filename || name.ends_with(&format!("/{target_filename}")))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Compares two semantic version strings (`major.minor.patch`), ignoring any leading `v`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v1.0.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }

    #[test]
    fn sha256sums_parser_finds_matching_asset() {
        let sample = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  photo-resizer-renamer-windows-x64.zip
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  *photo-resizer-renamer-x86_64.AppImage
";
        assert_eq!(
            find_sha256_for_file(sample, "photo-resizer-renamer-windows-x64.zip").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            find_sha256_for_file(sample, "photo-resizer-renamer-x86_64.AppImage").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(find_sha256_for_file(sample, "missing.tar.gz"), None);
    }
}

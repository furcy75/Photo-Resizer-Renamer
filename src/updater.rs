//! Check-only GitHub Releases update notifier.
//!
//! Security hardening:
//! - Strictly check-only (never downloads or executes remote binaries).
//! - Explicit connect/read timeouts and 256 KiB response body cap to prevent DoS/OOM.
//! - Strict URL allowlist validation before passing any URL to the OS browser (`open::that`).

use std::io::Read;
use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;

pub const REPO_OWNER: &str = "furcy75";
pub const REPO_NAME: &str = "photo-resizer-renamer";
pub const SPONSOR_URL: &str = "https://github.com/sponsors/furcy75";
pub const RELEASES_PAGE_URL: &str = "https://github.com/furcy75/photo-resizer-renamer/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/furcy75/photo-resizer-renamer/releases/latest";
const ALLOWED_RELEASE_URL_PREFIX: &str =
    "https://github.com/furcy75/photo-resizer-renamer/releases/";
const MAX_API_RESPONSE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("Invalid release payload: {0}")]
    Parse(String),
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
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
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
}

/// Validates that a release URL strictly points to this repository's HTTPS GitHub Releases page.
/// Prevents arbitrary URI scheme execution (`file://`, `ms-msdt:`, etc.) or open redirects.
pub fn sanitize_release_url(candidate: &str) -> String {
    let trimmed = candidate.trim();
    if trimmed.starts_with(ALLOWED_RELEASE_URL_PREFIX)
        && !trimmed.contains("..")
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        trimmed.to_string()
    } else {
        RELEASES_PAGE_URL.to_string()
    }
}

/// Checks GitHub Releases for a newer version than `CURRENT_VERSION` (read-only, bounded).
pub fn check_latest_release(_dist: DistributionKind) -> Result<UpdateCheckOutcome, UpdateError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .redirects(3)
        .build();

    let resp = agent
        .get(LATEST_RELEASE_API)
        .set(
            "User-Agent",
            &format!("{REPO_NAME}/{CURRENT_VERSION} (+{RELEASES_PAGE_URL})"),
        )
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| UpdateError::Http(e.to_string()))?;

    let limited = resp.into_reader().take(MAX_API_RESPONSE_BYTES);
    let gh: GithubRelease =
        serde_json::from_reader(limited).map_err(|e| UpdateError::Parse(e.to_string()))?;

    let latest_version = gh.tag_name.trim_start_matches('v').to_string();
    if !is_newer_version(CURRENT_VERSION, &latest_version) {
        return Ok(UpdateCheckOutcome::UpToDate {
            current: CURRENT_VERSION.to_string(),
        });
    }

    Ok(UpdateCheckOutcome::UpdateAvailable {
        current: CURRENT_VERSION.to_string(),
        release: ReleaseInfo {
            version: latest_version,
            html_url: sanitize_release_url(&gh.html_url),
        },
    })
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
    fn release_url_sanitizer_blocks_untrusted_schemes_and_hosts() {
        assert_eq!(
            sanitize_release_url("https://github.com/furcy75/photo-resizer-renamer/releases/tag/v0.4.0"),
            "https://github.com/furcy75/photo-resizer-renamer/releases/tag/v0.4.0"
        );
        assert_eq!(
            sanitize_release_url("file:///C:/Windows/System32/calc.exe"),
            RELEASES_PAGE_URL
        );
        assert_eq!(
            sanitize_release_url("https://evil.example.com/phish"),
            RELEASES_PAGE_URL
        );
        assert_eq!(
            sanitize_release_url("https://github.com/furcy75/photo-resizer-renamer/releases/../../evil"),
            RELEASES_PAGE_URL
        );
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

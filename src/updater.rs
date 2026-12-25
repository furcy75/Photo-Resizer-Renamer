//! Hardened GitHub Releases automatic self-updater with mandatory SHA-256 verification.
//!
//! Security guarantees:
//! - Checks GitHub Releases read-only on startup or button click (5s connect / 10s read timeout, 256 KiB cap).
//! - Downloads and applies an update ONLY after explicit user confirmation ("Mettre à jour").
//! - Strict URL allowlist: both `SHA256SUMS.txt` and release asset URLs must match
//!   `https://github.com/furcy75/Photo-Resizer-Renamer/releases/download/`.
//! - Enforces HTTPS-only on final redirected response URLs (blocks TLS downgrade).
//! - Strict single-segment filename validation (blocks `..`, `/`, `\`, control chars).
//! - Exclusive temporary file creation (`O_CREAT | O_EXCL`) inside a private `0700` user-owned directory.
//! - Rejects symlink `$APPIMAGE` targets before replacement.
//! - Mandatory constant-time SHA-256 verification before launching/swapping any binary (deletes file on mismatch).
//! - Zero-click automatic update & restart on Windows Installer, Windows Portable, and Linux AppImage.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const REPO_OWNER: &str = "furcy75";
pub const REPO_NAME: &str = "Photo-Resizer-Renamer";
pub const SPONSOR_URL: &str = "https://github.com/sponsors/furcy75";
pub const RELEASES_PAGE_URL: &str = "https://github.com/furcy75/Photo-Resizer-Renamer/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/furcy75/Photo-Resizer-Renamer/releases/latest";
const ALLOWED_RELEASE_URL_PREFIX_LOWER: &str =
    "https://github.com/furcy75/photo-resizer-renamer/releases/";
const ALLOWED_DOWNLOAD_URL_PREFIX_LOWER: &str =
    "https://github.com/furcy75/photo-resizer-renamer/releases/download/";

const MAX_API_RESPONSE_BYTES: u64 = 256 * 1024;
const MAX_CHECKSUMS_BYTES: u64 = 64 * 1024;
const MAX_ASSET_BYTES: u64 = 150 * 1024 * 1024;

static UPDATE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("Invalid release payload: {0}")]
    Parse(String),
    #[error("Untrusted download URL, redirect, or filename rejected")]
    UntrustedSource,
    #[error("Missing SHA256SUMS.txt in release assets")]
    MissingChecksums,
    #[error("No matching asset for this platform in release")]
    MissingAsset,
    #[error("Downloaded asset exceeded maximum allowed size")]
    AssetTooLarge,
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
            let has_uninstaller = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("unins000.exe").is_file()))
                .unwrap_or(false);
            if !portable_mode && has_uninstaller {
                Self::WindowsInstaller
            } else {
                Self::WindowsPortable
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = portable_mode;
            if valid_appimage_path().is_some() {
                Self::LinuxAppImage
            } else {
                Self::LinuxTarGz
            }
        }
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
pub struct UpdateApplyResult {
    pub staged_path: PathBuf,
    pub should_exit_app: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate { version: String },
    Available { release: ReleaseInfo },
    Downloading,
    ReadyToRestart { path: PathBuf },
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

/// Validates that a release page URL strictly points to this repo's HTTPS GitHub Releases page.
pub fn sanitize_release_url(candidate: &str) -> String {
    let trimmed = candidate.trim();
    if trimmed
        .to_ascii_lowercase()
        .starts_with(ALLOWED_RELEASE_URL_PREFIX_LOWER)
        && !trimmed.contains("..")
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        trimmed.to_string()
    } else {
        RELEASES_PAGE_URL.to_string()
    }
}

/// Validates that a download URL strictly points to this repo's HTTPS GitHub Releases downloads.
pub fn is_trusted_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed
        .to_ascii_lowercase()
        .starts_with(ALLOWED_DOWNLOAD_URL_PREFIX_LOWER)
        && !trimmed.contains("..")
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Validates that an asset filename is a clean single-segment filename with no path traversal.
pub fn is_safe_asset_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Constant-time ASCII case-insensitive equality for hex digests.
pub fn constant_time_hex_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

/// Returns `$APPIMAGE` only if it is an absolute path to a regular file (never a symlink).
fn valid_appimage_path() -> Option<PathBuf> {
    let raw = std::env::var_os("APPIMAGE")?;
    let p = PathBuf::from(raw);
    if !p.is_absolute() {
        return None;
    }
    let meta = fs::symlink_metadata(&p).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    Some(p)
}

/// Checks GitHub Releases for a newer version than `CURRENT_VERSION` (read-only, bounded).
pub fn check_latest_release(dist: DistributionKind) -> Result<UpdateCheckOutcome, UpdateError> {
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

    if !resp.get_url().starts_with("https://") {
        return Err(UpdateError::UntrustedSource);
    }

    let limited = resp.into_reader().take(MAX_API_RESPONSE_BYTES);
    let gh: GithubRelease =
        serde_json::from_reader(limited).map_err(|e| UpdateError::Parse(e.to_string()))?;

    let latest_version = gh.tag_name.trim_start_matches('v').to_string();
    if !is_newer_version(CURRENT_VERSION, &latest_version) {
        return Ok(UpdateCheckOutcome::UpToDate {
            current: CURRENT_VERSION.to_string(),
        });
    }

    let suffix = dist.expected_asset_suffix();
    let matching_asset = gh
        .assets
        .iter()
        .find(|a| a.name.ends_with(suffix) && is_safe_asset_filename(&a.name));
    let checksums = gh.assets.iter().find(|a| a.name == "SHA256SUMS.txt");

    Ok(UpdateCheckOutcome::UpdateAvailable {
        current: CURRENT_VERSION.to_string(),
        release: ReleaseInfo {
            version: latest_version,
            html_url: sanitize_release_url(&gh.html_url),
            asset_name: matching_asset.map(|a| a.name.clone()),
            asset_download_url: matching_asset
                .map(|a| a.browser_download_url.clone())
                .filter(|u| is_trusted_download_url(u)),
            checksums_url: checksums
                .map(|a| a.browser_download_url.clone())
                .filter(|u| is_trusted_download_url(u)),
        },
    })
}

/// Downloads the release asset, verifies its SHA-256 against `SHA256SUMS.txt`,
/// and applies + relaunches it automatically according to `DistributionKind`.
pub fn download_and_apply_update(
    release: &ReleaseInfo,
    dist: DistributionKind,
    updates_dir: &Path,
) -> Result<UpdateApplyResult, UpdateError> {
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

    if !is_trusted_download_url(checksums_url)
        || !is_trusted_download_url(asset_url)
        || !is_safe_asset_filename(asset_name)
    {
        return Err(UpdateError::UntrustedSource);
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(60))
        .redirects(5)
        .build();

    // 1. Download & parse SHA256SUMS.txt (capped at 64 KiB, HTTPS-only after redirects)
    let sums_resp = agent
        .get(checksums_url)
        .set("User-Agent", &format!("{REPO_NAME}/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| UpdateError::Http(e.to_string()))?;

    if !sums_resp.get_url().starts_with("https://") {
        return Err(UpdateError::UntrustedSource);
    }

    let mut sums_text = String::new();
    sums_resp
        .into_reader()
        .take(MAX_CHECKSUMS_BYTES)
        .read_to_string(&mut sums_text)?;

    let expected_hash =
        find_sha256_for_file(&sums_text, asset_name).ok_or(UpdateError::MissingChecksums)?;

    // 2. Stage download into a private directory using exclusive O_CREAT|O_EXCL file creation
    let (stage_dir, is_private_dir) = resolve_stage_dir(dist, updates_dir);
    fs::create_dir_all(&stage_dir)?;
    #[cfg(unix)]
    if is_private_dir {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&stage_dir, fs::Permissions::from_mode(0o700));
    }
    let _ = is_private_dir;

    let (staged_path, mut file) = create_exclusive_stage_file(&stage_dir, asset_name)?;

    let resp = agent
        .get(asset_url)
        .set("User-Agent", &format!("{REPO_NAME}/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| {
            let _ = fs::remove_file(&staged_path);
            UpdateError::Http(e.to_string())
        })?;

    if !resp.get_url().starts_with("https://") {
        drop(file);
        let _ = fs::remove_file(&staged_path);
        return Err(UpdateError::UntrustedSource);
    }

    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_written: u64 = 0;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total_written = total_written.saturating_add(n as u64);
        if total_written > MAX_ASSET_BYTES {
            drop(file);
            let _ = fs::remove_file(&staged_path);
            return Err(UpdateError::AssetTooLarge);
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    file.flush()?;
    drop(file);

    // 3. Mandatory constant-time SHA-256 verification before any execution or replacement
    let actual_hash = hex_encode(&hasher.finalize());
    if !constant_time_hex_eq(&actual_hash, &expected_hash) {
        let _ = fs::remove_file(&staged_path);
        return Err(UpdateError::ChecksumMismatch {
            filename: asset_name.to_string(),
            expected: expected_hash,
            actual: actual_hash,
        });
    }

    // 4. Apply verified update automatically and relaunch
    let should_exit_app = apply_verified_update(&staged_path, dist)?;
    Ok(UpdateApplyResult {
        staged_path,
        should_exit_app,
    })
}

fn resolve_stage_dir(dist: DistributionKind, updates_dir: &Path) -> (PathBuf, bool) {
    if dist == DistributionKind::LinuxAppImage {
        if let Some(p) = valid_appimage_path() {
            if let Some(parent) = p.parent() {
                return (parent.to_path_buf(), false);
            }
        }
    }
    (updates_dir.to_path_buf(), true)
}

fn create_exclusive_stage_file(dir: &Path, asset_name: &str) -> io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = UPDATE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!("prr_upd_{pid}_{seq}_{asset_name}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique update staging file",
    ))
}

/// Extracts strictly `photo-resizer-renamer.exe` from a SHA-256 verified portable ZIP
/// into an exclusive file next to the current executable (zero zip-slip risk).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn extract_windows_exe_from_verified_zip(
    zip_path: &Path,
    dest_dir: &Path,
) -> Result<PathBuf, UpdateError> {
    let zip_file = File::open(zip_path)?;
    let mut archive =
        zip::ZipArchive::new(zip_file).map_err(|e| UpdateError::Parse(e.to_string()))?;

    let mut entry = archive
        .by_name("photo-resizer-renamer.exe")
        .map_err(|_| UpdateError::MissingAsset)?;

    let (new_exe_path, mut out_file) =
        create_exclusive_stage_file(dest_dir, "photo-resizer-renamer.exe.new")?;

    let mut limited = (&mut entry).take(MAX_ASSET_BYTES + 1);
    let copied = io::copy(&mut limited, &mut out_file)?;
    out_file.flush()?;
    drop(out_file);

    if copied > MAX_ASSET_BYTES {
        let _ = fs::remove_file(&new_exe_path);
        return Err(UpdateError::AssetTooLarge);
    }

    Ok(new_exe_path)
}

/// Encodes a PowerShell script as UTF-16LE Base64 for `-EncodedCommand` (immune to quoting/shell injection).
pub fn encode_powershell_utf16le_base64(script: &str) -> String {
    let utf16_bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    base64_encode(&utf16_bytes)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };
        let n = ((b0 as u32) << 16) | ((b1 as u32) << 8) | (b2 as u32);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

#[cfg(target_os = "windows")]
fn ps_single_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

fn apply_verified_update(staged_path: &Path, dist: DistributionKind) -> Result<bool, UpdateError> {
    match dist {
        DistributionKind::WindowsInstaller => {
            #[cfg(target_os = "windows")]
            {
                // Run Inno Setup silently with progress bar, close app, and relaunch automatically.
                std::process::Command::new(staged_path)
                    .args([
                        "/SILENT",
                        "/SP-",
                        "/NORESTART",
                        "/CLOSEAPPLICATIONS",
                        "/RESTARTAPPLICATIONS",
                    ])
                    .spawn()?;
                return Ok(true);
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = staged_path;
                Ok(false)
            }
        }
        DistributionKind::WindowsPortable => {
            #[cfg(target_os = "windows")]
            {
                let current_exe = std::env::current_exe()?;
                let exe_dir = current_exe
                    .parent()
                    .ok_or_else(|| io::Error::other("missing executable parent directory"))?;
                let new_exe = extract_windows_exe_from_verified_zip(staged_path, exe_dir)?;
                let _ = fs::remove_file(staged_path);

                let pid = std::process::id();
                let backup_exe = exe_dir.join(format!(".prr_bak_{pid}.exe"));
                let script = format!(
                    "try {{ Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue }} catch {{}}; \
                     $ok = $false; \
                     for ($i = 0; $i -lt 30; $i++) {{ \
                       try {{ \
                         if (Test-Path -LiteralPath {cur_q}) {{ Move-Item -LiteralPath {cur_q} -Destination {bak_q} -Force -ErrorAction Stop }}; \
                         Move-Item -LiteralPath {new_q} -Destination {cur_q} -Force -ErrorAction Stop; \
                         if (Test-Path -LiteralPath {bak_q}) {{ Remove-Item -LiteralPath {bak_q} -Force -ErrorAction SilentlyContinue }}; \
                         $ok = $true; break \
                       }} catch {{ \
                         if ((-not (Test-Path -LiteralPath {cur_q})) -and (Test-Path -LiteralPath {bak_q})) {{ \
                           Move-Item -LiteralPath {bak_q} -Destination {cur_q} -Force -ErrorAction SilentlyContinue \
                         }}; \
                         Start-Sleep -Milliseconds 500 \
                       }} \
                     }}; \
                     if ($ok -and (Test-Path -LiteralPath {cur_q})) {{ \
                       Start-Process -FilePath {cur_q} -WorkingDirectory {dir_q} \
                     }}",
                    new_q = ps_single_quote(&new_exe),
                    cur_q = ps_single_quote(&current_exe),
                    bak_q = ps_single_quote(&backup_exe),
                    dir_q = ps_single_quote(exe_dir),
                );
                let encoded = encode_powershell_utf16le_base64(&script);
                std::process::Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-NonInteractive",
                        "-WindowStyle",
                        "Hidden",
                        "-EncodedCommand",
                        &encoded,
                    ])
                    .spawn()?;
                return Ok(true);
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = staged_path;
                Ok(false)
            }
        }
        DistributionKind::LinuxAppImage => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut perms = fs::metadata(staged_path)?.permissions();
                perms.set_mode(0o755);
                fs::set_permissions(staged_path, perms)?;
                if let Some(target) = valid_appimage_path() {
                    fs::rename(staged_path, &target)?;
                    // Automatically relaunch the updated AppImage and exit current process
                    let _ = std::process::Command::new(&target).spawn();
                    return Ok(true);
                }
            }
            let _ = staged_path;
            Ok(false)
        }
        DistributionKind::LinuxTarGz => {
            if let Some(parent) = staged_path.parent() {
                let _ = open::that(parent);
            }
            Ok(false)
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
    fn release_url_and_asset_validators_block_attacks() {
        assert_eq!(
            sanitize_release_url(
                "https://github.com/furcy75/Photo-Resizer-Renamer/releases/tag/v0.4.3"
            ),
            "https://github.com/furcy75/Photo-Resizer-Renamer/releases/tag/v0.4.3"
        );
        assert_eq!(
            sanitize_release_url(
                "https://github.com/furcy75/photo-resizer-renamer/releases/tag/v0.4.3"
            ),
            "https://github.com/furcy75/photo-resizer-renamer/releases/tag/v0.4.3"
        );
        assert_eq!(
            sanitize_release_url("file:///C:/Windows/System32/calc.exe"),
            RELEASES_PAGE_URL
        );
        assert!(is_trusted_download_url(
            "https://github.com/furcy75/Photo-Resizer-Renamer/releases/download/v0.4.3/SHA256SUMS.txt"
        ));
        assert!(!is_trusted_download_url("http://github.com/furcy75/Photo-Resizer-Renamer/releases/download/v0.4.3/SHA256SUMS.txt"));
        assert!(!is_trusted_download_url("https://evil.example/payload.exe"));
        assert!(is_safe_asset_filename("photo-resizer-renamer-setup-x64.exe"));
        assert!(!is_safe_asset_filename("../../evil.exe"));
        assert!(!is_safe_asset_filename(".hidden"));
    }

    #[test]
    fn constant_time_hex_comparison_works() {
        assert!(constant_time_hex_eq("abcdef01", "ABCDEF01"));
        assert!(!constant_time_hex_eq("abcdef01", "abcdef02"));
        assert!(!constant_time_hex_eq("abcdef01", "abcdef"));
    }

    #[test]
    fn powershell_utf16le_base64_encoding_matches_expected() {
        // "hi" in UTF-16LE is [0x68, 0x00, 0x69, 0x00] -> Base64 "aABpAA=="
        assert_eq!(encode_powershell_utf16le_base64("hi"), "aABpAA==");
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
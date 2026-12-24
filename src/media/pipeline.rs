//! Image resizing, EXIF orientation (1–8), format conversion, animated media guard,
//! and atomic batch execution (rename + resize).

use std::fs::{self, File, OpenOptions};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{AnimationDecoder, DynamicImage, ImageFormat, ImageReader, Limits, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Maximum decoded image dimension (prevents decompression bomb OOMs).
const MAX_IMAGE_DIM: u32 = 25_000;
/// Maximum decoded pixel allocation (512 MiB).
const MAX_IMAGE_ALLOC_BYTES: u64 = 512 * 1024 * 1024;

use crate::rename_preview::{PreviewRow, PreviewStatus, RenamePreset, plan_atomic_renames};
use crate::wall_clock::MediaKind;

/// Global workflow presets (any manual tweak switches to `Custom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GlobalPreset {
    /// No resize, `IMG_YYYYMMDD_HHMMSS`, original format, preserve mtime.
    #[default]
    SortFolder,
    /// Max side 1920 px, `YYYYMMDD_HHMMSS`, WebP, quality 82.
    Web,
    /// Max side 1600 px, `IMG_YYYYMMDD_HHMMSS`, JPEG, quality 80.
    Share,
    /// User-customized settings.
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ResizeMode {
    #[default]
    None,
    MaxSide,
    Percentage,
    FitBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OutputFormat {
    #[default]
    Original,
    WebP,
    Jpeg,
    Png,
}

impl OutputFormat {
    pub fn extension_override(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::WebP => Some("webp"),
            Self::Jpeg => Some("jpg"),
            Self::Png => Some("png"),
        }
    }
}

/// Complete image processing configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageProcessConfig {
    pub resize_mode: ResizeMode,
    pub max_side_px: u32,
    pub percentage: u32,
    pub box_width_px: u32,
    pub box_height_px: u32,
    pub no_upscale: bool,
    pub output_format: OutputFormat,
    /// JPEG quality (10..=100).
    pub quality: u8,
    /// Background RGB color used when flattening transparency for JPEG/BMP.
    pub flatten_bg_rgb: [u8; 3],
    /// Keep original file if rewritten file is larger (only when format & dimensions are unchanged).
    pub keep_original_if_larger: bool,
    /// Reapply original file modification time after writing.
    pub preserve_mtime: bool,
}

impl Default for ImageProcessConfig {
    fn default() -> Self {
        Self {
            resize_mode: ResizeMode::None,
            max_side_px: 1920,
            percentage: 50,
            box_width_px: 1920,
            box_height_px: 1080,
            no_upscale: true,
            output_format: OutputFormat::Original,
            quality: 82,
            flatten_bg_rgb: [255, 255, 255],
            keep_original_if_larger: true,
            preserve_mtime: true,
        }
    }
}

impl ImageProcessConfig {
    pub fn is_transform_active(&self) -> bool {
        self.resize_mode != ResizeMode::None || self.output_format != OutputFormat::Original
    }

    pub fn apply_global_preset(preset: GlobalPreset) -> (Self, RenamePreset) {
        match preset {
            GlobalPreset::SortFolder => (
                Self {
                    resize_mode: ResizeMode::None,
                    output_format: OutputFormat::Original,
                    preserve_mtime: true,
                    ..Self::default()
                },
                RenamePreset::CameraImg,
            ),
            GlobalPreset::Web => (
                Self {
                    resize_mode: ResizeMode::MaxSide,
                    max_side_px: 1920,
                    output_format: OutputFormat::WebP,
                    quality: 82,
                    preserve_mtime: false,
                    ..Self::default()
                },
                RenamePreset::Compact,
            ),
            GlobalPreset::Share => (
                Self {
                    resize_mode: ResizeMode::MaxSide,
                    max_side_px: 1600,
                    output_format: OutputFormat::Jpeg,
                    quality: 80,
                    preserve_mtime: false,
                    ..Self::default()
                },
                RenamePreset::CameraImg,
            ),
            GlobalPreset::Custom => (Self::default(), RenamePreset::CameraImg),
        }
    }
}

/// Computes target `(width, height)` preserving aspect ratio and respecting `no_upscale`.
pub fn compute_target_dimensions(w: u32, h: u32, cfg: &ImageProcessConfig) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (w, h);
    }

    let (tw, th) = match cfg.resize_mode {
        ResizeMode::None => return (w, h),
        ResizeMode::MaxSide => {
            let max_side = cfg.max_side_px.max(1);
            let longest = w.max(h);
            if cfg.no_upscale && longest <= max_side {
                return (w, h);
            }
            let scale = max_side as f64 / longest as f64;
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
        ResizeMode::Percentage => {
            let pct = cfg.percentage.clamp(1, 400);
            if cfg.no_upscale && pct >= 100 {
                return (w, h);
            }
            let scale = pct as f64 / 100.0;
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
        ResizeMode::FitBox => {
            let bw = cfg.box_width_px.max(1) as f64;
            let bh = cfg.box_height_px.max(1) as f64;
            let scale = (bw / w as f64).min(bh / h as f64);
            if cfg.no_upscale && scale >= 1.0 {
                return (w, h);
            }
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
    };

    (tw, th)
}

/// Applies EXIF Orientation (1..=8) to pixel data so exported images are always upright.
pub fn apply_exif_orientation(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Returns `true` if the file is an animated GIF or animated WebP (must NEVER be flattened).
pub fn is_animated_image(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "gif" => {
            let Ok(file) = File::open(path) else {
                return false;
            };
            let Ok(decoder) = image::codecs::gif::GifDecoder::new(BufReader::new(file)) else {
                return false;
            };
            decoder.into_frames().take(2).count() > 1
        }
        "webp" => {
            let Ok(file) = File::open(path) else {
                return false;
            };
            let Ok(decoder) = image::codecs::webp::WebPDecoder::new(BufReader::new(file)) else {
                return false;
            };
            decoder.has_animation()
        }
        _ => false,
    }
}

/// Processes a single image (EXIF orientation + SIMD Lanczos3 resize + format encode) into `dst`.
pub fn process_single_image(
    src: &Path,
    dst: &Path,
    orientation: u16,
    cfg: &ImageProcessConfig,
) -> Result<(u64, u64), String> {
    let orig_size = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let orig_mtime = fs::metadata(src)
        .ok()
        .map(|m| filetime::FileTime::from_last_modification_time(&m));

    let mut reader = ImageReader::open(src)
        .map_err(|e| format!("open: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("format: {e}"))?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);

    let img = reader.decode().map_err(|e| format!("decode: {e}"))?;

    let oriented = apply_exif_orientation(img, orientation);
    let (orig_w, orig_h) = (oriented.width(), oriented.height());
    let (new_w, new_h) = compute_target_dimensions(orig_w, orig_h, cfg);

    let final_img = if (new_w, new_h) != (orig_w, orig_h) {
        let src_rgba = oriented.to_rgba8();
        let src_view = Image::from_vec_u8(orig_w, orig_h, src_rgba.into_raw(), PixelType::U8x4)
            .map_err(|e| format!("src buffer: {e}"))?;
        let mut dst_view = Image::new(new_w, new_h, PixelType::U8x4);
        let mut resizer = Resizer::new();
        resizer
            .resize(
                &src_view,
                &mut dst_view,
                &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3)),
            )
            .map_err(|e| format!("resize: {e}"))?;
        let out_rgba = image::RgbaImage::from_raw(new_w, new_h, dst_view.into_vec())
            .ok_or_else(|| "invalid resized buffer".to_string())?;
        DynamicImage::ImageRgba8(out_rgba)
    } else {
        oriented
    };

    let target_format = resolve_image_format(dst, cfg.output_format);
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;

    let (tmp_path, mut out_file) =
        create_exclusive_temp_file(parent, ".prr_enc").map_err(|e| format!("create tmp: {e}"))?;

    {
        match target_format {
            ImageFormat::Jpeg => {
                let rgb = flatten_to_rgb(&final_img, cfg.flatten_bg_rgb);
                let mut enc =
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out_file, cfg.quality);
                enc.encode_image(&DynamicImage::ImageRgb8(rgb))
                    .map_err(|e| {
                        let _ = fs::remove_file(&tmp_path);
                        format!("encode jpeg: {e}")
                    })?;
            }
            ImageFormat::Bmp => {
                let rgb = flatten_to_rgb(&final_img, cfg.flatten_bg_rgb);
                DynamicImage::ImageRgb8(rgb)
                    .write_to(&mut out_file, ImageFormat::Bmp)
                    .map_err(|e| {
                        let _ = fs::remove_file(&tmp_path);
                        format!("encode bmp: {e}")
                    })?;
            }
            fmt => {
                final_img.write_to(&mut out_file, fmt).map_err(|e| {
                    let _ = fs::remove_file(&tmp_path);
                    format!("encode {fmt:?}: {e}")
                })?;
            }
        }
    }
    drop(out_file);

    let new_size = fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0);
    let same_dims_and_format =
        (new_w, new_h) == (orig_w, orig_h) && cfg.output_format == OutputFormat::Original;

    if cfg.keep_original_if_larger && same_dims_and_format && new_size >= orig_size && orig_size > 0
    {
        let _ = fs::remove_file(&tmp_path);
        if src != dst {
            fs::copy(src, dst).map_err(|e| format!("copy fallback: {e}"))?;
        }
        if cfg.preserve_mtime {
            if let Some(mt) = orig_mtime {
                let _ = filetime::set_file_mtime(dst, mt);
            }
        }
        return Ok((orig_size, orig_size));
    }

    atomic_replace(&tmp_path, dst).map_err(|e| format!("replace: {e}"))?;

    if cfg.preserve_mtime {
        if let Some(mt) = orig_mtime {
            let _ = filetime::set_file_mtime(dst, mt);
        }
    }

    Ok((orig_size, new_size))
}

fn flatten_to_rgb(img: &DynamicImage, bg: [u8; 3]) -> RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let a = px[3] as u16;
        let inv = 255 - a;
        let r = ((px[0] as u16 * a + bg[0] as u16 * inv + 127) / 255) as u8;
        let g = ((px[1] as u16 * a + bg[1] as u16 * inv + 127) / 255) as u8;
        let b = ((px[2] as u16 * a + bg[2] as u16 * inv + 127) / 255) as u8;
        rgb.put_pixel(x, y, Rgb([r, g, b]));
    }
    rgb
}

fn resolve_image_format(dst: &Path, output_format: OutputFormat) -> ImageFormat {
    match output_format {
        OutputFormat::WebP => ImageFormat::WebP,
        OutputFormat::Jpeg => ImageFormat::Jpeg,
        OutputFormat::Png => ImageFormat::Png,
        OutputFormat::Original => {
            let ext = dst
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match ext.as_str() {
                "png" => ImageFormat::Png,
                "webp" => ImageFormat::WebP,
                "bmp" => ImageFormat::Bmp,
                "tif" | "tiff" => ImageFormat::Tiff,
                "gif" => ImageFormat::Gif,
                _ => ImageFormat::Jpeg,
            }
        }
    }
}

/// Creates a unique temporary file using `O_CREAT | O_EXCL` (`create_new(true)`)
/// so a pre-existing file or symlink can never be clobbered or followed.
fn create_exclusive_temp_file(dir: &Path, prefix: &str) -> std::io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!("{prefix}_{pid}_{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate unique temp file",
    ))
}

/// Copies `src` to `dst` via an exclusive temporary file (`O_CREAT | O_EXCL`) in `dst`'s
/// directory followed by `atomic_replace`, preventing symlink-following overwrites.
fn atomic_copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let (tmp_path, mut out_file) = create_exclusive_temp_file(parent, ".prr_copy")?;
    let mut in_file = File::open(src)?;
    if let Err(e) = std::io::copy(&mut in_file, &mut out_file) {
        drop(out_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    drop(out_file);
    if let Err(e) = atomic_replace(&tmp_path, dst) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

fn atomic_replace(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        if dst.exists() {
            let parent = dst.parent().unwrap_or_else(|| Path::new("."));
            let pid = std::process::id();
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let backup = parent.join(format!(".prr_bak_{pid}_{seq}.tmp"));
            fs::rename(dst, &backup)?;
            match fs::rename(tmp, dst) {
                Ok(()) => {
                    let _ = fs::remove_file(&backup);
                    Ok(())
                }
                Err(e) => {
                    // Roll back original file if final rename fails
                    let _ = fs::rename(&backup, dst);
                    Err(e)
                }
            }
        } else {
            fs::rename(tmp, dst)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        fs::rename(tmp, dst)
    }
}

/// Returns `true` if `a` and `b` refer to the same file on disk (safe on case-insensitive OSes).
pub fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        if ca == cb {
            return true;
        }
    }
    #[cfg(target_os = "windows")]
    {
        if a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) {
            return true;
        }
    }
    false
}

/// Returns `true` if `output_dir` is equal to or nested inside any source parent directory.
pub fn is_output_inside_any_source(output_dir: &Path, source_files: &[PathBuf]) -> bool {
    let out_canon = fs::canonicalize(output_dir).unwrap_or_else(|_| output_dir.to_path_buf());
    for src in source_files {
        if let Some(parent) = src.parent() {
            let src_canon = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
            if out_canon.starts_with(&src_canon) {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone)]
pub struct BatchItemPlan {
    pub row: PreviewRow,
    pub orientation: u16,
}

#[derive(Debug, Clone, Default)]
pub struct BatchExecutionReport {
    pub ok_count: usize,
    pub skipped_animated: usize,
    pub error_count: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Executes a batch of selected items (rename-only OR resize+rename), either in-place
/// or into a separate output directory, with live progress and cancellation support.
pub fn execute_batch(
    items: &[BatchItemPlan],
    img_cfg: &ImageProcessConfig,
    in_place: bool,
    progress_done: Arc<AtomicUsize>,
    cancel_flag: Arc<AtomicBool>,
) -> BatchExecutionReport {
    let mut report = BatchExecutionReport::default();

    // Fast path: rename-only in-place (no image resize/re-encode needed)
    if !img_cfg.is_transform_active() && in_place {
        let rows: Vec<PreviewRow> = items.iter().map(|i| i.row.clone()).collect();
        let steps = plan_atomic_renames(&rows);
        for step in &steps {
            if cancel_flag.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            match fs::rename(&step.from, &step.to) {
                Ok(()) => {
                    if !step.is_temp_staging {
                        report.ok_count += 1;
                        progress_done.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(e) => {
                    report.error_count += 1;
                    report.errors.push(format!(
                        "{} -> {}: {e}",
                        step.from.display(),
                        step.to.display()
                    ));
                    progress_done.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        return report;
    }

    // Full path: output directory OR image resize/re-encode (with videos & animated images copied/renamed cleanly)
    for item in items {
        if cancel_flag.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        if matches!(item.row.status, PreviewStatus::Skipped(_)) {
            progress_done.fetch_add(1, Ordering::Relaxed);
            continue;
        }

        let src = &item.row.source_path;
        let dst = &item.row.resolved_target_path;

        let is_video = item.row.media_kind == MediaKind::Video;
        let is_anim = !is_video && is_animated_image(src);

        if is_video || is_anim || !img_cfg.is_transform_active() {
            if is_anim && img_cfg.is_transform_active() {
                report.skipped_animated += 1;
            }
            let size = fs::metadata(src).map(|m| m.len()).unwrap_or(0);
            report.bytes_before += size;
            report.bytes_after += size;

            if src != dst {
                if let Some(parent) = dst.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let res = if in_place {
                    fs::rename(src, dst).map(|_| ())
                } else {
                    atomic_copy_file(src, dst)
                };
                match res {
                    Ok(()) => report.ok_count += 1,
                    Err(e) => {
                        report.error_count += 1;
                        report
                            .errors
                            .push(format!("{}: {e}", item.row.original_name));
                    }
                }
            } else {
                report.ok_count += 1;
            }
        } else {
            match process_single_image(src, dst, item.orientation, img_cfg) {
                Ok((before, after)) => {
                    report.bytes_before += before;
                    report.bytes_after += after;
                    report.ok_count += 1;
                    // In-place with format change (e.g. .jpg -> .webp): remove original source
                    // ONLY when it does not refer to the same file (safe on case-insensitive Windows).
                    if in_place && !paths_refer_to_same_file(src, dst) {
                        let _ = fs::remove_file(src);
                    }
                }
                Err(e) => {
                    report.error_count += 1;
                    report
                        .errors
                        .push(format!("{}: {e}", item.row.original_name));
                }
            }
        }

        progress_done.fetch_add(1, Ordering::Relaxed);
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_side_respects_no_upscale() {
        let cfg = ImageProcessConfig {
            resize_mode: ResizeMode::MaxSide,
            max_side_px: 1920,
            no_upscale: true,
            ..Default::default()
        };
        assert_eq!(compute_target_dimensions(4000, 3000, &cfg), (1920, 1440));
        assert_eq!(compute_target_dimensions(800, 600, &cfg), (800, 600));
    }

    #[test]
    fn orientation_6_rotates_90_clockwise_to_portrait() {
        let landscape = DynamicImage::ImageRgba8(image::RgbaImage::new(40, 20));
        let upright = apply_exif_orientation(landscape, 6);
        assert_eq!((upright.width(), upright.height()), (20, 40));
    }

    #[test]
    fn output_dir_inside_source_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let src_dir = tmp.path().join("photos");
        let nested_out = src_dir.join("out");
        let sibling_out = tmp.path().join("export");
        fs::create_dir_all(&nested_out).unwrap();
        fs::create_dir_all(&sibling_out).unwrap();

        let src_file = src_dir.join("IMG_1.jpg");
        fs::write(&src_file, b"x").unwrap();

        assert!(is_output_inside_any_source(&nested_out, &[src_file.clone()]));
        assert!(is_output_inside_any_source(&src_dir, &[src_file.clone()]));
        assert!(!is_output_inside_any_source(&sibling_out, &[src_file]));
    }

    #[test]
    fn exclusive_temp_file_creates_unique_non_colliding_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (p1, _f1) = create_exclusive_temp_file(tmp.path(), ".prr_test").unwrap();
        let (p2, _f2) = create_exclusive_temp_file(tmp.path(), ".prr_test").unwrap();
        assert_ne!(p1, p2);
        assert!(p1.exists() && p2.exists());
    }
}

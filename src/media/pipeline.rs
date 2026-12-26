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
use img_parts::jpeg::Jpeg;
use img_parts::png::Png;
use img_parts::webp::WebP;
use img_parts::{Bytes, ImageEXIF, ImageICC};
use crate::metadata::extract_raw_exif_tiff_bytes;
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
    /// Preserve EXIF & ICC metadata tags when converting/resizing (e.g. HEIC -> JPG).
    pub preserve_metadata: bool,
    /// Automatically convert HEIC/HEIF files to JPEG while leaving other formats untouched.
    pub convert_heic_to_jpg: bool,
    /// Automatically convert PNG files to JPEG while leaving other formats untouched.
    pub convert_png_to_jpg: bool,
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
            preserve_metadata: true,
            convert_heic_to_jpg: false,
            convert_png_to_jpg: false,
        }
    }
}

impl ImageProcessConfig {
    pub fn is_transform_active(&self) -> bool {
        self.resize_mode != ResizeMode::None
            || self.output_format != OutputFormat::Original
            || self.convert_heic_to_jpg
            || self.convert_png_to_jpg
    }

    pub fn should_transform_file(&self, path: &Path) -> bool {
        if self.resize_mode != ResizeMode::None || self.output_format != OutputFormat::Original {
            return true;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if self.convert_heic_to_jpg && matches!(ext.as_str(), "heic" | "heif") {
            return true;
        }
        if self.convert_png_to_jpg && ext == "png" {
            return true;
        }
        false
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

    let raw_exif = if cfg.preserve_metadata {
        extract_raw_exif_tiff_bytes(src).map(|mut buf| {
            reset_tiff_orientation_to_normal(&mut buf);
            buf
        })
    } else {
        None
    };
    let raw_icc = if cfg.preserve_metadata {
        extract_icc_profile(src)
    } else {
        None
    };

    let (img, already_oriented) = decode_image_safe(src)?;

    let oriented = if already_oriented {
        img
    } else {
        apply_exif_orientation(img, orientation)
    };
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

    if cfg.preserve_metadata && (raw_exif.is_some() || raw_icc.is_some()) {
        let _ = inject_metadata_into_file(&tmp_path, target_format, raw_exif.as_deref(), raw_icc.as_deref());
    }

    let new_size = fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0);
    let src_ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let dst_ext = dst.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let same_dims_and_format =
        (new_w, new_h) == (orig_w, orig_h) && cfg.output_format == OutputFormat::Original && src_ext == dst_ext;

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

        if is_video || is_anim || !img_cfg.should_transform_file(src) {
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


fn decode_image_safe(src: &Path) -> Result<(DynamicImage, bool), String> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if matches!(ext.as_str(), "heic" | "heif") {
        let img = decode_heic_via_system_codec(src)?;
        // Windows WIC (HEIF Image Extension) and Linux decoders (heif-convert, magick, ffmpeg)
        // automatically apply HEIF container irot/imir transforms during decode.
        // Skip EXIF orientation when the container already defines a rotation/mirror transform
        // so portrait/rotated HEIC photos are never rotated a second time.
        let already_oriented = heif_has_container_transform(src);
        return Ok((img, already_oriented));
    }

    Ok((decode_standard_image(src)?, false))
}

/// Returns true if a HEIC/HEIF file contains a non-zero irot or an imir box inside
/// meta -> iprp -> ipco, meaning the OS HEIF decoder has already rotated/mirrored the pixels.
pub fn heif_has_container_transform(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    const MAX_META_BYTES: usize = 4 * 1024 * 1024;
    const MAX_BOXES: usize = 512;

    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(file_len) = file.metadata().map(|m| m.len()) else {
        return false;
    };

    let mut pos: u64 = 0;
    let mut hdr = [0u8; 8];
    for _ in 0..MAX_BOXES {
        if pos.checked_add(8).is_none_or(|e| e > file_len) {
            break;
        }
        if file.seek(SeekFrom::Start(pos)).is_err() || file.read_exact(&mut hdr).is_err() {
            break;
        }
        let size32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let kind = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let (box_size, header_len) = if size32 == 1 {
            let mut ext = [0u8; 8];
            if file.read_exact(&mut ext).is_err() {
                break;
            }
            (u64::from_be_bytes(ext), 16u64)
        } else if size32 == 0 {
            (file_len.saturating_sub(pos), 8u64)
        } else {
            (size32, 8u64)
        };
        if box_size < header_len || pos.checked_add(box_size).is_none_or(|e| e > file_len) {
            break;
        }
        if &kind == b"meta" {
            let payload_len = (box_size - header_len) as usize;
            if payload_len >= 4 && payload_len <= MAX_META_BYTES {
                let mut buf = vec![0u8; payload_len];
                if file.read_exact(&mut buf).is_ok() {
                    return meta_payload_has_irot_or_imir(&buf);
                }
            }
            return false;
        }
        pos += box_size;
    }
    false
}

fn meta_payload_has_irot_or_imir(meta_payload: &[u8]) -> bool {
    // meta is a FullBox: 4 bytes version+flags followed by child boxes.
    if meta_payload.len() < 4 {
        return false;
    }
    let mut pos: usize = 4;
    while let Some((kind, body, next_pos)) = next_isobmff_box(meta_payload, pos) {
        if &kind == b"iprp" {
            let mut ipos: usize = 0;
            while let Some((ikind, ibody, inext)) = next_isobmff_box(body, ipos) {
                if &ikind == b"ipco" {
                    let mut ppos: usize = 0;
                    while let Some((pkind, pbody, pnext)) = next_isobmff_box(ibody, ppos) {
                        if &pkind == b"irot" && !pbody.is_empty() && (pbody[0] & 0x03) != 0 {
                            return true;
                        }
                        if &pkind == b"imir" && !pbody.is_empty() {
                            return true;
                        }
                        ppos = pnext;
                    }
                }
                ipos = inext;
            }
        }
        pos = next_pos;
    }
    false
}

fn next_isobmff_box(buf: &[u8], pos: usize) -> Option<([u8; 4], &[u8], usize)> {
    let end_hdr = pos.checked_add(8)?;
    if end_hdr > buf.len() {
        return None;
    }
    let size = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
    let kind = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
    let next_pos = if size == 0 {
        buf.len()
    } else {
        if size < 8 {
            return None;
        }
        pos.checked_add(size)?
    };
    if next_pos > buf.len() {
        return None;
    }
    Some((kind, &buf[end_hdr..next_pos], next_pos))
}

fn decode_standard_image(path: &Path) -> Result<DynamicImage, String> {
    let mut reader = ImageReader::open(path)
        .map_err(|e| format!("open: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("format: {e}"))?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);

    reader.decode().map_err(|e| format!("decode: {e}"))
}

/// Decodes HEIC/HEIF pixels using the OS codec (Windows WIC via PresentationCore)
/// or installed system tools (`heif-convert` / `magick` / `ffmpeg`), into an exclusive temp PNG.
fn decode_heic_via_system_codec(src: &Path) -> Result<DynamicImage, String> {
    let tmp_dir = std::env::temp_dir();
    let (tmp_png, tmp_file) =
        create_exclusive_temp_file(&tmp_dir, ".prr_heic").map_err(|e| format!("tmp: {e}"))?;
    drop(tmp_file);
    let _ = fs::remove_file(&tmp_png);
    let tmp_png_path = tmp_png.with_extension("png");

    #[cfg(target_os = "windows")]
    let decoded_ok = {
        let src_q = src.to_string_lossy().replace('\'', "''");
        let dst_q = tmp_png_path.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName PresentationCore; \
             $fs = [System.IO.File]::OpenRead('{src_q}'); \
             try {{ \
               $dec = [System.Windows.Media.Imaging.BitmapDecoder]::Create($fs, [System.Windows.Media.Imaging.BitmapCreateOptions]::PreservePixelFormat, [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad); \
               $enc = New-Object System.Windows.Media.Imaging.PngBitmapEncoder; \
               $enc.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($dec.Frames[0])); \
               $out = [System.IO.File]::Create('{dst_q}'); \
               try {{ $enc.Save($out) }} finally {{ $out.Dispose() }} \
             }} finally {{ $fs.Dispose() }}"
        );
        let encoded = crate::updater::encode_powershell_utf16le_base64(&ps);
        let status = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-EncodedCommand",
                &encoded,
            ])
            .status();
        status.is_ok_and(|s| s.success()) && tmp_png_path.is_file()
    };

    #[cfg(not(target_os = "windows"))]
    let decoded_ok = {
        let try_tool = |cmd: &str, args: &[&std::ffi::OsStr]| -> bool {
            std::process::Command::new(cmd)
                .args(args)
                .status()
                .is_ok_and(|s| s.success())
                && tmp_png_path.is_file()
        };
        try_tool("heif-convert", &[src.as_os_str(), tmp_png_path.as_os_str()])
            || try_tool("magick", &[src.as_os_str(), tmp_png_path.as_os_str()])
            || try_tool(
                "ffmpeg",
                &[
                    std::ffi::OsStr::new("-y"),
                    std::ffi::OsStr::new("-i"),
                    src.as_os_str(),
                    std::ffi::OsStr::new("-frames:v"),
                    std::ffi::OsStr::new("1"),
                    tmp_png_path.as_os_str(),
                ],
            )
    };

    if !decoded_ok {
        let _ = fs::remove_file(&tmp_png_path);
        return Err(
            "Décodage HEIC indisponible (installez « Extensions d'image HEIF » sur Windows ou `libheif-examples` sur Linux).".to_string(),
        );
    }

    let img_res = decode_standard_image(&tmp_png_path);
    let _ = fs::remove_file(&tmp_png_path);
    img_res
}

fn extract_icc_profile(src: &Path) -> Option<Vec<u8>> {
    let bytes = Bytes::from(fs::read(src).ok()?);
    if let Ok(j) = Jpeg::from_bytes(bytes.clone()) {
        return j.icc_profile().map(|b| b.to_vec());
    }
    if let Ok(p) = Png::from_bytes(bytes.clone()) {
        return p.icc_profile().map(|b| b.to_vec());
    }
    if let Ok(w) = WebP::from_bytes(bytes) {
        return w.icc_profile().map(|b| b.to_vec());
    }
    None
}

fn inject_metadata_into_file(
    path: &Path,
    format: ImageFormat,
    exif_tiff: Option<&[u8]>,
    icc: Option<&[u8]>,
) -> Result<(), String> {
    let bytes = Bytes::from(fs::read(path).map_err(|e| e.to_string())?);
    match format {
        ImageFormat::Jpeg => {
            let mut jpeg = Jpeg::from_bytes(bytes).map_err(|e| e.to_string())?;
            if let Some(ex) = exif_tiff {
                jpeg.set_exif(Some(Bytes::copy_from_slice(ex)));
            }
            if let Some(ic) = icc {
                jpeg.set_icc_profile(Some(Bytes::copy_from_slice(ic)));
            }
            let mut out = File::create(path).map_err(|e| e.to_string())?;
            jpeg.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        ImageFormat::Png => {
            let mut png = Png::from_bytes(bytes).map_err(|e| e.to_string())?;
            if let Some(ex) = exif_tiff {
                png.set_exif(Some(Bytes::copy_from_slice(ex)));
            }
            if let Some(ic) = icc {
                png.set_icc_profile(Some(Bytes::copy_from_slice(ic)));
            }
            let mut out = File::create(path).map_err(|e| e.to_string())?;
            png.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        ImageFormat::WebP => {
            let mut webp = WebP::from_bytes(bytes).map_err(|e| e.to_string())?;
            if let Some(ex) = exif_tiff {
                webp.set_exif(Some(Bytes::copy_from_slice(ex)));
            }
            if let Some(ic) = icc {
                webp.set_icc_profile(Some(Bytes::copy_from_slice(ic)));
            }
            let mut out = File::create(path).map_err(|e| e.to_string())?;
            webp.encoder().write_to(&mut out).map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    Ok(())
}

/// Resets IFD0 `Orientation` (tag `0x0112`) to `1` (Normal) in-place inside a raw TIFF/EXIF buffer
/// without altering any other EXIF tag, GPS coordinate, or MakerNote.
pub fn reset_tiff_orientation_to_normal(tiff: &mut [u8]) {
    if tiff.len() < 8 {
        return;
    }
    let little_endian = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return,
    };
    let read_u16 = |b: &[u8]| -> u16 {
        if little_endian {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }
    };
    let read_u32 = |b: &[u8]| -> u32 {
        if little_endian {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        }
    };

    if read_u16(&tiff[2..4]) != 42 {
        return;
    }
    let ifd0_offset = read_u32(&tiff[4..8]) as usize;
    if ifd0_offset.checked_add(2).is_none_or(|e| e > tiff.len()) {
        return;
    }
    let count = read_u16(&tiff[ifd0_offset..ifd0_offset + 2]) as usize;
    for i in 0..count {
        let entry_off = match ifd0_offset
            .checked_add(2)
            .and_then(|p| p.checked_add(i * 12))
        {
            Some(o) if o.checked_add(12).is_some_and(|e| e <= tiff.len()) => o,
            _ => break,
        };
        let tag = read_u16(&tiff[entry_off..entry_off + 2]);
        let typ = read_u16(&tiff[entry_off + 2..entry_off + 4]);
        // Tag 0x0112 = Orientation, Type 3 = SHORT (u16)
        if tag == 0x0112 && typ == 3 {
            let one = if little_endian {
                1u16.to_le_bytes()
            } else {
                1u16.to_be_bytes()
            };
            tiff[entry_off + 8] = one[0];
            tiff[entry_off + 9] = one[1];
            break;
        }
    }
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

    #[test]
    fn heif_container_transform_detection_avoids_double_rotation() {
        fn wrap_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
            let len = (8 + payload.len()) as u32;
            let mut out = Vec::with_capacity(len as usize);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(payload);
            out
        }
        let make_heic = |prop: Vec<u8>| -> Vec<u8> {
            let ipco = wrap_box(b"ipco", &prop);
            let iprp = wrap_box(b"iprp", &ipco);
            let mut meta_body = vec![0u8; 4];
            meta_body.extend_from_slice(&iprp);
            let meta = wrap_box(b"meta", &meta_body);
            let ftyp = wrap_box(b"ftyp", b"heic\0\0\0\0heic");
            let mut file = ftyp;
            file.extend_from_slice(&meta);
            file
        };

        let tmp = tempfile::tempdir().unwrap();
        let rotated = tmp.path().join("rot.heic");
        fs::write(&rotated, make_heic(wrap_box(b"irot", &[3]))).unwrap();
        assert!(heif_has_container_transform(&rotated));

        let zero_rot = tmp.path().join("zero.heic");
        fs::write(&zero_rot, make_heic(wrap_box(b"irot", &[0]))).unwrap();
        assert!(!heif_has_container_transform(&zero_rot));

        let mirrored = tmp.path().join("mir.heic");
        fs::write(&mirrored, make_heic(wrap_box(b"imir", &[1]))).unwrap();
        assert!(heif_has_container_transform(&mirrored));
    }
}

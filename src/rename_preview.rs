//! Instant in-memory rename preview, deterministic collision resolution, and safe atomic swap planning.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::wall_clock::{
    MediaKind, RawMediaTimestamp, ResolvedTime, TimeResolutionConfig, WallClock,
    resolve_batch_times,
};

/// Built-in filename templates.
///
/// Videos intentionally share the exact same template as photos (no `VID_` prefix by default)
/// so that photos and videos interleave chronologically in file explorers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RenamePreset {
    /// Default: `IMG_YYYYMMDD_HHMMSS` (e.g. `IMG_20260714_184205.jpg`).
    #[default]
    CameraImg,
    /// Google Pixel style in UTC: `PXL_YYYYMMDD_HHMMSSmmm` (e.g. `PXL_20260714_094205412.jpg`).
    PixelPxl,
    /// Google Pixel style in UTC without `PXL_` prefix: `YYYYMMDD_HHMMSSmmm` (e.g. `20260714_094205412.jpg`).
    PixelCompact,
    /// Compact without prefix: `YYYYMMDD_HHMMSS` (e.g. `20260714_184205.jpg`).
    Compact,
    /// Compact without prefix in UTC: `YYYYMMDD_HHMMSS` (e.g. `20260714_094205.jpg`).
    CompactUtc,
    /// Compact with milliseconds in capture-location local time: `YYYYMMDD_HHMMSSmmm` (e.g. `20260714_184205412.jpg`).
    CompactMs,
    /// Readable without forced counter: `YYYY_MM_DD_HH_MM_SS` (e.g. `2026_07_14_18_42_05.jpg`).
    /// Collision suffix (`_1`, `_2`…) is only added when a real collision occurs.
    Readable,
    /// Readable in UTC without forced counter: `YYYY_MM_DD_HH_MM_SS`.
    ReadableUtc,
}

/// Explicit skip reasons surfaced in preview & logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SkipReason {
    PdfExcluded,
    SvgIgnored,
    RawOutOfScope,
    MissingDate,
}

/// Input item whose metadata was already read once off the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewInput {
    pub id: usize,
    pub source_path: PathBuf,
    pub target_dir: PathBuf,
    pub output_extension: String,
    pub raw_timestamp: RawMediaTimestamp,
    pub pre_skip: Option<SkipReason>,
}

/// Status badge for each row in the live preview table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewStatus {
    /// Normal rename (`src != dst`), no collision.
    Rename,
    /// File is already named identically (`src == dst`); no rename and no false collision.
    Unchanged,
    /// Collision detected with another file in the same target directory and resolved via `_1`, `_2`…
    CollisionResolved,
    /// File skipped with an explicit reason.
    Skipped(SkipReason),
}

/// Computed row displayed in the live preview table and consumed by dry-run / execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    pub id: usize,
    pub source_path: PathBuf,
    pub target_dir: PathBuf,
    pub media_kind: MediaKind,
    pub original_name: String,
    pub base_target_name: String,
    pub resolved_target_name: String,
    pub resolved_target_path: PathBuf,
    pub resolved_time: ResolvedTime,
    pub status: PreviewStatus,
}

/// Computes the complete live rename preview purely in memory (zero disk I/O).
///
/// Guarantees:
/// - Deterministic sort by `(target_dir, wall_clock, original_name)` before numbering or collision resolution.
/// - Case-insensitive collision detection per `target_dir` (Windows & Linux consistency).
/// - No `_001` suffix on `CameraImg` / `Compact`; `_1`, `_2`… only on actual collision.
/// - `src == dst` files are marked `PreviewStatus::Unchanged` without false collision.
pub fn build_rename_preview(
    inputs: &[PreviewInput],
    preset: RenamePreset,
    time_config: &TimeResolutionConfig,
) -> Vec<PreviewRow> {
    let raw_timestamps: Vec<RawMediaTimestamp> =
        inputs.iter().map(|i| i.raw_timestamp.clone()).collect();
    let resolved_times = resolve_batch_times(&raw_timestamps, time_config);

    // Pair each input with its resolved time and sort deterministically.
    let mut indexed: Vec<(usize, &PreviewInput, ResolvedTime)> = inputs
        .iter()
        .zip(resolved_times)
        .enumerate()
        .map(|(idx, (input, rt))| (idx, input, rt))
        .collect();

    indexed.sort_by(|(_, a, rt_a), (_, b, rt_b)| {
        let name_a = file_name_string(&a.source_path);
        let name_b = file_name_string(&b.source_path);
        a.target_dir
            .cmp(&b.target_dir)
            .then_with(|| rt_a.wall_clock.cmp(&rt_b.wall_clock))
            .then_with(|| name_a.cmp(&name_b))
            .then_with(|| a.id.cmp(&b.id))
    });

    // Track case-insensitively reserved target filenames per target directory.
    let mut occupied: HashMap<PathBuf, HashSet<String>> = HashMap::new();

    // Pre-pass: compute base names for non-skipped items and reserve any `src == dst`
    // files first so an already-conforming file is never displaced by an earlier-sorting file.
    let mut base_names: Vec<Option<String>> = Vec::with_capacity(indexed.len());
    let mut is_unchanged: Vec<bool> = vec![false; indexed.len()];

    for (pos, (_, input, rt)) in indexed.iter().enumerate() {
        if input.pre_skip.is_some() {
            base_names.push(None);
            continue;
        }
        let Some(wc) = rt.wall_clock else {
            base_names.push(None);
            continue;
        };

        let ext = normalize_extension(&input.output_extension);
        let base_name = match preset {
            RenamePreset::CameraImg => format_with_ext(&format!("IMG_{}", wc.format_compact()), &ext),
            RenamePreset::PixelPxl => {
                let utc_wc = rt.utc_wall_clock().unwrap_or(wc);
                format_with_ext(
                    &format!("PXL_{}{:03}", utc_wc.format_compact(), rt.subsec_ms.min(999)),
                    &ext,
                )
            }
            RenamePreset::PixelCompact => {
                let utc_wc = rt.utc_wall_clock().unwrap_or(wc);
                format_with_ext(
                    &format!("{}{:03}", utc_wc.format_compact(), rt.subsec_ms.min(999)),
                    &ext,
                )
            }
            RenamePreset::Compact => format_with_ext(&wc.format_compact(), &ext),
            RenamePreset::CompactUtc => {
                let utc_wc = rt.utc_wall_clock().unwrap_or(wc);
                format_with_ext(&utc_wc.format_compact(), &ext)
            }
            RenamePreset::CompactMs => format_with_ext(
                &format!("{}{:03}", wc.format_compact(), rt.subsec_ms.min(999)),
                &ext,
            ),
            RenamePreset::Readable => format_with_ext(&wc.format_readable(), &ext),
            RenamePreset::ReadableUtc => {
                let utc_wc = rt.utc_wall_clock().unwrap_or(wc);
                format_with_ext(&utc_wc.format_readable(), &ext)
            }
        };

        let candidate_path = input.target_dir.join(&base_name);
        if candidate_path == input.source_path {
            is_unchanged[pos] = true;
            occupied
                .entry(input.target_dir.clone())
                .or_default()
                .insert(base_name.to_lowercase());
        }
        base_names.push(Some(base_name));
    }

    let mut rows = Vec::with_capacity(indexed.len());

    for (pos, (_, input, rt)) in indexed.into_iter().enumerate() {
        let original_name = file_name_string(&input.source_path);

        if let Some(reason) = input.pre_skip {
            rows.push(PreviewRow {
                id: input.id,
                source_path: input.source_path.clone(),
                target_dir: input.target_dir.clone(),
                media_kind: input.raw_timestamp.media_kind,
                original_name: original_name.clone(),
                base_target_name: original_name.clone(),
                resolved_target_name: original_name,
                resolved_target_path: input.source_path.clone(),
                resolved_time: rt,
                status: PreviewStatus::Skipped(reason),
            });
            continue;
        }

        let Some(base_name) = base_names[pos].clone() else {
            rows.push(PreviewRow {
                id: input.id,
                source_path: input.source_path.clone(),
                target_dir: input.target_dir.clone(),
                media_kind: input.raw_timestamp.media_kind,
                original_name: original_name.clone(),
                base_target_name: original_name.clone(),
                resolved_target_name: original_name,
                resolved_target_path: input.source_path.clone(),
                resolved_time: rt,
                status: PreviewStatus::Skipped(SkipReason::MissingDate),
            });
            continue;
        };

        if is_unchanged[pos] {
            let target_path = input.target_dir.join(&base_name);
            rows.push(PreviewRow {
                id: input.id,
                source_path: input.source_path.clone(),
                target_dir: input.target_dir.clone(),
                media_kind: input.raw_timestamp.media_kind,
                original_name,
                base_target_name: base_name.clone(),
                resolved_target_name: base_name,
                resolved_target_path: target_path,
                resolved_time: rt,
                status: PreviewStatus::Unchanged,
            });
            continue;
        }

        let dir_occupied = occupied.entry(input.target_dir.clone()).or_default();
        let base_key = base_name.to_lowercase();

        let (resolved_name, status) = if !dir_occupied.contains(&base_key) {
            dir_occupied.insert(base_key);
            (base_name.clone(), PreviewStatus::Rename)
        } else {
            let (stem, ext) = split_stem_ext(&base_name);
            let mut suffix: usize = 1;
            let resolved = loop {
                let candidate = format_with_ext(&format!("{stem}_{suffix}"), ext);
                let key = candidate.to_lowercase();
                if !dir_occupied.contains(&key) {
                    dir_occupied.insert(key);
                    break candidate;
                }
                suffix += 1;
            };
            (resolved, PreviewStatus::CollisionResolved)
        };

        let resolved_path = input.target_dir.join(&resolved_name);
        rows.push(PreviewRow {
            id: input.id,
            source_path: input.source_path.clone(),
            target_dir: input.target_dir.clone(),
            media_kind: input.raw_timestamp.media_kind,
            original_name,
            base_target_name: base_name,
            resolved_target_name: resolved_name,
            resolved_target_path: resolved_path,
            resolved_time: rt,
            status,
        });
    }

    rows
}

/// A single atomic filesystem move step (`from -> to`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicRenameStep {
    pub from: PathBuf,
    pub to: PathBuf,
    pub is_temp_staging: bool,
}

/// Plans a collision-free sequence of rename steps for in-place renames, safely handling
/// chains (`A -> B`, `B -> C`) and cycles / swaps (`A -> B`, `B -> A`) via a unique temporary
/// filename in the same directory so no file is ever overwritten.
pub fn plan_atomic_renames(rows: &[PreviewRow]) -> Vec<AtomicRenameStep> {
    let mut pending: Vec<(PathBuf, PathBuf)> = rows
        .iter()
        .filter(|r| matches!(r.status, PreviewStatus::Rename | PreviewStatus::CollisionResolved))
        .filter(|r| r.source_path != r.resolved_target_path)
        .map(|r| (r.source_path.clone(), r.resolved_target_path.clone()))
        .collect();

    let mut steps = Vec::with_capacity(pending.len());
    let mut temp_counter: usize = 0;

    while !pending.is_empty() {
        let active_sources: HashSet<(PathBuf, String)> = pending
            .iter()
            .map(|(src, _)| path_ci_key(src))
            .collect();

        // Find any move whose destination is not currently occupied by another pending source.
        let safe_idx = pending
            .iter()
            .position(|(src, dst)| {
                let dst_key = path_ci_key(dst);
                let src_key = path_ci_key(src);
                // Case-only rename on the same file (src_key == dst_key) is handled via temp staging
                // for full safety on case-insensitive filesystems (Windows/macOS).
                dst_key != src_key && !active_sources.contains(&dst_key)
            });

        if let Some(idx) = safe_idx {
            let (from, to) = pending.remove(idx);
            steps.push(AtomicRenameStep {
                from,
                to,
                is_temp_staging: false,
            });
        } else {
            // Every remaining move is part of a cycle (e.g. A -> B and B -> A) or a case-only rename.
            // Break the cycle by moving the first item to a unique temporary path in the same directory.
            let (src, dst) = pending.remove(0);
            let parent = src.parent().unwrap_or_else(|| Path::new("."));
            let orig_name = file_name_string(&src);
            temp_counter += 1;
            let pid = std::process::id(); let tmp_path = parent.join(format!(".prr_tmp_{pid}_{temp_counter}_{orig_name}"));

            steps.push(AtomicRenameStep {
                from: src,
                to: tmp_path.clone(),
                is_temp_staging: true,
            });
            pending.push((tmp_path, dst));
        }
    }

    steps
}

fn file_name_string(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn path_ci_key(path: &Path) -> (PathBuf, String) {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = file_name_string(path).to_lowercase();
    (parent, name)
}

fn normalize_extension(ext: &str) -> String {
    ext.trim()
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(10)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn format_with_ext(stem: &str, ext: &str) -> String {
    if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

fn split_stem_ext(filename: &str) -> (&str, &str) {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (filename, ""),
    }
}

/// Helper for formatting a `WallClock` directly with a given `RenamePreset`.
pub fn format_stem_for_preset(wc: WallClock, preset: RenamePreset) -> String {
    match preset {
        RenamePreset::CameraImg => format!("IMG_{}", wc.format_compact()),
        RenamePreset::PixelPxl => format!("PXL_{}000", wc.format_compact()),
        RenamePreset::PixelCompact => format!("{}000", wc.format_compact()),
        RenamePreset::Compact | RenamePreset::CompactUtc => wc.format_compact(),
        RenamePreset::CompactMs => format!("{}000", wc.format_compact()),
        RenamePreset::Readable | RenamePreset::ReadableUtc => wc.format_readable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wall_clock::{TravelTimeZone, parse_exif_datetime, parse_offset};
    use jiff::Timestamp;
    use std::str::FromStr;

    fn utc(iso: &str) -> Timestamp {
        Timestamp::from_str(iso).unwrap()
    }

    #[test]
    fn tokyo_photo_and_mp4_interleave_and_toggle_preset_instantly() {
        let dir = PathBuf::from("/trip/tokyo");
        let inputs = vec![
            PreviewInput {
                id: 1,
                source_path: dir.join("DSC04120.JPG"),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: RawMediaTimestamp {
                    media_kind: MediaKind::Image,
                    exif_datetime: parse_exif_datetime("2026:07:14 18:42:05"),
                    exif_is_digitized: false,
                    exif_digitized: None,
                    exif_modified: None,
                    exif_offset_hint: parse_offset("+09:00"),
                    quicktime_wall_clock: None,
                    quicktime_offset_hint: None,
                    mvhd_utc: None,
                    filename_wall_clock: None,
                    subsec_ms: 412,
                    mtime_utc: Some(utc("2026-07-14T09:42:05Z")),
                    created_utc: None,
                },
                pre_skip: None,
            },
            PreviewInput {
                id: 2,
                source_path: dir.join("C0012.MP4"),
                target_dir: dir.clone(),
                output_extension: "mp4".to_string(),
                raw_timestamp: RawMediaTimestamp {
                    media_kind: MediaKind::Video,
                    exif_datetime: None,
                    exif_is_digitized: false,
                    exif_digitized: None,
                    exif_modified: None,
                    exif_offset_hint: None,
                    quicktime_wall_clock: None,
                    quicktime_offset_hint: None,
                    mvhd_utc: Some(utc("2026-07-14T09:42:12Z")),
                    filename_wall_clock: None,
                    subsec_ms: 0,
                    mtime_utc: Some(utc("2026-07-14T09:42:12Z")),
                    created_utc: None,
                },
                pre_skip: None,
            },
        ];

        let cfg = TimeResolutionConfig {
            travel_tz: TravelTimeZone::Iana("Europe/Paris".to_string()),
            ..Default::default()
        };

        // Default preset: IMG_YYYYMMDD_HHMMSS
        let rows_img = build_rename_preview(&inputs, RenamePreset::CameraImg, &cfg);
        assert_eq!(rows_img[0].resolved_target_name, "IMG_20260714_184205.jpg");
        assert_eq!(rows_img[1].resolved_target_name, "IMG_20260714_184212.mp4");
        assert_eq!(rows_img[0].status, PreviewStatus::Rename);
        assert_eq!(rows_img[1].status, PreviewStatus::Rename);

        // Toggle to Compact (no IMG_) without re-reading any files
        let rows_compact = build_rename_preview(&inputs, RenamePreset::Compact, &cfg);
        assert_eq!(rows_compact[0].resolved_target_name, "20260714_184205.jpg");
        assert_eq!(rows_compact[1].resolved_target_name, "20260714_184212.mp4");

        // Toggle to Pixel (PXL_YYYYMMDD_HHMMSSmmm in UTC) without re-reading any files:
        // Tokyo 18:42:05.412+09:00 -> 09:42:05.412 UTC; MP4 mvhd 09:42:12Z -> 09:42:12.000 UTC
        let rows_pxl = build_rename_preview(&inputs, RenamePreset::PixelPxl, &cfg);
        assert_eq!(rows_pxl[0].resolved_target_name, "PXL_20260714_094205412.jpg");
        assert_eq!(rows_pxl[1].resolved_target_name, "PXL_20260714_094212000.mp4");

        // Toggle to Pixel without PXL_ prefix (YYYYMMDD_HHMMSSmmm in UTC)
        let rows_pxl_compact = build_rename_preview(&inputs, RenamePreset::PixelCompact, &cfg);
        assert_eq!(rows_pxl_compact[0].resolved_target_name, "20260714_094205412.jpg");
        assert_eq!(rows_pxl_compact[1].resolved_target_name, "20260714_094212000.mp4");

        // Toggle to CompactMs (YYYYMMDD_HHMMSSmmm in Tokyo capture-location local time, NOT PC time)
        let rows_compact_ms = build_rename_preview(&inputs, RenamePreset::CompactMs, &cfg);
        assert_eq!(rows_compact_ms[0].resolved_target_name, "20260714_184205412.jpg");
        assert_eq!(rows_compact_ms[1].resolved_target_name, "20260714_184212000.mp4");

        // Toggle to CompactUtc and ReadableUtc (exact UTC)
        let rows_compact_utc = build_rename_preview(&inputs, RenamePreset::CompactUtc, &cfg);
        assert_eq!(rows_compact_utc[0].resolved_target_name, "20260714_094205.jpg");
        let rows_readable_utc = build_rename_preview(&inputs, RenamePreset::ReadableUtc, &cfg);
        assert_eq!(rows_readable_utc[0].resolved_target_name, "2026_07_14_09_42_05.jpg");
    }

    #[test]
    fn real_collision_resolved_deterministically_and_unchanged_preserved() {
        let dir = PathBuf::from("/photos");
        let same_exif = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("2026:07:14 18:45:00"),
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: None,
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: None,
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };

        let inputs = vec![
            // Sorts alphabetically BEFORE "IMG_20260714_184500.jpg", but must NOT steal its name!
            PreviewInput {
                id: 1,
                source_path: dir.join("DSC0001.JPG"),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: same_exif.clone(),
                pre_skip: None,
            },
            // Already conforming: src == dst -> must be Unchanged with no false collision
            PreviewInput {
                id: 2,
                source_path: dir.join("IMG_20260714_184500.jpg"),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: same_exif.clone(),
                pre_skip: None,
            },
            PreviewInput {
                id: 3,
                source_path: dir.join("DSC0002.JPG"),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: same_exif,
                pre_skip: None,
            },
        ];

        let rows = build_rename_preview(
            &inputs,
            RenamePreset::CameraImg,
            &TimeResolutionConfig::default(),
        );

        let by_id = |id: usize| rows.iter().find(|r| r.id == id).unwrap();

        assert_eq!(by_id(2).status, PreviewStatus::Unchanged);
        assert_eq!(by_id(2).resolved_target_name, "IMG_20260714_184500.jpg");

        assert_eq!(by_id(1).status, PreviewStatus::CollisionResolved);
        assert_eq!(by_id(1).resolved_target_name, "IMG_20260714_184500_1.jpg");

        assert_eq!(by_id(3).status, PreviewStatus::CollisionResolved);
        assert_eq!(by_id(3).resolved_target_name, "IMG_20260714_184500_2.jpg");
    }

    #[test]
    fn cross_swap_a_to_b_and_b_to_a_preserves_both_files_on_disk() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().to_path_buf();

        let path_a = dir.join("IMG_20260714_100000.jpg");
        let path_b = dir.join("IMG_20260714_100001.jpg");
        std::fs::write(&path_a, b"CONTENT_A").unwrap();
        std::fs::write(&path_b, b"CONTENT_B").unwrap();

        // File A actually has timestamp 10:00:01 (wants B's name)
        // File B actually has timestamp 10:00:00 (wants A's name)
        let inputs = vec![
            PreviewInput {
                id: 1,
                source_path: path_a.clone(),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: RawMediaTimestamp {
                    media_kind: MediaKind::Image,
                    exif_datetime: parse_exif_datetime("2026:07:14 10:00:01"),
                    exif_is_digitized: false,
                    exif_digitized: None,
                    exif_modified: None,
                    exif_offset_hint: None,
                    quicktime_wall_clock: None,
                    quicktime_offset_hint: None,
                    mvhd_utc: None,
                    filename_wall_clock: None,
                    subsec_ms: 0,
                    mtime_utc: None,
                    created_utc: None,
                },
                pre_skip: None,
            },
            PreviewInput {
                id: 2,
                source_path: path_b.clone(),
                target_dir: dir.clone(),
                output_extension: "jpg".to_string(),
                raw_timestamp: RawMediaTimestamp {
                    media_kind: MediaKind::Image,
                    exif_datetime: parse_exif_datetime("2026:07:14 10:00:00"),
                    exif_is_digitized: false,
                    exif_digitized: None,
                    exif_modified: None,
                    exif_offset_hint: None,
                    quicktime_wall_clock: None,
                    quicktime_offset_hint: None,
                    mvhd_utc: None,
                    filename_wall_clock: None,
                    subsec_ms: 0,
                    mtime_utc: None,
                    created_utc: None,
                },
                pre_skip: None,
            },
        ];

        let rows = build_rename_preview(
            &inputs,
            RenamePreset::CameraImg,
            &TimeResolutionConfig::default(),
        );
        let steps = plan_atomic_renames(&rows);

        // Must stage one file to a temp path first (3 total rename steps).
        assert_eq!(steps.len(), 3);
        assert!(steps[0].is_temp_staging);

        for step in &steps {
            std::fs::rename(&step.from, &step.to).expect("rename step succeeds");
        }

        // Verify both files survived intact with swapped contents.
        assert_eq!(std::fs::read(&path_b).unwrap(), b"CONTENT_A");
        assert_eq!(std::fs::read(&path_a).unwrap(), b"CONTENT_B");
    }

    #[test]
    fn extension_sanitization_strips_path_traversal_characters() {
        assert_eq!(normalize_extension("../../evil.jpg"), "eviljpg");
        assert_eq!(normalize_extension(".JPG"), "jpg");
        assert_eq!(normalize_extension("webp/../../x"), "webpx");
    }
}

//! Metadata extraction off the UI thread:
//! - EXIF (`DateTimeOriginal`, `DateTimeDigitized`, `OffsetTimeOriginal`, `Orientation`) via `kamadak-exif`
//! - Lightweight MP4/MOV atom parser (`mvhd` UTC creation_time & `com.apple.quicktime.creationdate`)
//! - Filesystem `mtime` UTC fallback

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use exif::{In, Reader, Tag};
use jiff::Timestamp;

use crate::wall_clock::{
    MediaKind, RawMediaTimestamp, WallClock, parse_exif_datetime, parse_filename_datetime,
    parse_offset, parse_quicktime_creation_date, parse_subsec_ms,
};

/// Seconds between 1904-01-01T00:00:00Z (MP4/QuickTime epoch) and 1970-01-01T00:00:00Z (Unix epoch).
const MP4_EPOCH_OFFSET_SECS: i64 = 2_082_844_800;

/// Metadata extracted once per file.
#[derive(Debug, Clone)]
pub struct ExtractedMetadata {
    pub raw_timestamp: RawMediaTimestamp,
    /// EXIF Orientation tag (1..=8), defaults to 1 (normal).
    pub orientation: u16,
    /// Original file size in bytes.
    pub file_size: u64,
}

/// Reads timestamp, orientation, and size metadata once from disk for a media file.
pub fn read_metadata(path: &Path, media_kind: MediaKind) -> ExtractedMetadata {
    let fs_meta = fs::metadata(path).ok();
    let file_size = fs_meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime_utc = fs_meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|st| Timestamp::try_from(st).ok());
    let created_utc = fs_meta
        .as_ref()
        .and_then(|m| m.created().ok())
        .and_then(|st| Timestamp::try_from(st).ok());

    let filename_wall_clock = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(parse_filename_datetime);

    let mut raw = RawMediaTimestamp {
        media_kind,
        exif_datetime: None,
        exif_is_digitized: false,
        exif_digitized: None,
        exif_modified: None,
        exif_offset_hint: None,
        quicktime_wall_clock: None,
        quicktime_offset_hint: None,
        mvhd_utc: None,
        filename_wall_clock,
        subsec_ms: 0,
        mtime_utc,
        created_utc,
    };
    let mut orientation: u16 = 1;

    match media_kind {
        MediaKind::Image => {
            if let Ok(file) = File::open(path) {
                let mut buf = BufReader::new(file);
                if let Ok(exif_data) = Reader::new().read_from_container(&mut buf) {
                    let dt_orig = exif_string(&exif_data, Tag::DateTimeOriginal)
                        .and_then(|s| parse_exif_datetime(&s));
                    let dt_dig = exif_string(&exif_data, Tag::DateTimeDigitized)
                        .and_then(|s| parse_exif_datetime(&s));
                    let dt_mod = exif_string(&exif_data, Tag::DateTime)
                        .and_then(|s| parse_exif_datetime(&s));

                    raw.exif_digitized = dt_dig;
                    raw.exif_modified = dt_mod;

                    if let Some(orig) = dt_orig {
                        raw.exif_datetime = Some(orig);
                        raw.exif_is_digitized = false;
                    } else if let Some(dig) = dt_dig {
                        raw.exif_datetime = Some(dig);
                        raw.exif_is_digitized = true;
                    } else if let Some(mod_dt) = dt_mod {
                        raw.exif_datetime = Some(mod_dt);
                        raw.exif_is_digitized = false;
                    }

                    raw.exif_offset_hint = exif_string(&exif_data, Tag::OffsetTimeOriginal)
                        .or_else(|| exif_string(&exif_data, Tag::OffsetTimeDigitized))
                        .and_then(|s| parse_offset(&s));

                    if let Some(sub) = exif_string(&exif_data, Tag::SubSecTimeOriginal)
                        .or_else(|| exif_string(&exif_data, Tag::SubSecTimeDigitized))
                    {
                        raw.subsec_ms = parse_subsec_ms(&sub);
                    }

                    if let Some(orient_field) = exif_data.get_field(Tag::Orientation, In::PRIMARY) {
                        if let Some(val) = orient_field.value.get_uint(0) {
                            if (1..=8).contains(&val) {
                                orientation = val as u16;
                            }
                        }
                    }
                }
            }
        }
        MediaKind::Video => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "mp4" | "mov" | "m4v") {
                if let Ok(mut file) = File::open(path) {
                    let mp4_info = parse_mp4_atoms(&mut file);
                    raw.quicktime_wall_clock = mp4_info.quicktime_wc;
                    raw.quicktime_offset_hint = mp4_info.quicktime_offset;
                    raw.mvhd_utc = mp4_info.mvhd_utc;
                }
            }
        }
    }

    ExtractedMetadata {
        raw_timestamp: raw,
        orientation,
        file_size,
    }
}

/// Backward-compatible helper returning only `RawMediaTimestamp`.
pub fn read_raw_timestamp(path: &Path, media_kind: MediaKind) -> RawMediaTimestamp {
    read_metadata(path, media_kind).raw_timestamp
}

fn exif_string(exif_data: &exif::Exif, tag: Tag) -> Option<String> {
    let field = exif_data.get_field(tag, In::PRIMARY)?;
    let s = field.display_value().to_string();
    let cleaned = s.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

#[derive(Default)]
struct Mp4TimeInfo {
    quicktime_wc: Option<WallClock>,
    quicktime_offset: Option<jiff::tz::Offset>,
    mvhd_utc: Option<Timestamp>,
}

/// Lightweight ISO BMFF / QuickTime box walker.
/// Walks top-level boxes looking for `moov`, then inspects `mvhd` and `meta` (`keys` + `ilst`).
fn parse_mp4_atoms<R: Read + Seek>(reader: &mut R) -> Mp4TimeInfo {
    let mut info = Mp4TimeInfo::default();
    let Ok(file_len) = reader.seek(SeekFrom::End(0)) else {
        return info;
    };
    if reader.seek(SeekFrom::Start(0)).is_err() {
        return info;
    }
    walk_boxes(reader, 0, file_len, 0, &mut info);
    info
}

fn walk_boxes<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    depth: u8,
    info: &mut Mp4TimeInfo,
) {
    const MAX_BOX_ITERATIONS: usize = 4096;
    if depth > 5 || start.checked_add(8).is_none_or(|s| s > end) {
        return;
    }

    let mut pos = start;
    let mut iterations = 0usize;
    while pos.checked_add(8).is_some_and(|s| s <= end) && iterations < MAX_BOX_ITERATIONS {
        iterations += 1;
        if reader.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut header = [0u8; 8];
        if reader.read_exact(&mut header).is_err() {
            break;
        }

        let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
        let box_type = &header[4..8];

        let (box_size, header_len) = if size32 == 1 {
            let mut ext = [0u8; 8];
            if reader.read_exact(&mut ext).is_err() {
                break;
            }
            (u64::from_be_bytes(ext), 16u64)
        } else if size32 == 0 {
            (end - pos, 8u64)
        } else {
            (size32, 8u64)
        };

        let Some(content_end) = pos.checked_add(box_size) else {
            break;
        };
        let Some(content_start) = pos.checked_add(header_len) else {
            break;
        };
        if box_size < header_len || content_end > end {
            break;
        }

        match box_type {
            b"moov" | b"udta" => {
                walk_boxes(reader, content_start, content_end, depth + 1, info);
            }
            b"mvhd" => {
                if info.mvhd_utc.is_none() {
                    info.mvhd_utc = parse_mvhd(reader, content_start, content_end);
                }
            }
            b"meta" => {
                if info.quicktime_wc.is_none() {
                    // QuickTime `meta` may be a plain container OR a FullBox (4-byte version/flags).
                    parse_meta_box(reader, content_start, content_end, info);
                }
            }
            _ => {}
        }

        pos = content_end;
    }
}

fn parse_mvhd<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> Option<Timestamp> {
    if end - start < 12 {
        return None;
    }
    reader.seek(SeekFrom::Start(start)).ok()?;
    let mut ver_flags = [0u8; 4];
    reader.read_exact(&mut ver_flags).ok()?;
    let version = ver_flags[0];

    let mp4_secs: u64 = if version == 1 {
        if end - start < 20 {
            return None;
        }
        let mut buf = [0u8; 8];
        reader.read_exact(&mut buf).ok()?;
        u64::from_be_bytes(buf)
    } else {
        let mut buf = [0u8; 4];
        reader.read_exact(&mut buf).ok()?;
        u32::from_be_bytes(buf) as u64
    };

    if mp4_secs == 0 {
        return None;
    }
    let unix_secs = (mp4_secs as i64).checked_sub(MP4_EPOCH_OFFSET_SECS)?;
    // Reject absurd pre-1980 or far-future garbage dates
    if !(315_532_800..=4_102_444_800).contains(&unix_secs) {
        return None;
    }
    Timestamp::from_second(unix_secs).ok()
}

fn parse_meta_box<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    info: &mut Mp4TimeInfo,
) {
    let len = end.saturating_sub(start);
    // Cap metadata buffer at 2 MiB to stay memory-safe on malformed files.
    if len < 16 || len > 2 * 1024 * 1024 {
        return;
    }
    if reader.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let mut data = vec![0u8; len as usize];
    if reader.read_exact(&mut data).is_err() {
        return;
    }

    // Look for `com.apple.quicktime.creationdate` in `keys` and find its 1-based index,
    // then extract the corresponding entry in `ilst`.
    let offset = if data.len() >= 12 && (&data[4..8] == b"hdlr" || &data[4..8] == b"keys") {
        0
    } else {
        4 // FullBox version+flags
    };

    let mut target_key_index: Option<u32> = None;
    let mut ilst_slice: Option<&[u8]> = None;

    let mut pos: usize = offset;
    while pos.checked_add(8).is_some_and(|s| s <= data.len()) {
        let size =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let Some(next_pos) = pos.checked_add(size) else {
            break;
        };
        if size < 8 || next_pos > data.len() {
            break;
        }
        let kind = &data[pos + 4..pos + 8];
        let body = &data[pos + 8..next_pos];

        if kind == b"keys" && body.len() >= 8 {
            let count = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
            let mut kpos = 8usize;
            for idx in 1..=count {
                if kpos.checked_add(8).is_none_or(|s| s > body.len()) {
                    break;
                }
                let ksize = u32::from_be_bytes([
                    body[kpos],
                    body[kpos + 1],
                    body[kpos + 2],
                    body[kpos + 3],
                ]) as usize;
                let Some(next_kpos) = kpos.checked_add(ksize) else {
                    break;
                };
                if ksize < 8 || next_kpos > body.len() {
                    break;
                }
                let key_val = &body[kpos + 8..next_kpos];
                if key_val == b"com.apple.quicktime.creationdate" {
                    target_key_index = Some(idx);
                    break;
                }
                kpos = next_kpos;
            }
        } else if kind == b"ilst" {
            ilst_slice = Some(body);
        }

        pos = next_pos;
    }

    let (Some(key_idx), Some(ilst)) = (target_key_index, ilst_slice) else {
        return;
    };

    let mut ipos = 0usize;
    while ipos.checked_add(8).is_some_and(|s| s <= ilst.len()) {
        let size =
            u32::from_be_bytes([ilst[ipos], ilst[ipos + 1], ilst[ipos + 2], ilst[ipos + 3]])
                as usize;
        let Some(next_ipos) = ipos.checked_add(size) else {
            break;
        };
        if size < 8 || next_ipos > ilst.len() {
            break;
        }
        let item_idx = u32::from_be_bytes([
            ilst[ipos + 4],
            ilst[ipos + 5],
            ilst[ipos + 6],
            ilst[ipos + 7],
        ]);
        if item_idx == key_idx {
            let item_body = &ilst[ipos + 8..next_ipos];
            if item_body.len() >= 16 && &item_body[4..8] == b"data" {
                let dsize = u32::from_be_bytes([
                    item_body[0],
                    item_body[1],
                    item_body[2],
                    item_body[3],
                ]) as usize;
                if dsize >= 16 && dsize <= item_body.len() {
                    if let Ok(s) = std::str::from_utf8(&item_body[16..dsize]) {
                        if let Some((wc, off)) = parse_quicktime_creation_date(s) {
                            info.quicktime_wc = Some(wc);
                            info.quicktime_offset = off;
                            return;
                        }
                    }
                }
            }
        }
        ipos = next_ipos;
    }
}

/// Extracts the raw TIFF/EXIF byte buffer from JPEG, TIFF, PNG, WebP, or HEIC/HEIF containers.
/// Used to preserve all EXIF metadata tags (GPS, camera, lens, dates, offsets, MakerNotes) when
/// converting HEIC -> JPG or resizing/re-encoding images.
pub fn extract_raw_exif_tiff_bytes(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = BufReader::new(file);
    let exif_data = Reader::new().read_from_container(&mut buf).ok()?;
    let raw = exif_data.buf();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_vec())
    }
}
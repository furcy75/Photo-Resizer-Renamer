//! Metadata extraction off the UI thread:
//! - EXIF (`DateTimeOriginal`, `DateTimeDigitized`, `OffsetTimeOriginal`) via `kamadak-exif`
//! - Filesystem `mtime` UTC fallback

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use exif::{In, Reader, Tag};
use jiff::Timestamp;

use crate::wall_clock::{
    MediaKind, RawMediaTimestamp, parse_exif_datetime, parse_offset,
};

/// Reads timestamp metadata once from disk for a media file.
pub fn read_raw_timestamp(path: &Path, media_kind: MediaKind) -> RawMediaTimestamp {
    let mtime_utc = fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|st| Timestamp::try_from(st).ok());

    let mut raw = RawMediaTimestamp {
        media_kind,
        exif_datetime: None,
        exif_is_digitized: false,
        exif_offset_hint: None,
        quicktime_wall_clock: None,
        quicktime_offset_hint: None,
        mvhd_utc: None,
        mtime_utc,
    };

    if media_kind == MediaKind::Image {
        if let Ok(file) = File::open(path) {
            let mut buf = BufReader::new(file);
            if let Ok(exif_data) = Reader::new().read_from_container(&mut buf) {
                if let Some(dt_orig) = exif_string(&exif_data, Tag::DateTimeOriginal)
                    .and_then(|s| parse_exif_datetime(&s))
                {
                    raw.exif_datetime = Some(dt_orig);
                    raw.exif_is_digitized = false;
                } else if let Some(dt_dig) = exif_string(&exif_data, Tag::DateTimeDigitized)
                    .and_then(|s| parse_exif_datetime(&s))
                {
                    raw.exif_datetime = Some(dt_dig);
                    raw.exif_is_digitized = true;
                }

                raw.exif_offset_hint = exif_string(&exif_data, Tag::OffsetTimeOriginal)
                    .or_else(|| exif_string(&exif_data, Tag::OffsetTimeDigitized))
                    .and_then(|s| parse_offset(&s));
            }
        }
    }

    raw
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

//! Media classification, image resizing/compression pipeline, and atomic file writing.
//!
//! v1 scope:
//! - Static images: JPEG, PNG, WebP, BMP, TIFF, GIF (resize, compress, orient, rename)
//! - Animated GIF/WebP: rename only (never silently flattened)
//! - Videos: MP4, MOV, MKV, AVI, WebM (rename only, never re-encoded)
//! - Excluded: PDF (redirect to ExifCleaner), SVG (skipped with reason), Camera RAW (out of v1)

pub mod pipeline;

use std::path::Path;

use crate::rename_preview::SkipReason;
use crate::wall_clock::MediaKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassifiedMedia {
    Image,
    Video,
    Skipped(SkipReason),
    Unsupported,
}

/// Classifies a file path by its extension according to the v1 media scope.
pub fn classify_extension(path: &Path) -> ClassifiedMedia {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return ClassifiedMedia::Unsupported;
    };

    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "heic" | "heif" => ClassifiedMedia::Image,
        "mp4" | "mov" | "mkv" | "avi" | "webm" => ClassifiedMedia::Video,
        "pdf" => ClassifiedMedia::Skipped(SkipReason::PdfExcluded),
        "svg" => ClassifiedMedia::Skipped(SkipReason::SvgIgnored),
        "cr2" | "cr3" | "nef" | "nrw" | "arw" | "dng" | "orf" | "rw2" | "raf" | "pef" => {
            ClassifiedMedia::Skipped(SkipReason::RawOutOfScope)
        }
        _ => ClassifiedMedia::Unsupported,
    }
}

impl ClassifiedMedia {
    pub fn media_kind(self) -> Option<MediaKind> {
        match self {
            Self::Image => Some(MediaKind::Image),
            Self::Video => Some(MediaKind::Video),
            Self::Skipped(_) | Self::Unsupported => None,
        }
    }
}

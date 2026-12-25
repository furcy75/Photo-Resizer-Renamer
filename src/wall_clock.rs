//! Capture-location civil date/time (`WallClock`) resolution.
//!
//! # Strict invariant
//! This module NEVER queries the host computer's local timezone (no `TimeZone::system()`,
//! no `Zoned::now()`). A photo taken in Tokyo at `18:42:05` always produces `18:42:05`,
//! regardless of whether the user's PC is configured for `Europe/Paris`, `America/New_York`,
//! or `UTC`.

use std::fmt;

use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};

/// Default proximity window (± 24 hours) used to infer an offset for UTC-only
/// MP4/MOV `mvhd` timestamps from nearby offset-bearing photos or videos.
pub const DEFAULT_PROXIMITY_WINDOW_SECS: i64 = 24 * 60 * 60;

/// High-level media category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaKind {
    Image,
    Video,
}

/// Civil wall-clock date and time at the capture location (no PC timezone attached).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WallClock(DateTime);

impl WallClock {
    /// Creates a new `WallClock` from civil date/time components.
    pub fn new(
        year: i16,
        month: i8,
        day: i8,
        hour: i8,
        minute: i8,
        second: i8,
    ) -> Result<Self, jiff::Error> {
        DateTime::new(year, month, day, hour, minute, second, 0).map(Self)
    }

    /// Wraps a `jiff::civil::DateTime` (truncating subsecond precision to seconds).
    pub fn from_datetime(dt: DateTime) -> Self {
        Self(
            DateTime::new(
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second(),
                0,
            )
            .expect("valid DateTime components"),
        )
    }

    pub fn datetime(self) -> DateTime {
        self.0
    }

    pub fn year(self) -> i16 {
        self.0.year()
    }

    pub fn month(self) -> i8 {
        self.0.month()
    }

    pub fn day(self) -> i8 {
        self.0.day()
    }

    pub fn hour(self) -> i8 {
        self.0.hour()
    }

    pub fn minute(self) -> i8 {
        self.0.minute()
    }

    pub fn second(self) -> i8 {
        self.0.second()
    }

    /// Shifts this wall clock by a whole number of hours (positive or negative).
    pub fn shift_hours(self, hours: i32) -> Self {
        if hours == 0 {
            return self;
        }
        let span = Span::new().hours(hours as i64);
        self.0
            .checked_add(span)
            .map(Self)
            .unwrap_or(self)
    }

    /// Formats as `YYYYMMDD_HHMMSS` (compact format).
    pub fn format_compact(self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            self.year(),
            self.month(),
            self.day(),
            self.hour(),
            self.minute(),
            self.second(),
        )
    }

    /// Formats as `YYYY_MM_DD_HH_MM_SS` (readable format using underscores only).
    pub fn format_readable(self) -> String {
        format!(
            "{:04}_{:02}_{:02}_{:02}_{:02}_{:02}",
            self.year(),
            self.month(),
            self.day(),
            self.hour(),
            self.minute(),
            self.second(),
        )
    }
}

impl fmt::Display for WallClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year(),
            self.month(),
            self.day(),
            self.hour(),
            self.minute(),
            self.second(),
        )
    }
}

/// Origin of the resolved timestamp (displayed as a badge in live preview & dry-run).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateSource {
    ExifDateTimeOriginal,
    ExifDateTimeDigitized,
    ExifDateTime,
    QuickTimeCreationDate,
    Mp4MvhdUtc,
    Mp4MvhdLocal,
    Filename,
    Mtime,
    FileCreated,
    None,
}

impl DateSource {
    pub fn badge(self) -> &'static str {
        match self {
            Self::ExifDateTimeOriginal | Self::ExifDateTimeDigitized | Self::ExifDateTime => "EXIF",
            Self::QuickTimeCreationDate => "QuickTime",
            Self::Mp4MvhdUtc | Self::Mp4MvhdLocal => "mvhd",
            Self::Filename => "Nom",
            Self::Mtime => "mtime",
            Self::FileCreated => "ctime",
            Self::None => "—",
        }
    }
}

/// Controls which date field(s) are preferred when building target filenames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DateSourcePreference {
    /// Automatic priority: EXIF -> QuickTime -> MP4 mvhd -> mtime.
    #[default]
    Auto,
    /// EXIF `DateTimeOriginal` (capture date).
    ExifOriginal,
    /// EXIF `DateTimeDigitized`.
    ExifDigitized,
    /// EXIF `DateTime` (IFD0 modification date).
    ExifModified,
    /// Video QuickTime `com.apple.quicktime.creationdate`.
    QuickTime,
    /// Video MP4/MOV `mvhd` atom.
    Mp4Mvhd,
    /// Date extracted from the original filename.
    FilenameDate,
    /// Filesystem modification date (`mtime`).
    FileMtime,
    /// Filesystem creation date (`created` / birth time).
    FileCreated,
}

/// Explains how the offset applied to a UTC timestamp (or recorded as a hint) was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OffsetSource {
    /// Offset was embedded in metadata (EXIF `OffsetTimeOriginal` or QuickTime ISO-8601).
    Embedded,
    /// Offset was inferred from the closest timestamped photo/video within the proximity window.
    ProximityInferred { delta_seconds: u64 },
    /// Offset came from the user-selected Travel TimeZone (IANA or fixed UTC offset).
    TravelTimeZone,
    /// No offset was applied (e.g. EXIF without offset, or mvhd treated as already local).
    None,
}

/// User-selected fallback timezone for UTC-only media (`mvhd` without nearby anchor, or `mtime`).
///
/// Defaults to `Utc`, NEVER the host PC's timezone.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TravelTimeZone {
    /// IANA timezone name (e.g. `"Asia/Tokyo"`, `"Europe/Paris"`).
    Iana(String),
    /// Fixed offset from UTC in seconds (e.g. `+9 * 3600` for `UTC+9`).
    FixedOffsetSeconds(i32),
    /// Explicit UTC fallback.
    #[default]
    Utc,
}

impl TravelTimeZone {
    /// Resolves this setting to a `jiff::tz::TimeZone`.
    /// Falls back to `TimeZone::UTC` if an IANA name or offset is invalid.
    pub fn to_jiff_tz(&self) -> TimeZone {
        match self {
            Self::Iana(name) => TimeZone::get(name).unwrap_or(TimeZone::UTC),
            Self::FixedOffsetSeconds(secs) => Offset::from_seconds(*secs)
                .map(TimeZone::fixed)
                .unwrap_or(TimeZone::UTC),
            Self::Utc => TimeZone::UTC,
        }
    }
}

/// Configuration controlling how timestamps are resolved in memory for a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeResolutionConfig {
    /// Preferred date source field.
    pub date_source_pref: DateSourcePreference,
    /// When true and a specific field is missing on a file, fall back to automatic priority.
    pub date_source_fallback: bool,
    /// Fallback timezone when no proximity anchor exists (and always for `mtime`).
    pub travel_tz: TravelTimeZone,
    /// When `true`, MP4/MOV `mvhd.creation_time` is treated as already written in local wall-clock
    /// time by the camera (some action cams / older cameras violate the MP4 UTC spec).
    pub mvhd_is_already_local: bool,
    /// Manual ±hours shift applied ONLY to photos that have no embedded `OffsetTimeOriginal`
    /// (e.g. a DSLR whose clock was left on home timezone).
    pub photo_no_offset_shift_hours: i32,
    /// Manual ±hours shift applied to videos.
    pub video_shift_hours: i32,
    /// Maximum distance in seconds to borrow an offset from a nearby photo/video (default ±24h).
    pub proximity_window_secs: i64,
}

impl Default for TimeResolutionConfig {
    fn default() -> Self {
        Self {
            date_source_pref: DateSourcePreference::Auto,
            date_source_fallback: true,
            travel_tz: TravelTimeZone::Utc,
            mvhd_is_already_local: false,
            photo_no_offset_shift_hours: 0,
            video_shift_hours: 0,
            proximity_window_secs: DEFAULT_PROXIMITY_WINDOW_SECS,
        }
    }
}

/// Metadata extracted once per file off the UI thread.
/// Changing presets, travel timezone, or ±h shifts recomputes everything from this struct
/// without touching the filesystem again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMediaTimestamp {
    pub media_kind: MediaKind,
    /// EXIF `DateTimeOriginal` (preferred) or `DateTimeDigitized`.
    pub exif_datetime: Option<WallClock>,
    /// `true` if `exif_datetime` came from `DateTimeDigitized` rather than `DateTimeOriginal`.
    pub exif_is_digitized: bool,
    /// EXIF `DateTimeDigitized` stored separately for explicit field selection.
    pub exif_digitized: Option<WallClock>,
    /// EXIF `DateTime` (IFD0 modification date) stored separately for explicit field selection.
    pub exif_modified: Option<WallClock>,
    /// EXIF `OffsetTimeOriginal` (or `OffsetTimeDigitized`).
    /// Never used to reconvert `exif_datetime`; only used as a timezone hint & proximity anchor.
    pub exif_offset_hint: Option<Offset>,
    /// QuickTime `com.apple.quicktime.creationdate` civil components kept as-is.
    pub quicktime_wall_clock: Option<WallClock>,
    /// Offset embedded in `com.apple.quicktime.creationdate` (used as proximity anchor).
    pub quicktime_offset_hint: Option<Offset>,
    /// MP4/MOV `mvhd.creation_time` stored as UTC timestamp.
    pub mvhd_utc: Option<Timestamp>,
    /// Date/time extracted directly from the original filename (if present).
    pub filename_wall_clock: Option<WallClock>,
    /// Subsecond milliseconds (0..=999) from EXIF `SubSecTimeOriginal` or Pixel filename.
    pub subsec_ms: u16,
    /// Filesystem modification time (`mtime`) as UTC timestamp.
    pub mtime_utc: Option<Timestamp>,
    /// Filesystem creation time (`created` / birth time) as UTC timestamp.
    pub created_utc: Option<Timestamp>,
}

impl RawMediaTimestamp {
    /// Returns `(utc_instant, offset)` if this file can serve as a timezone anchor
    /// for proximity inference.
    pub fn offset_anchor(&self) -> Option<(Timestamp, Offset)> {
        if let (Some(wc), Some(offset)) = (self.exif_datetime, self.exif_offset_hint) {
            if let Ok(ts) = offset.to_timestamp(wc.datetime()) {
                return Some((ts, offset));
            }
        }
        if let (Some(wc), Some(offset)) = (self.quicktime_wall_clock, self.quicktime_offset_hint) {
            if let Ok(ts) = offset.to_timestamp(wc.datetime()) {
                return Some((ts, offset));
            }
        }
        None
    }
}

/// Final resolved timestamp for a single media item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTime {
    pub wall_clock: Option<WallClock>,
    /// Subsecond milliseconds (0..=999), used by Pixel `PXL_YYYYMMDD_HHMMSSmmm` format.
    pub subsec_ms: u16,
    pub source: DateSource,
    pub applied_offset: Option<Offset>,
    pub offset_source: OffsetSource,
    pub manual_shift_hours: i32,
}

impl ResolvedTime {
    /// Returns the UTC civil date/time for Pixel UTC nomenclature (`PXL_YYYYMMDD_HHMMSSmmm`).
    /// Converts `wall_clock` back to UTC using `applied_offset` when known (never queries PC timezone).
    pub fn utc_wall_clock(&self) -> Option<WallClock> {
        let wc = self.wall_clock?;
        if let Some(offset) = self.applied_offset {
            if let Ok(ts) = offset.to_timestamp(wc.datetime()) {
                return Some(WallClock::from_datetime(Offset::UTC.to_datetime(ts)));
            }
        }
        Some(wc)
    }
}

/// Formats an `Offset` as `+09:00`, `-05:00`, `+05:30`, or `+00:00`.
pub fn format_offset(offset: Offset) -> String {
    let total_secs = offset.seconds();
    let sign = if total_secs < 0 { '-' } else { '+' };
    let abs_secs = total_secs.unsigned_abs();
    let hours = abs_secs / 3600;
    let minutes = (abs_secs % 3600) / 60;
    format!("{sign}{hours:02}:{minutes:02}")
}

/// Resolves wall-clock timestamps for an entire batch of media items in memory.
///
/// 1. Collects all offset anchors (`OffsetTimeOriginal` and QuickTime `creationdate` offsets).
/// 2. Resolves each item according to the CDC priority table:
///    - EXIF `DateTimeOriginal` / `DateTimeDigitized`: kept as-is (never reconverted).
///    - QuickTime `com.apple.quicktime.creationdate`: civil components kept as-is.
///    - MP4/MOV `mvhd` UTC: borrows the nearest anchor offset within `±proximity_window_secs`,
///      otherwise applies `config.travel_tz` (unless `mvhd_is_already_local` is set).
///    - `mtime` fallback: applies `config.travel_tz` and marks `DateSource::Mtime`.
/// 3. Applies manual ±hours shifts (photos without offset vs. videos).
pub fn resolve_batch_times(
    items: &[RawMediaTimestamp],
    config: &TimeResolutionConfig,
) -> Vec<ResolvedTime> {
    let mut anchors: Vec<(Timestamp, Offset)> = items
        .iter()
        .filter_map(RawMediaTimestamp::offset_anchor)
        .collect();
    anchors.sort_by_key(|(ts, _)| *ts);

    let travel_tz = config.travel_tz.to_jiff_tz();
    let window = config.proximity_window_secs.unsigned_abs();

    items
        .iter()
        .map(|item| resolve_single(item, &anchors, &travel_tz, window, config))
        .collect()
}

fn resolve_single(
    item: &RawMediaTimestamp,
    anchors: &[(Timestamp, Offset)],
    travel_tz: &TimeZone,
    proximity_window_secs: u64,
    config: &TimeResolutionConfig,
) -> ResolvedTime {
    let mut resolved = resolve_single_inner(item, anchors, travel_tz, proximity_window_secs, config);
    resolved.subsec_ms = item.subsec_ms.min(999);
    resolved
}

fn resolve_single_inner(
    item: &RawMediaTimestamp,
    anchors: &[(Timestamp, Offset)],
    travel_tz: &TimeZone,
    proximity_window_secs: u64,
    config: &TimeResolutionConfig,
) -> ResolvedTime {
    let manual_shift = match item.media_kind {
        MediaKind::Image => config.photo_no_offset_shift_hours,
        MediaKind::Video => config.video_shift_hours,
    };

    // Explicit single-field selection with optional fallback to Auto cascade
    if config.date_source_pref != DateSourcePreference::Auto {
        let explicit = match config.date_source_pref {
            DateSourcePreference::Auto => None,
            DateSourcePreference::ExifOriginal => {
                if !item.exif_is_digitized {
                    item.exif_datetime.map(|wc| {
                        let shift = if item.media_kind == MediaKind::Image && item.exif_offset_hint.is_none() {
                            config.photo_no_offset_shift_hours
                        } else {
                            0
                        };
                        ResolvedTime {
                            wall_clock: Some(wc.shift_hours(shift)),
                            subsec_ms: 0,
                            source: DateSource::ExifDateTimeOriginal,
                            applied_offset: item.exif_offset_hint,
                            offset_source: if item.exif_offset_hint.is_some() { OffsetSource::Embedded } else { OffsetSource::None },
                            manual_shift_hours: shift,
                        }
                    })
                } else {
                    None
                }
            }
            DateSourcePreference::ExifDigitized => {
                item.exif_digitized
                    .or_else(|| if item.exif_is_digitized { item.exif_datetime } else { None })
                    .map(|wc| ResolvedTime {
                        wall_clock: Some(wc.shift_hours(manual_shift)),
                        subsec_ms: 0,
                        source: DateSource::ExifDateTimeDigitized,
                        applied_offset: item.exif_offset_hint,
                        offset_source: if item.exif_offset_hint.is_some() { OffsetSource::Embedded } else { OffsetSource::None },
                        manual_shift_hours: manual_shift,
                    })
            }
            DateSourcePreference::ExifModified => item.exif_modified.map(|wc| ResolvedTime {
                wall_clock: Some(wc.shift_hours(manual_shift)),
                subsec_ms: 0,
                source: DateSource::ExifDateTime,
                applied_offset: item.exif_offset_hint,
                offset_source: if item.exif_offset_hint.is_some() { OffsetSource::Embedded } else { OffsetSource::None },
                manual_shift_hours: manual_shift,
            }),
            DateSourcePreference::QuickTime => item.quicktime_wall_clock.map(|wc| ResolvedTime {
                wall_clock: Some(wc.shift_hours(manual_shift)),
                subsec_ms: 0,
                source: DateSource::QuickTimeCreationDate,
                applied_offset: item.quicktime_offset_hint,
                offset_source: if item.quicktime_offset_hint.is_some() { OffsetSource::Embedded } else { OffsetSource::None },
                manual_shift_hours: manual_shift,
            }),
            DateSourcePreference::Mp4Mvhd => item.mvhd_utc.map(|mvhd_utc| {
                if config.mvhd_is_already_local {
                    let wc = WallClock::from_datetime(Offset::UTC.to_datetime(mvhd_utc));
                    ResolvedTime {
                        wall_clock: Some(wc.shift_hours(manual_shift)),
                        subsec_ms: 0,
                        source: DateSource::Mp4MvhdLocal,
                        applied_offset: None,
                        offset_source: OffsetSource::None,
                        manual_shift_hours: manual_shift,
                    }
                } else if let Some((offset, delta_seconds)) =
                    find_nearest_anchor(mvhd_utc, anchors, proximity_window_secs)
                {
                    let wc = WallClock::from_datetime(offset.to_datetime(mvhd_utc));
                    ResolvedTime {
                        wall_clock: Some(wc.shift_hours(manual_shift)),
                        subsec_ms: 0,
                        source: DateSource::Mp4MvhdUtc,
                        applied_offset: Some(offset),
                        offset_source: OffsetSource::ProximityInferred { delta_seconds },
                        manual_shift_hours: manual_shift,
                    }
                } else {
                    let zoned = mvhd_utc.to_zoned(travel_tz.clone());
                    let wc = WallClock::from_datetime(zoned.datetime());
                    ResolvedTime {
                        wall_clock: Some(wc.shift_hours(manual_shift)),
                        subsec_ms: 0,
                        source: DateSource::Mp4MvhdUtc,
                        applied_offset: Some(zoned.offset()),
                        offset_source: OffsetSource::TravelTimeZone,
                        manual_shift_hours: manual_shift,
                    }
                }
            }),
            DateSourcePreference::FilenameDate => item.filename_wall_clock.map(|wc| ResolvedTime {
                wall_clock: Some(wc.shift_hours(manual_shift)),
                subsec_ms: 0,
                source: DateSource::Filename,
                applied_offset: None,
                offset_source: OffsetSource::None,
                manual_shift_hours: manual_shift,
            }),
            DateSourcePreference::FileMtime => item.mtime_utc.map(|mtime_utc| {
                let zoned = mtime_utc.to_zoned(travel_tz.clone());
                let wc = WallClock::from_datetime(zoned.datetime());
                ResolvedTime {
                    wall_clock: Some(wc.shift_hours(manual_shift)),
                    subsec_ms: 0,
                    source: DateSource::Mtime,
                    applied_offset: Some(zoned.offset()),
                    offset_source: OffsetSource::TravelTimeZone,
                    manual_shift_hours: manual_shift,
                }
            }),
            DateSourcePreference::FileCreated => item.created_utc.map(|created_utc| {
                let zoned = created_utc.to_zoned(travel_tz.clone());
                let wc = WallClock::from_datetime(zoned.datetime());
                ResolvedTime {
                    wall_clock: Some(wc.shift_hours(manual_shift)),
                    subsec_ms: 0,
                    source: DateSource::FileCreated,
                    applied_offset: Some(zoned.offset()),
                    offset_source: OffsetSource::TravelTimeZone,
                    manual_shift_hours: manual_shift,
                }
            }),
        };

        if let Some(res) = explicit {
            return res;
        }
        if !config.date_source_fallback {
            return ResolvedTime {
                wall_clock: None,
                subsec_ms: 0,
                source: DateSource::None,
                applied_offset: None,
                offset_source: OffsetSource::None,
                manual_shift_hours: 0,
            };
        }
    }

    // 1. Photo EXIF (DateTimeOriginal, then DateTimeDigitized) — read as-is, never reconverted.
    if let Some(wc) = item.exif_datetime {
        let source = if item.exif_is_digitized {
            DateSource::ExifDateTimeDigitized
        } else {
            DateSource::ExifDateTimeOriginal
        };
        let shift = if item.media_kind == MediaKind::Image && item.exif_offset_hint.is_none() {
            config.photo_no_offset_shift_hours
        } else {
            0
        };
        let offset_source = if item.exif_offset_hint.is_some() {
            OffsetSource::Embedded
        } else {
            OffsetSource::None
        };
        return ResolvedTime {
            wall_clock: Some(wc.shift_hours(shift)),
            subsec_ms: 0,
            source,
            applied_offset: item.exif_offset_hint,
            offset_source,
            manual_shift_hours: shift,
        };
    }

    // 2. QuickTime com.apple.quicktime.creationdate — keep displayed civil components as-is.
    if let Some(wc) = item.quicktime_wall_clock {
        let shift = if item.media_kind == MediaKind::Video {
            config.video_shift_hours
        } else {
            0
        };
        let offset_source = if item.quicktime_offset_hint.is_some() {
            OffsetSource::Embedded
        } else {
            OffsetSource::None
        };
        return ResolvedTime {
            wall_clock: Some(wc.shift_hours(shift)),
            subsec_ms: 0,
            source: DateSource::QuickTimeCreationDate,
            applied_offset: item.quicktime_offset_hint,
            offset_source,
            manual_shift_hours: shift,
        };
    }

    // 3. MP4/MOV mvhd (creation_time)
    if let Some(mvhd_utc) = item.mvhd_utc {
        let shift = if item.media_kind == MediaKind::Video {
            config.video_shift_hours
        } else {
            0
        };

        if config.mvhd_is_already_local {
            let wc = WallClock::from_datetime(Offset::UTC.to_datetime(mvhd_utc));
            return ResolvedTime {
                wall_clock: Some(wc.shift_hours(shift)),
                subsec_ms: 0,
                source: DateSource::Mp4MvhdLocal,
                applied_offset: None,
                offset_source: OffsetSource::None,
                manual_shift_hours: shift,
            };
        }

        if let Some((offset, delta_seconds)) =
            find_nearest_anchor(mvhd_utc, anchors, proximity_window_secs)
        {
            let wc = WallClock::from_datetime(offset.to_datetime(mvhd_utc));
            return ResolvedTime {
                wall_clock: Some(wc.shift_hours(shift)),
                subsec_ms: 0,
                source: DateSource::Mp4MvhdUtc,
                applied_offset: Some(offset),
                offset_source: OffsetSource::ProximityInferred { delta_seconds },
                manual_shift_hours: shift,
            };
        }

        let zoned = mvhd_utc.to_zoned(travel_tz.clone());
        let wc = WallClock::from_datetime(zoned.datetime());
        return ResolvedTime {
            wall_clock: Some(wc.shift_hours(shift)),
            subsec_ms: 0,
            source: DateSource::Mp4MvhdUtc,
            applied_offset: Some(zoned.offset()),
            offset_source: OffsetSource::TravelTimeZone,
            manual_shift_hours: shift,
        };
    }

    // 4. Fallback: filesystem mtime (always uses travel_tz, never PC timezone)
    if let Some(mtime_utc) = item.mtime_utc {
        let zoned = mtime_utc.to_zoned(travel_tz.clone());
        let wc = WallClock::from_datetime(zoned.datetime());
        let shift = match item.media_kind {
            MediaKind::Image => config.photo_no_offset_shift_hours,
            MediaKind::Video => config.video_shift_hours,
        };
        return ResolvedTime {
            wall_clock: Some(wc.shift_hours(shift)),
            subsec_ms: 0,
            source: DateSource::Mtime,
            applied_offset: Some(zoned.offset()),
            offset_source: OffsetSource::TravelTimeZone,
            manual_shift_hours: shift,
        };
    }

    ResolvedTime {
        wall_clock: None,
        subsec_ms: 0,
        source: DateSource::None,
        applied_offset: None,
        offset_source: OffsetSource::None,
        manual_shift_hours: 0,
    }
}

/// Binary-searches sorted anchors to find the closest offset within `max_window_secs`.
fn find_nearest_anchor(
    target: Timestamp,
    anchors: &[(Timestamp, Offset)],
    max_window_secs: u64,
) -> Option<(Offset, u64)> {
    if anchors.is_empty() {
        return None;
    }

    let idx = anchors.partition_point(|(ts, _)| *ts < target);
    let mut best: Option<(Offset, u64)> = None;

    for candidate_idx in [idx.checked_sub(1), Some(idx)].into_iter().flatten() {
        if let Some((anchor_ts, offset)) = anchors.get(candidate_idx) {
            let delta = anchor_ts.as_second().abs_diff(target.as_second());
            if delta <= max_window_secs {
                match best {
                    None => best = Some((*offset, delta)),
                    Some((_, best_delta)) if delta < best_delta => {
                        best = Some((*offset, delta));
                    }
                    _ => {}
                }
            }
        }
    }

    best
}

/// Parses an EXIF datetime string (`"YYYY:MM:DD HH:MM:SS"`).
///
/// Broken or placeholder dates such as `"0000:00:00 00:00:00"`, `"    :  :     :  :  "`,
/// or empty strings cleanly return `None` instead of failing fatally.
pub fn parse_exif_datetime(raw: &str) -> Option<WallClock> {
    let cleaned = raw.trim().trim_matches('\0').trim();
    if cleaned.len() < 19 {
        return None;
    }

    let bytes = cleaned.as_bytes();
    // Accept "YYYY:MM:DD HH:MM:SS" (standard EXIF) or "YYYY-MM-DD HH:MM:SS" / "YYYY-MM-DDTHH:MM:SS".
    if !matches!(bytes[4], b':' | b'-')
        || !matches!(bytes[7], b':' | b'-')
        || !matches!(bytes[10], b' ' | b'T')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }

    let year: i16 = cleaned[0..4].parse().ok()?;
    let month: i8 = cleaned[5..7].parse().ok()?;
    let day: i8 = cleaned[8..10].parse().ok()?;
    let hour: i8 = cleaned[11..13].parse().ok()?;
    let minute: i8 = cleaned[14..16].parse().ok()?;
    let second: i8 = cleaned[17..19].parse().ok()?;

    if year <= 0 || month <= 0 || day <= 0 {
        return None;
    }

    WallClock::new(year, month, day, hour, minute, second).ok()
}

/// Parses an EXIF offset string such as `"+09:00"`, `"-05:00"`, `"+0900"`, or `"Z"`.
pub fn parse_offset(raw: &str) -> Option<Offset> {
    let s = raw.trim().trim_matches('\0').trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("Z") {
        return Some(Offset::UTC);
    }

    let sign: i32 = match s.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };

    let rest = &s[1..];
    let (h_str, m_str) = if let Some((h, m)) = rest.split_once(':') {
        (h, m)
    } else if rest.len() == 4 {
        (&rest[0..2], &rest[2..4])
    } else if rest.len() == 2 {
        (rest, "00")
    } else {
        return None;
    };

    let hours: i32 = h_str.parse().ok()?;
    let minutes: i32 = m_str.parse().ok()?;
    if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) {
        return None;
    }

    let total_secs = sign * (hours * 3600 + minutes * 60);
    Offset::from_seconds(total_secs).ok()
}

/// Parses a QuickTime `com.apple.quicktime.creationdate` string
/// (e.g. `"2026-07-14T18:42:12+09:00"` or `"2026-07-14T18:42:12.123+0900"`).
///
/// Preserves the displayed civil date/time components without converting to UTC or PC time.
pub fn parse_quicktime_creation_date(raw: &str) -> Option<(WallClock, Option<Offset>)> {
    let s = raw.trim().trim_matches('\0').trim();
    if s.len() < 19 {
        return None;
    }

    let wc = parse_exif_datetime(&s[..19])?;
    let mut tail = &s[19..];

    // Skip optional fractional seconds (e.g. ".123456")
    if let Some(after_dot) = tail.strip_prefix('.') {
        let frac_len = after_dot
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        tail = &after_dot[frac_len..];
    }

    let offset = if tail.is_empty() {
        None
    } else {
        parse_offset(tail)
    };

    Some((wc, offset))
}

/// Extracts a civil `WallClock` from common camera/phone/messenger filenames such as:
/// - `IMG_20260714_184205.jpg`, `PXL_20260714_184205123.jpg`
/// - `2026-07-14_18-42-05.jpg`, `2026_07_14_18_42_05.jpg`
/// - `WhatsApp Image 2026-07-14 at 18.42.05.jpeg`
pub fn parse_filename_datetime(filename: &str) -> Option<WallClock> {
    let bytes = filename.as_bytes();
    let n = bytes.len();

    // 1. Look for separated date `YYYY[-_.]MM[-_.]DD` optionally followed by time `HH[-_.:]MM[-_.:]SS`
    for i in 0..n.saturating_sub(9) {
        if bytes[i..i + 4].iter().all(u8::is_ascii_digit)
            && matches!(bytes[i + 4], b'-' | b'_' | b'.')
            && bytes[i + 5..i + 7].iter().all(u8::is_ascii_digit)
            && bytes[i + 7] == bytes[i + 4]
            && bytes[i + 8..i + 10].iter().all(u8::is_ascii_digit)
        {
            let year: i16 = filename[i..i + 4].parse().ok()?;
            let month: i8 = filename[i + 5..i + 7].parse().ok()?;
            let day: i8 = filename[i + 8..i + 10].parse().ok()?;
            if !(1980..=2100).contains(&year) {
                continue;
            }
            // Scan forward up to 8 separator bytes (e.g. " at ", " à ", "_") for `HH[-_.:]MM[-_.:]SS`
            let search_end = (i + 26).min(n);
            for j in (i + 10)..=search_end.saturating_sub(8) {
                if bytes[j..j + 2].iter().all(u8::is_ascii_digit)
                    && matches!(bytes[j + 2], b'-' | b'_' | b'.' | b':')
                    && bytes[j + 3..j + 5].iter().all(u8::is_ascii_digit)
                    && bytes[j + 5] == bytes[j + 2]
                    && bytes[j + 6..j + 8].iter().all(u8::is_ascii_digit)
                {
                    let hour: i8 = filename[j..j + 2].parse().ok()?;
                    let min: i8 = filename[j + 3..j + 5].parse().ok()?;
                    let sec: i8 = filename[j + 6..j + 8].parse().ok()?;
                    if let Ok(wc) = WallClock::new(year, month, day, hour, min, sec) {
                        return Some(wc);
                    }
                }
            }
            if let Ok(wc) = WallClock::new(year, month, day, 0, 0, 0) {
                return Some(wc);
            }
        }
    }

    // 2. Look for compact `YYYYMMDD` optionally followed by `[_-]?HHMMSS`
    for i in 0..n.saturating_sub(7) {
        if bytes[i..i + 8].iter().all(u8::is_ascii_digit) {
            let year: i16 = filename[i..i + 4].parse().ok()?;
            let month: i8 = filename[i + 4..i + 6].parse().ok()?;
            let day: i8 = filename[i + 6..i + 8].parse().ok()?;
            if !(1980..=2100).contains(&year) {
                continue;
            }
            let after = i + 8;
            let time_start = if after < n && matches!(bytes[after], b'_' | b'-' | b' ') {
                after + 1
            } else {
                after
            };
            if time_start + 6 <= n && bytes[time_start..time_start + 6].iter().all(u8::is_ascii_digit)
            {
                let hour: i8 = filename[time_start..time_start + 2].parse().ok()?;
                let min: i8 = filename[time_start + 2..time_start + 4].parse().ok()?;
                let sec: i8 = filename[time_start + 4..time_start + 6].parse().ok()?;
                if let Ok(wc) = WallClock::new(year, month, day, hour, min, sec) {
                    return Some(wc);
                }
            }
            if let Ok(wc) = WallClock::new(year, month, day, 0, 0, 0) {
                return Some(wc);
            }
        }
    }

    None
}

/// Parses EXIF `SubSecTimeOriginal` (e.g. `"4"` -> 400, `"41"` -> 410, `"412"` -> 412) into 0..=999 ms.
pub fn parse_subsec_ms(raw: &str) -> u16 {
    let digits: String = raw.chars().filter(char::is_ascii_digit).take(3).collect();
    if digits.is_empty() {
        return 0;
    }
    let padded = format!("{digits:0<3}");
    padded.parse::<u16>().unwrap_or(0).min(999)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn utc(iso: &str) -> Timestamp {
        Timestamp::from_str(iso).expect("valid UTC ISO-8601 timestamp")
    }

    fn offset_hours(h: i32) -> Offset {
        Offset::from_seconds(h * 3600).expect("valid offset")
    }

    #[test]
    fn tokyo_photo_and_mvhd_video_on_paris_pc() {
        // Photo taken in Tokyo at 18:42:05 (+09:00)
        let photo = RawMediaTimestamp {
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
            subsec_ms: 0,
            mtime_utc: Some(utc("2026-07-14T09:42:05Z")),
            created_utc: None,
        };

        // MP4 video recorded 7 seconds later; mvhd stores UTC (09:42:12Z)
        let video = RawMediaTimestamp {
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
        };

        // Even if the fallback travel timezone is explicitly Europe/Paris,
        // the photo keeps its Tokyo EXIF wall clock and the MP4 borrows +09:00 by proximity.
        let cfg = TimeResolutionConfig {
            travel_tz: TravelTimeZone::Iana("Europe/Paris".to_string()),
            ..Default::default()
        };

        let resolved = resolve_batch_times(&[photo, video], &cfg);
        assert_eq!(
            resolved[0].wall_clock,
            Some(WallClock::new(2026, 7, 14, 18, 42, 5).unwrap())
        );
        assert_eq!(resolved[0].source, DateSource::ExifDateTimeOriginal);

        assert_eq!(
            resolved[1].wall_clock,
            Some(WallClock::new(2026, 7, 14, 18, 42, 12).unwrap())
        );
        assert_eq!(resolved[1].source, DateSource::Mp4MvhdUtc);
        assert_eq!(resolved[1].applied_offset, Some(offset_hours(9)));
        assert_eq!(
            resolved[1].offset_source,
            OffsetSource::ProximityInferred { delta_seconds: 7 }
        );
    }

    #[test]
    fn trip_crossing_two_timezones_picks_nearest_anchor() {
        // Day 1 in Paris (+02:00 in summer): photo at 10:00:00+02:00 (08:00:00Z)
        let paris_photo = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("2026:07:12 10:00:00"),
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: parse_offset("+02:00"),
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: None,
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };
        // Video in Paris 10 minutes later: 08:10:00Z -> must become 10:10:00 (+02:00)
        let paris_video = RawMediaTimestamp {
            media_kind: MediaKind::Video,
            exif_datetime: None,
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: None,
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: Some(utc("2026-07-12T08:10:00Z")),
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };

        // Day 2 in Tokyo (+09:00): photo at 18:00:00+09:00 (09:00:00Z)
        let tokyo_photo = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("2026:07:14 18:00:00"),
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: parse_offset("+09:00"),
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: None,
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };
        // Video in Tokyo 30 minutes later: 09:30:00Z -> must become 18:30:00 (+09:00)
        let tokyo_video = RawMediaTimestamp {
            media_kind: MediaKind::Video,
            exif_datetime: None,
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: None,
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: Some(utc("2026-07-14T09:30:00Z")),
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };

        let resolved = resolve_batch_times(
            &[paris_photo, paris_video, tokyo_photo, tokyo_video],
            &TimeResolutionConfig::default(),
        );

        assert_eq!(
            resolved[1].wall_clock,
            Some(WallClock::new(2026, 7, 12, 10, 10, 0).unwrap())
        );
        assert_eq!(resolved[1].applied_offset, Some(offset_hours(2)));

        assert_eq!(
            resolved[3].wall_clock,
            Some(WallClock::new(2026, 7, 14, 18, 30, 0).unwrap())
        );
        assert_eq!(resolved[3].applied_offset, Some(offset_hours(9)));
    }

    #[test]
    fn broken_exif_dates_return_none_and_fallback_to_mtime() {
        assert_eq!(parse_exif_datetime("0000:00:00 00:00:00"), None);
        assert_eq!(parse_exif_datetime(""), None);
        assert_eq!(parse_exif_datetime("    :  :     :  :  "), None);
        assert_eq!(parse_exif_datetime("2026:13:45 99:99:99"), None);

        let broken_photo = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("0000:00:00 00:00:00"),
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: None,
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: None,
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: Some(utc("2026-07-14T10:00:00Z")),
            created_utc: None,
        };

        let cfg = TimeResolutionConfig {
            travel_tz: TravelTimeZone::Iana("Asia/Tokyo".to_string()),
            ..Default::default()
        };
        let resolved = resolve_batch_times(&[broken_photo], &cfg);
        assert_eq!(resolved[0].source, DateSource::Mtime);
        assert_eq!(
            resolved[0].wall_clock,
            Some(WallClock::new(2026, 7, 14, 19, 0, 0).unwrap())
        );
    }

    #[test]
    fn quicktime_keeps_displayed_components() {
        let (wc, off) =
            parse_quicktime_creation_date("2026-07-14T18:42:12+09:00").expect("valid QuickTime");
        assert_eq!(wc, WallClock::new(2026, 7, 14, 18, 42, 12).unwrap());
        assert_eq!(off, Some(offset_hours(9)));
    }

    #[test]
    fn manual_shift_only_affects_photos_without_offset() {
        let phone_with_offset = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("2026:07:14 18:00:00"),
            exif_is_digitized: false,
            exif_digitized: None,
            exif_modified: None,
            exif_offset_hint: parse_offset("+09:00"),
            quicktime_wall_clock: None,
            quicktime_offset_hint: None,
            mvhd_utc: None,
            filename_wall_clock: None,
            subsec_ms: 0,
            mtime_utc: None,
            created_utc: None,
        };
        let dslr_left_on_paris_time = RawMediaTimestamp {
            media_kind: MediaKind::Image,
            exif_datetime: parse_exif_datetime("2026:07:14 11:00:00"),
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

        let cfg = TimeResolutionConfig {
            photo_no_offset_shift_hours: 7,
            ..Default::default()
        };
        let resolved = resolve_batch_times(&[phone_with_offset, dslr_left_on_paris_time], &cfg);
        assert_eq!(
            resolved[0].wall_clock,
            Some(WallClock::new(2026, 7, 14, 18, 0, 0).unwrap())
        );
        assert_eq!(
            resolved[1].wall_clock,
            Some(WallClock::new(2026, 7, 14, 18, 0, 0).unwrap())
        );
    }

    #[test]
    fn readable_uses_underscores_and_filename_parser_works() {
        let wc = WallClock::new(2026, 7, 14, 18, 42, 5).unwrap();
        assert_eq!(wc.format_readable(), "2026_07_14_18_42_05");
        assert_eq!(
            parse_filename_datetime("WhatsApp Image 2026-07-14 at 18.42.05.jpeg"),
            Some(wc)
        );
        assert_eq!(
            parse_filename_datetime("PXL_20260714_184205123.jpg"),
            Some(wc)
        );
    }
}

//! Modern `eframe` / `egui` desktop UI with:
//! - Resizable columns (`egui_extras::TableBuilder`) + folder hierarchy column
//! - Visual ON/OFF operation cards for Renaming & Resize/Compression
//! - Pixel (`PXL_YYYYMMDD_HHMMSS`) + IMG_ + Compact + Underscore naming
//! - Custom vector icons and painted country flags for all 5 languages
//! - Sponsor button and check-only GitHub Releases update notifier

pub mod icons;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};

use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use egui_extras::{Column, TableBuilder};
use walkdir::WalkDir;

use crate::config::StoragePaths;
use crate::i18n::{Language, Translator};
use crate::media::pipeline::{
    BatchExecutionReport, BatchItemPlan, ImageProcessConfig, OutputFormat, ResizeMode,
    execute_batch, is_output_inside_any_source,
};
use crate::media::{ClassifiedMedia, classify_extension};
use crate::metadata::read_metadata;
use crate::rename_preview::{
    PreviewInput, PreviewRow, PreviewStatus, RenamePreset, build_rename_preview,
};
use crate::ui::icons::{IconKind, icon_button, paint_flag, paint_icon, pill_badge};
use crate::updater::{
    CURRENT_VERSION, DistributionKind, RELEASES_PAGE_URL, ReleaseInfo, SPONSOR_URL,
    UpdateApplyResult, UpdateCheckOutcome, UpdateState, check_latest_release,
    download_and_apply_update, sanitize_release_url,
};
use crate::wall_clock::{
    DateSource, DateSourcePreference, MediaKind, TimeResolutionConfig, TravelTimeZone,
    format_offset,
};

const TRAVEL_TZ_CHOICES: [&str; 8] = [
    "UTC",
    "Asia/Tokyo",
    "Europe/Paris",
    "Europe/London",
    "America/New_York",
    "America/Los_Angeles",
    "Australia/Sydney",
    "Asia/Bangkok",
];

const COLOR_ACTIVE_GREEN: Color32 = Color32::from_rgb(16, 185, 129);
const COLOR_INACTIVE_GRAY: Color32 = Color32::from_rgb(100, 116, 139);

enum UpdateEvent {
    CheckFinished {
        silent: bool,
        result: Result<UpdateCheckOutcome, String>,
    },
    DownloadFinished(Result<UpdateApplyResult, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Type,
    Current,
    Target,
    Source,
    Offset,
    Status,
}

struct LoadedItem {
    input: PreviewInput,
    /// Relative folder hierarchy label shown in the "Dossier" column (e.g. `Japon/Tokyo`).
    folder_display: String,
    /// Relative subdirectory preserved when exporting to a separate output folder.
    relative_subdir: PathBuf,
    orientation: u16,
    selected: bool,
}

struct RunningBatch {
    total: usize,
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<BatchExecutionReport>,
}

pub struct PhotoResizerApp {
    pub storage: StoragePaths,
    pub dist: DistributionKind,
    pub translator: Translator,
    pub dark_mode: bool,

    // Visual operation toggles (green when active, gray when disabled)
    pub enable_rename: bool,
    pub enable_convert: bool,
    pub enable_resize: bool,

    // Renaming & time settings
    pub rename_preset: RenamePreset,
    pub manual_time_edit: bool,
    pub time_config: TimeResolutionConfig,
    pub travel_tz_choice: String,

    // Resize & compression settings
    pub image_config: ImageProcessConfig,

    // Destination
    pub in_place: bool,
    pub output_dir: Option<PathBuf>,

    // Automatic check-only update notification on startup + top-bar button
    pub update_state: UpdateState,
    update_rx: Option<Receiver<UpdateEvent>>,

    // Table sorting
    pub sort_column: Option<SortColumn>,
    pub sort_asc: bool,

    // Loaded media state
    items: Vec<LoadedItem>,
    seen_canonical: HashSet<PathBuf>,
    next_id: usize,
    preview_rows: Vec<PreviewRow>,
    preview_dirty: bool,

    // Background execution
    running_batch: Option<RunningBatch>,
    last_action_message: Option<(String, bool)>,
}

impl PhotoResizerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, storage: StoragePaths) -> Self {
        let dark_mode = cc.egui_ctx.style().visuals.dark_mode;
        apply_modern_style(&cc.egui_ctx, dark_mode);

        let dist = DistributionKind::detect(storage.portable);
        let lang = Language::detect_os();
        let image_config = ImageProcessConfig {
            resize_mode: ResizeMode::MaxSide,
            max_side_px: 1920,
            ..ImageProcessConfig::default()
        };

        let mut app = Self {
            storage,
            dist,
            translator: Translator::new(lang),
            dark_mode,
            enable_rename: true,
            enable_convert: false,
            enable_resize: false,
            rename_preset: RenamePreset::CameraImg,
            manual_time_edit: false,
            time_config: TimeResolutionConfig::default(),
            travel_tz_choice: "UTC".to_string(),
            image_config,
            in_place: true,
            output_dir: None,
            update_state: UpdateState::Idle,
            update_rx: None,
            sort_column: None,
            sort_asc: true,
            items: Vec::new(),
            seen_canonical: HashSet::new(),
            next_id: 1,
            preview_rows: Vec::new(),
            preview_dirty: false,
            running_batch: None,
            last_action_message: None,
        };
        // Silently check GitHub Releases on startup; only notifies if a newer version exists.
        app.start_update_check(true);
        app
    }

    fn effective_image_config(&self) -> ImageProcessConfig {
        let mut cfg = self.image_config.clone();
        if !self.enable_resize {
            cfg.resize_mode = ResizeMode::None;
        }
        if !self.enable_convert {
            cfg.output_format = OutputFormat::Original;
            cfg.convert_heic_to_jpg = false;
            cfg.convert_png_to_jpg = false;
        }
        cfg
    }

    fn start_update_check(&mut self, silent: bool) {
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        ) {
            return;
        }
        if !silent {
            self.update_state = UpdateState::Checking;
        }
        let dist = self.dist;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);

        std::thread::spawn(move || {
            let result = check_latest_release(dist).map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::CheckFinished { silent, result });
        });
    }

    fn start_update_download(&mut self, release: ReleaseInfo) {
        if matches!(self.update_state, UpdateState::Downloading) {
            return;
        }
        self.update_state = UpdateState::Downloading;
        let dist = self.dist;
        let updates_dir = self.storage.config_dir.join("updates");
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);

        std::thread::spawn(move || {
            let res =
                download_and_apply_update(&release, dist, &updates_dir).map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::DownloadFinished(res));
        });
    }

    fn poll_background_tasks(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_rx {
            if let Ok(event) = rx.try_recv() {
                match event {
                    UpdateEvent::CheckFinished {
                        silent,
                        result: Ok(UpdateCheckOutcome::UpToDate { current }),
                    } => {
                        if !silent {
                            self.update_state = UpdateState::UpToDate { version: current };
                        }
                    }
                    UpdateEvent::CheckFinished {
                        result: Ok(UpdateCheckOutcome::UpdateAvailable { release, .. }),
                        ..
                    } => {
                        self.update_state = UpdateState::Available { release };
                    }
                    UpdateEvent::CheckFinished {
                        silent,
                        result: Err(err),
                    } => {
                        if !silent {
                            self.update_state = UpdateState::Error(err);
                        }
                    }
                    UpdateEvent::DownloadFinished(Ok(applied)) => {
                        self.update_state = UpdateState::ReadyToRestart {
                            path: applied.staged_path,
                        };
                        if applied.should_exit_app {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    UpdateEvent::DownloadFinished(Err(err)) => {
                        self.update_state = UpdateState::Error(err);
                    }
                }
                self.update_rx = None;
            }
        }

        if let Some(batch) = &self.running_batch {
            if let Ok(report) = batch.rx.try_recv() {
                let savings = if report.bytes_before > 0 && report.bytes_after < report.bytes_before
                {
                    let saved = report.bytes_before - report.bytes_after;
                    let pct = (saved as f64 / report.bytes_before as f64) * 100.0;
                    format!(
                        " · {} -> {} (-{pct:.1}%)",
                        format_bytes(report.bytes_before),
                        format_bytes(report.bytes_after)
                    )
                } else {
                    String::new()
                };

                let is_err = report.error_count > 0;
                let msg = if report.cancelled {
                    format!("Annulé : {} traité(s){savings}", report.ok_count)
                } else if is_err {
                    format!(
                        "{} OK, {} erreur(s) : {}",
                        report.ok_count,
                        report.error_count,
                        report.errors.first().cloned().unwrap_or_default()
                    )
                } else {
                    format!("Terminé : {} fichier(s) traité(s){savings}", report.ok_count)
                };

                self.last_action_message = Some((msg, is_err));
                self.running_batch = None;

                if !is_err && !report.cancelled && self.in_place {
                    self.items.clear();
                    self.seen_canonical.clear();
                    self.preview_rows.clear();
                }
            }
        }
    }

    fn ingest_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if path.is_dir() {
                let root_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                for entry in WalkDir::new(&path)
                    .follow_links(false)
                    .into_iter()
                    .flatten()
                {
                    if entry.file_type().is_file() {
                        let rel_parent = entry
                            .path()
                            .parent()
                            .and_then(|p| p.strip_prefix(&path).ok())
                            .unwrap_or_else(|| Path::new(""));
                        let display = if rel_parent.as_os_str().is_empty() {
                            root_name.clone()
                        } else if root_name.is_empty() {
                            rel_parent.to_string_lossy().replace('\\', "/")
                        } else {
                            format!(
                                "{root_name}/{}",
                                rel_parent.to_string_lossy().replace('\\', "/")
                            )
                        };
                        self.ingest_single_file(entry.path(), display, rel_parent.to_path_buf());
                    }
                }
            } else if path.is_file() {
                let parent_name = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| ".".to_string());
                self.ingest_single_file(&path, parent_name, PathBuf::new());
            }
        }
        self.preview_dirty = true;
    }

    fn ingest_single_file(
        &mut self,
        path: &Path,
        folder_display: String,
        relative_subdir: PathBuf,
    ) {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.seen_canonical.insert(canonical) {
            return;
        }

        let classified = classify_extension(path);
        let (media_kind, pre_skip) = match classified {
            ClassifiedMedia::Image => (MediaKind::Image, None),
            ClassifiedMedia::Video => (MediaKind::Video, None),
            ClassifiedMedia::Skipped(reason) => (MediaKind::Image, Some(reason)),
            ClassifiedMedia::Unsupported => return,
        };

        let meta = read_metadata(path, media_kind);
        let target_dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let orig_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let id = self.next_id;
        self.next_id += 1;

        self.items.push(LoadedItem {
            input: PreviewInput {
                id,
                source_path: path.to_path_buf(),
                target_dir,
                output_extension: orig_ext,
                raw_timestamp: meta.raw_timestamp,
                pre_skip,
            },
            folder_display,
            relative_subdir,
            orientation: meta.orientation,
            selected: pre_skip.is_none(),
        });
    }

    fn refresh_preview_if_needed(&mut self) {
        if !self.preview_dirty {
            return;
        }

        let eff_img = self.effective_image_config();
        let effective_time_cfg = if self.manual_time_edit {
            self.time_config.clone()
        } else {
            TimeResolutionConfig {
                date_source_pref: self.time_config.date_source_pref,
                date_source_fallback: self.time_config.date_source_fallback,
                ..TimeResolutionConfig::default()
            }
        };

        let mut prepared_inputs: Vec<PreviewInput> = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let mut inp = item.input.clone();

            if !self.in_place {
                if let Some(out_dir) = &self.output_dir {
                    inp.target_dir = if item.relative_subdir.as_os_str().is_empty() {
                        out_dir.clone()
                    } else {
                        out_dir.join(&item.relative_subdir)
                    };
                }
            } else {
                inp.target_dir = inp
                    .source_path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
            }

            if inp.raw_timestamp.media_kind == MediaKind::Image {
                if let Some(ext_override) = eff_img.output_format.extension_override() {
                    inp.output_extension = ext_override.to_string();
                } else if (eff_img.convert_heic_to_jpg
                    && matches!(inp.output_extension.as_str(), "heic" | "heif"))
                    || (eff_img.convert_png_to_jpg && inp.output_extension == "png")
                {
                    inp.output_extension = "jpg".to_string();
                }
            }

            prepared_inputs.push(inp);
        }

        let mut rows =
            build_rename_preview(&prepared_inputs, self.rename_preset, &effective_time_cfg);

        if !self.enable_rename {
            for row in &mut rows {
                if matches!(row.status, PreviewStatus::Skipped(_)) {
                    continue;
                }
                let orig_stem = row
                    .source_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| row.original_name.clone());
                let ext = if row.media_kind == MediaKind::Image {
                    let src_ext = row
                        .source_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    if let Some(ov) = eff_img.output_format.extension_override() {
                        ov.to_string()
                    } else if (eff_img.convert_heic_to_jpg
                        && matches!(src_ext.as_str(), "heic" | "heif"))
                        || (eff_img.convert_png_to_jpg && src_ext == "png")
                    {
                        "jpg".to_string()
                    } else {
                        src_ext
                    }
                } else {
                    row.source_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default()
                };
                let target_name = if ext.is_empty() {
                    orig_stem
                } else {
                    format!("{orig_stem}.{ext}")
                };
                row.base_target_name = target_name.clone();
                row.resolved_target_name = target_name.clone();
                row.resolved_target_path = row.target_dir.join(&target_name);
                row.status = if row.source_path == row.resolved_target_path
                    && !eff_img.should_transform_file(&row.source_path)
                    {
                        PreviewStatus::Unchanged
                    } else {
                        PreviewStatus::Rename
                    };
            }
        }

        self.preview_rows = rows;
        self.preview_dirty = false;
    }

    fn selected_map(&self) -> HashMap<usize, bool> {
        self.items.iter().map(|i| (i.input.id, i.selected)).collect()
    }

    fn folder_map(&self) -> HashMap<usize, String> {
        self.items
            .iter()
            .map(|i| (i.input.id, i.folder_display.clone()))
            .collect()
    }

    fn set_selected(&mut self, id: usize, value: bool) {
        if let Some(item) = self.items.iter_mut().find(|i| i.input.id == id) {
            item.selected = value;
        }
    }

    fn quick_exclude_videos(&mut self) {
        for item in &mut self.items {
            if item.input.raw_timestamp.media_kind == MediaKind::Video {
                item.selected = false;
            }
        }
    }

    fn quick_exclude_photos(&mut self) {
        for item in &mut self.items {
            if item.input.raw_timestamp.media_kind == MediaKind::Image {
                item.selected = false;
            }
        }
    }

    fn quick_exclude_collisions(&mut self) {
        let collision_ids: HashSet<usize> = self
            .preview_rows
            .iter()
            .filter(|r| r.status == PreviewStatus::CollisionResolved)
            .map(|r| r.id)
            .collect();
        for item in &mut self.items {
            if collision_ids.contains(&item.input.id) {
                item.selected = false;
            }
        }
    }

    fn quick_exclude_unchanged(&mut self) {
        let unchanged_ids: HashSet<usize> = self
            .preview_rows
            .iter()
            .filter(|r| r.status == PreviewStatus::Unchanged)
            .map(|r| r.id)
            .collect();
        for item in &mut self.items {
            if unchanged_ids.contains(&item.input.id) {
                item.selected = false;
            }
        }
    }

    fn quick_exclude_mtime(&mut self) {
        let mtime_ids: HashSet<usize> = self
            .preview_rows
            .iter()
            .filter(|r| r.resolved_time.source == DateSource::Mtime)
            .map(|r| r.id)
            .collect();
        for item in &mut self.items {
            if mtime_ids.contains(&item.input.id) {
                item.selected = false;
            }
        }
    }

    fn trigger_execution(&mut self) {
        if self.running_batch.is_some() {
            return;
        }
        self.refresh_preview_if_needed();

        if !self.enable_rename && !self.enable_convert && !self.enable_resize {
            self.last_action_message = Some((
                "Activez « Renommage », « Conversion » ou « Redimensionnement & Compression ».".to_string(),
                true,
            ));
            return;
        }

        if !self.in_place {
            let Some(out_dir) = &self.output_dir else {
                self.last_action_message = Some((
                    "Choisissez un dossier de sortie ou passez en mode « Sur place ».".to_string(),
                    true,
                ));
                return;
            };
            let source_paths: Vec<PathBuf> =
                self.items.iter().map(|i| i.input.source_path.clone()).collect();
            if is_output_inside_any_source(out_dir, &source_paths) {
                self.last_action_message = Some((
                    "Le dossier de sortie ne peut pas être dans un dossier source.".to_string(),
                    true,
                ));
                return;
            }
        }

        let sel_map = self.selected_map();
        let orient_map: HashMap<usize, u16> = self
            .items
            .iter()
            .map(|i| (i.input.id, i.orientation))
            .collect();

        let plans: Vec<BatchItemPlan> = self
            .preview_rows
            .iter()
            .filter(|r| sel_map.get(&r.id).copied().unwrap_or(false))
            .filter(|r| !matches!(r.status, PreviewStatus::Skipped(_)))
            .map(|r| BatchItemPlan {
                row: r.clone(),
                orientation: orient_map.get(&r.id).copied().unwrap_or(1),
            })
            .collect();

        if plans.is_empty() {
            self.last_action_message =
                Some(("Aucun fichier sélectionné à traiter.".to_string(), true));
            return;
        }

        let eff_img = self.effective_image_config();
        let total = plans.len();
        let done = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let in_place = self.in_place;
        let done_bg = Arc::clone(&done);
        let cancel_bg = Arc::clone(&cancel);

        std::thread::spawn(move || {
            let report = execute_batch(&plans, &eff_img, in_place, done_bg, cancel_bg);
            let _ = tx.send(report);
        });

        self.running_batch = Some(RunningBatch {
            total,
            done,
            cancel,
            rx,
        });
    }

    fn rename_summary(&self) -> String {
        if !self.enable_rename {
            return self.translator.t("op-inactive");
        }
        match self.rename_preset {
            RenamePreset::CameraImg => self.translator.t("preset-camera-img"),
            RenamePreset::PixelPxl => self.translator.t("preset-pixel-pxl"),
            RenamePreset::PixelCompact => self.translator.t("preset-pixel-compact"),
            RenamePreset::Compact => self.translator.t("preset-compact"),
            RenamePreset::CompactUtc => self.translator.t("preset-compact-utc"),
            RenamePreset::CompactMs => self.translator.t("preset-compact-ms"),
            RenamePreset::Readable => self.translator.t("preset-readable"),
            RenamePreset::ReadableUtc => self.translator.t("preset-readable-utc"),
        }
    }

    fn convert_summary(&self) -> String {
        if !self.enable_convert {
            return self.translator.t("op-inactive");
        }
        match self.image_config.output_format {
            OutputFormat::Original
                if self.image_config.convert_heic_to_jpg && self.image_config.convert_png_to_jpg =>
            {
                format!("HEIC / PNG → JPG (Q{})", self.image_config.quality)
            }
            OutputFormat::Original if self.image_config.convert_heic_to_jpg => {
                format!("HEIC → JPG (Q{})", self.image_config.quality)
            }
            OutputFormat::Original if self.image_config.convert_png_to_jpg => {
                format!("PNG → JPG (Q{})", self.image_config.quality)
            }
            OutputFormat::Original => self.translator.t("format-original"),
            OutputFormat::WebP => "→ WebP".to_string(),
            OutputFormat::Jpeg => format!("→ JPEG (Q{})", self.image_config.quality),
            OutputFormat::Png => "→ PNG".to_string(),
        }
    }

    fn resize_summary(&self) -> String {
        if !self.enable_resize {
            return self.translator.t("op-inactive");
        }
        match self.image_config.resize_mode {
            ResizeMode::None => self.translator.t("resize-none"),
            ResizeMode::MaxSide => format!("Max {} px", self.image_config.max_side_px),
            ResizeMode::Percentage => format!("{}%", self.image_config.percentage),
            ResizeMode::FitBox => format!(
                "{}×{} px",
                self.image_config.box_width_px, self.image_config.box_height_px
            ),
        }
    }
}

impl eframe::App for PhotoResizerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background_tasks(ctx);
        if self.running_batch.is_some()
            || self.update_rx.is_some()
            || matches!(
                self.update_state,
                UpdateState::Checking | UpdateState::Downloading
            )
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        // Handle drag & drop of files and folders
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.ingest_paths(dropped);
        }

        self.refresh_preview_if_needed();

        // ── TOP NAVIGATION BAR (clean, full-width, no Portable/Standard badge) ──
        let top_bg = if self.dark_mode {
            Color32::from_rgb(15, 23, 42)
        } else {
            Color32::from_rgb(248, 250, 252)
        };
        let top_border = if self.dark_mode {
            Color32::from_rgb(30, 41, 59)
        } else {
            Color32::from_rgb(226, 232, 240)
        };

        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(top_bg)
                    .inner_margin(Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0, top_border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                    paint_icon(ui.painter(), icon_rect, IconKind::AppCamera, Color32::WHITE);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(self.translator.t("app-title"))
                            .size(16.5)
                            .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // ♥ Sponsor button
                        if icon_button(
                            ui,
                            IconKind::Heart,
                            &self.translator.t("btn-sponsor"),
                            Color32::from_rgb(225, 29, 72),
                            Color32::WHITE,
                            true,
                        )
                        .on_hover_text(SPONSOR_URL)
                        .clicked()
                        {
                            let _ = open::that(SPONSOR_URL);
                        }

                        // Updates button
                        let busy = matches!(
                            self.update_state,
                            UpdateState::Checking | UpdateState::Downloading
                        );
                        if icon_button(
                            ui,
                            IconKind::Refresh,
                            &self.translator.t("btn-check-updates"),
                            Color32::from_rgb(37, 99, 235),
                            Color32::WHITE,
                            !busy,
                        )
                        .clicked()
                        {
                            self.start_update_check(false);
                        }

                        // Language dropdown with painted country flags
                        self.render_language_selector(ui);

                        // Dark / Light theme toggle
                        let theme_icon = if self.dark_mode {
                            IconKind::Sun
                        } else {
                            IconKind::Moon
                        };
                        let theme_bg = if self.dark_mode {
                            Color32::from_rgb(51, 65, 85)
                        } else {
                            Color32::from_rgb(226, 232, 240)
                        };
                        let theme_fg = if self.dark_mode {
                            Color32::from_rgb(250, 204, 21)
                        } else {
                            Color32::from_rgb(30, 41, 59)
                        };
                        if icon_button(ui, theme_icon, "", theme_bg, theme_fg, true).clicked() {
                            self.dark_mode = !self.dark_mode;
                            apply_modern_style(ctx, self.dark_mode);
                        }
                    });
                });

                self.render_update_banner(ui);
            });

        // ── LEFT SIDEBAR (generous width for comfortable reading) ──
        egui::SidePanel::left("controls_sidebar")
            .resizable(true)
            .default_width(385.0)
            .min_width(350.0)
            .max_width(500.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(6.0);
                        self.render_sidebar_controls(ui);
                        ui.add_space(8.0);
                    });
            });

        // ── BOTTOM STATUS BAR ──
        egui::TopBottomPanel::bottom("bottom_bar")
            .frame(
                egui::Frame::new()
                    .fill(top_bg)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0, top_border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let sel_map = self.selected_map();
                    let total = self.preview_rows.len();
                    let selected = self
                        .preview_rows
                        .iter()
                        .filter(|r| sel_map.get(&r.id).copied().unwrap_or(false))
                        .count();
                    let renames = self
                        .preview_rows
                        .iter()
                        .filter(|r| {
                            sel_map.get(&r.id).copied().unwrap_or(false)
                                && r.status == PreviewStatus::Rename
                        })
                        .count();
                    let collisions = self
                        .preview_rows
                        .iter()
                        .filter(|r| r.status == PreviewStatus::CollisionResolved)
                        .count();
                    let unchanged = self
                        .preview_rows
                        .iter()
                        .filter(|r| r.status == PreviewStatus::Unchanged)
                        .count();

                    ui.label(self.translator.t_args(
                        "summary-counts",
                        &[
                            ("selected", selected.to_string()),
                            ("total", total.to_string()),
                            ("renames", renames.to_string()),
                            ("collisions", collisions.to_string()),
                            ("unchanged", unchanged.to_string()),
                        ],
                    ));

                    if let Some(batch) = &self.running_batch {
                        let done = batch.done.load(Ordering::Relaxed);
                        let frac = if batch.total == 0 {
                            1.0
                        } else {
                            (done as f32 / batch.total as f32).clamp(0.0, 1.0)
                        };
                        ui.add_space(12.0);
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(180.0)
                                .show_percentage(),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("v{CURRENT_VERSION}")).small().weak());
                    });
                });
            });

        // ── CENTRAL MAIN PANEL ──
        egui::CentralPanel::default().show(ctx, |ui| {
            self.render_central_panel(ui);
        });
    }
}

impl PhotoResizerApp {
    fn render_language_selector(&mut self, ui: &mut egui::Ui) {
        let current = self.translator.language();
        let popup_id = ui.make_persistent_id("lang_flag_popup");

        let font_id = egui::TextStyle::Button.resolve(ui.style());
        let text_color = ui.visuals().text_color();
        let galley = ui.painter().layout_no_wrap(
            format!("{} ▾", current.native_name()),
            font_id,
            text_color,
        );
        let flag_size = Vec2::new(20.0, 13.5);
        let btn_size = Vec2::new(10.0 + flag_size.x + 7.0 + galley.size().x + 10.0, 30.0);
        let (rect, resp) = ui.allocate_exact_size(btn_size, Sense::click());

        if ui.is_rect_visible(rect) {
            let bg = if resp.hovered() {
                ui.visuals().widgets.hovered.bg_fill
            } else {
                ui.visuals().widgets.inactive.bg_fill
            };
            ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
            let flag_rect = Rect::from_center_size(
                Pos2::new(rect.min.x + 10.0 + flag_size.x * 0.5, rect.center().y),
                flag_size,
            );
            paint_flag(ui.painter(), flag_rect, current);
            let text_pos = Pos2::new(
                flag_rect.max.x + 7.0,
                rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(text_pos, galley, text_color);
        }

        if resp.clicked() {
            ui.memory_mut(|mem| mem.toggle_popup(popup_id));
        }

        egui::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(135.0);
                for lang in Language::ALL {
                    let row_size = Vec2::new(135.0, 26.0);
                    let (r_rect, r_resp) = ui.allocate_exact_size(row_size, Sense::click());
                    if ui.is_rect_visible(r_rect) {
                        if current == lang || r_resp.hovered() {
                            let bg = if current == lang {
                                Color32::from_rgb(37, 99, 235).gamma_multiply(0.35)
                            } else {
                                ui.visuals().widgets.hovered.bg_fill
                            };
                            ui.painter().rect_filled(r_rect, CornerRadius::same(5), bg);
                        }
                        let f_rect = Rect::from_center_size(
                            Pos2::new(r_rect.min.x + 16.0, r_rect.center().y),
                            Vec2::new(20.0, 13.5),
                        );
                        paint_flag(ui.painter(), f_rect, lang);
                        let g = ui.painter().layout_no_wrap(
                            lang.native_name().to_string(),
                            egui::TextStyle::Button.resolve(ui.style()),
                            ui.visuals().text_color(),
                        );
                        ui.painter().galley(
                            Pos2::new(f_rect.max.x + 8.0, r_rect.center().y - g.size().y * 0.5),
                            g,
                            ui.visuals().text_color(),
                        );
                    }
                    if r_resp.clicked() {
                        self.translator.set_language(lang);
                    }
                }
            },
        );
    }

    fn render_operation_card(
        &self,
        ui: &mut egui::Ui,
        icon: IconKind,
        title: &str,
        subtitle: &str,
        active: bool,
    ) -> bool {
        let width = ui.available_width();
        let desired = Vec2::new(width, 52.0);
        let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

        if ui.is_rect_visible(rect) {
            let (bg, border, icon_bg) = if active {
                let tint = if self.dark_mode {
                    Color32::from_rgb(6, 78, 59)
                } else {
                    Color32::from_rgb(209, 250, 229)
                };
                (
                    if resp.hovered() {
                        tint.gamma_multiply(1.12)
                    } else {
                        tint
                    },
                    COLOR_ACTIVE_GREEN,
                    COLOR_ACTIVE_GREEN,
                )
            } else {
                let base = if self.dark_mode {
                    Color32::from_rgb(30, 41, 59)
                } else {
                    Color32::from_rgb(241, 245, 249)
                };
                (
                    if resp.hovered() {
                        base.gamma_multiply(1.1)
                    } else {
                        base
                    },
                    COLOR_INACTIVE_GRAY.gamma_multiply(0.5),
                    COLOR_INACTIVE_GRAY,
                )
            };

            ui.painter().rect_filled(rect, CornerRadius::same(9), bg);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(9),
                Stroke::new(if active { 2.0 } else { 1.0 }, border),
                StrokeKind::Inside,
            );

            // Left icon badge
            let icon_box = Rect::from_center_size(
                Pos2::new(rect.min.x + 24.0, rect.center().y),
                Vec2::splat(30.0),
            );
            ui.painter()
                .rect_filled(icon_box, CornerRadius::same(7), icon_bg);
            paint_icon(ui.painter(), icon_box.shrink(6.0), icon, Color32::WHITE);

            // Right ON/OFF pill
            let status_txt = if active {
                self.translator.t("op-active")
            } else {
                self.translator.t("op-inactive")
            };
            let st_galley = ui.painter().layout_no_wrap(
                status_txt,
                egui::FontId::proportional(10.5),
                Color32::WHITE,
            );
            let pill_w = (st_galley.size().x + 14.0).max(46.0);
            let pill_rect = Rect::from_center_size(
                Pos2::new(rect.max.x - 12.0 - pill_w * 0.5, rect.center().y),
                Vec2::new(pill_w, 20.0),
            );
            ui.painter().rect_filled(
                pill_rect,
                CornerRadius::same(10),
                if active {
                    COLOR_ACTIVE_GREEN
                } else {
                    COLOR_INACTIVE_GRAY
                },
            );
            ui.painter().galley(
                Pos2::new(
                    pill_rect.center().x - st_galley.size().x * 0.5,
                    pill_rect.center().y - st_galley.size().y * 0.5,
                ),
                st_galley,
                Color32::WHITE,
            );

            // Middle title + subtitle strictly clipped before the ON/OFF pill (zero overlap guaranteed)
            let text_left = icon_box.max.x + 10.0;
            let text_right = (pill_rect.min.x - 8.0).max(text_left + 10.0);
            let text_clip = Rect::from_min_max(
                Pos2::new(text_left, rect.min.y + 4.0),
                Pos2::new(text_right, rect.max.y - 4.0),
            );
            let clipped_painter = ui.painter().with_clip_rect(text_clip);
            let text_color = ui.visuals().text_color();
            let title_galley = clipped_painter.layout_no_wrap(
                title.to_string(),
                egui::FontId::proportional(13.0),
                text_color,
            );
            let sub_galley = clipped_painter.layout_no_wrap(
                subtitle.to_string(),
                egui::FontId::proportional(11.0),
                text_color.gamma_multiply(0.75),
            );
            clipped_painter.galley(
                Pos2::new(text_left, rect.min.y + 9.0),
                title_galley,
                text_color,
            );
            clipped_painter.galley(
                Pos2::new(text_left, rect.min.y + 29.0),
                sub_galley,
                text_color.gamma_multiply(0.75),
            );
        }

        resp.on_hover_text(format!("{title} — {subtitle}")).clicked()
    }

    fn render_sidebar_controls(&mut self, ui: &mut egui::Ui) {
        let card = |ui: &mut egui::Ui, add_contents: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Frame::group(ui.style())
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add_contents(ui);
                });
            ui.add_space(6.0);
        };

        // ── VISUAL OPERATION SELECTOR CARDS (Green = ON, Gray = OFF) ──
        ui.label(
            RichText::new(self.translator.t("section-operations"))
                .small()
                .weak()
                .strong(),
        );
        ui.add_space(2.0);

        let ren_title = self.translator.t("section-presets");
        let ren_sub = self.rename_summary();
        if self.render_operation_card(
            ui,
            IconKind::RenameTag,
            &ren_title,
            &ren_sub,
            self.enable_rename,
        ) {
            self.enable_rename = !self.enable_rename;
            self.preview_dirty = true;
        }
        ui.add_space(5.0);

        let conv_title = self.translator.t("section-convert");
        let conv_sub = self.convert_summary();
        if self.render_operation_card(
            ui,
            IconKind::Convert,
            &conv_title,
            &conv_sub,
            self.enable_convert,
        ) {
            self.enable_convert = !self.enable_convert;
            if self.enable_convert
                && !self.image_config.convert_heic_to_jpg
                && !self.image_config.convert_png_to_jpg
                && self.image_config.output_format == OutputFormat::Original
            {
                self.image_config.convert_heic_to_jpg = true;
            }
            self.preview_dirty = true;
        }
        ui.add_space(5.0);

        let res_title = self.translator.t("section-resize");
        let res_sub = self.resize_summary();
        if self.render_operation_card(
            ui,
            IconKind::ResizeArrows,
            &res_title,
            &res_sub,
            self.enable_resize,
        ) {
            self.enable_resize = !self.enable_resize;
            if self.enable_resize && self.image_config.resize_mode == ResizeMode::None {
                self.image_config.resize_mode = ResizeMode::MaxSide;
            }
            self.preview_dirty = true;
        }
        ui.add_space(8.0);

        // ── 1. RENAMING DETAILS CARD ──
        if self.enable_rename {
            card(ui, &mut |ui| {
                ui.label(RichText::new(self.translator.t("section-presets")).strong());
                ui.add_space(4.0);

                // Presets ordered strictly alphabetically (A -> Z)
                let mut changed = false;
                for (preset, key) in [
                    (RenamePreset::CameraImg, "preset-camera-img"),
                    (RenamePreset::PixelPxl, "preset-pixel-pxl"),
                    (RenamePreset::Readable, "preset-readable"),
                    (RenamePreset::ReadableUtc, "preset-readable-utc"),
                    (RenamePreset::Compact, "preset-compact"),
                    (RenamePreset::CompactUtc, "preset-compact-utc"),
                    (RenamePreset::CompactMs, "preset-compact-ms"),
                    (RenamePreset::PixelCompact, "preset-pixel-compact"),
                ] {
                    changed |= ui
                        .radio_value(&mut self.rename_preset, preset, self.translator.t(key))
                        .changed();
                }

                if matches!(
                    self.rename_preset,
                    RenamePreset::PixelPxl | RenamePreset::PixelCompact | RenamePreset::CompactUtc | RenamePreset::ReadableUtc
                ) {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(self.translator.t("pixel-utc-note"))
                            .small()
                            .color(Color32::from_rgb(56, 189, 248))
                            .strong(),
                    );
                }

                ui.add_space(6.0);
                ui.label(self.translator.t("label-date-source"));
                let date_source_key = |pref: DateSourcePreference| match pref {
                    DateSourcePreference::Auto => "date-source-auto",
                    DateSourcePreference::ExifOriginal => "date-source-exif-orig",
                    DateSourcePreference::ExifDigitized => "date-source-exif-dig",
                    DateSourcePreference::ExifModified => "date-source-exif-mod",
                    DateSourcePreference::QuickTime => "date-source-qt",
                    DateSourcePreference::Mp4Mvhd => "date-source-mvhd",
                    DateSourcePreference::FilenameDate => "date-source-filename",
                    DateSourcePreference::FileMtime => "date-source-file",
                    DateSourcePreference::FileCreated => "date-source-created",
                };
                egui::ComboBox::from_id_salt("date_source_pref_combo")
                    .selected_text(self.translator.t(date_source_key(self.time_config.date_source_pref)))
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        for pref in [
                            DateSourcePreference::Auto,
                            DateSourcePreference::ExifOriginal,
                            DateSourcePreference::ExifDigitized,
                            DateSourcePreference::ExifModified,
                            DateSourcePreference::QuickTime,
                            DateSourcePreference::Mp4Mvhd,
                            DateSourcePreference::FilenameDate,
                            DateSourcePreference::FileMtime,
                            DateSourcePreference::FileCreated,
                        ] {
                            changed |= ui
                                .selectable_value(
                                    &mut self.time_config.date_source_pref,
                                    pref,
                                    self.translator.t(date_source_key(pref)),
                                )
                                .changed();
                        }
                    });
                if self.time_config.date_source_pref != DateSourcePreference::Auto {
                    changed |= ui
                        .checkbox(
                            &mut self.time_config.date_source_fallback,
                            self.translator.t("label-date-fallback"),
                        )
                        .changed();
                }

                // Manual time / timezone editing integrated inside Renaming card
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut self.manual_time_edit,
                        self.translator.t("toggle-manual-time"),
                    )
                    .changed()
                {
                    changed = true;
                }

                if self.manual_time_edit {
                    ui.add_space(4.0);
                    ui.label(self.translator.t("label-travel-tz"));
                    let mut tz_changed = false;
                    egui::ComboBox::from_id_salt("travel_tz_selector")
                        .selected_text(&self.travel_tz_choice)
                        .show_ui(ui, |ui| {
                            for tz in TRAVEL_TZ_CHOICES {
                                if ui
                                    .selectable_value(&mut self.travel_tz_choice, tz.to_string(), tz)
                                    .changed()
                                {
                                    tz_changed = true;
                                }
                            }
                        });
                    if tz_changed {
                        self.time_config.travel_tz = if self.travel_tz_choice == "UTC" {
                            TravelTimeZone::Utc
                        } else {
                            TravelTimeZone::Iana(self.travel_tz_choice.clone())
                        };
                        changed = true;
                    }

                    if ui
                        .checkbox(
                            &mut self.time_config.mvhd_is_already_local,
                            self.translator.t("label-mvhd-local"),
                        )
                        .changed()
                    {
                        changed = true;
                    }

                    ui.horizontal(|ui| {
                        ui.label(self.translator.t("label-photo-shift"));
                        if ui
                            .add(
                                egui::DragValue::new(
                                    &mut self.time_config.photo_no_offset_shift_hours,
                                )
                                .range(-24..=24)
                                .suffix(" h"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label(self.translator.t("label-video-shift"));
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.time_config.video_shift_hours)
                                    .range(-24..=24)
                                    .suffix(" h"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }

                if changed {
                    self.preview_dirty = true;
                }
            });
        }

        // ── 2. DEDICATED CONVERSION DETAILS CARD ──
        if self.enable_convert {
            card(ui, &mut |ui| {
                ui.label(RichText::new(self.translator.t("section-convert")).strong());
                ui.add_space(4.0);

                let mut changed = false;
                changed |= ui
                    .checkbox(
                        &mut self.image_config.convert_heic_to_jpg,
                        self.translator.t("label-convert-heic-jpg"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.image_config.convert_png_to_jpg,
                        self.translator.t("label-convert-png-jpg"),
                    )
                    .changed();

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(self.translator.t("label-format"));
                    egui::ComboBox::from_id_salt("output_format_combo")
                        .selected_text(match self.image_config.output_format {
                            OutputFormat::Original => self.translator.t("format-original"),
                            OutputFormat::WebP => "WebP".to_string(),
                            OutputFormat::Jpeg => "JPEG".to_string(),
                            OutputFormat::Png => "PNG".to_string(),
                        })
                        .show_ui(ui, |ui| {
                            changed |= ui
                                .selectable_value(
                                    &mut self.image_config.output_format,
                                    OutputFormat::Original,
                                    self.translator.t("format-original"),
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut self.image_config.output_format,
                                    OutputFormat::WebP,
                                    "WebP",
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut self.image_config.output_format,
                                    OutputFormat::Jpeg,
                                    "JPEG",
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(
                                    &mut self.image_config.output_format,
                                    OutputFormat::Png,
                                    "PNG",
                                )
                                .changed();
                        });
                });

                if self.image_config.convert_heic_to_jpg
                    || self.image_config.convert_png_to_jpg
                    || matches!(
                        self.image_config.output_format,
                        OutputFormat::Jpeg | OutputFormat::Original
                    )
                {
                    ui.horizontal(|ui| {
                        ui.label(self.translator.t("label-quality"));
                        changed |= ui
                            .add(egui::Slider::new(&mut self.image_config.quality, 10..=100))
                            .changed();
                    });
                }

                changed |= ui
                    .checkbox(
                        &mut self.image_config.preserve_metadata,
                        self.translator.t("label-preserve-metadata"),
                    )
                    .changed();

                changed |= ui
                    .checkbox(
                        &mut self.image_config.preserve_mtime,
                        self.translator.t("label-preserve-mtime"),
                    )
                    .changed();

                if changed {
                    self.preview_dirty = true;
                }
            });
        }

        // ── 3. RESIZE & COMPRESSION DETAILS CARD ──
        if self.enable_resize {
            card(ui, &mut |ui| {
                ui.label(RichText::new(self.translator.t("section-resize")).strong());
                ui.add_space(4.0);

                let mut changed = false;
                egui::ComboBox::from_id_salt("resize_mode_combo")
                    .selected_text(match self.image_config.resize_mode {
                        ResizeMode::None | ResizeMode::MaxSide => {
                            self.translator.t("resize-max-side")
                        }
                        ResizeMode::Percentage => self.translator.t("resize-percentage"),
                        ResizeMode::FitBox => self.translator.t("resize-fit-box"),
                    })
                    .width(ui.available_width() - 8.0)
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(
                                &mut self.image_config.resize_mode,
                                ResizeMode::MaxSide,
                                self.translator.t("resize-max-side"),
                            )
                            .changed();
                        changed |= ui
                            .selectable_value(
                                &mut self.image_config.resize_mode,
                                ResizeMode::Percentage,
                                self.translator.t("resize-percentage"),
                            )
                            .changed();
                        changed |= ui
                            .selectable_value(
                                &mut self.image_config.resize_mode,
                                ResizeMode::FitBox,
                                self.translator.t("resize-fit-box"),
                            )
                            .changed();
                    });

                match self.image_config.resize_mode {
                    ResizeMode::None | ResizeMode::MaxSide => {
                        ui.horizontal(|ui| {
                            ui.label(self.translator.t("resize-max-side"));
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut self.image_config.max_side_px)
                                        .range(100..=16000)
                                        .speed(20)
                                        .suffix(" px"),
                                )
                                .changed();
                        });
                    }
                    ResizeMode::Percentage => {
                        ui.horizontal(|ui| {
                            ui.label(self.translator.t("resize-percentage"));
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut self.image_config.percentage)
                                        .range(5..=200)
                                        .suffix(" %"),
                                )
                                .changed();
                        });
                    }
                    ResizeMode::FitBox => {
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut self.image_config.box_width_px)
                                        .range(100..=16000)
                                        .suffix(" px"),
                                )
                                .changed();
                            ui.label("×");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut self.image_config.box_height_px)
                                        .range(100..=16000)
                                        .suffix(" px"),
                                )
                                .changed();
                        });
                    }
                }

                changed |= ui
                    .checkbox(
                        &mut self.image_config.no_upscale,
                        self.translator.t("label-no-upscale"),
                    )
                    .changed();

                if !self.enable_convert {
                    ui.horizontal(|ui| {
                        ui.label(self.translator.t("label-quality"));
                        changed |= ui
                            .add(egui::Slider::new(&mut self.image_config.quality, 10..=100))
                            .changed();
                    });
                    changed |= ui
                        .checkbox(
                            &mut self.image_config.preserve_metadata,
                            self.translator.t("label-preserve-metadata"),
                        )
                        .changed();
                    changed |= ui
                        .checkbox(
                            &mut self.image_config.preserve_mtime,
                            self.translator.t("label-preserve-mtime"),
                        )
                        .changed();
                }

                changed |= ui
                    .checkbox(
                        &mut self.image_config.keep_original_if_larger,
                        self.translator.t("label-keep-if-larger"),
                    )
                    .changed();

                if changed {
                    self.preview_dirty = true;
                }
            });
        }

        // ── 3. DESTINATION CARD ──
        card(ui, &mut |ui| {
            ui.label(RichText::new(self.translator.t("section-destination")).strong());
            ui.add_space(4.0);
            let mut changed = false;
            changed |= ui
                .radio_value(&mut self.in_place, true, self.translator.t("dest-in-place"))
                .changed();
            changed |= ui
                .radio_value(&mut self.in_place, false, self.translator.t("dest-folder"))
                .changed();

            if !self.in_place {
                ui.add_space(4.0);
                if ui.button(self.translator.t("btn-choose-output")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.output_dir = Some(dir);
                        changed = true;
                    }
                }
                if let Some(dir) = &self.output_dir {
                    ui.label(RichText::new(dir.display().to_string()).small().weak());
                }
            }
            if changed {
                self.preview_dirty = true;
            }
        });

        // ── 4. DIRECT VALIDATION CTA ──
        card(ui, &mut |ui| {
            if let Some(batch) = &self.running_batch {
                if icon_button(
                    ui,
                    IconKind::Stop,
                    &self.translator.t("btn-cancel"),
                    Color32::from_rgb(220, 38, 38),
                    Color32::WHITE,
                    true,
                )
                .clicked()
                {
                    batch.cancel.store(true, Ordering::Relaxed);
                }
            } else if icon_button(
                ui,
                IconKind::Play,
                &self.translator.t("btn-run-apply"),
                COLOR_ACTIVE_GREEN,
                Color32::WHITE,
                !self.preview_rows.is_empty(),
            )
            .clicked()
            {
                self.trigger_execution();
            }
        });
    }

    fn render_central_panel(&mut self, ui: &mut egui::Ui) {
        let is_running = self.running_batch.is_some();

        // Main file-input toolbar
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if icon_button(
                ui,
                IconKind::FilePlus,
                &self.translator.t("btn-add-files"),
                Color32::from_rgb(59, 130, 246),
                Color32::WHITE,
                !is_running,
            )
            .clicked()
            {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    self.ingest_paths(files);
                }
            }

            if icon_button(
                ui,
                IconKind::Folder,
                &self.translator.t("btn-add-folder"),
                Color32::from_rgb(79, 70, 229),
                Color32::WHITE,
                !is_running,
            )
            .clicked()
            {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.ingest_paths(vec![folder]);
                }
            }

            if icon_button(
                ui,
                IconKind::Trash,
                &self.translator.t("btn-clear"),
                COLOR_INACTIVE_GRAY,
                Color32::WHITE,
                !is_running && !self.items.is_empty(),
            )
            .clicked()
            {
                self.items.clear();
                self.seen_canonical.clear();
                self.preview_rows.clear();
                self.last_action_message = None;
            }
        });

        // Quick selection & exclusion buttons
        if !self.preview_rows.is_empty() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(self.translator.t("filter-all")).clicked() {
                    for item in &mut self.items {
                        if item.input.pre_skip.is_none() {
                            item.selected = true;
                        }
                    }
                }
                if ui.small_button(self.translator.t("filter-none")).clicked() {
                    for item in &mut self.items {
                        item.selected = false;
                    }
                }
                ui.separator();
                if ui
                    .small_button(self.translator.t("filter-excl-videos"))
                    .clicked()
                {
                    self.quick_exclude_videos();
                }
                if ui
                    .small_button(self.translator.t("filter-excl-photos"))
                    .clicked()
                {
                    self.quick_exclude_photos();
                }
                if ui
                    .small_button(self.translator.t("filter-excl-collisions"))
                    .clicked()
                {
                    self.quick_exclude_collisions();
                }
                if ui
                    .small_button(self.translator.t("filter-excl-unchanged"))
                    .clicked()
                {
                    self.quick_exclude_unchanged();
                }
                if ui
                    .small_button(self.translator.t("filter-excl-mtime"))
                    .clicked()
                {
                    self.quick_exclude_mtime();
                }
            });
        }

        if let Some((msg, is_err)) = &self.last_action_message {
            ui.add_space(6.0);
            let color = if *is_err {
                Color32::from_rgb(239, 68, 68)
            } else {
                COLOR_ACTIVE_GREEN
            };
            ui.label(RichText::new(msg).color(color).strong());
        }

        ui.separator();

        if self.preview_rows.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(self.translator.t("drop-hint"))
                        .size(15.0)
                        .weak(),
                );
            });
            return;
        }

        // Resizable-column live preview table with styled sortable headers, type icons & final path
        let sel_map = self.selected_map();
        let mut toggle_queue: Vec<(usize, bool)> = Vec::new();
        let mut clicked_sort: Option<SortColumn> = None;

        // Build sorted display index order (keeps deterministic collision names intact)
        let mut display_indices: Vec<usize> = (0..self.preview_rows.len()).collect();
        if let Some(col) = self.sort_column {
            let asc = self.sort_asc;
            display_indices.sort_by(|&a_idx, &b_idx| {
                let a = &self.preview_rows[a_idx];
                let b = &self.preview_rows[b_idx];
                let ord = match col {
                    SortColumn::Type => (a.media_kind == MediaKind::Video)
                        .cmp(&(b.media_kind == MediaKind::Video)),
                    SortColumn::Current => a
                        .original_name
                        .to_lowercase()
                        .cmp(&b.original_name.to_lowercase()),
                    SortColumn::Target => a
                        .resolved_target_path
                        .to_string_lossy()
                        .to_lowercase()
                        .cmp(&b.resolved_target_path.to_string_lossy().to_lowercase()),
                    SortColumn::Source => a
                        .resolved_time
                        .source
                        .badge()
                        .cmp(b.resolved_time.source.badge()),
                    SortColumn::Offset => {
                        let oa = a
                            .resolved_time
                            .applied_offset
                            .map(|o| o.seconds())
                            .unwrap_or(i32::MIN);
                        let ob = b
                            .resolved_time
                            .applied_offset
                            .map(|o| o.seconds())
                            .unwrap_or(i32::MIN);
                        oa.cmp(&ob)
                    }
                    SortColumn::Status => status_sort_rank(a.status).cmp(&status_sort_rank(b.status)),
                };
                if asc { ord } else { ord.reverse() }
            });
        }

        let row_count = display_indices.len();
        let col_type = self.translator.t("col-type");
        let col_current = self.translator.t("col-current");
        let col_target = self.translator.t("col-target");
        let col_source = self.translator.t("col-source");
        let col_offset = self.translator.t("col-offset");
        let col_status = self.translator.t("col-status");

        let dark_mode = self.dark_mode;
        let active_sort_col = self.sort_column;
        let active_sort_asc = self.sort_asc;

        // Auto-size "Chemin final" to the longest target path while expanding to fill available width.
        let max_target_chars = self
            .preview_rows
            .iter()
            .map(|r| r.resolved_target_path.to_string_lossy().chars().count())
            .max()
            .unwrap_or(40);
        let auto_target_width = ((max_target_chars as f32) * 7.6 + 28.0).clamp(360.0, 1100.0);

        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(30.0))
                    .column(Column::exact(52.0))
                    .column(Column::initial(200.0).at_least(80.0).resizable(true).clip(true))
                    .column(
                        Column::remainder()
                            .at_least(auto_target_width)
                            .resizable(true)
                            .clip(true),
                    )
                    .column(Column::initial(82.0).at_least(55.0).resizable(true))
                    .column(Column::initial(70.0).at_least(48.0).resizable(true))
                    .column(Column::initial(105.0).at_least(85.0).resizable(true))
                    .header(28.0, |mut header| {
                header.col(|ui| {
                    ui.label(RichText::new("✓").strong());
                });
                for (label, col) in [
                    (&col_type, SortColumn::Type),
                    (&col_current, SortColumn::Current),
                    (&col_target, SortColumn::Target),
                    (&col_source, SortColumn::Source),
                    (&col_offset, SortColumn::Offset),
                    (&col_status, SortColumn::Status),
                ] {
                    header.col(|ui| {
                        if sortable_header_cell(
                            ui,
                            label,
                            active_sort_col == Some(col),
                            active_sort_asc,
                            dark_mode,
                        ) {
                            clicked_sort = Some(col);
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(26.0, row_count, |mut table_row| {
                    let row = &self.preview_rows[display_indices[table_row.index()]];
                    let mut checked = sel_map.get(&row.id).copied().unwrap_or(false);
                    let can_select = !matches!(row.status, PreviewStatus::Skipped(_));
                    let final_path_str = row.resolved_target_path.display().to_string();

                    table_row.col(|ui| {
                        if ui
                            .add_enabled(can_select, egui::Checkbox::without_text(&mut checked))
                            .changed()
                        {
                            toggle_queue.push((row.id, checked));
                        }
                    });

                    table_row.col(|ui| {
                        let (icon, kind_bg, tip_key) = match row.media_kind {
                            MediaKind::Image => {
                                (IconKind::Photo, Color32::from_rgb(37, 99, 235), "open-photo")
                            }
                            MediaKind::Video => {
                                (IconKind::Video, Color32::from_rgb(147, 51, 234), "open-video")
                            }
                        };
                        let (badge_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(26.0, 20.0), Sense::click());
                        let base_bg = if checked {
                            kind_bg
                        } else {
                            kind_bg.gamma_multiply(0.35)
                        };
                        let bg = if resp.hovered() {
                            base_bg.gamma_multiply(1.18)
                        } else {
                            base_bg
                        };
                        if ui.is_rect_visible(badge_rect) {
                            ui.painter()
                                .rect_filled(badge_rect, CornerRadius::same(5), bg);
                            paint_icon(
                                ui.painter(),
                                badge_rect.shrink2(Vec2::new(4.0, 2.5)),
                                icon,
                                Color32::WHITE,
                            );
                        }
                        let resp = resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(self.translator.t(tip_key));
                        if resp.clicked() && row.source_path.is_file() {
                            let _ = open::that(&row.source_path);
                        }
                    });

                    table_row.col(|ui| {
                        let cur_text = RichText::new(&row.original_name).monospace();
                        ui.label(if checked { cur_text } else { cur_text.weak() })
                            .on_hover_text(&row.original_name);
                    });

                    table_row.col(|ui| {
                        if !checked {
                            ui.label(
                                RichText::new(&final_path_str)
                                    .monospace()
                                    .weak()
                                    .strikethrough(),
                            )
                            .on_hover_text(&final_path_str);
                        } else {
                            let is_collision = row.status == PreviewStatus::CollisionResolved;
                            let job = build_diff_path_job(
                                &row.source_path,
                                &row.resolved_target_path,
                                is_collision,
                                dark_mode,
                            );
                            let hover = if is_collision {
                                format!(
                                    "{} → {}\n{}",
                                    row.base_target_name, row.resolved_target_name, final_path_str
                                )
                            } else {
                                final_path_str.clone()
                            };
                            ui.label(job).on_hover_text(hover);
                        }
                    });

                    table_row.col(|ui| {
                        let src_badge = row.resolved_time.source.badge();
                        let src_bg = match row.resolved_time.source {
                            DateSource::ExifDateTimeOriginal
                            | DateSource::ExifDateTimeDigitized
                            | DateSource::ExifDateTime => Color32::from_rgb(20, 83, 45),
                            DateSource::QuickTimeCreationDate | DateSource::Mp4MvhdUtc => {
                                Color32::from_rgb(30, 58, 138)
                            }
                            DateSource::Filename => Color32::from_rgb(14, 116, 144),
                            DateSource::Mtime | DateSource::FileCreated => Color32::from_rgb(180, 83, 9),
                            _ => Color32::from_rgb(71, 85, 105),
                        };
                        pill_badge(ui, src_badge, src_bg, Color32::WHITE);
                    });

                    table_row.col(|ui| {
                        let off_str = row
                            .resolved_time
                            .applied_offset
                            .map(format_offset)
                            .unwrap_or_else(|| "—".to_string());
                        ui.monospace(off_str);
                    });

                    table_row.col(|ui| {
                        let (status_key, st_bg) = if !checked
                            && !matches!(row.status, PreviewStatus::Skipped(_))
                        {
                            ("status-excluded", COLOR_INACTIVE_GRAY)
                        } else {
                            match row.status {
                                PreviewStatus::Rename => ("status-rename", COLOR_ACTIVE_GREEN),
                                PreviewStatus::Unchanged => {
                                    ("status-unchanged", Color32::from_rgb(71, 85, 105))
                                }
                                PreviewStatus::CollisionResolved => {
                                    ("status-collision", Color32::from_rgb(220, 38, 38))
                                }
                                PreviewStatus::Skipped(_) => {
                                    ("status-skipped", Color32::from_rgb(180, 83, 9))
                                }
                            }
                        };
                        pill_badge(ui, &self.translator.t(status_key), st_bg, Color32::WHITE);
                    });
                });
            });
            });

        for (id, val) in toggle_queue {
            self.set_selected(id, val);
        }
        if let Some(col) = clicked_sort {
            if self.sort_column == Some(col) {
                self.sort_asc = !self.sort_asc;
            } else {
                self.sort_column = Some(col);
                self.sort_asc = true;
            }
        }
    }

    fn render_update_banner(&mut self, ui: &mut egui::Ui) {
        let mut download_release: Option<ReleaseInfo> = None;

        match &self.update_state {
            UpdateState::Idle => {}
            UpdateState::Checking => {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.translator.t("update-checking"));
                });
            }
            UpdateState::UpToDate { version } => {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        self.translator
                            .t_args("update-up-to-date", &[("version", version.clone())]),
                    )
                    .color(Color32::from_rgb(34, 197, 94))
                    .strong(),
                );
            }
            UpdateState::Available { release } => {
                let release_clone = release.clone();
                let safe_url = sanitize_release_url(&release.html_url);
                let can_auto_update =
                    release.asset_download_url.is_some() && release.checksums_url.is_some();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.translator.t_args(
                            "update-available",
                            &[
                                ("version", release.version.clone()),
                                ("current", CURRENT_VERSION.to_string()),
                            ],
                        ))
                        .color(Color32::from_rgb(56, 189, 248))
                        .strong(),
                    );
                    if can_auto_update {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.translator.t("btn-install-update"))
                                        .color(Color32::WHITE)
                                        .strong(),
                                )
                                .fill(COLOR_ACTIVE_GREEN)
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            download_release = Some(release_clone);
                        }
                    } else if ui
                        .add(
                            egui::Button::new(
                                RichText::new(self.translator.t("btn-open-release"))
                                    .color(Color32::WHITE)
                                    .strong(),
                            )
                            .fill(Color32::from_rgb(37, 99, 235))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        let _ = open::that(&safe_url);
                    }
                });
            }
            UpdateState::Downloading => {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.translator.t("update-downloading"));
                });
            }
            UpdateState::ReadyToRestart { path } => {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.translator.t("update-ready"))
                            .color(Color32::from_rgb(34, 197, 94))
                            .strong(),
                    );
                    ui.monospace(path.display().to_string());
                });
            }
            UpdateState::Error(err) => {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            self.translator
                                .t_args("update-error", &[("error", err.clone())]),
                        )
                        .color(Color32::from_rgb(239, 68, 68)),
                    );
                    if ui.button(self.translator.t("btn-open-release")).clicked() {
                        let _ = open::that(RELEASES_PAGE_URL);
                    }
                });
            }
        }

        if let Some(rel) = download_release {
            self.start_update_download(rel);
        }
    }
}

fn sortable_header_cell(
    ui: &mut egui::Ui,
    label: &str,
    is_active: bool,
    asc: bool,
    dark: bool,
) -> bool {
    let available = ui.available_size();
    let size = Vec2::new(available.x.max(24.0), 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    if ui.is_rect_visible(rect) {
        let base_bg = if is_active {
            if dark {
                Color32::from_rgb(30, 58, 138)
            } else {
                Color32::from_rgb(219, 234, 254)
            }
        } else if resp.hovered() {
            if dark {
                Color32::from_rgb(51, 65, 85)
            } else {
                Color32::from_rgb(226, 232, 240)
            }
        } else if dark {
            Color32::from_rgb(30, 41, 59)
        } else {
            Color32::from_rgb(241, 245, 249)
        };

        ui.painter().rect_filled(rect, CornerRadius::same(5), base_bg);

        let text_color = if is_active {
            if dark {
                Color32::from_rgb(147, 197, 253)
            } else {
                Color32::from_rgb(29, 78, 216)
            }
        } else {
            ui.visuals().text_color()
        };

        let display = if is_active {
            format!("{label} {}", if asc { "▲" } else { "▼" })
        } else {
            label.to_string()
        };

        let clipped = ui.painter().with_clip_rect(rect.shrink2(Vec2::new(5.0, 0.0)));
        let galley = clipped.layout_no_wrap(display, egui::FontId::proportional(12.5), text_color);
        clipped.galley(
            Pos2::new(rect.min.x + 6.0, rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );
    }

    resp.clicked()
}

fn status_sort_rank(status: PreviewStatus) -> u8 {
    match status {
        PreviewStatus::CollisionResolved => 0,
        PreviewStatus::Rename => 1,
        PreviewStatus::Unchanged => 2,
        PreviewStatus::Skipped(_) => 3,
    }
}

fn apply_modern_style(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);
    visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_style(style);
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.2} Mo", b / MB)
    } else if b >= KB {
        format!("{:.1} Ko", b / KB)
    } else {
        format!("{bytes} o")
    }
}

/// Splits `target` into `(common_prefix, changed_middle, common_suffix)` relative to `orig`
/// using UTF-8 character boundaries (safe for accented and CJK filenames).
fn diff_segments<'a>(orig: &str, target: &'a str) -> (&'a str, &'a str, &'a str) {
    let orig_chars: Vec<char> = orig.chars().collect();
    let target_chars: Vec<(usize, char)> = target.char_indices().collect();

    let mut prefix_len = 0;
    while prefix_len < orig_chars.len()
        && prefix_len < target_chars.len()
        && orig_chars[prefix_len] == target_chars[prefix_len].1
    {
        prefix_len += 1;
    }

    let mut suffix_len = 0;
    while suffix_len < (orig_chars.len() - prefix_len)
        && suffix_len < (target_chars.len() - prefix_len)
        && orig_chars[orig_chars.len() - 1 - suffix_len]
            == target_chars[target_chars.len() - 1 - suffix_len].1
    {
        suffix_len += 1;
    }

    let prefix_byte = if prefix_len == target_chars.len() {
        target.len()
    } else {
        target_chars[prefix_len].0
    };
    let suffix_byte = if suffix_len == 0 {
        target.len()
    } else {
        target_chars[target_chars.len() - suffix_len].0
    };

    (
        &target[..prefix_byte],
        &target[prefix_byte..suffix_byte],
        &target[suffix_byte..],
    )
}

/// Builds a color-highlighted `LayoutJob` for the final target path, clearly coloring
/// what differs from `source_path` (changed directory in cyan, changed filename part in
/// emerald green or red on collision, unchanged parts in muted gray).
fn build_diff_path_job(
    source_path: &Path,
    target_path: &Path,
    is_collision: bool,
    dark: bool,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font_id = egui::FontId::monospace(12.5);

    let muted_color = if dark {
        Color32::from_rgb(148, 163, 184)
    } else {
        Color32::from_rgb(100, 116, 139)
    };
    let dir_changed_color = if dark {
        Color32::from_rgb(56, 189, 248)
    } else {
        Color32::from_rgb(2, 132, 199)
    };
    let name_changed_color = if is_collision {
        Color32::from_rgb(239, 68, 68)
    } else if dark {
        Color32::from_rgb(52, 211, 153)
    } else {
        Color32::from_rgb(5, 150, 105)
    };

    let fmt_muted = egui::TextFormat::simple(font_id.clone(), muted_color);
    let fmt_dir_diff = egui::TextFormat::simple(font_id.clone(), dir_changed_color);
    let fmt_name_diff = egui::TextFormat::simple(font_id, name_changed_color);

    let src_parent = source_path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let dst_parent = target_path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let sep = std::path::MAIN_SEPARATOR;

    if !dst_parent.is_empty() {
        let dir_with_sep = if dst_parent.ends_with(sep) {
            dst_parent.clone()
        } else {
            format!("{dst_parent}{sep}")
        };
        if src_parent == dst_parent {
            job.append(&dir_with_sep, 0.0, fmt_muted.clone());
        } else {
            let (pre, mid, suf) = diff_segments(&src_parent, &dir_with_sep);
            if !pre.is_empty() {
                job.append(pre, 0.0, fmt_muted.clone());
            }
            if !mid.is_empty() {
                job.append(mid, 0.0, fmt_dir_diff);
            }
            if !suf.is_empty() {
                job.append(suf, 0.0, fmt_muted.clone());
            }
        }
    }

    let src_name = source_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dst_name = target_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let (pre, mid, suf) = diff_segments(&src_name, &dst_name);
    if !pre.is_empty() {
        job.append(pre, 0.0, fmt_muted.clone());
    }
    if !mid.is_empty() {
        job.append(mid, 0.0, fmt_name_diff);
    }
    if !suf.is_empty() {
        job.append(suf, 0.0, fmt_muted);
    }

    job
}

#[cfg(test)]
mod diff_tests {
    use super::diff_segments;

    #[test]
    fn diff_segments_highlights_only_changed_parts_utf8_safely() {
        assert_eq!(diff_segments("IMG_1.jpg", "IMG_1_1.jpg"), ("IMG_1", "_1", ".jpg"));
        assert_eq!(diff_segments("photo.jpg", "photo.webp"), ("photo.", "webp", ""));
        assert_eq!(diff_segments("Été.jpg", "Été_1.jpg"), ("Été", "_1", ".jpg"));
        assert_eq!(diff_segments("same.jpg", "same.jpg"), ("same.jpg", "", ""));
    }
}
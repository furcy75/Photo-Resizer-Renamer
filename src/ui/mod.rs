//! `eframe` / `egui` desktop UI with live 5-language switching, Sponsor button,
//! opt-in GitHub Releases updater (with automatic SHA-256 verified update), and live rename preview.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use egui::{Color32, RichText};
use walkdir::WalkDir;

use crate::config::StoragePaths;
use crate::i18n::{Language, Translator};
use crate::media::{ClassifiedMedia, classify_extension};
use crate::metadata::read_raw_timestamp;
use crate::rename_preview::{
    PreviewInput, PreviewRow, PreviewStatus, RenamePreset, build_rename_preview,
    plan_atomic_renames,
};
use crate::updater::{
    CURRENT_VERSION, DistributionKind, RELEASES_PAGE_URL, ReleaseInfo, SPONSOR_URL,
    UpdateCheckOutcome, UpdateState, check_latest_release, download_and_verify_update,
};
use crate::wall_clock::{MediaKind, TimeResolutionConfig, TravelTimeZone, format_offset};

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

enum UpdateEvent {
    CheckFinished(Result<UpdateCheckOutcome, String>),
    DownloadFinished(Result<PathBuf, String>),
}

pub struct PhotoResizerApp {
    pub storage: StoragePaths,
    pub dist: DistributionKind,
    pub translator: Translator,
    pub rename_preset: RenamePreset,
    pub time_config: TimeResolutionConfig,
    pub travel_tz_choice: String,
    pub dry_run: bool,
    pub auto_check_updates: bool,
    pub update_state: UpdateState,
    update_rx: Option<Receiver<UpdateEvent>>,
    inputs: Vec<PreviewInput>,
    seen_canonical: HashSet<PathBuf>,
    next_id: usize,
    preview_rows: Vec<PreviewRow>,
    preview_dirty: bool,
    last_action_message: Option<String>,
}

impl PhotoResizerApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, storage: StoragePaths) -> Self {
        let dist = DistributionKind::detect(storage.portable);
        let lang = Language::detect_os();
        Self {
            storage,
            dist,
            translator: Translator::new(lang),
            rename_preset: RenamePreset::default(),
            time_config: TimeResolutionConfig::default(),
            travel_tz_choice: "UTC".to_string(),
            dry_run: true,
            auto_check_updates: false,
            update_state: UpdateState::Idle,
            update_rx: None,
            inputs: Vec::new(),
            seen_canonical: HashSet::new(),
            next_id: 1,
            preview_rows: Vec::new(),
            preview_dirty: false,
            last_action_message: None,
        }
    }

    fn start_update_check(&mut self) {
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        ) {
            return;
        }
        self.update_state = UpdateState::Checking;
        let dist = self.dist;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);

        std::thread::spawn(move || {
            let res = check_latest_release(dist).map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::CheckFinished(res));
        });
    }

    fn start_update_download(&mut self, release: ReleaseInfo) {
        if matches!(self.update_state, UpdateState::Downloading) {
            return;
        }
        self.update_state = UpdateState::Downloading;
        let dist = self.dist;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);

        std::thread::spawn(move || {
            let res = download_and_verify_update(&release, dist).map_err(|e| e.to_string());
            let _ = tx.send(UpdateEvent::DownloadFinished(res));
        });
    }

    fn poll_update_events(&mut self) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        if let Ok(event) = rx.try_recv() {
            match event {
                UpdateEvent::CheckFinished(Ok(UpdateCheckOutcome::UpToDate { current })) => {
                    self.update_state = UpdateState::UpToDate { version: current };
                }
                UpdateEvent::CheckFinished(Ok(UpdateCheckOutcome::UpdateAvailable {
                    release,
                    ..
                })) => {
                    self.update_state = UpdateState::Available { release };
                }
                UpdateEvent::CheckFinished(Err(err)) => {
                    self.update_state = UpdateState::Error(err);
                }
                UpdateEvent::DownloadFinished(Ok(path)) => {
                    self.update_state = UpdateState::ReadyToRestart {
                        downloaded_path: path,
                    };
                }
                UpdateEvent::DownloadFinished(Err(err)) => {
                    self.update_state = UpdateState::Error(err);
                }
            }
            self.update_rx = None;
        }
    }

    fn ingest_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if path.is_dir() {
                for entry in WalkDir::new(&path)
                    .follow_links(false)
                    .into_iter()
                    .flatten()
                {
                    if entry.file_type().is_file() {
                        self.ingest_single_file(entry.path());
                    }
                }
            } else if path.is_file() {
                self.ingest_single_file(&path);
            }
        }
        self.preview_dirty = true;
    }

    fn ingest_single_file(&mut self, path: &Path) {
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

        let raw_timestamp = read_raw_timestamp(path, media_kind);
        let target_dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let output_extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let id = self.next_id;
        self.next_id += 1;

        self.inputs.push(PreviewInput {
            id,
            source_path: path.to_path_buf(),
            target_dir,
            output_extension,
            raw_timestamp,
            pre_skip,
        });
    }

    fn refresh_preview_if_needed(&mut self) {
        if self.preview_dirty {
            self.preview_rows =
                build_rename_preview(&self.inputs, self.rename_preset, &self.time_config);
            self.preview_dirty = false;
        }
    }

    fn execute_batch(&mut self) {
        self.refresh_preview_if_needed();
        if self.dry_run {
            let steps = plan_atomic_renames(&self.preview_rows);
            self.last_action_message = Some(format!(
                "Dry-run: {} opérations planifiées (0 écriture disque).",
                steps.len()
            ));
            return;
        }

        let steps = plan_atomic_renames(&self.preview_rows);
        let mut ok_count = 0usize;
        let mut errors = Vec::new();
        for step in &steps {
            match std::fs::rename(&step.from, &step.to) {
                Ok(()) => ok_count += 1,
                Err(e) => errors.push(format!("{} -> {}: {e}", step.from.display(), step.to.display())),
            }
        }

        if errors.is_empty() {
            self.last_action_message = Some(format!("OK: {ok_count} opérations exécutées."));
            self.inputs.clear();
            self.seen_canonical.clear();
            self.preview_rows.clear();
        } else {
            self.last_action_message = Some(format!(
                "{ok_count} OK, {} erreur(s): {}",
                errors.len(),
                errors[0]
            ));
        }
    }
}

impl eframe::App for PhotoResizerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_update_events();
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        ) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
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

        // Top bar: title, mode badge, language switcher, update check, Sponsor button
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading(self.translator.t("app-title"));
                ui.label(
                    RichText::new(if self.storage.portable {
                        self.translator.t("mode-portable")
                    } else {
                        self.translator.t("mode-standard")
                    })
                    .small()
                    .weak(),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // ♥ Sponsor button
                    let sponsor_btn = egui::Button::new(
                        RichText::new(self.translator.t("btn-sponsor"))
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(219, 39, 119));
                    if ui.add(sponsor_btn).on_hover_text(SPONSOR_URL).clicked() {
                        let _ = open::that(SPONSOR_URL);
                    }

                    // Check for updates button
                    let checking = matches!(
                        self.update_state,
                        UpdateState::Checking | UpdateState::Downloading
                    );
                    if ui
                        .add_enabled(
                            !checking,
                            egui::Button::new(self.translator.t("btn-check-updates")),
                        )
                        .clicked()
                    {
                        self.start_update_check();
                    }

                    // Language switcher (5 languages, instant live update)
                    let current_lang = self.translator.language();
                    egui::ComboBox::from_id_salt("language_selector")
                        .selected_text(current_lang.native_name())
                        .width(110.0)
                        .show_ui(ui, |ui| {
                            for lang in Language::ALL {
                                if ui
                                    .selectable_label(current_lang == lang, lang.native_name())
                                    .clicked()
                                {
                                    self.translator.set_language(lang);
                                }
                            }
                        });
                });
            });

            // Update status bar when active
            self.render_update_banner(ui);
            ui.add_space(4.0);
        });

        // Left settings panel
        egui::SidePanel::left("settings_panel")
            .resizable(true)
            .default_width(290.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.strong(self.translator.t("section-presets"));
                    ui.add_space(4.0);

                    let mut preset_changed = false;
                    preset_changed |= ui
                        .radio_value(
                            &mut self.rename_preset,
                            RenamePreset::CameraImg,
                            self.translator.t("preset-camera-img"),
                        )
                        .changed();
                    preset_changed |= ui
                        .radio_value(
                            &mut self.rename_preset,
                            RenamePreset::Compact,
                            self.translator.t("preset-compact"),
                        )
                        .changed();
                    preset_changed |= ui
                        .radio_value(
                            &mut self.rename_preset,
                            RenamePreset::Readable,
                            self.translator.t("preset-readable"),
                        )
                        .changed();
                    if preset_changed {
                        self.preview_dirty = true;
                    }

                    ui.separator();
                    ui.strong(self.translator.t("section-timezone"));
                    ui.add_space(4.0);

                    ui.label(self.translator.t("label-travel-tz"));
                    let mut tz_changed = false;
                    egui::ComboBox::from_id_salt("travel_tz_selector")
                        .selected_text(&self.travel_tz_choice)
                        .show_ui(ui, |ui| {
                            for tz in TRAVEL_TZ_CHOICES {
                                if ui
                                    .selectable_value(
                                        &mut self.travel_tz_choice,
                                        tz.to_string(),
                                        tz,
                                    )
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
                        self.preview_dirty = true;
                    }

                    if ui
                        .checkbox(
                            &mut self.time_config.mvhd_is_already_local,
                            self.translator.t("label-mvhd-local"),
                        )
                        .changed()
                    {
                        self.preview_dirty = true;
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
                            self.preview_dirty = true;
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
                            self.preview_dirty = true;
                        }
                    });

                    ui.separator();
                    ui.checkbox(&mut self.dry_run, self.translator.t("label-dry-run"));
                    ui.checkbox(
                        &mut self.auto_check_updates,
                        self.translator.t("label-auto-check-updates"),
                    );
                });
            });

        // Bottom summary bar
        egui::TopBottomPanel::bottom("bottom_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let total = self.preview_rows.len();
                let renames = self
                    .preview_rows
                    .iter()
                    .filter(|r| r.status == PreviewStatus::Rename)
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
                let skipped = self
                    .preview_rows
                    .iter()
                    .filter(|r| matches!(r.status, PreviewStatus::Skipped(_)))
                    .count();

                ui.label(self.translator.t_args(
                    "summary-counts",
                    &[
                        ("total", total.to_string()),
                        ("renames", renames.to_string()),
                        ("collisions", collisions.to_string()),
                        ("unchanged", unchanged.to_string()),
                        ("skipped", skipped.to_string()),
                    ],
                ));

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("v{CURRENT_VERSION}")).small().weak());
                });
            });
        });

        // Main live preview panel
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button(self.translator.t("btn-add-files")).clicked() {
                    if let Some(files) = rfd::FileDialog::new().pick_files() {
                        self.ingest_paths(files);
                    }
                }
                if ui.button(self.translator.t("btn-add-folder")).clicked() {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        self.ingest_paths(vec![folder]);
                    }
                }
                if ui
                    .add_enabled(
                        !self.inputs.is_empty(),
                        egui::Button::new(self.translator.t("btn-clear")),
                    )
                    .clicked()
                {
                    self.inputs.clear();
                    self.seen_canonical.clear();
                    self.preview_rows.clear();
                    self.last_action_message = None;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let run_label = if self.dry_run {
                        self.translator.t("btn-run-dry")
                    } else {
                        self.translator.t("btn-run-apply")
                    };
                    if ui
                        .add_enabled(!self.preview_rows.is_empty(), egui::Button::new(run_label))
                        .clicked()
                    {
                        self.execute_batch();
                    }
                });
            });

            if let Some(msg) = &self.last_action_message {
                ui.add_space(4.0);
                ui.label(RichText::new(msg).strong());
            }

            ui.separator();

            if self.preview_rows.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(self.translator.t("drop-hint")).weak());
                });
            } else {
                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("preview_table")
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(self.translator.t("col-type"));
                            ui.strong(self.translator.t("col-current"));
                            ui.strong(self.translator.t("col-target"));
                            ui.strong(self.translator.t("col-source"));
                            ui.strong(self.translator.t("col-offset"));
                            ui.strong(self.translator.t("col-status"));
                            ui.end_row();

                            for row in &self.preview_rows {
                                let kind_badge = match row.media_kind {
                                    MediaKind::Image => "[IMG]",
                                    MediaKind::Video => "[VID]",
                                };
                                ui.monospace(kind_badge);
                                ui.monospace(&row.original_name);

                                if row.status == PreviewStatus::CollisionResolved {
                                    ui.monospace(
                                        RichText::new(&row.resolved_target_name)
                                            .color(Color32::from_rgb(220, 38, 38))
                                            .strong(),
                                    )
                                    .on_hover_text(format!(
                                        "{} → {}",
                                        row.base_target_name, row.resolved_target_name
                                    ));
                                } else {
                                    ui.monospace(&row.resolved_target_name);
                                }

                                ui.label(row.resolved_time.source.badge());
                                let off_str = row
                                    .resolved_time
                                    .applied_offset
                                    .map(format_offset)
                                    .unwrap_or_else(|| "—".to_string());
                                ui.monospace(off_str);

                                let status_key = match row.status {
                                    PreviewStatus::Rename => "status-rename",
                                    PreviewStatus::Unchanged => "status-unchanged",
                                    PreviewStatus::CollisionResolved => "status-collision",
                                    PreviewStatus::Skipped(_) => "status-skipped",
                                };
                                ui.label(self.translator.t(status_key));
                                ui.end_row();
                            }
                        });
                });
            }
        });
    }
}

impl PhotoResizerApp {
    fn render_update_banner(&mut self, ui: &mut egui::Ui) {
        let mut download_release: Option<ReleaseInfo> = None;

        match &self.update_state {
            UpdateState::Idle => {}
            UpdateState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.translator.t("update-checking"));
                });
            }
            UpdateState::UpToDate { version } => {
                ui.label(
                    RichText::new(
                        self.translator
                            .t_args("update-up-to-date", &[("version", version.clone())]),
                    )
                    .color(Color32::from_rgb(22, 163, 74)),
                );
            }
            UpdateState::Available { release } => {
                let release_clone = release.clone();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.translator.t_args(
                            "update-available",
                            &[
                                ("version", release.version.clone()),
                                ("current", CURRENT_VERSION.to_string()),
                            ],
                        ))
                        .strong(),
                    );
                    if self.dist.supports_auto_apply()
                        && release.asset_download_url.is_some()
                        && release.checksums_url.is_some()
                    {
                        if ui.button(self.translator.t("btn-install-update")).clicked() {
                            download_release = Some(release_clone.clone());
                        }
                    }
                    if ui.button(self.translator.t("btn-open-release")).clicked() {
                        let _ = open::that(&release_clone.html_url);
                    }
                });
            }
            UpdateState::Downloading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.translator.t("update-downloading"));
                });
            }
            UpdateState::ReadyToRestart { downloaded_path } => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.translator.t("update-ready"))
                            .color(Color32::from_rgb(22, 163, 74))
                            .strong(),
                    );
                    ui.monospace(downloaded_path.display().to_string());
                });
            }
            UpdateState::Error(err) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            self.translator
                                .t_args("update-error", &[("error", err.clone())]),
                        )
                        .color(Color32::from_rgb(220, 38, 38)),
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

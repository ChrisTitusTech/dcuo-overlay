//! Secondary windows (Settings, About, Log) and the Diagnostics tab extracted from application.rs.
use super::{
    Probe, desktop_backend, evidence_line, map_evidence_header, optional, row,
    sanitized_session_diagnostics,
};
use crate::{map_view::MapView, settings::Settings};
use eframe::egui;

impl Probe {
    pub(super) fn draw_settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.settings;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_width(440.0)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.small("Preferences contain no character names, process IDs or location observations.");
                ui.add_space(4.0);
                crate::theme::card(ui, |ui| {
                    crate::theme::section_title(ui, "Appearance");
                    if ui
                        .add(egui::Slider::new(&mut self.scale, 0.75..=2.0).text("UI scale"))
                        .changed()
                    {
                        ui.ctx().set_zoom_factor(self.scale);
                    }
                    if ui
                        .checkbox(&mut self.preferences.dark_mode, "Dark theme")
                        .changed()
                    {
                        crate::theme::apply_theme(ui.ctx(), self.preferences.dark_mode);
                    }
                });
                ui.add_space(4.0);
                crate::theme::card(ui, |ui| {
                    crate::theme::section_title(ui, "Connection & API");
                    ui.label("API base URL");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.base)
                            .desired_width(f32::INFINITY)
                            .char_limit(2048),
                    );
                    ui.label("Reference world ID");
                    ui.add(egui::TextEdit::singleline(&mut self.world).char_limit(10));
                    ui.add(
                        egui::Slider::new(&mut self.preferences.poll_ms, 100..=2000)
                            .text("Idle refresh (ms)"),
                    );
                    if ui
                        .checkbox(
                            &mut self.preferences.auto_reconnect,
                            "Reconnect after the game restarts",
                        )
                        .changed()
                    {
                        self.controller
                            .set_auto_reconnect(self.preferences.auto_reconnect);
                    }
                    ui.small("Startup automatically connects when one supported game session is running. Disconnect stops automatic connection.");
                });
                ui.add_space(4.0);
                crate::theme::card(ui, |ui| {
                    crate::theme::section_title(ui, "Maps");
                    ui.checkbox(
                        &mut self.preferences.auto_import_maps,
                        "Automatically load the current area's installed map",
                    );
                    ui.label("Installed map source (CookedPC directory)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preferences.map_source)
                            .desired_width(f32::INFINITY)
                            .char_limit(4096),
                    );
                    ui.small("Detected from the connected game when available. Apply preferences to change automatic loading.");
                    ui.label("Local map catalog");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.map.catalog_path)
                            .desired_width(f32::INFINITY)
                            .char_limit(4096),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Apply and save").clicked() {
                        self.save_preferences();
                    }
                    if ui.button("Reset to defaults").clicked() {
                        self.preferences = Settings::default();
                        self.combat.replace_config(self.preferences.combat.clone());
                        self.combat.set_only_monsters(self.preferences.only_monsters);
                        self.dock_open = self.preferences.dock_open;
                        self.character.faction = self.preferences.feat_faction.clone();
                        self.base = self.preferences.api_base.clone();
                        self.world = self.preferences.world.clone();
                        self.scale = self.preferences.ui_scale;
                        self.map = MapView::new(String::new());
                        self.detected_map_source_for = None;
                        self.controller.set_auto_reconnect(false);
                        ui.ctx().set_zoom_factor(self.scale);
                        crate::theme::apply_theme(ui.ctx(), true);
                        self.save_preferences();
                    }
                });
                ui.small("Reset clears preferences; imported map files are kept.");
                if let Some(status) = self.active_preference_status() {
                    ui.label(status);
                }
            });
        self.settings = open;
    }

    pub(super) fn draw_about_window(&mut self, ctx: &egui::Context) {
        let mut open = self.about;
        egui::Window::new("About DCUO Companion")
            .open(&mut open)
            .default_width(440.0)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.strong(format!("DCUO Companion {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(4.0);
                ui.label("Linux and Windows companion application for DC Universe Online. API reference data and live memory observations are independently labeled.");
                ui.label("Map help: installed area maps load automatically when connected, or load a local schema-version 1 catalog in Map. Drag to pan, scroll to zoom and use Fit to reset.");
                ui.label("Connection help: startup finds and connects to one supported game session automatically. If several sessions are running, choose the game and connect. API lookup uses an exact character name and world.");
                ui.small("Keyboard: Tab / Shift+Tab moves between controls; Space or Enter activates; Ctrl+Shift+F9 stops combat immediately.");
            });
        self.about = open;
    }

    pub(super) fn draw_log_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_log;
        egui::Window::new("Log")
            .open(&mut open)
            .default_width(580.0)
            .default_height(320.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    crate::theme::section_title(ui, "Combat & Input Trace");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Clear").clicked() {
                            crate::combat_log::clear();
                        }
                        if ui.small_button("Copy").clicked() {
                            let text = crate::combat_log::recent().join("\n");
                            ui.ctx().copy_text(text);
                        }
                    });
                });
                if let Some(path) = crate::combat_log::log_path() {
                    ui.small(format!("File: {}", path.display()));
                }
                ui.separator();
                let entries = crate::combat_log::recent();
                if entries.is_empty() {
                    ui.small("No combat events recorded yet.");
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("combat_trace_log_scroll")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for entry in &entries {
                                ui.label(egui::RichText::new(entry).monospace().size(10.5));
                            }
                        });
                }
            });
        self.show_log = open;
    }

    pub(super) fn draw_diagnostics_tab(&mut self, ui: &mut egui::Ui, view: &crate::session::View) {
        let p = crate::theme::Palette::of(ui);
        crate::theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                crate::theme::section_title(ui, "Process & Build Evidence");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::theme::pill(ui, "READ-ONLY VERIFICATION", p.accent, p.accent_bg);
                });
            });
            egui::Grid::new("build")
                .spacing([18.0, 5.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        "Connection",
                        if view.connected {
                            "Connected"
                        } else {
                            "Disconnected"
                        },
                    );
                    row(ui, "Selected PID", optional(&view.selected_pid));
                    if let Some(build) = &view.build {
                        row(ui, "Build PID", build.pid);
                        row(
                            ui,
                            "Executable size",
                            format!("{} bytes", build.executable_bytes),
                        );
                        row(ui, "PE machine", format!("0x{:04x}", build.machine));
                        row(ui, "Read-only header", build.header_access);
                    }
                });
            if let Some(build) = &view.build {
                ui.add_space(4.0);
                ui.small("Executable SHA-256");
                ui.add(egui::Label::new(egui::RichText::new(&build.sha256).monospace()).wrap());
            }
            ui.small("A fingerprint and readable header do not establish a supported character or map profile.");
        });
        ui.add_space(5.0);
        crate::theme::card(ui, |ui| {
            crate::theme::section_title(ui, "Memory Resources");
            ui.small(
                "Read-only controlled-pawn chain observations; values are not API comparisons.",
            );
            ui.label(&view.native_status);
            if let Some(sample) = &view.native {
                ui.small(format!(
                    "Sample age: {:.2}s",
                    sample.observed_at.elapsed().as_secs_f64()
                ));
                egui::Grid::new("memory_resources")
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        row(
                            ui,
                            "Health",
                            format!("{:.0} / {:.0}", sample.health, sample.max_health),
                        );
                        row(
                            ui,
                            "Power",
                            format!("{:.0} / {:.0}", sample.power, sample.max_power),
                        );
                    });
                let health = if sample.max_health > 0.0 {
                    (sample.health / sample.max_health).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let power = if sample.max_power > 0.0 {
                    (sample.power / sample.max_power).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                ui.add(egui::ProgressBar::new(health).text("Health"));
                ui.add(egui::ProgressBar::new(power).text("Power"));
            } else {
                ui.small("No fresh resource sample available.");
            }
        });
        ui.add_space(5.0);
        crate::theme::card(ui, |ui| {
            crate::theme::section_title(ui, "Map & Ground Spawn Evidence");
            evidence_line(ui, &view.status, false);
            map_evidence_header(ui, view);
            let reader_status = view
                .native
                .as_ref()
                .map(|n| n.ground_spawns_status.as_str())
                .unwrap_or("Waiting for a fresh ground spawn sample");
            evidence_line(
                ui,
                format!(
                    "{} / 1024 cached last-seen locations / {}",
                    self.spawn_cache.entries().len(),
                    if self.preferences.show_ground_spawns {
                        reader_status
                    } else {
                        "Ground spawns off"
                    }
                ),
                false,
            );
        });
        ui.add_space(5.0);
        crate::theme::card(ui, |ui| {
            crate::theme::section_title(ui, "Name-Byte Evidence");
            ui.small("A matching string can be cached or unrelated. It does not prove the current character.");
            if ui
                .add_enabled(
                    view.connected && !view.busy && !view.paused && !self.name.trim().is_empty(),
                    egui::Button::new("Scan next bounded step"),
                )
                .clicked()
            {
                self.controller.scan_name(&self.name);
            }
            if let Some(scan) = &view.scan {
                ui.label(&scan.status);
                let fraction = if scan.total_bytes > 0 {
                    scan.bytes_scanned as f32 / scan.total_bytes as f32
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).text(format!(
                        "{} / {} bytes",
                        scan.bytes_scanned, scan.total_bytes
                    )),
                );
                ui.small(format!(
                    "UTF-8 hits: {} / UTF-16 hits: {} / candidates: {}",
                    scan.utf8_hits, scan.utf16_hits, scan.candidate_count
                ));
                if let Some(name) = &scan.observed_name {
                    ui.label(format!("Observed string: {name} (unverified)"));
                }
            }
        });
        ui.add_space(5.0);
        crate::theme::card(ui, |ui| {
            crate::theme::section_title(ui, "Application & Sanitized Diagnostics");
            ui.small(format!(
                "Version {} / {} / OpenGL · Uptime {:.0}s",
                env!("CARGO_PKG_VERSION"),
                desktop_backend(),
                self.started.elapsed().as_secs_f64()
            ));
            let diagnostic = format!(
                "{}{}",
                sanitized_session_diagnostics(view),
                self.map
                    .sanitized_diagnostics(Some(crate::native::PROFILE_ID))
            );
            ui.horizontal(|ui| {
                ui.small("Safe to share (no character names or PIDs):");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(diagnostic.clone());
                    }
                });
            });
            ui.monospace(&diagnostic);
        });
    }
}

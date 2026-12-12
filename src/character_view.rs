//! Character reference and On Duty feats; all retrieval remains outside the view.
use crate::{
    api::CharacterReference,
    feat_progress::Progress,
    feats::{Catalog, Category, Completion},
};
use eframe::egui;
use std::collections::HashSet;

pub struct CharacterView {
    pub show_completed: bool,
    pub search: String,
    /// Saved display selection; empty means all factions, not live identity proof.
    pub faction: String,
    category: Category,
    catalog: Result<Catalog, String>,
}
impl Default for CharacterView {
    fn default() -> Self {
        Self {
            show_completed: false,
            search: String::new(),
            faction: String::new(),
            category: Category::Solo,
            catalog: Category::Solo.catalog(),
        }
    }
}
impl CharacterView {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        reference: Option<&CharacterReference>,
        progress: Option<&Progress>,
        status: &str,
        live: Option<&crate::feat_memory::Snapshot>,
    ) -> bool {
        let p = crate::theme::Palette::of(ui);
        let mut refresh = false;
        crate::theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if live.is_some() {
                    ui.strong("Current in-game character");
                    crate::theme::pill(ui, "Live memory", p.green, p.green_bg);
                } else if let Some(character) = reference {
                    ui.strong(&character.name);
                    crate::theme::pill(
                        ui,
                        &format!(
                            "CR {} · SP {}",
                            number(character.combat_rating),
                            number(character.skill_points)
                        ),
                        p.accent,
                        p.accent_bg,
                    );
                } else {
                    ui.label(
                        egui::RichText::new("Look up a character to see completion status.")
                            .color(p.muted),
                    );
                }
                if live.is_none() {
                    refresh = ui
                        .add_enabled(reference.is_some(), egui::Button::new("Refresh feats"))
                        .clicked();
                }
            });
            if reference.is_some() && live.is_none() {
                ui.small(
                    "API character reference; not proof of the currently controlled character.",
                );
            }
            if let Some(character) = reference {
                ui.collapsing("API character details", |ui| {
                    ui.label(format!(
                        "Reference: {} | CR {} | SP {}",
                        character.name,
                        number(character.combat_rating),
                        number(character.skill_points)
                    ));
                    ui.small("This reference is separate from the current in-game character.");
                    egui::Grid::new("character-reference-details").show(ui, |ui| {
                        for (label, value) in [
                            ("Power", character.power.as_deref()),
                            ("Movement", character.movement.as_deref()),
                            ("Alignment", character.alignment.as_deref()),
                            ("League", character.league.as_deref()),
                        ] {
                            ui.label(label);
                            ui.label(value.unwrap_or("Unknown"));
                            ui.end_row();
                        }
                        ui.label("Reference maximum health");
                        ui.label(
                            character
                                .health
                                .map_or_else(|| "Unknown".into(), |n| n.to_string()),
                        );
                        ui.end_row();
                        ui.label("Reference maximum power");
                        ui.label(
                            character
                                .power_max
                                .map_or_else(|| "Unknown".into(), |n| n.to_string()),
                        );
                        ui.end_row();
                    });
                });
            }
            if let Some(live) = live {
                ui.small(format!(
                    "Completion from game memory ({}s ago) · Account-only completions are excluded.",
                    live.observed_at.elapsed().as_secs()
                ));
            } else {
                match (reference, progress) {
                    (Some(character), Some(progress)) if progress.character_id == character.id => {
                        ui.small(format!(
                            "Completion received {}s ago. Source freshness unknown.",
                            progress.received_at.elapsed().as_secs()
                        ));
                    }
                    _ => {
                        ui.small("Completion unavailable. Source freshness unknown.");
                    }
                }
                if !status.is_empty() {
                    ui.label(status);
                }
            }
        });
        ui.add_space(5.0);
        crate::theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::theme::section_title(ui, "On Duty Feats");
                for category in Category::ALL {
                    if ui
                        .selectable_value(&mut self.category, category, category.label())
                        .changed()
                    {
                        self.catalog = category.catalog();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .desired_width(170.0)
                        .hint_text("Search missions & feats"),
                );
                egui::ComboBox::from_id_salt("character-feat-faction")
                    .width(72.0)
                    .selected_text(if self.faction.eq_ignore_ascii_case("Hero") {
                        "Hero"
                    } else if self.faction.eq_ignore_ascii_case("Villain") {
                        "Villain"
                    } else {
                        "All"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.faction, String::new(), "All");
                        ui.selectable_value(&mut self.faction, "Hero".into(), "Hero");
                        ui.selectable_value(&mut self.faction, "Villain".into(), "Villain");
                    });
                ui.checkbox(&mut self.show_completed, "Show done");
            });
            ui.small("Faction is a saved filter selection, not proof from live memory.");
        });
        let catalog = match &self.catalog {
            Ok(catalog) => catalog,
            Err(error) => {
                ui.label(error);
                return refresh;
            }
        };
        // Shared feats belong under each applicable mission but count once in the summary.
        let mut seen = HashSet::new();
        let mut total_feats = 0;
        let mut identified_feats = 0;
        for feat in catalog.missions.iter().flat_map(|mission| &mission.feats) {
            if feat.id.as_deref().is_some_and(|id| !seen.insert(id)) {
                continue;
            }
            total_feats += 1;
            if live.map_or_else(
                || feat.id.is_some(),
                |live| crate::feats::memory_entry(feat, live).is_some(),
            ) {
                identified_feats += 1;
            }
        }
        ui.small(format!(
            "Catalog incomplete: {} missions, {} documented feats. Completion available for {} feats. Reviewed {}.",
            catalog.missions.len(), total_feats, identified_feats, catalog.reviewed_on
        ));
        let mut counts = [0usize; 3];
        let missions = catalog.sorted_missions(reference, progress, live, Some(&self.faction));
        seen.clear();
        for row in &missions {
            for (feat, state) in &row.feats {
                if feat.id.as_deref().is_some_and(|id| !seen.insert(id)) {
                    continue;
                }
                counts[match state {
                    Completion::Incomplete => 0,
                    Completion::Completed => 1,
                    Completion::Unknown => 2,
                }] += 1;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.small("Only confirmed incomplete feats count toward remaining points.");
            ui.colored_label(egui::Color32::GOLD, format!("{} incomplete", counts[0]));
            ui.colored_label(
                egui::Color32::LIGHT_GREEN,
                format!("{} completed", counts[1]),
            );
            ui.weak(format!("{} unknown", counts[2]));
        });
        egui::ScrollArea::vertical()
            .id_salt(("character-feats", self.category))
            .show(ui, |ui| {
                let mut count = 0;
                let query = self.search.trim().to_lowercase();
                for row in missions {
                    let mission = row.mission;
                    let mut feats = row.feats;
                    feats.retain(|(feat, state)| {
                        mission.matches_filters(feat, *state, &query, self.show_completed)
                    });
                    let coverage_gap = mission.feats.is_empty()
                        && (query.is_empty() || mission.name.to_lowercase().contains(&query));
                    if feats.is_empty() && !coverage_gap {
                        continue;
                    }
                    count += 1;
                    ui.push_id((self.category, &mission.key), |ui| {
                        let entry = match (mission.min_cr, mission.min_level) {
                            (Some(cr), Some(level)) => {
                                format!("Normal minimum CR {cr}; minimum level {level}")
                            }
                            (Some(cr), None) => {
                                format!("Normal minimum CR {cr}; minimum level unknown")
                            }
                            (None, Some(level)) => {
                                format!("Minimum level {level}; no normal minimum CR")
                            }
                            _ => "Normal minimum CR and level unknown".into(),
                        };
                        ui.separator();
                        let points = row.points.map_or_else(
                            || "Points unknown".into(),
                            |n| format!("{n} remaining feat points"),
                        );
                        ui.strong(format!("{} - {points} - {entry}", mission.name));
                        if coverage_gap {
                            ui.label("Feat list not yet available.");
                        }
                        for (feat, state) in &feats {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&feat.name);
                                ui.strong(feat.points.map_or_else(
                                    || "Points unknown".into(),
                                    |points| format!("{points} feat points"),
                                ));
                                match state {
                                    Completion::Completed => {
                                        ui.colored_label(egui::Color32::LIGHT_GREEN, state.label());
                                    }
                                    Completion::Incomplete => {
                                        ui.colored_label(egui::Color32::GOLD, state.label());
                                    }
                                    Completion::Unknown => {
                                        ui.weak(state.label());
                                    }
                                }
                                if let Some(alignment) = &feat.alignment {
                                    ui.small(alignment);
                                }
                            });
                            ui.label(&feat.requirement);
                        }
                        ui.collapsing("Details", |ui| {
                            ui.label(&mission.coverage);
                            ui.hyperlink_to("Mission source", &mission.source);
                            for (feat, _) in &feats {
                                ui.hyperlink_to(format!("{} - source", feat.name), &feat.source);
                                if let Some(source) = &feat.id_source {
                                    ui.hyperlink_to(
                                        format!("{} - completion mapping source", feat.name),
                                        source,
                                    );
                                }
                            }
                        });
                    });
                }
                if count == 0 {
                    ui.label("No feats match the current filters.");
                }
            });
        refresh
    }
}
fn number(value: Option<u32>) -> String {
    value.map_or_else(|| "Unknown".into(), |n| n.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_filters_and_offline_render() {
        let mut view = CharacterView::default();
        assert!(!view.show_completed);
        assert!(view.search.is_empty());
        assert!(view.faction.is_empty());
        let context = egui::Context::default();
        let mut refresh = false;
        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            refresh = view.ui(ui, None, None, "Offline", None);
        });
        assert!(!refresh);
        assert!(!output.shapes.is_empty());
        let text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        output.textures_delta.clear();
        assert!(text.contains("Faction"));
        assert!(text.contains("All"));
        assert!(text.contains("saved filter selection"));
    }
    #[test]
    fn switching_categories_replaces_missions_and_preserves_filters() {
        let mut view = CharacterView {
            show_completed: true,
            faction: "Hero".into(),
            search: "test".into(),
            ..Default::default()
        };
        let context = egui::Context::default();
        let render = |view: &mut CharacterView, events| {
            let mut output = context.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    view.ui(ui, None, None, "Offline", None);
                },
            );
            output.textures_delta.clear();
            output
        };
        for category in [
            Category::Duo,
            Category::Group,
            Category::Raid,
            Category::Solo,
        ] {
            let output = render(&mut view, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == category.label() => {
                        Some(text.pos + text.galley.size() / 2.0)
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    &mut view,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            assert_eq!(view.category, category);
            let expected = category.catalog().unwrap();
            let keys = |catalog: &Catalog| {
                catalog
                    .missions
                    .iter()
                    .map(|m| m.key.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(keys(view.catalog.as_ref().unwrap()), keys(&expected));
            assert_eq!(view.search, "test");
            assert_eq!(view.faction, "Hero");
            assert!(view.show_completed);
        }
    }

    #[test]
    fn live_source_is_explicit_and_completed_rows_are_hidden() {
        let catalog = Catalog::parse(r#"{"reviewed_on":"2026-10-16","sources":["https://example.com"],"missions":[{"key":"solo","name":"Synthetic Solo","min_cr":null,"min_level":30,"source":"https://example.com","coverage":"Partial","feats":[{"key":"f","id":null,"name":"Synthetic Feat","points":10,"requirement":"Finish","alignment":null,"source":"https://example.com"}]}]}"#).unwrap();
        let mut view = CharacterView {
            show_completed: false,
            search: String::new(),
            faction: String::new(),
            category: Category::Solo,
            catalog: Ok(catalog),
        };
        let live = crate::feat_memory::Snapshot {
            entity: 0x10000,
            entity_id: 1,
            observed_at: std::time::Instant::now(),
            entries: vec![crate::feat_memory::Entry {
                id: 1,
                title: "Synthetic Feat".into(),
                description: "Finish".into(),
                points: 10,
                completed: true,
                eligible: true,
            }],
        };
        for show in [false, true] {
            view.show_completed = show;
            let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
                view.ui(ui, None, None, "API unavailable", Some(&live));
            });
            let text = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
            assert!(text.contains("Completion from game memory"));
            assert!(!text.contains("API unavailable"));
            output.textures_delta.clear();
            assert_eq!(text.contains("Synthetic Feat"), show);
            assert_eq!(text.contains("0 remaining feat points"), show);
        }
    }
    #[test]
    fn coverage_gap_stays_visible_when_mission_matches_search() {
        let catalog = Catalog::parse(r#"{"reviewed_on":"2026-10-16","sources":["https://example.com"],"missions":[{"key":"gap","name":"Uncatalogued Solo","min_cr":null,"min_level":30,"source":"https://example.com","coverage":"No documented feat list","feats":[]}]}"#).unwrap();
        let mut view = CharacterView {
            show_completed: false,
            search: "uncatalogued".into(),
            faction: String::new(),
            category: Category::Solo,
            catalog: Ok(catalog),
        };
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            view.ui(ui, None, None, "", None);
        });
        let rendered = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(rendered.contains("Catalog incomplete"));
        assert!(rendered.contains("Feat list not yet available"));
        assert!(rendered.contains("Completion available for 0 feats"));
        assert!(rendered.contains("0 incomplete"));
        assert!(rendered.contains("0 completed"));
        assert!(rendered.contains("0 unknown"));
        assert!(rendered.contains("Details"));
        assert!(!rendered.contains("No documented feat list"));
        assert!(!rendered.contains("Mission source"));
        output.textures_delta.clear();
        assert!(rendered.contains("Minimum level 30"));
    }
}

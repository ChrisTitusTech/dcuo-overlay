//! Bounded, sourced On Duty feat catalog and character-bound completion display.
use crate::{api::CharacterReference, feat_progress::Progress};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub reviewed_on: String,
    pub sources: Vec<String>,
    pub missions: Vec<Mission>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mission {
    pub key: String,
    pub name: String,
    pub min_cr: Option<u32>,
    pub min_level: Option<u32>,
    pub source: String,
    pub coverage: String,
    pub feats: Vec<Feat>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feat {
    pub key: String,
    pub id: Option<String>,
    pub id_source: Option<String>,
    pub name: String,
    pub points: Option<u32>,
    pub requirement: String,
    pub alignment: Option<String>,
    pub source: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Completed,
    Incomplete,
    Unknown,
}
impl Completion {
    pub fn label(self) -> &'static str {
        match self {
            Self::Completed => "Completed",
            Self::Incomplete => "Incomplete",
            Self::Unknown => "Completion unknown",
        }
    }
}
fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}
fn source(value: &str) -> bool {
    value.len() <= 2048
        && url::Url::parse(value).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
fn faction(value: Option<&str>) -> Option<bool> {
    match value {
        Some(s) if s.eq_ignore_ascii_case("Hero") => Some(true),
        Some(s) if s.eq_ignore_ascii_case("Villain") => Some(false),
        _ => None,
    }
}
pub fn completion(
    feat: &Feat,
    reference: Option<&CharacterReference>,
    progress: Option<&Progress>,
) -> Completion {
    match (feat.id.as_deref(), reference, progress) {
        (Some(id), Some(character), Some(progress)) if progress.character_id == character.id => {
            if progress.completed.contains(id) {
                Completion::Completed
            } else {
                Completion::Incomplete
            }
        }
        _ => Completion::Unknown,
    }
}
/// Exact trimmed titles and rewards identify a client definition. An exact
/// requirement may resolve duplicate titles; unresolved ambiguity stays unknown.
pub fn memory_entry<'a>(
    feat: &Feat,
    live: &'a crate::feat_memory::Snapshot,
) -> Option<&'a crate::feat_memory::Entry> {
    let mut matches = live.entries.iter().filter(|entry| {
        feat.points == Some(entry.points)
            && feat.name.trim().eq_ignore_ascii_case(entry.title.trim())
            && feat
                .id
                .as_ref()
                .is_none_or(|id| id == &entry.id.to_string())
    });
    let mut descriptions = matches.clone().filter(|entry| {
        feat.requirement
            .trim()
            .eq_ignore_ascii_case(entry.description.trim())
    });
    let entry = matches.next()?;
    if matches.next().is_none() {
        Some(entry)
    } else {
        let entry = descriptions.next()?;
        descriptions.next().is_none().then_some(entry)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Category {
    Solo,
    Duo,
    Group,
    Raid,
}

impl Category {
    pub const ALL: [Self; 4] = [Self::Solo, Self::Duo, Self::Group, Self::Raid];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solo => "Solo",
            Self::Duo => "Duo",
            Self::Group => "Group",
            Self::Raid => "Raid",
        }
    }

    pub fn catalog(self) -> Result<Catalog, String> {
        Catalog::parse(match self {
            Self::Solo => include_str!("../assets/solo-feats.json"),
            Self::Duo => include_str!("../assets/duo-feats.json"),
            Self::Group => include_str!("../assets/group-feats.json"),
            Self::Raid => include_str!("../assets/raid-feats.json"),
        })
    }
}

impl Catalog {
    pub fn parse(json: &str) -> Result<Self, String> {
        if json.len() > 2 * 1024 * 1024 {
            return Err("Feat catalog exceeds its size limit.".into());
        }
        let catalog: Self =
            serde_json::from_str(json).map_err(|_| "Invalid feat catalog.".to_string())?;
        if !text(&catalog.reviewed_on, 32)
            || catalog.sources.is_empty()
            || catalog.sources.len() > 256
            || catalog.sources.iter().any(|s| !source(s))
            || catalog.missions.len() > 512
        {
            return Err("Invalid feat catalog metadata.".into());
        }
        let mut keys = HashSet::new();
        let mut total = 0;
        for mission in &catalog.missions {
            if !text(&mission.key, 128)
                || !keys.insert(mission.key.as_str())
                || !text(&mission.name, 256)
                || !text(&mission.coverage, 2048)
                || !source(&mission.source)
                || mission.min_cr.is_some_and(|n| n > 2000)
                || mission.min_level.is_some_and(|n| !(1..=30).contains(&n))
                || mission.feats.len() > 256
            {
                return Err("Invalid mission catalog entry.".into());
            }
            total += mission.feats.len();
            if total > 8192 {
                return Err("Too many catalog feats.".into());
            }
            for feat in &mission.feats {
                if !text(&feat.key, 128)
                    || !keys.insert(feat.key.as_str())
                    || !text(&feat.name, 256)
                    || !text(&feat.requirement, 4096)
                    || !source(&feat.source)
                    || feat
                        .id_source
                        .as_deref()
                        .is_some_and(|value| !source(value))
                    || feat
                        .points
                        .is_some_and(|n| ![0, 10, 25, 50, 100].contains(&n))
                    || feat.id.as_ref().is_some_and(|id| {
                        id.is_empty() || id.len() > 32 || !id.bytes().all(|b| b.is_ascii_digit())
                    })
                    || feat.alignment.as_deref().is_some_and(|s| !text(s, 64))
                {
                    return Err("Invalid feat catalog entry.".into());
                }
            }
        }
        Ok(catalog)
    }
    pub fn sorted_missions<'a>(
        &'a self,
        reference: Option<&CharacterReference>,
        progress: Option<&Progress>,
        live: Option<&crate::feat_memory::Snapshot>,
        faction_filter: Option<&str>,
    ) -> Vec<RankedMission<'a>> {
        let mut missions: Vec<_> = self
            .missions
            .iter()
            .map(|mission| {
                let feats = mission.visible_feats_with_faction(
                    "",
                    true,
                    reference,
                    progress,
                    live,
                    faction_filter,
                );
                let points = feats
                    .iter()
                    .filter_map(|(feat, state)| match state {
                        Completion::Incomplete => feat.points.map(u64::from),
                        Completion::Completed => Some(0),
                        Completion::Unknown => None,
                    })
                    .reduce(|a, b| a + b);
                RankedMission {
                    mission,
                    points,
                    feats,
                }
            })
            .collect();
        missions.sort_by_cached_key(|row| {
            let m = row.mission;
            (
                std::cmp::Reverse(row.points),
                m.min_cr.or(m.min_level.map(|_| 0)).unwrap_or(u32::MAX),
                m.name.to_lowercase(),
                &m.name,
                &m.key,
            )
        });
        missions
    }
}

pub struct RankedMission<'a> {
    pub mission: &'a Mission,
    pub points: Option<u64>,
    pub feats: Vec<(&'a Feat, Completion)>,
}

impl Mission {
    pub fn matches_filters(
        &self,
        feat: &Feat,
        state: Completion,
        query: &str,
        show_completed: bool,
    ) -> bool {
        (show_completed || state != Completion::Completed)
            && (query.is_empty()
                || [&self.name, &feat.name, &feat.requirement]
                    .iter()
                    .any(|s| s.to_lowercase().contains(query)))
    }

    pub fn visible_feats<'a>(
        &'a self,
        query: &str,
        show_completed: bool,
        reference: Option<&CharacterReference>,
        progress: Option<&Progress>,
    ) -> Vec<(&'a Feat, Completion)> {
        self.visible_feats_with_memory(query, show_completed, reference, progress, None)
    }
    pub fn visible_feats_with_memory<'a>(
        &'a self,
        query: &str,
        show_completed: bool,
        reference: Option<&CharacterReference>,
        progress: Option<&Progress>,
        live: Option<&crate::feat_memory::Snapshot>,
    ) -> Vec<(&'a Feat, Completion)> {
        self.visible_feats_with_faction(query, show_completed, reference, progress, live, None)
    }
    /// `None` retains API faction fallback; `Some("")` explicitly selects all.
    pub fn visible_feats_with_faction<'a>(
        &'a self,
        query: &str,
        show_completed: bool,
        reference: Option<&CharacterReference>,
        progress: Option<&Progress>,
        live: Option<&crate::feat_memory::Snapshot>,
        faction_filter: Option<&str>,
    ) -> Vec<(&'a Feat, Completion)> {
        let query = query.trim().to_lowercase();
        let selected_faction =
            faction(faction_filter.or_else(|| reference.and_then(|r| r.alignment.as_deref())));
        self.feats
            .iter()
            .filter_map(|feat| {
                let memory = live.and_then(|live| memory_entry(feat, live));
                if memory.is_some_and(|entry| !entry.eligible && !entry.completed) {
                    return None;
                }
                // A saved explicit choice overrides API fallback. Neither is
                // inferred from the live completion observations.
                if let (Some(character), Some(required)) =
                    (selected_faction, faction(feat.alignment.as_deref()))
                    && character != required
                {
                    return None;
                }
                let state = if live.is_some() {
                    match memory {
                        Some(entry) if entry.completed => Completion::Completed,
                        Some(_) => Completion::Incomplete,
                        None => Completion::Unknown,
                    }
                } else {
                    completion(feat, reference, progress)
                };
                if !self.matches_filters(feat, state, &query, show_completed) {
                    return None;
                }
                Some((feat, state))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    fn character() -> CharacterReference {
        CharacterReference {
            id: "123".into(),
            name: "Synthetic".into(),
            world_id: "2".into(),
            power: None,
            movement: None,
            alignment: Some("Hero".into()),
            combat_rating: Some(100),
            skill_points: None,
            health: None,
            power_max: None,
            league: None,
        }
    }
    fn live(entries: Vec<crate::feat_memory::Entry>) -> crate::feat_memory::Snapshot {
        crate::feat_memory::Snapshot {
            entity: 0x10000,
            entity_id: 7,
            entries,
            observed_at: Instant::now(),
        }
    }
    fn live_entry(id: u32, title: &str, completed: bool) -> crate::feat_memory::Entry {
        crate::feat_memory::Entry {
            id,
            title: title.into(),
            description: "Synthetic requirement".into(),
            points: 10,
            completed,
            eligible: true,
        }
    }
    #[test]
    fn live_title_matching_trims_edges_without_fuzzy_or_reward_id_fallbacks() {
        let mut feat: Feat =
            serde_json::from_value(fixture()["missions"][3]["feats"][0].clone()).unwrap();
        feat.name = "  Hero test  ".into();
        let snapshot = live(vec![live_entry(1, "  hERO TEST ", false)]);
        assert_eq!(memory_entry(&feat, &snapshot).unwrap().id, 1);
        feat.name = "Hero  test".into();
        assert!(memory_entry(&feat, &snapshot).is_none());
        feat.name = "Hero test".into();
        feat.points = Some(25);
        assert!(memory_entry(&feat, &snapshot).is_none());
        feat.points = Some(10);
        feat.id = Some("2".into());
        assert!(memory_entry(&feat, &snapshot).is_none());
    }
    #[test]
    fn duplicate_live_titles_require_unique_exact_trimmed_description() {
        let mut feat: Feat =
            serde_json::from_value(fixture()["missions"][3]["feats"][0].clone()).unwrap();
        feat.id = None;
        feat.requirement = "  Finish the SOLO challenge  ".into();
        let mut solo = live_entry(10, &feat.name, false);
        solo.description = " finish the solo challenge ".into();
        let mut duo = live_entry(11, &feat.name, true);
        duo.description = "Finish the duo challenge".into();
        let snapshot = live(vec![solo.clone(), duo]);
        assert_eq!(memory_entry(&feat, &snapshot).unwrap().id, 10);
        feat.requirement = "Finish the challenge".into();
        assert!(memory_entry(&feat, &snapshot).is_none());
        let mut catalog = Catalog::parse(&fixture().to_string()).unwrap();
        catalog.missions[3].feats[0].id = None;
        catalog.missions[3].feats[0].requirement = feat.requirement.clone();
        let rows =
            catalog.missions[3].visible_feats_with_memory("", true, None, None, Some(&snapshot));
        assert_eq!(
            rows.iter().find(|(feat, _)| feat.key == "f1").unwrap().1,
            Completion::Unknown
        );
        feat.requirement = "Finish the solo challenge".into();
        let mut duplicate = solo.clone();
        duplicate.id = 12;
        assert!(memory_entry(&feat, &live(vec![solo, duplicate])).is_none());
        feat.id = Some("11".into());
        assert_eq!(memory_entry(&feat, &snapshot).unwrap().id, 11);
    }
    #[test]
    fn live_completion_requires_unique_definitions_and_ignores_other_api_character() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mission = catalog.missions.iter().find(|m| m.key == "level").unwrap();
        let mut feat: Feat =
            serde_json::from_value(fixture()["missions"][3]["feats"][0].clone()).unwrap();
        feat.id = None;
        let snapshot = live(vec![live_entry(10, &feat.name, false)]);
        assert!(!memory_entry(&feat, &snapshot).unwrap().completed);
        let duplicate = live(vec![
            live_entry(10, &feat.name, false),
            live_entry(11, &feat.name, true),
        ]);
        assert!(memory_entry(&feat, &duplicate).is_none());
        feat.id = Some("11".into());
        assert!(memory_entry(&feat, &duplicate).unwrap().completed);
        feat.points = Some(25);
        assert!(memory_entry(&feat, &duplicate).is_none());

        let mut character = character();
        character.alignment = Some("Hero".into());
        let progress = Progress {
            character_id: character.id.clone(),
            completed: ["1".into()].into(),
            received_at: Instant::now(),
        };
        let snapshot = live(vec![live_entry(1, &mission.feats[0].name, false)]);
        let rows = mission.visible_feats_with_memory(
            "",
            false,
            Some(&character),
            Some(&progress),
            Some(&snapshot),
        );
        assert!(
            rows.iter()
                .any(|(f, s)| f.id.as_deref() == Some("1") && *s == Completion::Incomplete)
        );
        assert!(rows.iter().any(|(_, s)| *s == Completion::Unknown));
        let completed = live(vec![live_entry(1, &mission.feats[0].name, true)]);
        assert!(
            !mission
                .visible_feats_with_memory("", false, None, None, Some(&completed))
                .iter()
                .any(|(f, _)| f.id.as_deref() == Some("1"))
        );
        assert!(
            mission
                .visible_feats_with_memory("", true, None, None, Some(&completed))
                .iter()
                .any(|(f, s)| f.id.as_deref() == Some("1") && *s == Completion::Completed)
        );
    }
    #[test]
    fn cached_reference_faction_filter_is_stable_with_or_without_live_memory() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mission = &catalog.missions[3];
        let mut villain = live_entry(2, &mission.feats[1].name, false);
        villain.points = 25;
        let snapshot = live(vec![live_entry(1, &mission.feats[0].name, false), villain]);
        for (alignment, expected) in [
            ("hero", vec!["f1", "f3"]),
            ("VILLAIN", vec!["f2", "f3"]),
            ("Unproven", vec!["f1", "f2", "f3"]),
        ] {
            let mut reference = character();
            reference.alignment = Some(alignment.into());
            for memory in [None, Some(&snapshot)] {
                let rows =
                    mission.visible_feats_with_memory("", true, Some(&reference), None, memory);
                assert_eq!(
                    rows.iter()
                        .map(|(feat, _)| feat.key.as_str())
                        .collect::<Vec<_>>(),
                    expected,
                    "{alignment}, live={}",
                    memory.is_some()
                );
            }
        }
    }
    #[test]
    fn explicit_faction_works_without_api_and_overrides_api_including_all() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mission = &catalog.missions[3];
        let mut villain = live_entry(2, &mission.feats[1].name, false);
        villain.points = 25;
        let snapshot = live(vec![live_entry(1, &mission.feats[0].name, false), villain]);
        let reference = character();
        for api in [None, Some(&reference)] {
            for memory in [None, Some(&snapshot)] {
                for (filter, expected) in [
                    ("Hero", vec!["f1", "f3"]),
                    ("Villain", vec!["f2", "f3"]),
                    ("", vec!["f1", "f2", "f3"]),
                ] {
                    let rows = mission.visible_feats_with_faction(
                        "",
                        true,
                        api,
                        None,
                        memory,
                        Some(filter),
                    );
                    assert_eq!(
                        rows.iter()
                            .map(|(feat, _)| feat.key.as_str())
                            .collect::<Vec<_>>(),
                        expected
                    );
                }
            }
        }
        let fallback = mission.visible_feats_with_faction(
            "",
            true,
            Some(&reference),
            None,
            Some(&snapshot),
            None,
        );
        assert_eq!(
            fallback
                .iter()
                .map(|(feat, _)| feat.key.as_str())
                .collect::<Vec<_>>(),
            ["f1", "f3"]
        );
    }
    #[test]
    fn api_completion_never_overrides_live_for_matching_or_different_api_character() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mission = &catalog.missions[3];
        let reference = character();
        let snapshot = live(vec![live_entry(1, &mission.feats[0].name, false)]);
        for character_id in ["123", "999"] {
            let progress = Progress {
                character_id: character_id.into(),
                completed: HashSet::from(["1".into(), "2".into()]),
                received_at: Instant::now(),
            };
            let rows = mission.visible_feats_with_memory(
                "",
                false,
                Some(&reference),
                Some(&progress),
                Some(&snapshot),
            );
            assert_eq!(
                rows.iter()
                    .map(|(feat, state)| (feat.key.as_str(), *state))
                    .collect::<Vec<_>>(),
                [("f1", Completion::Incomplete), ("f3", Completion::Unknown)]
            );
        }
    }
    fn fixture() -> serde_json::Value {
        serde_json::json!({"reviewed_on":"2026-10-16","sources":["https://example.com/catalog"],"missions":[
            {"key":"unknown","name":"Unknown","min_cr":null,"min_level":null,"source":"https://example.com/mission","coverage":"Partial","feats":[]},
            {"key":"b","name":"Bravo","min_cr":43,"min_level":30,"source":"https://example.com/mission","coverage":"Partial","feats":[]},
            {"key":"a","name":"Alpha","min_cr":43,"min_level":30,"source":"https://example.com/mission","coverage":"Partial","feats":[]},
            {"key":"level","name":"Level 30","min_cr":null,"min_level":30,"source":"https://example.com/mission","coverage":"Partial","feats":[
                {"key":"f1","id":"1","name":"Hero test","points":10,"requirement":"Finish solo","alignment":"Hero","source":"https://example.com/feat"},
                {"key":"f2","id":"2","name":"Villain test","points":25,"requirement":"Finish solo","alignment":"Villain","source":"https://example.com/feat"},
                {"key":"f3","id":null,"name":"Unknown test","points":null,"requirement":"Finish solo","alignment":null,"source":"https://example.com/feat"}
            ]}
        ]})
    }
    #[test]
    fn mission_totals_respect_faction_then_break_ties_by_name() {
        let mut catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mut feat = catalog.missions[3].feats.pop().unwrap();
        feat.points = Some(30);
        feat.id = Some("3".into());
        catalog.missions[0].feats.push(feat);
        let reference = character();
        let mut progress = Progress {
            character_id: reference.id.clone(),
            completed: HashSet::new(),
            received_at: Instant::now(),
        };
        let ranked = |filter, progress: Option<&Progress>| {
            catalog
                .sorted_missions(Some(&reference), progress, None, Some(filter))
                .into_iter()
                .map(|row| (row.mission.key.as_str(), row.points))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ranked("", Some(&progress)),
            [
                ("level", Some(35)),
                ("unknown", Some(30)),
                ("a", None),
                ("b", None)
            ]
        );
        assert_eq!(
            ranked("Hero", Some(&progress)),
            [
                ("unknown", Some(30)),
                ("level", Some(10)),
                ("a", None),
                ("b", None)
            ]
        );
        progress.completed.insert("2".into());
        assert_eq!(
            &ranked("", Some(&progress))[..2],
            &[("unknown", Some(30)), ("level", Some(10))]
        );
        assert!(ranked("", None).iter().all(|(_, points)| points.is_none()));
    }
    #[test]
    fn completion_requires_matching_character_and_known_id() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let feat = &catalog.missions[3].feats[0];
        let reference = character();
        let mut progress = Progress {
            character_id: "123".into(),
            completed: HashSet::new(),
            received_at: Instant::now(),
        };
        assert_eq!(
            completion(feat, Some(&reference), None),
            Completion::Unknown
        );
        assert_eq!(completion(feat, None, Some(&progress)), Completion::Unknown);
        assert_eq!(
            completion(feat, Some(&reference), Some(&progress)),
            Completion::Incomplete
        );
        progress.completed.insert("1".into());
        assert_eq!(
            completion(feat, Some(&reference), Some(&progress)),
            Completion::Completed
        );
        assert_eq!(
            completion(
                &catalog.missions[3].feats[2],
                Some(&reference),
                Some(&progress)
            ),
            Completion::Unknown
        );
        progress.character_id = "999".into();
        assert_eq!(
            completion(feat, Some(&reference), Some(&progress)),
            Completion::Unknown
        );
    }
    #[test]
    fn filters_hide_only_proven_completed_and_opposing_faction() {
        let catalog = Catalog::parse(&fixture().to_string()).unwrap();
        let mission = &catalog.missions[3];
        let mut reference = character();
        let progress = Progress {
            character_id: "123".into(),
            completed: HashSet::from(["1".into()]),
            received_at: Instant::now(),
        };
        assert_eq!(
            mission
                .visible_feats("", false, Some(&reference), Some(&progress))
                .len(),
            1
        );
        assert_eq!(
            mission
                .visible_feats("", true, Some(&reference), Some(&progress))
                .len(),
            2
        );
        assert_eq!(
            mission
                .visible_feats("HERO", true, Some(&reference), None)
                .len(),
            1
        );
        assert_eq!(
            mission
                .visible_feats("LEVEL 30", true, Some(&reference), None)
                .len(),
            2
        );
        reference.alignment = Some("Unproven".into());
        assert_eq!(
            mission
                .visible_feats("", true, Some(&reference), None)
                .len(),
            3
        );
        assert_eq!(
            mission
                .visible_feats("", false, None, Some(&progress))
                .len(),
            3
        );
    }
    #[test]
    fn catalog_rejects_duplicate_keys_bad_ids_points_and_sources() {
        for (field, bad) in [
            ("key", serde_json::json!("level")),
            ("id", serde_json::json!("x1")),
            ("points", serde_json::json!(1000)),
            ("source", serde_json::json!("file:///tmp/feat")),
            ("id_source", serde_json::json!("javascript:alert(1)")),
        ] {
            let mut value = fixture();
            value["missions"][3]["feats"][0][field] = bad;
            assert!(Catalog::parse(&value.to_string()).is_err(), "{field}");
        }
    }
    #[test]
    fn optional_mapping_source_accepts_public_http_metadata() {
        let mut value = fixture();
        value["missions"][3]["feats"][0]["id_source"] =
            serde_json::json!("https://example.com/public/feats.json");
        let catalog = Catalog::parse(&value.to_string()).unwrap();
        assert_eq!(
            catalog.missions[3].feats[0].id_source.as_deref(),
            Some("https://example.com/public/feats.json")
        );
        value["missions"][3]["feats"][0]["id_source"] =
            serde_json::json!("https://secret@example.com/private");
        assert!(Catalog::parse(&value.to_string()).is_err());
    }
    #[test]
    fn bundled_catalogs_have_distinct_mission_feats() {
        for category in Category::ALL {
            let catalog = category.catalog().unwrap();
            assert!(
                catalog
                    .missions
                    .iter()
                    .any(|mission| !mission.feats.is_empty())
            );
            for mission in catalog.missions {
                let mut ids = HashSet::new();
                for id in mission.feats.iter().filter_map(|feat| feat.id.as_deref()) {
                    assert!(ids.insert(id), "Duplicate feat ID {id} in {}", mission.name);
                }
            }
        }
    }
}

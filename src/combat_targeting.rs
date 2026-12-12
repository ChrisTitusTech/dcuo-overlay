//! Pure target-selection candidates; these intents never authorize a cast.
use crate::combat::{
    ActionKind, Classification, Config, EntityKey, Intent, Predicate, Primitive, Snapshot,
    base_valid, field,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Propose one NPC for native selection. Existing targets always take precedence.
/// The caller must obtain fresh selected-target evidence before evaluating a cast.
pub fn candidate(
    config: &Config,
    snapshot: &Snapshot,
    now: Instant,
) -> Result<Option<Intent>, String> {
    candidate_excluding(config, snapshot, now, &BTreeMap::new())
}

/// Like [`candidate`], but skips any entity present in `excluded` whose expiry
/// is still in the future relative to `now`.
pub fn candidate_excluding(
    config: &Config,
    snapshot: &Snapshot,
    now: Instant,
    excluded: &BTreeMap<EntityKey, Instant>,
) -> Result<Option<Intent>, String> {
    if !config.enabled || !config.auto_target {
        return Ok(None);
    }
    base_valid(config, snapshot, now)?;
    if snapshot.player.current_target.is_some() {
        return Ok(None);
    }
    if field(config, snapshot, &snapshot.player.target_state, now)?.is_some() {
        return Ok(None);
    }
    let mut indices = std::collections::BTreeSet::new();
    let mut identities = std::collections::BTreeSet::new();
    if snapshot.entities.iter().any(|entity| {
        !indices.insert(entity.key.object_index) || !identities.insert(entity.key.object_id)
    }) {
        return Err("ambiguous target selection entity table".into());
    }
    if snapshot.binding.pawn == 0
        || *field(config, snapshot, &snapshot.player.owner, now)? != snapshot.binding.owner
        || !*field(config, snapshot, &snapshot.player.alive, now)?
        || !*field(config, snapshot, &snapshot.player.gameplay, now)?
    {
        return Err("target selection player context unavailable".into());
    }
    let origin = field(config, snapshot, &snapshot.player.position, now)?;
    if origin.frame == 0
        || origin.world != snapshot.binding.world
        || origin.xyz.iter().any(|v| !v.is_finite())
    {
        return Err("target selection position unavailable".into());
    }
    let mut best: Option<(f64, i32, u64, EntityKey, &crate::combat::Rule)> = None;
    for rule in config.rules.iter().filter(|rule| {
        rule.enabled
            && matches!(rule.action.kind, ActionKind::Ability(2 | 3))
            && rule.predicate == Predicate::TargetHostile
            && rule.action.targeted
            && rule.action.primitive == Primitive::Tap
            && rule.action.duration_ms == 0
            && rule.action.contract_revision == 1
            && rule.action.keys
                == match rule.action.kind {
                    ActionKind::Ability(slot) => vec![slot.to_string()],
                    _ => unreachable!(),
                }
    }) {
        let mut proofs = snapshot.player.actions.iter().filter(|proof| {
            proof.kind == rule.action.kind
                && proof.contract_revision == rule.action.contract_revision
        });
        let Some(proof) = proofs.next() else { continue };
        if proofs.next().is_some() {
            return Err("ambiguous target selection action contract".into());
        }
        if proof.action.as_ref() != Some(&rule.action)
            || field(config, snapshot, &proof.ready, now).ok() != Some(&true)
            || field(config, snapshot, &proof.eligible, now).ok() != Some(&true)
        {
            continue;
        }
        for entity in &snapshot.entities {
            if excluded.get(&entity.key).is_some_and(|until| now < *until) {
                continue;
            }
            let fresh_true = |value| field(config, snapshot, value, now).ok() == Some(&true);
            if entity.world != snapshot.binding.world
                || !fresh_true(&entity.npc)
                || !fresh_true(&entity.membership)
                || !fresh_true(&entity.hostile)
                || !fresh_true(&entity.alive)
                || !fresh_true(&entity.targetable)
                || field(config, snapshot, &entity.classification, now).ok()
                    != Some(&Classification::Monster)
                || !field(config, snapshot, &entity.health, now)
                    .is_ok_and(|health| health.is_finite() && *health > 0.)
            {
                continue;
            }
            let Ok(position) = field(config, snapshot, &entity.position, now) else {
                continue;
            };
            if position.frame != origin.frame
                || position.world != origin.world
                || position.xyz.iter().any(|v| !v.is_finite())
            {
                continue;
            }
            let distance = (origin.xyz[0] - position.xyz[0])
                .hypot(origin.xyz[1] - position.xyz[1])
                .hypot(origin.xyz[2] - position.xyz[2]);
            if !distance.is_finite()
                || distance + rule.uncertainty > rule.hard_range.min(rule.enter_range)
            {
                continue;
            }
            if let Some(max_dz) = config.max_vertical_delta {
                let dz = (origin.xyz[2] - position.xyz[2]).abs();
                if !dz.is_finite() || dz > max_dz {
                    continue;
                }
            }
            let replace = best.as_ref().is_none_or(|old| {
                distance
                    .total_cmp(&old.0)
                    .then_with(|| old.1.cmp(&rule.priority))
                    .then_with(|| rule.id.cmp(&old.2))
                    .then_with(|| entity.key.cmp(&old.3))
                    .is_lt()
            });
            if replace {
                best = Some((distance, rule.priority, rule.id, entity.key, rule));
            }
        }
    }
    Ok(best.map(|(_, _, _, target, rule)| Intent {
        rule_id: rule.id,
        config_version: config.version,
        config_signature: serde_json::to_string(config).expect("validated finite config"),
        binding: snapshot.binding.clone(),
        sequence: snapshot.sequence,
        expires_at: snapshot
            .expires_at
            .min(now + Duration::from_millis(config.intent_ttl_ms))
            .min(snapshot.capture_start + Duration::from_millis(config.freshness_ms)),
        action: rule.action.clone(),
        target: Some(target),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::*;
    fn f<T>(value: T, observed_at: Instant) -> Option<Field<T>> {
        Some(Field { value, observed_at })
    }
    fn fixture(now: Instant) -> (Config, Snapshot) {
        let mut config = Config::ability_test();
        config.auto_target = true;
        let key = EntityKey {
            object_index: 1,
            object_id: 1,
            lifetime: 1,
        };
        let position = Position {
            xyz: [0., 0., 0.],
            frame: 1,
            world: 1,
        };
        let snapshot = Snapshot {
            binding: Binding {
                pawn: 1,
                context_generation: 1,
                pid: 1,
                process_start: 1,
                build: "synthetic".into(),
                profile: "synthetic".into(),
                session: 1,
                world: 1,
                owner: 1,
            },
            sequence: 1,
            capture_start: now,
            capture_end: now,
            expires_at: now + Duration::from_millis(500),
            coverage: Coverage::Partial,
            player: Player {
                target_state: f(None, now),
                owner: f(1, now),
                alive: f(true, now),
                gameplay: f(true, now),
                position: f(position, now),
                actions: config
                    .rules
                    .iter()
                    .map(|rule| ActionEvidence {
                        action: Some(rule.action.clone()),
                        target: None,
                        kind: rule.action.kind,
                        contract_revision: 1,
                        ready: f(true, now),
                        eligible: f(true, now),
                        range: None,
                        targetless: None,
                        cue: None,
                    })
                    .collect(),
                ..Player::default()
            },
            entities: vec![Entity {
                key,
                name: None,
                npc: f(true, now),
                attacking: None,
                world: 1,
                membership: f(true, now),
                classification: f(Classification::Monster, now),
                hostile: f(true, now),
                position: f(
                    Position {
                        xyz: [100., 0., 0.],
                        ..position
                    },
                    now,
                ),
                targetable: f(true, now),
                alive: f(true, now),
                health: f(100., now),
            }],
        };
        (config, snapshot)
    }
    #[test]
    fn selection_is_opt_in_and_never_overwrites_an_existing_target() {
        let now = Instant::now();
        let (mut config, mut snapshot) = fixture(now);
        config.auto_target = false;
        assert!(candidate(&config, &snapshot, now).unwrap().is_none());
        config.auto_target = true;
        snapshot.entities[0].hostile = f(false, now);
        snapshot.player.current_target = f(snapshot.entities[0].key, now);
        assert!(candidate(&config, &snapshot, now).unwrap().is_none());
    }
    #[test]
    fn selection_requires_a_fresh_explicitly_empty_target_slot() {
        let now = Instant::now();
        let (config, mut snapshot) = fixture(now);
        snapshot.player.target_state = None;
        assert!(candidate(&config, &snapshot, now).is_err());
        snapshot.player.target_state = f(None, now - Duration::from_millis(1));
        assert!(candidate(&config, &snapshot, now).is_err());
        snapshot.player.target_state = f(Some(snapshot.entities[0].key), now);
        assert!(candidate(&config, &snapshot, now).unwrap().is_none());
        snapshot.player.target_state = f(None, now);
        assert!(candidate(&config, &snapshot, now).unwrap().is_some());
    }
    #[test]
    fn vertical_height_limit_rejects_targets_on_different_elevations() {
        let now = Instant::now();
        let (mut config, mut snapshot) = fixture(now);
        config.max_vertical_delta = Some(300.0);
        snapshot.entities[0].position = f(
            Position {
                xyz: [100., 0., 450.],
                frame: 1,
                world: 1,
            },
            now,
        );
        assert!(candidate(&config, &snapshot, now).unwrap().is_none());
        snapshot.entities[0].position = f(
            Position {
                xyz: [100., 0., 250.],
                frame: 1,
                world: 1,
            },
            now,
        );
        assert!(candidate(&config, &snapshot, now).unwrap().is_some());
    }
    #[test]
    fn uncertain_unready_or_unsafe_candidates_are_rejected() {
        let now = Instant::now();
        let (config, snapshot) = fixture(now);
        for case in 0..15 {
            let mut s = snapshot.clone();
            match case {
                0 => s.entities.clear(),
                1 => s.entities[0].npc = None,
                2 => s.entities[0].npc = f(false, now),
                3 => s.entities[0].hostile = f(false, now),
                4 => s.entities[0].alive = f(false, now),
                5 => s.entities[0].health = f(0., now),
                6 => s.entities[0].targetable = None,
                7 => s.entities[0].membership = f(false, now),
                8 => s.entities[0].world = 2,
                9 => s.entities[0].position.as_mut().unwrap().value.xyz[0] = 2400.,
                10 => {
                    s.entities[0].hostile.as_mut().unwrap().observed_at =
                        now - Duration::from_millis(1)
                }
                11 => s.entities[0].classification = f(Classification::Player, now),
                12 => s.player.actions.iter_mut().for_each(|a| a.ready = None),
                13 => s
                    .player
                    .actions
                    .iter_mut()
                    .for_each(|a| a.ready = f(false, now)),
                _ => s.player.actions.iter_mut().for_each(|a| a.eligible = None),
            }
            assert!(
                candidate(&config, &s, now).unwrap().is_none(),
                "case {case}"
            );
        }
        let mut ambiguous = snapshot.clone();
        ambiguous.entities.push(ambiguous.entities[0].clone());
        assert!(candidate(&config, &ambiguous, now).is_err());
        ambiguous.entities[1].key.lifetime += 1;
        assert!(candidate(&config, &ambiguous, now).is_err());
        let mut ambiguous = snapshot.clone();
        ambiguous
            .player
            .actions
            .push(ambiguous.player.actions[0].clone());
        assert!(candidate(&config, &ambiguous, now).is_err());
        assert!(candidate(&config, &snapshot, now + Duration::from_secs(1)).is_err());
    }
    #[test]
    fn nearest_selection_is_deterministic_and_still_requires_cast_evidence() {
        let now = Instant::now();
        let (mut config, mut snapshot) = fixture(now);
        let mut nearer = snapshot.entities[0].clone();
        nearer.key.object_index = 2;
        nearer.key.object_id = 2;
        nearer.position.as_mut().unwrap().value.xyz[0] = 50.;
        snapshot.entities.push(nearer.clone());
        let intent = candidate(&config, &snapshot, now).unwrap().unwrap();
        assert_eq!(intent.target, Some(nearer.key));
        assert_eq!(intent.action.kind, ActionKind::Ability(2));
        assert!(intent.validate(&config, &snapshot, now).is_err());
        snapshot.entities.reverse();
        assert_eq!(
            candidate(&config, &snapshot, now).unwrap().unwrap().target,
            intent.target
        );
        config.rules[1].priority = 1;
        assert_eq!(
            candidate(&config, &snapshot, now)
                .unwrap()
                .unwrap()
                .action
                .kind,
            ActionKind::Ability(3)
        );
        snapshot.entities[1].position = snapshot.entities[0].position.clone();
        assert_eq!(
            candidate(&config, &snapshot, now).unwrap().unwrap().target,
            Some(snapshot.entities[1].key)
        );
    }
    #[test]
    fn excluded_targets_are_skipped_until_expiry() {
        let now = Instant::now();
        let (config, mut snapshot) = fixture(now);
        let first = snapshot.entities[0].key;
        let mut second = snapshot.entities[0].clone();
        second.key.object_index = 2;
        second.key.object_id = 2;
        second.position.as_mut().unwrap().value.xyz[0] = 200.;
        snapshot.entities.push(second.clone());

        let mut excluded = BTreeMap::new();
        excluded.insert(first, now + Duration::from_secs(25));
        assert_eq!(
            candidate_excluding(&config, &snapshot, now, &excluded)
                .unwrap()
                .unwrap()
                .target,
            Some(second.key)
        );

        // Once expired, the nearer target becomes eligible again.
        excluded.insert(first, now);
        assert_eq!(
            candidate_excluding(&config, &snapshot, now, &excluded)
                .unwrap()
                .unwrap()
                .target,
            Some(first)
        );
    }
}

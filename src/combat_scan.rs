//! Bounded relationship-query ordering. This stores no relationship or action proof.
use crate::combat::{EntityKey, MAX_ENTITIES};
use std::collections::BTreeSet;

pub const MAX_RELATIONSHIP_CHECKS: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub key: EntityKey,
    pub distance: f64,
    pub npc: bool,
    pub alive: bool,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub world: u64,
    pub pawn: u64,
    pub owner: u64,
}

#[derive(Default)]
pub struct Scheduler {
    scope: Option<Scope>,
    inside_cursor: Option<EntityKey>,
    outside_cursor: Option<EntityKey>,
}

impl Scheduler {
    pub fn choose(
        &mut self,
        scope: Scope,
        max_range: Option<f64>,
        candidates: &[Candidate],
    ) -> Result<Vec<EntityKey>, String> {
        if candidates.len() > MAX_ENTITIES {
            return Err("relationship candidate bound exceeded".into());
        }
        if max_range.is_some_and(|range| !range.is_finite() || range <= 0.0) {
            return Err("invalid relationship ordering range".into());
        }
        let mut indices = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut lifetimes = BTreeSet::new();
        let mut selected_count = 0;
        for candidate in candidates {
            let key = candidate.key;
            if key.object_id == 0
                || key.lifetime == 0
                || !indices.insert(key.object_index)
                || !ids.insert(key.object_id)
                || !lifetimes.insert(key.lifetime)
            {
                return Err("ambiguous relationship candidate identity".into());
            }
            selected_count += usize::from(candidate.selected);
        }
        if selected_count > 1 {
            return Err("ambiguous selected relationship candidate".into());
        }
        if self.scope != Some(scope) {
            self.scope = Some(scope);
            self.inside_cursor = None;
            self.outside_cursor = None;
        }
        let living: Vec<_> = candidates
            .iter()
            .filter(|c| c.npc && c.alive && c.distance.is_finite() && c.distance >= 0.0)
            .collect();
        // Unknown range supplies ordering only, never permission to execute.
        let in_range = |c: &&Candidate| max_range.is_none_or(|range| c.distance <= range);
        let mut chosen = Vec::with_capacity(MAX_RELATIONSHIP_CHECKS);
        if let Some(selected) = living.iter().find(|c| c.selected) {
            chosen.push(selected.key);
        }
        if let Some(nearest) = living
            .iter()
            .copied()
            .filter(in_range)
            .min_by(|a, b| a.distance.total_cmp(&b.distance).then(a.key.cmp(&b.key)))
            && !chosen.contains(&nearest.key)
        {
            chosen.push(nearest.key);
        }
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        for c in living {
            if in_range(&c) {
                inside.push(c.key);
            } else {
                outside.push(c.key);
            }
        }
        rotate(&mut inside, &mut self.inside_cursor, &mut chosen);
        rotate(&mut outside, &mut self.outside_cursor, &mut chosen);
        Ok(chosen)
    }
}

fn rotate(pool: &mut [EntityKey], cursor: &mut Option<EntityKey>, chosen: &mut Vec<EntityKey>) {
    pool.sort_unstable();
    let start = cursor.map_or(0, |last| pool.partition_point(|key| *key <= last));
    for key in pool[start..].iter().chain(pool[..start].iter()) {
        if chosen.len() == MAX_RELATIONSHIP_CHECKS {
            break;
        }
        if !chosen.contains(key) {
            chosen.push(*key);
            *cursor = Some(*key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCOPE: Scope = Scope {
        world: 1,
        pawn: 2,
        owner: 3,
    };

    fn candidate(index: u32) -> Candidate {
        Candidate {
            key: EntityKey {
                object_index: index,
                object_id: index as u64 + 1,
                lifetime: index as u64 + 1000,
            },
            distance: index as f64 + 1.0,
            npc: true,
            alive: true,
            selected: false,
        }
    }

    #[test]
    fn full_rotation_survives_motion_and_reordering() {
        let mut scheduler = Scheduler::default();
        let mut pool: Vec<_> = (0..200).map(candidate).collect();
        pool[199].selected = true;
        let mut seen = BTreeSet::new();
        for round in 0..15 {
            // Keep actor zero nearest, but change every other distance/order.
            for c in &mut pool {
                c.distance = if c.key.object_index == 0 {
                    0.0
                } else {
                    2.0 + ((c.key.object_index as usize + round) % 200) as f64
                };
            }
            pool.reverse();
            let chosen = scheduler.choose(SCOPE, Some(300.0), &pool).unwrap();
            assert_eq!(chosen.len(), MAX_RELATIONSHIP_CHECKS);
            assert_eq!(chosen[0], candidate(199).key);
            assert_eq!(chosen[1], candidate(0).key);
            assert_eq!(chosen.iter().collect::<BTreeSet<_>>().len(), chosen.len());
            seen.extend(chosen);
        }
        assert_eq!(seen.len(), 200);
    }

    #[test]
    fn dead_and_non_npcs_never_spend_budget_and_friendlies_can_be_queried() {
        let mut pool: Vec<_> = (0..40).map(candidate).collect();
        for c in &mut pool[..20] {
            c.alive = false;
        }
        pool[0].selected = true;
        for c in &mut pool[20..30] {
            c.npc = false;
        }
        // Relationship is deliberately absent from Candidate: living friendly NPCs
        // must remain queryable alongside hostile NPCs.
        let chosen = Scheduler::default().choose(SCOPE, None, &pool).unwrap();
        assert_eq!(chosen.len(), 10);
        assert!(chosen.iter().all(|k| k.object_index >= 30));
    }

    #[test]
    fn selected_outside_range_is_reserved_and_spares_rotate() {
        let mut pool: Vec<_> = (0..40).map(candidate).collect();
        pool[39].selected = true;
        let mut scheduler = Scheduler::default();
        let mut seen = BTreeSet::new();
        for _ in 0..4 {
            let chosen = scheduler.choose(SCOPE, Some(2.0), &pool).unwrap();
            assert_eq!(chosen[0], pool[39].key);
            assert!(chosen.contains(&pool[0].key));
            assert!(chosen.contains(&pool[1].key));
            seen.extend(chosen);
        }
        assert_eq!(seen.len(), 40);
    }

    #[test]
    fn outside_pool_cannot_displace_living_in_range_coverage() {
        let mut pool: Vec<_> = (0..100).map(candidate).collect();
        pool[99].selected = true;
        let mut scheduler = Scheduler::default();
        let mut seen = BTreeSet::new();
        for _ in 0..4 {
            let chosen = scheduler.choose(SCOPE, Some(50.0), &pool).unwrap();
            assert_eq!(chosen.len(), MAX_RELATIONSHIP_CHECKS);
            assert!(
                chosen
                    .iter()
                    .all(|k| k.object_index < 50 || k.object_index == 99)
            );
            seen.extend(chosen);
        }
        assert!((0..50).all(|index| seen.contains(&candidate(index).key)));
    }

    #[test]
    fn removal_replacement_and_context_reset_do_not_reuse_old_keys() {
        let mut pool: Vec<_> = (0..60).map(candidate).collect();
        let mut scheduler = Scheduler::default();
        scheduler.choose(SCOPE, None, &pool).unwrap();
        let removed = pool.remove(20).key;
        pool[16].key.lifetime += 10000;
        let replacement = pool[16].key;
        let mut seen = BTreeSet::new();
        for _ in 0..5 {
            seen.extend(scheduler.choose(SCOPE, None, &pool).unwrap());
        }
        assert!(!seen.contains(&removed));
        assert!(seen.contains(&replacement));
        for scope in [
            Scope { owner: 4, ..SCOPE },
            Scope { world: 5, ..SCOPE },
            Scope { pawn: 6, ..SCOPE },
        ] {
            let reset = scheduler.choose(scope, None, &pool).unwrap();
            assert_eq!(
                reset,
                Scheduler::default().choose(scope, None, &pool).unwrap()
            );
        }
    }

    #[test]
    fn invalid_distances_are_excluded_and_invalid_inputs_fail_closed() {
        let mut pool: Vec<_> = (0..5).map(candidate).collect();
        for (c, distance) in pool.iter_mut().zip([f64::NAN, f64::INFINITY, -1.0]) {
            c.distance = distance;
        }
        pool[0].selected = true;
        assert_eq!(
            Scheduler::default()
                .choose(SCOPE, None, &pool)
                .unwrap()
                .len(),
            2
        );
        for range in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            assert!(
                Scheduler::default()
                    .choose(SCOPE, Some(range), &pool)
                    .is_err()
            );
        }
        let too_many: Vec<_> = (0..=MAX_ENTITIES as u32).map(candidate).collect();
        assert!(Scheduler::default().choose(SCOPE, None, &too_many).is_err());
        for field in 0..3 {
            let mut duplicate = vec![candidate(0), candidate(1)];
            match field {
                0 => duplicate[1].key.object_index = duplicate[0].key.object_index,
                1 => duplicate[1].key.object_id = duplicate[0].key.object_id,
                _ => duplicate[1].key.lifetime = duplicate[0].key.lifetime,
            }
            assert!(
                Scheduler::default()
                    .choose(SCOPE, None, &duplicate)
                    .is_err()
            );
        }
        let mut ambiguous = vec![candidate(0), candidate(1)];
        for c in &mut ambiguous {
            c.selected = true;
        }
        assert!(
            Scheduler::default()
                .choose(SCOPE, None, &ambiguous)
                .is_err()
        );
    }
}

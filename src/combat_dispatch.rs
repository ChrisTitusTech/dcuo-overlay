//! Bounded synchronous read-only checks immediately before a supported cast tap.
use crate::{combat, combat_abilities, combat_relationship, memory, native, process};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_millis(70);
fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b)
        .ok_or_else(|| "Dispatch address overflow".into())
}
fn pointer(v: u64) -> Result<usize, String> {
    if !(0x10000..=0x0000_7fff_ffff_ffff).contains(&v) {
        return Err("Invalid dispatch pointer".into());
    }
    usize::try_from(v).map_err(|_| "Dispatch pointer exceeds host".into())
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn active(intent: &combat::Intent, cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() || Instant::now() >= intent.expires_at {
        Err("Dispatch cancelled or expired".into())
    } else {
        Ok(())
    }
}
fn read_budget(started: Instant, calls: usize, total: usize, size: usize) -> Result<(), String> {
    if started.elapsed() > LIMIT
        || size == 0
        || size > 4096
        || calls >= 2048
        || total > 256 * 1024 - size
    {
        return Err("Dispatch native read budget reached".into());
    }
    Ok(())
}
fn same_image_region(region: &process::Mapping, candidate: &process::Mapping) -> bool {
    // Windows candidate() enriches the main header region with its executable
    // path. VirtualQueryEx regions carry no path; keep every kernel region
    // attribute exact while comparing their unannotated identity.
    let mut expected = candidate.clone();
    if expected.device == "windows-mapped" && expected.inode == 0 && region.path.is_none() {
        expected.path = None;
    }
    region == &expected
}
fn action_rule<'a>(
    config: &'a combat::Config,
    intent: &combat::Intent,
) -> Result<&'a combat::Rule, String> {
    config.validate()?;
    if !config.enabled
        || config.version != intent.config_version
        || serde_json::to_string(config).map_err(|e| e.to_string())? != intent.config_signature
        || intent.binding.build != native::PROFILE_ID
        || intent.binding.profile != native::COMBAT_ACTION_PROFILE
    {
        return Err("Dispatch configuration/profile changed".into());
    }
    let rule = config
        .rules
        .iter()
        .find(|r| r.id == intent.rule_id && r.enabled)
        .ok_or("Dispatch rule unavailable")?;
    if rule.action != intent.action
        || !matches!(rule.predicate, combat::Predicate::TargetHostile)
        || intent.target.is_none()
        || intent.action.primitive != combat::Primitive::Tap
        || intent.action.duration_ms != 0
        || intent.action.contract_revision != 1
        || !intent.action.targeted
    {
        return Err("Unsupported dispatch action contract".into());
    }
    let expected = match intent.action.kind {
        combat::ActionKind::Ability(2) => "2",
        combat::ActionKind::Ability(3) => "3",
        _ => return Err("Unsupported dispatch action".into()),
    };
    if intent.action.keys != [expected.to_owned()] {
        return Err("Dispatch key contract changed".into());
    }
    Ok(rule)
}
struct Guard<F> {
    read: F,
    watched: Vec<(usize, Vec<u8>)>,
}
#[derive(Clone, Copy, Debug)]
struct Chain {
    controller: usize,
    pawn: usize,
    target: usize,
    world: usize,
    input: usize,
}
impl<F: FnMut(usize, usize) -> Result<Vec<u8>, String>> Guard<F> {
    fn get(&mut self, a: usize, s: usize) -> Result<Vec<u8>, String> {
        pointer(a as u64)?;
        add(a, s)?;
        let b = (self.read)(a, s)?;
        if b.len() != s {
            return Err("Partial dispatch read".into());
        }
        Ok(b)
    }
    fn watch(&mut self, a: usize, s: usize) -> Result<Vec<u8>, String> {
        let b = self.get(a, s)?;
        self.watched.push((a, b.clone()));
        Ok(b)
    }
    fn ptr(&mut self, a: usize) -> Result<usize, String> {
        pointer(u64_at(&self.watch(a, 8)?, 0))
    }
    fn stable(&mut self) -> Result<(), String> {
        for (a, b) in &self.watched {
            if (self.read)(*a, b.len())? != *b {
                return Err("Dispatch dependencies changed".into());
            }
        }
        Ok(())
    }
    #[cfg(test)]
    fn chain(&mut self, base: usize, intent: &combat::Intent) -> Result<Chain, String> {
        self.chain_mode(base, intent, false)
    }
    fn chain_mode(
        &mut self,
        base: usize,
        intent: &combat::Intent,
        selecting: bool,
    ) -> Result<Chain, String> {
        let engine = self.ptr(add(base, 0x2161f00)?)?;
        let players = self.watch(add(engine, 0x6b4)?, 16)?;
        if u32_at(&players, 8) != 1 || !(1..=64).contains(&u32_at(&players, 12)) {
            return Err("Dispatch local player ambiguity".into());
        }
        let array = pointer(u64_at(&players, 0))?;
        let local = self.ptr(array)?;
        let controller = self.ptr(add(local, 0x64)?)?;
        let pawn = self.ptr(add(controller, 0x290)?)?;
        if pawn as u64 != intent.binding.pawn
            || u64_at(&self.watch(add(pawn, 0x68)?, 8)?, 0) != intent.binding.owner
        {
            return Err("Dispatch controlled owner changed".into());
        }
        let world = self.ptr(add(pawn, 0x164)?)?;
        if world as u64 != intent.binding.world {
            return Err("Dispatch world changed".into());
        }
        let mode = self.ptr(add(controller, 0x7f8)?)?;
        if self.ptr(add(mode, 0x5c)?)? != controller || self.ptr(add(mode, 0x64)?)? != pawn {
            return Err("Dispatch targeting owner changed".into());
        }
        let expected = intent.target.ok_or("Dispatch target absent")?;
        let selected = u64_at(&self.watch(add(mode, 0x70)?, 8)?, 0);
        let target = if selecting {
            if selected != 0 {
                return Err("Target selection preserves an existing target".into());
            }
            pointer(expected.lifetime)?
        } else {
            pointer(selected)?
        };
        if target as u64 != expected.lifetime
            || u32_at(&self.watch(add(target, 8)?, 4)?, 0) != expected.object_index
            || u64_at(&self.watch(add(target, 0x68)?, 8)?, 0) != expected.object_id
            || self.ptr(add(target, 0x164)?)? != world
        {
            return Err("Dispatch target changed".into());
        }
        let objects = self.watch(add(base, 0x2177cd8)?, 16)?;
        let count = u32_at(&objects, 8);
        let capacity = u32_at(&objects, 12);
        if count > 250_000
            || count == 0
            || capacity < count
            || capacity > 500_000
            || expected.object_index >= count
        {
            return Err("Dispatch object table bounds changed".into());
        }
        let slots = pointer(u64_at(&objects, 0))?;
        if self.ptr(add(slots, expected.object_index as usize * 8)?)? != target {
            return Err("Dispatch target table membership changed".into());
        }
        let input = self.ptr(add(controller, 0x618)?)?;
        let chain = Chain {
            controller,
            pawn,
            target,
            world,
            input,
        };
        self.context(base, chain)?;
        Ok(chain)
    }
    fn context(&mut self, base: usize, c: Chain) -> Result<(), String> {
        for actor in [c.pawn, c.target] {
            let health = self.get(add(actor, 0x5f4)?, 8)?;
            let maximum = f32::from_bits(u32_at(&health, 0));
            let current = f32::from_bits(u32_at(&health, 4));
            if !maximum.is_finite()
                || !current.is_finite()
                || maximum <= 0.0
                || current <= 0.0
                || current > maximum
            {
                return Err("Dispatch player or target health unavailable".into());
            }
        }
        let flags = u32_at(&self.get(add(c.target, 0x78)?, 4)?, 0);
        let pending = u32_at(&self.get(add(c.target, 0x80)?, 4)?, 0);
        let state = u32_at(&self.get(add(c.target, 0x564)?, 8)?, 0);
        let npc = u32_at(&self.get(add(c.target, 0x568)?, 4)?, 0);
        if flags & 0x10400 != 0
            || pending & 8 != 0
            || state & 0x20000 != 0
            || npc & 2 == 0
            || npc & 0x40 != 0
        {
            return Err("Dispatch target unavailable".into());
        }
        let cinematic = u32_at(&self.get(add(c.controller, 0x4c0)?, 4)?, 0);
        let counter = u32_at(&self.get(add(c.pawn, 0x720)?, 4)?, 0);
        let locks = u32_at(&self.get(add(c.pawn, 0x564)?, 4)?, 0);
        if cinematic & 0x20000 != 0
            || counter != 0
            || locks & (0x4000 | 0x10000 | 0x20000 | 0x80000 | 0x800000 | 0x2000000 | 0x4000000)
                != 0
        {
            return Err("Dispatch player context locked".into());
        }
        let chat = self.ptr(add(base, 0x2165400)?)?;
        if u32_at(&self.get(add(chat, 0xc)?, 4)?, 0) != 0
            || self.get(add(c.input, 0x2b8)?, 1)?[0] != 0
        {
            return Err("Dispatch chat or menu active".into());
        }
        Ok(())
    }
    fn range(
        &mut self,
        c: Chain,
        rule: &combat::Rule,
        ability_range: f32,
        max_vertical_delta: Option<f64>,
    ) -> Result<(), String> {
        let mut xyz = [[0f64; 3]; 2];
        for (result, actor) in xyz.iter_mut().zip([c.pawn, c.target]) {
            let b = self.get(add(actor, 0xd0)?, 12)?;
            for (i, value) in result.iter_mut().enumerate() {
                *value = f32::from_bits(u32_at(&b, i * 4)) as f64;
                if !value.is_finite() || value.abs() > 10_000_000.0 {
                    return Err("Invalid dispatch position".into());
                }
            }
        }
        let distance = xyz[0]
            .iter()
            .zip(xyz[1])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        if !ability_range.is_finite()
            || ability_range <= 0.0
            || distance + rule.uncertainty > rule.hard_range.min(ability_range as f64)
        {
            return Err("Dispatch target outside declared range".into());
        }
        if let Some(max_dz) = max_vertical_delta {
            let dz = (xyz[0][2] - xyz[1][2]).abs();
            if !dz.is_finite() || dz > max_dz {
                return Err("Dispatch target vertical height exceeds limit".into());
            }
        }
        Ok(())
    }
    fn bindings(&mut self, base: usize, input: usize) -> Result<(), String> {
        let names = self.watch(add(base, 0x2177c50)?, 16)?;
        let count = u32_at(&names, 8);
        let cap = u32_at(&names, 12);
        crate::native::name_table_bounds(count, cap)?;
        let names_base = pointer(u64_at(&names, 0))?;
        let mut cache = HashMap::new();
        for (index, expected) in [(0, "None"), (1, "ByteProperty"), (2, "IntProperty")] {
            if self.name(names_base, count, index, &mut cache)? != expected {
                return Err("Dispatch name anchors changed".into());
            }
        }
        let header = self.watch(add(input, 0x9c)?, 16)?;
        let count_rows = u32_at(&header, 8) as usize;
        let capacity = u32_at(&header, 12) as usize;
        if count_rows == 0 || count_rows > 512 || capacity < count_rows || capacity > 1024 {
            return Err("Dispatch binding bounds".into());
        }
        let rows_base = pointer(u64_at(&header, 0))?;
        let mut rows = Vec::with_capacity(count_rows * 28);
        for start in (0..count_rows).step_by(128) {
            rows.extend(self.watch(
                add(rows_base, start * 28)?,
                (count_rows - start).min(128) * 28,
            )?);
        }
        let expected = [
            ("Two", "GBA_SuperPowerTwo"),
            ("Three", "GBA_SuperPowerThree"),
            (
                "GBA_SUPERPOWERTWO",
                "SuperpowerTwoDown | OnRelease SuperpowerTwoUp",
            ),
            (
                "GBA_SUPERPOWERTHREE",
                "SuperpowerThreeDown | OnRelease SuperpowerThreeUp",
            ),
        ];
        let mut found = [false; 4];
        for row in rows.chunks_exact(28) {
            let name = self.name(names_base, count, u32_at(row, 0), &mut cache)?;
            if let Some(index) = expected
                .iter()
                .position(|(key, _)| name.eq_ignore_ascii_case(key))
            {
                // Reflected KeyBind defines only bits 0..=5 (0x3f); upper bits can carry uninitialized heap data.
                if found[index] || u32_at(row, 4) != 0 || u32_at(row, 24) & 0x3f != 0 {
                    return Err("Dispatch binding ambiguous or modified".into());
                }
                let count = u32_at(row, 16) as usize;
                let capacity = u32_at(row, 20) as usize;
                if !(1..=128).contains(&count) || capacity < count || capacity > 512 {
                    return Err("Dispatch command bounds".into());
                }
                let address = pointer(u64_at(row, 8))?;
                let bytes = self.watch(address, count * 2)?;
                let units = bytes
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect::<Vec<_>>();
                if units.last() != Some(&0) || units[..count - 1].contains(&0) {
                    return Err("Dispatch command termination".into());
                }
                let command = String::from_utf16(&units[..count - 1])
                    .map_err(|_| "Invalid dispatch command encoding")?;
                if !command.eq_ignore_ascii_case(expected[index].1) {
                    return Err("Dispatch actual key command changed".into());
                }
                found[index] = true;
            }
        }
        if found.contains(&false) {
            return Err("Dispatch key bindings unavailable".into());
        }
        Ok(())
    }
    fn name(
        &mut self,
        base: usize,
        count: u32,
        index: u32,
        cache: &mut HashMap<u32, String>,
    ) -> Result<String, String> {
        if let Some(value) = cache.get(&index) {
            return Ok(value.clone());
        }
        if index >= count {
            return Err("Dispatch name index outside table".into());
        }
        let entry = self.ptr(add(base, index as usize * 8)?)?;
        let bytes = self.watch(add(entry, 0x14)?, 256)?;
        let end = bytes
            .iter()
            .position(|b| *b == 0)
            .ok_or("Unterminated dispatch name")?;
        if end == 0 || !bytes[..end].iter().all(u8::is_ascii_graphic) {
            return Err("Invalid dispatch name encoding".into());
        }
        let value =
            String::from_utf8(bytes[..end].to_vec()).map_err(|_| "Invalid dispatch name")?;
        cache.insert(index, value.clone());
        Ok(value)
    }
}

/// Called synchronously before each supported press, sharing no background reader.
pub fn revalidate(
    config: &combat::Config,
    intent: &combat::Intent,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    revalidate_mode(config, intent, cancelled, false)
}

/// Fresh selection checks use the same native candidate/context/readiness/range
/// guard, require an empty selected-target slot, and never authorize a cast.
pub fn revalidate_target_selection(
    config: &combat::Config,
    intent: &combat::Intent,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    if !config.auto_target {
        return Err("Automatic target selection is disabled".into());
    }
    revalidate_mode(config, intent, cancelled, true)
}

fn revalidate_mode(
    config: &combat::Config,
    intent: &combat::Intent,
    cancelled: impl Fn() -> bool,
    selecting: bool,
) -> Result<(), String> {
    let started = Instant::now();
    active(intent, &cancelled)?;
    action_rule(config, intent)?;
    let pid = i32::try_from(intent.binding.pid).map_err(|_| "Dispatch PID exceeds host")?;
    let candidate = process::candidate(pid).map_err(|e| e.to_string())?;
    if candidate.identity.start_ticks != intent.binding.process_start {
        return Err("Dispatch process identity changed".into());
    }
    let base = candidate.mapping.start;
    let mut maps = process::mappings(pid).map_err(|e| e.to_string())?;
    maps.sort_by_key(|m| m.start);
    if !maps
        .iter()
        .any(|region| same_image_region(region, &candidate.mapping))
    {
        return Err("Dispatch image mapping changed".into());
    }
    let mut calls = 0usize;
    let mut total = 0usize;
    let read = |address: usize, size: usize| -> Result<Vec<u8>, String> {
        active(intent, &cancelled)?;
        read_budget(started, calls, total, size)?;
        let end = add(address, size)?;
        let index = maps.partition_point(|m| m.start <= address);
        let mapping = index
            .checked_sub(1)
            .and_then(|i| maps.get(i))
            .ok_or("Dispatch unreadable address")?;
        if !mapping.readable || end > mapping.end {
            return Err("Dispatch unreadable range".into());
        }
        calls += 1;
        total += size;
        memory::read_discovery(&candidate.identity, mapping, address, size)
            .map_err(|e| e.to_string())
    };
    validate_fields(base, config, intent, selecting, read, &cancelled)?;
    active(intent, &cancelled)?;
    let final_candidate = process::candidate(pid).map_err(|e| e.to_string())?;
    active(intent, &cancelled)?;
    if started.elapsed() > LIMIT
        || final_candidate.identity != candidate.identity
        || final_candidate.mapping != candidate.mapping
    {
        return Err("Dispatch source expired or changed".into());
    }
    Ok(())
}

/// Same field validation with an owned in-process read adapter. The caller must
/// prove the executable, process creation, main-thread boundary and cancellation
/// channel; this function never invokes game code or discovers another process.
pub fn revalidate_in_process(
    base: usize,
    config: &combat::Config,
    intent: &combat::Intent,
    selecting: bool,
    cancelled: impl Fn() -> bool,
    mut local_read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    if selecting && !config.auto_target {
        return Err("Automatic target selection is disabled".into());
    }
    let started = Instant::now();
    let mut calls = 0;
    let mut total = 0;
    let read = |address, size| {
        active(intent, &cancelled)?;
        read_budget(started, calls, total, size)?;
        calls += 1;
        total += size;
        let bytes = local_read(address, size)?;
        if started.elapsed() > LIMIT {
            return Err("In-process dispatch deadline exceeded".into());
        }
        Ok(bytes)
    };
    validate_fields(base, config, intent, selecting, read, &cancelled)?;
    if started.elapsed() > LIMIT {
        return Err("In-process dispatch deadline exceeded".into());
    }
    active(intent, &cancelled)
}
fn validate_fields(
    base: usize,
    config: &combat::Config,
    intent: &combat::Intent,
    selecting: bool,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let rule = action_rule(config, intent)?;
    let mut guard = Guard {
        read,
        watched: Vec::new(),
    };
    let chain = guard.chain_mode(base, intent, selecting)?;
    let local_client = guard.ptr(add(chain.pawn, 0x5c)?)?;
    let target_client = guard.ptr(add(chain.target, 0x5c)?)?;
    if combat_relationship::hostile(base, local_client, target_client, |a, s| guard.watch(a, s))?
        != Some(true)
        || combat_relationship::targetable(
            base,
            local_client,
            target_client,
            chain.target,
            |a, s| guard.watch(a, s),
        )? != Some(true)
    {
        return Err("Dispatch hostility or targetability unproven".into());
    }
    let clock_address = add(chain.world, 0x4e8)?;
    let facts = combat_abilities::capture(base, chain.pawn, chain.controller, |a, s| {
        if a == clock_address && s == 4 {
            guard.get(a, s)
        } else {
            guard.watch(a, s)
        }
    })?;
    if facts.chat_open || facts.ui_mode != 0 || !facts.input_window || !facts.combo_idle {
        return Err("Dispatch ability context unavailable".into());
    }
    let slot = match intent.action.kind {
        combat::ActionKind::Ability(slot) => slot,
        _ => return Err("Unsupported dispatch action".into()),
    };
    let ability = facts
        .abilities
        .iter()
        .find(|a| a.slot == slot)
        .ok_or("Dispatch ability absent")?;
    if ability.cooldown_ms != Some(0) || ability.power_enough != Some(true) {
        return Err("Dispatch ability not ready".into());
    }
    guard.range(chain, rule, ability.range_units, config.max_vertical_delta)?;
    guard.bindings(base, chain.input)?;
    guard.stable()?;
    let current = guard.chain_mode(base, intent, selecting)?;
    if current.world != chain.world
        || current.controller != chain.controller
        || current.input != chain.input
    {
        return Err("Dispatch controlled context changed".into());
    }
    guard.range(
        current,
        rule,
        ability.range_units,
        config.max_vertical_delta,
    )?;
    let combo = guard.ptr(add(current.pawn, 0xb7c)?)?;
    if guard.ptr(add(combo, 0x5c)?)? != current.pawn {
        return Err("Dispatch combo owner changed".into());
    }
    let state = guard.get(add(combo, 0x64)?, 5)?;
    if u32_at(&state, 0) & 1 == 0 || state[4] != 0x33 {
        return Err("Dispatch combo became busy".into());
    }
    active(intent, cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[test]
    fn windows_image_path_annotation_preserves_exact_region_identity() {
        let annotated = process::Mapping {
            start: 0x140000000,
            end: 0x140001000,
            readable: true,
            writable: false,
            executable: false,
            offset: 0,
            device: "windows-mapped".into(),
            inode: 0,
            path: Some("C:\\client\\DCGAME.EXE".into()),
        };
        let mut raw = annotated.clone();
        raw.path = None;
        assert!(same_image_region(&raw, &annotated));
        for changed in [
            process::Mapping {
                end: raw.end + 1,
                ..raw.clone()
            },
            process::Mapping {
                start: raw.start + 1,
                ..raw.clone()
            },
            process::Mapping {
                readable: false,
                ..raw.clone()
            },
            process::Mapping {
                writable: true,
                ..raw.clone()
            },
            process::Mapping {
                executable: true,
                ..raw.clone()
            },
            process::Mapping {
                offset: 1,
                ..raw.clone()
            },
            process::Mapping {
                device: "windows-private".into(),
                ..raw.clone()
            },
            process::Mapping {
                path: Some("C:\\other.exe".into()),
                ..raw.clone()
            },
        ] {
            assert!(!same_image_region(&changed, &annotated));
        }
        let linux = process::Mapping {
            device: "103:09".into(),
            inode: 7,
            ..annotated
        };
        let anonymous = process::Mapping {
            path: None,
            ..linux.clone()
        };
        assert!(!same_image_region(&anonymous, &linux));
    }
    fn contract() -> (combat::Config, combat::Intent) {
        let action = combat::Action {
            kind: combat::ActionKind::Ability(2),
            primitive: combat::Primitive::Tap,
            keys: vec!["2".into()],
            duration_ms: 0,
            contract_revision: 1,
            targeted: true,
        };
        let config = combat::Config {
            enabled: true,
            rules: vec![combat::Rule {
                id: 1,
                name: "cast".into(),
                enabled: true,
                priority: 0,
                predicate: combat::Predicate::TargetHostile,
                action: action.clone(),
                trigger: combat::Trigger::OncePerEntry,
                enter_range: 100.,
                exit_range: 120.,
                hard_range: 150.,
                uncertainty: 1.,
                dwell_ms: 0,
                minimum_interval_ms: 100,
            }],
            ..Default::default()
        };
        let intent = combat::Intent {
            rule_id: 1,
            config_version: config.version,
            config_signature: serde_json::to_string(&config).unwrap(),
            binding: combat::Binding {
                pawn: 0x60000,
                context_generation: 1,
                pid: 1,
                process_start: 1,
                build: native::PROFILE_ID.into(),
                profile: native::COMBAT_ACTION_PROFILE.into(),
                session: 1,
                world: 0x70000,
                owner: 7,
            },
            sequence: 1,
            expires_at: Instant::now() + Duration::from_secs(1),
            action,
            target: Some(combat::EntityKey {
                object_index: 1,
                object_id: 42,
                lifetime: 0x80000,
            }),
        };
        (config, intent)
    }
    #[derive(Default)]
    struct Memory(BTreeMap<usize, u8>);
    impl Memory {
        fn put(&mut self, a: usize, b: &[u8]) {
            for (i, v) in b.iter().enumerate() {
                self.0.insert(a + i, *v);
            }
        }
        fn zero(&mut self, a: usize, s: usize) {
            self.put(a, &vec![0; s]);
        }
        fn u64(&mut self, a: usize, v: u64) {
            self.put(a, &v.to_le_bytes());
        }
        fn u32(&mut self, a: usize, v: u32) {
            self.put(a, &v.to_le_bytes());
        }
        fn read(&self, a: usize, s: usize) -> Result<Vec<u8>, String> {
            (a..a + s)
                .map(|p| {
                    self.0
                        .get(&p)
                        .copied()
                        .ok_or_else(|| "Unmapped fixture".into())
                })
                .collect()
        }
    }
    fn bindings_fixture() -> Memory {
        let mut m = Memory::default();
        let base = 0x10000;
        let input = 0x30000;
        m.u64(base + 0x2177c50, 0x40000);
        m.u32(base + 0x2177c58, 8);
        m.u32(base + 0x2177c5c, 8);
        let names = [
            "None",
            "ByteProperty",
            "IntProperty",
            "Two",
            "Three",
            "GBA_SUPERPOWERTWO",
            "GBA_SUPERPOWERTHREE",
            "F1",
        ];
        for (i, name) in names.iter().enumerate() {
            let address = 0x50000 + i * 512;
            m.u64(0x40000 + i * 8, address as u64);
            m.zero(address + 0x14, 256);
            m.put(address + 0x14, name.as_bytes());
        }
        m.u64(input + 0x9c, 0x60000);
        m.u32(input + 0xa4, 5);
        m.u32(input + 0xa8, 5);
        let commands = [
            "GBA_SuperPowerTwo",
            "GBA_SuperPowerThree",
            "SuperpowerTwoDown | OnRelease SuperpowerTwoUp",
            "SuperpowerThreeDown | OnRelease SuperpowerThreeUp",
        ];
        for (i, command) in commands.iter().enumerate() {
            let row = 0x60000 + i * 28;
            m.zero(row, 28);
            m.u32(row, (i + 3) as u32);
            let address = 0x70000 + i * 512;
            let bytes = command
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            m.u64(row + 8, address as u64);
            m.u32(row + 16, (bytes.len() / 2) as u32);
            m.u32(row + 20, (bytes.len() / 2) as u32);
            m.put(address, &bytes);
        }
        // An unrelated personal command is deliberately unmapped and must never be decoded.
        m.zero(0x60000 + 4 * 28, 28);
        m.u32(0x60000 + 4 * 28, 7);
        m.u64(0x60000 + 4 * 28 + 8, 0xdead0000);
        m
    }
    #[test]
    fn action_scope_expiry_and_cancellation() {
        let (config, mut intent) = contract();
        assert!(action_rule(&config, &intent).is_ok());
        assert!(active(&intent, &|| true).is_err());
        assert!(revalidate(&config, &intent, || true).is_err());
        intent.expires_at = Instant::now();
        assert!(active(&intent, &|| false).is_err());
        assert!(revalidate(&config, &intent, || false).is_err());
        for kind in [
            combat::ActionKind::Attack,
            combat::ActionKind::Block,
            combat::ActionKind::Dodge,
            combat::ActionKind::Ability(4),
        ] {
            let (mut c, mut i) = contract();
            i.action.kind = kind;
            c.rules[0].action = i.action.clone();
            i.config_signature = serde_json::to_string(&c).unwrap();
            assert!(action_rule(&c, &i).is_err());
        }
        let (mut c, i) = contract();
        c.version += 1;
        assert!(action_rule(&c, &i).is_err());
        let (c, mut i) = contract();
        i.action.keys = vec!["3".into()];
        assert!(action_rule(&c, &i).is_err());
        let (mut c, mut i) = contract();
        c.rules[0].predicate = combat::Predicate::HealthBelow(0.5);
        i.config_signature = serde_json::to_string(&c).unwrap();
        assert!(action_rule(&c, &i).is_err());
    }
    #[test]
    fn read_budgets_fail_before_any_foreign_access() {
        let now = Instant::now();
        assert!(read_budget(now, 2047, 256 * 1024 - 4096, 4096).is_ok());
        for (calls, total, size) in [
            (2048, 0, 1),
            (0, 0, 0),
            (0, 0, 4097),
            (0, 256 * 1024, 1),
            (0, 0, usize::MAX),
        ] {
            assert!(read_budget(now, calls, total, size).is_err());
        }
        assert!(read_budget(now - Duration::from_millis(71), 0, 0, 1).is_err());
    }
    #[test]
    fn actual_bindings_and_selected_command_mutations() {
        let mut m = bindings_fixture();
        {
            let mut g = Guard {
                read: |a, s| m.read(a, s),
                watched: vec![],
            };
            g.bindings(0x10000, 0x30000).unwrap();
            g.stable().unwrap();
        }
        m.u32(0x60000 + 24, 0x7f80_0080);
        {
            let mut g = Guard {
                read: |a, s| m.read(a, s),
                watched: vec![],
            };
            g.bindings(0x10000, 0x30000).unwrap();
            g.stable().unwrap();
        }
        for modifier in [1, 0x08, 0x20, 0x7f80_0081] {
            m.u32(0x60000 + 24, modifier);
            let mut g = Guard {
                read: |a, s| m.read(a, s),
                watched: vec![],
            };
            assert!(g.bindings(0x10000, 0x30000).is_err());
        }
        m.u32(0x60000 + 24, 0);
        let mut count = 0;
        let mut g = Guard {
            read: |a, s| {
                let mut b = m.read(a, s)?;
                if a == 0x70000 {
                    count += 1;
                    if count > 1 {
                        b[0] ^= 1;
                    }
                }
                Ok(b)
            },
            watched: vec![],
        };
        g.bindings(0x10000, 0x30000).unwrap();
        assert!(g.stable().is_err());
    }
    #[test]
    fn chat_menu_and_wrong_target_are_independent_gates() {
        let (_, intent) = contract();
        let mut m = Memory::default();
        let c = Chain {
            controller: 0x40000,
            pawn: 0x60000,
            target: 0x80000,
            world: 0x70000,
            input: 0x30000,
        };
        m.u32(c.target + 0x78, 0);
        m.u32(c.target + 0x80, 0);
        m.zero(c.target + 0x564, 8);
        m.u32(c.target + 0x568, 2);
        m.u32(c.controller + 0x4c0, 0);
        m.u32(c.pawn + 0x720, 0);
        m.u32(c.pawn + 0x564, 0);
        m.u64(0x10000 + 0x2165400, 0x90000);
        m.u32(0x9000c, 0);
        m.put(c.input + 0x2b8, &[0]);
        for actor in [c.pawn, c.target] {
            m.put(
                actor + 0x5f4,
                &[100f32.to_le_bytes(), 100f32.to_le_bytes()].concat(),
            );
        }
        {
            let mut g = Guard {
                read: |a, s| m.read(a, s),
                watched: vec![],
            };
            g.context(0x10000, c).unwrap();
        }
        for actor in [c.pawn, c.target] {
            for health in [0.0, f32::NAN] {
                m.put(
                    actor + 0x5f4,
                    &[100f32.to_le_bytes(), health.to_le_bytes()].concat(),
                );
                let mut g = Guard {
                    read: |a, s| m.read(a, s),
                    watched: vec![],
                };
                assert!(g.context(0x10000, c).is_err());
            }
            m.put(
                actor + 0x5f4,
                &[100f32.to_le_bytes(), 100f32.to_le_bytes()].concat(),
            );
        }
        for (address, bytes) in [
            (0x9000c, 1u32.to_le_bytes().to_vec()),
            (c.input + 0x2b8, vec![1]),
        ] {
            let original = m.read(address, bytes.len()).unwrap();
            m.put(address, &bytes);
            let mut g = Guard {
                read: |a, s| m.read(a, s),
                watched: vec![],
            };
            assert!(g.context(0x10000, c).is_err());
            m.put(address, &original);
        }
        // The target identity comparison is tested through the actual chain, stopping before optional sources.
        m.u64(0x10000 + 0x2161f00, 0xa0000);
        m.u64(0xa06b4, 0xb0000);
        m.u32(0xa06bc, 1);
        m.u32(0xa06c0, 1);
        m.u64(0xb0000, 0xc0000);
        m.u64(0xc0064, c.controller as u64);
        m.u64(c.controller + 0x290, c.pawn as u64);
        m.u64(c.pawn + 0x68, 7);
        m.u64(c.pawn + 0x164, c.world as u64);
        m.u64(c.controller + 0x7f8, 0xd0000);
        m.u64(0xd005c, c.controller as u64);
        m.u64(0xd0064, c.pawn as u64);
        m.u64(0xd0070, 0xe0000);
        let mut g = Guard {
            read: |a, s| m.read(a, s),
            watched: vec![],
        };
        assert!(
            g.chain(0x10000, &intent)
                .unwrap_err()
                .contains("target changed")
        );
    }
}

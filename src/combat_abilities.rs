//! Bounded, read-only facts for the exact-build, user-confirmed tray slots 2/3.
//! Callers must establish reflected classes, profile, process/session identity and
//! keyboard bindings independently. These facts never establish permission to cast.
use std::collections::BTreeSet;

const MAX_CALLS: usize = 1024;
const MAX_BYTES: usize = 128 * 1024;
const MAX_INDEX: usize = 4096;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Ability {
    pub slot: u8,
    pub id: u32,
    pub name: String,
    pub cooldown_ms: Option<u32>,
    pub range_units: f32,
    pub power_cost: Option<u32>,
    pub supercharge_cost: u32,
    /// Both current power and supercharge cover this exact action's costs.
    pub power_enough: Option<bool>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    pub abilities: Vec<Ability>,
    /// At most one independently unavailable ability reason per requested slot.
    pub errors: Vec<(u8, String)>,
    pub chat_open: bool,
    pub ui_mode: u8,
    pub input_window: bool,
    pub combo_idle: bool,
}
struct Reader<F> {
    read: F,
    watched: Vec<(usize, Vec<u8>)>,
    calls: usize,
    bytes: usize,
}
impl<F: FnMut(usize, usize) -> Result<Vec<u8>, String>> Reader<F> {
    fn get(&mut self, address: usize, size: usize) -> Result<Vec<u8>, String> {
        valid_address(address, size)?;
        // Reserve an equal budget for every final coherence reread.
        if self.calls >= MAX_CALLS / 2
            || self.bytes > MAX_BYTES / 2
            || size > MAX_BYTES / 2 - self.bytes
        {
            return Err("ability capture read budget exceeded".into());
        }
        self.calls += 1;
        self.bytes += size;
        let bytes = (self.read)(address, size)?;
        if bytes.len() != size {
            return Err("short ability read".into());
        }
        self.watched.push((address, bytes.clone()));
        Ok(bytes)
    }
    fn pointer(&mut self, address: usize) -> Result<usize, String> {
        let bytes = self.get(address, 8)?;
        let pointer = usize::try_from(u64_at(&bytes, 0)).map_err(|_| "pointer width overflow")?;
        valid_address(pointer, 1)?;
        Ok(pointer)
    }
    /// World time is a bracketed volatile clock, not an equality-watched field.
    fn clock(&mut self, address: usize) -> Result<f32, String> {
        valid_address(address, 4)?;
        if self.calls >= MAX_CALLS || self.bytes > MAX_BYTES - 4 {
            return Err("ability clock budget exceeded".into());
        }
        self.calls += 1;
        self.bytes += 4;
        let b = (self.read)(address, 4)?;
        if b.len() != 4 {
            return Err("short world clock read".into());
        }
        let value = f32_at(&b, 0);
        if !value.is_finite() || value < 0.0 {
            return Err("invalid world clock".into());
        }
        Ok(value)
    }
    fn stable(&mut self) -> Result<(), String> {
        for (address, bytes) in &self.watched {
            self.calls += 1;
            self.bytes += bytes.len();
            if self.calls > MAX_CALLS || self.bytes > MAX_BYTES {
                return Err("ability reread budget exceeded".into());
            }
            if (self.read)(*address, bytes.len())? != *bytes {
                return Err("ability source changed during capture".into());
            }
        }
        Ok(())
    }
}
fn valid_address(address: usize, size: usize) -> Result<(), String> {
    if address < 0x10000
        || size == 0
        || address
            .checked_add(size)
            .is_none_or(|end| end > 0x0000_8000_0000_0000usize)
    {
        Err("invalid ability source address".into())
    } else {
        Ok(())
    }
}
fn add(address: usize, offset: usize) -> Result<usize, String> {
    address
        .checked_add(offset)
        .ok_or_else(|| "ability address overflow".into())
}
fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn i16_at(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn pointer_at(b: &[u8], o: usize) -> Result<usize, String> {
    let p = usize::try_from(u64_at(b, o)).map_err(|_| "pointer width overflow")?;
    valid_address(p, 1)?;
    Ok(p)
}
/// TMap chaining uses signed -1, unlike the separate native index BSTs (0).
fn map_lookup<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Reader<F>,
    header: usize,
    key: u32,
    stride: usize,
    next: usize,
) -> Result<Option<Vec<u8>>, String> {
    let h = r.get(header, 72)?;
    let count = i32_at(&h, 8);
    let capacity = i32_at(&h, 12);
    if count < 0 || capacity < count || capacity as usize > MAX_INDEX {
        return Err("invalid ability map bounds".into());
    }
    if count == 0 {
        return Ok(None);
    }
    let data = pointer_at(&h, 0)?;
    let hashes = u32_at(&h, 0x44);
    if hashes == 0 || !hashes.is_power_of_two() || hashes as usize > MAX_INDEX {
        return Err("invalid ability hash bounds".into());
    }
    let bucket_pointer = u64_at(&h, 0x3c);
    let buckets = if bucket_pointer == 0 {
        if hashes != 1 {
            return Err("inline ability hash has multiple buckets".into());
        }
        add(header, 0x38)?
    } else {
        pointer_at(&h, 0x3c)?
    };
    let bucket = (key & (hashes - 1)) as usize;
    let mut index = i32_at(&r.get(add(buckets, bucket * 4)?, 4)?, 0);
    let mut seen = BTreeSet::new();
    let mut found = None;
    for _ in 0..MAX_DEPTH {
        if index == -1 {
            return Ok(found);
        }
        if index < 0 || index >= count || !seen.insert(index) {
            return Err("invalid or cyclic ability hash chain".into());
        }
        let node = r.get(add(data, index as usize * stride)?, stride)?;
        if u32_at(&node, 0) == key {
            if found.is_some() {
                return Err("duplicate ability map key".into());
            }
            found = Some(node.clone());
        }
        index = i32_at(&node, next);
    }
    if index == -1 {
        Ok(found)
    } else {
        Err("ability hash depth exceeded".into())
    }
}
enum AbilityFailure {
    Fatal(String),
    Unavailable(String),
}
impl From<String> for AbilityFailure {
    fn from(v: String) -> Self {
        Self::Fatal(v)
    }
}
impl From<&str> for AbilityFailure {
    fn from(v: &str) -> Self {
        Self::Fatal(v.into())
    }
}
struct Definition {
    name: String,
    range: f32,
    cooldown: Option<u32>,
    power: u32,
    supercharge: u32,
}
fn definition<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Reader<F>,
    base: usize,
    root: usize,
    id: u32,
    expected: &str,
) -> Result<Definition, AbilityFailure> {
    let mut node = root;
    let mut seen = BTreeSet::new();
    for _ in 0..MAX_DEPTH {
        if node == 0 {
            return Err(AbilityFailure::Unavailable(
                "tray ability definition is not loaded".into(),
            ));
        }
        if !seen.insert(node) {
            return Err("cyclic loaded ability tree".into());
        }
        let h = r.get(node, 0x70)?;
        let key = u32_at(&h, 0x50);
        if key == id {
            if u64_at(&h, 8) != add(base, 0x21843e8)? as u64 {
                return Err(AbilityFailure::Unavailable(
                    "loaded definition is not an ability".into(),
                ));
            }
            let record = pointer_at(&h, 0)?;
            let def = r.pointer(add(record, 8)?)?;
            let d = r.get(def, 0x2a8)?;
            if u32_at(&d, 0x2a4) != 0 {
                return Err(AbilityFailure::Unavailable(
                    "alternate ability names are unsupported".into(),
                ));
            }
            let count = u32_at(&d, 0x1d0) as usize;
            if count == 0 || count > 256 {
                return Err(AbilityFailure::Unavailable(
                    "invalid default ability name length".into(),
                ));
            }
            let mut name = r.get(pointer_at(&d, 0x1c8)?, count)?;
            if name.last() == Some(&0) {
                name.pop();
            }
            let name = String::from_utf8(name)
                .map_err(|_| AbilityFailure::Unavailable("invalid UTF-8 ability name".into()))?;
            if name != expected {
                return Err(AbilityFailure::Unavailable(format!(
                    "tray slot default name mismatch: expected {expected}"
                )));
            }
            let range = f32_at(&d, 0x1c) * 100.0;
            if !range.is_finite() || range <= 0.0 {
                return Err(AbilityFailure::Unavailable("invalid ability range".into()));
            }
            let cd = i16_at(&d, 0x14);
            return Ok(Definition {
                name,
                range,
                cooldown: u32::try_from(cd).ok(),
                power: u32::from(u16_at(&d, 4)) + u32::from(u16_at(&d, 6)),
                supercharge: u32::from(u16_at(&d, 8)) + u32::from(u16_at(&d, 0xa)),
            });
        }
        node = usize::try_from(u64_at(&h, if id < key { 0x60 } else { 0x68 }))
            .map_err(|_| "loaded node pointer overflow")?;
    }
    Err("loaded ability tree depth exceeded".into())
}
fn cooldown(base: Option<u32>, cache: &[u8], world_time: f32) -> Option<u32> {
    let base = base?;
    // The normal mode uses WorldTime and lastFinished only. FrozenNow is
    // normally -1 and must not invalidate it; frozen/tactic modes are unknown.
    if cache[0x21..=0x25].iter().any(|v| *v != 0)
        || cache[0x20] > 1
        || !world_time.is_finite()
        || world_time < 0.0
    {
        return None;
    }
    if cache[0x20] == 0 {
        return Some(0);
    }
    let finished = f32_at(cache, 0x18);
    if !finished.is_finite() || finished < 0.0 || finished > world_time {
        return None;
    }
    let duration = i64::from(base).checked_add(i64::from(i32_at(cache, 0x28)))?;
    if duration < 0 || duration > i64::from(u32::MAX) {
        return None;
    }
    // Preserve the native FLOAT32 elapsed arithmetic, then truncate once.
    let elapsed = ((world_time - finished) * 1000.0).trunc();
    if !elapsed.is_finite() || elapsed < 0.0 || f64::from(elapsed) > f64::from(u32::MAX) {
        return None;
    }
    Some(duration.saturating_sub(elapsed as i64).max(0) as u32)
}
/// Native component tree: signed key, index 0 sentinel, +4 left/+8 right.
fn cost_multiplier<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Reader<F>,
    entity: usize,
) -> Result<Option<f32>, String> {
    let h = r.get(add(entity, 0x90)?, 12)?;
    let mut index = i32_at(&h, 8);
    if index == 0 {
        return Ok(None);
    }
    let data = pointer_at(&h, 0)?;
    let mut seen = BTreeSet::new();
    let mut component = None;
    for _ in 0..MAX_DEPTH {
        if index == 0 {
            break;
        }
        if index < 0 || index as usize > MAX_INDEX || !seen.insert(index) {
            return Err("invalid native component tree index".into());
        }
        let n = r.get(add(data, index as usize * 28)?, 28)?;
        let key = i32_at(&n, 0x10);
        if key == 24 {
            if u64_at(&n, 0x14) != 0 {
                component = Some(pointer_at(&n, 0x14)?);
            }
            index = 0;
            break;
        }
        index = i32_at(&n, if 24 < key { 4 } else { 8 });
    }
    if index != 0 {
        return Err("native component tree depth exceeded".into());
    }
    let Some(component) = component else {
        return Ok(None);
    };
    let tree = r.pointer(add(component, 0x8c)?)?;
    let h = r.get(add(tree, 0x24)?, 12)?;
    let mut index = i32_at(&h, 8);
    if index == 0 {
        return Ok(Some(1.0));
    }
    let data = pointer_at(&h, 0)?;
    let mut seen = BTreeSet::new();
    for _ in 0..MAX_DEPTH {
        if index == 0 {
            return Ok(Some(1.0));
        }
        if index < 0 || index as usize > MAX_INDEX || !seen.insert(index) {
            return Err("invalid cost modifier tree index".into());
        }
        let n = r.get(add(data, index as usize * 32)?, 32)?;
        let key = u64_at(&n, 0x10);
        if key == 0x23 {
            let value = pointer_at(&n, 0x18)?;
            let modifier = f32_at(&r.get(add(value, 0x10)?, 4)?, 0) * 0.01;
            return Ok(if modifier.is_finite() && modifier >= 0.0 {
                Some(modifier)
            } else {
                None
            });
        }
        index = i32_at(&n, if 0x23 < key { 4 } else { 8 });
    }
    if index == 0 {
        Ok(Some(1.0))
    } else {
        Err("cost modifier tree depth exceeded".into())
    }
}
fn effective_cost(base: u32, multiplier: Option<f32>) -> Option<u32> {
    let value = ((base as f32) * multiplier?).trunc();
    if value.is_finite() && value >= 0.0 && f64::from(value) <= f64::from(u32::MAX) {
        Some(value as u32)
    } else {
        None
    }
}
/// Shared read-only gameplay ownership and input context, without ability state.
fn gameplay_context<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Reader<F>,
    base: usize,
    pawn: usize,
    controller: usize,
) -> Result<(Capture, usize, usize, usize), String> {
    let manager = r.pointer(add(base, 0x2165190)?)?;
    let client = r.pointer(add(pawn, 0x5c)?)?;
    if r.pointer(add(manager, 0x94)?)? != client {
        return Err("selected native client changed".into());
    }
    let entity = r.pointer(add(client, 8)?)?;
    if r.get(add(entity, 0x48)?, 8)? != r.get(add(pawn, 0x68)?, 8)? {
        return Err("native entity identity mismatch".into());
    }
    let combo = r.pointer(add(pawn, 0xb7c)?)?;
    if r.pointer(add(combo, 0x5c)?)? != pawn {
        return Err("combo owner mismatch".into());
    }
    let combo_state = r.get(add(combo, 0x64)?, 5)?;
    let chat = r.pointer(add(base, 0x2165400)?)?;
    let chat_state = u32_at(&r.get(add(chat, 0xc)?, 4)?, 0);
    if chat_state > 1 {
        return Err("unknown chat state".into());
    }
    let input = r.pointer(add(controller, 0x618)?)?;
    let ui_mode = r.get(add(input, 0x2b8)?, 1)?[0];
    Ok((
        Capture {
            abilities: Vec::new(),
            errors: Vec::new(),
            chat_open: chat_state == 1,
            ui_mode,
            input_window: u32_at(&combo_state, 0) & 1 != 0,
            combo_idle: combo_state[4] == 0x33,
        },
        manager,
        entity,
        combo,
    ))
}

/// Captures coherent gameplay guards for restricted activity and movement recovery.
/// This intentionally does not read ability managers, tray, cooldowns or resources.
pub(crate) fn capture_gameplay<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    base: usize,
    pawn: usize,
    controller: usize,
    read: F,
) -> Result<Capture, String> {
    valid_address(base, 1)?;
    valid_address(pawn, 1)?;
    valid_address(controller, 1)?;
    let mut r = Reader {
        read,
        watched: vec![],
        calls: 0,
        bytes: 0,
    };
    let (context, _, _, _) = gameplay_context(&mut r, base, pawn, controller)?;
    r.stable()?;
    Ok(context)
}

/// Captures only raw facts. All source bytes are reread before anything returns.
pub fn capture<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    base: usize,
    pawn: usize,
    controller: usize,
    read: F,
) -> Result<Capture, String> {
    valid_address(base, 1)?;
    valid_address(pawn, 1)?;
    valid_address(controller, 1)?;
    let mut r = Reader {
        read,
        watched: vec![],
        calls: 0,
        bytes: 0,
    };
    let (mut context, manager, entity, combo) = gameplay_context(&mut r, base, pawn, controller)?;
    let ability_manager = r.pointer(add(pawn, 0x724)?)?;
    if r.pointer(add(ability_manager, 0x144)?)? != pawn {
        return Err("ability manager owner mismatch".into());
    }
    let root = usize::try_from(u64_at(&r.get(add(manager, 0x2240)?, 8)?, 0))
        .map_err(|_| "loaded tree root overflow")?;
    let world = r.pointer(add(pawn, 0x164)?)?;
    let clock_address = add(world, 0x4e8)?;
    let world_time = r.clock(clock_address)?;
    let multiplier = cost_multiplier(&mut r, entity)?;
    let power = f32_at(&r.get(add(pawn, 0x600)?, 4)?, 0);
    let supercharge = f32_at(&r.get(add(pawn, 0x608)?, 4)?, 0);
    let mut abilities = Vec::with_capacity(2);
    let mut errors = Vec::with_capacity(2);
    for (slot, key, expected) in [(2, 6, "Birds' Blitz"), (3, 7, "Gravity Well")] {
        let Some(tray) = map_lookup(&mut r, add(combo, 0xb4)?, key, 16, 8)? else {
            errors.push((slot, "required tray slot unavailable".into()));
            continue;
        };
        let id = u32_at(&tray, 4);
        if id == 0 {
            errors.push((slot, "empty tray ability identity".into()));
            continue;
        }
        let def = match definition(&mut r, base, root, id, expected) {
            Ok(def) => def,
            Err(AbilityFailure::Fatal(e)) => return Err(e),
            Err(AbilityFailure::Unavailable(e)) => {
                errors.push((slot, e));
                continue;
            }
        };
        let Some(cache) = map_lookup(&mut r, add(ability_manager, 0xb4)?, id, 20, 0xc)? else {
            errors.push((slot, "ability cooldown cache unavailable".into()));
            continue;
        };
        if u64_at(&cache, 4) == 0 {
            errors.push((slot, "ability cooldown cache absent".into()));
            continue;
        }
        let cache_pointer = pointer_at(&cache, 4)?;
        let cooldown_ms = cooldown(def.cooldown, &r.get(cache_pointer, 0x2c)?, world_time);
        let power_cost = effective_cost(def.power, multiplier);
        let power_enough = power_cost
            .filter(|_| {
                power.is_finite() && power >= 0.0 && supercharge.is_finite() && supercharge >= 0.0
            })
            .map(|cost| {
                f64::from(power) >= f64::from(cost)
                    && f64::from(supercharge) >= f64::from(def.supercharge)
            });
        abilities.push(Ability {
            slot,
            id,
            name: def.name,
            cooldown_ms,
            range_units: def.range,
            power_cost,
            supercharge_cost: def.supercharge,
            power_enough,
        });
    }
    if abilities.len() == 2 && abilities[0].id == abilities[1].id {
        return Err("tray abilities share an ambiguous identity".into());
    }
    r.stable()?;
    let end_time = r.clock(clock_address)?;
    if end_time < world_time || end_time - world_time > 0.25 {
        return Err("world clock moved backwards or capture exceeded clock budget".into());
    }
    context.abilities = abilities;
    context.errors = errors;
    Ok(context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[derive(Clone)]
    struct Memory(BTreeMap<usize, Vec<u8>>);
    impl Memory {
        fn region(&mut self, a: usize, n: usize) {
            self.0.insert(a, vec![0; n]);
        }
        fn put(&mut self, a: usize, b: &[u8]) {
            let (base, data) = self.0.range_mut(..=a).next_back().unwrap();
            let o = a - *base;
            data[o..o + b.len()].copy_from_slice(b);
        }
        fn p(&mut self, a: usize, v: usize) {
            self.put(a, &(v as u64).to_le_bytes());
        }
        fn u(&mut self, a: usize, v: u32) {
            self.put(a, &v.to_le_bytes());
        }
        fn i(&mut self, a: usize, v: i32) {
            self.put(a, &v.to_le_bytes());
        }
        fn f(&mut self, a: usize, v: f32) {
            self.put(a, &v.to_le_bytes());
        }
        fn read(&self, a: usize, n: usize) -> Result<Vec<u8>, String> {
            let (base, data) = self.0.range(..=a).next_back().ok_or("unmapped fixture")?;
            let o = a - *base;
            data.get(o..o.checked_add(n).ok_or("fixture overflow")?)
                .map(|b| b.to_vec())
                .ok_or_else(|| "fixture read out of bounds".into())
        }
    }
    const BASE: usize = 0x100000;
    const PAWN: usize = 0x200000;
    const CONTROLLER: usize = 0x300000;
    fn map(m: &mut Memory, h: usize, data: usize) {
        m.p(h, data);
        m.i(h + 8, 2);
        m.i(h + 12, 2);
        m.i(h + 0x38, 0);
        m.u(h + 0x44, 1);
    }
    fn fixture() -> Memory {
        let mut m = Memory(BTreeMap::new());
        for (a, n) in [
            (BASE + 0x2165190, 8),
            (BASE + 0x2165400, 8),
            (PAWN, 0xc00),
            (CONTROLLER, 0x700),
            (0x400000, 0x2300),
            (0x500000, 0x100),
            (0x600000, 0x100),
            (0x700000, 0x100),
            (0x710000, 32),
            (0x800000, 0x200),
            (0x810000, 40),
            (0x820000, 0x2c),
            (0x830000, 0x2c),
            (0x900000, 0x500),
            (0xa00000, 0x70),
            (0xa10000, 16),
            (0xa20000, 0x70),
            (0xa30000, 16),
            (0xb00000, 0x2a8),
            (0xb10000, 0x2a8),
            (0xb20000, 64),
            (0xb30000, 64),
            (0xc00000, 84),
            (0xc10000, 0x98),
            (0xc20000, 0x30),
            (0xc30000, 128),
            (0xc40000, 0x20),
            (0xd00000, 0x20),
            (0xe00000, 0x300),
        ] {
            m.region(a, n);
        }
        m.p(BASE + 0x2165190, 0x400000);
        m.p(BASE + 0x2165400, 0xd00000);
        m.p(PAWN + 0x5c, 0x500000);
        m.p(0x400000 + 0x94, 0x500000);
        m.p(0x500000 + 8, 0x600000);
        m.u(0x600000 + 0x48, 42);
        m.u(PAWN + 0x68, 42);
        m.p(PAWN + 0xb7c, 0x700000);
        m.p(0x700000 + 0x5c, PAWN);
        m.u(0x700000 + 0x64, 1);
        m.put(0x700000 + 0x68, &[0x33]);
        m.p(PAWN + 0x724, 0x800000);
        m.p(0x800000 + 0x144, PAWN);
        map(&mut m, 0x700000 + 0xb4, 0x710000);
        m.u(0x710000, 6);
        m.u(0x710004, 17);
        m.i(0x710008, 1);
        m.u(0x710010, 7);
        m.u(0x710014, 32);
        m.i(0x710018, -1);
        map(&mut m, 0x800000 + 0xb4, 0x810000);
        m.u(0x810000, 17);
        m.p(0x810004, 0x820000);
        m.i(0x81000c, 1);
        m.u(0x810014, 32);
        m.p(0x810018, 0x830000);
        m.i(0x810020, -1);
        m.p(PAWN + 0x164, 0x900000);
        m.f(0x900000 + 0x4e8, 100.0);
        for p in [0x820000, 0x830000] {
            m.f(p + 0x14, 99.0);
            m.f(p + 0x18, 99.5);
            m.f(p + 0x1c, -1.0);
            m.put(p + 0x20, &[1]);
            m.i(p + 0x28, 2000);
        }
        m.p(0x400000 + 0x2240, 0xa00000);
        for (node, record, def, id, name_ptr, name) in [
            (0xa00000, 0xa10000, 0xb00000, 17, 0xb20000, "Birds' Blitz"),
            (0xa20000, 0xa30000, 0xb10000, 32, 0xb30000, "Gravity Well"),
        ] {
            m.p(node, record);
            m.p(node + 8, BASE + 0x21843e8);
            m.u(node + 0x50, id);
            m.p(record + 8, def);
            m.f(def + 0x1c, 25.0);
            m.put(def + 4, &100u16.to_le_bytes());
            m.put(def + 6, &25u16.to_le_bytes());
            m.put(def + 8, &10u16.to_le_bytes());
            m.put(def + 0xa, &5u16.to_le_bytes());
            m.p(def + 0x1c8, name_ptr);
            m.u(def + 0x1d0, name.len() as u32);
            m.put(name_ptr, name.as_bytes());
        }
        m.p(0xa00000 + 0x68, 0xa20000);
        m.p(0x600000 + 0x90, 0xc00000);
        m.i(0x600000 + 0x98, 1);
        m.i(0xc00000 + 28 + 0x10, 24);
        m.p(0xc00000 + 28 + 0x14, 0xc10000);
        m.p(0xc10000 + 0x8c, 0xc20000);
        m.p(0xc20000 + 0x24, 0xc30000);
        m.i(0xc20000 + 0x2c, 1);
        m.p(0xc30000 + 32 + 0x10, 0x30);
        m.i(0xc30000 + 32 + 4, 2);
        m.p(0xc30000 + 64 + 0x10, 0x10);
        m.i(0xc30000 + 64 + 8, 3);
        m.p(0xc30000 + 96 + 0x10, 0x23);
        m.p(0xc30000 + 96 + 0x18, 0xc40000);
        m.f(0xc40000 + 0x10, 80.0);
        m.f(PAWN + 0x600, 100.0);
        m.f(PAWN + 0x608, 15.0);
        m.p(CONTROLLER + 0x618, 0xe00000);
        m
    }
    fn run(m: &Memory) -> Result<Capture, String> {
        capture(BASE, PAWN, CONTROLLER, |a, n| m.read(a, n))
    }
    #[test]
    fn gameplay_capture_uses_only_context_and_requires_stability() {
        let m = fixture();
        let allowed = [
            (BASE + 0x2165190, 8),
            (PAWN + 0x5c, 8),
            (0x400000 + 0x94, 8),
            (0x500000 + 8, 8),
            (0x600000 + 0x48, 8),
            (PAWN + 0x68, 8),
            (PAWN + 0xb7c, 8),
            (0x700000 + 0x5c, 8),
            (0x700000 + 0x64, 5),
            (BASE + 0x2165400, 8),
            (0xd00000 + 0xc, 4),
            (CONTROLLER + 0x618, 8),
            (0xe00000 + 0x2b8, 1),
        ];
        let capture = capture_gameplay(BASE, PAWN, CONTROLLER, |a, n| {
            assert!(allowed.contains(&(a, n)), "unexpected read {a:x}/{n}");
            m.read(a, n)
        })
        .unwrap();
        assert!(capture.abilities.is_empty());
        assert!(capture.errors.is_empty());
        assert!(capture.input_window && capture.combo_idle);
        assert!(!capture.chat_open);
        assert_eq!(capture.ui_mode, 0);

        let mut chat_reads = 0;
        let result = capture_gameplay(BASE, PAWN, CONTROLLER, |a, n| {
            let mut bytes = m.read(a, n)?;
            if a == 0xd00000 + 0xc {
                chat_reads += 1;
                if chat_reads > 1 {
                    bytes[0] = 1;
                }
            }
            Ok(bytes)
        });
        assert_eq!(result.unwrap_err(), "ability source changed during capture");
    }

    #[test]
    fn captures_dynamic_ids_names_costs_native_tree_direction_and_context() {
        let m = fixture();
        let c = run(&m).unwrap();
        assert_eq!(c.abilities.len(), 2);
        assert_eq!(c.abilities[0].id, 17);
        assert_eq!(c.abilities[1].id, 32);
        assert_eq!(c.abilities[0].name, "Birds' Blitz");
        assert_eq!(c.abilities[1].name, "Gravity Well");
        for a in c.abilities {
            assert_eq!(a.range_units, 2500.0);
            assert_eq!(a.cooldown_ms, Some(1500));
            assert_eq!(a.power_cost, Some(99));
            assert_eq!(a.supercharge_cost, 15);
            assert_eq!(a.power_enough, Some(true));
        }
        assert!(!c.chat_open);
        assert_eq!(c.ui_mode, 0);
        assert!(c.input_window);
        assert!(c.combo_idle);
    }
    #[test]
    fn missing_component_means_unknown_resources_and_absent_modifier_uses_base() {
        let mut m = fixture();
        m.i(0x600000 + 0x98, 0);
        assert!(
            run(&m)
                .unwrap()
                .abilities
                .iter()
                .all(|a| a.power_cost.is_none() && a.power_enough.is_none())
        );
        let mut m = fixture();
        m.i(0xc20000 + 0x2c, 0);
        let c = run(&m).unwrap();
        assert_eq!(c.abilities[0].power_cost, Some(125));
        assert_eq!(c.abilities[0].power_enough, Some(false));
    }
    #[test]
    fn cooldown_special_states_future_and_nonfinite_are_unknown() {
        for (offset, bytes) in [
            (0x21, vec![1]),
            (0x18, 101.0f32.to_le_bytes().to_vec()),
            (0x18, f32::NAN.to_le_bytes().to_vec()),
            (0x28, (-1i32).to_le_bytes().to_vec()),
        ] {
            let mut m = fixture();
            m.put(0x820000 + offset, &bytes);
            assert_eq!(run(&m).unwrap().abilities[0].cooldown_ms, None);
        }
        let mut m = fixture();
        m.put(0x820000 + 0x20, &[0]);
        assert_eq!(run(&m).unwrap().abilities[0].cooldown_ms, Some(0));
        let mut m = fixture();
        m.f(0x900000 + 0x4e8, f32::INFINITY);
        assert!(run(&m).is_err());
    }
    #[test]
    fn positive_definition_cooldown_is_added_before_elapsed_and_clamped() {
        let mut m = fixture();
        m.put(0xb00000 + 0x14, &1000i16.to_le_bytes());
        assert_eq!(run(&m).unwrap().abilities[0].cooldown_ms, Some(2500));
        m.f(0x900000 + 0x4e8, 110.0);
        assert_eq!(run(&m).unwrap().abilities[0].cooldown_ms, Some(0));
    }
    #[test]
    fn resource_float32_truncation_and_nonfinite_are_explicit() {
        assert_eq!(effective_cost(125, Some(0.7999)), Some(99));
        assert_eq!(effective_cost(1, Some(f32::INFINITY)), None);
        assert_eq!(effective_cost(u32::MAX, Some(1.0)), None);
        let mut m = fixture();
        m.f(PAWN + 0x608, f32::NAN);
        assert_eq!(run(&m).unwrap().abilities[0].power_enough, None);
        let mut m = fixture();
        m.f(0xc40000 + 0x10, -1.0);
        assert_eq!(run(&m).unwrap().abilities[0].power_cost, None);
    }
    #[test]
    fn identity_name_map_bounds_and_cycles_fail_closed() {
        for (a, b) in [
            (0x400000 + 0x94, 0usize.to_le_bytes().to_vec()),
            (0x700000 + 0xb4 + 8, 4097i32.to_le_bytes().to_vec()),
            (0x710018, 0i32.to_le_bytes().to_vec()),
            (0xc30000 + 64 + 8, 2i32.to_le_bytes().to_vec()),
        ] {
            let mut m = fixture();
            m.put(a, &b);
            assert!(run(&m).is_err(), "accepted corrupt {a:x}");
        }
        let mut m = fixture();
        m.put(0xb20000, b"X");
        let c = run(&m).unwrap();
        assert_eq!(c.abilities.len(), 1);
        assert_eq!(c.errors.len(), 1);
    }
    #[test]
    fn mutation_and_short_reads_never_return_mixed_facts() {
        let m = fixture();
        let mut reads = 0;
        let e = capture(BASE, PAWN, CONTROLLER, |a, n| {
            reads += 1;
            let mut b = m.read(a, n)?;
            if a == BASE + 0x2165190 && reads > 1 {
                b[0] ^= 1;
            }
            Ok(b)
        })
        .unwrap_err();
        assert!(e.contains("changed"));
        assert!(
            capture(BASE, PAWN, CONTROLLER, |_, n| Ok(vec![
                0;
                n.saturating_sub(1)
            ]))
            .is_err()
        );
    }
    #[test]
    fn budgets_include_all_final_rereads() {
        let m = fixture();
        let mut calls = 0;
        let mut bytes = 0;
        capture(BASE, PAWN, CONTROLLER, |a, n| {
            calls += 1;
            bytes += n;
            assert!(n <= 4096);
            m.read(a, n)
        })
        .unwrap();
        assert!(calls <= MAX_CALLS);
        assert!(bytes <= MAX_BYTES);
        let mut r = Reader {
            read: |_, n| Ok(vec![0; n]),
            watched: vec![],
            calls: 0,
            bytes: 0,
        };
        for _ in 0..MAX_CALLS / 2 {
            r.get(0x10000, 1).unwrap();
        }
        assert!(r.get(0x10000, 1).is_err());
        r.stable().unwrap();
    }
    #[test]
    fn volatile_world_clock_advances_within_bracket_but_rejects_backwards_or_jump() {
        let m = fixture();
        for (end, success) in [
            (100.1, true),
            (99.9, false),
            (100.3, false),
            (f32::INFINITY, false),
        ] {
            let mut reads = 0;
            let c = capture(BASE, PAWN, CONTROLLER, |a, n| {
                if a == 0x900000 + 0x4e8 {
                    reads += 1;
                    if reads == 2 {
                        return Ok(end.to_le_bytes().to_vec());
                    }
                }
                m.read(a, n)
            });
            assert_eq!(c.is_ok(), success);
            if let Ok(c) = c {
                assert_eq!(c.abilities[0].cooldown_ms, Some(1500));
            }
        }
    }
    #[test]
    fn cache_mutation_fails_capture_and_missing_one_retains_the_other() {
        let m = fixture();
        let mut reads = 0;
        assert!(
            capture(BASE, PAWN, CONTROLLER, |a, n| {
                let mut b = m.read(a, n)?;
                if a == 0x820000 {
                    reads += 1;
                    if reads == 2 {
                        b[0x20] = 0;
                    }
                }
                Ok(b)
            })
            .is_err()
        );
        let mut m = fixture();
        m.p(0x810004, 0);
        let c = run(&m).unwrap();
        assert_eq!(c.abilities.len(), 1);
        assert_eq!(c.abilities[0].slot, 3);
        assert_eq!(c.errors.len(), 1);
        assert_eq!(c.errors[0].0, 2);
        let mut m = fixture();
        m.p(0xa00000 + 0x68, 0);
        let c = run(&m).unwrap();
        assert_eq!(c.abilities.len(), 1);
        assert_eq!(c.abilities[0].slot, 2);
        assert_eq!(c.errors[0].0, 3);
        let mut m = fixture();
        m.put(0x820000 + 0x23, &[1]);
        assert_eq!(run(&m).unwrap().abilities[0].cooldown_ms, None);
    }
    #[test]
    fn chat_is_independent_of_zero_ui_mode() {
        let mut m = fixture();
        m.u(0xd00000 + 0xc, 1);
        let c = run(&m).unwrap();
        assert!(c.chat_open);
        assert_eq!(c.ui_mode, 0);
        m.u(0xd00000 + 0xc, 2);
        assert!(run(&m).is_err());
    }
}

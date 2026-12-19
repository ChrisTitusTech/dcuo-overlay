//! Exact-build, read-only resolution of the original MouseX activity route.
use super::*;

const AXIS: usize = 0x5daf80;
const INTERACTION_VTABLE: usize = 0x1cde3d8;
const ELAPSED: usize = 0x21624d4;
const THRESHOLD: usize = 0x2163f34;
const AWAY: usize = 0x2163f4c;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    pub elapsed: f32,
    pub threshold: f32,
    pub away: bool,
}
fn observation<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    base: usize,
    guard: &mut Guard<F>,
) -> Result<Observation, String> {
    // These values advance during ordinary ticks and must not enter identity watches.
    let elapsed = f32::from_bits(word(&guard.get(add(base, ELAPSED)?, 4)?, 0));
    let threshold = f32::from_bits(word(&guard.get(add(base, THRESHOLD)?, 4)?, 0));
    let away = word(&guard.get(add(base, AWAY)?, 4)?, 0);
    if !elapsed.is_finite()
        || elapsed < 0.0
        || !threshold.is_finite()
        || !(90.0..=3600.0).contains(&threshold)
        || away > 1
    {
        return Err("Native activity observation unavailable".into());
    }
    Ok(Observation {
        elapsed,
        threshold,
        away: away != 0,
    })
}
pub fn observe(
    base: usize,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Observation, String> {
    observation(base, &mut Guard::new(read))
}
/// Must run in the same callback immediately after the original method returns.
pub fn verify_recorded(
    base: usize,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Observation, String> {
    let value = observe(base, read)?;
    if value.elapsed > 0.001 {
        return Err("Native activity idle counter did not reset".into());
    }
    Ok(value)
}

pub struct Plan {
    base: usize,
    prepared: Instant,
    started: Instant,
    reads: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
    interaction: usize,
    key: u64,
    _thread_local: PhantomData<Rc<()>>,
}
pub struct Addresses {
    interaction: usize,
    axis: usize,
    key: u64,
    _thread_local: PhantomData<Rc<()>>,
}
impl Addresses {
    pub fn interaction(&self) -> usize {
        self.interaction
    }
    pub fn axis(&self) -> usize {
        self.axis
    }
    pub fn controller_id(&self) -> i32 {
        0
    }
    pub fn key(&self) -> u64 {
        self.key
    }
}
impl Plan {
    pub fn reread_validate(
        &mut self,
        read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let mut guard = Guard::new(read);
        guard.started = self.started;
        guard.calls = self.reads;
        guard.bytes = self.bytes;
        let result = self.watched.iter().try_for_each(|(address, expected)| {
            if guard.get(*address, expected.len())? != *expected {
                return Err("Native activity identity or gameplay context changed".into());
            }
            Ok(())
        });
        self.reads = guard.calls;
        self.bytes = guard.bytes;
        result
    }
    pub fn addresses(&self, boundary: &Boundary) -> Result<Addresses, String> {
        if self.base != boundary.base
            || !boundary.safe()
            || boundary.observed < self.prepared
            || self.started.elapsed() > LIMIT
        {
            return Err("Native activity plan has no current safe boundary".into());
        }
        Ok(Addresses {
            interaction: self.interaction,
            axis: add(self.base, AXIS)?,
            key: self.key,
            _thread_local: PhantomData,
        })
    }
}
fn array(bytes: &[u8], maximum: u32) -> Result<(usize, usize), String> {
    let count = word(bytes, 8);
    let capacity = word(bytes, 12);
    if count == 0 || count > maximum || capacity < count || capacity > maximum {
        return Err("Native activity array bounds unavailable".into());
    }
    Ok((pointer(wide(bytes, 0))?, count as usize))
}
fn binding<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Resolver<F>,
    input: usize,
) -> Result<u64, String> {
    let bytes = r.guard.watch(add(input, 0x9c)?, 16)?;
    let (data, count) = array(&bytes, 512)?;
    let mut found = None;
    for index in 0..count {
        let row = r.guard.watch(add(data, index * 28)?, 28)?;
        let name = r.name(word(&row, 0))?;
        if name != "MouseX" {
            continue;
        }
        // Reflected KeyBind defines only bits 0..=5 (0x3f); upper bits can carry uninitialized heap data.
        if found.is_some()
            || word(&row, 0) != 16048
            || word(&row, 4) != 0
            || word(&row, 24) & 0x3f != 0
        {
            return Err("Native activity MouseX binding ambiguous or unsupported".into());
        }
        let expected: Vec<u8> = "Count bXAxis | Axis aMouseX"
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let length = expected.len() / 2;
        if word(&row, 16) as usize != length || word(&row, 20) as usize != length {
            return Err("Native activity MouseX command bounds changed".into());
        }
        if r.guard.watch(pointer(wide(&row, 8))?, expected.len())? != expected {
            return Err("Native activity MouseX command changed".into());
        }
        found = Some(wide(&row, 0));
    }
    found.ok_or_else(|| "Native activity MouseX binding missing".into())
}

/// Caller supplies executable hash, current session, cancellation and execution-thread proof.
/// No plan pins object lifetime or authorizes retaining addresses across callbacks.
pub fn prepare(
    base: usize,
    context: &GameContext,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Plan, String> {
    if [context.session, context.world, context.pawn, context.owner].contains(&0) {
        return Err("Incomplete native activity context".into());
    }
    let mut r = Resolver::new(base, read)?;
    let engine = r.guard.ptr(add(base, 0x2161f00)?)?;
    r.class(engine, "GameEngine")?;
    let players = r.guard.watch(add(engine, 0x6b4)?, 16)?;
    let (players, count) = array(&players, 64)?;
    if count != 1 {
        return Err("Native activity local player ambiguity".into());
    }
    let local = r.guard.ptr(players)?;
    r.class(local, "DCLocalPlayer")?;
    if word(&r.guard.watch(add(local, 0x88)?, 4)?, 0) != 0 {
        return Err("Native activity controller ID changed".into());
    }
    let controller = r.guard.ptr(add(local, 0x64)?)?;
    r.class(controller, "DCPlayerController")?;
    let pawn = r.guard.ptr(add(controller, 0x290)?)?;
    r.class(pawn, "DCCharacterPlayer")?;
    if pawn as u64 != context.pawn
        || wide(&r.guard.watch(add(pawn, 0x68)?, 8)?, 0) != context.owner
        || r.guard.ptr(add(pawn, 0x164)?)? as u64 != context.world
        || r.guard.ptr(add(pawn, 0x2a0)?)? != controller
    {
        return Err("Native activity controlled owner/world changed".into());
    }
    r.object(pointer(context.world)?)?;
    let client = r.guard.ptr(add(pawn, 0x5c)?)?;
    let manager = r.guard.ptr(add(base, 0x2165190)?)?;
    if r.guard.ptr(add(manager, 0x94)?)? != client
        || word(&r.guard.watch(add(manager, 0x34)?, 4)?, 0) != 33
    {
        return Err("Native activity gameplay manager changed".into());
    }
    let viewport = r.guard.ptr(add(engine, 0x6c4)?)?;
    if r.guard.ptr(add(local, 0x8c)?)? != viewport {
        return Err("Native activity viewport owner changed".into());
    }
    r.class(viewport, "GFxGameViewportClient")?;
    let interactions = r.guard.watch(add(viewport, 0x7c)?, 16)?;
    let (data, count) = array(&interactions, 64)?;
    let mut interaction = None;
    for index in 0..count {
        let address = r.guard.ptr(add(data, index * 8)?)?;
        let object = r.object(address)?;
        if r.object(object.class)?.name == "PlayerManagerInteraction" {
            r.class(address, "PlayerManagerInteraction")?;
            if interaction.replace(address).is_some() {
                return Err("Ambiguous native activity interaction".into());
            }
        }
    }
    let interaction = interaction.ok_or("Native activity interaction missing")?;
    let vtable = r.guard.ptr(interaction)?;
    if vtable != add(base, INTERACTION_VTABLE)?
        || r.guard.ptr(add(vtable, 0x238)?)? != add(base, AXIS)?
    {
        return Err("Native activity interaction dispatcher changed".into());
    }
    let input = r.guard.ptr(add(controller, 0x618)?)?;
    if r.class(input, "DCPlayerInput")?.outer != controller {
        return Err("Native activity input owner changed".into());
    }
    let interactions = r.guard.watch(add(controller, 0x654)?, 16)?;
    let (interactions, count) = array(&interactions, 64)?;
    if count != 1 || r.guard.ptr(interactions)? != input {
        return Err("Native activity controller interaction route changed".into());
    }
    if wide(&r.guard.watch(add(input, 0x74)?, 8)?, 0) != 0 {
        return Err("Native activity axis delegate is bound".into());
    }
    let input_vtable = r.guard.ptr(input)?;
    let controller_vtable = r.guard.ptr(controller)?;
    if input_vtable != add(base, 0x1d95b28)?
        || r.guard.ptr(add(input_vtable, 0x238)?)? != add(base, 0x758850)?
        || r.guard.ptr(add(input_vtable, 0x250)?)? != add(base, 0x756350)?
        || r.guard.ptr(add(input_vtable, 0x268)?)? != add(base, 0x756d50)?
        || r.guard.ptr(add(input_vtable, 0x278)?)? != add(base, 0x758980)?
        || r.guard.ptr(add(controller_vtable, 0x8b8)?)? != add(base, 0xb0c990)?
    {
        return Err("Native activity axis route changed".into());
    }
    let key = binding(&mut r, input)?;
    let health = r.guard.watch(add(pawn, 0x5f4)?, 8)?;
    if [
        f32::from_bits(word(&health, 0)),
        f32::from_bits(word(&health, 4)),
    ]
    .iter()
    .any(|v| !v.is_finite() || *v <= 0.0)
        || f32::from_bits(word(&health, 4)) > f32::from_bits(word(&health, 0))
    {
        return Err("Native activity player health unavailable".into());
    }
    let cinematic = word(&r.guard.watch(add(controller, 0x4c0)?, 4)?, 0);
    let locks = word(&r.guard.watch(add(pawn, 0x564)?, 4)?, 0);
    if cinematic & (0x20000 | 0x04000000) != 0
        || word(&r.guard.watch(add(pawn, 0x720)?, 4)?, 0) != 0
        || locks & (0x4000 | 0x10000 | 0x20000 | 0x80000 | 0x800000 | 0x2000000 | 0x4000000) != 0
    {
        return Err("Native activity gameplay locked".into());
    }
    let chat = r.guard.ptr(add(base, 0x2165400)?)?;
    if word(&r.guard.watch(add(chat, 0xc)?, 4)?, 0) != 0
        || r.guard.watch(add(input, 0x2b8)?, 1)?[0] != 0
    {
        return Err("Native activity chat or menu active".into());
    }
    observation(base, &mut r.guard)?;
    // Threshold is configuration, unlike elapsed time and the transition latch.
    r.guard.watch(add(base, THRESHOLD)?, 4)?;
    r.guard.stable()?;
    Ok(Plan {
        base,
        prepared: Instant::now(),
        started: r.guard.started,
        reads: r.guard.calls,
        bytes: r.guard.bytes,
        watched: r.guard.watched,
        interaction,
        key,
        _thread_local: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    const BASE: usize = 0x140000000;
    #[derive(Default)]
    struct Fixture {
        bytes: BTreeMap<usize, u8>,
        names: HashMap<String, u32>,
        count: u32,
        input: usize,
        controller: usize,
        interaction: usize,
    }
    impl Fixture {
        fn put(&mut self, a: usize, b: &[u8]) {
            for (i, v) in b.iter().enumerate() {
                self.bytes.insert(a + i, *v);
            }
        }
        fn zero(&mut self, a: usize, n: usize) {
            self.put(a, &vec![0; n]);
        }
        fn u32(&mut self, a: usize, v: u32) {
            self.put(a, &v.to_le_bytes());
        }
        fn u64(&mut self, a: usize, v: usize) {
            self.put(a, &(v as u64).to_le_bytes());
        }
        fn read(&self, a: usize, n: usize) -> Result<Vec<u8>, String> {
            (a..a + n)
                .map(|a| {
                    self.bytes
                        .get(&a)
                        .copied()
                        .ok_or("Unmapped synthetic memory".into())
                })
                .collect()
        }
        fn name(&mut self, name: &str) -> u32 {
            if let Some(i) = self.names.get(name) {
                return *i;
            }
            let i = if name == "MouseX" {
                16048
            } else {
                self.names.len() as u32
            };
            let a = 0x42000000 + i as usize * 512;
            self.u64(0x40000000 + i as usize * 8, a);
            self.zero(a + 0x14, 256);
            self.put(a + 0x14, name.as_bytes());
            self.names.insert(name.into(), i);
            i
        }
        fn object(&mut self, name: &str, class: usize, outer: usize) -> usize {
            let a = 0x10000000 + self.count as usize * 0x1000;
            self.zero(a, 0x1000);
            self.u32(a + 8, self.count);
            self.u64(0x41000000 + self.count as usize * 8, a);
            self.u64(a + 0x4c, class);
            self.u64(a + 0x3c, outer);
            let n = self.name(name);
            self.u32(a + 0x44, n);
            self.count += 1;
            a
        }
        fn instance(&mut self, name: &str) -> usize {
            let c = self.object(name, 0x10000000, 0);
            self.object("Instance", c, 0)
        }
        fn new() -> (Self, GameContext) {
            let mut f = Self::default();
            for name in ["None", "ByteProperty", "IntProperty"] {
                f.name(name);
            }
            f.object("Class", 0x10000000, 0);
            let engine = f.instance("GameEngine");
            let local = f.instance("DCLocalPlayer");
            let controller = f.instance("DCPlayerController");
            let pawn = f.instance("DCCharacterPlayer");
            let world = f.instance("WorldInfo");
            let viewport = f.instance("GFxGameViewportClient");
            let interaction = f.instance("PlayerManagerInteraction");
            let input = f.instance("DCPlayerInput");
            f.u64(input + 0x3c, controller);
            f.u64(BASE + 0x2161f00, engine);
            f.u64(engine + 0x6b4, 0x43000000);
            f.u32(engine + 0x6bc, 1);
            f.u32(engine + 0x6c0, 1);
            f.u64(0x43000000, local);
            f.u64(local + 0x64, controller);
            f.u64(local + 0x8c, viewport);
            f.u64(engine + 0x6c4, viewport);
            f.u64(controller + 0x290, pawn);
            f.u64(pawn + 0x2a0, controller);
            f.u64(pawn + 0x164, world);
            f.u64(pawn + 0x68, 42);
            f.u64(pawn + 0x5c, 0x44000000);
            f.u64(BASE + 0x2165190, 0x45000000);
            f.u64(0x45000094, 0x44000000);
            f.u32(0x45000034, 33);
            f.u64(viewport + 0x7c, 0x46000000);
            f.u32(viewport + 0x84, 1);
            f.u32(viewport + 0x88, 1);
            f.u64(0x46000000, interaction);
            f.u64(interaction, BASE + INTERACTION_VTABLE);
            f.u64(BASE + INTERACTION_VTABLE + 0x238, BASE + AXIS);
            f.u64(controller + 0x618, input);
            f.u64(controller + 0x654, 0x4a000000);
            f.u32(controller + 0x65c, 1);
            f.u32(controller + 0x660, 17);
            f.u64(0x4a000000, input);
            f.u64(BASE + 0x1d95b28 + 0x250, BASE + 0x756350);
            f.u64(BASE + 0x1d95b28 + 0x268, BASE + 0x756d50);
            f.u64(BASE + 0x1d95b28 + 0x278, BASE + 0x758980);
            f.u64(input, BASE + 0x1d95b28);
            f.u64(BASE + 0x1d95b28 + 0x238, BASE + 0x758850);
            f.u64(controller, BASE + 0x1dd0000);
            f.u64(BASE + 0x1dd0000 + 0x8b8, BASE + 0xb0c990);
            f.u64(input + 0x9c, 0x47000000);
            f.u32(input + 0xa4, 1);
            f.u32(input + 0xa8, 1);
            f.zero(0x47000000, 28);
            let key = f.name("MouseX");
            f.u32(0x47000000, key);
            f.u64(0x47000008, 0x48000000);
            let command: Vec<u8> = "Count bXAxis | Axis aMouseX"
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect();
            f.u32(0x47000010, (command.len() / 2) as u32);
            f.u32(0x47000014, (command.len() / 2) as u32);
            f.put(0x48000000, &command);
            f.u32(pawn + 0x5f4, 100f32.to_bits());
            f.u32(pawn + 0x5f8, 100f32.to_bits());
            f.u64(BASE + 0x2165400, 0x49000000);
            f.u32(0x4900000c, 0);
            f.u32(BASE + ELAPSED, 5f32.to_bits());
            f.u32(BASE + THRESHOLD, 300f32.to_bits());
            f.u32(BASE + AWAY, 0);
            f.u64(BASE + 0x2177c50, 0x40000000);
            f.u32(BASE + 0x2177c58, 16049);
            f.u32(BASE + 0x2177c5c, 16049);
            f.u64(BASE + 0x2177cd8, 0x41000000);
            f.u32(BASE + 0x2177ce0, f.count);
            f.u32(BASE + 0x2177ce4, f.count);
            f.u32(BASE + MAIN_THREAD, 7);
            f.u32(BASE + VM_DEPTH, 0);
            f.input = input;
            f.controller = controller;
            f.interaction = interaction;
            (
                f,
                GameContext {
                    session: 1,
                    generation: 1,
                    world: world as u64,
                    pawn: pawn as u64,
                    owner: 42,
                    target: 0,
                    target_id: 0,
                    target_index: 0,
                },
            )
        }
    }
    #[test]
    fn resolves_original_axis_and_requires_fresh_boundary_and_identity() {
        let (mut f, c) = Fixture::new();
        let old = inspect_boundary(BASE, 7, &[BASE + 0x23b36f, BASE + 0xa2035f], |a, s| {
            f.read(a, s)
        })
        .unwrap();
        let mut plan = prepare(BASE, &c, |a, s| f.read(a, s)).unwrap();
        assert!(plan.addresses(&old).is_err());
        let b = inspect_boundary(BASE, 7, &[BASE + 0x23b36f, BASE + 0xa2035f], |a, s| {
            f.read(a, s)
        })
        .unwrap();
        let addresses = plan.addresses(&b).unwrap();
        assert_eq!(addresses.interaction(), f.interaction);
        assert_eq!(addresses.axis(), BASE + AXIS);
        assert_eq!(addresses.key(), 16048);
        assert_eq!(addresses.controller_id(), 0);
        f.u32(0x47000018, 0x7f80_0080);
        assert!(prepare(BASE, &c, |a, s| f.read(a, s)).is_ok());
        f.u32(0x47000018, 0);
        f.u32(BASE + ELAPSED, 10f32.to_bits());
        plan.reread_validate(|a, s| f.read(a, s)).unwrap();
        f.u64(f.input + 0x3c, 0x10000000);
        assert!(plan.reread_validate(|a, s| f.read(a, s)).is_err());
    }
    #[test]
    fn rejects_changed_bindings_membership_context_and_routes() {
        for case in 0..20 {
            let (mut f, mut c) = Fixture::new();
            match case {
                0 => f.u32(0x47000018, 0x7f80_0081),
                1 => f.u32(0x47000004, 1),
                2 => f.put(0x48000000, b"X"),
                3 => f.u64(f.input + 0x3c, 0x10000000),
                4 => f.u64(0x46000000, f.input),
                5 => f.u64(BASE + INTERACTION_VTABLE + 0x238, BASE + AXIS + 1),
                6 => f.u64(BASE + 0x1d95b28 + 0x238, BASE + 0x758851),
                7 => c.world += 1,
                8 => f.u32(f.controller + 0x4c0, 0x04000000),
                9 => f.u32(0x45000034, 13),
                10 => f.u32(f.input + 8, 250000),
                11 => f.u32(0x4900000c, 1),
                12 => f.u32(f.controller + 0x65c, 2),
                13 => f.u64(0x4a000000, f.interaction),
                14 => f.u32(f.input + 0x74, 1),
                15 => f.u64(BASE + 0x1d95b28 + 0x250, BASE + 0x756351),
                16 => f.u32(c.pawn as usize + 0x5f8, 101f32.to_bits()),
                17 => f.u32(f.controller + 0x660, 65),
                18 => f.u64(BASE + 0x1d95b28 + 0x268, BASE + 0x756d51),
                _ => f.u64(BASE + 0x1d95b28 + 0x278, BASE + 0x758981),
            }
            assert!(
                prepare(BASE, &c, |a, s| f.read(a, s)).is_err(),
                "case {case}"
            );
        }
    }
    #[test]
    fn observes_volatile_afk_state_and_requires_immediate_reset() {
        let (mut f, _) = Fixture::new();
        assert!(verify_recorded(BASE, |a, s| f.read(a, s)).is_err());
        f.u32(BASE + ELAPSED, 0);
        assert_eq!(
            verify_recorded(BASE, |a, s| f.read(a, s)).unwrap().elapsed,
            0.0
        );
        for (offset, bits) in [
            (ELAPSED, f32::NAN.to_bits()),
            (ELAPSED, (-1f32).to_bits()),
            (THRESHOLD, 89f32.to_bits()),
            (AWAY, 2),
        ] {
            let (mut f, _) = Fixture::new();
            f.u32(BASE + offset, bits);
            assert!(observe(BASE, |a, s| f.read(a, s)).is_err());
        }
    }
    #[test]
    fn rejects_partial_reads_and_changes_during_resolution() {
        let (f, c) = Fixture::new();
        assert!(prepare(BASE, &c, |_, _| Ok(vec![0])).is_err());
        let mut reads = 0;
        assert!(
            prepare(BASE, &c, |a, s| {
                let mut bytes = f.read(a, s)?;
                if a == f.input && s == 0x54 {
                    reads += 1;
                    if reads > 1 {
                        bytes[0x3c] ^= 1;
                    }
                }
                Ok(bytes)
            })
            .is_err()
        );
    }
}

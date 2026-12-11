//! Sealed read-only plan for the original UpdateLockTarget(Actor*) event.
use super::*;

const MODE_VTABLE: usize = 0x1db0e30;
const SET_TARGET: usize = 0xc89940;
const UPDATE_EXEC: usize = 0x4e0400;

pub struct Plan {
    base: usize,
    prepared: Instant,
    started: Instant,
    reads: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
    mode: usize,
    function: usize,
    target: usize,
    _thread_local: PhantomData<Rc<()>>,
}
pub struct Addresses {
    mode: usize,
    function: usize,
    event: usize,
    target: usize,
    _thread_local: PhantomData<Rc<()>>,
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
                return Err("Native target selection identity changed".into());
            }
            Ok(())
        });
        self.reads = guard.calls;
        self.bytes = guard.bytes;
        result
    }
    pub fn addresses(&self, boundary: &Boundary) -> Result<Addresses, String> {
        if boundary.base != self.base
            || !boundary.safe()
            || boundary.observed < self.prepared
            || self.started.elapsed() > LIMIT
        {
            return Err("Native target plan has no current safe boundary".into());
        }
        Ok(Addresses {
            mode: self.mode,
            function: self.function,
            event: add(self.base, PROCESS_EVENT)?,
            target: self.target,
            _thread_local: PhantomData,
        })
    }
}
impl Addresses {
    pub fn mode(&self) -> usize {
        self.mode
    }
    pub fn function(&self) -> usize {
        self.function
    }
    pub fn process_event(&self) -> usize {
        self.event
    }
    pub fn target(&self) -> usize {
        self.target
    }
    pub fn parameters(&self) -> Parameters {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&(self.target as u64).to_le_bytes());
        Parameters { bytes }
    }
}
/// Constructed only from a resolved target address, never an arbitrary IPC pointer.
#[repr(C, align(16))]
pub struct Parameters {
    bytes: [u8; 16],
}
impl Parameters {
    pub fn as_mut_ptr(&mut self) -> *mut std::ffi::c_void {
        self.bytes.as_mut_ptr().cast()
    }
}

pub fn prepare(
    base: usize,
    context: &GameContext,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Plan, String> {
    if [
        context.session,
        context.world,
        context.pawn,
        context.owner,
        context.target,
        context.target_id,
    ]
    .contains(&0)
    {
        return Err("Incomplete native target context".into());
    }
    let mut r = Resolver::new(base, read)?;
    let engine = r.guard.ptr(add(base, 0x2161f00)?)?;
    r.class(engine, "GameEngine")?;
    let players = r.guard.watch(add(engine, 0x6b4)?, 16)?;
    if word(&players, 8) != 1 || !(1..=64).contains(&word(&players, 12)) {
        return Err("Native target local player ambiguity".into());
    }
    let local = r.guard.ptr(pointer(wide(&players, 0))?)?;
    r.class(local, "DCLocalPlayer")?;
    let controller = r.guard.ptr(add(local, 0x64)?)?;
    r.class(controller, "DCPlayerController")?;
    let pawn = r.guard.ptr(add(controller, 0x290)?)?;
    r.class(pawn, "DCCharacterPlayer")?;
    if pawn as u64 != context.pawn
        || wide(&r.guard.watch(add(pawn, 0x68)?, 8)?, 0) != context.owner
        || r.guard.ptr(add(pawn, 0x164)?)? as u64 != context.world
        || r.guard.ptr(add(pawn, 0x2a0)?)? != controller
    {
        return Err("Native target controlled owner/world changed".into());
    }
    r.object(pointer(context.world)?)?;
    r.guard.ptr(add(pawn, 0x5c)?)?;
    let target = pointer(context.target)?;
    r.object(target)?;
    if word(&r.guard.watch(add(target, 8)?, 4)?, 0) != context.target_index
        || wide(&r.guard.watch(add(target, 0x68)?, 8)?, 0) != context.target_id
        || r.guard.ptr(add(target, 0x164)?)? as u64 != context.world
        || target == pawn
    {
        return Err("Native target candidate identity/world changed".into());
    }
    let mode = r.guard.ptr(add(controller, 0x7f8)?)?;
    let instance = r.class(mode, "DCTargetingModeCharacters")?;
    let mode_class = instance.class;
    r.path(
        mode_class,
        &[
            ("DCTargetingModeCharacters", "Class"),
            ("DCGame", "Package"),
        ],
    )?;
    let single = r.guard.ptr(add(mode_class, 0x5c)?)?;
    r.path(
        single,
        &[
            ("DCTargetingModeSingleEntity", "Class"),
            ("DCGame", "Package"),
        ],
    )?;
    let base_class = r.guard.ptr(add(single, 0x5c)?)?;
    r.path(
        base_class,
        &[("DCTargetingModeBase", "Class"), ("DCGame", "Package")],
    )?;
    if r.guard.ptr(add(mode, 0x5c)?)? != controller
        || r.guard.ptr(add(mode, 0x64)?)? != pawn
        || word(&r.guard.watch(add(mode, 0x6c)?, 4)?, 0) & 3 != 1
        || wide(&r.guard.watch(add(mode, 0x70)?, 8)?, 0) != 0
    {
        return Err("Native targeting mode owner/state changed".into());
    }
    let vtable = r.guard.ptr(mode)?;
    if vtable != add(base, MODE_VTABLE)?
        || r.guard.ptr(add(vtable, 0x1d8)?)? != add(base, PROCESS_EVENT)?
        || r.guard.ptr(add(vtable, 0x298)?)? != add(base, SET_TARGET)?
    {
        return Err("Native targeting mode dispatch changed".into());
    }
    let mut next = wide(&r.guard.watch(add(single, 0x7c)?, 8)?, 0);
    let mut seen = HashSet::new();
    let mut found = None;
    while next != 0 {
        let address = pointer(next)?;
        if seen.len() >= 512 || !seen.insert(address) {
            return Err("Native targeting field chain exceeds bound or cycles".into());
        }
        let object = r.object(address)?;
        if object.name == "UpdateLockTarget" {
            if found.is_some() {
                return Err("Ambiguous native targeting function".into());
            }
            r.path(
                address,
                &[
                    ("UpdateLockTarget", "Function"),
                    ("DCTargetingModeSingleEntity", "Class"),
                    ("DCGame", "Package"),
                ],
            )?;
            found = Some(address);
        }
        next = wide(&r.guard.watch(add(address, 0x64)?, 8)?, 0);
    }
    let function = found.ok_or("Native UpdateLockTarget unavailable")?;
    let metadata = r.guard.watch(add(function, 0x84)?, 0x88)?;
    if word(&metadata, 0x60) != 0x20400
        || short(&metadata, 0x72) != 8
        || short(&metadata, 0x74) != 0xffff
        || wide(&metadata, 0x80) != add(base, UPDATE_EXEC)? as u64
    {
        return Err("Native targeting function ABI changed".into());
    }
    let parameter = r.guard.ptr(add(function, 0x7c)?)?;
    r.path(
        parameter,
        &[
            ("bestTarget", "ObjectProperty"),
            ("UpdateLockTarget", "Function"),
            ("DCTargetingModeSingleEntity", "Class"),
            ("DCGame", "Package"),
        ],
    )?;
    let property = r.guard.watch(add(parameter, 0x64)?, 0x30)?;
    if wide(&property, 0) != 0
        || word(&property, 8) != 1
        || word(&property, 0xc) != 8
        || wide(&property, 0x10) != 0x80
        || word(&property, 0x2c) != 0
    {
        return Err("Native targeting parameter ABI changed".into());
    }
    r.guard.stable()?;
    Ok(Plan {
        base,
        prepared: Instant::now(),
        started: r.guard.started,
        reads: r.guard.calls,
        bytes: r.guard.bytes,
        watched: r.guard.watched,
        mode,
        function,
        target,
        _thread_local: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    const BASE: usize = 0x140000000;
    const NAMES: usize = 0x40000000;
    const OBJECTS: usize = 0x41000000;
    #[derive(Default)]
    struct Fixture {
        memory: BTreeMap<usize, u8>,
        names: HashMap<String, u32>,
        count: u32,
        mode: usize,
        function: usize,
        parameter: usize,
        controller: usize,
    }
    impl Fixture {
        fn put(&mut self, at: usize, bytes: &[u8]) {
            for (i, b) in bytes.iter().enumerate() {
                self.memory.insert(at + i, *b);
            }
        }
        fn zero(&mut self, at: usize, size: usize) {
            self.put(at, &vec![0; size]);
        }
        fn u32(&mut self, at: usize, value: u32) {
            self.put(at, &value.to_le_bytes());
        }
        fn u64(&mut self, at: usize, value: usize) {
            self.put(at, &(value as u64).to_le_bytes());
        }
        fn read(&self, at: usize, size: usize) -> Result<Vec<u8>, String> {
            (at..at + size)
                .map(|a| {
                    self.memory
                        .get(&a)
                        .copied()
                        .ok_or("Unmapped synthetic byte".into())
                })
                .collect()
        }
        fn name(&mut self, text: &str) -> u32 {
            if let Some(index) = self.names.get(text) {
                return *index;
            }
            let index = self.names.len() as u32;
            let at = 0x42000000 + index as usize * 512;
            self.u64(NAMES + index as usize * 8, at);
            self.zero(at + 0x14, 256);
            self.put(at + 0x14, text.as_bytes());
            self.names.insert(text.into(), index);
            index
        }
        fn object(&mut self, text: &str, class: usize, outer: usize) -> usize {
            let at = 0x10000000 + self.count as usize * 0x1000;
            self.zero(at, 0x1000);
            self.u32(at + 8, self.count);
            self.u64(OBJECTS + self.count as usize * 8, at);
            self.u64(at + 0x3c, outer);
            let name = self.name(text);
            self.u32(at + 0x44, name);
            self.u64(at + 0x4c, class);
            self.count += 1;
            at
        }
        fn new() -> (Self, GameContext) {
            let mut f = Self::default();
            for name in ["None", "ByteProperty", "IntProperty"] {
                f.name(name);
            }
            let class = f.object("Class", 0x10000000, 0);
            let package = f.object("Package", class, 0);
            let core = f.object("Core", package, 0);
            let dc = f.object("DCGame", package, 0);
            let function_class = f.object("Function", class, core);
            let property_class = f.object("ObjectProperty", class, core);
            let instance = |f: &mut Self, name: &str| {
                let c = f.object(name, class, dc);
                f.object("Instance", c, 0)
            };
            let engine = instance(&mut f, "GameEngine");
            let local = instance(&mut f, "DCLocalPlayer");
            let controller = instance(&mut f, "DCPlayerController");
            let pawn = instance(&mut f, "DCCharacterPlayer");
            let world = instance(&mut f, "WorldInfo");
            let target = instance(&mut f, "DCCharacterNonPlayer");
            let base = f.object("DCTargetingModeBase", class, dc);
            let single = f.object("DCTargetingModeSingleEntity", class, dc);
            let characters = f.object("DCTargetingModeCharacters", class, dc);
            let mode = f.object("Mode", characters, controller);
            f.u64(characters + 0x5c, single);
            f.u64(single + 0x5c, base);
            let function = f.object("UpdateLockTarget", function_class, single);
            let parameter = f.object("bestTarget", property_class, function);
            f.u64(single + 0x7c, function);
            f.u64(function + 0x7c, parameter);
            f.u32(function + 0xe4, 0x20400);
            f.put(function + 0xf6, &8u16.to_le_bytes());
            f.put(function + 0xf8, &0xffffu16.to_le_bytes());
            f.u64(function + 0x104, BASE + UPDATE_EXEC);
            f.u32(parameter + 0x6c, 1);
            f.u32(parameter + 0x70, 8);
            f.u64(parameter + 0x74, 0x80);
            f.u64(BASE + 0x2161f00, engine);
            f.u64(engine + 0x6b4, 0x43000000);
            f.u32(engine + 0x6bc, 1);
            f.u32(engine + 0x6c0, 1);
            f.u64(0x43000000, local);
            f.u64(local + 0x64, controller);
            f.u64(controller + 0x290, pawn);
            f.u64(pawn + 0x2a0, controller);
            f.u64(pawn + 0x164, world);
            f.u64(pawn + 0x68, 42);
            f.u64(pawn + 0x5c, 0x44000000);
            f.u64(target + 0x164, world);
            f.u64(target + 0x68, 43);
            f.u64(controller + 0x7f8, mode);
            f.u64(mode + 0x5c, controller);
            f.u64(mode + 0x64, pawn);
            f.u32(mode + 0x6c, 1);
            f.u64(mode, BASE + MODE_VTABLE);
            f.u64(BASE + MODE_VTABLE + 0x1d8, BASE + PROCESS_EVENT);
            f.u64(BASE + MODE_VTABLE + 0x298, BASE + SET_TARGET);
            f.u64(BASE + 0x2177c50, NAMES);
            f.u32(BASE + 0x2177c58, f.names.len() as u32);
            f.u32(BASE + 0x2177c5c, f.names.len() as u32);
            f.u64(BASE + 0x2177cd8, OBJECTS);
            f.u32(BASE + 0x2177ce0, f.count);
            f.u32(BASE + 0x2177ce4, f.count);
            f.u32(BASE + MAIN_THREAD, 7);
            f.u32(BASE + VM_DEPTH, 0);
            f.mode = mode;
            f.function = function;
            f.parameter = parameter;
            f.controller = controller;
            let context = GameContext {
                session: 1,
                generation: 1,
                world: world as u64,
                pawn: pawn as u64,
                owner: 42,
                target: target as u64,
                target_id: 43,
                target_index: word(&f.read(target + 8, 4).unwrap(), 0),
            };
            (f, context)
        }
        fn boundary(&self) -> Boundary {
            inspect_boundary(BASE, 7, &[BASE + 0x23b36f, BASE + 0xa2035f], |a, s| {
                self.read(a, s)
            })
            .unwrap()
        }
    }
    #[test]
    fn stable_plan_requires_new_boundary_and_initializes_only_proven_argument() {
        let (mut f, c) = Fixture::new();
        let old = f.boundary();
        let mut plan = prepare(BASE, &c, |a, s| f.read(a, s)).unwrap();
        assert!(plan.addresses(&old).is_err());
        plan.reread_validate(|a, s| f.read(a, s)).unwrap();
        let addresses = plan.addresses(&f.boundary()).unwrap();
        assert_eq!(addresses.mode(), f.mode);
        assert_eq!(addresses.function(), f.function);
        assert_eq!(addresses.process_event(), BASE + PROCESS_EVENT);
        assert_eq!(addresses.target(), c.target as usize);
        let mut params = addresses.parameters();
        assert_eq!(std::mem::align_of_val(&params), 16);
        assert_eq!(wide(&params.bytes, 0), c.target);
        assert_eq!(&params.bytes[8..], &[0; 8]);
        assert!(!params.as_mut_ptr().is_null());
        f.u64(c.target as usize + 0x68, 44);
        assert!(plan.reread_validate(|a, s| f.read(a, s)).is_err());
    }
    #[test]
    fn mode_context_function_and_argument_mutations_fail_closed() {
        for case in 0..14 {
            let (mut f, mut c) = Fixture::new();
            match case {
                0 => f.u64(f.mode + 0x5c, c.pawn as usize),
                1 => f.u64(f.mode + 0x64, c.target as usize),
                2 => f.u32(f.mode + 0x6c, 0),
                3 => f.u32(f.mode + 0x6c, 3),
                4 => f.u64(f.mode + 0x70, c.target as usize),
                5 => f.u64(BASE + MODE_VTABLE + 0x298, BASE + SET_TARGET + 1),
                6 => f.u64(f.function + 0x104, BASE + UPDATE_EXEC + 1),
                7 => f.u32(f.function + 0xe4, 0x20202),
                8 => f.u32(f.parameter + 0x70, 4),
                9 => f.u64(f.parameter + 0x74, 0),
                10 => f.u64(c.pawn as usize + 0x2a0, c.target as usize),
                11 => c.target_id += 1,
                12 => c.target_index += 1,
                _ => f.u32(f.parameter + 0x90, 8),
            }
            assert!(
                prepare(BASE, &c, |a, s| f.read(a, s)).is_err(),
                "case {case}"
            );
        }
        let (f, c) = Fixture::new();
        assert!(prepare(BASE + 1, &c, |a, s| f.read(a, s)).is_err());
    }
    #[test]
    fn mid_resolution_changes_and_partial_reads_cannot_create_plan() {
        let (f, c) = Fixture::new();
        let mut seen = 0;
        assert!(
            prepare(BASE, &c, |a, s| {
                let mut bytes = f.read(a, s)?;
                if a == f.mode + 0x70 {
                    seen += 1;
                    if seen > 1 {
                        bytes[0] = 1;
                    }
                }
                Ok(bytes)
            })
            .is_err()
        );
        assert!(prepare(BASE, &c, |_, _| Ok(vec![0])).is_err());
    }
}

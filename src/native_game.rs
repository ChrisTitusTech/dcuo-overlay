//! Exact-build, read-only native event plans. This module never invokes game code.
use crate::native_bridge_protocol::{GameContext, MAX_FRAMES, Proof, Slot};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
    rc::Rc,
    time::{Duration, Instant},
};

const IMAGE_SIZE: usize = 0x2313000;
const MAIN_THREAD: usize = 0x20998c8;
const VM_DEPTH: usize = 0x2183138;
const PROCESS_EVENT: usize = 0x1b5d50;
const SCRIPT_EXEC: usize = 0x1b5b90;
const LIMIT: Duration = Duration::from_millis(70);
const MAX_READS: usize = 8192;
const MAX_BYTES: usize = 1024 * 1024;
pub const PAIR_LIFETIME_PROVEN: bool = false;
#[path = "native_activity.rs"]
pub mod activity;
#[path = "native_move.rs"]
pub mod movement;
#[path = "native_recovery.rs"]
pub mod recovery;
#[path = "native_target.rs"]
pub mod target;

/// A thread-local observation, never a transferable permission to call later.
pub struct Boundary {
    base: usize,
    observed: Instant,
    proof: Proof,
    _thread_local: PhantomData<Rc<()>>,
}
impl Boundary {
    pub fn report(&self) -> Proof {
        self.proof.clone()
    }
    pub fn safe(&self) -> bool {
        self.proof.top_level
            && self.proof.callback_thread != 0
            && self.proof.callback_thread == self.proof.main_thread
            && self.proof.vm_depth == 0
            && self.observed.elapsed() <= LIMIT
    }
}

/// `stack` contains absolute return PCs in leaf-to-root order. Caller must obtain
/// it from the current callback, not from untrusted IPC or a previous callback.
pub fn inspect_boundary(
    base: usize,
    tid: u32,
    stack: &[usize],
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Boundary, String> {
    pointer(base as u64)?;
    if stack.len() > MAX_FRAMES {
        return Err("Native boundary stack exceeds bound".into());
    }
    let mut guard = Guard::new(read);
    let main_thread = word(&guard.watch(add(base, MAIN_THREAD)?, 4)?, 0);
    let depth = word(&guard.watch(add(base, VM_DEPTH)?, 4)?, 0);
    let frames: Vec<_> = stack
        .iter()
        .filter_map(|pc| pc.checked_sub(base).filter(|rva| *rva < IMAGE_SIZE))
        .collect();
    // The caller of the real pump must be the normal loop, not a nested wait
    // that merely has the normal loop farther down its stack.
    let top_level = frames.len() >= 2
        && matches!(frames[0], 0x23b36f | 0x23b3a4)
        && frames[1] == 0xa2035f
        && frames.iter().filter(|rva| **rva == 0xa2035f).count() == 1
        && frames
            .iter()
            .filter(|rva| matches!(**rva, 0x23b36f | 0x23b3a4))
            .count()
            == 1;
    guard.stable()?;
    Ok(Boundary {
        base,
        observed: guard.started,
        proof: Proof {
            process_id: std::process::id(),
            callback_thread: tid,
            main_thread,
            top_level,
            vm_depth: depth,
            frames: frames.into_iter().map(|rva| rva as u64).collect(),
            fixture: false,
        },
        _thread_local: PhantomData,
    })
}

/// Sealed, short-lived resolution of one supported pair. No arbitrary function
/// address or serialized pointer can create a plan.
pub struct CallPlan {
    base: usize,
    prepared: Instant,
    input: usize,
    down: usize,
    up: usize,
    started: Instant,
    reads: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
    _thread_local: PhantomData<Rc<()>>,
}
pub struct CallAddresses {
    input: usize,
    event: usize,
    down: usize,
    up: usize,
    _thread_local: PhantomData<Rc<()>>,
}
impl CallPlan {
    /// Final read-only lifetime/identity check immediately before invoking Down.
    /// Shares the original resolution's deadline and read budget; never renews it.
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
                return Err("Native game call identity changed".into());
            }
            Ok(())
        });
        self.reads = guard.calls;
        self.bytes = guard.bytes;
        result
    }
    /// Use immediately in this callback. The unsafe caller owns cancellation,
    /// current boundary/thread revalidation, and guaranteed matching Up cleanup.
    /// Neither a plan nor these addresses pins a game object's lifetime.
    pub fn addresses(&self, boundary: &Boundary) -> Result<CallAddresses, String> {
        if self.base != boundary.base
            || !boundary.safe()
            || boundary.observed < self.prepared
            || self.started.elapsed() > LIMIT
        {
            return Err("Native call plan has no current safe boundary".into());
        }
        Ok(CallAddresses {
            input: self.input,
            event: add(self.base, PROCESS_EVENT)?,
            down: self.down,
            up: self.up,
            _thread_local: PhantomData,
        })
    }
}
impl CallAddresses {
    pub fn input(&self) -> usize {
        self.input
    }
    pub fn process_event(&self) -> usize {
        self.event
    }
    pub fn down(&self) -> usize {
        self.down
    }
    pub fn up(&self) -> usize {
        self.up
    }
}

/// Dedicated, initialized storage for the proven zero-argument script pair.
#[repr(C, align(16))]
#[derive(Default)]
pub struct Parameters {
    bytes: [u8; 16],
}
impl Parameters {
    pub fn as_mut_ptr(&mut self) -> *mut std::ffi::c_void {
        self.bytes.as_mut_ptr().cast()
    }
}

/// Postcondition for the user-authorized experimental pair. This is a fresh
/// owner/function resolution and held-bit read, not a general lifetime proof.
pub fn verify_released(
    base: usize,
    context: &GameContext,
    slot: Slot,
    mut read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let mut plan = prepare_call(base, context, slot, &mut read)?;
    released_bit(&mut plan, pointer(context.pawn)?, slot, read)
}
fn released_bit(
    plan: &mut CallPlan,
    pawn: usize,
    slot: Slot,
    mut read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let held = read(add(pawn, 0xbb8 + usize::from(slot.number() + 19) * 4)?, 4)?;
    if held.len() != 4 || word(&held, 0) & 1 != 0 {
        return Err("Ability held-input state did not clear".into());
    }
    plan.reread_validate(read)
}

fn add(base: usize, offset: usize) -> Result<usize, String> {
    base.checked_add(offset)
        .ok_or_else(|| "Native game address overflow".into())
}
fn pointer(value: u64) -> Result<usize, String> {
    if !(0x10000..=0x0000_7fff_ffff_ffff).contains(&value) {
        return Err("Invalid native game pointer".into());
    }
    usize::try_from(value).map_err(|_| "Native game pointer exceeds host".into())
}
fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn wide(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}
fn short(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}
struct Guard<F> {
    read: F,
    started: Instant,
    calls: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
}
impl<F: FnMut(usize, usize) -> Result<Vec<u8>, String>> Guard<F> {
    fn new(read: F) -> Self {
        Self {
            read,
            started: Instant::now(),
            calls: 0,
            bytes: 0,
            watched: Vec::new(),
        }
    }
    fn get(&mut self, address: usize, size: usize) -> Result<Vec<u8>, String> {
        pointer(address as u64)?;
        add(address, size)?;
        if size == 0
            || size > 4096
            || self.calls >= MAX_READS
            || self.bytes > MAX_BYTES.saturating_sub(size)
            || self.started.elapsed() > LIMIT
        {
            return Err(format!(
                "Native game read budget exhausted: calls={}, bytes={}, elapsed_ms={}",
                self.calls,
                self.bytes,
                self.started.elapsed().as_millis()
            ));
        }
        self.calls += 1;
        self.bytes += size;
        let bytes = (self.read)(address, size)?;
        if self.started.elapsed() > LIMIT {
            return Err("Native game read deadline exceeded".into());
        }
        if bytes.len() != size {
            return Err("Partial native game read".into());
        }
        Ok(bytes)
    }
    fn watch(&mut self, address: usize, size: usize) -> Result<Vec<u8>, String> {
        let bytes = self.get(address, size)?;
        self.watched.push((address, bytes.clone()));
        Ok(bytes)
    }
    fn ptr(&mut self, address: usize) -> Result<usize, String> {
        pointer(wide(&self.watch(address, 8)?, 0))
    }
    fn stable(&mut self) -> Result<(), String> {
        for index in 0..self.watched.len() {
            let (address, expected) = self.watched[index].clone();
            if self.get(address, expected.len())? != expected {
                return Err("Native game identity changed during resolution".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Object {
    class: usize,
    outer: usize,
    name: String,
    number: u32,
}
struct Resolver<F> {
    guard: Guard<F>,
    names: usize,
    name_count: u32,
    objects: usize,
    object_count: u32,
    name_cache: HashMap<u32, String>,
    object_cache: HashMap<usize, Object>,
}
impl<F: FnMut(usize, usize) -> Result<Vec<u8>, String>> Resolver<F> {
    fn new(base: usize, read: F) -> Result<Self, String> {
        pointer(base as u64)?;
        let mut guard = Guard::new(read);
        let names = guard.watch(add(base, 0x2177c50)?, 16)?;
        let name_count = word(&names, 8);
        crate::native::name_table_bounds(name_count, word(&names, 12))?;
        let names = pointer(wide(&names, 0))?;
        let objects = guard.watch(add(base, 0x2177cd8)?, 16)?;
        let object_count = word(&objects, 8);
        if !(1..=250_000).contains(&object_count)
            || word(&objects, 12) < object_count
            || word(&objects, 12) > 500_000
        {
            return Err("Native game object table bounds".into());
        }
        let mut result = Self {
            guard,
            names,
            name_count,
            objects: pointer(wide(&objects, 0))?,
            object_count,
            name_cache: HashMap::new(),
            object_cache: HashMap::new(),
        };
        for (index, expected) in [(0, "None"), (1, "ByteProperty"), (2, "IntProperty")] {
            if result.name(index)? != expected {
                return Err("Native game name anchors changed".into());
            }
        }
        Ok(result)
    }
    fn name(&mut self, index: u32) -> Result<String, String> {
        if let Some(value) = self.name_cache.get(&index) {
            return Ok(value.clone());
        }
        if index >= self.name_count {
            return Err("Native game name index outside table".into());
        }
        let entry = self.guard.ptr(add(self.names, index as usize * 8)?)?;
        let bytes = self.guard.watch(add(entry, 0x14)?, 256)?;
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .ok_or("Unterminated native game name")?;
        if end == 0 || !bytes[..end].iter().all(u8::is_ascii_graphic) {
            return Err("Unsupported native game name encoding".into());
        }
        let value = String::from_utf8(bytes[..end].to_vec()).map_err(|_| "Invalid name")?;
        self.name_cache.insert(index, value.clone());
        Ok(value)
    }
    fn object(&mut self, address: usize) -> Result<Object, String> {
        if let Some(value) = self.object_cache.get(&address) {
            return Ok(value.clone());
        }
        let bytes = self.guard.watch(address, 0x54)?;
        let index = word(&bytes, 8);
        if index >= self.object_count
            || self.guard.ptr(add(self.objects, index as usize * 8)?)? != address
        {
            return Err("Native game object membership/lifetime unavailable".into());
        }
        let value = Object {
            class: pointer(wide(&bytes, 0x4c))?,
            outer: wide(&bytes, 0x3c) as usize,
            name: self.name(word(&bytes, 0x44))?,
            number: word(&bytes, 0x48),
        };
        self.object_cache.insert(address, value.clone());
        Ok(value)
    }
    fn class(&mut self, address: usize, expected: &str) -> Result<Object, String> {
        let object = self.object(address)?;
        let class = self.object(object.class)?;
        if class.name != expected || class.number != 0 || self.object(class.class)?.name != "Class"
        {
            return Err(format!("Native game object class is not {expected}"));
        }
        Ok(object)
    }
    fn path(&mut self, mut address: usize, expected: &[(&str, &str)]) -> Result<(), String> {
        let mut seen = HashSet::new();
        for (name, kind) in expected {
            if !seen.insert(address) {
                return Err("Cyclic native game semantic reference".into());
            }
            let object = self.class(address, kind)?;
            if object.name != *name || object.number != 0 {
                return Err("Native script semantic reference changed".into());
            }
            address = object.outer;
        }
        if address != 0 {
            return Err("Native script semantic reference has unexpected outer".into());
        }
        Ok(())
    }
    fn functions(&mut self, input_class: usize, names: [&str; 2]) -> Result<[usize; 2], String> {
        let mut next = wide(&self.guard.watch(add(input_class, 0x7c)?, 8)?, 0);
        let mut found = [0; 2];
        let mut seen = HashSet::new();
        while next != 0 {
            let address = pointer(next)?;
            if seen.len() >= 512 || !seen.insert(address) {
                return Err("Native game function chain exceeds bound or cycles".into());
            }
            let object = self.object(address)?;
            if let Some(index) = names.iter().position(|name| *name == object.name) {
                if found[index] != 0 || object.outer != input_class {
                    return Err("Ambiguous native game script function".into());
                }
                self.class(address, "Function")?;
                found[index] = address;
            }
            next = wide(&self.guard.watch(add(address, 0x64)?, 8)?, 0);
        }
        if found.contains(&0) {
            return Err("Required native game script pair unavailable".into());
        }
        Ok(found)
    }
    fn script(
        &mut self,
        base: usize,
        function: usize,
        function_name: &str,
        down: bool,
        digest: &str,
    ) -> Result<(), String> {
        let metadata = self.guard.watch(add(function, 0x84)?, 0x88)?;
        let length = if down { 159 } else { 135 };
        if word(&metadata, 0) != 8
            || word(&metadata, 0x60) != 0x20202
            || short(&metadata, 0x72) != 0
            || short(&metadata, 0x74) != 0xffff
            || wide(&metadata, 0x80) != add(base, SCRIPT_EXEC)? as u64
            || word(&metadata, 0xc) as usize != length
            || word(&metadata, 0x10) as usize != length
        {
            return Err("Native game script function schema changed".into());
        }
        let script = pointer(wide(&metadata, 4))?;
        let mut bytes = self.guard.watch(script, length)?;
        let locals = if down {
            &[2, 71, 88, 123][..]
        } else {
            &[2, 54, 66, 101][..]
        };
        let local = self.guard.ptr(add(function, 0x7c)?)?;
        self.path(
            local,
            &[
                ("DCPlayer", "ObjectProperty"),
                (function_name, "Function"),
                ("DCPlayerInput", "Class"),
                ("DCGame", "Package"),
            ],
        )?;
        let field = self.guard.watch(add(local, 0x64)?, 0x30)?;
        if wide(&field, 0) != 0
            || word(&field, 8) != 1
            || word(&field, 0xc) != 8
            || wide(&field, 0x10) != 0
            || word(&field, 0x2c) != 0
        {
            return Err("Native script local schema changed".into());
        }
        for offset in locals {
            if pointer(wide(&bytes, *offset))? != local {
                return Err("Native script local identity changed".into());
            }
            bytes[*offset..*offset + 8].fill(0);
        }
        for (offset, path) in [
            (
                11,
                &[("DCCharacterPlayer", "Class"), ("DCGame", "Package")][..],
            ),
            (
                21,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ][..],
            ),
            (
                31,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ][..],
            ),
            (
                41,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ][..],
            ),
        ] {
            self.path(pointer(wide(&bytes, offset))?, path)?;
            bytes[offset..offset + 8].fill(0);
        }
        if down {
            self.path(
                pointer(wide(&bytes, 98))?,
                &[
                    ("ReturnValue", "BoolProperty"),
                    ("IsActionButtonDown", "Function"),
                    ("DCCharacterPlayer", "Class"),
                    ("DCGame", "Package"),
                ],
            )?;
            bytes[98..106].fill(0);
        }
        let names = if down {
            &[
                (56, "CameraOverridingInput"),
                (108, "IsActionButtonDown"),
                (143, "ActivateInputEvent"),
            ][..]
        } else {
            &[(86, "ActivateInputEvent"), (121, "DeactivateInputEvent")][..]
        };
        for (offset, expected) in names {
            if word(&bytes, *offset + 4) != 0 || self.name(word(&bytes, *offset))? != *expected {
                return Err("Native script virtual function name changed".into());
            }
            bytes[*offset..*offset + 8].fill(0);
        }
        if format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err("Native game normalized script digest changed".into());
        }
        Ok(())
    }
}

/// Resolves only the original zero-argument Two/Three Down/Up script pair.
/// Caller owns the executable hash gate, main-thread callback, cancellation and
/// pre-cast combat revalidation. No returned pointer is valid for later caching.
pub fn prepare_call(
    base: usize,
    context: &GameContext,
    slot: Slot,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<CallPlan, String> {
    let (names, digests) = match slot {
        Slot::Two => (
            ["SuperpowerTwoDown", "SuperpowerTwoUp"],
            [
                "731c65000f11fb1887435eff117b0df6298a90a8bd35720172fe17bc38f66e72",
                "9f0f151bd53f050351b2d75dcb8429d80278704dd55fb9e93ea5eeaddbc4868c",
            ],
        ),
        Slot::Three => (
            ["SuperpowerThreeDown", "SuperpowerThreeUp"],
            [
                "4d1d9f3e1974f3e34d51bccde60c14dd8ea37d7e28f19e77f612bdd4d0f2f084",
                "4684cee914b83f74d6ae5d251ff6178994de27374b72d0d9c7a5e893bf126ce9",
            ],
        ),
    };
    prepare(base, context, names, digests, read)
}
fn prepare(
    base: usize,
    context: &GameContext,
    names: [&str; 2],
    digests: [&str; 2],
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<CallPlan, String> {
    if [context.session, context.world, context.pawn, context.owner].contains(&0) {
        return Err("Incomplete native game context".into());
    }
    let mut r = Resolver::new(base, read)?;
    let engine = r.guard.ptr(add(base, 0x2161f00)?)?;
    r.class(engine, "GameEngine")?;
    let players = r.guard.watch(add(engine, 0x6b4)?, 16)?;
    if word(&players, 8) != 1 || !(1..=64).contains(&word(&players, 12)) {
        return Err("Native game local player ambiguity".into());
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
        return Err("Native game controlled owner/world changed".into());
    }
    r.object(pointer(context.world)?)?;
    r.guard.ptr(add(pawn, 0x5c)?)?;
    let input = r.guard.ptr(add(controller, 0x618)?)?;
    let input_object = r.class(input, "DCPlayerInput")?;
    if input_object.outer != controller {
        return Err("Native game input owner changed".into());
    }
    let vtable = r.guard.ptr(input)?;
    if r.guard.ptr(add(vtable, 0x1d8)?)? != add(base, PROCESS_EVENT)? {
        return Err("Native game event dispatcher changed".into());
    }
    let [down, up] = r.functions(input_object.class, names)?;
    for ((function, name), digest) in [down, up].into_iter().zip(names).zip(digests) {
        r.script(base, function, name, function == down, digest)?;
    }
    r.guard.stable()?;
    Ok(CallPlan {
        base,
        prepared: Instant::now(),
        input,
        down,
        up,
        started: r.guard.started,
        reads: r.guard.calls,
        bytes: r.guard.bytes,
        watched: r.guard.watched,
        _thread_local: PhantomData,
    })
}

const GAMEPLAY_LOCK_MASK: u32 =
    0x4000 | 0x10000 | 0x20000 | 0x80000 | 0x800000 | 0x2000000 | 0x4000000;
const CINEMATIC_MODE_BIT: u32 = 0x20000;
const LAST_INPUT_FROM_GAMEPAD_BIT: u32 = 0x04000000;

fn check_gameplay_locks(
    scope: &str,
    cinematic: u32,
    lock_counter: u32,
    locks: u32,
    manager_state: Option<u32>,
) -> Result<(), String> {
    if cinematic & CINEMATIC_MODE_BIT != 0 {
        return Err(format!("{scope} gameplay locked: cinematic mode active"));
    }
    if lock_counter != 0 {
        return Err(format!(
            "{scope} gameplay locked: pawn lock counter {lock_counter}"
        ));
    }
    let masked = locks & GAMEPLAY_LOCK_MASK;
    if masked != 0 {
        return Err(format!("{scope} gameplay locked: pawn flags 0x{masked:x}"));
    }
    if let Some(state) = manager_state
        && state != 33
    {
        return Err(format!("{scope} gameplay locked: manager state {state}"));
    }
    if cinematic & LAST_INPUT_FROM_GAMEPAD_BIT != 0 {
        return Err(format!(
            "{scope} paused: gamepad input active (bLastInputFromGamepad)"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const BASE: usize = 0x140000000;
    const NAMES: usize = 0x40000000;
    const OBJECTS: usize = 0x41000000;
    const PAIR: [&str; 2] = ["SuperpowerTwoDown", "SuperpowerTwoUp"];
    #[derive(Default)]
    struct Memory(BTreeMap<usize, u8>);
    impl Memory {
        fn put(&mut self, address: usize, bytes: &[u8]) {
            for (offset, byte) in bytes.iter().enumerate() {
                self.0.insert(address + offset, *byte);
            }
        }
        fn zero(&mut self, address: usize, size: usize) {
            self.put(address, &vec![0; size]);
        }
        fn u32(&mut self, address: usize, value: u32) {
            self.put(address, &value.to_le_bytes());
        }
        fn u64(&mut self, address: usize, value: u64) {
            self.put(address, &value.to_le_bytes());
        }
        fn read(&self, address: usize, size: usize) -> Result<Vec<u8>, String> {
            (address..address + size)
                .map(|at| self.0.get(&at).copied().ok_or("Unmapped fixture".into()))
                .collect()
        }
    }
    struct Fixture {
        memory: Memory,
        names: HashMap<String, u32>,
        count: usize,
        context: GameContext,
        down: usize,
        digests: [String; 2],
    }
    impl Fixture {
        fn name(&mut self, name: &str) -> u32 {
            if let Some(index) = self.names.get(name) {
                return *index;
            }
            let index = self.names.len() as u32;
            let entry = 0x42000000 + index as usize * 512;
            self.memory.u64(NAMES + index as usize * 8, entry as u64);
            self.memory.zero(entry + 0x14, 256);
            self.memory.put(entry + 0x14, name.as_bytes());
            self.names.insert(name.into(), index);
            index
        }
        fn object(&mut self, name: &str, class: usize, outer: usize) -> usize {
            let address = 0x10000000 + self.count * 0x1000;
            self.memory.zero(address, 0x120);
            self.memory.u32(address + 8, self.count as u32);
            self.memory.u64(OBJECTS + self.count * 8, address as u64);
            self.memory.u64(address + 0x3c, outer as u64);
            let name = self.name(name);
            self.memory.u32(address + 0x44, name);
            self.memory.u64(address + 0x4c, class as u64);
            self.count += 1;
            address
        }
        fn finish_tables(&mut self) {
            self.memory.u64(BASE + 0x2177c50, NAMES as u64);
            self.memory.u32(BASE + 0x2177c58, self.names.len() as u32);
            self.memory.u32(BASE + 0x2177c5c, self.names.len() as u32);
            self.memory.u64(BASE + 0x2177cd8, OBJECTS as u64);
            self.memory.u32(BASE + 0x2177ce0, self.count as u32);
            self.memory.u32(BASE + 0x2177ce4, self.count as u32);
        }
        fn plan(&self) -> Result<CallPlan, String> {
            prepare(
                BASE,
                &self.context,
                PAIR,
                [&self.digests[0], &self.digests[1]],
                |a, s| self.memory.read(a, s),
            )
        }
        fn new() -> Self {
            let mut f = Self {
                memory: Memory::default(),
                names: HashMap::new(),
                count: 0,
                context: GameContext {
                    session: 1,
                    generation: 1,
                    world: 0,
                    pawn: 0,
                    owner: 42,
                    target: 0,
                    target_id: 0,
                    target_index: 0,
                },
                down: 0,
                digests: Default::default(),
            };
            for name in ["None", "ByteProperty", "IntProperty"] {
                f.name(name);
            }
            let class = f.object("Class", 0x10000000, 0);
            let package = f.object("Package", class, 0);
            let core = f.object("Core", package, 0);
            let dcgame = f.object("DCGame", package, 0);
            let engine_package = f.object("Engine", package, 0);
            let function_class = f.object("Function", class, core);
            let object_property = f.object("ObjectProperty", class, core);
            let bool_property = f.object("BoolProperty", class, core);
            let object_class = f.object("Object", class, core);
            let controller_base = f.object("Controller", class, engine_package);
            let pawn_class = f.object("DCCharacterPlayer", class, dcgame);
            let controller_class = f.object("DCPlayerController", class, dcgame);
            let input_class = f.object("DCPlayerInput", class, dcgame);
            let engine_class = f.object("GameEngine", class, engine_package);
            let local_class = f.object("DCLocalPlayer", class, dcgame);
            let world_class = f.object("WorldInfo", class, engine_package);
            let engine = f.object("EngineInstance", engine_class, 0);
            let local = f.object("LocalInstance", local_class, engine);
            let controller = f.object("ControllerInstance", controller_class, local);
            let pawn = f.object("PawnInstance", pawn_class, 0);
            let input = f.object("InputInstance", input_class, controller);
            let world = f.object("WorldInstance", world_class, 0);
            // Runtime instances may have numbered names; semantic metadata may not.
            f.memory.u32(input + 0x48, 1);
            f.context.pawn = pawn as u64;
            f.context.world = world as u64;
            f.memory.u64(BASE + 0x2161f00, engine as u64);
            f.memory.u64(engine + 0x6b4, 0x43000000);
            f.memory.u32(engine + 0x6bc, 1);
            f.memory.u32(engine + 0x6c0, 1);
            f.memory.u64(0x43000000, local as u64);
            f.memory.u64(local + 0x64, controller as u64);
            f.memory.u64(controller + 0x290, pawn as u64);
            f.memory.u64(controller + 0x618, input as u64);
            f.memory.u64(pawn + 0x2a0, controller as u64);
            f.memory.u64(pawn + 0x164, world as u64);
            f.memory.u64(pawn + 0x68, f.context.owner);
            f.memory.u64(pawn + 0x5c, 0x44000000);
            f.memory.u64(input, (BASE + 0x1d95b28) as u64);
            f.memory
                .u64(BASE + 0x1d95b28 + 0x1d8, (BASE + PROCESS_EVENT) as u64);
            let outer_property = f.object("Outer", object_property, object_class);
            let pawn_property = f.object("Pawn", object_property, controller_base);
            let action = f.object("IsActionButtonDown", function_class, pawn_class);
            let return_value = f.object("ReturnValue", bool_property, action);
            let down = f.object(PAIR[0], function_class, input_class);
            let up = f.object(PAIR[1], function_class, input_class);
            f.down = down;
            f.memory.u64(input_class + 0x7c, down as u64);
            f.memory.u64(down + 0x64, up as u64);
            for (index, function) in [down, up].into_iter().enumerate() {
                let is_down = index == 0;
                let local = f.object("DCPlayer", object_property, function);
                f.memory.u64(function + 0x7c, local as u64);
                f.memory.u32(local + 0x6c, 1);
                f.memory.u32(local + 0x70, 8);
                // Deliberately synthetic bytes, never copied game bytecode.
                let mut script = vec![0x91; if is_down { 159 } else { 135 }];
                let local_offsets = if is_down {
                    &[2, 71, 88, 123][..]
                } else {
                    &[2, 54, 66, 101][..]
                };
                let mut pointers: Vec<_> = local_offsets.iter().map(|o| (*o, local)).collect();
                pointers.extend([
                    (11, pawn_class),
                    (21, outer_property),
                    (31, pawn_property),
                    (41, pawn_property),
                ]);
                if is_down {
                    pointers.push((98, return_value));
                }
                let mut normalized = script.clone();
                for (offset, address) in pointers {
                    script[offset..offset + 8].copy_from_slice(&(address as u64).to_le_bytes());
                    normalized[offset..offset + 8].fill(0);
                }
                let functions = if is_down {
                    &[
                        (56, "CameraOverridingInput"),
                        (108, "IsActionButtonDown"),
                        (143, "ActivateInputEvent"),
                    ][..]
                } else {
                    &[(86, "ActivateInputEvent"), (121, "DeactivateInputEvent")][..]
                };
                for (offset, name) in functions {
                    script[*offset..*offset + 4].copy_from_slice(&f.name(name).to_le_bytes());
                    script[*offset + 4..*offset + 8].fill(0);
                    normalized[*offset..*offset + 8].fill(0);
                }
                f.digests[index] = format!("{:x}", Sha256::digest(&normalized));
                let address = 0x45000000 + index * 0x1000;
                f.memory.put(address, &script);
                f.memory.u32(function + 0x84, 8);
                f.memory.u64(function + 0x88, address as u64);
                f.memory.u32(function + 0x90, script.len() as u32);
                f.memory.u32(function + 0x94, script.len() as u32);
                f.memory.u32(function + 0xe4, 0x20202);
                f.memory.put(function + 0xf8, &0xffffu16.to_le_bytes());
                f.memory.u64(function + 0x104, (BASE + SCRIPT_EXEC) as u64);
            }
            f.finish_tables();
            f.memory.u32(BASE + MAIN_THREAD, 7);
            f.memory.u32(BASE + VM_DEPTH, 0);
            f
        }
    }
    fn boundary(memory: &Memory, tid: u32, frames: &[usize]) -> Boundary {
        inspect_boundary(BASE, tid, frames, |a, s| memory.read(a, s)).unwrap()
    }
    #[test]
    fn only_stable_main_thread_normal_pump_boundary_is_safe() {
        let mut f = Fixture::new();
        for pump in [0x23b36f, 0x23b3a4] {
            let proof = boundary(&f.memory, 7, &[BASE + pump, BASE + 0xa2035f]);
            assert!(proof.safe());
            assert_eq!(proof.report().frames, [pump as u64, 0xa2035f]);
        }
        assert!(!boundary(&f.memory, 8, &[BASE + 0x23b36f, BASE + 0xa2035f]).safe());
        for frames in [
            vec![],
            vec![BASE + 0x23b36f],
            vec![BASE + 0x23b36f, BASE + 0x23b428, BASE + 0xa2035f],
            vec![BASE + 0x1b5d50, BASE + 0x23b36f, BASE + 0xa2035f],
            vec![BASE + 0x23b36f, BASE + 0xa2035f, BASE + 0x23b3a4],
        ] {
            assert!(!boundary(&f.memory, 7, &frames).safe());
        }
        f.memory.u32(BASE + VM_DEPTH, 1);
        assert!(!boundary(&f.memory, 7, &[BASE + 0x23b36f, BASE + 0xa2035f]).safe());
        let mut count = 0;
        assert!(
            inspect_boundary(BASE, 7, &[], |a, s| {
                let mut bytes = f.memory.read(a, s)?;
                if a == BASE + MAIN_THREAD {
                    count += 1;
                    if count > 1 {
                        bytes[0] ^= 1;
                    }
                }
                Ok(bytes)
            })
            .is_err()
        );
    }
    #[test]
    fn experimental_release_postcondition_rejects_held_or_changed_owners() {
        let mut f = Fixture::new();
        let held = f.context.pawn as usize + 0xbb8 + 21 * 4;
        f.memory.u32(held, 0);
        let mut plan = f.plan().unwrap();
        released_bit(&mut plan, f.context.pawn as usize, Slot::Two, |a, s| {
            f.memory.read(a, s)
        })
        .unwrap();
        f.memory.u32(held, 1);
        let mut plan = f.plan().unwrap();
        assert!(
            released_bit(&mut plan, f.context.pawn as usize, Slot::Two, |a, s| f
                .memory
                .read(a, s))
            .is_err()
        );
        f.memory.u32(held, 0);
        let mut plan = f.plan().unwrap();
        f.memory.u64(f.context.pawn as usize + 0x68, 99);
        assert!(
            released_bit(&mut plan, f.context.pawn as usize, Slot::Two, |a, s| f
                .memory
                .read(a, s))
            .is_err()
        );
    }
    #[test]
    fn synthetic_pair_is_resolved_and_reproved_without_calling_anything() {
        let mut f = Fixture::new();
        let old_boundary = boundary(&f.memory, 7, &[BASE + 0x23b36f, BASE + 0xa2035f]);
        let mut plan = f.plan().unwrap();
        assert!(plan.addresses(&old_boundary).is_err());
        let boundary = boundary(&f.memory, 7, &[BASE + 0x23b36f, BASE + 0xa2035f]);
        let addresses = plan.addresses(&boundary).unwrap();
        assert_eq!(addresses.down(), f.down);
        assert_eq!(addresses.process_event(), BASE + PROCESS_EVENT);
        assert_ne!(addresses.down(), addresses.up());
        plan.reread_validate(|a, s| f.memory.read(a, s)).unwrap();
        f.memory.u64(f.context.pawn as usize + 0x68, 99);
        assert!(plan.reread_validate(|a, s| f.memory.read(a, s)).is_err());
        let params = Parameters::default();
        assert_eq!(std::mem::align_of_val(&params), 16);
        assert_eq!(params.bytes, [0; 16]);
    }
    #[test]
    fn production_manifest_rejects_synthetic_scripts_and_changed_semantics() {
        let f = Fixture::new();
        assert!(prepare_call(BASE, &f.context, Slot::Two, |a, s| f.memory.read(a, s)).is_err());
        for offset in [0x84, 0xe4, 0xf6, 0xf8, 0x104] {
            let mut f = Fixture::new();
            *f.memory.0.get_mut(&(f.down + offset)).unwrap() ^= 1;
            assert!(f.plan().is_err(), "function metadata {offset:#x}");
        }
        for offset in [0, 2, 56, 98] {
            let mut f = Fixture::new();
            *f.memory.0.get_mut(&(0x45000000 + offset)).unwrap() ^= 1;
            assert!(f.plan().is_err(), "script identity {offset}");
        }
        let mut f = Fixture::new();
        f.context.world += 1;
        assert!(f.plan().is_err());
    }
    #[test]
    fn semantic_relocation_is_accepted_but_mid_resolution_lifetime_changes_are_not() {
        let mut f = Fixture::new();
        let old = wide(&f.memory.read(f.down + 0x7c, 8).unwrap(), 0) as usize;
        let class = wide(&f.memory.read(old + 0x4c, 8).unwrap(), 0) as usize;
        let moved = f.object("DCPlayer", class, f.down);
        let metadata = f.memory.read(old + 0x64, 0x30).unwrap();
        f.memory.put(moved + 0x64, &metadata);
        f.memory.u64(f.down + 0x7c, moved as u64);
        for offset in [2, 71, 88, 123] {
            f.memory.u64(0x45000000 + offset, moved as u64);
        }
        f.finish_tables();
        assert!(f.plan().is_ok());
        let mut reads = 0;
        assert!(
            prepare(
                BASE,
                &f.context,
                PAIR,
                [&f.digests[0], &f.digests[1]],
                |a, s| {
                    let mut bytes = f.memory.read(a, s)?;
                    if a == f.down + 0x84 {
                        reads += 1;
                        if reads > 1 {
                            bytes[0x80] ^= 1;
                        }
                    }
                    Ok(bytes)
                }
            )
            .is_err()
        );
    }
    #[test]
    fn partial_reads_and_resource_exhaustion_cannot_create_proofs() {
        assert!(inspect_boundary(BASE, 1, &[], |_, _| Ok(vec![0])).is_err());
        assert!(inspect_boundary(BASE, 1, &[0; MAX_FRAMES + 1], |_, _| panic!()).is_err());
        let mut guard = Guard::new(|_, size| Ok(vec![0; size]));
        for _ in 0..MAX_BYTES / 4096 {
            guard.get(0x10000, 4096).unwrap();
        }
        assert!(guard.get(0x10000, 1).is_err());
    }

    #[test]
    fn check_gameplay_locks_distinguishes_gamepad_from_locks() {
        assert!(check_gameplay_locks("Test", 0, 0, 0, Some(33)).is_ok());
        assert!(
            check_gameplay_locks("Test", LAST_INPUT_FROM_GAMEPAD_BIT, 0, 0, Some(33))
                .unwrap_err()
                .contains("gamepad input active")
        );
        assert!(
            check_gameplay_locks(
                "Test",
                CINEMATIC_MODE_BIT | LAST_INPUT_FROM_GAMEPAD_BIT,
                0,
                0,
                Some(33),
            )
            .unwrap_err()
            .contains("cinematic mode active")
        );
        assert!(
            check_gameplay_locks("Test", 0, 2, 0, Some(33))
                .unwrap_err()
                .contains("lock counter 2")
        );
        assert!(
            check_gameplay_locks("Test", 0, 0, 0x20000, Some(33))
                .unwrap_err()
                .contains("0x20000")
        );
        assert!(
            check_gameplay_locks("Test", 0, 0, 0, Some(13))
                .unwrap_err()
                .contains("manager state 13")
        );
    }
}

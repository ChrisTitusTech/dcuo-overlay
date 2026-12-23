//! Exact-build, read-only resolution of the original keyboard movement axes
//! (`keyBaseY` and `keyStrafe`) and live
//! camera-relative steering toward a camp anchor.
use super::*;

const AXIS: usize = 0x5daf80;
const INTERACTION_VTABLE: usize = 0x1cde3d8;
const MAX_RETURN_DISTANCE: f64 = 2500.0;
const MAX_RETURN_VERTICAL_DELTA: f64 = 400.0;
const SUPER_MOVE_ON: u32 = 0x2000_0000;
const ALLOW_MOVE_MODE_CHANGE: u32 = 0x8000_0000;
const IS_IN_CHAR_SELECT: u32 = 0x0000_4000;
const SUPER_MOVE_MODE_OFF: usize = 0x7a4;
const NORMAL_MOVE_MODE_OFF: usize = 0x7ac;
const CURRENT_MOVE_MODE_OFF: usize = 0x7bc;
const TOGGLE_SUPERMOVE_IDX: u32 = 26987;
const SUPERMOVE_DOWN_DIGEST: &str =
    "83f9f23e793334eb0a502d861fb7e1029a58f25c92515a06e90582ad9707894c";
const SUPERMOVE_UP_DIGEST: &str =
    "3d85760c5244527d9122b4473a67ab87d0e4731320044c2f686d1aecd8539686";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Steering {
    Arrived {
        distance: f32,
    },
    Move {
        forward: f32,
        strafe: f32,
        distance: f32,
    },
}

/// Computes camera-relative `(forward, strafe)` unit inputs in `[-1.0, 1.0]`
/// from Unreal Engine 3 world coordinates and `Controller.Rotation.Yaw`
/// (`i32` in Unreal rotation units where `65536 = 2*pi`).
pub fn steer_toward(
    pos: [f32; 3],
    yaw_units: i32,
    target: [f32; 3],
    arrival_radius: f32,
) -> Result<Steering, String> {
    if pos.iter().chain(target.iter()).any(|v| !v.is_finite())
        || !arrival_radius.is_finite()
        || arrival_radius < 0.0
    {
        return Err("Invalid camp movement coordinates".into());
    }
    let dx = f64::from(target[0]) - f64::from(pos[0]);
    let dy = f64::from(target[1]) - f64::from(pos[1]);
    let dz = (f64::from(target[2]) - f64::from(pos[2])).abs();
    let dist = dx.hypot(dy);
    if !dist.is_finite() || !dz.is_finite() {
        return Err("Non-finite camp distance".into());
    }
    if dist <= f64::from(arrival_radius) {
        return Ok(Steering::Arrived {
            distance: dist as f32,
        });
    }
    if dist > MAX_RETURN_DISTANCE || dz > MAX_RETURN_VERTICAL_DELTA {
        return Err("Camp anchor too far or on a different elevation".into());
    }
    let ux = dx / dist;
    let uy = dy / dist;
    let yaw = f64::from(yaw_units) * (std::f64::consts::TAU / 65536.0);
    let (sin_y, cos_y) = yaw.sin_cos();
    let forward = (ux * cos_y + uy * sin_y).clamp(-1.0, 1.0) as f32;
    let strafe = (-ux * sin_y + uy * cos_y).clamp(-1.0, 1.0) as f32;
    Ok(Steering::Move {
        forward,
        strafe,
        distance: dist as f32,
    })
}

pub struct Plan {
    base: usize,
    prepared: Instant,
    started: Instant,
    reads: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
    interaction: usize,
    controller: usize,
    pawn: usize,
    left_x_key: u64,
    left_y_key: u64,
    flight_active: bool,
    _thread_local: PhantomData<Rc<()>>,
}

pub struct ExitFlightPlan {
    base: usize,
    prepared: Instant,
    started: Instant,
    reads: usize,
    bytes: usize,
    watched: Vec<(usize, Vec<u8>)>,
    input: usize,
    down: usize,
    up: usize,
    _thread_local: PhantomData<Rc<()>>,
}

pub struct ExitFlightAddresses {
    input: usize,
    event: usize,
    down: usize,
    up: usize,
    _thread_local: PhantomData<Rc<()>>,
}

impl ExitFlightAddresses {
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

impl ExitFlightPlan {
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
                return Err("Native exit-flight identity or gameplay context changed".into());
            }
            Ok(())
        });
        self.reads = guard.calls;
        self.bytes = guard.bytes;
        result
    }

    pub fn addresses(&self, boundary: &Boundary) -> Result<ExitFlightAddresses, String> {
        if self.base != boundary.base
            || !boundary.safe()
            || boundary.observed < self.prepared
            || self.started.elapsed() > LIMIT
        {
            return Err("Native exit-flight plan has no current safe boundary".into());
        }
        Ok(ExitFlightAddresses {
            input: self.input,
            event: add(self.base, PROCESS_EVENT)?,
            down: self.down,
            up: self.up,
            _thread_local: PhantomData,
        })
    }
}

pub struct Addresses {
    interaction: usize,
    axis: usize,
    controller: usize,
    pawn: usize,
    left_x_key: u64,
    left_y_key: u64,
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
    pub fn left_x_key(&self) -> u64 {
        self.left_x_key
    }
    pub fn left_y_key(&self) -> u64 {
        self.left_y_key
    }
    pub fn compute_steering(
        &self,
        target: [f32; 3],
        arrival_radius: f32,
        heading_bias: i16,
        mut read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
    ) -> Result<Steering, String> {
        let loc = read(add(self.pawn, 0xd0)?, 12)?;
        let pos = [
            f32::from_bits(word(&loc, 0)),
            f32::from_bits(word(&loc, 4)),
            f32::from_bits(word(&loc, 8)),
        ];
        let yaw_bytes = read(add(self.controller, 0xe0)?, 4)?;
        let yaw_units = word(&yaw_bytes, 0) as i32;
        // Keep arrival, distance and elevation checks against the actual anchor.
        steer_toward(
            pos,
            yaw_units.wrapping_add(i32::from(heading_bias)),
            target,
            arrival_radius,
        )
    }
}

impl Plan {
    pub fn flight_active(&self) -> bool {
        self.flight_active
    }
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
                return Err("Native movement identity or gameplay context changed".into());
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
            return Err("Native movement plan has no current safe boundary".into());
        }
        Ok(Addresses {
            interaction: self.interaction,
            axis: add(self.base, AXIS)?,
            controller: self.controller,
            pawn: self.pawn,
            left_x_key: self.left_x_key,
            left_y_key: self.left_y_key,
            _thread_local: PhantomData,
        })
    }
}

fn array(bytes: &[u8], maximum: u32) -> Result<(usize, usize), String> {
    let count = word(bytes, 8);
    let capacity = word(bytes, 12);
    if count == 0 || count > maximum || capacity < count || capacity > maximum {
        return Err("Native movement array bounds unavailable".into());
    }
    Ok((pointer(wide(bytes, 0))?, count as usize))
}

fn bindings<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Resolver<F>,
    input: usize,
) -> Result<(u64, u64), String> {
    let bytes = r.guard.watch(add(input, 0x9c)?, 16)?;
    let (data, count) = array(&bytes, 512)?;
    let mut left_x = None;
    let mut left_y = None;
    let expect_x: Vec<u8> = "Axis keyStrafe Speed=+1.0 | OnRelease ClearKeyboardMovement"
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let expect_y: Vec<u8> = "Axis keyBaseY Speed=1.0 | OnRelease ClearKeyboardMovement"
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();

    for index in 0..count {
        let row = r.guard.watch(add(data, index * 28)?, 28)?;
        let name = r.name(word(&row, 0))?;
        let (slot, expected_idx, expected_cmd) = if name == "GBA_ARROWSTRAFERIGHT" {
            (&mut left_x, 26919u32, &expect_x)
        } else if name == "GBA_ARROWMOVEFORWARD" {
            (&mut left_y, 26917u32, &expect_y)
        } else {
            continue;
        };
        // Reflected KeyBind defines only bits 0..=5 (0x3f); upper bits can carry uninitialized heap data.
        if slot.is_some()
            || word(&row, 0) != expected_idx
            || word(&row, 4) != 0
            || word(&row, 24) & 0x3f != 0
        {
            return Err("Native movement axis binding ambiguous or unsupported".into());
        }
        let length = expected_cmd.len() / 2;
        if word(&row, 16) as usize != length || word(&row, 20) as usize != length {
            return Err("Native movement axis command bounds changed".into());
        }
        if r.guard.watch(pointer(wide(&row, 8))?, expected_cmd.len())? != *expected_cmd {
            return Err("Native movement axis command changed".into());
        }
        *slot = Some(wide(&row, 0));
    }
    match (left_x, left_y) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err("Native movement axis bindings missing".into()),
    }
}

fn flight_mode_active<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Resolver<F>,
    pawn: usize,
) -> Result<(bool, u32), String> {
    let move_flags = word(&r.guard.watch(add(pawn, 0x560)?, 4)?, 0);
    let super_mode = wide(&r.guard.watch(add(pawn, SUPER_MOVE_MODE_OFF)?, 8)?, 0);
    let current_mode = wide(&r.guard.watch(add(pawn, CURRENT_MOVE_MODE_OFF)?, 8)?, 0);
    let normal_mode = wide(&r.guard.watch(add(pawn, NORMAL_MOVE_MODE_OFF)?, 8)?, 0);
    if super_mode == 0 {
        return Ok((false, move_flags));
    }
    // Only treat flight/skimming modes as flight; leave Super Speed and Acrobatics alone.
    let super_obj = r.object(pointer(super_mode)?)?;
    let super_class = r.object(super_obj.class)?;
    if !super_class.name.contains("Flight") {
        return Ok((false, move_flags));
    }
    let super_on = move_flags & SUPER_MOVE_ON != 0;
    let on_super_mode = current_mode == super_mode && current_mode != normal_mode;
    Ok((super_on || on_super_mode, move_flags))
}

fn validate_supermove_binding<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Resolver<F>,
    input: usize,
) -> Result<(), String> {
    let bytes = r.guard.watch(add(input, 0x9c)?, 16)?;
    let (data, count) = array(&bytes, 512)?;
    let expected: Vec<u8> = "SupermoveDown | OnRelease SupermoveUp"
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut found = false;
    for index in 0..count {
        let row = r.guard.watch(add(data, index * 28)?, 28)?;
        if r.name(word(&row, 0))? != "GBA_TOGGLESUPERMOVE" {
            continue;
        }
        if found
            || word(&row, 0) != TOGGLE_SUPERMOVE_IDX
            || word(&row, 4) != 0
            || word(&row, 24) & 0x3f != 0
        {
            return Err("Native supermove binding ambiguous or unsupported".into());
        }
        let length = expected.len() / 2;
        if word(&row, 16) as usize != length || word(&row, 20) as usize != length {
            return Err("Native supermove command bounds changed".into());
        }
        if r.guard.watch(pointer(wide(&row, 8))?, expected.len())? != expected {
            return Err("Native supermove command changed".into());
        }
        found = true;
    }
    if found {
        Ok(())
    } else {
        Err("Native supermove binding missing".into())
    }
}

fn validate_supermove_script<F: FnMut(usize, usize) -> Result<Vec<u8>, String>>(
    r: &mut Resolver<F>,
    base: usize,
    function: usize,
    function_name: &str,
    down: bool,
    digest: &str,
) -> Result<(), String> {
    let metadata = r.guard.watch(add(function, 0x84)?, 0x88)?;
    let length = if down { 314 } else { 198 };
    if word(&metadata, 0) != 8
        || word(&metadata, 0x60) != 0x20202
        || short(&metadata, 0x72) != 0
        || short(&metadata, 0x74) != 0xffff
        || wide(&metadata, 0x80) != add(base, SCRIPT_EXEC)? as u64
        || word(&metadata, 0xc) as usize != length
        || word(&metadata, 0x10) as usize != length
    {
        return Err("Native supermove script function schema changed".into());
    }
    let script = pointer(wide(&metadata, 4))?;
    let mut bytes = r.guard.watch(script, length)?;
    let local = r.guard.ptr(add(function, 0x7c)?)?;
    r.path(
        local,
        &[
            ("dcCharPlayer", "ObjectProperty"),
            (function_name, "Function"),
            ("DCPlayerInput", "Class"),
            ("DCGame", "Package"),
        ],
    )?;
    let field = r.guard.watch(add(local, 0x64)?, 0x30)?;
    if wide(&field, 0) != 0
        || word(&field, 8) != 1
        || word(&field, 0xc) != 8
        || wide(&field, 0x10) != 0
        || word(&field, 0x2c) != 0
    {
        return Err("Native supermove local schema changed".into());
    }
    let locals: &[usize] = if down {
        &[17, 70, 86, 136, 168]
    } else {
        &[102, 154, 166]
    };
    for offset in locals {
        if pointer(wide(&bytes, *offset))? != local {
            return Err("Native supermove local identity changed".into());
        }
        bytes[*offset..*offset + 8].fill(0);
    }
    let refs: &[(usize, &[(&str, &str)])] = if down {
        &[
            (26, &[("DCCharacterPlayer", "Class"), ("DCGame", "Package")]),
            (
                36,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                46,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                56,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                107,
                &[
                    ("bIsInCharSelect", "BoolProperty"),
                    ("DCCharacter", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
            (
                156,
                &[
                    ("currentMoveMode", "ObjectProperty"),
                    ("DCCharacter", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
            (
                188,
                &[
                    ("ToggleMovementMode", "Function"),
                    ("DCCharacterPlayer", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
            (
                202,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                222,
                &[
                    ("ClearTimer", "Function"),
                    ("Actor", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                243,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                265,
                &[
                    ("kTargetingTapDelay", "FloatProperty"),
                    ("DCPlayerInput", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
            (
                291,
                &[
                    ("bUfoBoost", "BoolProperty"),
                    ("DCPlayerInput", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
            (
                302,
                &[
                    ("bUfoBoost", "BoolProperty"),
                    ("DCPlayerInput", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
        ]
    } else {
        &[
            (
                20,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                30,
                &[
                    ("ReturnValue", "BoolProperty"),
                    ("IsTimerActive", "Function"),
                    ("Actor", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                40,
                &[
                    ("IsTimerActive", "Function"),
                    ("Actor", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                61,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                81,
                &[
                    ("ClearTimer", "Function"),
                    ("Actor", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                111,
                &[("DCCharacterPlayer", "Class"), ("DCGame", "Package")],
            ),
            (
                121,
                &[
                    ("Outer", "ObjectProperty"),
                    ("Object", "Class"),
                    ("Core", "Package"),
                ],
            ),
            (
                131,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                141,
                &[
                    ("Pawn", "ObjectProperty"),
                    ("Controller", "Class"),
                    ("Engine", "Package"),
                ],
            ),
            (
                186,
                &[
                    ("ToggleMovementMode", "Function"),
                    ("DCCharacterPlayer", "Class"),
                    ("DCGame", "Package"),
                ],
            ),
        ]
    };
    for (offset, path) in refs {
        r.path(pointer(wide(&bytes, *offset))?, path)?;
        bytes[*offset..*offset + 8].fill(0);
    }
    let names: &[(usize, &str)] = if down {
        &[
            (5, "CameraOverridingInput"),
            (121, "InKeyboardMode"),
            (231, "OnSuperMoveHeld"),
            (275, "OnSuperMoveHeld"),
        ]
    } else {
        &[
            (5, "InKeyboardMode"),
            (49, "OnSuperMoveHeld"),
            (90, "OnSuperMoveHeld"),
        ]
    };
    for (offset, expected) in names {
        if word(&bytes, *offset + 4) != 0 || r.name(word(&bytes, *offset))? != *expected {
            return Err("Native supermove virtual function name changed".into());
        }
        bytes[*offset..*offset + 8].fill(0);
    }
    if format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err("Native supermove normalized script digest changed".into());
    }
    Ok(())
}

pub fn prepare(
    base: usize,
    context: &GameContext,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Plan, String> {
    if [context.session, context.world, context.pawn, context.owner].contains(&0) {
        return Err("Incomplete native movement context".into());
    }
    let mut r = Resolver::new(base, read)?;
    let engine = r.guard.ptr(add(base, 0x2161f00)?)?;
    r.class(engine, "GameEngine")?;
    let players = r.guard.watch(add(engine, 0x6b4)?, 16)?;
    let (players, count) = array(&players, 64)?;
    if count != 1 {
        return Err("Native movement local player ambiguity".into());
    }
    let local = r.guard.ptr(players)?;
    r.class(local, "DCLocalPlayer")?;
    if word(&r.guard.watch(add(local, 0x88)?, 4)?, 0) != 0 {
        return Err("Native movement controller ID changed".into());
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
        return Err("Native movement controlled owner/world changed".into());
    }
    r.object(pointer(context.world)?)?;
    let client = r.guard.ptr(add(pawn, 0x5c)?)?;
    let manager = r.guard.ptr(add(base, 0x2165190)?)?;
    if r.guard.ptr(add(manager, 0x94)?)? != client
        || word(&r.guard.watch(add(manager, 0x34)?, 4)?, 0) != 33
    {
        return Err("Native movement gameplay manager changed".into());
    }
    let viewport = r.guard.ptr(add(engine, 0x6c4)?)?;
    if r.guard.ptr(add(local, 0x8c)?)? != viewport {
        return Err("Native movement viewport owner changed".into());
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
                return Err("Ambiguous native movement interaction".into());
            }
        }
    }
    let interaction = interaction.ok_or("Native movement interaction missing")?;
    let vtable = r.guard.ptr(interaction)?;
    if vtable != add(base, INTERACTION_VTABLE)?
        || r.guard.ptr(add(vtable, 0x238)?)? != add(base, AXIS)?
    {
        return Err("Native movement interaction dispatcher changed".into());
    }
    let input = r.guard.ptr(add(controller, 0x618)?)?;
    if r.class(input, "DCPlayerInput")?.outer != controller {
        return Err("Native movement input owner changed".into());
    }
    let interactions = r.guard.watch(add(controller, 0x654)?, 16)?;
    let (interactions, count) = array(&interactions, 64)?;
    if count != 1 || r.guard.ptr(interactions)? != input {
        return Err("Native movement controller interaction route changed".into());
    }
    if wide(&r.guard.watch(add(input, 0x74)?, 8)?, 0) != 0 {
        return Err("Native movement axis delegate is bound".into());
    }
    let cinematic = word(&r.guard.watch(add(controller, 0x4c0)?, 4)?, 0);
    let lock_counter = word(&r.guard.watch(add(pawn, 0x720)?, 4)?, 0);
    let locks = word(&r.guard.watch(add(pawn, 0x564)?, 4)?, 0);
    check_gameplay_locks("Native movement", cinematic, lock_counter, locks, None)?;
    let (flight_active, _) = flight_mode_active(&mut r, pawn)?;
    let (left_x_key, left_y_key) = bindings(&mut r, input)?;
    let prepared = Instant::now();
    r.guard.stable()?;
    Ok(Plan {
        base,
        prepared,
        started: r.guard.started,
        reads: r.guard.calls,
        bytes: r.guard.bytes,
        watched: r.guard.watched,
        interaction,
        controller,
        pawn,
        left_x_key,
        left_y_key,
        flight_active,
        _thread_local: PhantomData,
    })
}

/// Resolves the original `GBA_TOGGLESUPERMOVE` (`SupermoveDown` / `SupermoveUp`)
/// pair strictly when the controlled character is currently in a Flight mode.
pub fn prepare_exit_flight(
    base: usize,
    context: &GameContext,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<ExitFlightPlan, String> {
    if [context.session, context.world, context.pawn, context.owner].contains(&0) {
        return Err("Incomplete native exit-flight context".into());
    }
    let mut r = Resolver::new(base, read)?;
    let engine = r.guard.ptr(add(base, 0x2161f00)?)?;
    r.class(engine, "GameEngine")?;
    let players = r.guard.watch(add(engine, 0x6b4)?, 16)?;
    let (players, count) = array(&players, 64)?;
    if count != 1 {
        return Err("Native exit-flight local player ambiguity".into());
    }
    let local = r.guard.ptr(players)?;
    r.class(local, "DCLocalPlayer")?;
    if word(&r.guard.watch(add(local, 0x88)?, 4)?, 0) != 0 {
        return Err("Native exit-flight controller ID changed".into());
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
        return Err("Native exit-flight controlled owner/world changed".into());
    }
    r.object(pointer(context.world)?)?;
    let client = r.guard.ptr(add(pawn, 0x5c)?)?;
    let manager = r.guard.ptr(add(base, 0x2165190)?)?;
    if r.guard.ptr(add(manager, 0x94)?)? != client
        || word(&r.guard.watch(add(manager, 0x34)?, 4)?, 0) != 33
    {
        return Err("Native exit-flight gameplay manager changed".into());
    }
    let input = r.guard.ptr(add(controller, 0x618)?)?;
    let input_obj = r.class(input, "DCPlayerInput")?;
    if input_obj.outer != controller {
        return Err("Native exit-flight input owner changed".into());
    }
    let cinematic = word(&r.guard.watch(add(controller, 0x4c0)?, 4)?, 0);
    let lock_counter = word(&r.guard.watch(add(pawn, 0x720)?, 4)?, 0);
    let locks = word(&r.guard.watch(add(pawn, 0x564)?, 4)?, 0);
    check_gameplay_locks("Native exit-flight", cinematic, lock_counter, locks, None)?;
    let (in_flight, move_flags) = flight_mode_active(&mut r, pawn)?;
    if !in_flight {
        return Err("Already in normal movement mode".into());
    }
    if move_flags & ALLOW_MOVE_MODE_CHANGE == 0 {
        return Err("Native movement mode change not allowed".into());
    }
    if move_flags & IS_IN_CHAR_SELECT != 0 {
        return Err("Character select active; cannot exit flight mode".into());
    }
    validate_supermove_binding(&mut r, input)?;
    let [down, up] = r.functions(input_obj.class, ["SupermoveDown", "SupermoveUp"])?;
    validate_supermove_script(
        &mut r,
        base,
        down,
        "SupermoveDown",
        true,
        SUPERMOVE_DOWN_DIGEST,
    )?;
    validate_supermove_script(&mut r, base, up, "SupermoveUp", false, SUPERMOVE_UP_DIGEST)?;
    let prepared = Instant::now();
    r.guard.stable()?;
    Ok(ExitFlightPlan {
        base,
        prepared,
        started: r.guard.started,
        reads: r.guard.calls,
        bytes: r.guard.bytes,
        watched: r.guard.watched,
        input,
        down,
        up,
        _thread_local: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correction_rotates_input_but_preserves_real_anchor_guards() {
        let addresses = Addresses {
            interaction: 0,
            axis: 0,
            controller: 0x40000,
            pawn: 0x50000,
            left_x_key: 0,
            left_y_key: 0,
            _thread_local: PhantomData,
        };
        let corrected = |target| {
            addresses.compute_steering(target, 35., i16::MIN, |address, size| {
                match (address, size) {
                    (0x500d0, 12) => Ok(vec![0; 12]),
                    (0x400e0, 4) => Ok(vec![0; 4]),
                    _ => Err("unexpected read".into()),
                }
            })
        };
        assert!(
            matches!(corrected([300.,0.,0.]), Ok(Steering::Move { forward, distance, .. }) if forward < -0.99 && distance == 300.)
        );
        assert!(matches!(
            corrected([30., 0., 0.]),
            Ok(Steering::Arrived { .. })
        ));
        assert!(corrected([2501., 0., 0.]).is_err());
        assert!(corrected([300., 0., 401.]).is_err());
    }

    #[test]
    fn steering_handles_cardinal_yaws_arrival_and_bounds() {
        // Yaw 0 faces +X: target at (+200, 0) is pure forward.
        match steer_toward([0.0, 0.0, 0.0], 0, [200.0, 0.0, 0.0], 35.0).unwrap() {
            Steering::Move {
                forward,
                strafe,
                distance,
            } => {
                assert!((forward - 1.0).abs() < 1e-4);
                assert!(strafe.abs() < 1e-4);
                assert!((distance - 200.0).abs() < 1e-3);
            }
            other => panic!("unexpected {other:?}"),
        }
        // Yaw 0 faces +X: target at (0, +200) is pure right strafe (+1.0).
        match steer_toward([0.0, 0.0, 0.0], 0, [0.0, 200.0, 0.0], 35.0).unwrap() {
            Steering::Move {
                forward, strafe, ..
            } => {
                assert!(forward.abs() < 1e-4);
                assert!((strafe - 1.0).abs() < 1e-4);
            }
            other => panic!("unexpected {other:?}"),
        }
        // Yaw +16384 (+90 deg) faces +Y: target at (0, +200) is pure forward.
        match steer_toward([0.0, 0.0, 0.0], 16384, [0.0, 200.0, 0.0], 35.0).unwrap() {
            Steering::Move {
                forward, strafe, ..
            } => {
                assert!((forward - 1.0).abs() < 1e-4);
                assert!(strafe.abs() < 1e-4);
            }
            other => panic!("unexpected {other:?}"),
        }
        // Within arrival radius -> Arrived.
        assert!(matches!(
            steer_toward([0.0, 0.0, 0.0], 0, [20.0, 10.0, 0.0], 35.0).unwrap(),
            Steering::Arrived { .. }
        ));
        // Too far or different floor -> refused.
        assert!(steer_toward([0.0, 0.0, 0.0], 0, [3000.0, 0.0, 0.0], 35.0).is_err());
        assert!(steer_toward([0.0, 0.0, 0.0], 0, [200.0, 0.0, 500.0], 35.0).is_err());
    }

    #[test]
    fn flight_mode_detects_flight_and_ignores_ground_and_super_speed() {
        use std::collections::HashMap;
        const TEST_BASE: usize = 0x1000_0000;
        const TEST_NAMES: usize = 0x2000_0000;
        const TEST_OBJECTS: usize = 0x2100_0000;
        const TEST_PAWN: usize = 0x3000_0000;
        let build = |mode_class: &str, flags_560: u32, current_is_super: bool| {
            let mut mem: HashMap<usize, u8> = HashMap::new();
            let put = |m: &mut HashMap<usize, u8>, addr: usize, data: &[u8]| {
                for (i, b) in data.iter().enumerate() {
                    m.insert(addr + i, *b);
                }
            };
            let names = [
                "None",
                "ByteProperty",
                "IntProperty",
                mode_class,
                "FlightSuper",
                "FlightRun",
            ];
            put(
                &mut mem,
                TEST_BASE + 0x2177c50,
                &(TEST_NAMES as u64).to_le_bytes(),
            );
            put(
                &mut mem,
                TEST_BASE + 0x2177c58,
                &(names.len() as u32).to_le_bytes(),
            );
            put(
                &mut mem,
                TEST_BASE + 0x2177c5c,
                &(names.len() as u32).to_le_bytes(),
            );
            for (i, name) in names.iter().enumerate() {
                let entry = 0x2200_0000 + i * 0x100;
                put(&mut mem, TEST_NAMES + i * 8, &(entry as u64).to_le_bytes());
                let mut bytes = vec![0u8; 0x14];
                bytes.extend_from_slice(name.as_bytes());
                bytes.push(0);
                put(&mut mem, entry, &bytes);
            }
            let objs = [
                (0x4000_0000usize, 3u32, 0x4000_0000usize), // class obj (self-ref class)
                (0x4000_1000usize, 4u32, 0x4000_0000usize), // super mode obj
                (0x4000_2000usize, 5u32, 0x4000_0000usize), // normal mode obj
            ];
            put(
                &mut mem,
                TEST_BASE + 0x2177cd8,
                &(TEST_OBJECTS as u64).to_le_bytes(),
            );
            put(
                &mut mem,
                TEST_BASE + 0x2177ce0,
                &(objs.len() as u32).to_le_bytes(),
            );
            put(
                &mut mem,
                TEST_BASE + 0x2177ce4,
                &(objs.len() as u32).to_le_bytes(),
            );
            for (idx, (addr, name_idx, cls)) in objs.iter().enumerate() {
                put(
                    &mut mem,
                    TEST_OBJECTS + idx * 8,
                    &(*addr as u64).to_le_bytes(),
                );
                let mut obj = vec![0u8; 0x54];
                obj[8..12].copy_from_slice(&(idx as u32).to_le_bytes());
                obj[0x44..0x48].copy_from_slice(&name_idx.to_le_bytes());
                obj[0x4c..0x54].copy_from_slice(&(*cls as u64).to_le_bytes());
                put(&mut mem, *addr, &obj);
            }
            put(&mut mem, TEST_PAWN + 0x560, &flags_560.to_le_bytes());
            put(
                &mut mem,
                TEST_PAWN + SUPER_MOVE_MODE_OFF,
                &(0x4000_1000u64).to_le_bytes(),
            );
            put(
                &mut mem,
                TEST_PAWN + NORMAL_MOVE_MODE_OFF,
                &(0x4000_2000u64).to_le_bytes(),
            );
            let cur = if current_is_super {
                0x4000_1000u64
            } else {
                0x4000_2000u64
            };
            put(
                &mut mem,
                TEST_PAWN + CURRENT_MOVE_MODE_OFF,
                &cur.to_le_bytes(),
            );
            mem
        };
        let check = |mode_class: &str, flags: u32, is_super: bool| {
            let mem = build(mode_class, flags, is_super);
            let mut r = Resolver::new(TEST_BASE, |addr, len| {
                Ok((0..len)
                    .map(|i| *mem.get(&(addr + i)).unwrap_or(&0))
                    .collect())
            })
            .unwrap();
            flight_mode_active(&mut r, TEST_PAWN).unwrap().0
        };
        // Normal running on a Flight character.
        assert!(!check(
            "DCMovementModeDiscFlight",
            ALLOW_MOVE_MODE_CHANGE,
            false
        ));
        // Flying via bSuperMoveOn flag.
        assert!(check(
            "DCMovementModeDiscFlight",
            ALLOW_MOVE_MODE_CHANGE | SUPER_MOVE_ON,
            false
        ));
        // Flying via currentMoveMode == superMoveMode.
        assert!(check(
            "DCMovementModeDiscFlight",
            ALLOW_MOVE_MODE_CHANGE,
            true
        ));
        // Standard Flight class.
        assert!(check("DCMovementModeFlight", SUPER_MOVE_ON, true));
        // Non-flight movement powers (Super Speed / Acrobatics) are left alone.
        assert!(!check("DCMovementModeSuperSpeed", SUPER_MOVE_ON, true));
        assert!(!check("DCMovementModeAcrobat", SUPER_MOVE_ON, true));
    }
}

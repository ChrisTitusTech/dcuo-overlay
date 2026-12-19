//! Exact-build, read-only resolution of the original keyboard movement axes
//! (`keyBaseY` and `keyStrafe`) and live
//! camera-relative steering toward a camp anchor.
use super::*;

const AXIS: usize = 0x5daf80;
const INTERACTION_VTABLE: usize = 0x1cde3d8;
const MAX_RETURN_DISTANCE: f64 = 2500.0;
const MAX_RETURN_VERTICAL_DELTA: f64 = 400.0;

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
    _thread_local: PhantomData<Rc<()>>,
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
    let locks = word(&r.guard.watch(add(pawn, 0x564)?, 4)?, 0);
    if cinematic & (0x20000 | 0x04000000) != 0
        || word(&r.guard.watch(add(pawn, 0x720)?, 4)?, 0) != 0
        || locks & (0x4000 | 0x10000 | 0x20000 | 0x80000 | 0x800000 | 0x2000000 | 0x4000000) != 0
    {
        return Err("Native movement gameplay locked".into());
    }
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
}

//! Read-only, same-callback proof of native input quiescence and readiness.
//! Caller must separately prove previous-host retirement and a top-level boundary.
use super::*;
use crate::native_bridge_protocol::RecoveryScope;

/// No permission or addresses survive this synchronous observation.
pub fn verify(
    base: usize,
    context: &GameContext,
    scope: &RecoveryScope,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    scope.validate()?;
    let slots = match scope {
        RecoveryScope::Noncombat => &[][..],
        RecoveryScope::Combat(slots) => slots.as_slice(),
    };
    let pawn = pointer(context.pawn)?;
    let clock = add(pointer(context.world)?, 0x4e8)?;
    // Nested resolvers retain their own limits, while this guard supplies one
    // nonrenewable deadline and aggregate read/byte budget across all of them.
    let mut guard = Guard::new(read);
    let mut observed = HashMap::<(usize, usize), Vec<u8>>::new();
    let mut coherent = |address, size| {
        let bytes = guard.get(address, size)?;
        // The ability parser brackets world time independently. Equality on its
        // advancing clock would reject ordinary ticks; every other byte is fixed.
        if address != clock || size != 4 {
            if let Some(previous) = observed.get(&(address, size)) {
                if previous != &bytes {
                    return Err("Native recovery context changed during observation".into());
                }
            } else {
                observed.insert((address, size), bytes.clone());
            }
        }
        Ok(bytes)
    };
    // One exact event plan establishes the current owner/controller/input route.
    // Recovery invokes no events; later dispatch resolves its own slot ABI anew.
    // Do not repeat the same object-tree walk for each released-state bit.
    // The static input route exists independently of the equipped tray.
    let route = slots.first().copied().unwrap_or(Slot::Two);
    let plan = prepare_call(base, context, route, &mut coherent)?;
    for slot in [Slot::Two, Slot::Three] {
        let held = coherent(add(pawn, 0xbb8 + usize::from(slot.number() + 19) * 4)?, 4)?;
        if word(&held, 0) & 1 != 0 {
            return Err("Native recovery ability held-input state did not clear".into());
        }
    }
    let controller = pointer(wide(&coherent(add(pawn, 0x2a0)?, 8)?, 0))?;
    let input = plan.input;
    let health = coherent(add(pawn, 0x5f4)?, 8)?;
    let maximum = f32::from_bits(word(&health, 0));
    let current = f32::from_bits(word(&health, 4));
    if !maximum.is_finite() || !current.is_finite() || current <= 0.0 || current > maximum {
        return Err("Native recovery player health unavailable".into());
    }
    let cinematic = word(&coherent(add(controller, 0x4c0)?, 4)?, 0);
    let locks = word(&coherent(add(pawn, 0x564)?, 4)?, 0);
    let manager = pointer(wide(&coherent(add(base, 0x2165190)?, 8)?, 0))?;
    if cinematic & (0x20000 | 0x04000000) != 0
        || locks & (0x4000 | 0x10000 | 0x20000 | 0x80000 | 0x800000 | 0x2000000 | 0x4000000) != 0
        || word(&coherent(add(pawn, 0x720)?, 4)?, 0) != 0
        || word(&coherent(add(manager, 0x34)?, 4)?, 0) != 33
    {
        return Err("Native recovery gameplay locked".into());
    }
    let queue = coherent(add(pawn, 0x1120)?, 8)?;
    let last_input = coherent(add(input, 0x2ba)?, 1)?;
    quiescent(&queue, &last_input)?;
    let capture = match scope {
        RecoveryScope::Noncombat => {
            crate::combat_abilities::capture_gameplay(base, pawn, controller, &mut coherent)?
        }
        RecoveryScope::Combat(_) => {
            crate::combat_abilities::capture(base, pawn, controller, &mut coherent)?
        }
    };
    ready(&capture, slots)?;
    // Revalidate the union, including held bits, queue, input mode and ability
    // readiness, after the event plan and ability capture complete. This union includes
    // every byte read by the event resolver, so a separate plan reread would
    // only spend the shared budget proving the same identities again.
    // No native calls occur.
    for ((address, size), expected) in observed {
        if guard.get(address, size)? != expected {
            return Err("Native recovery proof changed before completion".into());
        }
    }
    Ok(())
}

// Exact-build native ActivateInputEvent queue indices and the original
// ActivateSuperAbility/DeactivateSuperAbility last-input byte. Sentinel indices
// prove an empty queue; no attempt is made to drain or repair it.
fn quiescent(queue: &[u8], last_input: &[u8]) -> Result<(), String> {
    if queue.len() != 8
        || last_input.len() != 1
        || word(queue, 0) != u32::MAX
        || word(queue, 4) != u32::MAX
        || last_input[0] != 0
    {
        return Err("Native recovery input queue is not quiescent".into());
    }
    Ok(())
}

fn ready(capture: &crate::combat_abilities::Capture, slots: &[Slot]) -> Result<(), String> {
    if capture.chat_open || capture.ui_mode != 0 || !capture.input_window || !capture.combo_idle {
        return Err("Native recovery chat, UI or combo state unavailable".into());
    }
    for slot in slots {
        let number = slot.number();
        let expected = match slot {
            Slot::Two => "Birds' Blitz",
            Slot::Three => "Gravity Well",
        };
        let mut matches = capture
            .abilities
            .iter()
            .filter(|ability| ability.slot == number);
        let ability = matches
            .next()
            .ok_or("Native recovery enabled ability unavailable")?;
        if matches.next().is_some()
            || capture.errors.iter().any(|(slot, _)| *slot == number)
            || ability.id == 0
            || ability.name != expected
            || ability.cooldown_ms != Some(0)
            || ability.power_enough != Some(true)
        {
            return Err("Native recovery enabled ability is not ready".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat_abilities::{Ability, Capture};
    fn capture() -> Capture {
        Capture {
            abilities: [(2, "Birds' Blitz"), (3, "Gravity Well")]
                .into_iter()
                .map(|(slot, name)| Ability {
                    slot,
                    id: u32::from(slot),
                    name: name.into(),
                    cooldown_ms: Some(0),
                    range_units: 100.0,
                    power_cost: Some(1),
                    supercharge_cost: 0,
                    power_enough: Some(true),
                })
                .collect(),
            errors: vec![],
            chat_open: false,
            ui_mode: 0,
            input_window: true,
            combo_idle: true,
        }
    }
    #[test]
    fn requires_both_empty_queue_indices_and_cleared_last_input() {
        let empty = [255; 8];
        assert!(quiescent(&empty, &[0]).is_ok());
        for index in 0..8 {
            let mut queued = empty;
            queued[index] = 0;
            assert!(quiescent(&queued, &[0]).is_err());
        }
        for input in [1, 21, 22, 45, 255] {
            assert!(quiescent(&empty, &[input]).is_err());
        }
        assert!(quiescent(&empty[..7], &[0]).is_err());
        assert!(quiescent(&empty, &[]).is_err());
    }
    #[test]
    fn aggregate_guard_never_renews_nested_budgets() {
        let mut guard = Guard::new(|_, size| Ok(vec![0; size]));
        guard.calls = MAX_READS - 1;
        assert!(guard.get(0x10000, 1).is_ok());
        assert!(guard.get(0x10000, 1).is_err());
        let mut guard = Guard::new(|_, size| Ok(vec![0; size]));
        guard.bytes = MAX_BYTES - 1;
        assert!(guard.get(0x10000, 1).is_ok());
        assert!(guard.get(0x10000, 1).is_err());
        let mut guard = Guard::new(|_, size| Ok(vec![0; size]));
        guard.started = Instant::now() - LIMIT - Duration::from_millis(1);
        assert!(guard.get(0x10000, 1).is_err());
    }
    #[test]
    fn requires_known_exact_enabled_slot_readiness() {
        let slots = [Slot::Two, Slot::Three];
        assert!(ready(&capture(), &slots).is_ok());
        for case in 0..10 {
            let mut c = capture();
            match case {
                0 => c.abilities[0].cooldown_ms = None,
                1 => c.abilities[0].cooldown_ms = Some(1),
                2 => c.abilities[0].power_enough = None,
                3 => c.abilities[0].power_enough = Some(false),
                4 => c.abilities[0].name.push('x'),
                5 => c.abilities[0].id = 0,
                6 => c.errors.push((2, "unavailable".into())),
                7 => {
                    c.abilities.remove(0);
                }
                8 => c.abilities.push(c.abilities[0].clone()),
                _ => c.abilities[1].cooldown_ms = Some(5),
            }
            assert!(ready(&c, &slots).is_err(), "case {case}");
        }
        let mut c = capture();
        c.abilities[1].cooldown_ms = None;
        assert!(ready(&c, &[Slot::Two]).is_ok());
    }
    #[test]
    fn requires_all_gameplay_capture_guards() {
        for case in 0..4 {
            let mut c = capture();
            match case {
                0 => c.chat_open = true,
                1 => c.ui_mode = 1,
                2 => c.input_window = false,
                _ => c.combo_idle = false,
            }
            assert!(ready(&c, &[Slot::Two]).is_err());
            assert!(ready(&c, &[]).is_err());
        }
    }
}

//! Exact-schema pawn-list capture. Flags retain their reflected meaning only.
use std::collections::HashSet;

const LIMIT: usize = 512;
#[derive(Clone, Copy, Debug)]
pub struct Context {
    pub world: usize,
    pub player: usize,
    pub objects: usize,
    pub object_count: usize,
}
#[derive(Debug)]
pub struct Capture {
    pub records: Vec<Record>,
    pub visited: usize,
    pub complete: bool,
    pub truncated: bool,
}
#[derive(Debug)]
pub struct Record {
    pub actor: usize,
    pub index: u32,
    pub class: usize,
    pub client_entity: usize,
    pub entity_id: u64,
    pub position: [f32; 3],
    pub max_health: f32,
    pub health: f32,
    pub npc: bool,
    pub dead: bool,
    pub attacking: bool,
    pub name: Option<String>,
}
fn pointer(value: u64) -> Result<usize, String> {
    if !(0x10000..=0x0000_7fff_ffff_ffff).contains(&value) {
        return Err("Invalid combat pointer".into());
    }
    usize::try_from(value).map_err(|_| "Combat pointer exceeds host".into())
}
fn add(base: usize, offset: usize) -> Result<usize, String> {
    base.checked_add(offset)
        .ok_or_else(|| "Combat address overflow".into())
}
fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn wide(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}
fn exact(
    read: &mut impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
    address: usize,
    size: usize,
) -> Result<Vec<u8>, String> {
    add(address, size)?;
    let bytes = read(address, size)?;
    if bytes.len() != size {
        return Err("Partial combat read".into());
    }
    Ok(bytes)
}
fn flags(bytes: &[u8]) -> [u32; 5] {
    [
        word(bytes, 0x78) & 0x10400,
        word(bytes, 0x80) & 8,
        word(bytes, 0x560) & 0x100000,
        word(bytes, 0x564) & 0x20000,
        word(bytes, 0x568) & 0x42,
    ]
}
fn identity(bytes: &[u8]) -> Vec<u8> {
    [&bytes[8..12], &bytes[0x3c..0x54]].concat()
}
/// The callback must validate all character field schemas for the supplied class.
/// The caller owns the exact-build gate, read deadline and session/owner checks.
pub fn capture(
    context: Context,
    mut read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
    mut character_schema: impl FnMut(usize) -> Result<bool, String>,
) -> Result<Capture, String> {
    for address in [context.world, context.player, context.objects] {
        pointer(address as u64)?;
    }
    if !(1..=250_000).contains(&context.object_count) {
        return Err("Combat object count outside bounds".into());
    }
    let head_address = add(context.world, 0x5c8)?;
    let head = exact(&mut read, head_address, 8)?;
    let mut next = wide(&head, 0);
    let mut seen = HashSet::new();
    let mut proofs = Vec::new();
    let mut records = Vec::new();
    let mut partial = false;
    while next != 0 && seen.len() < LIMIT {
        let actor = pointer(next)?;
        if !seen.insert(actor) {
            return Err("Cyclic combat pawn list".into());
        }
        let header = exact(&mut read, actor, 0x54)?;
        let index = word(&header, 8);
        if index as usize >= context.object_count {
            return Err("Combat actor index outside table".into());
        }
        let slot_address = add(context.objects, index as usize * 8)?;
        let slot = exact(&mut read, slot_address, 8)?;
        if wide(&slot, 0) != actor as u64 {
            return Err("Combat actor table mismatch".into());
        }
        let class = pointer(wide(&header, 0x4c))?;
        let world = exact(&mut read, add(actor, 0x164)?, 8)?;
        if wide(&world, 0) != context.world as u64 {
            return Err("Combat actor world mismatch".into());
        }
        let link = exact(&mut read, add(actor, 0x2a8)?, 8)?;
        next = wide(&link, 0);
        if next != 0 {
            pointer(next)?;
        }
        let mut entity_proof = None;
        let mut flag_proof = None;
        if character_schema(class)? {
            let bytes = exact(&mut read, actor, 0x600)?;
            if identity(&bytes) != identity(&header)
                || wide(&bytes, 0x164) != context.world as u64
                || wide(&bytes, 0x2a8) != next
            {
                return Err("Combat actor changed during read".into());
            }
            entity_proof = Some(bytes[0x5c..0x70].to_vec());
            flag_proof = Some(flags(&bytes));
            let unavailable =
                word(&bytes, 0x78) & (0x400 | 0x10000) != 0 || word(&bytes, 0x80) & 8 != 0;
            let client_value = wide(&bytes, 0x5c);
            let entity_id = wide(&bytes, 0x68);
            if !unavailable {
                if client_value != 0 {
                    pointer(client_value)?;
                }
                if client_value == 0 || entity_id == 0 {
                    partial = true;
                } else {
                    let client_entity = pointer(client_value)?;
                    let position =
                        [0xd0, 0xd4, 0xd8].map(|offset| f32::from_bits(word(&bytes, offset)));
                    let max_health = f32::from_bits(word(&bytes, 0x5f4));
                    let health = f32::from_bits(word(&bytes, 0x5f8));
                    if position
                        .iter()
                        .any(|v| !v.is_finite() || v.abs() > 100_000_000.0)
                        || !max_health.is_finite()
                        || max_health <= 0.0
                        || !health.is_finite()
                        || health < 0.0
                        || health > max_health
                    {
                        return Err("Invalid combat numeric fields".into());
                    }
                    if actor != context.player {
                        records.push(Record {
                            actor,
                            index,
                            class,
                            client_entity,
                            entity_id,
                            position,
                            max_health,
                            health,
                            npc: word(&bytes, 0x568) & 2 != 0,
                            dead: word(&bytes, 0x564) & 0x20000 != 0
                                || word(&bytes, 0x568) & 0x40 != 0,
                            attacking: word(&bytes, 0x560) & 0x100000 != 0,
                            name: None,
                        });
                    }
                }
            }
        }
        proofs.push((
            actor,
            identity(&header),
            slot_address,
            slot,
            world,
            link,
            entity_proof,
            flag_proof,
        ));
    }
    if next != 0 && seen.contains(&pointer(next)?) {
        return Err("Cyclic combat pawn list".into());
    }
    for (actor, header, slot_address, slot, world, link, entity, expected_flags) in proofs {
        if identity(&exact(&mut read, actor, 0x54)?) != header
            || exact(&mut read, slot_address, 8)? != slot
            || exact(&mut read, add(actor, 0x164)?, 8)? != world
            || exact(&mut read, add(actor, 0x2a8)?, 8)? != link
            || entity.is_some_and(|expected| {
                exact(&mut read, actor + 0x5c, 0x14).map_or(true, |actual| actual != expected)
            })
        {
            return Err("Combat pawn list changed during capture".into());
        }
        if let Some(expected) = expected_flags {
            let actual = exact(&mut read, actor, 0x56c)?;
            if flags(&actual) != expected {
                // Combat state can change independently for each actor. Omit
                // that actor rather than invalidating other stable records.
                records.retain(|record| record.actor != actor);
                partial = true;
            }
        }
    }
    if exact(&mut read, head_address, 8)? != head {
        return Err("Combat pawn head changed".into());
    }
    Ok(Capture {
        records,
        visited: seen.len(),
        complete: next == 0 && !partial,
        truncated: next != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(count: usize) -> (Context, Vec<u8>) {
        let mut bytes = vec![0; 0x10000 + count * 0x1000];
        let context = Context {
            world: 0x10000,
            player: 0x11000,
            objects: 0x12000,
            object_count: count.max(1),
        };
        let put = |bytes: &mut [u8], address: usize, value: u64| {
            bytes[address - 0x10000..address - 0x10000 + 8].copy_from_slice(&value.to_le_bytes())
        };
        if count > 0 {
            put(&mut bytes, context.world + 0x5c8, 0x20000);
        }
        for i in 0..count {
            let actor = 0x20000 + i * 0x1000;
            put(&mut bytes, context.objects + i * 8, actor as u64);
            put(&mut bytes, actor + 8, i as u64);
            put(&mut bytes, actor + 0x4c, 0x14000);
            put(&mut bytes, actor + 0x164, context.world as u64);
            if i + 1 < count {
                put(&mut bytes, actor + 0x2a8, (actor + 0x1000) as u64);
            }
        }
        (context, bytes)
    }
    fn read(bytes: &[u8], address: usize, size: usize) -> Result<Vec<u8>, String> {
        bytes
            .get(address - 0x10000..address - 0x10000 + size)
            .map(|v| v.to_vec())
            .ok_or_else(|| "Unreadable".into())
    }
    fn character_fixture(count: usize) -> (Context, Vec<u8>) {
        let (context, mut bytes) = fixture(count);
        for i in 0..count {
            let offset = 0x10000 + i * 0x1000;
            bytes[offset + 0x5c..offset + 0x64]
                .copy_from_slice(&(0x15000u64 + i as u64 * 0x1000).to_le_bytes());
            bytes[offset + 0x68..offset + 0x70].copy_from_slice(&(7u64 + i as u64).to_le_bytes());
            bytes[offset + 0x5f4..offset + 0x5f8].copy_from_slice(&100f32.to_le_bytes());
            bytes[offset + 0x5f8..offset + 0x5fc].copy_from_slice(&50f32.to_le_bytes());
            bytes[offset + 0x568..offset + 0x56c].copy_from_slice(&2u32.to_le_bytes());
        }
        (context, bytes)
    }
    #[test]
    fn empty_and_unsupported_list() {
        for count in [0, 2] {
            let (context, bytes) = fixture(count);
            let result = capture(context, |a, s| read(&bytes, a, s), |_| Ok(false)).unwrap();
            assert_eq!(result.visited, count);
            assert!(result.complete);
            assert!(result.records.is_empty());
        }
    }
    #[test]
    fn bounds_and_cycles() {
        let (context, mut bytes) = fixture(513);
        let result = capture(context, |a, s| read(&bytes, a, s), |_| Ok(false)).unwrap();
        assert!(result.truncated);
        assert_eq!(result.visited, 512);
        bytes[0x10000 + 0x2a8..0x10000 + 0x2b0].copy_from_slice(&0x20000u64.to_le_bytes());
        assert!(capture(context, |a, s| read(&bytes, a, s), |_| Ok(false)).is_err());
    }
    #[test]
    fn changed_link_table_and_partial_reads_fail() {
        for change in [0x202a8, 0x12000] {
            let (context, bytes) = fixture(2);
            let mut calls = 0;
            assert!(
                capture(
                    context,
                    |a, s| {
                        let mut value = read(&bytes, a, s)?;
                        if a == change {
                            calls += 1;
                            if calls > 1 {
                                value[0] ^= 1;
                            }
                        }
                        Ok(value)
                    },
                    |_| Ok(false)
                )
                .is_err()
            );
        }
        let (context, bytes) = fixture(1);
        assert!(
            capture(
                context,
                |a, s| {
                    let mut v = read(&bytes, a, s)?;
                    v.pop();
                    Ok(v)
                },
                |_| Ok(false)
            )
            .is_err()
        );
    }
    #[test]
    fn character_fields_and_invalid_values() {
        let (context, mut bytes) = fixture(1);
        bytes[0x1005c..0x10064].copy_from_slice(&0x15000u64.to_le_bytes());
        bytes[0x10068..0x10070].copy_from_slice(&7u64.to_le_bytes());
        bytes[0x105f4..0x105f8].copy_from_slice(&100f32.to_le_bytes());
        bytes[0x105f8..0x105fc].copy_from_slice(&50f32.to_le_bytes());
        let result = capture(context, |a, s| read(&bytes, a, s), |_| Ok(true)).unwrap();
        assert_eq!(result.records[0].health, 50.0);
        bytes[0x100d0..0x100d4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(capture(context, |a, s| read(&bytes, a, s), |_| Ok(true)).is_err());
    }
    #[test]
    fn hidden_uninitialized_and_flag_changes() {
        let (context, mut bytes) = fixture(2);
        // First pawn has no native entity and invalid default numeric fields.
        bytes[0x10078..0x1007c].copy_from_slice(&0x400u32.to_le_bytes());
        let second = 0x11000;
        bytes[second + 0x5c..second + 0x64].copy_from_slice(&0x15000u64.to_le_bytes());
        bytes[second + 0x68..second + 0x70].copy_from_slice(&8u64.to_le_bytes());
        bytes[second + 0x5f4..second + 0x5f8].copy_from_slice(&100f32.to_le_bytes());
        bytes[second + 0x5f8..second + 0x5fc].copy_from_slice(&50f32.to_le_bytes());
        let result = capture(context, |a, s| read(&bytes, a, s), |_| Ok(true)).unwrap();
        assert!(result.complete);
        assert_eq!(result.records.len(), 1);
        bytes[0x10078..0x1007c].fill(0);
        let result = capture(context, |a, s| read(&bytes, a, s), |_| Ok(true)).unwrap();
        assert!(!result.complete);
        assert!(!result.truncated);
        assert_eq!(result.records.len(), 1);
        let result = capture(
            context,
            |a, s| {
                let mut value = read(&bytes, a, s)?;
                if a == 0x20000 && s == 0x56c {
                    value[0x568] ^= 2;
                }
                Ok(value)
            },
            |_| Ok(true),
        )
        .unwrap();
        assert!(!result.complete);
        assert_eq!(result.records.len(), 1);
        assert_eq!(result.records[0].actor, 0x21000);
        bytes[0x1005c..0x10064].copy_from_slice(&1u64.to_le_bytes());
        assert!(capture(context, |a, s| read(&bytes, a, s), |_| Ok(true)).is_err());
    }
    #[test]
    fn changed_flags_exclude_only_the_changed_actor() {
        for changed_actor in [0x20000, 0x21000] {
            for (offset, bit) in [(0x79, 4), (0x80, 8), (0x562, 0x10), (0x566, 2), (0x568, 2)] {
                let (context, bytes) = character_fixture(2);
                let result = capture(
                    context,
                    |a, s| {
                        let mut value = read(&bytes, a, s)?;
                        if a == changed_actor && s == 0x56c {
                            value[offset] ^= bit;
                        }
                        Ok(value)
                    },
                    |_| Ok(true),
                )
                .unwrap();
                assert!(!result.complete);
                assert!(!result.truncated);
                assert_eq!(result.visited, 2);
                assert_eq!(result.records.len(), 1);
                assert_ne!(result.records[0].actor, changed_actor);
                assert!(result.records[0].npc);
                assert_eq!(result.records[0].health, 50.0);
            }
        }
    }
    #[test]
    fn identity_membership_and_reproof_read_errors_remain_hard_failures() {
        for (address, size, offset, previous_reads) in [
            (0x20000, 0x54, 8, 1),
            (0x12000, 8, 0, 1),
            (0x20164, 8, 0, 1),
            (0x202a8, 8, 0, 1),
            (0x2005c, 0x14, 0, 0),
            (0x105c8, 8, 0, 1),
        ] {
            let (context, bytes) = character_fixture(2);
            let mut reads = 0;
            assert!(
                capture(
                    context,
                    |a, s| {
                        let mut value = read(&bytes, a, s)?;
                        if a == address && s == size {
                            reads += 1;
                            if reads > previous_reads {
                                value[offset] ^= 1;
                            }
                        }
                        Ok(value)
                    },
                    |_| Ok(true)
                )
                .is_err(),
                "reproof mutation at {address:#x}"
            );
        }
        for partial_read in [false, true] {
            let (context, bytes) = character_fixture(2);
            assert!(
                capture(
                    context,
                    |a, s| {
                        if a == 0x20000 && s == 0x56c {
                            if partial_read {
                                return read(&bytes, a, s - 1);
                            }
                            return Err("Synthetic reproof read error".into());
                        }
                        read(&bytes, a, s)
                    },
                    |_| Ok(true)
                )
                .is_err()
            );
        }
    }
}

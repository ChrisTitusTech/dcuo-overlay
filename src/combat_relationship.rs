//! Restricted read-only reproduction of the exact-build hostility predicate.
//! Numeric component keys describe inspected structure, not inferred game labels.
use std::collections::HashSet;

const MANAGER_RVA: usize = 0x2165190;
const MAX_READS: usize = 512;
const MAX_BYTES: usize = 65_536;
const MAX_INDEX: i32 = 4096;
const MAX_DEPTH: usize = 64;

fn add(base: usize, offset: usize) -> Result<usize, String> {
    base.checked_add(offset)
        .ok_or_else(|| "Relationship address overflow".into())
}
fn pointer(value: u64) -> Result<usize, String> {
    if !(0x10000..=0x0000_7fff_ffff_ffff).contains(&value) {
        return Err("Invalid relationship pointer".into());
    }
    usize::try_from(value).map_err(|_| "Relationship pointer exceeds host".into())
}
fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}
struct Reader<F> {
    read: F,
    proof: Vec<(usize, Vec<u8>)>,
    bytes: usize,
}
impl<F: FnMut(usize, usize) -> Result<Vec<u8>, String>> Reader<F> {
    fn watched(&mut self, address: usize, size: usize) -> Result<Vec<u8>, String> {
        add(address, size)?;
        // Reserve an equal budget for the final dependency recheck.
        if self.proof.len() >= MAX_READS / 2 || self.bytes + size > MAX_BYTES / 2 {
            return Err("Relationship read budget reached".into());
        }
        let bytes = (self.read)(address, size)?;
        if bytes.len() != size {
            return Err("Partial relationship read".into());
        }
        self.bytes += size;
        self.proof.push((address, bytes.clone()));
        Ok(bytes)
    }
    fn ptr(&mut self, address: usize) -> Result<usize, String> {
        pointer(u64_at(&self.watched(address, 8)?, 0))
    }
    fn scalar(&mut self, address: usize) -> Result<i32, String> {
        Ok(u32_at(&self.watched(address, 4)?, 0) as i32)
    }
    fn property(&mut self, component: usize, offset: usize) -> Result<i32, String> {
        let value = self.ptr(add(component, offset)?)?;
        self.scalar(add(value, 0x10)?)
    }
    fn byte_property(&mut self, component: usize, offset: usize) -> Result<u8, String> {
        let value = self.ptr(add(component, offset)?)?;
        Ok(self.watched(add(value, 0x10)?, 1)?[0])
    }
    fn client_for_id(&mut self, manager: usize, id: u64) -> Result<Option<usize>, String> {
        let mut next = u64_at(&self.watched(add(manager, 0xfcc)?, 8)?, 0);
        let mut seen = HashSet::new();
        let mut lower = -1i128;
        let mut upper = u64::MAX as i128 + 1;
        for _ in 0..MAX_DEPTH {
            if next == 0 {
                return Ok(None);
            }
            let address = pointer(next)?;
            if !seen.insert(address) {
                return Err("Cyclic relationship entity map".into());
            }
            let node = self.watched(address, 0x28)?;
            let current = u64_at(&node, 0) as i128;
            if current <= lower || current >= upper {
                return Err("Unordered relationship entity map".into());
            }
            match (id as i128).cmp(&current) {
                std::cmp::Ordering::Equal => {
                    let payload = u64_at(&node, 8);
                    if payload == 0 {
                        return Ok(None);
                    }
                    let payload = pointer(payload)?;
                    let client = u64_at(&self.watched(add(payload, 0x3c)?, 8)?, 0);
                    return if client == 0 {
                        Ok(None)
                    } else {
                        pointer(client).map(Some)
                    };
                }
                std::cmp::Ordering::Less => {
                    upper = current;
                    next = u64_at(&node, 0x18);
                }
                std::cmp::Ordering::Greater => {
                    lower = current;
                    next = u64_at(&node, 0x20);
                }
            }
        }
        Err("Relationship entity map depth exceeded".into())
    }
    fn finish(&mut self) -> Result<(), String> {
        for (address, expected) in &self.proof {
            let actual = (self.read)(*address, expected.len())?;
            if actual != *expected {
                return Err("Relationship dependencies changed during capture".into());
            }
        }
        Ok(())
    }
    /// Index zero is the native tree's absent sentinel. Allocation counts are
    /// not inferred: every traversed index also has a conservative hard bound.
    fn find(
        &mut self,
        header: usize,
        stride: usize,
        key: i128,
        unsigned: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let metadata = self.watched(header, 12)?;
        let mut index = u32_at(&metadata, 8) as i32;
        if index == 0 {
            return Ok(None);
        }
        let base = pointer(u64_at(&metadata, 0))?;
        let mut seen = HashSet::new();
        let mut lower = if unsigned { -1 } else { i32::MIN as i128 - 1 };
        let mut upper = if unsigned {
            if stride == 24 {
                u64::MAX as i128 + 1
            } else {
                u32::MAX as i128 + 1
            }
        } else {
            i32::MAX as i128 + 1
        };
        for _ in 0..MAX_DEPTH {
            if index == 0 {
                return Ok(None);
            }
            if !(1..=MAX_INDEX).contains(&index) || !seen.insert(index) {
                return Err("Invalid or cyclic relationship tree".into());
            }
            let node = self.watched(add(base, index as usize * stride)?, stride)?;
            let current = if unsigned {
                if stride == 24 {
                    u64_at(&node, 0x10) as i128
                } else {
                    u32_at(&node, 0x10) as i128
                }
            } else {
                u32_at(&node, 0x10) as i32 as i128
            };
            if current <= lower || current >= upper {
                return Err("Unordered relationship tree".into());
            }
            match key.cmp(&current) {
                std::cmp::Ordering::Equal => return Ok(Some(node)),
                std::cmp::Ordering::Less => {
                    upper = current;
                    index = u32_at(&node, 4) as i32;
                }
                std::cmp::Ordering::Greater => {
                    lower = current;
                    index = u32_at(&node, 8) as i32;
                }
            }
        }
        Err("Relationship tree depth exceeded".into())
    }
    fn component(&mut self, entity: usize, key: i32) -> Result<Option<usize>, String> {
        let node = self.find(add(entity, 0x90)?, 28, key as i128, false)?;
        match node {
            Some(node) => {
                let value = u64_at(&node, 0x14);
                if value == 0 {
                    Ok(None)
                } else {
                    pointer(value).map(Some)
                }
            }
            None => Ok(None),
        }
    }
}

/// `base` is the executable image base. The caller must gate the exact build,
/// bind both clients to validated actor identities, and enforce a read deadline.
/// `None` means the inspected restricted branch does not establish hostility.
/// `Some(false)` is returned only after both exact membership tests are absent.
pub fn hostile(
    base: usize,
    local_client: usize,
    target_client: usize,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Option<bool>, String> {
    pointer(base as u64)?;
    pointer(local_client as u64)?;
    pointer(target_client as u64)?;
    let mut reader = Reader {
        read,
        proof: Vec::new(),
        bytes: 0,
    };
    let result = (|| -> Result<Option<bool>, String> {
        let manager = reader.ptr(add(base, MANAGER_RVA)?)?;
        if reader.ptr(add(manager, 0x94)?)? != local_client {
            return Err("Relationship local client mismatch".into());
        }
        let local = reader.ptr(add(local_client, 8)?)?;
        let target = reader.ptr(add(target_client, 8)?)?;
        if local == target {
            return Ok(None);
        }
        let local_component = match reader.component(local, 15)? {
            Some(component) => component,
            None => return Ok(None),
        };
        if reader.property(local_component, 0xcc)? > 0 {
            return Ok(None);
        }
        if let Some(component) = reader.component(target, 15)?
            && reader.property(component, 0xcc)? > 0
        {
            return Ok(None);
        }
        if reader.scalar(add(target, 0x50)?)? == 0 {
            return Ok(None);
        }
        // In helper RVA 0xcdbff0, the final component-47 override block
        // (RVA 0xcdc2b6) skips all overrides when this property is nonzero.
        // The zero branch can force either result through additional mutable
        // owner/group relationships, so it remains unsupported here.
        if let Some(component) = reader.component(target, 47)?
            && reader.byte_property(component, 0x4c)? == 0
        {
            return Ok(None);
        }
        let id = u64_at(&reader.watched(add(target, 0x48)?, 8)?, 0);
        if reader
            .find(add(manager, 0xb70)?, 24, id as i128, true)?
            .is_some()
        {
            return Ok(Some(true));
        }
        let classification = match reader.component(target, 5)? {
            Some(component) => reader.property(component, 0x264)?,
            None => -1,
        };
        Ok(Some(
            reader
                .find(
                    add(manager, 0xb98)?,
                    20,
                    classification as u32 as i128,
                    true,
                )?
                .is_some(),
        ))
    })()?;
    reader.finish()?;
    Ok(result)
}

/// Reproduce the targetability branch for the exact native client implementation
/// at RVA 0xc01370. The caller validates the target's reflected DCCharacter
/// ancestry and CurHealth schema; this function binds that actor to its client.
/// Dynamic predicate evaluation remains unsupported and returns `None`.
pub fn targetable(
    base: usize,
    local_client: usize,
    target_client: usize,
    target_actor: usize,
    read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<Option<bool>, String> {
    for address in [base, local_client, target_client, target_actor] {
        pointer(address as u64)?;
    }
    let mut reader = Reader {
        read,
        proof: Vec::new(),
        bytes: 0,
    };
    let result = (|| -> Result<Option<bool>, String> {
        let manager = reader.ptr(add(base, MANAGER_RVA)?)?;
        if reader.ptr(add(manager, 0x94)?)? != local_client {
            return Err("Targetability local client mismatch".into());
        }
        let local = reader.ptr(add(local_client, 8)?)?;
        let target = reader.ptr(add(target_client, 8)?)?;
        let id = u64_at(&reader.watched(add(target, 0x48)?, 8)?, 0);
        if u64_at(&reader.watched(add(target_actor, 0x68)?, 8)?, 0) != id
            || reader.ptr(add(target_client, 0x4c)?)? != target_actor
        {
            return Err("Targetability actor identity mismatch".into());
        }
        let vtable = reader.ptr(target_client)?;
        if reader.ptr(add(vtable, 8)?)? != add(base, 0xc01370)? {
            return Ok(None);
        }
        match reader.client_for_id(manager, id)? {
            None => return Ok(Some(false)),
            Some(client) if client != target_client => {
                return Err("Targetability entity map ownership mismatch".into());
            }
            Some(_) => {}
        }
        if reader.find(add(target, 0x90)?, 28, 8, false)?.is_none() {
            return Ok(Some(false));
        }
        if let Some(component) = reader.component(target, 58)?
            && (reader.byte_property(component, 0xdc)? == 1
                || reader.byte_property(component, 0x74)? != 0)
        {
            return Ok(Some(false));
        }
        let health = f32::from_bits(u32_at(&reader.watched(add(target_actor, 0x5f8)?, 4)?, 0));
        if !health.is_finite() {
            return Err("Invalid targetability health".into());
        }
        if (health as f64) < 0.0001 {
            return Ok(Some(false));
        }
        if let Some(component) = reader.component(target, 46)?
            && reader.byte_property(component, 0x94)? != 0
        {
            return Ok(Some(false));
        }
        let local_id = u64_at(&reader.watched(add(local, 0x48)?, 8)?, 0);
        let manager_id = u64_at(&reader.watched(add(manager, 0x764)?, 8)?, 0);
        if manager_id != local_id {
            return Ok(None);
        }
        if manager_id == id {
            return Ok(Some(true));
        }
        match reader.component(target, 15)? {
            None => Ok(Some(true)),
            Some(component) if reader.byte_property(component, 0x8c)? == 0 => Ok(Some(true)),
            Some(_) => Ok(None),
        }
    })()?;
    reader.finish()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    const BASE: usize = 0x10000;
    const MANAGER: usize = 0x30000;
    const LOCAL_CLIENT: usize = 0x40000;
    const TARGET_CLIENT: usize = 0x50000;
    const LOCAL: usize = 0x60000;
    const TARGET: usize = 0x70000;
    #[derive(Default)]
    struct Memory(BTreeMap<usize, u8>);
    impl Memory {
        fn put(&mut self, address: usize, bytes: &[u8]) {
            for (i, b) in bytes.iter().enumerate() {
                self.0.insert(address + i, *b);
            }
        }
        fn zero(&mut self, address: usize, size: usize) {
            self.put(address, &vec![0; size]);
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
        fn tree(&mut self, header: usize, nodes: usize, stride: usize, key: u64) {
            self.u64(header, nodes as u64);
            self.u32(header + 8, 1);
            self.zero(nodes + stride, stride);
            if stride == 24 {
                self.u64(nodes + stride + 0x10, key);
            } else {
                self.u32(nodes + stride + 0x10, key as u32);
            }
        }
    }
    fn fixture() -> Memory {
        let mut m = Memory::default();
        m.u64(BASE + MANAGER_RVA, MANAGER as u64);
        m.u64(MANAGER + 0x94, LOCAL_CLIENT as u64);
        m.u64(LOCAL_CLIENT + 8, LOCAL as u64);
        m.u64(TARGET_CLIENT + 8, TARGET as u64);
        m.tree(LOCAL + 0x90, 0x80000, 28, 15);
        m.u64(0x80000 + 28 + 0x14, 0x90000);
        m.u64(0x90000 + 0xcc, 0xa0000);
        m.u32(0xa0000 + 0x10, 0);
        m.zero(TARGET + 0x90, 12);
        m.u32(TARGET + 0x50, 1);
        m.u64(TARGET + 0x48, 42);
        m.zero(MANAGER + 0xb70, 12);
        m.zero(MANAGER + 0xb98, 12);
        m
    }
    fn evaluate(m: &Memory) -> Result<Option<bool>, String> {
        hostile(BASE, LOCAL_CLIENT, TARGET_CLIENT, |a, s| m.read(a, s))
    }
    #[test]
    fn exact_positive_negative_and_unsupported() {
        let mut m = fixture();
        assert_eq!(evaluate(&m).unwrap(), Some(false));
        m.tree(MANAGER + 0xb70, 0xb0000, 24, 42);
        assert_eq!(evaluate(&m).unwrap(), Some(true));
        m.u32(0xa0000 + 0x10, 1);
        assert_eq!(evaluate(&m).unwrap(), None);
        m.u32(0xa0000 + 0x10, 0);
        m.u32(TARGET + 0x50, 0);
        assert_eq!(evaluate(&m).unwrap(), None);
        m.u32(TARGET + 0x50, 1);
        m.tree(TARGET + 0x90, 0xc0000, 28, 47);
        m.u64(0xc0000 + 28 + 0x14, 0xd0000);
        m.u64(0xd0000 + 0x4c, 0xe0000);
        m.put(0xe0010, &[0]);
        assert_eq!(evaluate(&m).unwrap(), None);
    }
    #[test]
    fn component_classification_and_default_minus_one() {
        let mut m = fixture();
        m.tree(MANAGER + 0xb98, 0xb0000, 20, u32::MAX as u64);
        assert_eq!(evaluate(&m).unwrap(), Some(true));
        m.tree(TARGET + 0x90, 0xc0000, 28, 5);
        m.u64(0xc0000 + 28 + 0x14, 0xd0000);
        m.u64(0xd0000 + 0x264, 0xe0000);
        m.u32(0xe0000 + 0x10, 77);
        assert_eq!(evaluate(&m).unwrap(), Some(false));
        // The native classification lookup compares unsigned 32-bit keys.
        // Its default -1 bit pattern sorts after ordinary classification IDs.
        m.u32(0xb0000 + 20 + 4, 2);
        m.zero(0xb0000 + 40, 20);
        m.u32(0xb0000 + 40 + 0x10, 77);
        assert_eq!(evaluate(&m).unwrap(), Some(true));
        m.u32(0xb0000 + 20 + 4, 0);
        m.u32(0xb0000 + 20 + 0x10, 77);
        assert_eq!(evaluate(&m).unwrap(), Some(true));
    }
    #[test]
    fn changed_dependencies_and_malformed_trees_fail() {
        let mut m = fixture();
        let mut count = 0;
        assert!(
            hostile(BASE, LOCAL_CLIENT, TARGET_CLIENT, |a, s| {
                let mut v = m.read(a, s)?;
                if a == TARGET + 0x48 {
                    count += 1;
                    if count > 1 {
                        v[0] ^= 1;
                    }
                }
                Ok(v)
            })
            .is_err()
        );
        m.tree(MANAGER + 0xb70, 0xb0000, 24, 50);
        m.u32(0xb0000 + 24 + 4, 1);
        assert!(evaluate(&m).is_err());
        m.u32(MANAGER + 0xb78, 4097);
        assert!(evaluate(&m).is_err());
        m.u64(MANAGER + 0x94, TARGET_CLIENT as u64);
        assert!(evaluate(&m).is_err());
    }
    const ACTOR: usize = 0xf0000;
    fn target_fixture() -> Memory {
        let mut m = fixture();
        m.u64(TARGET_CLIENT, 0x120000);
        m.u64(0x120008, (BASE + 0xc01370) as u64);
        m.u64(TARGET_CLIENT + 0x4c, ACTOR as u64);
        m.u64(ACTOR + 0x68, 42);
        m.put(ACTOR + 0x5f8, &100f32.to_le_bytes());
        m.u64(LOCAL + 0x48, 7);
        m.u64(MANAGER + 0x764, 7);
        m.u64(MANAGER + 0xfcc, 0x100000);
        m.zero(0x100000, 0x28);
        m.u64(0x100000, 42);
        m.u64(0x100008, 0x110000);
        m.u64(0x11003c, TARGET_CLIENT as u64);
        m.tree(TARGET + 0x90, 0xc0000, 28, 8);
        m.u64(0xc0000 + 28 + 0x14, 0xd0000);
        m
    }
    fn eligible(m: &Memory) -> Result<Option<bool>, String> {
        targetable(BASE, LOCAL_CLIENT, TARGET_CLIENT, ACTOR, |a, s| {
            m.read(a, s)
        })
    }
    #[test]
    fn targetability_positive_negative_and_dynamic_context() {
        let mut m = target_fixture();
        assert_eq!(eligible(&m).unwrap(), Some(true));
        m.put(ACTOR + 0x5f8, &0f32.to_le_bytes());
        assert_eq!(eligible(&m).unwrap(), Some(false));
        m.put(ACTOR + 0x5f8, &100f32.to_le_bytes());
        // Add component 15 as the right child of component 8.
        m.u32(0xc0000 + 28 + 8, 2);
        m.zero(0xc0000 + 56, 28);
        m.u32(0xc0000 + 56 + 0x10, 15);
        m.u64(0xc0000 + 56 + 0x14, 0xd0000);
        m.u64(0xd0000 + 0x8c, 0xe0000);
        m.put(0xe0010, &[1]);
        assert_eq!(eligible(&m).unwrap(), None);
        m.put(0xe0010, &[0]);
        assert_eq!(eligible(&m).unwrap(), Some(true));
        m.u64(0x120008, (BASE + 0xc01371) as u64);
        assert_eq!(eligible(&m).unwrap(), None);
    }
    #[test]
    fn targetability_transitions_and_malformed_map_fail() {
        let mut m = target_fixture();
        let mut count = 0;
        assert!(
            targetable(BASE, LOCAL_CLIENT, TARGET_CLIENT, ACTOR, |a, s| {
                let mut v = m.read(a, s)?;
                if a == ACTOR + 0x5f8 {
                    count += 1;
                    if count > 1 {
                        v[0] ^= 1;
                    }
                }
                Ok(v)
            })
            .is_err()
        );
        m.u64(0x11003c, LOCAL_CLIENT as u64);
        assert!(eligible(&m).is_err());
        m.u64(0x11003c, TARGET_CLIENT as u64);
        m.u64(0x100000, 43);
        m.u64(0x100018, 0x100000);
        assert!(eligible(&m).is_err());
        m.u64(MANAGER + 0xfcc, 0);
        assert_eq!(eligible(&m).unwrap(), Some(false));
        assert!(
            targetable(BASE, LOCAL_CLIENT, TARGET_CLIENT, ACTOR, |a, s| {
                let mut v = m.read(a, s)?;
                v.pop();
                Ok(v)
            })
            .is_err()
        );
    }
    #[test]
    fn targetability_component_exclusions() {
        let mut m = target_fixture();
        m.u32(0xc0000 + 28 + 8, 2);
        m.zero(0xc0000 + 56, 28);
        m.u32(0xc0000 + 56 + 0x10, 58);
        m.u64(0xc0000 + 56 + 0x14, 0xd0000);
        m.u64(0xd0000 + 0xdc, 0xe0000);
        m.u64(0xd0000 + 0x74, 0xe1000);
        m.put(0xe0010, &[1]);
        m.put(0xe1010, &[0]);
        assert_eq!(eligible(&m).unwrap(), Some(false));
        m.put(0xe0010, &[0]);
        assert_eq!(eligible(&m).unwrap(), Some(true));
        m.put(0xe1010, &[1]);
        assert_eq!(eligible(&m).unwrap(), Some(false));
        m.u32(0xc0000 + 56 + 0x10, 46);
        m.u64(0xd0000 + 0x94, 0xe0000);
        m.put(0xe0010, &[1]);
        assert_eq!(eligible(&m).unwrap(), Some(false));
    }
    #[test]
    fn inactive_hostility_override_preserves_membership_and_is_rechecked() {
        let mut m = fixture();
        m.tree(TARGET + 0x90, 0xc0000, 28, 47);
        m.u64(0xc0000 + 28 + 0x14, 0xd0000);
        m.u64(0xd0000 + 0x4c, 0xe0000);
        m.put(0xe0010, &[1]);
        assert_eq!(evaluate(&m).unwrap(), Some(false));
        m.tree(MANAGER + 0xb70, 0xb0000, 24, 42);
        assert_eq!(evaluate(&m).unwrap(), Some(true));
        let mut calls = 0;
        assert!(
            hostile(BASE, LOCAL_CLIENT, TARGET_CLIENT, |a, s| {
                let mut value = m.read(a, s)?;
                if a == 0xe0010 {
                    calls += 1;
                    if calls > 1 {
                        value[0] = 0;
                    }
                }
                Ok(value)
            })
            .is_err()
        );
        m.put(0xe0010, &[0]);
        assert_eq!(evaluate(&m).unwrap(), None);
        m.u64(0xd0000 + 0x4c, 0);
        assert!(evaluate(&m).is_err());
    }
}

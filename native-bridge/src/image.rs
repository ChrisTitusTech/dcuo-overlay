//! Exact-file executable-section validation for an already loaded AMD64 image.
//!
//! The caller first validates the complete file's build hash and bounds reads to
//! the selected module. This additionally rejects a different loaded code image,
//! normalizing only loader DIR64 relocations. The reader must itself be bounded;
//! the wall-clock budget is checked before and after each read.
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

const MAX_CODE: usize = 64 * 1024 * 1024;
const MAX_RELOCATIONS: usize = 4 * 1024 * 1024;
const MAX_CHUNK: usize = 65_536;
const MAX_HEADERS: usize = 1024 * 1024;
const BUDGET: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
struct Section {
    rva: usize,
    extent: usize,
    raw: usize,
    size: usize,
    executable: bool,
}
struct Image {
    preferred: u64,
    size: usize,
    sections: Vec<Section>,
    relocations: Vec<u32>,
}
struct Budget(Instant);
impl Budget {
    fn check(&self) -> Result<(), String> {
        if self.0.elapsed() >= BUDGET {
            Err("Loaded-code validation exceeded 500 ms".into())
        } else {
            Ok(())
        }
    }
}
fn end(start: usize, size: usize) -> Result<usize, String> {
    start
        .checked_add(size)
        .ok_or_else(|| "PE offset overflow".into())
}
fn range(bytes: &[u8], start: usize, size: usize) -> Result<&[u8], String> {
    bytes
        .get(start..end(start, size)?)
        .ok_or_else(|| "Truncated PE data".into())
}
fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let value = range(bytes, offset, 2)?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}
fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let value = range(bytes, offset, 4)?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}
fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, String> {
    let value = range(bytes, offset, 8)?;
    Ok(u64::from_le_bytes([
        value[0], value[1], value[2], value[3], value[4], value[5], value[6], value[7],
    ]))
}
fn overlap(a: usize, a_end: usize, b: usize, b_end: usize) -> bool {
    a < b_end && b < a_end
}
impl Image {
    fn parse(file: &[u8], budget: &Budget) -> Result<Self, String> {
        if range(file, 0, 2)? != b"MZ" {
            return Err("Missing DOS signature".into());
        }
        let pe = u32_at(file, 0x3c)? as usize;
        if !(64..=MAX_HEADERS).contains(&pe) || range(file, pe, 4)? != b"PE\0\0" {
            return Err("Invalid PE signature or header bound".into());
        }
        let coff = end(pe, 4)?;
        if u16_at(file, coff)? != 0x8664 {
            return Err("Expected AMD64 PE image".into());
        }
        let count = u16_at(file, end(coff, 2)?)? as usize;
        let optional_size = u16_at(file, end(coff, 16)?)? as usize;
        if !(1..=96).contains(&count) || !(112..=4096).contains(&optional_size) {
            return Err("Invalid PE section or optional-header bound".into());
        }
        let optional = range(file, end(coff, 20)?, optional_size)?;
        if u16_at(optional, 0)? != 0x20b {
            return Err("Expected PE32+ optional header".into());
        }
        let preferred = u64_at(optional, 24)?;
        let size = u32_at(optional, 56)? as usize;
        let headers_size = u32_at(optional, 60)? as usize;
        if size == 0 || headers_size == 0 || headers_size > size || headers_size > MAX_HEADERS {
            return Err("Invalid PE image/header size".into());
        }
        preferred
            .checked_add(size as u64)
            .ok_or("Preferred image range overflow")?;
        let directory_count = u32_at(optional, 108)? as usize;
        if directory_count > 16 || end(112, directory_count * 8)? > optional.len() {
            return Err("Invalid PE directory count".into());
        }
        let table = end(end(coff, 20)?, optional_size)?;
        if end(table, count * 40)? > headers_size {
            return Err("Section table exceeds PE headers".into());
        }
        range(file, 0, headers_size)?;
        let mut sections = Vec::with_capacity(count);
        let mut total_code = 0usize;
        for index in 0..count {
            budget.check()?;
            let section = range(file, end(table, index * 40)?, 40)?;
            let virtual_size = u32_at(section, 8)? as usize;
            let rva = u32_at(section, 12)? as usize;
            let raw_size = u32_at(section, 16)? as usize;
            let raw = u32_at(section, 20)? as usize;
            let executable = u32_at(section, 36)? & 0x2000_0000 != 0;
            let extent = virtual_size.max(raw_size);
            if rva < headers_size || end(rva, extent)? > size {
                return Err("PE section exceeds image range".into());
            }
            if raw_size != 0 {
                if raw < headers_size {
                    return Err("PE section overlaps file headers".into());
                }
                range(file, raw, raw_size)?;
            }
            for previous in &sections {
                let previous: &Section = previous;
                if overlap(
                    rva,
                    end(rva, extent)?,
                    previous.rva,
                    end(previous.rva, previous.extent)?,
                ) || (raw_size != 0
                    && previous.size != 0
                    && overlap(
                        raw,
                        end(raw, raw_size)?,
                        previous.raw,
                        end(previous.raw, previous.size)?,
                    ))
                {
                    return Err("Overlapping PE sections".into());
                }
            }
            if executable {
                total_code = end(total_code, raw_size)?;
                if raw_size == 0 || total_code > MAX_CODE {
                    return Err("Executable section data is empty or exceeds 64 MiB".into());
                }
            }
            sections.push(Section {
                rva,
                extent,
                raw,
                size: raw_size,
                executable,
            });
        }
        if total_code == 0 {
            return Err("PE image has no executable section data".into());
        }
        let mut image = Self {
            preferred,
            size,
            sections,
            relocations: Vec::new(),
        };
        if directory_count > 5 {
            let relocation_rva = u32_at(optional, 112 + 5 * 8)? as usize;
            let relocation_size = u32_at(optional, 112 + 5 * 8 + 4)? as usize;
            image.parse_relocations(file, relocation_rva, relocation_size, budget)?;
        }
        Ok(image)
    }
    fn parse_relocations(
        &mut self,
        file: &[u8],
        rva: usize,
        size: usize,
        budget: &Budget,
    ) -> Result<(), String> {
        if rva == 0 && size == 0 {
            return Ok(());
        }
        if rva == 0 || !(8..=MAX_RELOCATIONS).contains(&size) || end(rva, size)? > self.size {
            return Err("Invalid relocation directory bound".into());
        }
        let containing = self
            .sections
            .iter()
            .find(|section| {
                rva >= section.rva
                    && end(rva, size).is_ok_and(|limit| limit <= section.rva + section.size)
            })
            .ok_or("Relocation directory is not backed by one file section")?;
        let directory = range(file, end(containing.raw, rva - containing.rva)?, size)?;
        let mut offset = 0;
        while offset < directory.len() {
            budget.check()?;
            let page = u32_at(directory, offset)? as usize;
            let block_size = u32_at(directory, end(offset, 4)?)? as usize;
            if !page.is_multiple_of(4096)
                || page >= self.size
                || block_size < 8
                || !block_size.is_multiple_of(2)
                || end(offset, block_size)? > directory.len()
            {
                return Err("Invalid relocation block".into());
            }
            let entries = range(directory, end(offset, 8)?, block_size - 8)?;
            for (index, entry) in entries.chunks_exact(2).enumerate() {
                if index % 1024 == 0 {
                    budget.check()?;
                }
                let value = u16::from_le_bytes([entry[0], entry[1]]);
                let kind = value >> 12;
                if kind == 0 {
                    continue;
                }
                let target = end(page, usize::from(value & 0x0fff))?;
                if target >= self.size {
                    return Err("Relocation target exceeds image".into());
                }
                let target_end = end(target, 8)?;
                let code = self.sections.iter().find(|section| {
                    section.executable
                        && overlap(target, target_end, section.rva, section.rva + section.size)
                });
                if let Some(code) = code {
                    if kind != 10 {
                        return Err("Unsupported relocation inside executable data".into());
                    }
                    if target < code.rva || target_end > code.rva + code.size {
                        return Err("Relocation partially overlaps executable data".into());
                    }
                    self.relocations
                        .try_reserve(1)
                        .map_err(|_| "Cannot allocate bounded relocation table")?;
                    self.relocations.push(target as u32);
                }
            }
            offset = end(offset, block_size)?;
        }
        budget.check()?;
        self.relocations.sort_unstable();
        budget.check()?;
        if self
            .relocations
            .windows(2)
            .any(|pair| u64::from(pair[0]) + 8 > u64::from(pair[1]))
        {
            return Err("Duplicate or overlapping executable relocations".into());
        }
        Ok(())
    }
}

/// Verify every executable section's file-backed code against the pinned file.
/// The supplied reader is invoked only for checked module-relative ranges and
/// never for more than 65,536 bytes. Short reads and all mismatches fail closed.
pub fn verify_code(
    file: &[u8],
    loaded_base: usize,
    mut read: impl FnMut(usize, usize) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let budget = Budget(Instant::now());
    let image = Image::parse(file, &budget)?;
    if loaded_base == 0 {
        return Err("Loaded image base is zero".into());
    }
    end(loaded_base, image.size)?;
    let delta = (loaded_base as u64).wrapping_sub(image.preferred);
    let mut file_hash = Sha256::new();
    let mut memory_hash = Sha256::new();
    for section in image.sections.iter().filter(|section| section.executable) {
        budget.check()?;
        let mut memory = Vec::new();
        memory
            .try_reserve_exact(section.size)
            .map_err(|_| "Cannot allocate bounded code buffer")?;
        while memory.len() < section.size {
            budget.check()?;
            let length = (section.size - memory.len()).min(MAX_CHUNK);
            let address = end(loaded_base, end(section.rva, memory.len())?)?;
            let bytes = read(address, length)?;
            budget.check()?;
            if bytes.len() != length {
                return Err("Partial executable-section read".into());
            }
            memory.extend_from_slice(&bytes);
        }
        let start = image
            .relocations
            .partition_point(|rva| (*rva as usize) < section.rva);
        let finish = image
            .relocations
            .partition_point(|rva| (*rva as usize) < section.rva + section.size);
        for (index, rva) in image.relocations[start..finish].iter().enumerate() {
            if index % 1024 == 0 {
                budget.check()?;
            }
            let offset = *rva as usize - section.rva;
            let canonical = u64_at(&memory, offset)?.wrapping_sub(delta).to_le_bytes();
            memory
                .get_mut(offset..end(offset, 8)?)
                .ok_or("Invalid relocation code range")?
                .copy_from_slice(&canonical);
        }
        file_hash.update(range(file, section.raw, section.size)?);
        memory_hash.update(&memory);
        budget.check()?;
    }
    if file_hash.finalize() != memory_hash.finalize() {
        return Err("Loaded executable code differs from exact-build file".into());
    }
    budget.check()
}

#[cfg(test)]
mod tests {
    use super::*;
    const PREFERRED: u64 = 0x1_4000_0000;
    const LOADED: usize = 0x1_5000_0000;
    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn put64(bytes: &mut [u8], at: usize, value: u64) {
        bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    fn fixture() -> (Vec<u8>, Vec<u8>) {
        let mut file = vec![0u8; 0x400];
        file[..2].copy_from_slice(b"MZ");
        put32(&mut file, 0x3c, 0x80);
        file[0x80..0x84].copy_from_slice(b"PE\0\0");
        put16(&mut file, 0x84, 0x8664);
        put16(&mut file, 0x86, 2);
        put16(&mut file, 0x94, 240);
        put16(&mut file, 0x98, 0x20b);
        put64(&mut file, 0x98 + 24, PREFERRED);
        put32(&mut file, 0x98 + 56, 0x3000);
        put32(&mut file, 0x98 + 60, 0x200);
        put32(&mut file, 0x98 + 108, 16);
        put32(&mut file, 0x98 + 112 + 5 * 8, 0x2000);
        put32(&mut file, 0x98 + 112 + 5 * 8 + 4, 12);
        for (header, rva, raw, flags) in [
            (0x188, 0x1000, 0x200, 0x6000_0020),
            (0x1b0, 0x2000, 0x300, 0x4200_0040),
        ] {
            put32(&mut file, header + 8, 0x100);
            put32(&mut file, header + 12, rva);
            put32(&mut file, header + 16, 0x100);
            put32(&mut file, header + 20, raw);
            put32(&mut file, header + 36, flags);
        }
        file[0x200..0x300].fill(0x90);
        put64(&mut file, 0x220, PREFERRED + 0x1234);
        put32(&mut file, 0x300, 0x1000);
        put32(&mut file, 0x304, 12);
        put16(&mut file, 0x308, 0xa020);
        let mut memory = vec![0u8; 0x3000];
        memory[0x1000..0x1100].copy_from_slice(&file[0x200..0x300]);
        put64(&mut memory, 0x1020, LOADED as u64 + 0x1234);
        (file, memory)
    }
    fn verify(file: &[u8], memory: &[u8]) -> Result<(), String> {
        verify_code(file, LOADED, |address, length| {
            assert!(length <= MAX_CHUNK);
            let relative = address.checked_sub(LOADED).ok_or("Read before image")?;
            memory
                .get(relative..relative + length)
                .map(|bytes| bytes.to_vec())
                .ok_or_else(|| "Read beyond image".into())
        })
    }
    #[test]
    fn relocated_and_unrelocated_code_match_only_the_file() {
        let (file, mut memory) = fixture();
        verify(&file, &memory).unwrap();
        put64(&mut memory, 0x1020, PREFERRED + 0x1234);
        verify_code(&file, PREFERRED as usize, |address, length| {
            Ok(
                memory[address - PREFERRED as usize..address - PREFERRED as usize + length]
                    .to_vec(),
            )
        })
        .unwrap();
        put64(&mut memory, 0x1020, LOADED as u64 + 0x1234);
        memory[0x1050] ^= 1;
        assert!(verify(&file, &memory).is_err());
    }
    #[test]
    fn negative_load_delta_and_chunk_crossing_relocations_are_supported() {
        let (mut file, mut memory) = fixture();
        let below_preferred = PREFERRED as usize - 0x1000_0000;
        put64(&mut memory, 0x1020, below_preferred as u64 + 0x1234);
        verify_code(&file, below_preferred, |address, length| {
            Ok(memory[address - below_preferred..address - below_preferred + length].to_vec())
        })
        .unwrap();

        let relocation_bytes = file[0x300..0x30c].to_vec();
        file.resize(0x20300, 0);
        file[0x300..0x20200].fill(0x90);
        file[0x20200..0x2020c].copy_from_slice(&relocation_bytes);
        put32(&mut file, 0x98 + 56, 0x23000);
        put32(&mut file, 0x98 + 112 + 5 * 8, 0x22000);
        put32(&mut file, 0x98 + 112 + 5 * 8 + 4, 24);
        put32(&mut file, 0x188 + 8, 0x20000);
        put32(&mut file, 0x188 + 16, 0x20000);
        put32(&mut file, 0x1b0 + 12, 0x22000);
        put32(&mut file, 0x1b0 + 20, 0x20200);
        put32(&mut file, 0x2020c, 0x10000);
        put32(&mut file, 0x20210, 12);
        put16(&mut file, 0x20214, 0xaffc);
        put64(&mut file, 0x101fc, PREFERRED + 0x777);
        memory.resize(0x23000, 0);
        memory[0x1000..0x21000].copy_from_slice(&file[0x200..0x20200]);
        put64(&mut memory, 0x1020, LOADED as u64 + 0x1234);
        put64(&mut memory, 0x10ffc, LOADED as u64 + 0x777);
        verify(&file, &memory).unwrap();
    }
    #[test]
    fn slow_reads_cannot_produce_a_success_after_the_budget() {
        let (file, memory) = fixture();
        let error = verify_code(&file, LOADED, |address, length| {
            std::thread::sleep(BUDGET + Duration::from_millis(10));
            Ok(memory[address - LOADED..address - LOADED + length].to_vec())
        })
        .unwrap_err();
        assert!(error.contains("500 ms"));
    }
    #[test]
    fn malformed_headers_and_relocations_fail_closed() {
        let (file, memory) = fixture();
        for length in [0, 2, 0x3f, 0x83, 0x97, 0x187, 0x1d7, 0x3ff] {
            assert!(verify(&file[..length], &memory).is_err(), "length {length}");
        }
        for (offset, value) in [
            (0x304, 0),
            (0x304, 7),
            (0x304, 13),
            (0x304, 0x1000),
            (0x300, 0x3000),
            (0x188 + 12, 0xffff_fff0),
            (0x188 + 16, 0xffff_ffff),
            (0x188 + 20, 0xffff_fff0),
        ] {
            let mut malformed = file.clone();
            put32(&mut malformed, offset, value);
            assert!(verify(&malformed, &memory).is_err(), "offset {offset:x}");
        }
        for entry in [0x3020, 0xa0fc, 0xafff] {
            let mut malformed = file.clone();
            put16(&mut malformed, 0x308, entry);
            assert!(verify(&malformed, &memory).is_err(), "entry {entry:x}");
        }
    }
    #[test]
    fn duplicate_overlap_and_partial_reads_are_rejected() {
        let (file, memory) = fixture();
        for duplicate in [0xa020, 0xa024] {
            let mut malformed = file.clone();
            put16(&mut malformed, 0x30a, duplicate);
            assert!(verify(&malformed, &memory).is_err());
        }
        assert!(verify_code(&file, LOADED, |_, _| Err("Synthetic read failure".into())).is_err());
        assert!(verify_code(&file, LOADED, |_, length| Ok(vec![0; length - 1])).is_err());
        assert!(verify_code(&file, usize::MAX - 1, |_, _| unreachable!()).is_err());
    }
    #[test]
    fn unrelated_relocation_types_outside_code_are_ignored() {
        let (mut file, memory) = fixture();
        put32(&mut file, 0x98 + 112 + 5 * 8 + 4, 24);
        put32(&mut file, 0x30c, 0x2000);
        put32(&mut file, 0x310, 12);
        put16(&mut file, 0x314, 0x3020);
        verify(&file, &memory).unwrap();
    }
}

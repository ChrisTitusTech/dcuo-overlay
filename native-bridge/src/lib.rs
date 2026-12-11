//! Thread-specific message-hook transport. No keyboard injection.

#[cfg(windows)]
mod hook_windows;
#[cfg(any(windows, test))]
mod image;

#[cfg(any(windows, test))]
use dcuo_companion::native_bridge_protocol::MAPPING_PREFIX;

/// Accept only the host's process-specific, unpredictable mapping namespace.
#[cfg(any(windows, test))]
fn mapping_nonce(name: &str, process_id: u32) -> Option<[u8; 16]> {
    let suffix = name.strip_prefix(MAPPING_PREFIX)?;
    let (pid, nonce) = suffix.split_once('-')?;
    if pid != process_id.to_string() || nonce.len() != 32 {
        return None;
    }
    let mut result = [0; 16];
    for (index, pair) in nonce.as_bytes().chunks_exact(2).enumerate() {
        let hex = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        };
        result[index] = hex(pair[0])? * 16 + hex(pair[1])?;
    }
    (result != [0; 16]).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_identity_is_exact_and_nonzero() {
        let valid = format!("{MAPPING_PREFIX}42-00112233445566778899aabbccddeeff");
        assert_eq!(mapping_nonce(&valid, 42).unwrap()[15], 255);
        assert!(mapping_nonce(&valid, 43).is_none());
        assert!(mapping_nonce(&valid.replace("42-", "042-"), 42).is_none());
        assert!(mapping_nonce(&format!("{valid}0"), 42).is_none());
        assert!(mapping_nonce(&valid.to_uppercase(), 42).is_none());
        assert!(mapping_nonce(&format!("{MAPPING_PREFIX}42-{}", "0".repeat(32)), 42).is_none());
    }
}

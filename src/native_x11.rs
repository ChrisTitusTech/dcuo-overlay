//! Explicit, bounded Xauthority selection for the selected game's local display.
//! Cookie bytes never enter diagnostics, and process environment is untouched.
use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path};
use x11rb::{
    reexports::x11rb_protocol::{parse_display, xauth::Family},
    rust_connection::{DefaultStream, RustConnection},
};

const MAX_AUTHORITY_BYTES: usize = 64 * 1024;
const MAX_RECORDS: usize = 256;
const AUTH_NAME: &[u8] = b"MIT-MAGIC-COOKIE-1";

pub(crate) fn connect(
    display: &str,
    authority: Option<&Path>,
) -> Result<(RustConnection, usize), String> {
    if !display.starts_with(':') && !display.starts_with("unix:") {
        return Err("Native bridge requires a local selected-game X11 display".into());
    }
    let parsed = parse_display::parse_display(Some(display))
        .map_err(|_| "Invalid selected-game X11 display")?;
    // x11rb constructs a localhost fallback port in a u16. Do not let an
    // unusual display number overflow it, or a disguised host use TCP.
    if (!parsed.host.is_empty() && parsed.host != "unix")
        || parsed
            .protocol
            .as_deref()
            .is_some_and(|value| value != "unix")
        || parsed.display > u16::MAX - 6000
    {
        return Err("Unsupported local selected-game X11 display".into());
    }
    let Some(authority) = authority else {
        return x11rb::connect(Some(display))
            .map_err(|_| "Cannot connect selected-game X11 display".into());
    };
    // A selected authority must be a regular file. Nonblocking open prevents a
    // malformed FIFO path from hanging before that check can be made.
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(authority)
        .map_err(|_| "Cannot open selected-game Xauthority")?;
    let metadata = file
        .metadata()
        .map_err(|_| "Cannot inspect selected-game Xauthority")?;
    if !metadata.is_file() || metadata.len() > MAX_AUTHORITY_BYTES as u64 {
        return Err("Selected-game Xauthority is not a bounded regular file".into());
    }
    let bytes = read_authority(&mut file)?;
    let screen = usize::from(parsed.screen);
    for address in parsed.connect_instruction() {
        if let Ok((stream, (family, peer))) = DefaultStream::connect(&address) {
            let cookie = select_cookie(&bytes, family, &peer, parsed.display)?;
            let (auth_name, auth_data) = match cookie {
                Some(cookie) => (AUTH_NAME.to_vec(), cookie.to_vec()),
                None => (Vec::new(), Vec::new()),
            };
            let connection = RustConnection::connect_to_stream_with_auth_info(
                stream, screen, auth_name, auth_data,
            )
            .map_err(|_| "Selected-game X11 authentication failed")?;
            return Ok((connection, screen));
        }
    }
    Err("Cannot connect selected local X11 display".into())
}

fn read_authority(reader: &mut impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_AUTHORITY_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read selected-game Xauthority")?;
    if bytes.len() > MAX_AUTHORITY_BYTES {
        return Err("Selected-game Xauthority exceeds byte bound".into());
    }
    Ok(bytes)
}

fn take_u16(bytes: &mut &[u8]) -> Result<u16, String> {
    let value = bytes
        .get(..2)
        .ok_or("Truncated selected-game Xauthority record")?;
    let result = u16::from_be_bytes([value[0], value[1]]);
    *bytes = &bytes[2..];
    Ok(result)
}

fn take_field<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], String> {
    let length = usize::from(take_u16(bytes)?);
    let field = bytes
        .get(..length)
        .ok_or("Truncated selected-game Xauthority field")?;
    *bytes = &bytes[length..];
    Ok(field)
}

fn select_cookie(
    mut bytes: &[u8],
    peer_family: Family,
    peer_address: &[u8],
    display: u16,
) -> Result<Option<[u8; 16]>, String> {
    if bytes.len() > MAX_AUTHORITY_BYTES {
        return Err("Selected-game Xauthority exceeds byte bound".into());
    }
    let display = display.to_string();
    let mut result: Option<[u8; 16]> = None;
    let mut records = 0;
    while !bytes.is_empty() {
        records += 1;
        if records > MAX_RECORDS {
            return Err("Selected-game Xauthority exceeds record bound".into());
        }
        let family = Family::from(take_u16(&mut bytes)?);
        let address = take_field(&mut bytes)?;
        let number = take_field(&mut bytes)?;
        let method = take_field(&mut bytes)?;
        let data = take_field(&mut bytes)?;
        let peer_matches =
            family == Family::WILD || (family == peer_family && address == peer_address);
        if !peer_matches
            || (!number.is_empty() && number != display.as_bytes())
            || method != AUTH_NAME
        {
            continue;
        }
        let cookie: [u8; 16] = data
            .try_into()
            .map_err(|_| "Selected-game MIT cookie has unsupported size")?;
        if result.is_some_and(|previous| previous != cookie) {
            return Err("Ambiguous selected-game Xauthority cookies".into());
        }
        result = Some(cookie);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(family: u16, address: &[u8], display: &[u8], cookie: &[u8]) -> Vec<u8> {
        let mut result = family.to_be_bytes().to_vec();
        for field in [address, display, AUTH_NAME, cookie] {
            result.extend_from_slice(&(field.len() as u16).to_be_bytes());
            result.extend_from_slice(field);
        }
        result
    }
    fn select(bytes: &[u8]) -> Result<Option<[u8; 16]>, String> {
        select_cookie(bytes, Family::LOCAL, b"synthetic-host", 7)
    }

    #[test]
    fn exact_peer_and_display_are_required() {
        let expected = [1; 16];
        let mut bytes = record(0, b"synthetic-host", b"7", &[2; 16]);
        bytes.extend(record(256, b"other-host", b"7", &[3; 16]));
        bytes.extend(record(256, b"synthetic-host", b"8", &[4; 16]));
        bytes.extend(record(256, b"synthetic-host", b"7", &expected));
        assert_eq!(select(&bytes).unwrap(), Some(expected));
        assert_eq!(
            select(&record(0, b"synthetic-host", b"7", &expected)).unwrap(),
            None
        );
        assert_eq!(
            select(&record(256, b"synthetic-host", b"8", &expected)).unwrap(),
            None
        );
        assert_eq!(
            select(&record(65535, b"", b"7", &expected)).unwrap(),
            Some(expected)
        );
        assert_eq!(
            select(&record(256, b"synthetic-host", b"", &expected)).unwrap(),
            Some(expected)
        );
    }

    #[test]
    fn truncation_and_unsupported_matching_cookie_are_rejected() {
        let fixture = record(256, b"synthetic-host", b"7", &[1; 16]);
        for length in 1..fixture.len() {
            assert!(select(&fixture[..length]).is_err());
        }
        let mut corrupt_tail = fixture;
        corrupt_tail.push(0);
        assert!(select(&corrupt_tail).is_err());
        assert!(select(&record(256, b"synthetic-host", b"7", &[1; 15])).is_err());
    }

    #[test]
    fn differing_matching_cookies_are_ambiguous_but_duplicates_agree() {
        let mut bytes = record(256, b"synthetic-host", b"7", &[1; 16]);
        bytes.extend(bytes.clone());
        assert_eq!(select(&bytes).unwrap(), Some([1; 16]));
        bytes.extend(record(256, b"synthetic-host", b"7", &[2; 16]));
        assert!(select(&bytes).is_err());
    }

    #[test]
    fn byte_and_record_limits_are_enforced() {
        let oversized = vec![0; MAX_AUTHORITY_BYTES + 1];
        assert!(select(&oversized).is_err());
        assert!(read_authority(&mut std::io::Cursor::new(oversized)).is_err());
        assert_eq!(
            read_authority(&mut std::io::Cursor::new(vec![0; MAX_AUTHORITY_BYTES]))
                .unwrap()
                .len(),
            MAX_AUTHORITY_BYTES
        );
        let entry = record(256, b"synthetic-host", b"8", &[1; 16]);
        assert!(select(&entry.repeat(MAX_RECORDS + 1)).is_err());
    }

    #[test]
    fn empty_selected_authority_uses_no_auth_without_environment_fallback() {
        assert_eq!(select(&[]).unwrap(), None);
        assert_eq!(
            select(&record(256, b"unrelated", b"7", &[9; 16])).unwrap(),
            None
        );
    }
}

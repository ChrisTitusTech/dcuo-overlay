//! Windows-side, thread-specific transport host. Stdout is JSON only.
#[cfg(any(windows, test))]
use dcuo_companion::native_bridge_protocol::MAX_PACKET;
#[cfg(any(windows, test))]
use std::io::{self, BufRead};

// Consume oversize lines without ever allocating more than MAX_PACKET bytes.
#[cfg(any(windows, test))]
fn packet_line(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::with_capacity(MAX_PACKET);
    let mut oversized = false;
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return if oversized {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Packet exceeds bound",
                ))
            } else if bytes.is_empty() {
                Ok(None)
            } else {
                Ok(Some(bytes))
            };
        }
        let newline = available.iter().position(|b| *b == b'\n');
        let count = newline.unwrap_or(available.len());
        if bytes.len() + count > MAX_PACKET {
            oversized = true;
        }
        if !oversized {
            bytes.extend_from_slice(&available[..count]);
        }
        input.consume(count + usize::from(newline.is_some()));
        if newline.is_some() {
            return if oversized {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Packet exceeds bound",
                ))
            } else {
                Ok(Some(bytes))
            };
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("dcuo-native-host requires Windows or Wine");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    if let Err(error) = windows::run() {
        eprintln!("native host: {error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use dcuo_companion::native_bridge_protocol::*;
    use sha2::{Digest, Sha256};
    use std::{
        ffi::OsString,
        fs::File,
        io::{Read, Write},
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::PathBuf,
        ptr::{null, null_mut},
        sync::{Arc, atomic::Ordering, mpsc},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::*,
        Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        System::{
            DataExchange::{GlobalAddAtomW, GlobalDeleteAtom},
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Memory::*,
            SystemInformation::GetTickCount64,
            Threading::*,
        },
        UI::WindowsAndMessaging::*,
    };
    const GAME_HASH: &str = "5138121473841e2edd43e68e71030e9e04044e814499a0c374b7a7480810642d";
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn error(operation: &str) -> String {
        format!("{operation}: {}", io::Error::last_os_error())
    }
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    struct Module(HMODULE);
    impl Drop for Module {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
    struct Atom(u16);
    impl Drop for Atom {
        fn drop(&mut self) {
            unsafe {
                GlobalDeleteAtom(self.0);
            }
        }
    }
    struct Mapping {
        _handle: Handle,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }
    // The Page atomics transfer payload ownership; the mapping outlives its stdin reader.
    unsafe impl Send for Mapping {}
    unsafe impl Sync for Mapping {}
    impl Mapping {
        fn page(&self) -> &Page {
            unsafe { &*self.view.Value.cast::<Page>() }
        }
    }
    impl Drop for Mapping {
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(self.view);
            }
        }
    }
    struct Hook(HHOOK);
    impl Drop for Hook {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    UnhookWindowsHookEx(self.0);
                }
            }
        }
    }
    struct Options {
        dll: PathBuf,
        pid: Option<u32>,
        xid: Option<u64>,
        fixture: bool,
        casts: bool,
        targeting: bool,
        experimental: bool,
        background: bool,
        activity: bool,
        movement: bool,
        camp_only: bool,
    }
    impl Options {
        fn restricted_mode(&self) -> bool {
            super::RestrictedPermissions {
                fixture: self.fixture,
                casts: self.casts,
                targeting: self.targeting,
                experimental: self.experimental,
                background: self.background,
                activity: self.activity,
                movement: self.movement,
                camp_only: self.camp_only,
            }
            .valid()
        }
        fn parse() -> Result<Self, String> {
            let mut options = Self {
                dll: PathBuf::new(),
                pid: None,
                xid: None,
                fixture: false,
                casts: false,
                targeting: false,
                experimental: false,
                background: false,
                activity: false,
                movement: false,
                camp_only: false,
            };
            let mut args = std::env::args_os().skip(1);
            while let Some(arg) = args.next() {
                match arg.to_str() {
                    Some("--dll") => options.dll = args.next().ok_or("Missing --dll value")?.into(),
                    Some("--pid") => options.pid = Some(args.next().ok_or("Missing --pid value")?.to_str().ok_or("Invalid PID")?.parse().map_err(|_| "Invalid PID")?),
                    Some("--xid") => {
                        let value = args.next().ok_or("Missing --xid value")?;
                        let value = value.to_str().ok_or("Invalid XID")?;
                        options.xid = Some(if let Some(hex) = value.strip_prefix("0x") { u64::from_str_radix(hex, 16) } else { value.parse() }.map_err(|_| "Invalid XID")?);
                    }
                    Some("--fixture") => options.fixture = true,
                    Some("--enable-casts") => options.casts = true,
                    Some("--enable-targeting") => options.targeting = true,
                    Some("--experimental-ability-pair") => options.experimental = true,
                    Some("--allow-background") => options.background = true,
                    Some("--enable-activity") => options.activity = true,
                    Some("--enable-movement") => options.movement = true,
                    Some("--camp-only") => options.camp_only = true,
                    _ => return Err("Expected --dll ABSOLUTE_DLL (--pid PID | --xid XID) [--fixture] [--enable-casts]".into()),
                }
            }
            if !options.dll.is_absolute()
                || !options.dll.is_file()
                || options.pid.is_some() == options.xid.is_some()
                || options.pid == Some(0)
                || options.xid == Some(0)
                || (options.experimental && !options.casts && !options.restricted_mode())
                || (options.camp_only && !options.restricted_mode())
                || (options.background && (!options.fixture && !options.experimental))
                || (options.background
                    && !options.casts
                    && !options.targeting
                    && !options.activity
                    && !options.movement)
                || (options.activity && !options.fixture && !options.experimental)
                || (options.movement && !options.fixture && !options.experimental)
            {
                return Err(
                    "An absolute existing DLL and exactly one nonzero --pid or --xid are required"
                        .into(),
                );
            }
            Ok(options)
        }
    }
    #[derive(Clone, Copy)]
    struct Window {
        hwnd: HWND,
        pid: u32,
        tid: u32,
        xid: u64,
    }
    struct Selection {
        pid: Option<u32>,
        xid: Option<u64>,
        windows: Vec<Window>,
        inspected: usize,
    }
    unsafe extern "system" fn enumerate(hwnd: HWND, data: LPARAM) -> i32 {
        let selection = unsafe { &mut *(data as *mut Selection) };
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let xid =
            unsafe { GetPropW(hwnd, wide("__wine_x11_whole_window").as_ptr()) } as usize as u64;
        if selection.inspected < 32 && std::env::var_os("DCUO_NATIVE_DIAGNOSTICS").is_some() {
            eprintln!(
                "window hwnd={} pid={pid} tid={tid} xid={xid} visible={}",
                hwnd as usize,
                unsafe { IsWindowVisible(hwnd) }
            );
        }
        selection.inspected += 1;
        if tid != 0
            && unsafe { IsWindowVisible(hwnd) } != 0
            && ((selection.pid == Some(pid)) || (selection.xid == Some(xid)))
        {
            selection.windows.push(Window {
                hwnd,
                pid,
                tid,
                xid,
            });
        }
        1
    }
    fn created(process: HANDLE) -> Result<u64, String> {
        let mut times = [FILETIME::default(); 4];
        if unsafe {
            GetProcessTimes(
                process,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            )
        } == 0
        {
            return Err(error("GetProcessTimes"));
        }
        Ok((u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime))
    }
    fn validate_executable(process: HANDLE, fixture: bool) -> Result<(), String> {
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) } == 0 {
            return Err(error("QueryFullProcessImageNameW"));
        }
        let path = PathBuf::from(OsString::from_wide(&path[..length as usize]));
        let expected = if fixture {
            "dcuo-native-fixture.exe"
        } else {
            "DCGAME.EXE"
        };
        if !path
            .file_name()
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(expected))
        {
            return Err("Selected process executable name does not match mode".into());
        }
        if !fixture {
            let mut file = File::open(path).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut buffer = [0; 65536];
            loop {
                let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
                if count == 0 {
                    break;
                }
                hasher.update(&buffer[..count]);
            }
            if format!("{:x}", hasher.finalize()) != GAME_HASH {
                return Err("Unsupported game executable hash".into());
            }
        }
        Ok(())
    }
    fn identity(page: &Page) -> Identity {
        Identity {
            process_id: page.process_id,
            thread_id: page.thread_id,
            created: page.created,
            hwnd: page.hwnd,
            xid: page.xid,
            mode: page.mode,
        }
    }
    fn emit(page: &Page, reply: &Reply) -> Result<(), String> {
        let mut reply = reply.clone();
        reply.identity = Some(identity(page));
        reply.host = Some(dcuo_companion::native_bridge_protocol::HostIdentity {
            process_id: page.host_process_id,
            created: page.host_created,
        });
        let mut output = io::stdout().lock();
        output
            .write_all(&encode(&reply)?)
            .and_then(|_| output.write_all(b"\n"))
            .and_then(|_| output.flush())
            .map_err(|e| e.to_string())
    }
    fn reply(sequence: u64, outcome: Outcome, reason: impl Into<String>) -> Reply {
        Reply {
            version: VERSION,
            sequence,
            tick: unsafe { GetTickCount64() },
            outcome,
            reason: reason.into(),
            proof: None,
            identity: None,
            host: None,
        }
    }
    enum Input {
        Request(Request),
        Rejected(Reply),
        Invalid(String),
        Eof,
    }
    fn read_input(mapping: Arc<Mapping>, sender: mpsc::SyncSender<Input>) {
        let mut input = io::stdin().lock();
        let mut sequence = 0;
        loop {
            let event = match packet_line(&mut input) {
                Ok(Some(bytes)) => match decode::<Request>(&bytes) {
                    Ok(mut request)
                        if request.sequence > sequence && request.version == VERSION =>
                    {
                        sequence = request.sequence;
                        match request.command {
                            Command::Stop => {
                                mapping.page().allow_casts.store(0, Ordering::Release);
                                mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
                            }
                            Command::Shutdown => {
                                mapping.page().allow_casts.store(0, Ordering::Release);
                                mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
                                mapping.page().shutdown.store(1, Ordering::Release);
                            }
                            _ => {}
                        }
                        request.cancel_epoch = mapping.page().cancel_epoch.load(Ordering::Acquire);
                        Input::Request(request)
                    }
                    Ok(request) => Input::Rejected(reply(
                        request.sequence,
                        Outcome::Rejected,
                        "Unsupported version or non-monotonic sequence",
                    )),
                    Err(error) => Input::Invalid(error),
                },
                Ok(None) => {
                    mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
                    mapping.page().shutdown.store(1, Ordering::Release);
                    let _ = sender.try_send(Input::Eof);
                    return;
                }
                Err(error) => Input::Invalid(error.to_string()),
            };
            // Never let backpressure prevent the reader from reaching Stop/Shutdown.
            if sender.try_send(event).is_err() {
                // Fail closed on a flooded/disconnected input queue. The reader
                // must never block on output and miss a later cancellation.
                mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
                mapping.page().shutdown.store(1, Ordering::Release);
                return;
            }
        }
    }
    pub fn run() -> Result<(), String> {
        let options = Options::parse()?;
        let mut selection = Selection {
            inspected: 0,
            pid: options.pid,
            xid: options.xid,
            windows: Vec::new(),
        };
        if unsafe { EnumWindows(Some(enumerate), &mut selection as *mut _ as LPARAM) } == 0 {
            return Err(error("EnumWindows"));
        }
        if selection.windows.len() != 1 {
            return Err(format!(
                "Expected exactly one matching top-level window, found {}",
                selection.windows.len()
            ));
        }
        let selected = selection.windows[0];
        let process = Handle(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                selected.pid,
            )
        });
        if process.0.is_null() {
            return Err(error("OpenProcess"));
        }
        let creation = created(process.0)?;
        validate_executable(process.0, options.fixture)?;
        let mut nonce = [0u8; 16];
        if unsafe {
            BCryptGenRandom(
                null_mut(),
                nonce.as_mut_ptr(),
                nonce.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } < 0
            || nonce == [0; 16]
        {
            return Err("Secure mapping nonce generation failed".into());
        }
        let nonce_text = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let name = wide(&format!("{MAPPING_PREFIX}{}-{nonce_text}", selected.pid));
        let handle = Handle(unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                0,
                size_of::<Page>() as u32,
                name.as_ptr(),
            )
        });
        if handle.0.is_null() {
            return Err(error("CreateFileMappingW"));
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Err("Refusing existing mapping".into());
        }
        let view = unsafe { MapViewOfFile(handle.0, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<Page>()) };
        if view.Value.is_null() {
            return Err(error("MapViewOfFile"));
        }
        let mapping = Arc::new(Mapping {
            _handle: handle,
            view,
        });
        let mode = if options.fixture {
            MODE_FIXTURE
        } else if options.casts || options.targeting || options.restricted_mode() {
            MODE_GAME
        } else {
            MODE_OBSERVE
        };
        unsafe {
            mapping.view.Value.cast::<Page>().write(Page::new(
                Identity {
                    process_id: selected.pid,
                    thread_id: selected.tid,
                    created: creation,
                    hwnd: selected.hwnd as usize as u64,
                    xid: selected.xid,
                    mode,
                },
                dcuo_companion::native_bridge_protocol::HostIdentity {
                    process_id: GetCurrentProcessId(),
                    created: created(GetCurrentProcess())?,
                },
                nonce,
            ));
        }
        mapping.page().allow_casts.store(
            if options.casts { ALLOW_CASTS } else { 0 }
                | if options.targeting {
                    ALLOW_TARGETING
                } else {
                    0
                }
                | if options.experimental {
                    ALLOW_EXPERIMENTAL_PAIR
                } else {
                    0
                }
                | if options.background {
                    ALLOW_BACKGROUND
                } else {
                    0
                }
                | if options.activity { ALLOW_ACTIVITY } else { 0 }
                | if options.movement { ALLOW_MOVEMENT } else { 0 },
            Ordering::Release,
        );
        let atom = Atom(unsafe { GlobalAddAtomW(name.as_ptr()) });
        if atom.0 == 0 {
            return Err(error("GlobalAddAtomW"));
        }
        let message = unsafe { RegisterWindowMessageW(wide(MESSAGE_NAME).as_ptr()) };
        if message == 0 {
            return Err(error("RegisterWindowMessageW"));
        }
        let mut pid = 0;
        if unsafe { GetWindowThreadProcessId(selected.hwnd, &mut pid) } != selected.tid
            || pid != selected.pid
            || unsafe { GetPropW(selected.hwnd, wide("__wine_x11_whole_window").as_ptr()) } as usize
                as u64
                != selected.xid
            || created(process.0)? != creation
            || unsafe { WaitForSingleObject(process.0, 0) } != WAIT_TIMEOUT
        {
            return Err("Selected process/window changed before hook installation".into());
        }
        let dll: Vec<u16> = options
            .dll
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let module = Module(unsafe { LoadLibraryW(dll.as_ptr()) });
        if module.0.is_null() {
            return Err(error("LoadLibraryW"));
        }
        let address = unsafe { GetProcAddress(module.0, c"DcuoNativeHook".as_ptr().cast()) }
            .ok_or("DLL missing DcuoNativeHook")?;
        let callback: HOOKPROC = Some(unsafe {
            std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "system" fn(i32, usize, isize) -> isize,
            >(address)
        });
        let mut hook =
            Hook(unsafe { SetWindowsHookExW(WH_GETMESSAGE, callback, module.0, selected.tid) });
        if hook.0.is_null() {
            return Err(error("SetWindowsHookExW"));
        }
        let result = serve(&mapping, &selected, &process, &atom, message);
        mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
        mapping.page().shutdown.store(1, Ordering::Release);
        // The target module's lifetime belongs to the hook mechanism. Never call
        // remote FreeLibrary or reset a potentially executing mailbox.
        if unsafe { UnhookWindowsHookEx(hook.0) } == 0 {
            let code = unsafe { GetLastError() };
            let target_exited = unsafe { WaitForSingleObject(process.0, 0) } != WAIT_TIMEOUT;
            if code != 1404 || !target_exited {
                return Err(format!("UnhookWindowsHookEx failed: {code}"));
            }
        }
        hook.0 = null_mut();
        let deadline = Instant::now() + Duration::from_secs(2);
        while mapping.page().callbacks.load(Ordering::Acquire) != 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if mapping.page().callbacks.load(Ordering::Acquire) != 0 {
            return Err("Callback drain timeout; no target unload attempted".into());
        }
        result
    }
    fn serve(
        mapping: &Arc<Mapping>,
        selected: &Window,
        process: &Handle,
        atom: &Atom,
        message: u32,
    ) -> Result<(), String> {
        emit(
            mapping.page(),
            &reply(
                0,
                Outcome::Observed,
                format!(
                    "Selected PID {} TID {} HWND {} XID {}; casts {}",
                    selected.pid,
                    selected.tid,
                    selected.hwnd as usize,
                    selected.xid,
                    mapping.page().allow_casts.load(Ordering::Acquire) & ALLOW_CASTS != 0
                ),
            ),
        )?;
        let (sender, receiver) = mpsc::sync_channel(8);
        let input_mapping = Arc::clone(mapping);
        std::thread::spawn(move || read_input(input_mapping, sender));
        let mut pending: Option<(u64, Instant)> = None;
        loop {
            if unsafe { WaitForSingleObject(process.0, 0) } != WAIT_TIMEOUT {
                return Err("Selected process exited".into());
            }
            if let Some(bytes) = mapping.page().take_reply()? {
                let (sequence, _) = pending.take().ok_or("Unexpected bridge reply")?;
                let response: Reply = decode(&bytes)?;
                response.validate(sequence)?;
                emit(mapping.page(), &response)?;
            }
            while let Ok(input) = receiver.try_recv() {
                match input {
                    Input::Invalid(error) => {
                        eprintln!("native host rejected input: {error}");
                    }
                    Input::Rejected(response) => emit(mapping.page(), &response)?,
                    Input::Eof => return Ok(()),
                    Input::Request(request) => {
                        if let Command::Stop | Command::Shutdown = request.command {
                            emit(
                                mapping.page(),
                                &reply(
                                    request.sequence,
                                    Outcome::Stopped,
                                    "Cancellation published",
                                ),
                            )?;
                            if matches!(request.command, Command::Shutdown) {
                                return Ok(());
                            }
                            continue;
                        }
                        if request.cancel_epoch
                            != mapping.page().cancel_epoch.load(Ordering::Acquire)
                        {
                            emit(
                                mapping.page(),
                                &reply(
                                    request.sequence,
                                    Outcome::Guarded,
                                    "Cancelled before submission",
                                ),
                            )?;
                            continue;
                        }
                        if let Err(error) = request.validate(unsafe { GetTickCount64() }) {
                            emit(
                                mapping.page(),
                                &reply(request.sequence, Outcome::Guarded, error),
                            )?;
                            continue;
                        }
                        if pending.is_some() {
                            emit(
                                mapping.page(),
                                &reply(
                                    request.sequence,
                                    Outcome::Rejected,
                                    "Bridge request already outstanding",
                                ),
                            )?;
                            continue;
                        }
                        if matches!(request.command, Command::Cast { .. })
                            && mapping.page().allow_casts.load(Ordering::Acquire) & ALLOW_CASTS == 0
                        {
                            emit(
                                mapping.page(),
                                &reply(
                                    request.sequence,
                                    Outcome::Rejected,
                                    "Casts require --enable-casts",
                                ),
                            )?;
                            continue;
                        }
                        if matches!(request.command, Command::SelectTarget { .. })
                            && mapping.page().allow_casts.load(Ordering::Acquire) & ALLOW_TARGETING
                                == 0
                        {
                            emit(
                                mapping.page(),
                                &reply(
                                    request.sequence,
                                    Outcome::Rejected,
                                    "Target selection requires --enable-targeting",
                                ),
                            )?;
                            continue;
                        }
                        mapping.page().submit(&encode(&request)?)?;
                        pending = Some((request.sequence, Instant::now()));
                    }
                }
            }
            if mapping.page().shutdown.load(Ordering::Acquire) != 0 {
                return Ok(());
            }
            if let Some((sequence, started)) = pending {
                if started.elapsed() >= Duration::from_secs(2) {
                    mapping.page().cancel_epoch.fetch_add(1, Ordering::AcqRel);
                    mapping.page().shutdown.store(1, Ordering::Release);
                    emit(
                        mapping.page(),
                        &reply(
                            sequence,
                            Outcome::Rejected,
                            "Bridge acknowledgement timeout; outcome unknown, no retry",
                        ),
                    )?;
                    return Err("Bridge acknowledgement timeout".into());
                }
                if unsafe {
                    PostThreadMessageW(selected.tid, message, atom.0 as usize, VERSION as isize)
                } == 0
                {
                    return Err(error("PostThreadMessageW"));
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// Restricted modes grant activity, or activity plus Camp movement. Older hosts
// reject --camp-only; cast and targeting permission are never inherited.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct RestrictedPermissions {
    fixture: bool,
    casts: bool,
    targeting: bool,
    experimental: bool,
    background: bool,
    activity: bool,
    movement: bool,
    camp_only: bool,
}
#[cfg(any(windows, test))]
impl RestrictedPermissions {
    fn valid(self) -> bool {
        !self.fixture
            && !self.casts
            && !self.targeting
            && self.experimental
            && self.background
            && self.activity
            && self.movement == self.camp_only
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricted_permissions_accept_only_activity_or_explicit_camp() {
        for bits in 0..256u16 {
            let flag = |index: u32| (bits & (1u16 << index)) != 0u16;
            let permissions = RestrictedPermissions {
                fixture: flag(0),
                casts: flag(1),
                targeting: flag(2),
                experimental: flag(3),
                background: flag(4),
                activity: flag(5),
                movement: flag(6),
                camp_only: flag(7),
            };
            assert_eq!(
                permissions.valid(),
                bits == 0b00111000 || bits == 0b11111000,
                "permission mask {bits}"
            );
        }
    }
    #[test]
    fn bounded_lines_recover_after_oversize_and_preserve_final_packet() {
        let mut bytes = vec![b'x'; MAX_PACKET + 1];
        bytes.extend_from_slice(b"\n{}\nlast");
        let mut input = io::Cursor::new(bytes);
        assert_eq!(
            packet_line(&mut input).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(packet_line(&mut input).unwrap().unwrap(), b"{}");
        assert_eq!(packet_line(&mut input).unwrap().unwrap(), b"last");
        assert!(packet_line(&mut input).unwrap().is_none());
    }
}

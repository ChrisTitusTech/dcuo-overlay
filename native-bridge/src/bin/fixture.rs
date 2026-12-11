//! Isolated synthetic target. No game or desktop-input APIs are called.
#[cfg(not(windows))]
fn main() {
    eprintln!("dcuo-native-fixture requires Windows or Wine");
    std::process::exit(1);
}
#[cfg(windows)]
fn main() {
    if let Err(error) = windows::run() {
        eprintln!("native fixture: {error}");
        std::process::exit(1);
    }
}
#[cfg(windows)]
mod windows {
    use std::{
        io::{self, BufRead, Write},
        ptr::{null, null_mut},
        sync::atomic::{AtomicBool, AtomicU32, Ordering},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{GetCurrentProcessId, GetCurrentThreadId},
        },
        UI::WindowsAndMessaging::*,
    };
    static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
    static TOP_LEVEL: AtomicBool = AtomicBool::new(false);
    static NESTED_ONLY: AtomicBool = AtomicBool::new(false);
    static GUARDED: AtomicBool = AtomicBool::new(false);
    static FAIL_AFTER_DOWN: AtomicBool = AtomicBool::new(false);
    static FAIL_ACTIVITY: AtomicBool = AtomicBool::new(false);
    static RECOVERY_BLOCKED: AtomicBool = AtomicBool::new(false);
    static DELAY_ACTIVITY_MS: AtomicU32 = AtomicU32::new(0);
    static ACTIVITY: AtomicU32 = AtomicU32::new(0);
    static DOWN: AtomicU32 = AtomicU32::new(0);
    static UP: AtomicU32 = AtomicU32::new(0);
    static TARGET_SELECTIONS: AtomicU32 = AtomicU32::new(0);
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureBoundary() -> u32 {
        u32::from(
            TOP_LEVEL.load(Ordering::Acquire)
                && !NESTED_ONLY.load(Ordering::Acquire)
                && unsafe { GetCurrentThreadId() } == MAIN_THREAD.load(Ordering::Acquire),
        )
    }
    // Read-only proof: recovery never invokes an original input event.
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureRecovery() -> u32 {
        u32::from(DcuoFixtureBoundary() == 1 && !RECOVERY_BLOCKED.load(Ordering::Acquire))
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureGuard() -> u32 {
        u32::from(GUARDED.load(Ordering::Acquire))
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureDispatch(slot: u32, event: u32) -> u32 {
        if DcuoFixtureBoundary() != 1 || ![2, 3].contains(&slot) {
            return 0;
        }
        match event {
            1 => {
                DOWN.fetch_add(1, Ordering::AcqRel);
                if FAIL_AFTER_DOWN.load(Ordering::Acquire) {
                    return 0;
                }
            }
            6 => {
                UP.fetch_add(1, Ordering::AcqRel);
            }
            _ => return 0,
        }
        1
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureCounts() -> u64 {
        (u64::from(DOWN.load(Ordering::Acquire)) << 32) | u64::from(UP.load(Ordering::Acquire))
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureSelectTarget(target: u64) -> u32 {
        if target != 196608 || DcuoFixtureBoundary() != 1 {
            return 0;
        }
        u32::from(
            TARGET_SELECTIONS
                .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
        )
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureTargetCount() -> u32 {
        TARGET_SELECTIONS.load(Ordering::Acquire)
    }
    // Match the original Windows x64 InputAxis argument layout exactly,
    // including FName's zero number in the upper half of the key argument.
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureActivity(
        this: *mut std::ffi::c_void,
        controller_id: i32,
        key: u64,
        delta: f32,
        delta_time: f32,
        gamepad: i32,
    ) -> i32 {
        if DcuoFixtureBoundary() != 1
            || this != unsafe { GetModuleHandleW(null()) }.cast()
            || controller_id != 0
            || key != 16048
            || delta.to_bits() != 0.25f32.to_bits()
            || delta_time.to_bits() != (1.0f32 / 60.0).to_bits()
            || gamepad != 0
        {
            return 0;
        }
        ACTIVITY.fetch_add(1, Ordering::AcqRel);
        std::thread::sleep(Duration::from_millis(u64::from(
            DELAY_ACTIVITY_MS.load(Ordering::Acquire),
        )));
        i32::from(!FAIL_ACTIVITY.load(Ordering::Acquire))
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn DcuoFixtureActivityCount() -> u32 {
        ACTIVITY.load(Ordering::Acquire)
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    unsafe extern "system" fn procedure(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // A dispatch can cause a nested pump in a real application. Mark the
        // entire dispatch interval non-top-level, restoring only after return.
        let outer = TOP_LEVEL.swap(false, Ordering::AcqRel);
        let value = if message == WM_DESTROY {
            unsafe { PostQuitMessage(0) };
            0
        } else {
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        };
        TOP_LEVEL.store(outer, Ordering::Release);
        value
    }
    struct Boundary;
    impl Boundary {
        fn enter() -> Self {
            TOP_LEVEL.store(true, Ordering::Release);
            Self
        }
    }
    impl Drop for Boundary {
        fn drop(&mut self) {
            TOP_LEVEL.store(false, Ordering::Release);
        }
    }
    fn report_foreground() {
        let foreground = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(foreground, &mut pid) };
        println!(
            "{}",
            serde_json::json!({"foreground_pid":pid,"foreground_hwnd":foreground as usize})
        );
        let _ = io::stdout().flush();
    }
    pub fn run() -> Result<(), String> {
        let mut lifetime_ms = 120_000u64;
        let mut focus_sink = false;
        let mut args = std::env::args().skip(1);
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "--focus-sink" => focus_sink = true,
                "--recovery-blocked" => RECOVERY_BLOCKED.store(true, Ordering::Release),
                "--delay-activity-ms" => {
                    let delay: u32 = args.next().ok_or("Missing activity delay")?.parse().map_err(|_| "Invalid activity delay")?;
                    if delay > 10_000 { return Err("Activity delay out of bounds".into()); }
                    DELAY_ACTIVITY_MS.store(delay, Ordering::Release);
                }
                "--guard" => GUARDED.store(true, Ordering::Release),
                "--fail-activity" => FAIL_ACTIVITY.store(true, Ordering::Release),
                "--fail-after-down" => FAIL_AFTER_DOWN.store(true, Ordering::Release),
                "--nested-only" => NESTED_ONLY.store(true, Ordering::Release),
                "--lifetime-ms" => {
                    lifetime_ms = args
                        .next()
                        .ok_or("Missing lifetime")?
                        .parse()
                        .map_err(|_| "Invalid lifetime")?
                }
                _ => return Err("Expected [--focus-sink] [--nested-only] [--guard] [--fail-after-down] [--fail-activity] [--recovery-blocked] [--delay-activity-ms 0..10000] [--lifetime-ms 1..600000]".into()),
            }
        }
        if !(1..=600_000).contains(&lifetime_ms) {
            return Err("Lifetime out of bounds".into());
        }
        let tid = unsafe { GetCurrentThreadId() };
        MAIN_THREAD.store(tid, Ordering::Release);
        let instance = unsafe { GetModuleHandleW(null()) };
        let class_name = wide("DcuoNativeSyntheticFixture");
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                wide("DCUO native bridge synthetic fixture").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                480,
                160,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        // Private fixture windows only. Never focus an external window.
        unsafe { SetForegroundWindow(hwnd) };
        if unsafe { GetForegroundWindow() } != hwnd {
            return Err("Could not foreground owned fixture window".into());
        }
        {
            std::thread::spawn(|| {
                for command in io::stdin().lock().lines() {
                    match command.as_deref() {
                        Ok("foreground") => report_foreground(),
                        Ok("ready") => {
                            RECOVERY_BLOCKED.store(false, Ordering::Release);
                            println!("{}", serde_json::json!({"ready":true}));
                            let _ = io::stdout().flush();
                        }
                        _ => break,
                    }
                }
            });
        }
        let xid =
            unsafe { GetPropW(hwnd, wide("__wine_x11_whole_window").as_ptr()) } as usize as u64;
        println!(
            "{}",
            serde_json::json!({"fixture":true,"pid":unsafe {GetCurrentProcessId()},"tid":tid,"hwnd":hwnd as usize,"xid":xid,"nested_only":NESTED_ONLY.load(Ordering::Acquire),"focus_sink":focus_sink})
        );
        io::stdout().flush().map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_millis(lifetime_ms);
        let mut message = MSG::default();
        let mut quit = false;
        while !quit && Instant::now() < deadline {
            {
                let _boundary = Boundary::enter();
                while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                    if message.message == WM_QUIT {
                        quit = true;
                        break;
                    }
                    unsafe {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        unsafe {
            DestroyWindow(hwnd);
            UnregisterClassW(class_name.as_ptr(), instance);
        }
        println!(
            "{}",
            serde_json::json!({"fixture":true,"down":DOWN.load(Ordering::Acquire),"up":UP.load(Ordering::Acquire),"target_selections":TARGET_SELECTIONS.load(Ordering::Acquire),"activity":ACTIVITY.load(Ordering::Acquire),"stopped":true})
        );
        Ok(())
    }
}

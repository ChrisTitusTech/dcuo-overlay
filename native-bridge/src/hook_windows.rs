use crate::mapping_nonce;
use dcuo_companion::native_bridge_protocol::{
    ALLOW_ACTIVITY, ALLOW_CASTS, ALLOW_EXPERIMENTAL_PAIR, ALLOW_MOVEMENT, ALLOW_TARGETING,
    Activity, Cast, Command, MAX_FRAMES, MESSAGE_NAME, MODE_FIXTURE, MODE_GAME, MODE_OBSERVE,
    MoveStep, Outcome, Page, Proof, Recovery, Reply, Request, VERSION, decode, encode,
    foreground_required,
};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    mem::size_of,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, GetLastError, HANDLE, HMODULE},
    System::{
        DataExchange::GlobalGetAtomNameW,
        Diagnostics::Debug::{ReadProcessMemory, RtlCaptureStackBackTrace},
        LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress},
        Memory::{
            FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            OpenFileMappingW, UnmapViewOfFile,
        },
        ProcessStatus::{GetModuleInformation, MODULEINFO},
        SystemInformation::GetTickCount64,
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessTimes,
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, MSG, PM_REMOVE,
        RegisterWindowMessageW,
    },
};

static IN_CALLBACK: AtomicBool = AtomicBool::new(false);
static MESSAGE: OnceLock<u32> = OnceLock::new();
static MODULE: OnceLock<Result<Module, String>> = OnceLock::new();

struct Module {
    base: usize,
    size: usize,
    fixture: bool,
    game: bool,
}
struct CallbackGuard;
impl Drop for CallbackGuard {
    fn drop(&mut self) {
        IN_CALLBACK.store(false, Ordering::Release);
    }
}
struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}
impl Mapping {
    fn open(name: &[u16]) -> Result<Self, String> {
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, name.as_ptr()) };
        if handle.is_null() {
            return Err("Cannot open bridge mapping".into());
        }
        let view = unsafe {
            MapViewOfFile(
                handle,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                size_of::<Page>(),
            )
        };
        if view.Value.is_null() {
            unsafe {
                CloseHandle(handle);
            }
            return Err("Cannot map complete bridge page".into());
        }
        Ok(Self { handle, view })
    }
    fn page(&self) -> &Page {
        unsafe { &*self.view.Value.cast::<Page>() }
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.handle);
        }
    }
}
struct PageCallback<'a>(&'a Page);
impl Drop for PageCallback<'_> {
    fn drop(&mut self) {
        self.0.callbacks.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Windows invokes this export on the selected message thread, never a loader thread.
///
/// # Safety
/// The caller must supply the Windows hook ABI and a valid MSG pointer for HC_ACTION.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DcuoNativeHook(code: i32, wparam: usize, lparam: isize) -> isize {
    // Panics must not cross the Windows callback ABI. Every path chains the hook.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if code != 0 || wparam != PM_REMOVE as usize || lparam == 0 {
            return;
        }
        if IN_CALLBACK
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let _guard = CallbackGuard;
        let message = MESSAGE.get_or_init(|| {
            let wide: Vec<u16> = MESSAGE_NAME.encode_utf16().chain(Some(0)).collect();
            unsafe { RegisterWindowMessageW(wide.as_ptr()) }
        });
        let msg = unsafe { &*(lparam as *const MSG) };
        if *message == 0
            || msg.message != *message
            || msg.lParam != VERSION as isize
            || msg.wParam > u16::MAX as usize
        {
            return;
        }
        let _ = handle_message(msg.wParam as u16);
    }));
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

fn handle_message(atom: u16) -> Result<(), String> {
    let mut wide = [0u16; 256];
    let length = unsafe { GlobalGetAtomNameW(atom, wide.as_mut_ptr(), wide.len() as i32) } as usize;
    if length == 0 || length >= wide.len() - 1 {
        return Err("Invalid bridge mapping atom".into());
    }
    let name = String::from_utf16(&wide[..length]).map_err(|_| "Invalid mapping name")?;
    let pid = unsafe { GetCurrentProcessId() };
    let nonce = mapping_nonce(&name, pid).ok_or("Mapping name is outside bridge namespace")?;
    wide[length] = 0;
    let mapping = Mapping::open(&wide[..=length])?;
    let page = mapping.page();
    page.validate()?;
    let tid = unsafe { GetCurrentThreadId() };
    let mut window_pid = 0;
    let window_tid = unsafe { GetWindowThreadProcessId(page.hwnd as _, &mut window_pid) };
    if page.process_id != pid
        || page.thread_id != tid
        || page.nonce != nonce
        || window_pid != pid
        || window_tid != tid
        || unsafe { IsWindow(page.hwnd as _) } == 0
        || page.created != process_created()?
    {
        return Err("Bridge target identity changed".into());
    }
    host_alive(page)?;
    page.callbacks.fetch_add(1, Ordering::AcqRel);
    let _callback = PageCallback(page);
    let bytes = match page.take_request() {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Ok(()),
        Err(reason) => return finish(page, 0, Outcome::Rejected, &reason, None),
    };
    // From here the callback owns EXECUTING and must publish a terminal reply or defer.
    let request = match decode::<Request>(&bytes) {
        Ok(request) => request,
        Err(reason) => return finish(page, 0, Outcome::Rejected, &reason, None),
    };
    let mut invocation = Invocation::default();
    let result = catch_unwind(AssertUnwindSafe(|| {
        process_request(page, &request, &mut invocation)
    }));
    match result {
        Ok(Ok(Some((outcome, reason, proof)))) => {
            finish(page, request.sequence, outcome, &reason, proof)
        }
        Ok(Ok(None)) => page.defer(),
        Ok(Err(reason)) => finish(
            page,
            request.sequence,
            if invocation.fresh && !invocation.started {
                Outcome::Guarded
            } else {
                Outcome::Rejected
            },
            &reason,
            None,
        ),
        Err(_) => finish(
            page,
            request.sequence,
            Outcome::Rejected,
            "Bridge callback panicked",
            None,
        ),
    }
}

type Response = Option<(Outcome, String, Option<Proof>)>;
#[derive(Default)]
struct Invocation {
    fresh: bool,
    started: bool,
}
fn process_request(
    page: &Page,
    request: &Request,
    invocation: &mut Invocation,
) -> Result<Response, String> {
    if request.sequence <= page.last_sequence.load(Ordering::Acquire) {
        return Err("Replayed bridge request".into());
    }
    // A replay can refer to an already executed request: never report it as a
    // fresh no-invocation guard rejection.
    invocation.fresh = matches!(
        request.command,
        Command::Cast { .. }
            | Command::SelectTarget { .. }
            | Command::Activity { .. }
            | Command::MoveStep { .. }
            | Command::ExitFlight { .. }
            | Command::Recover { .. }
    );
    // Validate deadlines only after excluding replays. A fresh request which
    // expires before dispatch is a known no-invocation result.
    request.validate(unsafe { GetTickCount64() })?;
    if matches!(request.command, Command::Stop | Command::Shutdown) {
        page.allow_casts.store(0, Ordering::Release);
        page.cancel_epoch.fetch_add(1, Ordering::AcqRel);
        if matches!(request.command, Command::Shutdown) {
            page.shutdown.store(1, Ordering::Release);
        }
        return Ok(Some((
            Outcome::Stopped,
            "Native bridge stopped".into(),
            None,
        )));
    }
    if page.shutdown.load(Ordering::Acquire) != 0 {
        return Err("Native bridge is shutting down".into());
    }
    if request.cancel_epoch != page.cancel_epoch.load(Ordering::Acquire) {
        return Err("Request was cancelled before callback acquisition".into());
    }
    let module = module()?;
    if page.mode == MODE_FIXTURE && !module.fixture {
        return Err("Fixture mode requires exact fixture executable name".into());
    }
    let (proof, _absolute_frames) = capture_proof(module)?;
    match &request.command {
        Command::Recover { recovery } => recover(
            page,
            recovery,
            request.cancel_epoch,
            module,
            &_absolute_frames,
        ),
        Command::Observe => {
            let reason = if module.fixture {
                let counts: unsafe extern "system" fn() -> u64 =
                    unsafe { std::mem::transmute(export(module, b"DcuoFixtureCounts\0")?) };
                let counts = unsafe { counts() };
                let selected: unsafe extern "system" fn() -> u32 =
                    unsafe { std::mem::transmute(export(module, b"DcuoFixtureTargetCount\0")?) };
                format!(
                    "Fixture observed: down={} up={} target_selections={} activity={}",
                    counts >> 32,
                    counts as u32,
                    unsafe { selected() },
                    {
                        let activity: unsafe extern "system" fn() -> u32 = unsafe {
                            std::mem::transmute(export(module, b"DcuoFixtureActivityCount\0")?)
                        };
                        unsafe { activity() }
                    }
                )
            } else {
                "Observed callback only; no activation".into()
            };
            Ok(Some((Outcome::Observed, reason, Some(proof))))
        }
        Command::MoveStep { step } => {
            if page.mode == MODE_OBSERVE
                || page.allow_casts.load(Ordering::Acquire) & ALLOW_MOVEMENT == 0
            {
                return Err("Native movement is not enabled".into());
            }
            if page.mode == MODE_GAME
                && page.allow_casts.load(Ordering::Acquire) & ALLOW_EXPERIMENTAL_PAIR == 0
            {
                return Err("Native movement requires the experimental session".into());
            }
            check_request_context(page, step.deadline_tick, request.cancel_epoch)?;
            check_foreground(page)?;
            if module.game && page.mode == MODE_GAME {
                return game_move(
                    page,
                    step,
                    request.cancel_epoch,
                    module,
                    &_absolute_frames,
                    invocation,
                );
            }
            Err("Native movement requires exact DCGAME.EXE game mode".into())
        }
        Command::ExitFlight { activity } => {
            if page.mode == MODE_OBSERVE
                || page.allow_casts.load(Ordering::Acquire) & ALLOW_MOVEMENT == 0
            {
                return Err("Native movement is not enabled".into());
            }
            if page.mode == MODE_GAME
                && page.allow_casts.load(Ordering::Acquire) & ALLOW_EXPERIMENTAL_PAIR == 0
            {
                return Err("Native movement requires the experimental session".into());
            }
            check_request_context(page, activity.deadline_tick, request.cancel_epoch)?;
            check_foreground(page)?;
            if module.game && page.mode == MODE_GAME {
                return game_exit_flight(
                    page,
                    activity,
                    request.cancel_epoch,
                    module,
                    &_absolute_frames,
                    invocation,
                );
            }
            Err("Native exit-flight requires exact DCGAME.EXE game mode".into())
        }
        Command::Activity { activity } | Command::CheckActivity { activity } => {
            let activate = matches!(request.command, Command::Activity { .. });
            if activate
                && (page.mode == MODE_OBSERVE
                    || page.allow_casts.load(Ordering::Acquire) & ALLOW_ACTIVITY == 0)
            {
                return Err("Native activity is not enabled".into());
            }
            if activate
                && page.mode == MODE_GAME
                && page.allow_casts.load(Ordering::Acquire) & ALLOW_EXPERIMENTAL_PAIR == 0
            {
                return Err("Native activity requires the experimental session".into());
            }
            check_request_context(page, activity.deadline_tick, request.cancel_epoch)?;
            check_foreground(page)?;
            if module.game && matches!(page.mode, MODE_GAME | MODE_OBSERVE) {
                return game_activity(
                    page,
                    activity,
                    request.cancel_epoch,
                    module,
                    &_absolute_frames,
                    activate,
                    invocation,
                );
            }
            if page.mode != MODE_FIXTURE || !module.fixture {
                return Err("Unsupported activity bridge mode".into());
            }
            let guard: unsafe extern "system" fn() -> u32 =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureGuard\0")?) };
            if unsafe { guard() } != 0 {
                return Err("Fixture activity preflight rejected; no events invoked".into());
            }
            let boundary: unsafe extern "system" fn() -> u32 =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureBoundary\0")?) };
            if unsafe { boundary() } != 1 {
                return Ok(None);
            }
            if !activate {
                return Ok(Some((
                    Outcome::Observed,
                    "Fixture activity checked; no events invoked".into(),
                    Some(proof),
                )));
            }
            host_alive(page)?;
            check_activity_permission(page, activity, request.cancel_epoch)?;
            type Axis = unsafe extern "system" fn(*mut c_void, i32, u64, f32, f32, i32) -> i32;
            let axis: Axis =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureActivity\0")?) };
            invocation.started = true;
            if unsafe { axis(module.base as _, 0, 16048, 0.25, 1.0 / 60.0, 0) } != 1 {
                return Err("Fixture activity postcondition failed; outcome unknown".into());
            }
            Ok(Some((
                Outcome::ActivityRecorded,
                "Fixture native activity recorded".into(),
                Some(proof),
            )))
        }
        Command::Cast { cast }
        | Command::Check { cast }
        | Command::SelectTarget { cast }
        | Command::CheckTarget { cast } => {
            let selecting = matches!(
                request.command,
                Command::SelectTarget { .. } | Command::CheckTarget { .. }
            );
            let activate = matches!(
                request.command,
                Command::Cast { .. } | Command::SelectTarget { .. }
            );
            let permission = if selecting {
                ALLOW_TARGETING
            } else {
                ALLOW_CASTS
            };
            if activate && page.mode == MODE_OBSERVE {
                return Err("Observe mode refuses all casts".into());
            }
            if activate && page.allow_casts.load(Ordering::Acquire) & permission == 0 {
                return Err("Native casts are not enabled".into());
            }
            let epoch = request.cancel_epoch;
            check_context(page, cast, epoch)?;
            if module.game && matches!(page.mode, MODE_GAME | MODE_OBSERVE) {
                return game_request(
                    page,
                    cast,
                    epoch,
                    module,
                    &_absolute_frames,
                    (activate, selecting),
                    invocation,
                );
            }
            if page.mode != MODE_FIXTURE || !module.fixture {
                return Err("Unsupported native bridge mode".into());
            }
            if !activate {
                return Ok(Some((
                    Outcome::Observed,
                    "Fixture validation only".into(),
                    Some(proof),
                )));
            }
            check_foreground(page)?;
            let guard: unsafe extern "system" fn() -> u32 =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureGuard\0")?) };
            if unsafe { guard() } != 0 {
                return Err("Fixture preflight guard rejected; no events invoked".into());
            }
            if selecting {
                let boundary: unsafe extern "system" fn() -> u32 =
                    unsafe { std::mem::transmute(export(module, b"DcuoFixtureBoundary\0")?) };
                check_permission(page, cast, epoch, ALLOW_TARGETING)?;
                if unsafe { boundary() } != 1 {
                    return Ok(None);
                }
                let select: unsafe extern "system" fn(u64) -> u32 =
                    unsafe { std::mem::transmute(export(module, b"DcuoFixtureSelectTarget\0")?) };
                invocation.started = true;
                if unsafe { select(cast.context.target) } != 1 {
                    return Err("Fixture rejected target selection".into());
                }
                return Ok(Some((
                    Outcome::TargetSelected,
                    "Fixture selected target".into(),
                    Some(proof),
                )));
            }
            let boundary: unsafe extern "system" fn() -> u32 =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureBoundary\0")?) };
            if unsafe { boundary() } != 1 {
                check_active(page, cast, epoch)?;
                return Ok(None);
            }
            let dispatch: unsafe extern "system" fn(u32, u32) -> u32 =
                unsafe { std::mem::transmute(export(module, b"DcuoFixtureDispatch\0")?) };
            check_active(page, cast, epoch)?;
            invocation.started = true;
            let down = unsafe { dispatch(cast.slot.number() as u32, 1) };
            // A paired fixture release is mandatory even if cancellation arrives after down.
            let up = unsafe { dispatch(cast.slot.number() as u32, 6) };
            if down != 1 || up != 1 {
                return Err("Fixture rejected an activation event".into());
            }
            check_active(page, cast, epoch)?;
            Ok(Some((
                Outcome::EventsDispatched,
                "Fixture down/up events accepted".into(),
                Some(proof),
            )))
        }
        Command::Stop | Command::Shutdown => unreachable!(),
    }
}

fn recover(
    page: &Page,
    recovery: &Recovery,
    epoch: u64,
    module: &Module,
    frames: &[u64],
) -> Result<Response, String> {
    // Recovery only observes quiescence. A restricted activity session
    // must also prove retirement without acquiring cast permission.
    if page.allow_casts.load(Ordering::Acquire) & (ALLOW_CASTS | ALLOW_ACTIVITY) == 0
        || (page.mode != MODE_FIXTURE
            && (page.mode != MODE_GAME
                || page.allow_casts.load(Ordering::Acquire) & ALLOW_EXPERIMENTAL_PAIR == 0))
    {
        return Err("Native recovery requires an enabled experimental session".into());
    }
    if matches!(
        recovery.scope,
        dcuo_companion::native_bridge_protocol::RecoveryScope::Noncombat
    ) && page.allow_casts.load(Ordering::Acquire) & (ALLOW_CASTS | ALLOW_TARGETING) != 0
    {
        return Err("Noncombat recovery requires a restricted helper".into());
    }
    check_request_context(page, recovery.deadline_tick, epoch)?;
    host_alive(page)?;
    check_foreground(page)?;
    let retired = recovery.retired;
    if retired.process_id == page.host_process_id && retired.created == page.host_created {
        return Err("Recovery cannot retire its own host".into());
    }
    // Killing a Wine launcher alone is not sufficient evidence. Query the
    // actual Windows host identity and reject access errors or a live host.
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            retired.process_id,
        )
    };
    if process.is_null() {
        if unsafe { GetLastError() } != 87 {
            return Err("Previous native host retirement is not proven".into());
        }
    } else {
        let mut created = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let known =
            unsafe { GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user) }
                != 0;
        let tick = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        let exited = unsafe { WaitForSingleObject(process, 0) } == 0;
        unsafe { CloseHandle(process) };
        if !known || (tick == retired.created && !exited) {
            return Err("Previous native host is still active or unknown".into());
        }
    }
    if module.fixture && page.mode == MODE_FIXTURE {
        let ready: unsafe extern "system" fn() -> u32 =
            unsafe { std::mem::transmute(export(module, b"DcuoFixtureRecovery\0")?) };
        if unsafe { ready() } != 1 {
            return Err("Fixture recovery is not quiescent".into());
        }
        check_request_context(page, recovery.deadline_tick, epoch)?;
        let (proof, _) = capture_proof(module)?;
        return Ok(Some((
            Outcome::Recovered,
            "Previous host retired; fixture inputs quiescent".into(),
            Some(proof),
        )));
    }
    if !module.game {
        return Err("Unsupported native recovery build".into());
    }
    use dcuo_companion::native_game;
    let frames: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    if !boundary.safe() {
        return Ok(None);
    }
    native_game::recovery::verify(module.base, &recovery.context, &recovery.scope, local_read)?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    if !boundary.safe() {
        return Ok(None);
    }
    host_alive(page)?;
    check_request_context(page, recovery.deadline_tick, epoch)?;
    Ok(Some((
        Outcome::Recovered,
        "Previous host retired; released inputs, empty queue and required gameplay checks proven"
            .into(),
        Some(boundary.report()),
    )))
}

fn check_active(page: &Page, cast: &Cast, epoch: u64) -> Result<(), String> {
    check_permission(page, cast, epoch, ALLOW_CASTS)
}
fn check_permission(page: &Page, cast: &Cast, epoch: u64, permission: u32) -> Result<(), String> {
    check_context(page, cast, epoch)?;
    if page.allow_casts.load(Ordering::Acquire) & permission == 0 {
        return Err("Native cast cancelled".into());
    }
    Ok(())
}
fn check_context(page: &Page, cast: &Cast, epoch: u64) -> Result<(), String> {
    check_request_context(page, cast.deadline_tick, epoch)
}
fn check_request_context(page: &Page, deadline_tick: u64, epoch: u64) -> Result<(), String> {
    if page.shutdown.load(Ordering::Acquire) != 0
        || page.cancel_epoch.load(Ordering::Acquire) != epoch
    {
        return Err("Native request cancelled".into());
    }
    if unsafe { GetTickCount64() } >= deadline_tick {
        return Err("Native cast expired".into());
    }
    Ok(())
}

fn check_activity_permission(page: &Page, activity: &Activity, epoch: u64) -> Result<(), String> {
    check_request_context(page, activity.deadline_tick, epoch)?;
    if page.allow_casts.load(Ordering::Acquire) & ALLOW_ACTIVITY == 0 {
        return Err("Native activity cancelled".into());
    }
    Ok(())
}

const VK_W: u16 = 0x57;
const VK_A: u16 = 0x41;
const VK_S: u16 = 0x53;
const VK_D: u16 = 0x44;

fn held_key_name(key: u16) -> String {
    match key {
        VK_SHIFT => "Shift".into(),
        VK_CONTROL => "Ctrl".into(),
        VK_MENU => "Alt".into(),
        VK_LWIN => "LWin".into(),
        VK_RWIN => "RWin".into(),
        VK_W => "W".into(),
        VK_A => "A".into(),
        VK_S => "S".into(),
        VK_D => "D".into(),
        0x30..=0x39 => (key as u8 as char).to_string(),
        _ => format!("0x{key:X}"),
    }
}

fn should_check_key(key: u16, ignore_win: bool) -> bool {
    !(ignore_win && matches!(key, VK_LWIN | VK_RWIN))
}

fn ignore_win_keys(page: &Page) -> bool {
    // Super/Win is a window-manager modifier that can latch in Wine/X11 while
    // switching windows in background mode; it is not a DCUO combat modifier.
    // Foreground-only mode still checks VK_LWIN/VK_RWIN.
    !foreground_required(page.mode, page.allow_casts.load(Ordering::Acquire))
}

fn format_held_keys(keys: &[u16], is_down: impl Fn(u16) -> bool) -> Option<String> {
    let mut held = Vec::new();
    for &key in keys {
        if is_down(key) {
            held.push(held_key_name(key));
        }
    }
    if held.is_empty() {
        None
    } else {
        Some(held.join("+"))
    }
}

fn check_no_held_keys(page: &Page, keys: &[u16], prefix: &str) -> Result<(), String> {
    let ignore_win = ignore_win_keys(page);
    if let Some(held) = format_held_keys(keys, |key| {
        should_check_key(key, ignore_win) && unsafe { GetAsyncKeyState(i32::from(key)) } < 0
    }) {
        return Err(format!("{prefix} (held: {held})"));
    }
    Ok(())
}

fn game_activity(
    page: &Page,
    activity: &Activity,
    epoch: u64,
    module: &Module,
    frames: &[u64],
    activate: bool,
    invocation: &mut Invocation,
) -> Result<Response, String> {
    use dcuo_companion::native_game;
    let frames: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    if !boundary.safe() {
        check_request_context(page, activity.deadline_tick, epoch)?;
        return Ok(None);
    }
    let mut plan = native_game::activity::prepare(module.base, &activity.context, local_read)?;
    plan.reread_validate(local_read)?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    plan.addresses(&boundary)?;
    check_request_context(page, activity.deadline_tick, epoch)?;
    if !activate {
        return Ok(Some((
            Outcome::Observed,
            "Native activity path validated; no event invoked".into(),
            Some(boundary.report()),
        )));
    }
    host_alive(page)?;
    check_foreground(page)?;
    check_no_held_keys(
        page,
        &[VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN],
        "Physical modifier conflicts with native activity",
    )?;
    plan.reread_validate(local_read)?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    let addresses = plan.addresses(&boundary)?;
    check_activity_permission(page, activity, epoch)?;
    type Axis = unsafe extern "system" fn(*mut c_void, i32, u64, f32, f32, i32) -> i32;
    let axis: Axis = unsafe { std::mem::transmute(addresses.axis()) };
    invocation.started = true;
    let consumed = unsafe {
        axis(
            addresses.interaction() as _,
            addresses.controller_id(),
            addresses.key(),
            0.25,
            1.0 / 60.0,
            0,
        )
    };
    let observed =
        native_game::activity::verify_recorded(module.base, local_read).map_err(|error| {
            page.allow_casts.store(0, Ordering::Release);
            format!("Native activity postcondition unconfirmed: {error}; outcome unknown")
        })?;
    if consumed != 1 {
        page.allow_casts.store(0, Ordering::Release);
        return Err("Native activity routing was not confirmed; outcome unknown".into());
    }
    Ok(Some((
        Outcome::ActivityRecorded,
        format!(
            "Native activity recorded; idle {:.3}s, Away {} (normal tick confirmation pending)",
            observed.elapsed, observed.away
        ),
        Some(boundary.report()),
    )))
}

fn game_move(
    page: &Page,
    step: &MoveStep,
    epoch: u64,
    module: &Module,
    frames: &[u64],
    invocation: &mut Invocation,
) -> Result<Response, String> {
    use dcuo_companion::native_game;
    let frames: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    if !boundary.safe() {
        check_request_context(page, step.deadline_tick, epoch)?;
        return Ok(None);
    }
    let mut plan = native_game::movement::prepare(module.base, &step.context, local_read)?;
    plan.reread_validate(local_read)?;
    if plan.flight_active() {
        return Ok(Some((
            Outcome::FlightModeActive,
            "Flight/supermove mode active; movement deferred until grounded".into(),
            Some(boundary.report()),
        )));
    }
    host_alive(page)?;
    check_foreground(page)?;
    check_no_held_keys(
        page,
        &[
            VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_W, VK_A, VK_S, VK_D,
        ],
        "Physical key conflicts with camp return",
    )?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    let addresses = plan.addresses(&boundary)?;
    check_request_context(page, step.deadline_tick, epoch)?;
    if page.allow_casts.load(Ordering::Acquire) & (ALLOW_MOVEMENT | ALLOW_EXPERIMENTAL_PAIR)
        != (ALLOW_MOVEMENT | ALLOW_EXPERIMENTAL_PAIR)
    {
        return Err("Native movement permission revoked before dispatch".into());
    }
    let steering = addresses.compute_steering(
        step.target,
        step.arrival_radius,
        step.heading_bias,
        local_read,
    )?;
    let (forward, strafe, distance) = match steering {
        native_game::movement::Steering::Arrived { distance } => {
            return Ok(Some((
                Outcome::MoveRecorded,
                format!("Arrived at camp ({distance:.0}u)"),
                Some(boundary.report()),
            )));
        }
        native_game::movement::Steering::Move {
            forward,
            strafe,
            distance,
        } => (forward, strafe, distance),
    };
    type Axis = unsafe extern "system" fn(*mut c_void, i32, u64, f32, f32, i32) -> i32;
    let axis: Axis = unsafe { std::mem::transmute(addresses.axis()) };
    invocation.started = true;
    let mut cy = 0;
    let mut cx = 0;
    if forward.abs() > 0.01 {
        cy = unsafe {
            axis(
                addresses.interaction() as _,
                addresses.controller_id(),
                addresses.left_y_key(),
                forward,
                1.0 / 60.0,
                0,
            )
        };
    }
    if strafe.abs() > 0.01 {
        cx = unsafe {
            axis(
                addresses.interaction() as _,
                addresses.controller_id(),
                addresses.left_x_key(),
                strafe,
                1.0 / 60.0,
                0,
            )
        };
    }
    Ok(Some((
        Outcome::MoveRecorded,
        format!("Camp step ({distance:.0}u, fwd={forward:.2}, str={strafe:.2}, c={cy}/{cx})"),
        Some(boundary.report()),
    )))
}

fn game_exit_flight(
    page: &Page,
    activity: &Activity,
    epoch: u64,
    module: &Module,
    frames: &[u64],
    invocation: &mut Invocation,
) -> Result<Response, String> {
    use dcuo_companion::native_game;
    let frames: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    if !boundary.safe() {
        check_request_context(page, activity.deadline_tick, epoch)?;
        return Ok(None);
    }
    let mut plan =
        native_game::movement::prepare_exit_flight(module.base, &activity.context, local_read)?;
    plan.reread_validate(local_read)?;
    host_alive(page)?;
    check_foreground(page)?;
    check_no_held_keys(
        page,
        &[VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN],
        "Physical modifier conflicts with exit flight",
    )?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    let addresses = plan.addresses(&boundary)?;
    check_request_context(page, activity.deadline_tick, epoch)?;
    if page.allow_casts.load(Ordering::Acquire) & (ALLOW_MOVEMENT | ALLOW_EXPERIMENTAL_PAIR)
        != (ALLOW_MOVEMENT | ALLOW_EXPERIMENTAL_PAIR)
    {
        return Err("Native movement permission revoked before exiting flight".into());
    }
    type Event = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);
    let dispatch: Event = unsafe { std::mem::transmute(addresses.process_event()) };
    let mut parameters = native_game::Parameters::default();
    invocation.started = true;
    unsafe {
        dispatch(
            addresses.input() as _,
            addresses.down() as _,
            parameters.as_mut_ptr(),
        );
    }
    // Always invoke matching release event even if Stop/expiry arrived after Down.
    let mut release_parameters = native_game::Parameters::default();
    unsafe {
        dispatch(
            addresses.input() as _,
            addresses.up() as _,
            release_parameters.as_mut_ptr(),
        );
    }
    Ok(Some((
        Outcome::FlightExited,
        "Original SupermoveDown/SupermoveUp events invoked to exit flight mode".into(),
        Some(boundary.report()),
    )))
}

fn local_read(address: usize, size: usize) -> Result<Vec<u8>, String> {
    if size == 0 || size > 4096 || address < 0x10000 || address.checked_add(size).is_none() {
        return Err("Invalid local native read".into());
    }
    let mut bytes = vec![0; size];
    let mut count = 0;
    if unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as *const c_void,
            bytes.as_mut_ptr().cast(),
            size,
            &mut count,
        )
    } == 0
        || count != size
    {
        return Err("Native object unreadable".into());
    }
    Ok(bytes)
}
fn host_alive(page: &Page) -> Result<(), String> {
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            page.host_process_id,
        )
    };
    if process.is_null() {
        return Err("Native host is no longer available".into());
    }
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok =
        unsafe { GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user) } != 0;
    let alive = unsafe { WaitForSingleObject(process, 0) } == 258;
    unsafe { CloseHandle(process) };
    let created = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    if !ok || !alive || created != page.host_created {
        return Err("Native host identity/lifetime changed".into());
    }
    Ok(())
}

fn check_foreground(page: &Page) -> Result<(), String> {
    if foreground_required(page.mode, page.allow_casts.load(Ordering::Acquire))
        && unsafe { GetForegroundWindow() } != page.hwnd as _
    {
        return Err("Selected game is not foreground".into());
    }
    Ok(())
}

fn game_request(
    page: &Page,
    cast: &Cast,
    epoch: u64,
    module: &Module,
    frames: &[u64],
    operation: (bool, bool),
    invocation: &mut Invocation,
) -> Result<Response, String> {
    let (activate, selecting) = operation;
    use dcuo_companion::{combat, combat_dispatch, native, native_game};
    use std::time::{Duration, Instant};
    let started = Instant::now();
    let absolute: Vec<usize> = frames.iter().map(|p| *p as usize).collect();
    let proof = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &absolute,
        local_read,
    )?;
    if !proof.safe() {
        check_context(page, cast, epoch)?;
        return Ok(None);
    }
    check_foreground(page)?;
    let remaining = cast
        .deadline_tick
        .saturating_sub(unsafe { GetTickCount64() });
    if remaining == 0 {
        return Err("Native validation deadline expired".into());
    }
    let rule = cast
        .config
        .rules
        .iter()
        .find(|r| r.id == cast.rule_id && r.enabled)
        .ok_or("Native rule unavailable")?;
    let c = &cast.context;
    let intent = combat::Intent {
        rule_id: cast.rule_id,
        config_version: cast.config.version,
        config_signature: serde_json::to_string(&cast.config).map_err(|e| e.to_string())?,
        binding: combat::Binding {
            pid: page.process_id,
            process_start: page.created,
            build: native::PROFILE_ID.into(),
            profile: native::COMBAT_ACTION_PROFILE.into(),
            session: c.session,
            world: c.world,
            owner: c.owner,
            pawn: c.pawn,
            context_generation: c.generation,
        },
        sequence: 1,
        expires_at: Instant::now() + Duration::from_millis(remaining),
        action: rule.action.clone(),
        target: Some(combat::EntityKey {
            object_index: c.target_index,
            object_id: c.target_id,
            lifetime: c.target,
        }),
    };
    if selecting {
        combat_dispatch::revalidate_in_process(
            module.base,
            &cast.config,
            &intent,
            true,
            || check_context(page, cast, epoch).is_err(),
            local_read,
        )?;
        let mut plan = native_game::target::prepare(module.base, c, local_read)?;
        plan.reread_validate(local_read)?;
        let (_, frames) = capture_proof(module)?;
        let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
        let boundary = native_game::inspect_boundary(
            module.base,
            unsafe { GetCurrentThreadId() },
            &frames,
            local_read,
        )?;
        plan.addresses(&boundary)?;
        check_context(page, cast, epoch)?;
        if !activate {
            return Ok(Some((
                Outcome::Observed,
                "Native target selection validated; no event invoked".into(),
                Some(boundary.report()),
            )));
        }
        host_alive(page)?;
        check_foreground(page)?;
        check_no_held_keys(
            page,
            &[
                VK_SHIFT,
                VK_CONTROL,
                VK_MENU,
                VK_LWIN,
                VK_RWIN,
                u16::from(b'2'),
                u16::from(b'3'),
            ],
            "Physical ability or modifier input conflicts with selection",
        )?;
        plan.reread_validate(local_read)?;
        let (_, frames) = capture_proof(module)?;
        let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
        let boundary = native_game::inspect_boundary(
            module.base,
            unsafe { GetCurrentThreadId() },
            &frames,
            local_read,
        )?;
        let addresses = plan.addresses(&boundary)?;
        check_permission(page, cast, epoch, ALLOW_TARGETING)?;
        type Event = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);
        let dispatch: Event = unsafe { std::mem::transmute(addresses.process_event()) };
        let mut params = addresses.parameters();
        invocation.started = true;
        unsafe {
            dispatch(
                addresses.mode() as _,
                addresses.function() as _,
                params.as_mut_ptr(),
            );
        }
        return Ok(Some((
            Outcome::TargetSelected,
            "Original target-selection event invoked; fresh target observation required".into(),
            Some(boundary.report()),
        )));
    }
    let mut plan = native_game::prepare_call(module.base, c, cast.slot, local_read)?;
    plan.reread_validate(local_read)?;
    let (_, current_stack) = capture_proof(module)?;
    let stack: Vec<usize> = current_stack.iter().map(|p| *p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &stack,
        local_read,
    )?;
    plan.addresses(&boundary)?;
    check_context(page, cast, epoch)?;
    combat_dispatch::revalidate_in_process(
        module.base,
        &cast.config,
        &intent,
        false,
        || check_context(page, cast, epoch).is_err(),
        local_read,
    )
    .map_err(|reason| format!("Native event metadata validated; combat guard: {reason}"))?;
    if !activate {
        return Ok(Some((
            Outcome::Observed,
            format!(
                "Native dispatch contract validated in {}ms; no events invoked",
                started.elapsed().as_millis()
            ),
            Some(boundary.report()),
        )));
    }
    // Validation is available now; activation stays closed until the complete
    // event-pair lifetime/release scope has demonstrated acceptance.
    if !dcuo_companion::native_game::PAIR_LIFETIME_PROVEN
        && page.allow_casts.load(Ordering::Acquire) & ALLOW_EXPERIMENTAL_PAIR == 0
    {
        return Err("Native pair lifetime/release contract is not validated".into());
    }
    check_active(page, cast, epoch)?;
    host_alive(page)?;
    check_foreground(page)?;
    let key = u16::from(b'0' + cast.slot.number());
    check_no_held_keys(
        page,
        &[key, VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN],
        "Requested ability or modifier key is physically held",
    )?;
    plan.reread_validate(local_read)?;
    let (_, frames) = capture_proof(module)?;
    let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
    let boundary = native_game::inspect_boundary(
        module.base,
        unsafe { GetCurrentThreadId() },
        &frames,
        local_read,
    )?;
    check_active(page, cast, epoch)?;
    let addresses = plan.addresses(&boundary)?;
    if page.shutdown.load(Ordering::Acquire) != 0
        || page.cancel_epoch.load(Ordering::Acquire) != epoch
        || page.allow_casts.load(Ordering::Acquire) & ALLOW_CASTS == 0
    {
        return Err("Native request cancelled before invocation".into());
    }
    // Exact-build, semantically validated original zero-parameter script
    // entries on the proven thread. Mark uncertainty before crossing into game code.
    type Event = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void);
    let dispatch: Event = unsafe { std::mem::transmute(addresses.process_event()) };
    let before = experimental_observation(c, cast.slot);
    let mut parameters = native_game::Parameters::default();
    invocation.started = true;
    unsafe {
        dispatch(
            addresses.input() as _,
            addresses.down() as _,
            parameters.as_mut_ptr(),
        );
    }
    let after_down = experimental_observation(c, cast.slot);
    // Cleanup is required after accepted Down, even if Stop/expiry arrives.
    // Resolve again without renewing permission for another activation; never
    // call an old input object after its owner/lifetime changes.
    let release = (|| {
        let release_plan = native_game::prepare_call(module.base, c, cast.slot, local_read)?;
        let (_, frames) = capture_proof(module)?;
        let frames: Vec<usize> = frames.into_iter().map(|p| p as usize).collect();
        let boundary = native_game::inspect_boundary(
            module.base,
            unsafe { GetCurrentThreadId() },
            &frames,
            local_read,
        )?;
        let release = release_plan.addresses(&boundary)?;
        if release.input() != addresses.input()
            || release.up() != addresses.up()
            || release.process_event() != addresses.process_event()
        {
            return Err("Native release owner changed".into());
        }
        let mut parameters = native_game::Parameters::default();
        unsafe {
            dispatch(
                release.input() as _,
                release.up() as _,
                parameters.as_mut_ptr(),
            );
        }
        Ok::<_, String>(())
    })();
    if let Err(error) = release {
        page.allow_casts.store(0, Ordering::Release);
        return Err(format!(
            "Down invoked; matching release could not be validated: {error}; outcome unknown"
        ));
    }
    native_game::verify_released(module.base, c, cast.slot, local_read).map_err(|error| {
        page.allow_casts.store(0, Ordering::Release);
        format!("Release postcondition unconfirmed: {error}; outcome unknown")
    })?;
    Ok(Some((
        Outcome::EventsDispatched,
        format!(
            "Original ability events dispatched in {}ms; release bit clear; before={before}, after_down={after_down}, after_up={}; cast outcome unconfirmed",
            started.elapsed().as_millis(),
            experimental_observation(c, cast.slot)
        ),
        Some(boundary.report()),
    )))
}

fn experimental_observation(
    c: &dcuo_companion::native_bridge_protocol::GameContext,
    slot: dcuo_companion::native_bridge_protocol::Slot,
) -> String {
    let read_word = |offset: usize| -> Option<u32> {
        let bytes = local_read((c.pawn as usize).checked_add(offset)?, 4).ok()?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let combo = (|| {
        let bytes = local_read((c.pawn as usize).checked_add(0xb7c)?, 8).ok()?;
        let address = usize::try_from(u64::from_le_bytes(bytes.try_into().ok()?)).ok()?;
        Some(local_read(address.checked_add(0x68)?, 1).ok()?[0])
    })();
    format!(
        "held={:?}/selection={combo:?}/queue={:?}:{:?}",
        read_word(0xbb8 + usize::from(slot.number() + 19) * 4).map(|v| v & 1),
        read_word(0x1120),
        read_word(0x1124)
    )
}

fn finish(
    page: &Page,
    sequence: u64,
    outcome: Outcome,
    reason: &str,
    proof: Option<Proof>,
) -> Result<(), String> {
    let reason: String = reason.chars().take(256).collect();
    let reply = Reply {
        version: VERSION,
        sequence,
        tick: unsafe { GetTickCount64() },
        outcome,
        reason,
        proof,
        identity: None,
        host: None,
    };
    let bytes = encode(&reply)?;
    page.last_sequence.fetch_max(sequence, Ordering::AcqRel);
    page.finish(&bytes)
}

fn process_created() -> Result<u64, String> {
    let mut created = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err("Cannot verify process creation time".into());
    }
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn module() -> Result<&'static Module, String> {
    MODULE
        .get_or_init(|| {
            let handle = unsafe { GetModuleHandleW(null()) };
            if handle.is_null() {
                return Err("Cannot resolve executable module".into());
            }
            let mut info = MODULEINFO::default();
            if unsafe {
                GetModuleInformation(
                    GetCurrentProcess(),
                    handle,
                    &mut info,
                    size_of::<MODULEINFO>() as u32,
                )
            } == 0
            {
                return Err("Cannot bound executable module".into());
            }
            let mut path = [0u16; 32768];
            let len = unsafe { GetModuleFileNameW(handle, path.as_mut_ptr(), path.len() as u32) }
                as usize;
            if len == 0 || len >= path.len() {
                return Err("Cannot identify executable file".into());
            }
            let path = String::from_utf16(&path[..len]).map_err(|_| "Invalid executable path")?;
            let basename = path.rsplit(['\\', '/']).next().unwrap_or("");
            let fixture = basename.eq_ignore_ascii_case("dcuo-native-fixture.exe");
            let mut game = false;
            if basename.eq_ignore_ascii_case("DCGAME.EXE") {
                let metadata =
                    std::fs::metadata(&path).map_err(|_| "Cannot inspect game executable")?;
                if metadata.len() > 64 * 1024 * 1024 {
                    return Err("Game executable exceeds hash bound".into());
                }
                let bytes = std::fs::read(&path).map_err(|_| "Cannot hash game executable")?;
                game = format!("{:x}", Sha256::digest(&bytes))
                    == "5138121473841e2edd43e68e71030e9e04044e814499a0c374b7a7480810642d";
                if !game {
                    return Err("Unsupported game executable build".into());
                }
                crate::image::verify_code(&bytes, info.lpBaseOfDll as usize, |address, size| {
                    if size == 0 || size > 65536 {
                        return Err("Code verification read exceeds bound".into());
                    }
                    let mut value = vec![0; size];
                    let mut count = 0;
                    if unsafe {
                        ReadProcessMemory(
                            GetCurrentProcess(),
                            address as _,
                            value.as_mut_ptr().cast(),
                            size,
                            &mut count,
                        )
                    } == 0
                        || count != size
                    {
                        return Err("Cannot verify loaded executable code".into());
                    }
                    Ok(value)
                })?;
            }
            if !fixture && !game {
                return Err("Unsupported bridge executable".into());
            }
            Ok(Module {
                base: info.lpBaseOfDll as usize,
                size: info.SizeOfImage as usize,
                fixture,
                game,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn read_u64(module: &Module, rva: usize, length: usize) -> Result<u64, String> {
    if rva.checked_add(length).is_none_or(|end| end > module.size) || length > 8 {
        return Err("Observation exceeds executable image".into());
    }
    let mut bytes = [0u8; 8];
    let mut read = 0;
    if unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            (module.base + rva) as *const c_void,
            bytes.as_mut_ptr().cast(),
            length,
            &mut read,
        )
    } == 0
        || read != length
    {
        return Err("Cannot read bounded thread observation".into());
    }
    Ok(u64::from_le_bytes(bytes))
}

fn capture_proof(module: &Module) -> Result<(Proof, Vec<u64>), String> {
    let mut stack = [null_mut(); MAX_FRAMES];
    let count =
        unsafe { RtlCaptureStackBackTrace(0, MAX_FRAMES as u32, stack.as_mut_ptr(), null_mut()) }
            as usize;
    let absolute_frames: Vec<u64> = stack[..count.min(MAX_FRAMES)]
        .iter()
        .map(|ptr| *ptr as u64)
        .collect();
    let frames: Vec<u64> = stack[..count.min(MAX_FRAMES)]
        .iter()
        .filter_map(|ptr| {
            let rva = (*ptr as usize).checked_sub(module.base)?;
            (rva < module.size).then_some(rva as u64)
        })
        .collect();
    let tid = unsafe { GetCurrentThreadId() };
    let main_thread = if module.game {
        read_u64(module, 0x20998c8, 8)? as u32
    } else {
        tid
    };
    let vm_depth = if module.game {
        read_u64(module, 0x2183138, 4)? as u32
    } else {
        0
    };
    // This is observation evidence only. Native game calls remain disabled.
    let top_level = module.game
        && tid == main_thread
        && vm_depth == 0
        && matches!(frames.first(), Some(0x23b36f | 0x23b3a4))
        && frames.get(1) == Some(&0xa2035f)
        && frames.get(2) == Some(&0xa18805)
        && read_u64(module, 0x20998c8, 8)? == u64::from(main_thread)
        && read_u64(module, 0x2183138, 4)? == 0;
    let top_level = if module.fixture {
        let boundary: unsafe extern "system" fn() -> u32 =
            unsafe { std::mem::transmute(export(module, b"DcuoFixtureBoundary\0")?) };
        unsafe { boundary() == 1 }
    } else {
        top_level
    };
    Ok((
        Proof {
            process_id: unsafe { GetCurrentProcessId() },
            callback_thread: tid,
            main_thread,
            top_level,
            vm_depth,
            frames,
            fixture: module.fixture,
        },
        absolute_frames,
    ))
}

fn export(module: &Module, name: &[u8]) -> Result<unsafe extern "system" fn() -> isize, String> {
    if !module.fixture {
        return Err("Fixture exports refused outside fixture process".into());
    }
    unsafe { GetProcAddress(module.base as HMODULE, name.as_ptr()) }
        .ok_or_else(|| "Required fixture export unavailable".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_held_keys_reports_all_pressed_names() {
        assert_eq!(
            format_held_keys(&[VK_SHIFT, VK_CONTROL, VK_W], |_| false),
            None
        );
        assert_eq!(
            format_held_keys(
                &[
                    VK_SHIFT,
                    VK_CONTROL,
                    VK_MENU,
                    VK_LWIN,
                    VK_RWIN,
                    VK_W,
                    u16::from(b'2')
                ],
                |key| matches!(key, VK_SHIFT | VK_MENU | VK_W)
            ),
            Some("Shift+Alt+W".into())
        );
        assert_eq!(held_key_name(u16::from(b'3')), "3");
    }

    #[test]
    fn should_check_key_skips_win_keys_only_when_ignored() {
        assert!(should_check_key(VK_LWIN, false));
        assert!(should_check_key(VK_RWIN, false));
        assert!(!should_check_key(VK_LWIN, true));
        assert!(!should_check_key(VK_RWIN, true));
        assert!(should_check_key(VK_SHIFT, true));
        assert!(should_check_key(VK_CONTROL, true));
        assert!(should_check_key(VK_MENU, true));
        assert!(should_check_key(VK_W, true));
    }
}

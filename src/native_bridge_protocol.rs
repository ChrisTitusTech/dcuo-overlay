//! Bounded native bridge wire format and single-request shared mailbox.
//! This owns bridge memory only. It never reads or writes game objects.
use crate::combat::Config;
use serde::{Deserialize, Serialize};
use std::{
    cell::UnsafeCell,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
};

pub const VERSION: u32 = 10;
pub const MAX_PACKET: usize = 16 * 1024;
pub const MAX_FRAMES: usize = 48;
pub const MAX_DEADLINE_MS: u64 = 500;
pub const MESSAGE_NAME: &str = "DcuoNativeBridge.Request.v10";
pub const MAPPING_PREFIX: &str = "Local\\DcuoNativeBridge-";
pub const MAGIC: [u8; 8] = *b"DCUONB10";
pub const ALLOW_CASTS: u32 = 1;
pub const ALLOW_TARGETING: u32 = 2;
pub const ALLOW_EXPERIMENTAL_PAIR: u32 = 4;
pub const ALLOW_BACKGROUND: u32 = 8;
pub const ALLOW_ACTIVITY: u32 = 16;
pub const ALLOW_MOVEMENT: u32 = 32;
/// Desktop input and observation never inherit native background permission.
/// Only an explicitly enabled experimental game bridge or owned fixture can.
pub fn foreground_required(mode: u32, permissions: u32) -> bool {
    permissions & ALLOW_BACKGROUND == 0
        || !(mode == MODE_FIXTURE
            || (mode == MODE_GAME && permissions & ALLOW_EXPERIMENTAL_PAIR != 0))
}

pub const IDLE: u32 = 0;
pub const WRITING: u32 = 1;
pub const PENDING: u32 = 2;
pub const EXECUTING: u32 = 3;
pub const REPLIED: u32 = 4;
const READING_REQUEST: u32 = 5;
const WRITING_REPLY: u32 = 6;
const READING_REPLY: u32 = 7;
pub const MODE_OBSERVE: u32 = 0;
pub const MODE_GAME: u32 = 1;
pub const MODE_FIXTURE: u32 = 2;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    Two,
    Three,
}
impl Slot {
    pub fn number(self) -> u8 {
        match self {
            Self::Two => 2,
            Self::Three => 3,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GameContext {
    pub session: u64,
    pub generation: u64,
    pub world: u64,
    pub pawn: u64,
    pub owner: u64,
    pub target: u64,
    pub target_id: u64,
    pub target_index: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cast {
    pub slot: Slot,
    pub context: GameContext,
    pub config: Config,
    pub rule_id: u64,
    // Absolute helper GetTickCount64 deadline; never restarted on receipt.
    pub deadline_tick: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub context: GameContext,
    pub deadline_tick: u64,
}
impl Activity {
    fn validate(&self, now_tick: u64) -> Result<(), String> {
        let c = &self.context;
        if self.deadline_tick <= now_tick
            || self.deadline_tick - now_tick > MAX_DEADLINE_MS
            || [c.session, c.world, c.pawn, c.owner].contains(&0)
            || c.target != 0
            || c.target_id != 0
            || c.target_index != 0
        {
            return Err("Expired or invalid native activity context".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveStep {
    pub context: GameContext,
    pub target: [f32; 3],
    pub arrival_radius: f32,
    /// Signed correction in 1/65536 turns, independent of the real anchor.
    pub heading_bias: i16,
    pub deadline_tick: u64,
}
impl MoveStep {
    fn validate(&self, now_tick: u64) -> Result<(), String> {
        let c = &self.context;
        if self.deadline_tick <= now_tick
            || self.deadline_tick - now_tick > MAX_DEADLINE_MS
            || [c.session, c.world, c.pawn, c.owner].contains(&0)
            || c.target != 0
            || c.target_id != 0
            || c.target_index != 0
            || self.target.iter().any(|v| !v.is_finite())
            || !self.arrival_radius.is_finite()
            || !(1.0..=500.0).contains(&self.arrival_radius)
        {
            return Err("Expired or invalid native movement context".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Observe,
    Cast { cast: Cast },
    Check { cast: Cast },
    SelectTarget { cast: Cast },
    CheckTarget { cast: Cast },
    Activity { activity: Activity },
    CheckActivity { activity: Activity },
    MoveStep { step: MoveStep },
    ExitFlight { activity: Activity },
    Recover { recovery: Recovery },
    Stop,
    Shutdown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryScope {
    Noncombat,
    Combat(Vec<Slot>),
}

impl RecoveryScope {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Noncombat => Ok(()),
            Self::Combat(slots) => match slots.as_slice() {
                [_] => Ok(()),
                [a, b] if a != b => Ok(()),
                _ => Err("Native recovery enabled slots unavailable or ambiguous".into()),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recovery {
    pub context: GameContext,
    pub retired: HostIdentity,
    pub scope: RecoveryScope,
    pub deadline_tick: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub sequence: u64,
    /// Host reader stamps this before enqueue; Stop increments the page epoch.
    #[serde(default)]
    pub cancel_epoch: u64,
    pub command: Command,
}
impl Request {
    pub fn validate(&self, now_tick: u64) -> Result<(), String> {
        if self.version != VERSION || self.sequence == 0 {
            return Err("Unsupported protocol or zero sequence".into());
        }
        if let Command::Recover { recovery } = &self.command {
            Activity {
                context: recovery.context.clone(),
                deadline_tick: recovery.deadline_tick,
            }
            .validate(now_tick)?;
            recovery.scope.validate()?;
            if recovery.retired.process_id == 0 || recovery.retired.created == 0 {
                return Err("Invalid native recovery proof request".into());
            }
        }
        if let Command::Activity { activity }
        | Command::CheckActivity { activity }
        | Command::ExitFlight { activity } = &self.command
        {
            activity.validate(now_tick)?;
        }
        if let Command::MoveStep { step } = &self.command {
            step.validate(now_tick)?;
        }
        if let Command::Cast { cast }
        | Command::Check { cast }
        | Command::SelectTarget { cast }
        | Command::CheckTarget { cast } = &self.command
        {
            cast.config.validate()?;
            if matches!(
                self.command,
                Command::SelectTarget { .. } | Command::CheckTarget { .. }
            ) && !cast.config.auto_target
            {
                return Err("Automatic target selection is disabled".into());
            }
            if cast.deadline_tick <= now_tick || cast.deadline_tick - now_tick > MAX_DEADLINE_MS {
                return Err("Expired or excessive cast deadline".into());
            }
            let c = &cast.context;
            if [c.session, c.world, c.pawn, c.owner, c.target, c.target_id].contains(&0) {
                return Err("Incomplete game context".into());
            }
            if !cast.config.enabled
                || !cast.config.rules.iter().any(|r| {
                    r.id == cast.rule_id
                        && r.enabled
                        && r.action.kind == crate::combat::ActionKind::Ability(cast.slot.number())
                })
            {
                return Err("Cast has no enabled matching rule".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub process_id: u32,
    pub callback_thread: u32,
    pub main_thread: u32,
    pub top_level: bool,
    pub vm_depth: u32,
    pub frames: Vec<u64>,
    pub fixture: bool,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Observed,
    EventsDispatched,
    TargetSelected,
    ActivityRecorded,
    MoveRecorded,
    FlightModeActive,
    FlightExited,
    Recovered,
    /// Fresh validated request; no original event was invoked. Never a replay
    /// or an uncertain/partial result. Safe to wait and re-plan from fresh data.
    Guarded,
    Rejected,
    Stopped,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub process_id: u32,
    pub thread_id: u32,
    pub created: u64,
    pub hwnd: u64,
    pub xid: u64,
    pub mode: u32,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HostIdentity {
    pub process_id: u32,
    pub created: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub version: u32,
    pub sequence: u64,
    pub tick: u64,
    pub outcome: Outcome,
    pub reason: String,
    pub proof: Option<Proof>,
    #[serde(default)]
    pub identity: Option<Identity>,
    #[serde(default)]
    pub host: Option<HostIdentity>,
}
impl Reply {
    pub fn validate(&self, sequence: u64) -> Result<(), String> {
        if self.version != VERSION
            || self.sequence != sequence
            || self.reason.len() > 1024
            || self
                .proof
                .as_ref()
                .is_some_and(|p| p.frames.len() > MAX_FRAMES)
        {
            return Err("Invalid bridge reply".into());
        }
        Ok(())
    }
}
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err("Bridge packet exceeds bound".into());
    }
    Ok(bytes)
}
pub fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, String> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err("Bridge packet exceeds bound".into());
    }
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// Immutable identity fields are initialized before publishing the mapping.
/// Host owns requests; the selected hook thread owns replies. State transitions
/// publish payload bytes, and cancellation/shutdown are independent atomics.
#[repr(C, align(64))]
pub struct Page {
    pub magic: [u8; 8],
    pub version: u32,
    pub size: u32,
    pub nonce: [u8; 16],
    pub process_id: u32,
    pub thread_id: u32,
    pub created: u64,
    pub hwnd: u64,
    pub xid: u64,
    pub mode: u32,
    pub host_process_id: u32,
    pub host_created: u64,
    pub allow_casts: AtomicU32,
    pub cancel_epoch: AtomicU64,
    pub shutdown: AtomicU32,
    pub callbacks: AtomicU32,
    state: AtomicU32,
    pub last_sequence: AtomicU64,
    request_len: AtomicU32,
    reply_len: AtomicU32,
    request: UnsafeCell<[u8; MAX_PACKET]>,
    reply: UnsafeCell<[u8; MAX_PACKET]>,
}
// Atomic state transfers exclusive access to each payload between processes.
unsafe impl Sync for Page {}
impl Page {
    pub fn state(&self) -> u32 {
        self.state.load(Ordering::Acquire)
    }
    pub fn defer(&self) -> Result<(), String> {
        self.state
            .compare_exchange(EXECUTING, PENDING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| "No owned request to defer".into())
    }
    pub fn new(identity: Identity, host: HostIdentity, nonce: [u8; 16]) -> Self {
        Self {
            magic: MAGIC,
            version: VERSION,
            size: std::mem::size_of::<Self>() as u32,
            nonce,
            process_id: identity.process_id,
            thread_id: identity.thread_id,
            created: identity.created,
            hwnd: identity.hwnd,
            xid: identity.xid,
            mode: identity.mode,
            host_process_id: host.process_id,
            host_created: host.created,
            allow_casts: AtomicU32::new(0),
            cancel_epoch: AtomicU64::new(0),
            shutdown: AtomicU32::new(0),
            callbacks: AtomicU32::new(0),
            state: AtomicU32::new(IDLE),
            last_sequence: AtomicU64::new(0),
            request_len: AtomicU32::new(0),
            reply_len: AtomicU32::new(0),
            request: UnsafeCell::new([0; MAX_PACKET]),
            reply: UnsafeCell::new([0; MAX_PACKET]),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.magic != MAGIC
            || self.version != VERSION
            || self.size as usize != std::mem::size_of::<Self>()
            || self.process_id == 0
            || self.thread_id == 0
            || self.hwnd == 0
            || self.nonce == [0; 16]
            || self.mode > MODE_FIXTURE
            || self.host_process_id == 0
            || self.host_created == 0
        {
            return Err("Invalid native bridge mapping identity".into());
        }
        Ok(())
    }
    pub fn submit(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty()
            || bytes.len() > MAX_PACKET
            || self.shutdown.load(Ordering::Acquire) != 0
        {
            return Err("Invalid packet or stopped bridge".into());
        }
        self.state
            .compare_exchange(IDLE, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "Bridge mailbox busy")?;
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.request.get().cast::<u8>(),
                bytes.len(),
            );
        }
        self.request_len
            .store(bytes.len() as u32, Ordering::Relaxed);
        self.state.store(PENDING, Ordering::Release);
        Ok(())
    }
    pub fn take_request(&self) -> Result<Option<Vec<u8>>, String> {
        if self
            .state
            .compare_exchange(
                PENDING,
                READING_REQUEST,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return Ok(None);
        }
        let len = self.request_len.load(Ordering::Acquire) as usize;
        if len == 0 || len > MAX_PACKET {
            self.state.store(EXECUTING, Ordering::Release);
            return Err("Corrupt request length".into());
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(self.request.get().cast::<u8>(), len) }.to_vec();
        self.state.store(EXECUTING, Ordering::Release);
        Ok(Some(bytes))
    }
    /// Only the callback that acquired EXECUTING may call this once.
    pub fn finish(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() || bytes.len() > MAX_PACKET {
            return Err("Invalid reply or mailbox state".into());
        }
        self.state
            .compare_exchange(
                EXECUTING,
                WRITING_REPLY,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| "No owned request to finish")?;
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.reply.get().cast::<u8>(),
                bytes.len(),
            );
        }
        self.reply_len.store(bytes.len() as u32, Ordering::Relaxed);
        self.state.store(REPLIED, Ordering::Release);
        Ok(())
    }
    pub fn take_reply(&self) -> Result<Option<Vec<u8>>, String> {
        if self
            .state
            .compare_exchange(REPLIED, READING_REPLY, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(None);
        }
        let len = self.reply_len.load(Ordering::Acquire) as usize;
        if len == 0 || len > MAX_PACKET {
            return Err("Corrupt reply length".into());
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(self.reply.get().cast::<u8>(), len) }.to_vec();
        self.state.store(IDLE, Ordering::Release);
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recovery_requires_fresh_roots_unique_slots_and_retired_host_identity() {
        use super::*;
        let recovery = Recovery {
            context: GameContext {
                session: 1,
                generation: 1,
                world: 2,
                pawn: 3,
                owner: 4,
                target: 0,
                target_id: 0,
                target_index: 0,
            },
            retired: HostIdentity {
                process_id: 5,
                created: 6,
            },
            scope: RecoveryScope::Combat(vec![Slot::Two, Slot::Three]),
            deadline_tick: 1400,
        };
        let request = |recovery| Request {
            version: VERSION,
            sequence: 1,
            cancel_epoch: 0,
            command: Command::Recover { recovery },
        };
        assert!(request(recovery.clone()).validate(1000).is_ok());
        assert!(request(recovery.clone()).validate(1400).is_err());
        for case in 0..7 {
            let mut invalid = recovery.clone();
            match case {
                0 => invalid.retired.process_id = 0,
                1 => invalid.retired.created = 0,
                2 => invalid.scope = RecoveryScope::Combat(vec![]),
                3 => invalid.scope = RecoveryScope::Combat(vec![Slot::Two, Slot::Two]),
                4 => invalid.context.target = 7,
                5 => invalid.context.owner = 0,
                _ => invalid.deadline_tick = 1501,
            }
            assert!(request(invalid).validate(1000).is_err(), "case {case}");
        }
    }
    #[test]
    fn activity_requires_fresh_complete_context_and_never_a_target() {
        use super::*;
        let mut activity = Activity {
            context: GameContext {
                session: 1,
                generation: 0,
                world: 2,
                pawn: 3,
                owner: 4,
                target: 0,
                target_id: 0,
                target_index: 0,
            },
            deadline_tick: 1400,
        };
        for checking in [false, true] {
            let mut request = Request {
                version: VERSION,
                sequence: 1,
                cancel_epoch: 0,
                command: if checking {
                    Command::CheckActivity {
                        activity: activity.clone(),
                    }
                } else {
                    Command::Activity {
                        activity: activity.clone(),
                    }
                },
            };
            assert!(request.validate(1000).is_ok());
            assert!(request.validate(1400).is_err());
            request.version = VERSION - 1;
            assert!(request.validate(1000).is_err());
        }
        activity.deadline_tick = 1501;
        assert!(activity.validate(1000).is_err());
        activity.deadline_tick = 1400;
        activity.context.owner = 0;
        assert!(activity.validate(1000).is_err());
        activity.context.owner = 4;
        activity.context.target = 5;
        assert!(activity.validate(1000).is_err());
    }
    #[test]
    fn background_permission_is_explicit_and_scoped_to_native_experiments() {
        assert!(super::foreground_required(
            super::MODE_GAME,
            super::ALLOW_CASTS
        ));
        assert!(super::foreground_required(
            super::MODE_GAME,
            super::ALLOW_CASTS | super::ALLOW_BACKGROUND
        ));
        assert!(!super::foreground_required(
            super::MODE_GAME,
            super::ALLOW_CASTS | super::ALLOW_EXPERIMENTAL_PAIR | super::ALLOW_BACKGROUND
        ));
        assert!(!super::foreground_required(
            super::MODE_FIXTURE,
            super::ALLOW_CASTS | super::ALLOW_BACKGROUND
        ));
        assert!(super::foreground_required(super::MODE_OBSERVE, u32::MAX));
        assert!(super::foreground_required(super::MODE_GAME, 0));
    }

    use super::*;
    #[test]
    fn mailbox_has_one_request_and_preserves_cancellation() {
        let page = Page::new(
            Identity {
                process_id: 1,
                thread_id: 2,
                created: 3,
                hwnd: 4,
                xid: 5,
                mode: MODE_OBSERVE,
            },
            HostIdentity {
                process_id: 6,
                created: 7,
            },
            [1; 16],
        );
        page.validate().unwrap();
        page.submit(b"first").unwrap();
        assert!(page.submit(b"second").is_err());
        page.cancel_epoch.fetch_add(1, Ordering::AcqRel);
        assert_eq!(page.take_request().unwrap().unwrap(), b"first");
        assert!(page.take_request().unwrap().is_none());
        page.finish(b"rejected").unwrap();
        assert_eq!(page.take_reply().unwrap().unwrap(), b"rejected");
        assert_eq!(page.cancel_epoch.load(Ordering::Acquire), 1);
        page.shutdown.store(1, Ordering::Release);
        assert!(page.submit(b"late").is_err());
    }
    #[test]
    fn wire_rejects_unknown_commands_oversize_and_replayed_reply() {
        assert!(decode::<Request>(br#"{"version":1,"sequence":1,"op":"anything"}"#).is_err());
        assert!(decode::<Request>(&vec![0; MAX_PACKET + 1]).is_err());
        let request = Request {
            version: VERSION,
            sequence: 1,
            cancel_epoch: 0,
            command: Command::Observe,
        };
        assert!(request.validate(0).is_ok());
        let reply = Reply {
            version: VERSION,
            sequence: 1,
            tick: 5,
            outcome: Outcome::Observed,
            reason: String::new(),
            proof: None,
            identity: None,
            host: None,
        };
        assert!(reply.validate(2).is_err());
    }
}

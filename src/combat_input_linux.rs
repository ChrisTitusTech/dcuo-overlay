//! X11 hotkey polling. Synthetic key delivery exists only in isolated tests.
use super::Edge;
use crate::combat::{Action, Binding};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
#[cfg(test)]
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::{
    connection::Connection, protocol::xproto::ConnectionExt, rust_connection::RustConnection,
};
fn err(e: impl std::fmt::Display) -> String {
    format!("Combat X11 backend: {e}")
}
struct KeyboardMap {
    min: u8,
    width: usize,
    symbols: Vec<u32>,
    checked: Instant,
}
pub(super) struct Backend {
    keymap: RefCell<Option<KeyboardMap>>,
    verified:
        std::cell::RefCell<Option<(crate::process::Identity, crate::process::Mapping, Instant)>>,
    c: RustConnection,
    root: u32,
    arm: Edge,
    stop: Edge,
}
impl Backend {
    pub(super) fn new() -> Result<Self, String> {
        let (c, screen) = x11rb::connect(None).map_err(err)?;
        #[cfg(test)]
        c.xtest_get_version(2, 2)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let root = c.setup().roots[screen].root;
        Ok(Self {
            keymap: RefCell::new(None),
            verified: std::cell::RefCell::new(None),
            c,
            root,
            arm: Edge::default(),
            stop: Edge::default(),
        })
    }
    fn refresh_mapping(&self, force: bool) -> Result<(), String> {
        if !force
            && self
                .keymap
                .borrow()
                .as_ref()
                .is_some_and(|m| m.checked.elapsed() < Duration::from_secs(1))
        {
            return Ok(());
        }
        let min = self.c.setup().min_keycode;
        let count = self
            .c
            .setup()
            .max_keycode
            .checked_sub(min)
            .and_then(|v| v.checked_add(1))
            .ok_or("Invalid keycode range")?;
        let map = self
            .c
            .get_keyboard_mapping(min, count)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let width = usize::from(map.keysyms_per_keycode);
        if width < 2 {
            return Err("Unsupported keyboard mapping".into());
        }
        let changed =
            self.keymap.borrow().as_ref().is_some_and(|old| {
                old.min != min || old.width != width || old.symbols != map.keysyms
            });
        *self.keymap.borrow_mut() = Some(KeyboardMap {
            min,
            width,
            symbols: map.keysyms,
            checked: Instant::now(),
        });
        if changed {
            Err("Keyboard mapping changed; fresh arm required".into())
        } else {
            Ok(())
        }
    }
    fn code(&self, symbol: u32) -> Result<u8, String> {
        self.refresh_mapping(false)?;
        let mapping = self.keymap.borrow();
        let map = mapping.as_ref().ok_or("Keyboard mapping unavailable")?;
        let min = map.min;
        let width = map.width;
        let mut found = None;
        for (i, row) in map.symbols.chunks_exact(width).enumerate() {
            if row[0] == symbol {
                if found.is_some() {
                    return Err("Ambiguous keyboard symbol".into());
                }
                found = Some(min + i as u8);
            }
        }
        found.ok_or_else(|| "Required hotkey unavailable in keyboard mapping".into())
    }
    pub(super) fn hotkeys(&mut self) -> Result<(bool, bool), String> {
        let keys = self
            .c
            .query_keymap()
            .map_err(err)?
            .reply()
            .map_err(err)?
            .keys;
        let down = |code: u8| keys[usize::from(code) / 8] & (1 << (code % 8)) != 0;
        let ctrl = down(self.code(0xffe3)?) || down(self.code(0xffe4)?);
        let shift = down(self.code(0xffe1)?) || down(self.code(0xffe2)?);
        let alt = down(self.code(0xffe9)?) || down(self.code(0xffea)?);
        let f8 = down(self.code(0xffc5)?);
        let f9 = down(self.code(0xffc6)?);
        let chord = super::shortcut_chord(ctrl, shift, alt);
        let released = !ctrl && !shift && !alt;
        let arm = self.arm.update(chord && f8 && !f9, released && !f8);
        let stop = self.stop.update(chord && f9, released && !f9);
        if arm {
            self.refresh_mapping(true)?;
        }
        Ok((arm, stop))
    }
    pub(super) fn arm_released(&self) -> Result<bool, String> {
        let keys = self
            .c
            .query_keymap()
            .map_err(err)?
            .reply()
            .map_err(err)?
            .keys;
        for symbol in [
            0xffe3, 0xffe4, 0xffe1, 0xffe2, 0xffe9, 0xffea, 0xffc5, 0xffc6,
        ] {
            let code = self.code(symbol)?;
            if keys[usize::from(code) / 8] & (1 << (code % 8)) != 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub(super) fn validate(&self, binding: &Binding, allow_background: bool) -> Result<(), String> {
        let pid = i32::try_from(binding.pid).map_err(err)?;
        let identity = crate::process::identity(pid).map_err(err)?;
        if identity.start_ticks != binding.process_start {
            return Err("Game process creation identity changed".into());
        }
        // Re-check /proc/<pid>/stat every tick, but refresh the ~200 KB maps
        // and executable metadata only when identity changes or once per second.
        let needs_refresh =
            self.verified
                .borrow()
                .as_ref()
                .is_none_or(|(cached_id, _, verified_at)| {
                    cached_id != &identity || verified_at.elapsed() >= Duration::from_secs(1)
                });
        if needs_refresh {
            let candidate = crate::process::candidate(pid).map_err(err)?;
            if candidate.identity.start_ticks != binding.process_start {
                return Err("Game process creation identity changed".into());
            }
            if self
                .verified
                .borrow()
                .as_ref()
                .is_none_or(|(cached_id, cached_map, _)| {
                    cached_id != &candidate.identity || cached_map != &candidate.mapping
                })
                && crate::process::executable_metadata(&candidate)
                    .map_err(|e| e.to_string())?
                    .sha256
                    != crate::native::PROFILE_ID
            {
                return Err("Unsupported game executable".into());
            }
            *self.verified.borrow_mut() =
                Some((candidate.identity, candidate.mapping, Instant::now()));
        }
        if allow_background {
            crate::broker_hotkey::selected_window_on(&self.c, self.root, pid).map(|_| ())
        } else {
            crate::broker_hotkey::session_focused_on(&self.c, self.root, pid)
        }
    }
    pub(super) fn supported(&self, action: &Action) -> Result<(), String> {
        super::primitive_valid(action)
    }
    /// Paired delivery also exercised by the opted-in isolated receiver test.
    /// No caller can select an arbitrary window or move focus through it.
    #[cfg(test)]
    fn send_pair(
        &self,
        button: bool,
        code: u8,
        permit: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        use x11rb::protocol::xproto::{
            BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
        };
        let keys = self
            .c
            .query_keymap()
            .map_err(err)?
            .reply()
            .map_err(err)?
            .keys;
        let pointer = self
            .c
            .query_pointer(self.root)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let mask = u16::from(pointer.mask);
        let modifiers = self
            .c
            .get_modifier_mapping()
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let mapping = self.keymap.borrow();
        let mapping = mapping.as_ref().ok_or("Keyboard mapping unavailable")?;
        let allowed = crate::broker_hotkey::num_lock_mask(
            mapping.min,
            mapping.width,
            &mapping.symbols,
            &modifiers.keycodes,
        );
        let held = if button {
            mask & (1 << (8 + code.saturating_sub(1))) != 0
        } else {
            keys[usize::from(code) / 8] & (1 << (code % 8)) != 0
        };
        let modifier_held = modifiers
            .keycodes
            .iter()
            .any(|code| *code != 0 && keys[usize::from(*code) / 8] & (1 << (*code % 8)) != 0);
        if held || modifier_held || mask & 0xff & !allowed != 0 {
            return Err("Requested input or keyboard modifiers conflict".into());
        }
        let (press, release) = if button {
            (BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT)
        } else {
            (KEY_PRESS_EVENT, KEY_RELEASE_EVENT)
        };
        // Queue a release even when press completion is uncertain. Only this
        // exact code was reserved; never release arbitrary physical keys.
        permit()?;
        let pressed = self
            .c
            .xtest_fake_input(press, code, 0, self.root, 0, 0, 0)
            .map_err(err);
        let released = self
            .c
            .xtest_fake_input(release, code, 0, self.root, 0, 0, 0)
            .map_err(err);
        self.c.flush().map_err(err)?;
        let pressed = pressed.and_then(|c| c.check().map_err(err));
        let released = released.and_then(|c| c.check().map_err(err));
        let released = if released.is_err() {
            // Cleanup is permitted after a failed press/focus cancellation. Only
            // the exact code whose down we queued can receive this release.
            self.c
                .xtest_fake_input(release, code, 0, self.root, 0, 0, 0)
                .map_err(err)
                .and_then(|c| c.check().map_err(err))
        } else {
            released
        };
        pressed.and(released)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires explicitly opted-in private Xvfb display"]
    fn isolated_arm_and_stop_shortcuts_require_ctrl_shift_and_release() {
        assert_eq!(std::env::var("DCUO_COMBAT_XVFB").as_deref(), Ok("1"));
        let mut backend = Backend::new().unwrap();
        assert_eq!(backend.hotkeys().unwrap(), (false, false));
        let keys = [backend.code(0xffe3).unwrap(), backend.code(0xffe1).unwrap()];
        for (symbol, expected) in [(0xffc5, (true, false)), (0xffc6, (false, true))] {
            let function = backend.code(symbol).unwrap();
            for code in keys.into_iter().chain([function]) {
                backend
                    .c
                    .xtest_fake_input(2, code, 0, backend.root, 0, 0, 0)
                    .unwrap()
                    .check()
                    .unwrap();
            }
            assert_eq!(backend.hotkeys().unwrap(), expected);
            assert_eq!(backend.hotkeys().unwrap(), (false, false));
            assert!(!backend.arm_released().unwrap());
            for code in [function].into_iter().chain(keys.into_iter().rev()) {
                backend
                    .c
                    .xtest_fake_input(3, code, 0, backend.root, 0, 0, 0)
                    .unwrap()
                    .check()
                    .unwrap();
            }
            assert!(backend.arm_released().unwrap());
            assert_eq!(backend.hotkeys().unwrap(), (false, false));
        }
    }
    #[test]
    #[ignore = "requires explicitly opted-in private Xvfb display"]
    fn isolated_keyboard_and_mouse_pairs() {
        assert_eq!(std::env::var("DCUO_COMBAT_XVFB").as_deref(), Ok("1"));
        use x11rb::protocol::{
            Event,
            xproto::{CreateWindowAux, EventMask, InputFocus, WindowClass},
        };
        let mut b = Backend::new().unwrap();
        let idle_start = Instant::now();
        for _ in 0..100 {
            assert_eq!(b.hotkeys().unwrap(), (false, false));
        }
        println!(
            "Private Xvfb: 100 cached idle hotkey polls took {:?}",
            idle_start.elapsed()
        );
        let w = b.c.generate_id().unwrap();
        b.c.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            w,
            b.root,
            0,
            0,
            100,
            100,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().event_mask(
                EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE,
            ),
        )
        .unwrap()
        .check()
        .unwrap();
        b.c.map_window(w).unwrap().check().unwrap();
        b.c.set_input_focus(InputFocus::PARENT, w, x11rb::CURRENT_TIME)
            .unwrap()
            .check()
            .unwrap();
        // Pointer movement is confined to a private Xvfb receiver test only.
        b.c.warp_pointer(0u32, w, 0, 0, 0, 0, 20, 20)
            .unwrap()
            .check()
            .unwrap();
        while b.c.poll_for_event().unwrap().is_some() {}
        let code = b.code(u32::from(b'1')).unwrap();
        // Expiry/Stop is checked after OS queries and immediately before press.
        assert!(
            b.send_pair(false, code, || Err("cancelled".into()))
                .is_err()
        );
        assert!(b.c.poll_for_event().unwrap().is_none());
        b.send_pair(false, code, || Ok(())).unwrap();
        b.send_pair(true, 1, || Ok(())).unwrap();
        b.send_pair(true, 3, || Ok(())).unwrap();
        b.c.get_input_focus().unwrap().reply().unwrap();
        let mut actual = Vec::new();
        while let Some(event) = b.c.poll_for_event().unwrap() {
            match event {
                Event::KeyPress(e) => actual.push((2, e.detail)),
                Event::KeyRelease(e) => actual.push((3, e.detail)),
                Event::ButtonPress(e) => actual.push((4, e.detail)),
                Event::ButtonRelease(e) => actual.push((5, e.detail)),
                _ => {}
            }
        }
        assert_eq!(
            actual,
            vec![(2, code), (3, code), (4, 1), (5, 1), (4, 3), (5, 3)]
        );
        assert!(
            b.c.query_keymap()
                .unwrap()
                .reply()
                .unwrap()
                .keys
                .iter()
                .all(|v| *v == 0)
        );
        assert_eq!(
            u16::from(b.c.query_pointer(b.root).unwrap().reply().unwrap().mask),
            0
        );
        let toggle = |symbol| {
            let key = b.code(symbol).unwrap();
            for event in [2, 3] {
                b.c.xtest_fake_input(event, key, 0, b.root, 0, 0, 0)
                    .unwrap()
                    .check()
                    .unwrap();
            }
        };
        // A verified independent Num Lock slot does not modify top-row digits.
        // Caps Lock and physically held modifiers must still block delivery.
        toggle(0xff7f);
        assert_ne!(
            u16::from(b.c.query_pointer(b.root).unwrap().reply().unwrap().mask) & 0xff,
            0
        );
        b.send_pair(false, code, || Ok(())).unwrap();
        let shift = b.code(0xffe1).unwrap();
        b.c.xtest_fake_input(2, shift, 0, b.root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
        assert!(
            b.send_pair(false, code, || Ok(()))
                .unwrap_err()
                .contains("conflict")
        );
        b.c.xtest_fake_input(3, shift, 0, b.root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap();
        toggle(0xffe5);
        assert!(
            b.send_pair(false, code, || Ok(()))
                .unwrap_err()
                .contains("conflict")
        );
        toggle(0xffe5);
        toggle(0xff7f);
        // Synthetic physical-key conflict: the same key cannot be injected and
        // the user-held key must remain down until its owner releases it.
        b.c.xtest_fake_input(
            x11rb::protocol::xproto::KEY_PRESS_EVENT,
            code,
            0,
            b.root,
            0,
            0,
            0,
        )
        .unwrap()
        .check()
        .unwrap();
        assert!(
            b.send_pair(false, code, || Ok(()))
                .unwrap_err()
                .contains("conflict")
        );
        assert_ne!(
            b.c.query_keymap().unwrap().reply().unwrap().keys[usize::from(code) / 8]
                & (1 << (code % 8)),
            0
        );
        // Unrelated user movement/input stays owned by the user while a distinct
        // ability key gets its own paired events.
        let other = b.code(u32::from(b'2')).unwrap();
        assert_ne!(other, code);
        b.send_pair(false, other, || Ok(())).unwrap();
        assert_ne!(
            b.c.query_keymap().unwrap().reply().unwrap().keys[usize::from(code) / 8]
                & (1 << (code % 8)),
            0
        );
        b.c.xtest_fake_input(
            x11rb::protocol::xproto::KEY_RELEASE_EVENT,
            code,
            0,
            b.root,
            0,
            0,
            0,
        )
        .unwrap()
        .check()
        .unwrap();
        // Invalid request exercises the partial/error cleanup path; no input
        // remains held and the error is not retried as a new action.
        assert!(b.send_pair(false, 0, || Ok(())).is_err());
        assert!(
            b.c.query_keymap()
                .unwrap()
                .reply()
                .unwrap()
                .keys
                .iter()
                .all(|v| *v == 0)
        );
        b.c.destroy_window(w).unwrap().check().unwrap();
    }
}

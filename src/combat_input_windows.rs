//! Guarded Windows paired taps. Holds/chords remain unsupported.
use super::Edge;
use crate::combat::{Action, Binding};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub(super) struct Backend {
    verified: std::cell::RefCell<Option<(crate::process::Identity, crate::process::Mapping)>>,
    arm: Edge,
    stop: Edge,
}
fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}
impl Backend {
    pub(super) fn new() -> Result<Self, String> {
        Ok(Self {
            verified: std::cell::RefCell::new(None),
            arm: Edge::default(),
            stop: Edge::default(),
        })
    }
    pub(super) fn hotkeys(&mut self) -> Result<(bool, bool), String> {
        let ctrl = down(VK_CONTROL);
        let shift = down(VK_SHIFT);
        let alt = down(VK_MENU);
        let f8 = down(VK_F8);
        let f9 = down(VK_F9);
        let chord = super::shortcut_chord(ctrl, shift, alt);
        let released = !ctrl && !shift && !alt;
        Ok((
            self.arm.update(chord && f8 && !f9, released && !f8),
            self.stop.update(chord && f9, released && !f9),
        ))
    }
    pub(super) fn arm_released(&self) -> Result<bool, String> {
        Ok(!down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) && !down(VK_F8) && !down(VK_F9))
    }
    pub(super) fn validate(&self, binding: &Binding) -> Result<(), String> {
        let pid = i32::try_from(binding.pid).map_err(|e| e.to_string())?;
        let candidate = crate::process::candidate(pid).map_err(|e| e.to_string())?;
        if candidate.identity.start_ticks != binding.process_start {
            return Err("Game creation identity changed".into());
        }
        let identity = (candidate.identity.clone(), candidate.mapping.clone());
        if self.verified.borrow().as_ref() != Some(&identity) {
            if crate::process::executable_metadata(&candidate)
                .map_err(|e| e.to_string())?
                .sha256
                != crate::native::PROFILE_ID
            {
                return Err("Unsupported game executable".into());
            }
            *self.verified.borrow_mut() = Some(identity);
        }
        crate::broker_hotkey::session_focused(pid)
    }
    pub(super) fn supported(&self, action: &Action) -> Result<(), String> {
        super::primitive_valid(action)
    }
    pub(super) fn tap(
        &self,
        action: &Action,
        binding: &Binding,
        permit: impl Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        self.supported(action)?;
        self.validate(binding)?;
        permit()?;
        let key = match action.keys[0].as_str() {
            "Mouse1" => VK_LBUTTON,
            "Mouse2" => VK_RBUTTON,
            "Space" => VK_SPACE,
            key => u16::from(key.as_bytes()[0]),
        };
        // Preserve unrelated movement/attack input; never release a user-held
        // action key or send a modified ability shortcut.
        if down(key)
            || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(down)
            || [VK_CAPITAL, VK_SCROLL]
                .iter()
                .any(|k| unsafe { GetKeyState(i32::from(*k)) & 1 != 0 })
        {
            return Err(
                "Release the requested action key and keyboard modifiers before combat input"
                    .into(),
            );
        }
        let pair = input_pair(&action.keys[0])?;
        self.validate(binding)?;
        permit()?;
        send_pair(pair, |inputs| unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        })
    }
}
fn input_pair(key: &str) -> Result<[INPUT; 2], String> {
    if matches!(key, "Mouse1" | "Mouse2") {
        let (press, release) = if key == "Mouse1" {
            (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
        } else {
            (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
        };
        let input = |flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        return Ok([input(press), input(release)]);
    }
    let vk = if key == "Space" {
        VK_SPACE
    } else if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() {
        u16::from(key.as_bytes()[0])
    } else {
        return Err("Unsupported combat key".into());
    };
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    Ok([input(0), input(KEYEVENTF_KEYUP)])
}
/// A single batch preserves down/up ordering. Partial delivery schedules only
/// the release corresponding to our accepted down. No unrelated key is released.
fn send_pair(pair: [INPUT; 2], mut send: impl FnMut(&[INPUT]) -> u32) -> Result<(), String> {
    match send(&pair) {
        2 => Ok(()),
        1 => {
            let cleaned = send(&pair[1..]);
            if cleaned == 1 {
                Err("Partial combat delivery; owned input released, outcome unknown".into())
            } else {
                Err("Partial combat delivery and owned-input release failed; manual recovery required".into())
            }
        }
        _ => Err("Windows rejected combat input; no retry".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires explicitly isolated Windows/Wine desktop"]
    fn isolated_receiver_pairs() {
        assert_eq!(
            std::env::var("DCUO_COMBAT_WINDOWS_DESKTOP").as_deref(),
            Ok("1")
        );
        use std::time::{Duration, Instant};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let class: Vec<u16> = "EDIT\0".encode_utf16().collect();
        let title: Vec<u16> = "combat isolated receiver\0".encode_utf16().collect();
        unsafe {
            let w = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                320,
                150,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!w.is_null());
            let result = (|| -> Result<(), String> {
                if SetForegroundWindow(w) == 0 || GetForegroundWindow() != w {
                    return Err("Private receiver cannot receive focus".into());
                }
                SetFocus(w);
                SetCursorPos(50, 70);
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                for key in ["1", "Space", "Mouse1", "Mouse2"] {
                    if GetForegroundWindow() != w {
                        return Err("Private receiver lost focus".into());
                    }
                    send_pair(input_pair(key)?, |inputs| {
                        SendInput(
                            inputs.len() as u32,
                            inputs.as_ptr(),
                            std::mem::size_of::<INPUT>() as i32,
                        )
                    })?;
                }
                let expected = [
                    WM_KEYDOWN,
                    WM_KEYUP,
                    WM_KEYDOWN,
                    WM_KEYUP,
                    WM_LBUTTONDOWN,
                    WM_LBUTTONUP,
                    WM_RBUTTONDOWN,
                    WM_RBUTTONUP,
                ];
                let mut actual = Vec::new();
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline && actual.len() < expected.len() {
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        if msg.hwnd == w
                            && matches!(
                                msg.message,
                                WM_KEYDOWN
                                    | WM_KEYUP
                                    | WM_LBUTTONDOWN
                                    | WM_LBUTTONUP
                                    | WM_RBUTTONDOWN
                                    | WM_RBUTTONUP
                            )
                        {
                            actual.push(msg.message);
                        }
                        // Do not dispatch button defaults which could open menus.
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                if actual != expected {
                    return Err(format!("Receiver pairs differ: {actual:?}"));
                }
                if [b'1' as u16, VK_SPACE, VK_LBUTTON, VK_RBUTTON]
                    .iter()
                    .any(|k| down(*k))
                {
                    return Err("Synthetic input remained held".into());
                }
                Ok(())
            })();
            DestroyWindow(w);
            result.unwrap();
        }
    }
    #[test]
    fn partial_send_releases_only_owned_input() {
        for key in ["1", "Space", "Mouse1", "Mouse2"] {
            let pair = input_pair(key).unwrap();
            let mut calls = vec![];
            let result = send_pair(pair, |inputs| {
                calls.push(inputs.len());
                1
            });
            assert!(result.unwrap_err().contains("owned input released"));
            assert_eq!(calls, vec![2, 1]);
        }
        let mut calls = 0;
        assert!(
            send_pair(input_pair("1").unwrap(), |_| {
                calls += 1;
                0
            })
            .is_err()
        );
        assert_eq!(calls, 1);
    }
    #[test]
    fn release_failure_visible_and_shortcuts_rejected() {
        let mut calls = 0;
        let e = send_pair(input_pair("Mouse1").unwrap(), |_| {
            calls += 1;
            u32::from(calls == 1)
        })
        .unwrap_err();
        assert!(e.contains("release failed"));
        assert!(input_pair("Alt").is_err());
    }
}

//! The key combination that opens the app: which one it is, what it is called, and how a new one is chosen.

use std::cell::RefCell;

use futures::channel::mpsc::UnboundedSender;
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::prefs::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub key: u32,
}

impl Default for Keys {
    /// Those of Windows' own Task Manager.
    fn default() -> Self {
        Keys { ctrl: true, shift: true, alt: false, win: false, key: VK_ESCAPE.0 as u32 }
    }
}

impl Keys {
    pub fn name(&self) -> String {
        let parts = [(self.win, "Win"), (self.ctrl, tr("Ctrl", "Strg")), (self.alt, "Alt"), (self.shift, tr("Shift", "Umschalt"))];
        parts.into_iter().filter(|p| p.0).map(|p| p.1.to_string()).chain([key_name(self.key)]).collect::<Vec<_>>().join("+")
    }

    /// Why it cannot be taken, if so.
    pub fn refused(&self) -> Option<&'static str> {
        let f = (VK_F1.0 as u32..=VK_F24.0 as u32).contains(&self.key);
        let is = |keys: &[VIRTUAL_KEY]| keys.iter().any(|k| k.0 as u32 == self.key);
        match (self.win, self.ctrl, self.alt, self.shift) {
            (false, false, false, _) => Some(tr("Add Ctrl, Alt or Win.", "Nimm Strg, Alt oder Win dazu.")),
            (false, true, false, false) if !f => Some(tr("Programs use Ctrl with one key themselves, for copying for example. Add Shift or Alt.", "Strg mit nur einer Taste brauchen Programme selbst, zum Beispiel zum Kopieren. Nimm Umschalt oder Alt dazu.")),
            (false, false, true, _) if is(&[VK_TAB, VK_F4, VK_ESCAPE, VK_SPACE]) => Some(tr("Windows needs these keys for its windows.", "Diese Tasten braucht Windows für seine Fenster.")),
            (true, false, false, false) if is(&[VK_L]) => Some(tr("Win+L locks the PC and cannot be changed.", "Win+L sperrt den PC und lässt sich nicht ändern.")),
            _ => None,
        }
    }
}

fn key_name(key: u32) -> String {
    match key {
        0x30..=0x39 | 0x41..=0x5A => return char::from(key as u8).to_string(),
        0x70..=0x87 => return format!("F{}", key - 0x6F),
        0x1B => return "Esc".into(),
        _ => {}
    }
    let scan = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX) };
    let mut name = [0u16; 64];
    let n = unsafe { GetKeyNameTextW(((scan & 0xFF) << 16 | ((scan >> 8 != 0) as u32) << 24) as i32, &mut name) };
    if n > 0 { String::from_utf16_lossy(&name[..n as usize]) } else { format!("0x{key:02X}") }
}

/// What the pressed keys say so far. It keeps count itself: the keys it holds back never reach Windows.
#[derive(Default)]
struct Held(Vec<u32>);

impl Held {
    fn feed(&mut self, key: u32, down: bool) -> Option<Keys> {
        let modifier = matches!(key, 0xA0..=0xA5 | 0x5B | 0x5C);
        if modifier {
            self.0.retain(|k| *k != key);
            if down {
                self.0.push(key);
            }
        }
        if modifier || !down {
            return None;
        }
        let has = |a: u32, b: u32| self.0.iter().any(|k| *k == a || *k == b);
        // (AltGr says it is Ctrl and Alt, but it writes characters such as @)
        let altgr = has(0xA5, 0xA5);
        Some(Keys { ctrl: has(0xA2, 0xA3) && !altgr, shift: has(0xA0, 0xA1), alt: has(0xA4, 0xA4), win: has(0x5B, 0x5C), key })
    }
}

thread_local! {
    static CATCH: RefCell<Option<(isize, Held, UnboundedSender<Keys>)>> = const { RefCell::new(None) };
}

/// Hears the next keys as long as it lives, and only while the given window is the one in front. Elsewhere the keys pass untouched.
pub struct Listen(u32);

impl Listen {
    pub fn start(window: isize, to: UnboundedSender<Keys>) -> Result<Listen, String> {
        let (say, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            CATCH.set(Some((window, Held::default(), to)));
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(catch), None, 0);
            // (makes the queue that the end is posted to)
            let mut m = MSG::default();
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            let _ = say.send(hook.as_ref().map(|_| GetCurrentThreadId()).map_err(|e| e.message()));
            let Ok(hook) = hook else { return };
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        });
        told.recv().map_err(|e| e.to_string())?.map(Listen)
    }
}

impl Drop for Listen {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn catch(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let key = (*(data.0 as *const KBDLLHOOKSTRUCT)).vkCode;
            let down = matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let front = GetForegroundWindow().0 as isize;
            let taken = CATCH.with_borrow_mut(|c| {
                let Some((window, held, to)) = c else { return false };
                if front != *window {
                    held.0.clear();
                    return false;
                }
                if let Some(k) = held.feed(key, down) {
                    let _ = to.unbounded_send(k);
                }
                // (a key that went down before is let go in Windows too)
                down
            });
            if taken {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, what, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(ctrl: bool, shift: bool, alt: bool, win: bool, key: u32) -> Keys {
        Keys { ctrl, shift, alt, win, key }
    }

    #[test]
    fn hears_a_combination() {
        let mut h = Held::default();
        assert_eq!((h.feed(0xA2, true), h.feed(0xA0, true)), (None, None));
        assert_eq!(h.feed(0x1B, true), Some(Keys::default()));
        h.feed(0xA0, false);
        assert_eq!(h.feed(0x54, true), Some(keys(true, false, false, false, 0x54)));
    }

    #[test]
    fn altgr_is_no_ctrl_alt() {
        let mut h = Held::default();
        h.feed(0xA2, true);
        h.feed(0xA5, true);
        let k = h.feed(0x51, true).unwrap();
        assert!(!k.ctrl && !k.alt && k.refused().is_some());
    }

    #[test]
    fn what_others_need_is_refused() {
        assert!(Keys::default().refused().is_none());
        for k in [keys(true, false, false, false, 0x43), keys(false, true, false, false, 0x41), keys(false, false, true, false, 0x09), keys(false, false, true, false, 0x73), keys(false, false, false, true, 0x4C)] {
            assert!(k.refused().is_some(), "{k:?}");
        }
        for k in [keys(true, false, true, false, 0x54), keys(false, false, false, true, 0x54), keys(true, false, false, false, 0x7B)] {
            assert!(k.refused().is_none(), "{k:?}");
        }
    }

    #[test]
    fn names() {
        assert!(Keys::default().name().ends_with("+Esc"));
        assert!(keys(false, false, true, true, 0x7B).name() == "Win+Alt+F12");
        assert!(!key_name(VK_DELETE.0 as u32).starts_with("0x"));
    }
}

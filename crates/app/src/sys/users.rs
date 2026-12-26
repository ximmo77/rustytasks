//! Who is signed in.

use windows::Win32::System::RemoteDesktop::*;
use windows_core::PWSTR;

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub session: u32,
    pub name: String,
    pub active: bool,
}

pub fn list() -> Vec<User> {
    let mut out = Vec::new();
    unsafe {
        let (mut at, mut n) = (std::ptr::null_mut(), 0);
        if WTSEnumerateSessionsW(None, 0, 1, &mut at, &mut n).is_err() {
            return out;
        }
        for s in std::slice::from_raw_parts(at, n as usize) {
            let (mut name, mut len) = (PWSTR::null(), 0);
            if WTSQuerySessionInformationW(None, s.SessionId, WTSUserName, &mut name, &mut len).is_ok() {
                let user = name.to_string().unwrap_or_default();
                WTSFreeMemory(name.0.cast());
                if !user.is_empty() {
                    out.push(User { session: s.SessionId, name: user, active: s.State == WTSActive });
                }
            }
        }
        WTSFreeMemory(at.cast());
    }
    out
}

pub fn disconnect(session: u32) -> Result<(), String> {
    unsafe { WTSDisconnectSession(None, session, false) }.map_err(|e| e.message())
}

pub fn sign_out(session: u32) -> Result<(), String> {
    unsafe { WTSLogoffSession(None, session, false) }.map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    #[test]
    fn somebody_is_here() {
        assert!(super::list().iter().any(|u| u.active || u.session > 0));
    }
}

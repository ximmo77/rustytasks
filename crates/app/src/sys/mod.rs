//! What Windows tells about programs and the machine. Everything here reads; `act` alone changes something.

pub mod act;
pub mod history;
pub mod info;
pub mod perf;
pub mod procs;
pub mod services;
pub mod startup;
pub mod users;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION};

/// A process handle that closes itself.
pub struct Handle(pub HANDLE);

impl Handle {
    pub fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Result<Handle, String> {
        unsafe { OpenProcess(rights, false, pid) }.map(Handle).map_err(|e| e.message())
    }

    pub fn look(pid: u32) -> Option<Handle> {
        Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The text up to its first zero.
pub fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn elevated() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

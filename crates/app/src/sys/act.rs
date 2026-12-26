//! What the user asks to be done to a process or service.

use std::os::windows::process::CommandExt as _;

use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SEE_MASK_INVOKEIDLIST, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{HSTRING, PCWSTR, w};

use super::Handle;

/// Ends processes. The start time makes sure that a number Windows gave to another process meanwhile is not hit.
pub fn end(all: &[(u32, u64)]) -> Result<(), String> {
    let mut trouble = None;
    for (pid, start) in all {
        let r = Handle::open(*pid, PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION).and_then(|h| {
            if started(&h) != Some(*start) {
                return Ok(());
            }
            unsafe { TerminateProcess(h.0, 1) }.map_err(|e| e.message())
        });
        // (one that is gone already, its parent took it along, is no trouble)
        if let Err(e) = r
            && Handle::look(*pid).is_some_and(|h| started(&h) == Some(*start) && running(&h))
        {
            trouble = Some(e);
        }
    }
    trouble.map_or(Ok(()), Err)
}

fn running(h: &Handle) -> bool {
    let mut code = 0;
    unsafe { GetExitCodeProcess(h.0, &mut code) }.is_ok() && code == 259
}

fn started(h: &Handle) -> Option<u64> {
    let (mut c, mut e, mut k, mut u) = Default::default();
    unsafe { GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) }.ok()?;
    Some((c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64)
}

/// Efficiency mode: lowest priority and the processor's economical way.
pub fn eco(pid: u32, on: bool) -> Result<(), String> {
    let h = Handle::open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
        StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    unsafe {
        SetProcessInformation(h.0, ProcessPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32).map_err(|e| e.message())?;
        SetPriorityClass(h.0, if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS }).map_err(|e| e.message())
    }
}

/// From high to low, as Windows' list has them; the base priority of each.
pub const PRIORITIES: [(PROCESS_CREATION_FLAGS, i32); 6] =
    [(REALTIME_PRIORITY_CLASS, 24), (HIGH_PRIORITY_CLASS, 13), (ABOVE_NORMAL_PRIORITY_CLASS, 10), (NORMAL_PRIORITY_CLASS, 8), (BELOW_NORMAL_PRIORITY_CLASS, 6), (IDLE_PRIORITY_CLASS, 4)];

pub fn set_priority(pid: u32, n: usize) -> Result<(), String> {
    let h = Handle::open(pid, PROCESS_SET_INFORMATION)?;
    unsafe { SetPriorityClass(h.0, PRIORITIES[n].0) }.map_err(|e| e.message())
}

/// The processors a process may use, and those there are.
pub fn affinity(pid: u32) -> Result<(usize, usize), String> {
    let h = Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (mut mine, mut all) = (0, 0);
    unsafe { GetProcessAffinityMask(h.0, &mut mine, &mut all) }.map_err(|e| e.message())?;
    Ok((mine, all))
}

pub fn set_affinity(pid: u32, mask: usize) -> Result<(), String> {
    let h = Handle::open(pid, PROCESS_SET_INFORMATION)?;
    unsafe { SetProcessAffinityMask(h.0, mask) }.map_err(|e| e.message())
}

/// Shows the file in the file manager.
pub fn show_file(path: &str) {
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

/// Windows' own window about a file.
pub fn properties(path: &str) {
    let file = HSTRING::from(path);
    let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_FLAG_NO_UI, lpVerb: w!("properties"), lpFile: PCWSTR(file.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
    let _ = unsafe { ShellExecuteExW(&mut i) };
}

pub fn open(what: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), None, None, SW_SHOWNORMAL) };
}

/// Starts what the user typed, like Windows' "Run"; `admin` asks Windows for administrator rights.
pub fn run(line: &str, admin: bool) -> Result<(), String> {
    let line = line.trim();
    let whole = std::path::Path::new(line).exists();
    let (file, rest) = match line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        Some((f, r)) => (f, r.trim()),
        None if whole => (line, ""),
        None => line.split_once(' ').unwrap_or((line, "")),
    };
    start(file, rest, admin)
}

fn start(file: &str, rest: &str, admin: bool) -> Result<(), String> {
    let (f, r) = (HSTRING::from(file), HSTRING::from(rest));
    let code = unsafe { ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &f, &r, None, SW_SHOWNORMAL) }.0 as usize;
    // (5: the user said no to Windows' question)
    if code > 32 || code == 5 && admin { Ok(()) } else { Err(windows_core::Error::from_thread().message()) }
}

/// This program again with administrator rights; true when it started.
pub fn again_as_admin(page: &str) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    let code = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(me.as_path()), &HSTRING::from(page), None, SW_SHOWNORMAL) }.0 as usize;
    code > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sleeper() -> (std::process::Child, u64) {
        let c = std::process::Command::new("ping.exe").args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap();
        let s = started(&Handle::look(c.id()).unwrap()).unwrap();
        (c, s)
    }

    #[test]
    fn ends_only_the_process_that_was_meant() {
        let (mut c, s) = sleeper();
        end(&[(c.id(), s + 1)]).unwrap();
        assert!(c.try_wait().unwrap().is_none(), "another start time: left alone");
        end(&[(c.id(), s)]).unwrap();
        assert_eq!(c.wait().unwrap().code(), Some(1));
    }

    #[test]
    fn efficiency_priority_and_processors() {
        let (mut c, s) = sleeper();
        let pid = c.id();
        eco(pid, true).unwrap();
        assert_eq!(unsafe { GetPriorityClass(Handle::look(pid).unwrap().0) }, IDLE_PRIORITY_CLASS.0);
        eco(pid, false).unwrap();
        set_priority(pid, 4).unwrap();
        assert_eq!(unsafe { GetPriorityClass(Handle::look(pid).unwrap().0) }, BELOW_NORMAL_PRIORITY_CLASS.0);
        set_affinity(pid, 1).unwrap();
        assert_eq!(affinity(pid).unwrap().0, 1);
        end(&[(pid, s)]).unwrap();
        let _ = c.wait();
    }
}

//! The running programs: one look at Windows' process list, and what changed since the last one.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Security::{LookupAccountSidW, SID_NAME_USE};
use windows::Win32::System::RemoteDesktop::{WTS_PROCESS_INFOW, WTSEnumerateProcessesW, WTSFreeMemory};
use windows::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_I386, IMAGE_FILE_MACHINE_UNKNOWN};
use windows::Win32::System::Threading::{GetProcessInformation, IsProcessCritical, IsWow64Process2, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, PWSTR, w};

use super::{Handle, info, text};

windows_core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(class: i32, to: *mut core::ffi::c_void, size: u32, got: *mut u32) -> i32);
windows_core::link!("ntdll.dll" "system" fn NtQueryInformationProcess(process: *mut core::ffi::c_void, class: i32, to: *mut core::ffi::c_void, size: u32, got: *mut u32) -> i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Kind {
    App,
    Background,
    Windows,
}

/// What does not change while a process runs.
#[derive(Debug, Default)]
pub struct Still {
    pub exe: String,
    pub path: String,
    pub command: String,
    pub description: String,
    pub company: String,
    pub user: String,
    pub critical: bool,
    pub x86: bool,
}

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub start: u64,
    pub session: u32,
    pub threads: u32,
    pub handles: u32,
    pub cpu_time: u64,
    pub memory: u64,
    pub working_set: u64,
    pub commit: u64,
    pub priority: i32,
    pub suspended: bool,
    pub eco: bool,
    /// Windows on the taskbar: handle and title.
    pub windows: Vec<(isize, String)>,
    pub kind: Kind,
    pub still: Arc<Still>,
    /// Percent of the whole processor.
    pub cpu: f32,
    /// Bytes a second.
    pub disk: f64,
    pub net: f64,
    pub gpu: f32,
    pub gpu_engine: String,
    pub gpu_memory: u64,
}

struct Raw {
    pid: u32,
    parent: u32,
    start: u64,
    session: u32,
    threads: u32,
    handles: u32,
    cpu: u64,
    memory: u64,
    working_set: u64,
    commit: u64,
    priority: i32,
    io: u64,
    name: String,
    suspended: bool,
}

#[derive(Clone, Copy)]
struct Before {
    cpu: u64,
    io: u64,
    net: Option<u64>,
}

#[derive(Default)]
pub struct Looker {
    before: HashMap<(u32, u64), Before>,
    still: HashMap<(u32, u64), Arc<Still>>,
    when: Option<Instant>,
}

fn list() -> Vec<Raw> {
    let mut room: Vec<u64> = vec![0; 1 << 17];
    let mut got = 0u32;
    loop {
        let st = unsafe { NtQuerySystemInformation(5, room.as_mut_ptr().cast(), (room.len() * 8) as u32, &mut got) };
        match st as u32 {
            0 => break,
            0xC0000004 => {
                let n = (got as usize / 8 + 8192).max(room.len() * 2);
                room.resize(n, 0);
            }
            _ => return Vec::new(),
        }
    }
    let base = room.as_ptr() as usize;
    let b = unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), room.len() * 8) };
    parse(&b[..got as usize], base)
}

/// The list as Windows lays it out on 64 bits; `base` is where it was when Windows wrote the pointers in it.
fn parse(b: &[u8], base: usize) -> Vec<Raw> {
    let u32_at = |o: usize| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()));
    let u64_at = |o: usize| b.get(o..o + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap()));
    let mut out = Vec::new();
    let mut o = 0;
    while o + 256 <= b.len() {
        let threads = u32_at(o + 4);
        let (len, at) = ((u32_at(o + 56) & 0xFFFF) as usize, (u64_at(o + 64) as usize).wrapping_sub(base));
        let name = b.get(at..at.wrapping_add(len)).filter(|_| len > 0).map(|n| String::from_utf16_lossy(&n.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())).unwrap_or_default();
        // (a thread that waits because it was suspended: state 5, reason 5)
        let suspended = threads > 0 && (0..threads as usize).all(|t| (u32_at(o + 256 + t * 80 + 68), u32_at(o + 256 + t * 80 + 72)) == (5, 5));
        out.push(Raw {
            pid: u64_at(o + 80) as u32,
            parent: u64_at(o + 88) as u32,
            start: u64_at(o + 32),
            session: u32_at(o + 100),
            threads,
            handles: u32_at(o + 96),
            cpu: u64_at(o + 40) + u64_at(o + 48),
            memory: u64_at(o + 8),
            working_set: u64_at(o + 144),
            commit: u64_at(o + 200),
            priority: u32_at(o + 72) as i32,
            io: u64_at(o + 232).wrapping_add(u64_at(o + 240)),
            name,
            suspended,
        });
        match u32_at(o) as usize {
            0 => break,
            n => o += n,
        }
    }
    out
}

/// The path of any process, also of one that may not be opened.
fn path_of(pid: u32) -> String {
    #[repr(C)]
    struct Ask {
        pid: usize,
        len: u16,
        max: u16,
        at: *mut u16,
    }
    let mut room = [0u16; 1024];
    let mut ask = Ask { pid: pid as usize, len: 0, max: 2046, at: room.as_mut_ptr() };
    let st = unsafe { NtQuerySystemInformation(88, (&raw mut ask).cast(), size_of::<Ask>() as u32, std::ptr::null_mut()) };
    if st != 0 { String::new() } else { info::dos_path(&String::from_utf16_lossy(&room[..ask.len as usize / 2])) }
}

fn command_of(h: &Handle) -> String {
    let mut room = vec![0u64; 4200];
    let st = unsafe { NtQueryInformationProcess(h.0.0, 60, room.as_mut_ptr().cast(), 33_600, std::ptr::null_mut()) };
    // (length and place of the text, then the text itself)
    let (len, at) = ((room[0] & 0xFFFF) as usize / 2, room[1] as *const u16);
    if st != 0 || at.is_null() || len > 16_000 { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(at, len) }) }
}

/// The user of each process, as far as Windows tells.
fn users() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    let mut names: HashMap<Vec<u8>, String> = HashMap::new();
    unsafe {
        let (mut at, mut n) = (std::ptr::null_mut::<WTS_PROCESS_INFOW>(), 0);
        if WTSEnumerateProcessesW(None, 0, 1, &mut at, &mut n).is_err() {
            return out;
        }
        for p in std::slice::from_raw_parts(at, n as usize) {
            if p.pUserSid.is_invalid() {
                continue;
            }
            let len = 8 + 4 * *p.pUserSid.0.cast::<u8>().add(1) as usize;
            let key = std::slice::from_raw_parts(p.pUserSid.0.cast::<u8>(), len).to_vec();
            let name = names.entry(key).or_insert_with(|| {
                let (mut a, mut d, mut an, mut dn, mut k) = ([0u16; 256], [0u16; 256], 256, 256, SID_NAME_USE::default());
                let ok = LookupAccountSidW(None, p.pUserSid, Some(PWSTR(a.as_mut_ptr())), &mut an, Some(PWSTR(d.as_mut_ptr())), &mut dn, &mut k);
                if ok.is_ok() { text(&a) } else { String::new() }
            });
            out.insert(p.ProcessId, name.clone());
        }
        WTSFreeMemory(at.cast());
    }
    out
}

type Shown = HashMap<u32, Vec<(isize, String)>>;

/// The windows on the taskbar, by process.
fn with_windows() -> Shown {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(to.0 as *mut Shown);
            let style = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 || style.contains(WS_EX_NOACTIVATE) || (style.contains(WS_EX_TOOLWINDOW) || owned) && !style.contains(WS_EX_APPWINDOW) {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            let mut class = [0u16; 64];
            GetClassNameW(h, &mut class);
            let class = text(&class);
            // (the desktop is a window too)
            if cloaked != 0 && class != "ApplicationFrameWindow" || class == "Progman" || class == "WorkerW" {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            // (a Store app's frame belongs to Windows, what is in it to the app)
            if class == "ApplicationFrameWindow" {
                match FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                    Ok(c) => {
                        GetWindowThreadProcessId(c, Some(&mut pid));
                    }
                    Err(_) => return true.into(),
                }
            }
            let mut title = [0u16; 256];
            GetWindowTextW(h, &mut title);
            out.entry(pid).or_default().push((h.0 as isize, text(&title)));
        }
        true.into()
    }
    let mut out = HashMap::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut out) as isize)) };
    out
}

fn network(h: &Handle) -> Option<u64> {
    let mut b = [0u64; 2];
    let st = unsafe { NtQueryInformationProcess(h.0.0, 114, b.as_mut_ptr().cast(), 16, std::ptr::null_mut()) };
    (st == 0).then(|| b[0].wrapping_add(b[1]))
}

fn is_eco(h: &Handle) -> bool {
    let mut s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
    let ok = unsafe { GetProcessInformation(h.0, ProcessPowerThrottling, (&raw mut s).cast(), size_of_val(&s) as u32) };
    ok.is_ok() && s.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0
}

const WINDOWS: &[&str] = &[
    "system idle process", "system", "secure system", "registry", "memory compression", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe", "explorer.exe",
    "system interrupts", "ngciso.exe", "vmmemcmzygote", "sihost.exe",
];

pub fn kind_of(exe: &str, path: &str, windows: usize) -> Kind {
    let exe = exe.to_ascii_lowercase();
    let ours = path.is_empty() || !path.contains('\\') || path.to_ascii_lowercase().starts_with(r"c:\windows\") || path.starts_with(r"\SystemRoot");
    if windows > 0 {
        Kind::App
    } else if ours && WINDOWS.contains(&exe.as_str()) {
        Kind::Windows
    } else {
        Kind::Background
    }
}

impl Looker {
    /// `gpu`: percent, engine and memory of each process that uses the graphics card.
    pub fn look(&mut self, gpu: &HashMap<u32, (f32, String, u64)>) -> Vec<Proc> {
        let now = Instant::now();
        let secs = self.when.map(|w| now.duration_since(w).as_secs_f64()).unwrap_or(0.);
        self.when = Some(now);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let raw = list();
        let mut windows = with_windows();
        // (new ones are asked for what stays the same)
        let users = if raw.iter().any(|r| !self.still.contains_key(&(r.pid, r.start))) { users() } else { HashMap::new() };
        let mut before = HashMap::with_capacity(raw.len());
        let mut out = Vec::with_capacity(raw.len());
        for r in raw {
            let key = (r.pid, r.start);
            let handle = (r.pid > 4).then(|| Handle::look(r.pid)).flatten();
            let still = self.still.entry(key).or_insert_with(|| Arc::new(still_of(&r, handle.as_ref(), &users))).clone();
            let net = handle.as_ref().and_then(network);
            let old = self.before.get(&key).copied();
            let rate = |now: u64, old: u64| if secs > 0. { now.saturating_sub(old) as f64 / secs } else { 0. };
            let cpu = old.map_or(0., |o| (rate(r.cpu, o.cpu) / 1e7 / cores * 100.).min(100.)) as f32;
            let disk = old.map_or(0., |o| rate(r.io, o.io));
            let sent = old.and_then(|o| Some(rate(net?, o.net?))).unwrap_or(0.);
            before.insert(key, Before { cpu: r.cpu, io: r.io, net });
            let mine = windows.remove(&r.pid).unwrap_or_default();
            let (g, engine, gmem) = gpu.get(&r.pid).cloned().unwrap_or_default();
            out.push(Proc {
                pid: r.pid,
                parent: r.parent,
                start: r.start,
                session: r.session,
                threads: r.threads,
                handles: r.handles,
                cpu_time: r.cpu,
                memory: r.memory,
                working_set: r.working_set,
                commit: r.commit,
                priority: r.priority,
                suspended: r.suspended,
                eco: handle.as_ref().is_some_and(is_eco),
                kind: kind_of(&still.exe, &still.path, mine.len()),
                windows: mine,
                still,
                cpu,
                disk,
                net: sent,
                gpu: g,
                gpu_engine: engine,
                gpu_memory: gmem,
            });
        }
        let alive: HashSet<(u32, u64)> = before.keys().copied().collect();
        self.still.retain(|k, _| alive.contains(k));
        self.before = before;
        out
    }
}

fn still_of(r: &Raw, h: Option<&Handle>, users: &HashMap<u32, String>) -> Still {
    let exe = if r.pid == 0 { "System Idle Process".to_string() } else { r.name.clone() };
    let path = if r.pid > 4 { path_of(r.pid) } else { String::new() };
    let f = if path.contains(":\\") { info::file(&path) } else { info::FileInfo::default() };
    let (mut critical, mut x86) = (r.pid <= 4, false);
    if let Some(h) = h {
        unsafe {
            let mut c = BOOL(0);
            critical = IsProcessCritical(h.0, &mut c).is_ok() && c.as_bool();
            let (mut m, mut n) = (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
            x86 = IsWow64Process2(h.0, &mut m, Some(&mut n)).is_ok() && m != IMAGE_FILE_MACHINE_UNKNOWN && m == IMAGE_FILE_MACHINE_I386;
        }
    } else if matches!(exe.to_ascii_lowercase().as_str(), "csrss.exe" | "smss.exe" | "wininit.exe" | "services.exe" | "lsass.exe") {
        critical = true;
    }
    let short = exe.strip_suffix(".exe").unwrap_or(&exe).to_string();
    let user = users.get(&r.pid).cloned().unwrap_or_else(|| if r.pid <= 4 { "SYSTEM".into() } else { String::new() });
    Still { description: if f.description.is_empty() { short } else { f.description }, company: f.company, command: h.map(command_of).unwrap_or_default(), exe, path, user, critical, x86 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_itself() {
        let mut l = Looker::default();
        l.look(&HashMap::new());
        let t = Instant::now();
        while t.elapsed().as_millis() < 300 {
            std::hint::black_box(1 + 1);
        }
        let all = l.look(&HashMap::new());
        let me = all.iter().find(|p| p.pid == std::process::id()).expect("this process");
        assert!(me.memory > 0 && me.threads > 0 && me.cpu > 0. && me.still.path.ends_with(".exe") && !me.still.command.is_empty(), "{me:?}");
        assert!(!me.suspended && !me.still.user.is_empty());
        assert!(all.iter().any(|p| p.pid == 4 && p.kind == Kind::Windows));
        // (paths come for processes that may not be opened too)
        assert!(all.iter().any(|p| p.still.exe == "csrss.exe" && p.still.path.to_lowercase().ends_with(r"\system32\csrss.exe")));
    }

    #[test]
    fn a_cut_list_is_no_crash() {
        assert!(parse(&[0; 100], 0).is_empty());
        assert_eq!(parse(&[0xFF; 300], 0).len(), 1);
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of("svchost.exe", r"C:\Windows\System32\svchost.exe", 0), Kind::Windows);
        assert_eq!(kind_of("svchost.exe", r"C:\Users\x\svchost.exe", 0), Kind::Background);
        assert_eq!(kind_of("explorer.exe", r"C:\Windows\explorer.exe", 1), Kind::App);
    }
}

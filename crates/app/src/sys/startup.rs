//! The programs that start with Windows.

use std::collections::HashMap;

use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_core::HSTRING;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE, Type, Value};

use super::info;
use crate::prefs::tr;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const TASKS: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Approved { machine: bool, list: &'static str, name: String },
    Task { app: String, task: String },
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub publisher: String,
    pub path: String,
    /// The picture of a Store app.
    pub logo: String,
    pub command: String,
    pub on: bool,
    pub place: Place,
    pub impact: Option<Impact>,
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Impact {
    None,
    Low,
    Medium,
    High,
}

fn root(machine: bool) -> &'static Key {
    if machine { LOCAL_MACHINE } else { CURRENT_USER }
}

/// Windows marks an entry off with an odd first byte; an entry it has no mark for is on.
fn approved(machine: bool, list: &str, name: &str) -> bool {
    root(machine).open(format!(r"{APPROVED}\{list}")).ok().and_then(|k| k.get_value(name).ok()).and_then(|v| v.first().copied()).is_none_or(|b| b & 1 == 0)
}

pub fn list() -> Vec<Entry> {
    let cost = measured();
    let mut out = Vec::new();
    let mut add = |file: String, fallback: &str, command: String, place: Place| {
        let on = match &place {
            Place::Approved { machine, list, name } => approved(*machine, list, name),
            Place::Task { .. } => true,
        };
        let f = info::file(&file);
        let exe = file.rsplit('\\').next().unwrap_or_default().to_lowercase();
        let impact = cost.as_ref().map(|c| if on { c.get(&exe).copied().unwrap_or(Impact::Low) } else { Impact::None });
        out.push(Entry { name: if f.description.is_empty() { fallback.into() } else { f.description }, publisher: f.company, path: file, logo: String::new(), command, on, place, impact });
    };
    for (machine, key, list) in [(false, RUN, "Run"), (true, RUN, "Run"), (true, RUN32, "Run32")] {
        let Ok(k) = root(machine).open(key) else { continue };
        for (name, value) in k.values().into_iter().flatten() {
            let command = String::try_from(value).unwrap_or_default();
            if !name.is_empty() && !command.is_empty() {
                add(info::program_of(&command), &name, command, Place::Approved { machine, list, name: name.clone() });
            }
        }
    }
    for (machine, var) in [(false, "APPDATA"), (true, "ProgramData")] {
        let folder = format!(r"{}\Microsoft\Windows\Start Menu\Programs\Startup", std::env::var(var).unwrap_or_default());
        for f in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if !name.eq_ignore_ascii_case("desktop.ini") {
                let path = f.path().to_string_lossy().to_string();
                add(path.clone(), name.trim_end_matches(".lnk"), path, Place::Approved { machine, list: "StartupFolder", name: name.clone() });
            }
        }
    }
    out.extend(store_apps());
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// The picture file for an address in a package: the plain name often stands for several sizes.
fn logo(address: &str) -> Option<String> {
    let raw = address.trim_start_matches("file:///").replace('/', "\\");
    let mut bytes = Vec::new();
    let mut rest = raw.as_bytes();
    while let [b, more @ ..] = rest {
        let code = (*b == b'%').then(|| more.get(..2)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*b));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    let path = std::path::PathBuf::from(String::from_utf8(bytes).ok()?);
    if path.is_file() {
        return Some(path.to_string_lossy().into());
    }
    let start = format!("{}.", path.file_stem()?.to_string_lossy().to_lowercase());
    let fits = |f: &std::fs::DirEntry| f.file_name().to_string_lossy().to_lowercase().starts_with(&start) && f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
    std::fs::read_dir(path.parent()?).ok()?.flatten().filter(fits).max_by_key(|f| f.metadata().map_or(0, |m| m.len())).map(|f| f.path().to_string_lossy().into())
}

/// The name and picture of a Store app by its family name.
pub fn package(family: &str) -> Option<(String, String)> {
    if !family.contains('_') || family.contains('\\') {
        return None;
    }
    let all = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
    let p = all.into_iter().next()?;
    let name = p.DisplayName().map(|n| n.to_string()).unwrap_or_default();
    let picture = p.Logo().and_then(|u| u.RawUri()).ok().and_then(|u| logo(&u.to_string())).unwrap_or_default();
    Some((if name.starts_with("ms-resource:") { String::new() } else { name }, picture))
}

fn store_apps() -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(k) = CURRENT_USER.open(TASKS) else { return out };
    let all = PackageManager::new().and_then(|m| m.FindPackagesByUserSecurityId(&HSTRING::new()));
    let known: HashMap<String, Package> = all.map(|l| l.into_iter().filter_map(|p| Some((p.Id().ok()?.FamilyName().ok()?.to_string(), p))).collect()).unwrap_or_default();
    let shown = |s: windows_core::Result<HSTRING>| s.ok().map(|n| n.to_string()).filter(|n| !n.is_empty() && !n.starts_with("ms-resource:"));
    for app in k.keys().into_iter().flatten() {
        let (Some(p), Ok(a)) = (known.get(&app), k.open(&app)) else { continue };
        for task in a.keys().into_iter().flatten() {
            // (a start-up task keeps its state with the time it was last turned off; other keys here have no such pair)
            let Ok(t) = a.open(&task) else { continue };
            if let (Ok(state), true) = (t.get_u32("State"), t.get_type("LastDisabledTime").is_ok() || t.get_type("UserEnabledStartupOnce").is_ok()) {
                out.push(Entry {
                    name: shown(p.DisplayName()).unwrap_or_else(|| app.split('_').next().unwrap_or(&app).to_string()),
                    publisher: shown(p.PublisherDisplayName()).unwrap_or_default(),
                    path: String::new(),
                    logo: p.Logo().and_then(|u| u.RawUri()).ok().and_then(|u| logo(&u.to_string())).unwrap_or_default(),
                    command: tr("Store app", "Store-App").into(),
                    on: matches!(state, 2 | 4),
                    place: Place::Task { app: app.clone(), task },
                    impact: None,
                });
            }
        }
    }
    out
}

/// What Windows measured at the last sign-in; only an administrator may read it.
fn measured() -> Option<HashMap<String, Impact>> {
    let dir = std::fs::read_dir(r"C:\Windows\System32\wdi\LogFiles\StartupInfo").ok()?;
    let newest = dir.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "xml")).max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())?;
    let b = std::fs::read(newest.path()).ok()?;
    let text = match b.strip_prefix(&[0xFF, 0xFE]) {
        Some(w) => String::from_utf16_lossy(&w.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(&b).to_string(),
    };
    Some(costs(&text))
}

/// `<Process Name="C:\x.exe" ...> <DiskUsage Units="bytes">1</DiskUsage> <CpuUsage Units="us">2</CpuUsage>`
fn costs(xml: &str) -> HashMap<String, Impact> {
    let mut out = HashMap::new();
    for part in xml.split("<Process ").skip(1) {
        let name = part.split_once("Name=\"").and_then(|x| x.1.split_once('"')).map_or("", |x| x.0);
        let num = |tag: &str| part.split_once(tag).and_then(|x| x.1.split_once('>')).and_then(|x| x.1.split_once('<')).and_then(|x| x.0.trim().parse::<u64>().ok()).unwrap_or(0);
        out.insert(name.rsplit('\\').next().unwrap_or_default().to_lowercase(), impact(num("<CpuUsage"), num("<DiskUsage")));
    }
    out
}

/// Microsoft's limits: high over one second or 3 MB, low under 0.3 seconds and 300 KB.
fn impact(us: u64, bytes: u64) -> Impact {
    if us > 1_000_000 || bytes > 3 << 20 {
        Impact::High
    } else if us >= 300_000 || bytes >= 300 << 10 {
        Impact::Medium
    } else {
        Impact::Low
    }
}

pub fn set(place: &Place, on: bool) -> Result<(), String> {
    match place {
        Place::Approved { machine, list, name } => {
            let t = unsafe { GetSystemTimeAsFileTime() };
            let k = root(*machine).create(format!(r"{APPROVED}\{list}")).map_err(|e| e.message())?;
            let mut v = Value::from(&mark(on, (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64)[..]);
            v.set_ty(Type::Bytes);
            k.set_value(name, &v).map_err(|e| e.message())
        }
        Place::Task { app, task } => {
            let k = CURRENT_USER.create(format!(r"{TASKS}\{app}\{task}")).map_err(|e| e.message())?;
            // (3 and 4 are decisions of an administrator)
            if k.get_u32("State").is_ok_and(|s| s > 2) {
                return Err(tr("An administrator decides about this app.", "Über diese App entscheidet ein Administrator.").into());
            }
            k.set_u32("State", if on { 2 } else { 1 }).map_err(|e| e.message())
        }
    }
}

fn mark(on: bool, time: u64) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    if !on {
        b[4..].copy_from_slice(&time.to_le_bytes());
    }
    b
}

/// Seconds the board needed before Windows began.
pub fn bios_seconds() -> Option<f32> {
    let ms = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Power").ok()?.get_u32("FwPOSTTime").ok()?;
    (ms > 0).then_some(ms as f32 / 1000.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        assert_eq!(mark(true, 9), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(mark(false, 0x0201), [3, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn costs_of_a_start() {
        let c = costs(r#"<S><Process Name="C:\a\B.exe" PID="1"><DiskUsage Units="bytes">10</DiskUsage><CpuUsage Units="us">400000</CpuUsage></Process><Process Name="c.exe"><DiskUsage Units="bytes">9999999</DiskUsage></Process></S>"#);
        assert_eq!((c["b.exe"], c["c.exe"]), (Impact::Medium, Impact::High));
    }

    #[test]
    fn reads_the_list() {
        for e in list() {
            assert!(!e.name.is_empty(), "{e:?}");
        }
    }
}

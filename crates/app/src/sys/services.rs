//! Windows' services.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::System::Services::*;
use windows_core::{HSTRING, PCWSTR};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Service {
    pub name: String,
    pub title: String,
    pub description: String,
    pub group: String,
    pub pid: u32,
    /// As Windows numbers it: 1 stopped, 2 starting, 3 stopping, 4 running, 7 paused.
    pub state: u32,
    pub can_stop: bool,
}

struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn manager() -> Result<Sc, String> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE) }.map(Sc).map_err(|e| e.message())
}

/// Reads the list; what a service is (its description and group) is kept.
#[derive(Default)]
pub struct Looker {
    facts: HashMap<String, (String, String)>,
}

impl Looker {
    pub fn look(&mut self) -> Vec<Service> {
        let Ok(m) = manager() else { return Vec::new() };
        // (Windows takes no more than 256 KB)
        let mut room = vec![0u64; 32 * 1024];
        let mut out = Vec::new();
        let mut next = 0u32;
        loop {
            let (mut need, mut n) = (0, 0);
            unsafe {
                let b = std::slice::from_raw_parts_mut(room.as_mut_ptr().cast::<u8>(), room.len() * 8);
                let done = EnumServicesStatusExW(m.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, Some(b), &mut need, &mut n, Some(&mut next), PCWSTR::null()).is_ok();
                for s in std::slice::from_raw_parts(room.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), n as usize) {
                    let st = &s.ServiceStatusProcess;
                    let name = s.lpServiceName.to_string().unwrap_or_default();
                    let (description, group) = self.facts.entry(name.clone()).or_insert_with(|| facts(&m, &name)).clone();
                    out.push(Service { name, title: s.lpDisplayName.to_string().unwrap_or_default(), description, group, pid: st.dwProcessId, state: st.dwCurrentState.0, can_stop: st.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0 });
                }
                if done || n == 0 {
                    break;
                }
            }
        }
        out.sort_by_key(|s| s.name.to_lowercase());
        out
    }
}

fn facts(m: &Sc, name: &str) -> (String, String) {
    unsafe {
        let Ok(s) = OpenServiceW(m.0, &HSTRING::from(name), SERVICE_QUERY_CONFIG).map(Sc) else { return Default::default() };
        let mut room = [0u64; 1024];
        let mut n = 0;
        let mut group = String::new();
        let at = room.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        if QueryServiceConfigW(s.0, Some(at), 8192, &mut n).is_ok() {
            group = group_of(&(*at).lpBinaryPathName.to_string().unwrap_or_default());
        }
        let mut text = String::new();
        let b = std::slice::from_raw_parts_mut(room.as_mut_ptr().cast::<u8>(), 8192);
        if QueryServiceConfig2W(s.0, SERVICE_CONFIG_DESCRIPTION, Some(b), &mut n).is_ok() {
            let d = &*room.as_ptr().cast::<SERVICE_DESCRIPTIONW>();
            if !d.lpDescription.is_null() {
                text = d.lpDescription.to_string().unwrap_or_default();
            }
        }
        (text, group)
    }
}

/// The group of a service that shares its process: `svchost.exe -k netsvcs -p`.
fn group_of(command: &str) -> String {
    let mut words = command.split_whitespace();
    if command.to_ascii_lowercase().contains("svchost.exe") && words.any(|w| w.eq_ignore_ascii_case("-k")) { words.next().unwrap_or_default().to_string() } else { String::new() }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Start,
    Stop,
    Restart,
}

/// Asks a service to start or stop and waits until it did, at most 20 seconds.
pub fn act(name: &str, what: Do) -> Result<(), String> {
    let m = manager()?;
    let rights = SERVICE_QUERY_STATUS | if what != Do::Stop { SERVICE_START } else { 0 } | if what != Do::Start { SERVICE_STOP } else { 0 };
    unsafe {
        let s = OpenServiceW(m.0, &HSTRING::from(name), rights).map(Sc).map_err(|e| e.message())?;
        if what != Do::Start {
            let mut st = SERVICE_STATUS::default();
            ControlService(s.0, SERVICE_CONTROL_STOP, &mut st).map_err(|e| e.message())?;
            wait(&s, SERVICE_STOPPED)?;
        }
        if what != Do::Stop {
            StartServiceW(s.0, None).map_err(|e| e.message())?;
            wait(&s, SERVICE_RUNNING)?;
        }
    }
    Ok(())
}

fn wait(s: &Sc, want: SERVICE_STATUS_CURRENT_STATE) -> Result<(), String> {
    let since = Instant::now();
    loop {
        let mut st = SERVICE_STATUS::default();
        unsafe { QueryServiceStatus(s.0, &mut st) }.map_err(|e| e.message())?;
        if st.dwCurrentState == want {
            return Ok(());
        }
        if since.elapsed() > Duration::from_secs(20) {
            return Err(crate::prefs::tr("The service did not answer in time.", "Der Dienst hat nicht rechtzeitig reagiert.").into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups() {
        assert_eq!(group_of(r"C:\WINDOWS\system32\svchost.exe -k netsvcs -p"), "netsvcs");
        assert_eq!(group_of(r"C:\x\other.exe -k a"), "");
    }

    #[test]
    fn lists_services() {
        let all = Looker::default().look();
        let rpc = all.iter().find(|s| s.name.eq_ignore_ascii_case("RpcSs")).expect("RpcSs is in every Windows");
        assert!(all.len() > 100 && rpc.state == 4 && rpc.pid > 0 && !rpc.description.is_empty() && !rpc.group.is_empty(), "{rpc:?}");
    }
}

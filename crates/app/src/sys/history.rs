//! What each app sent and received in the last 30 days, as Windows counted it.

use std::collections::HashMap;

use windows::Foundation::DateTime;
use windows::Networking::Connectivity::{NetworkInformation, NetworkUsageStates, TriStates};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

use super::info;

#[derive(Clone, Debug, Default)]
pub struct Used {
    pub name: String,
    pub path: String,
    /// The picture of a Store app.
    pub logo: String,
    pub sent: u64,
    pub received: u64,
}

pub fn list() -> Result<Vec<Used>, String> {
    read().map_err(|e| e.message())
}

fn read() -> windows_core::Result<Vec<Used>> {
    let t = unsafe { GetSystemTimeAsFileTime() };
    let now = (t.dwHighDateTime as i64) << 32 | t.dwLowDateTime as i64;
    let start = DateTime { UniversalTime: now - 30 * 24 * 3600 * 10_000_000 };
    let any = NetworkUsageStates { Roaming: TriStates::DoNotCare, Shared: TriStates::DoNotCare };
    let mut all: HashMap<String, Used> = HashMap::new();
    // (all are asked at once: each takes its time)
    let asked: Vec<_> = NetworkInformation::GetConnectionProfiles()?.into_iter().map(|p| p.GetAttributedNetworkUsageAsync(start, DateTime { UniversalTime: now }, any)).collect();
    for a in asked {
        // (a connection without figures is no reason to show nothing)
        let Ok(list) = a.and_then(|a| a.join()) else { continue };
        for u in list {
            let id = u.AttributionId()?.to_string();
            // (without a name it is the sum of all)
            if id.is_empty() {
                continue;
            }
            let path = info::dos_path(&id);
            let path = if path.contains(":\\") { path } else { String::new() };
            let shown = u.AttributionName().map(|n| n.to_string()).unwrap_or_default();
            let e = all.entry(id.clone()).or_insert_with(|| {
                let d = info::file(&path).description;
                let (store, logo) = if path.is_empty() { super::startup::package(&id).unwrap_or_default() } else { Default::default() };
                let name = [d, store, shown].into_iter().find(|n| !n.trim().is_empty()).unwrap_or_else(|| id.rsplit('\\').next().unwrap_or_default().to_string());
                Used { name, path, logo, ..Used::default() }
            });
            e.sent += u.BytesSent()?;
            e.received += u.BytesReceived()?;
        }
    }
    let mut out = together(all.into_values().filter(|u| u.sent + u.received > 0).collect());
    out.sort_by_key(|u| u.name.to_lowercase());
    Ok(out)
}

/// Programs that ran from several places (updaters in ever new folders) are one line, with the place that counts most.
fn together(mut all: Vec<Used>) -> Vec<Used> {
    all.sort_by_key(|u| std::cmp::Reverse(u.sent + u.received));
    let mut out: Vec<Used> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for u in all {
        let n = *at.entry(u.name.to_lowercase()).or_insert(out.len());
        match out.get_mut(n) {
            Some(o) => (o.sent, o.received) = (o.sent + u.sent, o.received + u.received),
            None => out.push(u),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_line_for_each_program() {
        let u = |name: &str, path: &str, n| super::Used { name: name.into(), path: path.into(), sent: n, received: 1, ..Default::default() };
        let l = super::together(vec![u("a", "1", 5), u("b", "2", 7), u("A", "3", 9)]);
        assert_eq!(l.iter().map(|u| (u.path.as_str(), u.sent, u.received)).collect::<Vec<_>>(), [("3", 14, 2), ("2", 7, 1)]);
    }

    #[test]
    fn reads_the_figures() {
        let t = std::time::Instant::now();
        let l = super::list();
        println!("history: {:?}", t.elapsed());
        println!("{:?}", l.as_ref().map(|l| (l.len(), l.iter().take(5).collect::<Vec<_>>())));
        assert!(l.is_ok(), "{l:?}");
    }
}

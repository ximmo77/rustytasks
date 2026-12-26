//! The columns of Processes: which are shown, in what order and how wide, and what the user's Task Manager says about that.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::prefs::{self, Prefs, tr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Is {
    Type,
    Status,
    Publisher,
    Pid,
    Process,
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
    Engine,
    Command,
}

pub const N: usize = 12;

impl Is {
    pub const ALL: [Is; N] = [Is::Type, Is::Status, Is::Publisher, Is::Pid, Is::Process, Is::Cpu, Is::Memory, Is::Disk, Is::Network, Is::Gpu, Is::Engine, Is::Command];

    pub fn title(self) -> &'static str {
        match self {
            Is::Type => tr("Type", "Typ"),
            Is::Status => "Status",
            Is::Publisher => tr("Publisher", "Herausgeber"),
            Is::Pid => "PID",
            Is::Process => tr("Process name", "Prozessname"),
            Is::Cpu => "CPU",
            Is::Memory => tr("Memory", "Speicher"),
            Is::Disk => tr("Disk", "Datenträger"),
            Is::Network => tr("Network", "Netzwerk"),
            Is::Gpu => "GPU",
            Is::Engine => tr("GPU engine", "GPU-Modul"),
            Is::Command => tr("Command line", "Befehlszeile"),
        }
    }

    /// Figures stand at the right and begin with the largest.
    pub fn figure(self) -> bool {
        matches!(self, Is::Pid | Is::Cpu | Is::Memory | Is::Disk | Is::Network | Is::Gpu)
    }

    /// Its name in Task Manager's own file.
    fn windows(self) -> &'static str {
        ["TmColType", "TmColAppStatus", "TmColPublisher", "TmColPid", "TmColProcessName", "TmColCPUPercent", "TmColMemory", "TmColDisk", "TmColNetwork", "TmColGPUPercent", "TmColGpuEngineName", "TmColCommandLine"][self as usize]
    }
}

const WIDTHS: [u16; N] = [150, 126, 170, 76, 170, 78, 104, 104, 100, 78, 150, 480];
/// Below that the words of the column do not fit any more.
const LEAST: [u16; N] = [90, 90, 90, 72, 90, 78, 104, 104, 100, 78, 110, 120];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    /// One bit for each column.
    on: u16,
    order: [u8; N],
    widths: [u16; N],
    /// One bit for each column whose width the user has pulled: that may be as narrow as they like.
    pulled: u16,
    /// The name, or the column with this number less one.
    sort: u8,
    pub down: bool,
    /// Memory, disk and network in percent.
    pub percent: [bool; 3],
}

impl Default for Shown {
    fn default() -> Self {
        let on = [Is::Status, Is::Cpu, Is::Memory, Is::Disk, Is::Network, Is::Gpu, Is::Engine].iter().map(|c| 1 << *c as u16).sum();
        Shown { on, order: std::array::from_fn(|i| i as u8), widths: WIDTHS, pulled: 0, sort: 0, down: false, percent: [false; 3] }
    }
}

impl Shown {
    pub fn has(&self, c: Is) -> bool {
        self.on >> c as u16 & 1 == 1
    }

    pub fn flip(&mut self, c: Is) {
        self.on ^= 1 << c as u16;
    }

    pub fn list(&self) -> Vec<Is> {
        in_order(&self.order).into_iter().map(|n| Is::ALL[n]).filter(|c| self.has(*c)).collect()
    }

    pub fn width(&self, c: Is) -> f32 {
        let least = if self.pulled >> c as u16 & 1 == 1 { NARROWEST } else { LEAST[c as usize] };
        self.widths[c as usize].clamp(least, WIDEST) as f32
    }

    /// The place among the shown columns that it is sorted by, the name being 0.
    pub fn order(&self) -> (usize, bool) {
        let at = self.list().iter().position(|c| *c as u8 + 1 == self.sort);
        at.map_or((0, self.sort == 0 && self.down), |n| (n + 1, self.down))
    }

    pub fn sort_by(&mut self, place: usize, down: bool) {
        self.sort = place.checked_sub(1).and_then(|n| self.list().get(n).copied()).map_or(0, |c| c as u8 + 1);
        self.down = down;
    }
}

pub const NARROWEST: u16 = 40;
const WIDEST: u16 = 2000;
/// The most columns a page has.
const MOST: usize = 21;

/// How the user has pulled the columns of a page; Processes keeps only the name's width here.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lay {
    /// 0 is the width it has by itself, for the name as much as is left over.
    name: u16,
    order: [u8; MOST],
    widths: [u16; MOST],
}

impl Default for Lay {
    fn default() -> Self {
        Lay { name: 0, order: std::array::from_fn(|i| i as u8), widths: [0; MOST] }
    }
}

impl Lay {
    pub fn name(&self) -> Option<f32> {
        (self.name > 0).then(|| self.name.clamp(NARROWEST, WIDEST) as f32)
    }

    pub fn width(&self, n: usize, first: f32) -> f32 {
        if self.widths[n] == 0 { first } else { self.widths[n].clamp(NARROWEST, WIDEST) as f32 }
    }

    pub fn place(&self, n: usize) -> usize {
        in_order(&self.order).iter().position(|o| *o == n).unwrap_or(MOST)
    }
}

/// Every column once, whatever a file changed by hand says.
fn in_order(order: &[u8]) -> Vec<usize> {
    let mut l: Vec<usize> = (0..order.len()).collect();
    l.sort_by_key(|n| order.iter().position(|o| *o as usize == *n).unwrap_or(order.len()));
    l
}

/// Puts column `n` at a place among the shown ones, counted before it is taken out.
fn put(order: &mut [u8], shown: &[usize], n: usize, place: usize) {
    let (next, after) = match shown.get(place) {
        Some(next) => (*next, 0),
        None => (shown.last().copied().unwrap_or(n), 1),
    };
    if next == n {
        return;
    }
    let mut l = in_order(order);
    l.retain(|o| *o != n);
    let at = l.iter().position(|o| *o == next).map_or(l.len(), |i| i + after);
    l.insert(at, n);
    order.iter_mut().zip(l).for_each(|(o, n)| *o = n as u8);
}

/// Makes a column of a page this wide, `None` being the name.
pub fn pull(p: &mut Prefs, page: usize, n: Option<usize>, width: f32) {
    let w = width.round().clamp(NARROWEST as f32, WIDEST as f32) as u16;
    match n {
        None => p.lays[page].name = w,
        Some(n) if page == 0 => {
            p.shown.widths[n] = w;
            p.shown.pulled |= 1 << n;
        }
        Some(n) => p.lays[page].widths[n] = w,
    }
}

/// The name takes what is left over again.
pub fn free_name(p: &mut Prefs, page: usize) {
    p.lays[page].name = 0;
}

pub fn shift(p: &mut Prefs, page: usize, shown: &[usize], n: usize, place: usize) {
    if page == 0 { put(&mut p.shown.order, shown, n, place) } else { put(&mut p.lays[page].order, shown, n, place) }
}

/// Task Manager's flags of a column: not shown, and the one it is sorted by.
const HIDDEN: u64 = 0x0100_0000;
const SORTED: u64 = 0x0200_0000;

/// Takes over what Task Manager's file says and what has a counterpart here; false when it is not such a file.
fn take(file: &Value, p: &mut Prefs) -> bool {
    let tab = |n: u64| file["ListSettings"]["Lists"].as_array()?.iter().find(|l| l["TabId"] == n)?["Columns"].as_array();
    let Some(theirs) = tab(0) else { return false };
    p.lays[0] = Lay::default();
    let s = &mut p.shown;
    s.pulled = 0;
    let mut places: Vec<(u64, u8)> = Vec::new();
    for c in Is::ALL {
        let Some(t) = theirs.iter().find(|t| t["ColElementId"] == c.windows()) else {
            places.push((u64::MAX, c as u8));
            continue;
        };
        let flags = t["Flags"].as_u64().unwrap_or(HIDDEN);
        if s.has(c) != (flags & HIDDEN == 0) {
            s.flip(c);
        }
        if let Some(w) = t["ColWidthRp"].as_u64().filter(|w| *w > 0) {
            s.widths[c as usize] = w.min(WIDEST as u64) as u16;
        }
        places.push((t["ColOrder"].as_u64().unwrap_or(u64::MAX), c as u8));
    }
    places.sort();
    s.order = std::array::from_fn(|i| places[i].1);
    if let Some(t) = theirs.iter().find(|t| t["Flags"].as_u64().unwrap_or(0) & SORTED != 0) {
        s.sort = Is::ALL.into_iter().find(|c| t["ColElementId"] == c.windows()).map_or(0, |c| c as u8 + 1);
        s.down = t["SortDir"] == 1;
    }
    // (it leaves out what is off)
    let on = |name: &str| file[name].as_bool().unwrap_or(false);
    s.percent = [on("MemoryAsPercentage"), on("DiskAsPercentage"), on("NetworkAsPercentage")];
    if let Some(on) = file["GroupingOn"].as_bool() {
        p.grouped = on;
    }
    p.on_top = on("AlwaysOnTop");
    if let Some(open) = file["IsNavigationMenuOpened"].as_bool() {
        p.narrow = !open;
    }
    // Details: the columns whose places are known for sure, theirs and ours
    if let Some(bits) = file["TableSetting"]["Tables"][0]["SelectedColumns"].as_u64() {
        for (theirs, ours) in [(2, 0), (3, 1), (4, 2), (7, 3), (14, 5), (37, 12), (40, 20)] {
            p.columns = p.columns & !(1 << ours) | ((bits >> theirs & 1) as u32) << ours;
        }
    }
    true
}

/// Reads the settings of Windows' Task Manager; its file is only looked at, never changed.
pub fn from_windows() -> Result<(), String> {
    let none = || tr("Windows' Task Manager has not saved any settings yet. Open and close it once.", "Der Windows-Task-Manager hat noch keine Einstellungen gespeichert. Öffne und schließe ihn einmal.").to_string();
    let dir = std::env::var_os("LOCALAPPDATA").ok_or_else(none)?;
    let bytes = std::fs::read(std::path::Path::new(&dir).join(r"Microsoft\Windows\TaskManager\settings.json")).map_err(|_| none())?;
    let file: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).map_err(|e| e.to_string())?;
    let mut p = prefs::get();
    if !take(&file, &mut p) {
        return Err(none());
    }
    p.taken = true;
    prefs::update(true, |now| *now = p);
    Ok(())
}

/// Once, at the first start.
pub fn first_start() {
    if !prefs::get().taken {
        let _ = from_windows();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Value {
        let c = |id: &str, order: u64, dir: u64, flags: u64, w: u64| serde_json::json!({"ColElementId": id, "ColOrder": order, "SortDir": dir, "Flags": flags, "ColWidthRp": w});
        serde_json::json!({
            "MemoryAsPercentage": true, "IsNavigationMenuOpened": true,
            "ListSettings": {"Lists": [{"TabId": 0, "Columns": [
                c("TmColFriendlyName", 0, 255, 5243137, 321), c("TmColAppStatus", 2, 0, 17957377, 120), c("TmColPid", 4, 0, 2099200, 50),
                c("TmColCommandLine", 5, 0, 1048832, 856), c("TmColCPUPercent", 6, 1, 35980288, 73), c("TmColGpuEngineName", 11, 0, 152043776, 200)
            ]}]},
            "TableSetting": {"Tables": [{"SelectedColumns": 1236950597789u64}]}
        })
    }

    #[test]
    fn takes_over_from_windows() {
        let mut p = Prefs { narrow: true, ..Prefs::default() };
        p.shown.on = 0;
        assert!(take(&file(), &mut p));
        assert_eq!(p.shown.list(), [Is::Pid, Is::Command, Is::Cpu]);
        assert_eq!((p.shown.order(), p.shown.percent), ((3, true), [true, false, false]));
        assert_eq!((p.shown.width(Is::Command), p.shown.width(Is::Pid)), (856., 72.));
        // (nothing said about groups: they stay)
        assert!(p.grouped && !p.narrow);
        assert_eq!(p.columns, crate::view::DETAILS_AT_FIRST);
    }

    #[test]
    fn a_strange_file_changes_nothing() {
        let mut p = Prefs::default();
        for f in ["{}", "[]", r#"{"ListSettings":{"Lists":[{"TabId":3}]}}"#] {
            assert!(!take(&serde_json::from_str(f).unwrap(), &mut p));
        }
        assert_eq!(p, Prefs::default());
    }

    #[test]
    fn sorting_stays_with_its_column() {
        let mut s = Shown::default();
        s.sort_by(2, true);
        assert_eq!(s.order(), (2, true));
        s.flip(Is::Pid); // (stands before the processor)
        assert_eq!(s.order(), (3, true));
        s.flip(Is::Cpu);
        assert_eq!(s.order(), (0, false));
    }

    #[test]
    fn columns_go_where_they_are_put() {
        let mut p = Prefs::default();
        let list = |p: &Prefs| p.shown.list().iter().map(|c| *c as usize).collect::<Vec<_>>();
        let first = list(&p); // Status, CPU, Memory, Disk, Network, GPU, engine
        p.shown.sort_by(2, true);
        shift(&mut p, 0, &first, Is::Cpu as usize, 0);
        assert_eq!(list(&p)[..3], [Is::Cpu as usize, Is::Status as usize, Is::Memory as usize]);
        assert_eq!(p.shown.order(), (1, true));
        let now = list(&p);
        shift(&mut p, 0, &now, Is::Cpu as usize, now.len());
        assert_eq!(list(&p).last(), Some(&(Is::Cpu as usize)));
        let now = list(&p);
        // (on either side of itself it stays)
        for place in [2, 3] {
            shift(&mut p, 0, &now, now[2], place);
            assert_eq!(list(&p), now);
        }
        shift(&mut p, 5, &[0, 3, 7], 7, 1);
        assert!(p.lays[5].place(0) < p.lays[5].place(7) && p.lays[5].place(7) < p.lays[5].place(3));
        let broken = Lay { order: [9; MOST], ..Lay::default() };
        assert_eq!((0..MOST).map(|n| broken.place(n)).sum::<usize>(), (0..MOST).sum::<usize>());
    }

    #[test]
    fn widths_are_kept_within_reason() {
        let mut p = Prefs::default();
        pull(&mut p, 0, Some(Is::Memory as usize), 60.4);
        pull(&mut p, 5, Some(3), -20.);
        pull(&mut p, 5, None, 9000.);
        assert_eq!((p.shown.width(Is::Memory), p.lays[5].width(3, 100.), p.lays[5].width(4, 100.), p.lays[5].name()), (60., 40., 100., Some(2000.)));
        assert_eq!(serde_json::from_str::<Prefs>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
        free_name(&mut p, 5);
        assert_eq!(p.lays[5].name(), None);
    }

    #[test]
    fn old_settings_still_count() {
        let p: Prefs = serde_json::from_str(r#"{"frost": 7, "columns": 3}"#).unwrap();
        assert!(p.frost == 7 && p.shown == Shown::default() && !p.taken);
    }
}

//! Processor, memory, disks, network and graphics cards: figures of the moment, and what stays the same.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{CloseHandle, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::*;
use windows_core::{HSTRING, PCWSTR};
use windows_registry::LOCAL_MACHINE;

use super::text;

#[derive(Clone, Default, Debug)]
pub struct CpuFacts {
    pub name: String,
    pub base_mhz: u32,
    pub sockets: u32,
    pub cores: u32,
    pub logical: u32,
    pub virtualization: bool,
    /// Bytes of level 1, 2, 3.
    pub cache: [u64; 3],
}

#[derive(Clone, Default, Debug)]
pub struct Cpu {
    pub percent: f32,
    pub each: Vec<f32>,
    pub mhz: f32,
    pub uptime: u64,
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
}

#[derive(Clone, Default, Debug)]
pub struct MemoryFacts {
    pub speed: u32,
    pub slots: u32,
    pub used_slots: u32,
    pub form: String,
    pub kind: String,
    pub installed: u64,
}

#[derive(Clone, Default, Debug)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub committed: u64,
    pub limit: u64,
    pub cached: u64,
    pub paged: u64,
    pub nonpaged: u64,
    pub modified: u64,
    pub free: u64,
}

impl Memory {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    pub fn percent(&self) -> f32 {
        if self.total == 0 { 0. } else { self.used() as f32 / self.total as f32 * 100. }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Disk {
    pub index: u32,
    pub letters: String,
    pub model: String,
    pub kind: &'static str,
    pub capacity: u64,
    pub formatted: u64,
    pub system: bool,
    pub page_file: bool,
    pub active: f32,
    pub response_ms: f32,
    pub read: f64,
    pub write: f64,
}

#[derive(Clone, Default, Debug)]
pub struct Net {
    pub key: u64,
    pub name: String,
    pub adapter: String,
    pub wifi: bool,
    pub v4: String,
    pub v6: String,
    pub link: u64,
    pub sent: f64,
    pub received: f64,
}

#[derive(Clone, Default, Debug)]
pub struct Gpu {
    pub key: u64,
    pub name: String,
    pub percent: f32,
    pub engines: Vec<(String, f32)>,
    pub dedicated: u64,
    pub dedicated_total: u64,
    pub shared: u64,
    pub shared_total: u64,
    pub driver: String,
    pub driver_date: String,
    pub directx: String,
    pub place: String,
    pub celsius: Option<f32>,
}

#[derive(Clone, Default, Debug)]
pub struct Machine {
    pub cpu: Cpu,
    pub memory: Memory,
    pub disks: Vec<Disk>,
    pub nets: Vec<Net>,
    pub gpus: Vec<Gpu>,
}

/// Percent, engine and memory of each process that uses a graphics card.
pub type GpuUse = HashMap<u32, (f32, String, u64)>;

struct Counters {
    query: PDH_HQUERY,
    all: HashMap<&'static str, PDH_HCOUNTER>,
}

const PATHS: &[&str] = &[
    r"\Processor Information(*)\% Processor Time",
    r"\Processor Information(_Total)\% Processor Performance",
    r"\PhysicalDisk(*)\% Idle Time",
    r"\PhysicalDisk(*)\Disk Read Bytes/sec",
    r"\PhysicalDisk(*)\Disk Write Bytes/sec",
    r"\PhysicalDisk(*)\Avg. Disk sec/Transfer",
    r"\Memory\Modified Page List Bytes",
    r"\Memory\Free & Zero Page List Bytes",
    r"\GPU Engine(*)\Utilization Percentage",
    r"\GPU Process Memory(*)\Dedicated Usage",
    r"\GPU Adapter Memory(*)\Dedicated Usage",
    r"\GPU Adapter Memory(*)\Shared Usage",
];

impl Counters {
    fn new() -> Self {
        let mut query = PDH_HQUERY::default();
        let mut all = HashMap::new();
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) == 0 {
                for p in PATHS {
                    let mut c = PDH_HCOUNTER::default();
                    if PdhAddEnglishCounterW(query, &HSTRING::from(*p), 0, &mut c) == 0 {
                        all.insert(*p, c);
                    }
                }
                PdhCollectQueryData(query);
            }
        }
        Counters { query, all }
    }

    fn collect(&self) {
        unsafe { PdhCollectQueryData(self.query) };
    }

    /// Every instance of a counter with its value.
    fn read(&self, path: &str) -> Vec<(String, f64)> {
        let Some(c) = self.all.get(path) else { return Vec::new() };
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000 /* PDH_FMT_NOCAP100 */);
        unsafe {
            let (mut size, mut n) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(*c, format, &mut size, &mut n, None) != PDH_MORE_DATA {
                return Vec::new();
            }
            let mut room = vec![0u64; size as usize / 8 + 1];
            let at = room.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(*c, format, &mut size, &mut n, Some(at)) != 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(at, n as usize)
                .iter()
                // (an idle processor can come out a little below nothing, which Windows calls an error: it still counts as one)
                .filter(|i| i.FmtValue.CStatus <= 1 || path == PATHS[0])
                .map(|i| (i.szName.to_string().unwrap_or_default(), if i.FmtValue.CStatus <= 1 { i.FmtValue.Anonymous.doubleValue } else { 0. }))
                .collect()
        }
    }

    fn one(&self, path: &str) -> f64 {
        self.read(path).first().map_or(0., |x| x.1)
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

pub struct Sampler {
    counters: Counters,
    base_mhz: u32,
    disks: HashMap<u32, Disk>,
    cards: Vec<Card>,
    nets: HashMap<u64, (u64, u64)>,
    when: Option<Instant>,
}

struct Card {
    fixed: Gpu,
    luid: LUID,
}

impl Sampler {
    pub fn new() -> Self {
        Sampler { counters: Counters::new(), base_mhz: base_mhz(), disks: HashMap::new(), cards: cards(), nets: HashMap::new(), when: None }
    }

    pub fn look(&mut self) -> (Machine, GpuUse) {
        self.counters.collect();
        let secs = self.when.map_or(0., |w| w.elapsed().as_secs_f64());
        self.when = Some(Instant::now());
        let (gpus, each) = self.graphics();
        let (mut cpu, mut memory) = (self.processor(), Memory::default());
        totals(&mut cpu, &mut memory);
        memory.modified = self.counters.one(PATHS[6]) as u64;
        memory.free = self.counters.one(PATHS[7]) as u64;
        (Machine { cpu, memory, disks: self.storage(), nets: self.network(secs), gpus }, each)
    }

    fn processor(&self) -> Cpu {
        let mut each: Vec<((u32, u32), f32)> = Vec::new();
        let mut percent = 0.;
        for (name, v) in self.counters.read(PATHS[0]) {
            let v = v.clamp(0., 100.) as f32;
            match name.split_once(',') {
                Some((g, n)) if let (Ok(g), Ok(n)) = (g.parse(), n.parse()) => each.push(((g, n), v)),
                None if name == "_Total" => percent = v,
                _ => {}
            }
        }
        each.sort_by_key(|x| x.0);
        Cpu { percent, each: each.into_iter().map(|x| x.1).collect(), mhz: self.base_mhz as f32 * self.counters.one(PATHS[1]) as f32 / 100., uptime: unsafe { GetTickCount64() } / 1000, ..Cpu::default() }
    }

    fn storage(&mut self) -> Vec<Disk> {
        let c = &self.counters;
        let [idle, read, write, secs] = [2, 3, 4, 5].map(|i| c.read(PATHS[i]).into_iter().collect::<HashMap<_, _>>());
        let mut out = BTreeMap::new();
        for (name, idle) in &idle {
            let (n, letters) = name.split_once(' ').unwrap_or((name, ""));
            let Ok(index) = n.parse::<u32>() else { continue };
            let fixed = self.disks.entry(index).or_insert_with(|| disk_facts(index));
            // (a letter given or taken while we run)
            if fixed.letters != letters || fixed.formatted == 0 {
                fixed.letters = letters.to_string();
                volumes(fixed);
            }
            let of = |m: &HashMap<String, f64>| m.get(name).copied().unwrap_or(0.);
            out.insert(index, Disk { active: (100. - idle).clamp(0., 100.) as f32, response_ms: (of(&secs) * 1000.) as f32, read: of(&read), write: of(&write), ..fixed.clone() });
        }
        out.into_values().collect()
    }

    fn network(&mut self, secs: f64) -> Vec<Net> {
        let addresses = addresses();
        let mut out = Vec::new();
        let mut now = HashMap::new();
        unsafe {
            let mut t = std::ptr::null_mut();
            if GetIfTable2(&mut t).is_err() {
                return out;
            }
            for r in std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize) {
                let filter = r.InterfaceAndOperStatusFlags._bitfield & 2 != 0;
                let Some((name, v4, v6)) = addresses.get(&r.InterfaceIndex).filter(|_| matches!(r.Type, 6 | 71) && r.OperStatus == IfOperStatusUp && !filter) else { continue };
                let key = r.InterfaceLuid.Value;
                let old = self.nets.get(&key).copied().unwrap_or((r.OutOctets, r.InOctets));
                now.insert(key, (r.OutOctets, r.InOctets));
                let rate = |a: u64, b: u64| if secs > 0. { a.saturating_sub(b) as f64 / secs } else { 0. };
                out.push(Net { key, name: name.clone(), adapter: text(&r.Description), wifi: r.Type == 71, v4: v4.clone(), v6: v6.clone(), link: r.ReceiveLinkSpeed, sent: rate(r.OutOctets, old.0), received: rate(r.InOctets, old.1) });
            }
            FreeMibTable(t.cast());
        }
        self.nets = now;
        out
    }

    fn graphics(&self) -> (Vec<Gpu>, GpuUse) {
        let c = &self.counters;
        // of each card's engine the sum of all processes, of each process its busiest engine
        let mut engines: HashMap<u64, BTreeMap<u32, (String, f64)>> = HashMap::new();
        let mut each: GpuUse = HashMap::new();
        for (name, v) in c.read(PATHS[8]) {
            let Some(e) = Engine::parse(&name) else { continue };
            engines.entry(e.luid).or_default().entry(e.index).or_insert((e.kind.to_string(), 0.)).1 += v;
            if v > 0. {
                let u = each.entry(e.pid).or_default();
                if v as f32 > u.0 {
                    let card = self.cards.iter().position(|c| c.fixed.key == e.luid).unwrap_or(0);
                    (u.0, u.1) = ((v as f32).min(100.), format!("GPU {card} - {}", engine_name(e.kind)));
                }
            }
        }
        for (name, v) in c.read(PATHS[9]) {
            if let Some(pid) = name.strip_prefix("pid_").and_then(|n| n.split('_').next()?.parse().ok()) {
                each.entry(pid).or_default().2 += v as u64;
            }
        }
        let memory = |path: &str| {
            let mut m: HashMap<u64, u64> = HashMap::new();
            c.read(path).iter().for_each(|(n, v)| *m.entry(luid_of(n).unwrap_or(0)).or_default() += *v as u64);
            m
        };
        let (dedicated, shared) = (memory(PATHS[10]), memory(PATHS[11]));
        let cards = self.cards.iter().map(|card| {
            let key = card.fixed.key;
            let mut names: HashMap<String, u32> = HashMap::new();
            let engines: Vec<(String, f32)> = engines
                .get(&key)
                .into_iter()
                .flat_map(|m| m.values())
                .map(|(kind, v)| {
                    let name = engine_name(kind);
                    let n = names.entry(name.clone()).and_modify(|n| *n += 1).or_insert(0);
                    (if *n == 0 { name } else { format!("{name} {n}") }, v.clamp(0., 100.) as f32)
                })
                .collect();
            let percent = engines.iter().map(|e| e.1).fold(0., f32::max);
            Gpu { percent, engines, dedicated: dedicated.get(&key).copied().unwrap_or(0), shared: shared.get(&key).copied().unwrap_or(0), celsius: celsius(card.luid), ..card.fixed.clone() }
        });
        (cards.collect(), each)
    }
}

/// `pid_1234_luid_0x00000000_0x0000D3F5_phys_0_eng_3_engtype_VideoDecode`
#[derive(Debug, PartialEq)]
struct Engine<'a> {
    pid: u32,
    luid: u64,
    index: u32,
    kind: &'a str,
}

impl<'a> Engine<'a> {
    fn parse(name: &'a str) -> Option<Self> {
        let pid = name.strip_prefix("pid_")?.split('_').next()?.parse().ok()?;
        let (_, rest) = name.split_once("_eng_")?;
        let (index, kind) = rest.split_once("_engtype_")?;
        Some(Engine { pid, luid: luid_of(name)?, index: index.parse().ok()?, kind })
    }
}

fn luid_of(name: &str) -> Option<u64> {
    let mut p = name.split_once("luid_")?.1.split('_');
    let mut hex = || u64::from_str_radix(p.next()?.strip_prefix("0x")?, 16).ok();
    Some(hex()? << 32 | hex()?)
}

fn engine_name(kind: &str) -> String {
    match kind {
        "VideoDecode" => "Video Decode".into(),
        "VideoEncode" => "Video Encode".into(),
        "VideoProcessing" => "Video Processing".into(),
        "" => "Engine".into(),
        k => k.replace('_', " "),
    }
}

fn totals(cpu: &mut Cpu, m: &mut Memory) {
    let mut i = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    if unsafe { GetPerformanceInfo(&mut i, i.cb) }.is_err() {
        return;
    }
    let page = |n: usize| (n * i.PageSize) as u64;
    (cpu.processes, cpu.threads, cpu.handles) = (i.ProcessCount, i.ThreadCount, i.HandleCount);
    m.total = page(i.PhysicalTotal);
    m.available = page(i.PhysicalAvailable);
    m.committed = page(i.CommitTotal);
    m.limit = page(i.CommitLimit);
    m.cached = page(i.SystemCache);
    m.paged = page(i.KernelPaged);
    m.nonpaged = page(i.KernelNonpaged);
}

const CPU_KEY: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";

fn base_mhz() -> u32 {
    LOCAL_MACHINE.open(CPU_KEY).and_then(|k| k.get_u32("~MHz")).unwrap_or(0)
}

pub fn cpu_facts() -> CpuFacts {
    let name = LOCAL_MACHINE.open(CPU_KEY).and_then(|k| k.get_string("ProcessorNameString")).unwrap_or_default().trim().to_string();
    let mut f = CpuFacts { name, base_mhz: base_mhz(), logical: std::thread::available_parallelism().map_or(1, |n| n.get()) as u32, ..CpuFacts::default() };
    // (with a hypervisor under it Windows itself does not see the switch any more)
    #[cfg(target_arch = "x86_64")]
    let under = std::arch::x86_64::__cpuid(1).ecx >> 31 == 1;
    #[cfg(not(target_arch = "x86_64"))]
    let under = false;
    f.virtualization = under || unsafe { windows::Win32::System::Threading::IsProcessorFeaturePresent(windows::Win32::System::Threading::PROCESSOR_FEATURE_ID(21)) }.as_bool();
    let mut n = 0;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut n);
        let mut room = vec![0u64; n as usize / 8 + 1];
        if GetLogicalProcessorInformationEx(RelationAll, Some(room.as_mut_ptr().cast()), &mut n).is_ok() {
            topology(std::slice::from_raw_parts(room.as_ptr().cast(), n as usize), &mut f);
        }
    }
    f
}

fn topology(b: &[u8], f: &mut CpuFacts) {
    let at = |o: usize| b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()));
    let mut o = 0;
    while o + 16 <= b.len() && at(o + 4) >= 8 {
        match at(o) {
            0 => f.cores += 1,
            3 => f.sockets += 1,
            2 => {
                if let 1..=3 = b[o + 8] {
                    f.cache[b[o + 8] as usize - 1] += at(o + 12) as u64;
                }
            }
            _ => {}
        }
        o += at(o + 4) as usize;
    }
}

/// The memory modules, from the board's own table.
pub fn memory_facts() -> MemoryFacts {
    unsafe {
        let n = GetSystemFirmwareTable(RSMB, 0, None);
        let mut b = vec![0u8; n as usize];
        GetSystemFirmwareTable(RSMB, 0, Some(&mut b));
        modules(b.get(8..).unwrap_or_default())
    }
}

fn modules(b: &[u8]) -> MemoryFacts {
    let mut m = MemoryFacts::default();
    let mut o = 0;
    while o + 4 <= b.len() {
        let (kind, len) = (b[o], b[o + 1] as usize);
        if len < 4 || kind == 127 {
            break;
        }
        let s = b.get(o..o + len).unwrap_or_default();
        let w = |i: usize| s.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]) as u32);
        // 9: soldered chips have no slot, but count as one like in Windows
        if kind == 17 {
            m.slots += 1;
            let size = match w(12) {
                0 | 0xFFFF => 0,
                0x7FFF => (s.get(28..32).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()) & 0x7FFF_FFFF) as u64) << 20,
                n if n & 0x8000 != 0 => ((n & 0x7FFF) as u64) << 10,
                n => (n as u64) << 20,
            };
            if size > 0 {
                m.used_slots += 1;
                m.installed += size;
                m.speed = m.speed.max(if w(32) > 0 { w(32) } else { w(21) });
                m.form = match s.get(14) { Some(9) => "DIMM", Some(13) => "SODIMM", Some(11) => "Row of chips", _ => "" }.into();
                m.kind = match s.get(18) { Some(24) => "DDR3", Some(26) => "DDR4", Some(30) => "LPDDR4", Some(34) => "DDR5", Some(35) => "LPDDR5", _ => "" }.into();
            }
        }
        // (the texts after a record end with two zeros)
        o += len;
        while o + 1 < b.len() && (b[o] != 0 || b[o + 1] != 0) {
            o += 1;
        }
        o += 2;
    }
    m
}

fn disk_facts(index: u32) -> Disk {
    let mut d = Disk { index, ..Disk::default() };
    unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(format!(r"\\.\PhysicalDrive{index}")), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { return d };
        // IOCTL_STORAGE_QUERY_PROPERTY: 0 the device, 7 whether seeking costs time
        let ask = |what: u32, out: &mut [u8]| {
            let q = [what, 0, 0];
            let mut n = 0;
            DeviceIoControl(h, 0x2D1400, Some(q.as_ptr().cast()), 12, Some(out.as_mut_ptr().cast()), out.len() as u32, Some(&mut n), None).is_ok()
        };
        let mut b = [0u8; 1024];
        let mut bus = 0;
        if ask(0, &mut b) {
            let at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
            bus = at(28);
            let name = |o: usize| b.get(o..).filter(|_| o > 0).map(|s| String::from_utf8_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(0)]).trim().to_string()).unwrap_or_default();
            d.model = name(at(16));
        }
        let mut seek = [0u8; 12];
        let known = ask(7, &mut seek);
        d.kind = match (bus, known, seek[8]) {
            (17, ..) => "SSD (NVMe)",
            (7, ..) => "USB",
            (_, true, 0) => "SSD",
            (_, true, _) => "HDD",
            _ => "",
        };
        // IOCTL_DISK_GET_DRIVE_GEOMETRY_EX: the size follows the 24 bytes of the geometry
        let (mut g, mut n) = ([0u8; 256], 0);
        if DeviceIoControl(h, 0x700A0, None, 0, Some(g.as_mut_ptr().cast()), 256, Some(&mut n), None).is_ok() {
            d.capacity = u64::from_le_bytes(g[24..32].try_into().unwrap());
        }
        let _ = CloseHandle(h);
    }
    d
}

fn volumes(d: &mut Disk) {
    let windows = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let pages: Vec<String> = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management").and_then(|k| k.get_multi_string("ExistingPageFiles")).unwrap_or_default();
    d.formatted = 0;
    (d.system, d.page_file) = (false, false);
    for l in d.letters.split(' ').filter(|l| l.ends_with(':')) {
        let mut total = 0;
        let _ = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(format!(r"{l}\")), None, Some(&mut total), None) };
        d.formatted += total;
        d.system |= l.eq_ignore_ascii_case(&windows);
        d.page_file |= pages.iter().any(|p| p.to_ascii_uppercase().contains(&l.to_ascii_uppercase()));
    }
}

/// Name, IPv4 and IPv6 address of each connection that has one.
fn addresses() -> HashMap<u32, (String, String, String)> {
    let mut out = HashMap::new();
    let mut size = 32_768u32;
    unsafe {
        let mut room;
        loop {
            room = vec![0u64; size as usize / 8 + 1];
            let r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(room.as_mut_ptr().cast()), &mut size);
            match r {
                0 => break,
                111 if size < 1 << 22 => {}
                _ => return out,
            }
        }
        let mut a = room.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while let Some(x) = a.as_ref() {
            let (mut v4, mut v6) = (String::new(), String::new());
            let mut u = x.FirstUnicastAddress;
            while let Some(i) = u.as_ref() {
                if let Some(s) = i.Address.lpSockaddr.as_ref() {
                    if s.sa_family == AF_INET && v4.is_empty() {
                        v4 = std::net::Ipv4Addr::from((*i.Address.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr.to_ne_bytes()).to_string();
                    } else if s.sa_family == AF_INET6 && v6.is_empty() {
                        v6 = std::net::Ipv6Addr::from((*i.Address.lpSockaddr.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte).to_string();
                    }
                }
                u = i.Next;
            }
            if !v4.is_empty() || !v6.is_empty() {
                let n = x.Anonymous1.Anonymous.IfIndex;
                out.insert(if n != 0 { n } else { x.Ipv6IfIndex }, (x.FriendlyName.to_string().unwrap_or_default(), v4, v6));
            }
            a = x.Next;
        }
    }
    out
}

fn cards() -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0.. {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            let key = (d.AdapterLuid.HighPart as u32 as u64) << 32 | d.AdapterLuid.LowPart as u64;
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || out.iter().any(|c| c.fixed.key == key) {
                continue;
            }
            // (a screen that a program made up shows itself under the name of the card that draws for it)
            let mut kind = 0u32;
            if ask_card(d.AdapterLuid, KMTQUERYADAPTERINFOTYPE(15), (&raw mut kind).cast(), 4) && kind >> 6 & 1 == 1 {
                continue;
            }
            let mut g = Gpu { key, name: text(&d.Description), dedicated_total: d.DedicatedVideoMemory as u64, shared_total: d.SharedSystemMemory as u64, ..Gpu::default() };
            driver(&mut g);
            // KMTQAITYPE_ADAPTERADDRESS: bus, device, function
            let mut at = [0u32; 3];
            if ask_card(d.AdapterLuid, KMTQUERYADAPTERINFOTYPE(6), at.as_mut_ptr().cast(), 12) && at[0] != u32::MAX {
                g.place = format!("PCI bus {}, device {}, function {}", at[0], at[1], at[2]);
            }
            out.push(Card { fixed: g, luid: d.AdapterLuid });
        }
    }
    // the order of Windows' own list: by the place on the board
    out.sort_by_key(|c| c.fixed.place.clone());
    out
}

fn ask_card(luid: LUID, what: KMTQUERYADAPTERINFOTYPE, to: *mut core::ffi::c_void, size: u32) -> bool {
    unsafe {
        let mut o = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, hAdapter: 0 };
        if D3DKMTOpenAdapterFromLuid(&mut o).is_err() {
            return false;
        }
        let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: o.hAdapter, Type: what, pPrivateDriverData: to, PrivateDriverDataSize: size };
        let ok = D3DKMTQueryAdapterInfo(&mut q).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: o.hAdapter });
        ok
    }
}

fn celsius(luid: LUID) -> Option<f32> {
    let mut d = D3DKMT_ADAPTER_PERFDATA::default();
    let ok = ask_card(luid, KMTQAITYPE_ADAPTERPERFDATA, (&raw mut d).cast(), size_of_val(&d) as u32);
    Some(d.Temperature as f32 / 10.).filter(|t| ok && *t > 0. && *t < 200.)
}

/// Version and date of the driver and what DirectX the card can do, as Windows noted them.
fn driver(g: &mut Gpu) {
    if let Ok(k) = LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}") {
        for n in k.keys().into_iter().flatten().filter(|n| n.len() == 4) {
            let Ok(d) = k.open(&n) else { continue };
            if d.get_string("DriverDesc").is_ok_and(|s| s == g.name) {
                g.driver = d.get_string("DriverVersion").unwrap_or_default();
                g.driver_date = d.get_string("DriverDate").unwrap_or_default();
            }
        }
    }
    if let Ok(k) = LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\DirectX") {
        for n in k.keys().into_iter().flatten() {
            let Ok(d) = k.open(&n) else { continue };
            if d.get_string("Description").is_ok_and(|s| s == g.name)
                && let Ok(l) = d.get_u32("MaxD3D12FeatureLevel")
            {
                g.directx = format!("12 (FL {}.{})", l >> 12, l >> 8 & 15);
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_by_name() {
        let e = Engine::parse("pid_1234_luid_0x00000001_0x0000D3F5_phys_0_eng_3_engtype_VideoDecode").unwrap();
        assert_eq!(e, Engine { pid: 1234, luid: 1 << 32 | 0xD3F5, index: 3, kind: "VideoDecode" });
        assert_eq!(luid_of("luid_0x00000000_0x00000010_phys_0"), Some(16));
        assert!(Engine::parse("pid_x").is_none());
    }

    #[test]
    fn memory_table() {
        let mut slot = vec![17u8, 34, 0, 0];
        slot.resize(34, 0);
        slot[12..14].copy_from_slice(&0x4000u16.to_le_bytes());
        slot[14] = 9;
        slot[18] = 34;
        slot[21..23].copy_from_slice(&6000u16.to_le_bytes());
        slot[32..34].copy_from_slice(&5600u16.to_le_bytes());
        slot.extend([0, 0]);
        let mut empty = vec![17u8, 34, 0, 0];
        empty.resize(36, 0);
        let m = modules(&[slot, empty].concat());
        assert_eq!((m.slots, m.used_slots, m.speed, m.installed, m.form.as_str(), m.kind.as_str()), (2, 1, 5600, 16 << 30, "DIMM", "DDR5"));
        assert_eq!(modules(&[17, 200, 0]).slots, 0);
    }

    #[test]
    fn this_machine_has_figures() {
        let mut s = Sampler::new();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let (m, _) = s.look();
        let f = cpu_facts();
        println!("{f:#?}\n{:#?}\n{m:#?}", memory_facts());
        assert!(f.cores > 0 && f.sockets > 0 && f.logical >= f.cores && f.cache[0] > 0);
        assert_eq!(m.cpu.each.len(), f.logical as usize);
        assert!(m.cpu.mhz > 100. && m.memory.total > m.memory.available && m.memory.available > 0);
        let places: Vec<_> = m.gpus.iter().map(|g| &g.place).filter(|p| !p.is_empty()).collect();
        println!("cards: {places:?}");
        assert!(places.iter().enumerate().all(|(i, p)| !places[..i].contains(p)), "a card is there twice: {places:?}");
        let d = m.disks.iter().find(|d| d.system).expect("the disk of Windows");
        assert!(d.capacity > 0 && d.formatted > 0 && d.formatted <= d.capacity && !d.model.is_empty());
    }
}

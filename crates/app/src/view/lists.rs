//! The pages that are lists: what stands in them, how they are sorted, how a line looks.

use std::cmp::Ordering;
use std::ops::Range;

use super::*;
use crate::sys::info;
use crate::sys::procs::Proc;
use crate::sys::startup::{Impact, Place};

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Num(f64),
    Text(String),
}

impl Key {
    fn cmp(&self, o: &Key) -> Ordering {
        match (self, o) {
            (Key::Num(a), Key::Num(b)) => a.total_cmp(b),
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
            (Key::Num(_), _) => Ordering::Less,
            _ => Ordering::Greater,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub text: String,
    /// 0 to 1: how strongly it is coloured.
    pub heat: Option<f32>,
    pub key: Key,
}

impl Cell {
    fn text(s: impl Into<String>) -> Cell {
        let text = s.into();
        Cell { key: Key::Text(text.to_lowercase()), text, heat: None }
    }

    fn num(v: f64, text: String) -> Cell {
        Cell { text, heat: None, key: Key::Num(v) }
    }

    fn hot(v: f64, full: f64, text: String) -> Cell {
        Cell { text, heat: Some((v / full).clamp(0., 1.) as f32), key: Key::Num(v) }
    }
}

/// What a line stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Heading,
    /// The processes of a program, the leading one first.
    Procs(Vec<(u32, u64)>),
    Window(isize, u32),
    Service(String),
    Startup(Place),
    User(u32),
    App(String),
}

#[derive(Clone, Debug)]
pub struct Line {
    pub id: String,
    pub name: String,
    pub deep: bool,
    pub fold: Option<bool>,
    /// The file whose picture it has.
    pub path: Option<String>,
    pub leaf: bool,
    pub cells: Vec<Cell>,
    pub target: Target,
}

pub struct Col {
    title: String,
    width: f32,
    right: bool,
    /// The figure for the whole machine over the title.
    top: Option<String>,
    /// Its number among all columns of the page, and which cell of a line it shows.
    which: usize,
    cell: usize,
}

/// A heading that is being pulled, to another place or by its edge.
#[derive(Clone, Copy)]
pub struct Pull {
    /// `None` is the name.
    which: Option<usize>,
    edge: bool,
    /// Where the pointer took hold and how wide the column was.
    x: f32,
    from: f32,
    /// The place it would go to now.
    to: Option<usize>,
}

/// What the window toolkit carries for a pull of ours.
struct Held;

/// The heading at the pointer.
struct Chip(String, Palette);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = &self.1;
        div().px_3().py_1().rounded(theme::RADIUS_SM).bg(p.accent).text_color(p.accent_text).text_xs().whitespace_nowrap().child(self.0.clone())
    }
}

/// The place among the shown columns that is nearest to `x`, counted from the first one's left edge.
fn place_at(x: f32, widths: impl Iterator<Item = f32>) -> usize {
    let mut left = 0.;
    widths.take_while(|w| { let past = x > left + w / 2.; left += w; past }).count()
}

fn col(title: &str, width: f32, right: bool) -> Col {
    Col { title: title.into(), width, right, top: None, which: 0, cell: 0 }
}

const NAME: f32 = 280.;
const ROW: f32 = 34.;

/// PID, status, user, CPU, memory, architecture, description.
pub const DETAILS_AT_FIRST: u32 = 1 | 1 << 1 | 1 << 2 | 1 << 3 | 1 << 5 | 1 << 12 | 1 << 20;

pub fn detail_columns() -> [(&'static str, f32, bool); 21] {
    [
        ("PID", 76., true),
        ("Status", 110., false),
        (tr("User name", "Benutzername"), 130., false),
        ("CPU", 66., true),
        (tr("CPU time", "CPU-Zeit"), 90., true),
        (tr("Memory (private)", "Arbeitsspeicher (privat)"), 150., true),
        (tr("Working set", "Arbeitssatz"), 110., true),
        (tr("Commit size", "Zugesicherte Größe"), 140., true),
        ("Threads", 76., true),
        ("Handles", 80., true),
        (tr("Session", "Sitzung"), 76., true),
        (tr("Base priority", "Basispriorität"), 120., false),
        (tr("Architecture", "Architektur"), 100., false),
        ("GPU", 66., true),
        (tr("GPU engine", "GPU-Modul"), 150., false),
        (tr("GPU memory", "GPU-Speicher"), 120., true),
        (tr("Disk", "Datenträger"), 100., true),
        (tr("Network", "Netzwerk"), 100., true),
        (tr("Path", "Pfad"), 380., false),
        (tr("Command line", "Befehlszeile"), 480., false),
        (tr("Description", "Beschreibung"), 280., false),
    ]
}

pub fn priority_name(n: i32) -> &'static str {
    match n {
        24.. => tr("Realtime", "Echtzeit"),
        13..24 => tr("High", "Hoch"),
        10..13 => tr("Above normal", "Höher als normal"),
        8..10 => "Normal",
        5..8 => tr("Below normal", "Niedriger als normal"),
        1..5 => tr("Low", "Niedrig"),
        _ => "–",
    }
}

fn status(p: &Proc) -> &'static str {
    if p.suspended {
        tr("Suspended", "Angehalten")
    } else if p.eco {
        tr("Efficiency mode", "Effizienzmodus")
    } else {
        ""
    }
}

/// The figures of a line of Processes or Users: of one process or of several together.
struct Sum {
    cpu: f64,
    memory: u64,
    disk: f64,
    net: f64,
    gpu: f64,
    engine: String,
}

fn sum<'a>(all: impl Iterator<Item = &'a Proc>) -> Sum {
    let mut s = Sum { cpu: 0., memory: 0, disk: 0., net: 0., gpu: 0., engine: String::new() };
    let mut most = 0.;
    for p in all {
        s.cpu += p.cpu as f64;
        s.memory += p.memory;
        s.disk += p.disk;
        s.net += p.net;
        s.gpu += p.gpu as f64;
        if p.gpu > most {
            (most, s.engine) = (p.gpu, p.gpu_engine.clone());
        }
    }
    s.cpu = s.cpu.min(100.);
    s.gpu = s.gpu.min(100.);
    s
}

/// What the figures are measured by: all of the memory, and what one byte a second is in percent.
#[derive(Clone, Copy)]
struct Whole {
    memory: u64,
    disk: f64,
    net: f64,
}

impl Whole {
    fn of(s: &Shot) -> Whole {
        // (the drives say how busy they are, not who keeps them busy: each has its part of the traffic)
        let (busy, all) = (s.machine.disks.iter().map(|d| d.active).fold(0., f32::max) as f64, s.procs.iter().map(|p| p.disk).sum::<f64>());
        let link = s.machine.nets.iter().map(|n| n.link).max().unwrap_or(0) as f64;
        Whole { memory: s.machine.memory.total, disk: if all > 0. { busy / all } else { 0. }, net: if link > 0. { 800. / link } else { 0. } }
    }
}

impl Sum {
    fn cell(&self, c: Is, all: Whole, percent: [bool; 3]) -> Cell {
        let share = |v: f64| words::percent(v.min(100.) as f32);
        match c {
            Is::Cpu => Cell::hot(self.cpu, 40., share(self.cpu)),
            Is::Memory => Cell::hot(self.memory as f64, all.memory as f64 / 8., if percent[0] { share(self.memory as f64 * 100. / all.memory.max(1) as f64) } else { words::megabytes(self.memory) }),
            Is::Disk => Cell::hot(self.disk, 100e6, if percent[1] { share(self.disk * all.disk) } else { words::disk_rate(self.disk) }),
            Is::Network => Cell::hot(self.net, 12e6, if percent[2] { share(self.net * all.net) } else { words::net_rate(self.net) }),
            Is::Gpu => Cell::hot(self.gpu, 60., share(self.gpu)),
            _ => Cell::text(self.engine.clone()),
        }
    }

    fn cells(&self, all: Whole) -> Vec<Cell> {
        FIGURES.map(|c| self.cell(c, all, [false; 3])).to_vec()
    }
}

const FIGURES: [Is; 5] = [Is::Cpu, Is::Memory, Is::Disk, Is::Network, Is::Gpu];

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::App => tr("Apps", "Apps"),
        Kind::Background => tr("Background processes", "Hintergrundprozesse"),
        Kind::Windows => tr("Windows processes", "Windows-Prozesse"),
    }
}

/// How a line fits what was typed: its name, publisher or number.
fn fits(query: &str, texts: &[&str], pid: Option<u32>) -> bool {
    query.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(query)) || pid.is_some_and(|p| p.to_string() == query)
}

fn sorted(mut l: Vec<Line>, (by, down): (usize, bool)) -> Vec<Line> {
    let key = |l: &Line| match by {
        0 => Key::Text(l.name.to_lowercase()),
        n => l.cells.get(n - 1).map_or(Key::Num(0.), |c| c.key.clone()),
    };
    l.sort_by_cached_key(|l| l.name.to_lowercase());
    l.sort_by(|a, b| {
        let o = key(a).cmp(&key(b));
        if down { o.reverse() } else { o }
    });
    l
}

impl Main {
    fn order(&self) -> (usize, bool) {
        if self.at == Page::Processes {
            return prefs::get().shown.order();
        }
        self.sort.get(&self.at).copied().unwrap_or((0, false))
    }

    pub fn make_lines(&self, cx: &App) -> Vec<Line> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let by = self.order();
        match self.at {
            Page::Processes => self.shot.as_ref().map(|s| self.program_lines(s, &query, by)).unwrap_or_default(),
            Page::Details => self.shot.as_ref().map(|s| sorted(detail_lines(s, &query), by)).unwrap_or_default(),
            Page::Services => self.shot.as_ref().map(|s| sorted(service_lines(s, &query), by)).unwrap_or_default(),
            Page::Users => self.shot.as_ref().map(|s| self.user_lines(s, &query, by)).unwrap_or_default(),
            Page::Startup => sorted(self.startup.iter().flatten().filter(|e| fits(&query, &[&e.name, &e.publisher], None)).map(startup_line).collect(), by),
            Page::History => {
                let all = self.history.iter().flatten().flatten().filter(|u| fits(&query, &[&u.name], None));
                sorted(all.map(|u| self.history_line(u)).collect(), by)
            }
            Page::Performance | Page::Settings => Vec::new(),
        }
    }

    /// The name of a process as people know it: a service host has the name of its services.
    pub fn name_of(s: &Shot, p: &Proc) -> String {
        if p.still.exe.eq_ignore_ascii_case("svchost.exe") {
            let mine: Vec<_> = s.services.iter().filter(|x| x.pid == p.pid).collect();
            let host = tr("Service Host", "Diensthost");
            return match mine.as_slice() {
                [] => host.into(),
                [one] => format!("{host}: {}", one.title),
                [first, ..] => format!("{host}: {} ({})", first.group, mine.len()),
            };
        }
        p.still.description.clone()
    }

    fn program_lines(&self, s: &Shot, query: &str, by: (usize, bool)) -> Vec<Line> {
        let whole = Whole::of(s);
        let prefs = prefs::get();
        let columns = prefs.shown.list();
        let mut parts: [Vec<(Line, Vec<Line>)>; 3] = Default::default();
        for g in groups::build(&s.procs) {
            if self.only.is_some_and(|k| k != g.kind) {
                continue;
            }
            let lead = &s.procs[g.members[0]];
            let name = Self::name_of(s, lead);
            if !g.members.iter().any(|m| fits(query, &[&name, &s.procs[*m].still.exe, &s.procs[*m].still.company], Some(s.procs[*m].pid))) {
                continue;
            }
            let line = |id: String, name: String, deep: bool, members: &[usize]| {
                let all = sum(members.iter().map(|m| &s.procs[*m]));
                let states: Vec<_> = members.iter().map(|m| status(&s.procs[*m])).collect();
                // (a program is what all its processes are)
                let state = if states.iter().all(|x| *x == states[0]) { states[0] } else { "" };
                let first = &s.procs[members[0]];
                // (several processes have no one number and no one command line)
                let one = members.len() == 1;
                let cells = columns.iter().map(|c| match c {
                    Is::Type => Cell::text(match g.kind {
                        Kind::App => "App",
                        Kind::Background => tr("Background process", "Hintergrundprozess"),
                        Kind::Windows => tr("Windows process", "Windows-Prozess"),
                    }),
                    Is::Status => Cell::text(state),
                    Is::Publisher => Cell::text(first.still.company.clone()),
                    Is::Pid if one => Cell::num(first.pid as f64, first.pid.to_string()),
                    Is::Pid => Cell::num(0., String::new()),
                    Is::Process => Cell::text(first.still.exe.clone()),
                    Is::Command => Cell::text(if one { first.still.command.clone() } else { String::new() }),
                    figure => all.cell(*figure, whole, prefs.shown.percent),
                });
                let cells = cells.collect();
                Line { id, name, deep, fold: None, path: Some(s.procs[members[0]].still.path.clone()), leaf: members.iter().any(|m| s.procs[*m].eco), cells, target: Target::Procs(members.iter().map(|m| (s.procs[*m].pid, s.procs[*m].start)).collect()) }
            };
            let id = format!("g{}/{}", lead.pid, lead.start);
            let n = g.members.len();
            let shown = if n > 1 { format!("{name} ({n})") } else { name };
            let mut top = line(id.clone(), shown, false, &g.members);
            let services: Vec<_> = if n == 1 { s.services.iter().filter(|x| x.pid == lead.pid).collect() } else { Vec::new() };
            let windows: Vec<_> = g.members.iter().flat_map(|m| s.procs[*m].windows.iter().map(|w| (w, s.procs[*m].pid))).collect();
            let more = n > 1 || !services.is_empty() || !windows.is_empty();
            let mut under = Vec::new();
            if more {
                let open = self.unfolded.contains(&id);
                top.fold = Some(open);
                if open {
                    if n > 1 {
                        let each = g.members.iter().map(|m| line(format!("p{}/{}", s.procs[*m].pid, s.procs[*m].start), Self::name_of(s, &s.procs[*m]), true, &[*m])).collect();
                        under.extend(sorted(each, by));
                    }
                    let bare = |id: String, name: String, target: Target| Line { id, name, deep: true, fold: None, path: None, leaf: false, cells: Vec::new(), target };
                    under.extend(windows.iter().map(|(w, pid)| bare(format!("w{}", w.0), w.1.clone(), Target::Window(w.0, *pid))));
                    under.extend(services.iter().map(|x| bare(format!("s{}", x.name), x.title.clone(), Target::Service(x.name.clone()))));
                }
            }
            parts[if prefs.grouped { g.kind as usize } else { 0 }].push((top, under));
        }
        let mut out = Vec::new();
        let titles = [Kind::App, Kind::Background, Kind::Windows].map(kind_name);
        for (title, part) in titles.into_iter().zip(parts) {
            if part.is_empty() {
                continue;
            }
            if prefs.grouped {
                out.push(Line { id: format!("h{title}"), name: format!("{title} ({})", part.len()), deep: false, fold: None, path: None, leaf: false, cells: Vec::new(), target: Target::Heading });
            }
            let (tops, mut unders): (Vec<_>, HashMap<_, _>) = part.into_iter().map(|(t, u)| (t.clone(), (t.id, u))).unzip();
            for t in sorted(tops, by) {
                let u = unders.remove(&t.id).unwrap_or_default();
                out.push(t);
                out.extend(u);
            }
        }
        out
    }

    fn user_lines(&self, s: &Shot, query: &str, by: (usize, bool)) -> Vec<Line> {
        let whole = Whole::of(s);
        let mut tops = Vec::new();
        let mut unders = HashMap::new();
        for u in &s.users {
            let mine: Vec<&Proc> = s.procs.iter().filter(|p| p.session == u.session && (p.still.user == u.name || p.still.user.is_empty())).collect();
            let found: Vec<&&Proc> = mine.iter().filter(|p| fits(query, &[&u.name, &p.still.description, &p.still.exe], Some(p.pid))).collect();
            if found.is_empty() {
                continue;
            }
            let id = format!("u{}", u.session);
            let open = self.unfolded.contains(&id);
            let mut cells = vec![Cell::text(if u.active { "" } else { tr("Disconnected", "Getrennt") })];
            cells.extend(sum(mine.iter().copied()).cells(whole));
            tops.push(Line { id: id.clone(), name: format!("{} ({})", u.name, mine.len()), deep: false, fold: Some(open), path: None, leaf: false, cells, target: Target::User(u.session) });
            if open {
                let each = found.iter().map(|p| {
                    let mut cells = vec![Cell::text(status(p))];
                    cells.extend(sum(std::iter::once(**p)).cells(whole));
                    Line { id: format!("p{}/{}", p.pid, p.start), name: Self::name_of(s, p), deep: true, fold: None, path: Some(p.still.path.clone()), leaf: p.eco, cells, target: Target::Procs(vec![(p.pid, p.start)]) }
                });
                unders.insert(id, sorted(each.collect(), by));
            }
        }
        sorted(tops, by).into_iter().flat_map(|t| {
            let u = unders.remove(&t.id).unwrap_or_default();
            std::iter::once(t).chain(u)
        }).collect()
    }

    fn history_line(&self, u: &Used) -> Line {
        let running = self.shot.iter().flat_map(|s| &s.procs).filter(|p| !u.path.is_empty() && p.still.path.eq_ignore_ascii_case(&u.path)).map(|p| p.cpu_time).sum::<u64>();
        let all = u.sent + u.received;
        Line {
            id: format!("a{}{}{}", u.name, u.path, u.logo),
            name: u.name.clone(),
            deep: false,
            fold: None,
            path: Some(if u.logo.is_empty() { u.path.clone() } else { u.logo.clone() }),
            leaf: false,
            cells: vec![
                Cell::num(running as f64, if running > 0 { words::cpu_time(running) } else { "–".into() }),
                Cell::hot(all as f64, 20e9, words::size(all)),
                Cell::num(u.received as f64, words::size(u.received)),
                Cell::num(u.sent as f64, words::size(u.sent)),
            ],
            target: Target::App(u.path.clone()),
        }
    }

    fn cols(&self) -> Vec<Col> {
        let m = self.shot.as_ref().map(|s| &s.machine);
        let load = || {
            let top = |v: f32| Some(format!("{}%", v.round()));
            let disk = m.map_or(0., |m| m.disks.iter().map(|d| d.active).fold(0., f32::max));
            let net = m.map_or(0., |m| m.nets.iter().map(|n| if n.link > 0 { ((n.sent + n.received) * 800. / n.link as f64) as f32 } else { 0. }).fold(0., f32::max));
            let gpu = m.map_or(0., |m| m.gpus.iter().map(|g| g.percent).fold(0., f32::max));
            [
                ("CPU", 78., top(m.map_or(0., |m| m.cpu.percent))),
                (tr("Memory", "Speicher"), 104., top(m.map_or(0., |m| m.memory.percent()))),
                (tr("Disk", "Datenträger"), 104., top(disk)),
                (tr("Network", "Netzwerk"), 100., top(net)),
                ("GPU", 78., top(gpu)),
            ]
            .map(|(t, w, top)| Col { top, ..col(t, w, true) })
        };
        let prefs = prefs::get();
        let mut cols: Vec<Col> = match self.at {
            Page::Processes => {
                let shown = prefs.shown;
                let mut load = load().map(|c| c.top);
                let top = |c: Is| FIGURES.iter().position(|f| *f == c);
                shown.list().into_iter().map(|c| Col { which: c as usize, top: top(c).and_then(|n| load[n].take()), ..col(c.title(), shown.width(c), c.figure()) }).collect()
            }
            Page::Users => std::iter::once(col("Status", 126., false)).chain(load()).collect(),
            Page::Details => {
                let on = prefs.columns;
                detail_columns().iter().enumerate().filter(|c| on >> c.0 & 1 == 1).map(|(n, c)| Col { which: n, ..col(c.0, c.1, c.2) }).collect()
            }
            Page::Services => vec![col("PID", 76., true), col(tr("Description", "Beschreibung"), 340., false), col("Status", 110., false), col(tr("Group", "Gruppe"), 290., false)],
            Page::Startup => vec![col(tr("Publisher", "Herausgeber"), 230., false), col("Status", 110., false), col(tr("Start-up impact", "Startauswirkungen"), 170., false)],
            Page::History => vec![col(tr("CPU time (running)", "CPU-Zeit (laufend)"), 150., true), col(tr("Network", "Netzwerk"), 110., true), col(tr("Received", "Empfangen"), 110., true), col(tr("Sent", "Gesendet"), 110., true)],
            Page::Performance | Page::Settings => Vec::new(),
        };
        for (n, c) in cols.iter_mut().enumerate() {
            c.cell = n;
            if !matches!(self.at, Page::Processes | Page::Details) {
                c.which = n;
            }
        }
        if self.at != Page::Processes && let Some(lay) = prefs.lays.get(self.at as usize) {
            cols.iter_mut().for_each(|c| c.width = lay.width(c.which, c.width));
            cols.sort_by_key(|c| lay.place(c.which));
        }
        cols
    }

    /// The pointer goes on with a heading.
    fn pull_to(&mut self, x: f32, left: f32, cx: &mut Context<Self>) {
        let (page, wide) = (self.at as usize, self.name_wide.get());
        let cols = self.cols();
        let Some(pull) = &mut self.pull else { return };
        if pull.edge {
            let (which, w) = (pull.which, pull.from + x - pull.x);
            prefs::update(false, |p| {
                // (while the name takes what is left over, an edge would not follow the pointer)
                if p.lays[page].name().is_none() {
                    columns::pull(p, page, None, wide);
                }
                columns::pull(p, page, which, w);
            });
        } else {
            let to = place_at(x - left - wide, cols.iter().map(|c| c.width));
            let now = cols.iter().position(|c| Some(c.which) == pull.which);
            pull.to = now.filter(|n| to != *n && to != n + 1).map(|_| to);
        }
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(pull) = self.pull.take() else { return };
        let shown: Vec<usize> = self.cols().iter().map(|c| c.which).collect();
        prefs::update(true, |p| {
            if let (Some(n), Some(to)) = (pull.which, pull.to) {
                columns::shift(p, self.at as usize, &shown, n, to);
            }
        });
        self.renew(cx);
    }

    /// As wide as what stands in it; the name takes what is left over again.
    fn fit(&mut self, which: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.pull = None;
        let page = self.at as usize;
        let cols = self.cols();
        let Some(c) = cols.iter().find(|c| Some(c.which) == which) else {
            prefs::update(true, |p| columns::free_name(p, page));
            return self.renew(cx);
        };
        let font = gpui_kit::component::Theme::global(cx).font_family.clone();
        let rem = f32::from(window.rem_size());
        let wide = |t: &str, size: f32| {
            let t = t.replace(['\n', '\r'], " ");
            let run = TextRun { len: t.len(), font: gpui_kit::font(font.clone()), color: black(), background_color: None, underline: None, strikethrough: None };
            f32::from(window.text_system().shape_line(t.into(), px(size), &[run], None).width)
        };
        // (the arrow stands beside the title)
        let head = wide(&c.title, rem * 0.75) + 16.;
        let top = c.top.as_ref().map_or(0., |t| wide(t, 17.));
        let most = self.lines.iter().filter_map(|l| l.cells.get(c.cell)).map(|x| wide(&x.text, rem * 0.875)).fold(head.max(top), f32::max);
        let which = c.which;
        prefs::update(true, |p| columns::pull(p, page, Some(which), most + 28.));
        self.renew(cx);
    }

    pub fn table(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let cols: Rc<Vec<Col>> = Rc::new(self.cols());
        let name = prefs::get().lays.get(self.at as usize).and_then(|l| l.name());
        let wide = name.unwrap_or(NAME) + cols.iter().map(|c| c.width).sum::<f32>();
        let (by, down) = self.order();
        let pulled = self.pull;
        let this = cx.entity();
        // the strip at the edge of a column that makes it wider or narrower
        let edge = |id: &'static str, n: usize, which: Option<usize>, width: f32| {
            let lit = pulled.is_some_and(|x| x.edge && x.which == which);
            div()
                .id((id, n))
                .absolute()
                .top_0()
                .bottom_0()
                .cursor_col_resize()
                .when(lit, |d| d.bg(p.accent))
                .hover(|s| s.bg(p.accent.opacity(0.6)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |m, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        return m.fit(which, w, cx);
                    }
                    let from = if which.is_none() { m.name_wide.get() } else { width };
                    m.pull = Some(Pull { which, edge: true, x: e.position.x.into(), from, to: None });
                }))
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_drag(Held, |_, _, _, cx| cx.new(|_| Empty))
        };
        // (`n` is the cell it sorts by, `at` its place from the left)
        let head = |at: usize, n: usize, c: &str, top: Option<&String>, right: bool, which: Option<usize>, width: f32| {
            let mark = (by == n).then(|| icon(if down { "chevron-down" } else { "chevron-up" }).size(px(12.)).text_color(p.text_secondary));
            v_flex()
                .id(("head", n))
                .relative()
                .h_full()
                .overflow_hidden()
                .px_3()
                .py_1()
                .justify_end()
                .when(right, |d| d.items_end())
                .when(n > 0, |d| d.border_l_1().border_color(p.divider))
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .children(top.map(|t| div().text_size(px(17.)).font_weight(FontWeight::MEDIUM).child(t.clone())))
                .child(h_flex().max_w_full().gap_1().items_center().text_xs().text_color(p.text_secondary).whitespace_nowrap().child(div().min_w_0().overflow_hidden().text_ellipsis().child(c.to_string())).children(mark.map(|m| m.flex_shrink_0())))
                .on_click(cx.listener(move |m, _, _, cx| {
                    // (figures begin with the largest, words with A)
                    let now = m.order();
                    let first = n > 0 && right;
                    let new = if now.0 == n { (n, !now.1) } else { (n, first) };
                    if m.at == Page::Processes {
                        prefs::update(true, |p| p.shown.sort_by(new.0, new.1));
                    } else {
                        m.sort.insert(m.at, new);
                    }
                    m.renew(cx);
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|m, e: &MouseDownEvent, w, cx| m.column_menu(Bounds::new(e.position, size(px(0.), px(0.))), w, cx)))
                // (the name stays in front)
                .when(which.is_some(), |d| {
                    let (title, pal) = (c.to_string(), *p);
                    d.on_mouse_down(MouseButton::Left, cx.listener(move |m, e: &MouseDownEvent, _, _| m.pull = Some(Pull { which, edge: false, x: e.position.x.into(), from: width, to: None })))
                        .on_drag(Held, move |_, _, _, cx| cx.new(|_| Chip(title.clone(), pal)))
                })
                // the edge before belongs to its neighbour
                .when(at > 0, |d| {
                    let (which, width) = if at == 1 { (None, 0.) } else { (Some(cols[at - 2].which), cols[at - 2].width) };
                    d.child(edge("edge-before", at, which, width).left_0().w(px(3.)))
                })
                .child(edge("edge", at, which, width).right_0().w(px(6.)))
        };
        let mark = pulled.and_then(|x| x.to).map(|to| {
            let left = self.name_wide.get() + cols.iter().take(to).map(|c| c.width).sum::<f32>();
            div().absolute().top_0().bottom_0().left(px(left - 1.)).w(px(3.)).rounded_full().bg(p.accent)
        });
        let measure = self.name_wide.clone();
        let tall = cols.iter().any(|c| c.top.is_some());
        let header = h_flex()
            .id("header")
            .relative()
            .w_full()
            .h(px(if tall { 52. } else { 32. }))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.divider)
            .child(
                head(0, 0, tr("Name", "Name"), None, false, None, 0.)
                    .map(|d| if let Some(w) = name { d.w(px(w)).flex_shrink_0() } else { d.flex_1().min_w(px(NAME)) })
                    .child(canvas(move |b, _, _| measure.set(b.size.width.into()), |_, _, _, _| {}).absolute().top_0().left_0().size_full()),
            )
            .children(cols.iter().enumerate().map(|(i, c)| head(i + 1, c.cell + 1, &c.title, c.top.as_ref(), c.right, Some(c.which), c.width).w(px(c.width)).flex_shrink_0()))
            .children(mark)
            .on_drag_move(move |e: &DragMoveEvent<Held>, _, cx| {
                let (x, left) = (e.event.position.x.into(), e.bounds.left().into());
                this.update(cx, |m, cx| m.pull_to(x, left, cx));
            })
            .on_mouse_up(MouseButton::Left, cx.listener(|m, _, _, cx| m.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|m, _, _, cx| m.let_go(cx)));
        let (lines, this, pal, cs) = (self.lines.clone(), cx.entity(), *p, cols.clone());
        let list = uniform_list("lines", lines.len(), move |r: Range<usize>, _, cx| {
            let chosen = this.read(cx).chosen.clone();
            r.filter_map(|i| lines.get(i).map(|l| draw(&pal, i, l, &cs, name, chosen.as_ref() == Some(&l.id), &this))).collect()
        })
        .track_scroll(&self.list)
        .size_full();
        let empty = self.lines.is_empty().then(|| {
            let (glyph, t) = match (self.at, &self.history) {
                (Page::History, Some(Err(e))) => ("triangle-alert", e.clone()),
                (Page::History, None) => ("loader-circle", tr("Reading from Windows…", "Wird aus Windows gelesen…").into()),
                (Page::Startup, _) if self.startup.is_none() => ("loader-circle", tr("Reading from Windows…", "Wird aus Windows gelesen…").into()),
                _ if self.shot.is_none() => ("loader-circle", tr("Looking at the processes…", "Prozesse werden gelesen…").into()),
                _ => ("search-x", tr("Nothing found.", "Nichts gefunden.").into()),
            };
            div().absolute().top(px(70.)).left_4().right_4().child(kit::note(p, glyph, &t, p.text_secondary))
        });
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|m, e: &KeyDownEvent, w, cx| m.list_key(e, w, cx)))
            .child(
                // (without the restriction the wheel would move the columns sideways too)
                div().id("wide").size_full().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&self.side).child(v_flex().h_full().w_full().min_w(px(wide)).child(header).child(div().flex_1().min_h_0().w_full().child(list))),
            )
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.list).id("bar"))
            .child(gpui_kit::component::scroll::Scrollbar::horizontal(&self.side).id("side-bar"))
            .children(empty)
            .into_any_element()
    }

    pub fn line(&self) -> Option<&Line> {
        let id = self.chosen.as_ref()?;
        self.lines.iter().find(|l| l.id == *id)
    }
}

fn detail_lines(s: &Shot, query: &str) -> Vec<Line> {
    let on = prefs::get().columns;
    let all = s.procs.iter().filter(|p| fits(query, &[&p.still.exe, &p.still.description, &p.still.company], Some(p.pid)));
    all.map(|p| {
        let cell = |n: usize| match n {
            0 => Cell::num(p.pid as f64, p.pid.to_string()),
            1 => Cell::text(if p.suspended { tr("Suspended", "Angehalten") } else { tr("Running", "Wird ausgeführt") }),
            2 => Cell::text(p.still.user.clone()),
            3 => Cell::num(p.cpu as f64, format!("{:02}", p.cpu.round())),
            4 => Cell::num(p.cpu_time as f64, words::cpu_time(p.cpu_time)),
            5 => Cell::num(p.memory as f64, words::kilobytes(p.memory)),
            6 => Cell::num(p.working_set as f64, words::kilobytes(p.working_set)),
            7 => Cell::num(p.commit as f64, words::kilobytes(p.commit)),
            8 => Cell::num(p.threads as f64, p.threads.to_string()),
            9 => Cell::num(p.handles as f64, words::number(p.handles as f64, 0)),
            10 => Cell::num(p.session as f64, p.session.to_string()),
            11 => Cell { key: Key::Num(p.priority as f64), ..Cell::text(priority_name(p.priority)) },
            12 => Cell::text(if p.still.x86 { "x86" } else { "x64" }),
            13 => Cell::num(p.gpu as f64, format!("{:02}", p.gpu.round())),
            14 => Cell::text(p.gpu_engine.clone()),
            15 => Cell::num(p.gpu_memory as f64, words::kilobytes(p.gpu_memory)),
            16 => Cell::num(p.disk, words::disk_rate(p.disk)),
            17 => Cell::num(p.net, words::net_rate(p.net)),
            18 => Cell::text(p.still.path.clone()),
            19 => Cell::text(p.still.command.clone()),
            _ => Cell::text(p.still.description.clone()),
        };
        Line { id: format!("p{}/{}", p.pid, p.start), name: p.still.exe.clone(), deep: false, fold: None, path: Some(p.still.path.clone()), leaf: false, cells: (0..21).filter(|n| on >> n & 1 == 1).map(cell).collect(), target: Target::Procs(vec![(p.pid, p.start)]) }
    })
    .collect()
}

fn service_lines(s: &Shot, query: &str) -> Vec<Line> {
    let all = s.services.iter().filter(|x| fits(query, &[&x.name, &x.title, &x.group], (x.pid > 0).then_some(x.pid)));
    all.map(|x| {
        let state = match x.state {
            1 => tr("Stopped", "Beendet"),
            2 => tr("Starting", "Wird gestartet"),
            3 => tr("Stopping", "Wird beendet"),
            4 => tr("Running", "Läuft"),
            _ => tr("Paused", "Angehalten"),
        };
        let pid = if x.pid > 0 { x.pid.to_string() } else { String::new() };
        Line { id: format!("s{}", x.name), name: x.name.clone(), deep: false, fold: None, path: None, leaf: false, cells: vec![Cell::num(x.pid as f64, pid), Cell::text(x.title.clone()), Cell::text(state), Cell::text(x.group.clone())], target: Target::Service(x.name.clone()) }
    })
    .collect()
}

fn startup_line(e: &Entry) -> Line {
    let (impact, n) = match e.impact {
        None => (tr("Not measured", "Nicht gemessen"), 0.),
        Some(Impact::None) => (tr("None", "Keine"), 1.),
        Some(Impact::Low) => (tr("Low", "Niedrig"), 2.),
        Some(Impact::Medium) => (tr("Medium", "Mittel"), 3.),
        Some(Impact::High) => (tr("High", "Hoch"), 4.),
    };
    Line {
        id: format!("e{:?}", e.place),
        name: e.name.clone(),
        deep: false,
        fold: None,
        path: Some(if e.logo.is_empty() { e.path.clone() } else { e.logo.clone() }),
        leaf: false,
        cells: vec![Cell::text(e.publisher.clone()), Cell::text(if e.on { tr("Enabled", "Aktiviert") } else { tr("Disabled", "Deaktiviert") }), Cell { key: Key::Num(n), ..Cell::text(impact) }],
        target: Target::Startup(e.place.clone()),
    }
}

fn draw(p: &Palette, i: usize, l: &Line, cols: &[Col], name: Option<f32>, chosen: bool, this: &Entity<Main>) -> AnyElement {
    if l.target == Target::Heading {
        return h_flex().h(px(ROW)).w_full().px_4().items_end().pb_1().text_sm().font_weight(FontWeight::SEMIBOLD).child(l.name.clone()).into_any_element();
    }
    let arrow = match l.fold {
        Some(open) => {
            let (this, id) = (this.clone(), l.id.clone());
            h_flex()
                .id(("fold", i))
                .size(px(22.)).flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .hover(|s| s.bg(p.pressed))
                .child(icon(if open { "chevron-down" } else { "chevron-right" }).size(px(14.)).text_color(p.text_secondary))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    this.update(cx, |m, cx| m.flip(&id, cx));
                })
                .into_any_element()
        }
        None => div().size(px(22.)).flex_shrink_0().into_any_element(),
    };
    let glyph = match (&l.target, &l.path) {
        (Target::Service(_), _) => Some("puzzle"),
        (Target::Window(..), _) => Some("app-window"),
        (Target::User(_), _) => Some("user"),
        _ => None,
    };
    let logo = l.path.as_deref().filter(|p| p.to_ascii_lowercase().ends_with(".png"));
    let picture = match (l.path.as_deref().and_then(info::icon), glyph) {
        _ if logo.is_some() => img(std::path::PathBuf::from(logo.unwrap_or_default())).size(px(18.)).into_any_element(),
        (Some(i), _) => img(i).size(px(18.)).into_any_element(),
        (None, g) => icon(g.unwrap_or("app-window")).size(px(16.)).text_color(p.text_tertiary).into_any_element(),
    };
    let picture = h_flex().size(px(18.)).flex_shrink_0().items_center().justify_center().child(picture);
    let (left, right, id, id2) = (this.clone(), this.clone(), l.id.clone(), l.id.clone());
    h_flex()
        .id(("line", i))
        .h(px(ROW))
        .w_full()
        .text_sm()
        .bg(if chosen { p.accent.opacity(0.20) } else { transparent_black() })
        .when(!chosen, |d| d.hover(|s| s.bg(p.hover)))
        .child(
            h_flex()
                .map(|d| if let Some(w) = name { d.w(px(w)).flex_shrink_0() } else { d.flex_1().min_w(px(NAME)) })
                .overflow_hidden()
                .h_full()
                .pl(px(if l.deep { 34. } else { 8. }))
                .pr_2()
                .gap_2()
                .items_center()
                .child(arrow)
                .child(picture)
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(l.name.clone()))
                .when(l.leaf, |d| d.child(icon("leaf").size(px(13.)).flex_shrink_0().text_color(rgb(0x4CAF50)))),
        )
        .children(cols.iter().map(|c| {
            let cell = l.cells.get(c.cell);
            let heat = cell.and_then(|c| c.heat);
            h_flex()
                .w(px(c.width))
                .h_full()
                .flex_shrink_0()
                .px_3()
                .items_center()
                .when(c.right, |d| d.justify_end())
                .when_some(heat, |d, h| d.bg(p.accent.opacity(0.05 + 0.40 * h.sqrt())))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().when(heat.is_none(), |d| d.text_color(p.text_secondary)).child(cell.map(|c| c.text.clone()).unwrap_or_default()))
        }))
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            left.update(cx, |m, cx| {
                m.choose(&id, w, cx);
                if e.click_count == 2 {
                    m.open_line(cx);
                }
            })
        })
        .on_mouse_down(MouseButton::Right, move |e, w, cx| {
            right.update(cx, |m, cx| {
                m.choose(&id2, w, cx);
                m.line_menu(e.position, w, cx);
            })
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // (not `*`: the window toolkit has a `test` of its own)
    use super::{Cell, DETAILS_AT_FIRST, Is, Kind, Line, Target, Whole, fits, place_at, sorted, sum};

    fn line(name: &str, v: f64) -> Line {
        Line { id: name.into(), name: name.into(), deep: false, fold: None, path: None, leaf: false, cells: vec![Cell::num(v, String::new())], target: Target::Heading }
    }

    fn names(l: Vec<Line>) -> String {
        l.into_iter().map(|l| l.name).collect()
    }

    #[test]
    fn sorts_by_figures_then_names() {
        let l = || vec![line("b", 1.), line("C", 9.), line("a", 1.)];
        assert_eq!(names(sorted(l(), (0, false))), "abC");
        assert_eq!(names(sorted(l(), (1, true))), "Cab");
        assert_eq!(names(sorted(l(), (1, false))), "abC");
    }

    #[test]
    fn a_heading_lands_between_the_nearest_two() {
        let at = |x| place_at(x, [100., 50., 200.].into_iter());
        assert_eq!([-9., 49., 51., 124., 126., 249., 251., 999.].map(at), [0, 0, 1, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn finds_by_name_or_number() {
        assert!(fits("fire", &["Firefox"], Some(12)) && fits("12", &["x"], Some(12)) && fits("", &[], None));
        assert!(!fits("1", &["x"], Some(12)));
    }

    #[test]
    fn first_columns() {
        assert_eq!((0..21).filter(|n| DETAILS_AT_FIRST >> n & 1 == 1).count(), 7);
    }

    #[test]
    fn a_program_is_the_sum_of_its_processes() {
        use crate::groups::tests::proc;
        let mut a = proc(1, 0, 1, "a", Kind::App);
        let mut b = proc(2, 1, 1, "a", Kind::App);
        (a.cpu, b.cpu, a.memory, b.memory, b.gpu, b.gpu_engine) = (70., 60., 5, 6, 3., "GPU 0 - 3D".into());
        let s = sum([&a, &b].into_iter());
        assert_eq!((s.cpu, s.memory, s.engine.as_str()), (100., 11, "GPU 0 - 3D"));
        let whole = Whole { memory: 110, disk: 0., net: 0. };
        let text = |percent| s.cell(Is::Memory, whole, [percent, false, false]).text;
        assert!(text(true).starts_with("10") && text(true).ends_with('%') && !text(false).ends_with('%'));
    }
}

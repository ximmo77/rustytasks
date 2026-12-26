//! What can be done to a line: menus, buttons, keys and the questions asked first.

use super::lists::{Target, detail_columns, kind_name};
use super::*;
use crate::sys::procs::Proc;
use crate::sys::services::Do as Turn;
use crate::sys::startup::Place;

#[derive(Clone, Debug)]
pub enum Do {
    Fold(String),
    Front(isize),
    End(Vec<(u32, u64)>),
    EndTree(u32),
    Eco(u32, bool),
    Priorities(u32),
    /// Memory, disk and network as values or in percent.
    Values,
    Affinity(u32),
    ShowFile(String),
    Online(String),
    Properties(String),
    Details((u32, u64)),
    Services(u32),
    Copy(String),
    Service(String, Turn),
    ServicesTool,
    Enable(Place, bool),
    Disconnect(u32),
    SignOut(u32),
}

#[derive(Default)]
struct Menu {
    all: Vec<(popup::Row, Do)>,
    line: bool,
}

impl Menu {
    fn add(&mut self, en: &'static str, de: &'static str, d: Do) -> &mut popup::Row {
        let line = std::mem::take(&mut self.line) && !self.all.is_empty();
        self.all.push((popup::Row { line, ..tr(en, de).to_string().into() }, d));
        let n = self.all.len() - 1;
        &mut self.all[n].0
    }

    /// The next one gets a dividing line over it.
    fn line(&mut self) {
        self.line = true;
    }

    fn file(&mut self, path: &str, words: &str) {
        let there = path.contains(":\\");
        self.add("Open file location", "Dateipfad öffnen", Do::ShowFile(path.into())).on = there;
        self.add("Search online", "Online suchen", Do::Online(words.into()));
        self.add("Properties", "Eigenschaften", Do::Properties(path.into())).on = there;
    }
}

/// The list a choice of a menu leads to. Windows brings our window to the front a moment after the
/// menu has closed, and a list that is already open then would lose the front and close at once.
fn second_menu<R: Into<popup::Row> + 'static>(at: Point<Pixels>, rows: Vec<R>, now: Option<usize>, window: &mut Window, cx: &mut Context<Main>, pick: impl Fn(usize, &mut App) + 'static) {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
        let _ = cx.update(|window, cx| popup::menu(point(at.x + px(12.), at.y + px(12.)), rows, now, window, cx, move |n, _, cx| pick(n, cx)));
    })
    .detach();
}

/// Memory, disk and network in percent or not, to choose from.
fn percent_rows() -> impl Iterator<Item = popup::Row> {
    [Is::Memory, Is::Disk, Is::Network].into_iter().zip(prefs::get().shown.percent).map(|(c, tick)| popup::Row { tick, ..format!("{} {}", c.title(), tr("in percent", "in Prozent")).into() })
}

pub enum Dialog {
    Run,
    /// Waits for a new key combination; it hears the keys only while it is open.
    Keys { new: Keys, _listen: Listen },
    /// Something that asks first: the words, then what to do.
    Sure { title: String, text: String, button: &'static str, what: Do },
    Affinity { pid: u32, mask: usize, all: usize },
}

impl Main {
    fn proc(&self, pid: u32) -> Option<&Proc> {
        self.shot.as_ref()?.procs.iter().find(|p| p.pid == pid)
    }

    pub fn choose(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = Some(id.into());
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn flip(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.unfolded.remove(id) {
            self.unfolded.insert(id.into());
        }
        self.renew(cx);
    }

    /// A double click.
    pub fn open_line(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.line() else { return };
        match (&l.target, l.fold) {
            (Target::Window(h, _), _) => {
                let h = *h;
                front(h);
            }
            (_, Some(_)) => {
                let id = l.id.clone();
                self.flip(&id, cx);
            }
            _ => {}
        }
    }

    /// The menu of a line, in the order and with the dividing lines of Windows' Task Manager.
    fn deeds(&self) -> Menu {
        let mut m = Menu::default();
        let Some(l) = self.line() else { return m };
        if let Some(open) = l.fold {
            if open { m.add("Collapse", "Reduzieren", Do::Fold(l.id.clone())) } else { m.add("Expand", "Erweitern", Do::Fold(l.id.clone())) };
        }
        match &l.target {
            Target::Heading => {}
            Target::Procs(list) => {
                let Some(p) = list.first().and_then(|x| self.proc(x.0)) else { return m };
                let details = self.at == Page::Details;
                if let Some(w) = p.windows.first() {
                    m.add("Switch to", "Wechseln zu", Do::Front(w.0));
                }
                m.add("End task", "Task beenden", Do::End(list.clone()));
                if details {
                    m.add("End process tree", "Prozessstruktur beenden", Do::EndTree(p.pid));
                }
                if self.at == Page::Processes {
                    m.add("Resource values", "Ressourcenwerte", Do::Values).more = true;
                }
                m.line();
                let eco = m.add("Efficiency mode", "Effizienzmodus", Do::Eco(p.pid, !p.eco));
                (eco.on, eco.tick) = (list.len() == 1, list.len() == 1 && p.eco);
                if details {
                    m.add("Set priority", "Priorität festlegen", Do::Priorities(p.pid)).more = true;
                    m.add("Set affinity", "Zugehörigkeit festlegen", Do::Affinity(p.pid));
                }
                m.line();
                if !details {
                    m.add("Go to details", "Zu Details wechseln", Do::Details((p.pid, p.start)));
                }
                m.file(&p.still.path, &p.still.exe);
                if details {
                    m.add("Go to service(s)", "Zu Diensten wechseln", Do::Services(p.pid));
                }
                m.line();
                m.add("Copy", "Kopieren", Do::Copy(std::iter::once(l.name.clone()).chain(l.cells.iter().map(|c| c.text.clone())).collect::<Vec<_>>().join("\t")));
            }
            Target::Window(h, pid) => {
                m.add("Switch to", "Wechseln zu", Do::Front(*h));
                if let Some(p) = self.proc(*pid) {
                    m.add("End task", "Task beenden", Do::End(vec![(p.pid, p.start)]));
                }
            }
            Target::Service(name) => {
                let Some(s) = self.shot.as_ref().and_then(|s| s.services.iter().find(|x| x.name == *name)) else { return m };
                let stops = s.state == 4 && s.can_stop;
                m.add("Start", "Starten", Do::Service(name.clone(), Turn::Start)).on = s.state == 1;
                m.add("Stop", "Beenden", Do::Service(name.clone(), Turn::Stop)).on = stops;
                m.add("Restart", "Neu starten", Do::Service(name.clone(), Turn::Restart)).on = stops;
                m.line();
                m.add("Open Services", "Dienste öffnen", Do::ServicesTool);
                m.add("Search online", "Online suchen", Do::Online(format!("{} {}", s.name, s.title)));
                let p = self.proc(s.pid).filter(|p| p.pid > 0);
                m.add("Go to details", "Zu Details wechseln", Do::Details(p.map_or((0, 0), |p| (p.pid, p.start)))).on = p.is_some();
                m.line();
                m.add("Copy", "Kopieren", Do::Copy(format!("{}\t{}\t{}", s.name, s.title, s.description)));
            }
            Target::Startup(place) => {
                let Some(e) = self.startup.iter().flatten().find(|e| e.place == *place) else { return m };
                if e.on { m.add("Disable", "Deaktivieren", Do::Enable(place.clone(), false)) } else { m.add("Enable", "Aktivieren", Do::Enable(place.clone(), true)) };
                m.line();
                m.file(&e.path, &e.name);
                m.line();
                m.add("Copy", "Kopieren", Do::Copy(format!("{}\t{}", e.name, e.command)));
            }
            Target::User(session) => {
                m.add("Disconnect", "Trennen", Do::Disconnect(*session));
                m.add("Sign out", "Abmelden", Do::SignOut(*session));
            }
            Target::App(path) => m.file(path, &l.name),
        }
        m
    }

    pub fn line_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (words, deeds): (Vec<_>, Vec<_>) = self.deeds().all.into_iter().unzip();
        let this = cx.entity();
        // (the list takes the window's front: not while this click is still under way)
        cx.defer_in(window, move |_, window, cx| {
            popup::menu(at, words, None, window, cx, move |n, w, cx| this.update(cx, |m, cx| m.ask(deeds[n].clone(), at, w, cx)));
        });
    }

    /// The columns of the open list to choose from, under a button or at the pointer.
    pub fn column_menu(&mut self, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let tick = |tick: bool, title: &str| popup::Row { tick, ..title.to_string().into() };
        let reset = || popup::Row { line: true, ..tick(false, tr("Default columns", "Standardspalten")) };
        let page = self.at;
        let words: Vec<popup::Row> = if page == Page::Processes {
            let s = prefs::get().shown;
            let percent = percent_rows().enumerate().map(|(n, r)| popup::Row { line: n == 0, ..r });
            Is::ALL.into_iter().map(|c| tick(s.has(c), c.title())).chain(percent).chain([reset()]).collect()
        } else {
            let on = prefs::get().columns;
            let all = detail_columns();
            let mine = if page == Page::Details { &all[..] } else { &[] };
            mine.iter().enumerate().map(|(n, c)| tick(on >> n & 1 == 1, c.0)).chain([reset()]).collect()
        };
        let this = cx.entity();
        cx.defer_in(window, move |_, window, cx| {
            let pick = move |n: usize, _: &mut Window, cx: &mut App| {
                prefs::update(true, |p| match (page, Is::ALL.get(n)) {
                    (Page::Details, _) if n < detail_columns().len() => p.columns ^= 1 << n,
                    (Page::Processes, Some(c)) => p.shown.flip(*c),
                    (Page::Processes, None) if n - columns::N < p.shown.percent.len() => p.shown.percent[n - columns::N] ^= true,
                    _ => {
                        p.lays[page as usize] = Default::default();
                        match page {
                            Page::Processes => p.shown = Shown::default(),
                            Page::Details => p.columns = DETAILS_AT_FIRST,
                            _ => {}
                        }
                    }
                });
                this.update(cx, |m, cx| {
                    m.sort.remove(&Page::Details);
                    m.renew(cx);
                });
            };
            if at.size.width > px(0.) { popup::open(at, words, None, window, cx, pick) } else { popup::menu(at.origin, words, None, window, cx, pick) }
        });
    }

    /// Does it, or asks first where Windows asks too.
    pub fn ask(&mut self, what: Do, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let sure = match &what {
            Do::End(list) => list.iter().filter_map(|x| self.proc(x.0)).find(|p| p.still.critical).map(|p| {
                (
                    format!("{} „{}“?", tr("End", "Beenden:"), p.still.description),
                    tr("Windows needs this process. Ending it can make Windows unusable or restart the PC at once, and unsaved work is lost.", "Windows braucht diesen Prozess. Wenn du ihn beendest, kann Windows unbenutzbar werden oder der PC startet sofort neu, und nicht gespeicherte Arbeit geht verloren.").to_string(),
                    tr("End anyway", "Trotzdem beenden"),
                )
            }),
            Do::EndTree(pid) => self.proc(*pid).map(|p| {
                let n = self.shot.as_ref().map_or(1, |s| groups::tree(&s.procs, *pid).len());
                (
                    format!("{} „{}“?", tr("End the process tree of", "Prozessstruktur beenden:"), p.still.exe),
                    if prefs::german() { format!("Das beendet {n} Prozess(e): diesen und alle, die er gestartet hat. Nicht gespeicherte Arbeit geht verloren.") } else { format!("This ends {n} process(es): this one and all it started. Unsaved work is lost.") },
                    tr("End process tree", "Prozessstruktur beenden"),
                )
            }),
            Do::SignOut(_) => Some((tr("Sign this user out?", "Diesen Benutzer abmelden?").into(), tr("All programs of the user end. Unsaved work is lost.", "Alle Programme des Benutzers werden beendet. Nicht gespeicherte Arbeit geht verloren.").into(), tr("Sign out", "Abmelden"))),
            Do::Disconnect(_) => Some((tr("Disconnect this user?", "Diesen Benutzer trennen?").into(), tr("The programs go on running, and the user has to sign in again.", "Die Programme laufen weiter, der Benutzer muss sich neu anmelden.").into(), tr("Disconnect", "Trennen"))),
            _ => None,
        };
        match sure {
            Some((title, text, button)) => {
                self.dialog = Some(Dialog::Sure { title, text, button, what });
                cx.notify();
            }
            None => self.go_on(what, at, window, cx),
        }
    }

    fn go_on(&mut self, what: Do, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Do::Fold(id) => self.flip(&id, cx),
            Do::Front(h) => front(h),
            Do::End(list) => self.work(cx, move || act::end(&list)),
            Do::EndTree(pid) => {
                let list = self.shot.as_ref().map(|s| groups::tree(&s.procs, pid)).unwrap_or_default();
                self.work(cx, move || act::end(&list));
            }
            Do::Eco(pid, on) => self.work(cx, move || act::eco(pid, on)),
            Do::Priorities(pid) => {
                let now = self.proc(pid).map_or(8, |p| p.priority);
                let now = act::PRIORITIES.iter().position(|x| x.1 <= now);
                let words: Vec<String> = act::PRIORITIES.iter().map(|x| super::lists::priority_name(x.1).to_string()).collect();
                let this = cx.entity();
                second_menu(at, words, now, window, cx, move |n, cx| this.update(cx, |m, cx| m.work(cx, move || act::set_priority(pid, n))));
            }
            Do::Values => {
                let this = cx.entity();
                second_menu(at, percent_rows().collect(), None, window, cx, move |n, cx| {
                    prefs::update(true, |p| p.shown.percent[n] ^= true);
                    this.update(cx, |m, cx| m.renew(cx));
                });
            }
            Do::Affinity(pid) => {
                match act::affinity(pid) {
                    Ok((mask, all)) => self.dialog = Some(Dialog::Affinity { pid, mask, all }),
                    Err(e) => self.trouble = Some(e),
                }
                cx.notify();
            }
            Do::ShowFile(path) => act::show_file(&path),
            Do::Online(words) => act::open(&format!("https://www.bing.com/search?q={}", escaped(&words))),
            Do::Properties(path) => act::properties(&path),
            Do::Details((pid, start)) => {
                self.go(Page::Details, window, cx);
                self.show_line(format!("p{pid}/{start}"), cx);
            }
            Do::Services(pid) => {
                let name = self.shot.as_ref().and_then(|s| s.services.iter().find(|x| x.pid == pid)).map(|x| x.name.clone());
                match name {
                    Some(n) => {
                        self.go(Page::Services, window, cx);
                        self.show_line(format!("s{n}"), cx);
                    }
                    None => {
                        self.trouble = Some(tr("No service runs in this process.", "In diesem Prozess läuft kein Dienst.").into());
                        cx.notify();
                    }
                }
            }
            Do::Copy(t) => cx.write_to_clipboard(ClipboardItem::new_string(t)),
            Do::Service(name, turn) => self.work(cx, move || services::act(&name, turn)),
            Do::ServicesTool => act::open("services.msc"),
            Do::Enable(place, on) => self.work(cx, move || startup::set(&place, on)),
            Do::Disconnect(s) => self.work(cx, move || users::disconnect(s)),
            Do::SignOut(s) => self.work(cx, move || users::sign_out(s)),
        }
    }

    fn show_line(&mut self, id: String, cx: &mut Context<Self>) {
        self.lines = Rc::new(self.make_lines(cx));
        if let Some(n) = self.lines.iter().position(|l| l.id == id) {
            self.list.scroll_to_item(n, ScrollStrategy::Center);
        }
        self.chosen = Some(id);
    }

    /// Runs beside the window; what went wrong stands below the list, then everything is read again.
    fn work(&mut self, cx: &mut Context<Self>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.trouble = None;
        let done = cx.background_executor().spawn(async move { f() });
        cx.spawn(async move |this, cx| {
            let r = done.await;
            let _ = this.update(cx, |m, cx| {
                m.trouble = r.err();
                m.feed.now();
                m.fetch(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn as_admin(&mut self, cx: &mut Context<Self>) {
        if act::again_as_admin(self.at.id()) {
            cx.quit();
        }
    }

    pub fn start_line(&mut self, admin: bool, window: &mut Window, cx: &mut Context<Self>) {
        let t = self.line.read(cx).value().to_string();
        if t.trim().is_empty() {
            return;
        }
        match act::run(&t, admin) {
            Ok(()) => {
                self.line.update(cx, |s, cx| s.set_value("", window, cx));
                self.trouble = None;
            }
            Err(e) => self.trouble = Some(format!("{t}: {e}")),
        }
        self.dialog = None;
        cx.notify();
    }

    pub fn keys_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        match Listen::start(hwnd_of(window), tx) {
            Ok(listen) => self.dialog = Some(Dialog::Keys { new: prefs::get().keys, _listen: listen }),
            Err(e) => self.trouble = Some(e),
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Some(k) = rx.next().await {
                let heard = this.update(cx, |m, cx| {
                    let Some(Dialog::Keys { new, .. }) = &mut m.dialog else { return };
                    if k == (Keys { ctrl: false, shift: false, ..Keys::default() }) {
                        m.dialog = None; // (Esc alone)
                    } else {
                        *new = k;
                    }
                    cx.notify();
                });
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn run_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Run);
        self.line.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    // ------------------------------------------------------------ keys

    pub fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        match k.key.as_str() {
            "escape" if self.dialog.is_some() => {
                self.dialog = None;
                cx.notify();
            }
            "f" if k.modifiers.control => self.search.update(cx, |s, cx| s.focus(window, cx)),
            "n" if k.modifiers.control => self.run_dialog(window, cx),
            "f5" => self.feed.now(),
            "tab" if k.modifiers.control => {
                let step = if k.modifiers.shift { 7 } else { 1 };
                self.go(Page::ALL[(self.at as usize + step) % 8], window, cx);
            }
            _ => {}
        }
    }

    /// Keys while the list has the focus (in the search field they belong to the text).
    pub fn list_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return;
        }
        let now = self.chosen.as_ref().and_then(|c| self.lines.iter().position(|l| l.id == *c));
        let to = |n: usize, down: bool| {
            let mut n = n as isize;
            while let Some(l) = usize::try_from(n).ok().and_then(|n| self.lines.get(n)) {
                if l.target != Target::Heading {
                    return Some(n as usize);
                }
                n += if down { 1 } else { -1 };
            }
            None
        };
        let last = self.lines.len().saturating_sub(1);
        let goal = match e.keystroke.key.as_str() {
            "down" => to(now.map_or(0, |n| n + 1), true),
            "up" => now.and_then(|n| n.checked_sub(1)).and_then(|n| to(n, false)),
            "pagedown" => to((now.unwrap_or(0) + 15).min(last), false),
            "pageup" => to(now.unwrap_or(0).saturating_sub(15), true),
            "home" => to(0, true),
            "end" => to(last, false),
            k @ ("left" | "right") => {
                if let Some((id, open)) = self.line().and_then(|l| Some((l.id.clone(), l.fold?)))
                    && open == (k == "left")
                {
                    self.flip(&id, cx);
                }
                return;
            }
            "enter" => return self.open_line(cx),
            "delete" => {
                if let Some(Target::Procs(list)) = self.line().map(|l| l.target.clone()) {
                    self.ask(Do::End(list), point(px(0.), px(0.)), window, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(n) = goal {
            self.chosen = Some(self.lines[n].id.clone());
            self.list.scroll_to_item(n, ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub fn stay_on_top(&mut self, window: &Window) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let want = prefs::get().on_top;
        if want != self.on_top {
            self.on_top = want;
            let _ = unsafe { SetWindowPos(HWND(hwnd_of(window) as *mut _), Some(if want { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
    }

    // ------------------------------------------------------------ buttons and questions

    /// The buttons beside the title of a page.
    pub fn buttons(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let this = cx.entity();
        let button = |id: &'static str, glyph: &str, title: &str, on: bool, f: Rc<dyn Fn(&mut Main, &mut Window, &mut Context<Main>)>| {
            let this = this.clone();
            let b = kit::button(id, p, Some(glyph), title, move |w, cx| {
                if on {
                    this.update(cx, |m, cx| f(m, w, cx))
                }
            });
            div().when(!on, |d| d.opacity(0.4)).child(b).into_any_element()
        };
        let deed = |id: &'static str, glyph: &str, title: &str, d: Option<Do>| {
            let on = d.is_some();
            button(id, glyph, title, on, Rc::new(move |m, w, cx| if let Some(d) = d.clone() { m.ask(d, point(px(200.), px(120.)), w, cx) }))
        };
        let target = self.line().map(|l| &l.target);
        if self.at != Page::Settings {
            out.push(button("run", "plus", tr("Run new task", "Neuen Task ausführen"), true, Rc::new(|m, w, cx| m.run_dialog(w, cx))));
        }
        match self.at {
            Page::Processes | Page::Details | Page::Users => {
                let procs = if let Some(Target::Procs(l)) = target { Some(l.clone()) } else { None };
                let one = procs.as_ref().filter(|l| l.len() == 1).and_then(|l| self.proc(l[0].0)).map(|x| Do::Eco(x.pid, !x.eco));
                out.push(deed("eco", "leaf", tr("Efficiency mode", "Effizienzmodus"), one));
                out.push(deed("end", "circle-x", tr("End task", "Task beenden"), procs.map(Do::End)));
                if self.at == Page::Processes {
                    let on = prefs::get().grouped;
                    out.push(button("grouped", "list-tree", if on { tr("Grouped", "Gruppiert") } else { tr("Not grouped", "Nicht gruppiert") }, true, Rc::new(|m, _, cx| {
                        prefs::update(true, |p| p.grouped = !p.grouped);
                        m.renew(cx);
                    })));
                    const KINDS: [Option<Kind>; 4] = [None, Some(Kind::App), Some(Kind::Background), Some(Kind::Windows)];
                    let names = KINDS.map(|k| k.map_or(tr("Show all", "Alle zeigen"), kind_name).to_string()).to_vec();
                    let now = KINDS.iter().position(|k| *k == self.only).unwrap_or(0);
                    let main = this.clone();
                    out.push(kit::field_from(120., "only", p, &names[now].clone(), true, move |b, w, cx| {
                        let main = main.clone();
                        popup::open(b, names.clone(), Some(now), w, cx, move |n, _, cx| {
                            main.update(cx, |m, cx| {
                                m.only = KINDS[n];
                                m.renew(cx);
                            })
                        });
                    }));
                }
                if self.at != Page::Users {
                    let main = this.clone();
                    out.push(kit::field_from(90., "columns", p, tr("Columns", "Spalten"), true, move |b, w, cx| main.update(cx, |m, cx| m.column_menu(b, w, cx))));
                }
            }
            Page::Startup => {
                let e = if let Some(Target::Startup(x)) = target { self.startup.iter().flatten().find(|e| e.place == *x) } else { None };
                out.push(deed("enable", "check", tr("Enable", "Aktivieren"), e.filter(|e| !e.on).map(|e| Do::Enable(e.place.clone(), true))));
                out.push(deed("disable", "circle-x", tr("Disable", "Deaktivieren"), e.filter(|e| e.on).map(|e| Do::Enable(e.place.clone(), false))));
                if let Some(s) = startup::bios_seconds() {
                    out.push(div().px_2().text_xs().text_color(p.text_secondary).child(format!("{} {} s", tr("Last BIOS time:", "Letzte BIOS-Zeit:"), words::number(s as f64, 1))).into_any_element());
                }
            }
            Page::Services => {
                let s = if let (Some(Target::Service(n)), Some(shot)) = (target, &self.shot) { shot.services.iter().find(|s| s.name == *n) } else { None };
                let turn = |ok: bool, t: Turn| s.filter(|_| ok).map(|s| Do::Service(s.name.clone(), t));
                let (runs, stops) = (s.is_some_and(|s| s.state == 1), s.is_some_and(|s| s.state == 4 && s.can_stop));
                out.push(deed("start", "play", tr("Start", "Starten"), turn(runs, Turn::Start)));
                out.push(deed("stop", "square", tr("Stop", "Beenden"), turn(stops, Turn::Stop)));
                out.push(deed("restart", "rotate-cw", tr("Restart", "Neu starten"), turn(stops, Turn::Restart)));
                out.push(deed("tool", "external-link", tr("Open Services", "Dienste öffnen"), Some(Do::ServicesTool)));
            }
            Page::Performance if self.part == "cpu" => {
                let on = prefs::get().cores;
                out.push(button("cores", "layout-grid", if on { tr("Logical processors", "Logische Prozessoren") } else { tr("Overall utilisation", "Gesamtauslastung") }, true, Rc::new(|_, _, cx| {
                    prefs::update(true, |p| p.cores = !p.cores);
                    cx.notify();
                })));
            }
            _ => {}
        }
        out
    }

    pub fn dialog(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.dialog.as_ref()?;
        let this = cx.entity();
        let button = |id: &'static str, title: &str, f: Rc<dyn Fn(&mut Main, &mut Window, &mut Context<Main>)>| {
            let this = this.clone();
            kit::button(id, p, None, title, move |w, cx| this.update(cx, |m, cx| f(m, w, cx)))
        };
        let close = button("dialog-close", tr("Cancel", "Abbrechen"), Rc::new(|m, _, cx| {
            m.dialog = None;
            cx.notify();
        }));
        let text = |t: &str| div().text_sm().whitespace_normal().text_color(p.text_secondary).child(t.to_string());
        let (title, body, buttons) = match d {
            Dialog::Run => {
                let field = h_flex().w_full().h(px(36.)).px_3().items_center().rounded(theme::RADIUS_SM).bg(p.field()).border_1().border_color(p.border).child(Input::new(&self.line).appearance(false));
                let admin = button("run-admin", tr("As administrator", "Als Administrator"), Rc::new(|m, w, cx| m.start_line(true, w, cx)));
                (tr("Run new task", "Neuen Task ausführen").to_string(), v_flex().gap_3().child(text(tr("Type what Windows should open.", "Gib ein, was Windows öffnen soll."))).child(field).into_any_element(), vec![admin, button("run-now", "OK", Rc::new(|m, w, cx| m.start_line(false, w, cx)))])
            }
            Dialog::Keys { new, .. } => {
                let new = *new;
                let why = new.refused();
                let shown = h_flex().w_full().h(px(56.)).items_center().justify_center().rounded(theme::RADIUS_SM).bg(p.field()).border_1().border_color(if why.is_some() { p.danger } else { p.accent }).text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(new.name());
                let body = v_flex()
                    .gap_3()
                    .child(text(tr("Press the new keys together. Esc alone cancels.", "Drück die neuen Tasten zusammen. Esc allein bricht ab.")))
                    .child(shown)
                    .children(why.map(|w| div().text_sm().whitespace_normal().text_color(p.danger).child(w)))
                    .when(why.is_none() && new != Keys::default(), |d| d.child(text(tr("Ctrl+Shift+Esc then opens Windows' Task Manager again.", "Strg+Umschalt+Esc öffnet dann wieder den Windows-Task-Manager."))));
                let first = button("keys-first", tr("Default", "Standard"), Rc::new(|m, _, cx| {
                    if let Some(Dialog::Keys { new, .. }) = &mut m.dialog {
                        *new = Keys::default();
                    }
                    cx.notify();
                }));
                let go = button("keys-take", tr("Apply", "Übernehmen"), Rc::new(move |m, _, cx| {
                    if new.refused().is_none() {
                        m.dialog = None;
                        prefs::update(true, |p| p.keys = new);
                        // (a new helper, for it reads the choice when it starts)
                        m.trouble = replace::set_hotkey(true).err();
                        cx.notify();
                    }
                }));
                let go = div().when(why.is_some(), |d| d.opacity(0.4)).child(go).into_any_element();
                (tr("Keys for RustyTasks", "Tasten für RustyTasks").to_string(), body.into_any_element(), vec![first, go])
            }
            Dialog::Sure { title, text: t, button: words, what } => {
                let what = what.clone();
                let go = button("sure", words, Rc::new(move |m, w, cx| {
                    m.dialog = None;
                    m.go_on(what.clone(), point(px(200.), px(120.)), w, cx);
                    cx.notify();
                }));
                (title.clone(), text(t).into_any_element(), vec![go])
            }
            Dialog::Affinity { pid, mask, all } => {
                let (pid, mask, all) = (*pid, *mask, *all);
                let set = move |to: usize| -> Rc<dyn Fn(&mut Main, &mut Window, &mut Context<Main>)> {
                    Rc::new(move |m, _, cx| {
                        m.dialog = Some(Dialog::Affinity { pid, mask: to, all });
                        cx.notify();
                    })
                };
                let boxes = (0..usize::BITS as usize).filter(|n| all >> n & 1 == 1).map(|n| {
                    let on = mask >> n & 1 == 1;
                    let f = set(mask ^ 1 << n);
                    h_flex()
                        .id(("cpu", n))
                        .w(px(96.))
                        .h(px(30.))
                        .gap_2()
                        .items_center()
                        .text_sm()
                        .cursor_pointer()
                        .child(h_flex().size(px(18.)).items_center().justify_center().rounded(px(4.)).border_1().border_color(if on { p.accent } else { p.text_tertiary }).when(on, |d| d.bg(p.accent).child(icon("check").size(px(12.)).text_color(p.accent_text))))
                        .child(format!("CPU {n}"))
                        .on_click(cx.listener(move |m, _, w, cx| f(m, w, cx)))
                });
                let body = v_flex().gap_3().child(text(tr("On which processors may this process run?", "Auf welchen Prozessoren darf der Prozess laufen?"))).child(h_flex().flex_wrap().gap_1().children(boxes)).into_any_element();
                let go = button("affinity", "OK", Rc::new(move |m, _, cx| {
                    // (none at all is no choice)
                    if mask != 0 {
                        m.dialog = None;
                        m.work(cx, move || act::set_affinity(pid, mask));
                    }
                }));
                (tr("Processor affinity", "Prozessorzugehörigkeit").to_string(), body, vec![button("affinity-all", tr("All", "Alle"), set(all)), go])
            }
        };
        let fill: Hsla = rgb(if p.dark { 0x262628 } else { 0xF7F7F8 }).into();
        Some(
            h_flex()
                .id("shade")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .items_center()
                .justify_center()
                .bg(liquid::black(0.45))
                .child(
                    v_flex()
                        .w(px(480.))
                        .max_w_full()
                        .p_5()
                        .gap_4()
                        .rounded(px(12.))
                        .bg(fill)
                        .border_1()
                        .border_color(p.border)
                        .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(body)
                        .child(h_flex().w_full().gap_2().justify_end().children(buttons).child(close)),
                )
                .into_any_element(),
        )
    }
}

fn front(h: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow};
    let h = HWND(h as *mut _);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

fn escaped(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn words_for_an_address() {
        assert_eq!(super::escaped("a b&c.exe"), "a%20b%26c.exe");
        assert_eq!(super::escaped("ü"), "%C3%BC");
    }
}

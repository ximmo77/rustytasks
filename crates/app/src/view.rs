//! The window: pages on the left, the chosen one on the right.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use futures::StreamExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::columns::{self, Is, Shown};
use crate::feed::{Feed, News, Shot};
use crate::glass::{Glass, hwnd_of};
use crate::keys::{Keys, Listen};
use crate::kit::{self, Slide, icon};
use crate::liquid;
use crate::popup;
use crate::prefs::{self, Lang, Material, Tone, tr};
use crate::sys::history::Used;
use crate::sys::procs::Kind;
use crate::sys::perf::{CpuFacts, MemoryFacts};
use crate::sys::startup::Entry;
use crate::sys::{self, act, history, services, startup, users};
use crate::theme::{self, Palette};
use crate::{groups, replace, words};

mod deeds;
mod lists;
mod options;
mod performance;

use deeds::Dialog;
use lists::{Line, Pull};
pub use lists::DETAILS_AT_FIRST;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Processes,
    Performance,
    History,
    Startup,
    Users,
    Details,
    Services,
    Settings,
}

impl Page {
    pub const ALL: [Page; 8] = [Page::Processes, Page::Performance, Page::History, Page::Startup, Page::Users, Page::Details, Page::Services, Page::Settings];

    fn id(self) -> &'static str {
        ["processes", "performance", "history", "startup", "users", "details", "services", "settings"][self as usize]
    }

    fn glyph(self) -> &'static str {
        ["layout-grid", "activity", "clock", "gauge", "users", "list", "puzzle", "settings"][self as usize]
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Processes => tr("Processes", "Prozesse"),
            Page::Performance => tr("Performance", "Leistung"),
            Page::History => tr("App history", "App-Verlauf"),
            Page::Startup => tr("Startup apps", "Autostart-Apps"),
            Page::Users => tr("Users", "Benutzer"),
            Page::Details => tr("Details", "Details"),
            Page::Services => tr("Services", "Dienste"),
            Page::Settings => tr("Settings", "Einstellungen"),
        }
    }
}

pub struct Main {
    pub glass: Glass,
    at: Page,
    feed: Feed,
    shot: Option<Shot>,
    facts: (CpuFacts, MemoryFacts),
    /// The last minute of each curve.
    past: HashMap<String, VecDeque<f32>>,
    startup: Option<Vec<Entry>>,
    history: Option<Result<Vec<Used>, String>>,
    search: Entity<InputState>,
    line: Entity<InputState>,
    /// The lines of the open list, made anew when something changed.
    lines: Rc<Vec<Line>>,
    stale: bool,
    chosen: Option<String>,
    sort: HashMap<Page, (usize, bool)>,
    /// Only this kind of process, if one is chosen.
    only: Option<Kind>,
    unfolded: HashSet<String>,
    list: UniformListScrollHandle,
    /// How far the columns are moved sideways.
    side: ScrollHandle,
    /// Saves the window's size.
    resting: Option<Task<()>>,
    /// The heading that is being pulled.
    pull: Option<Pull>,
    /// How wide the name is on the screen.
    name_wide: Rc<std::cell::Cell<f32>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// Has the keys on pages without a list.
    root: FocusHandle,
    dialog: Option<Dialog>,
    trouble: Option<String>,
    /// What the Performance page shows.
    part: String,
    engines: HashMap<(u64, usize), usize>,
    admin: bool,
    on_top: bool,
}

impl Main {
    pub fn new(start: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(n) = rx.next().await {
                if this.update(cx, |m: &mut Main, cx| m.take(n, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Name, publisher or PID", "Name, Herausgeber oder PID")));
        cx.observe(&search, |m, _, cx| m.renew(cx)).detach();
        let line = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Program, folder, document or address", "Programm, Ordner, Dokument oder Adresse")));
        cx.subscribe_in(&line, window, |m, _, e, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                m.start_line(false, window, cx);
            }
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| {
            prefs::apply_theme(cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_bounds(window, |m, window, cx| {
            let (b, maximized) = match window.window_bounds() {
                WindowBounds::Windowed(b) => (b, false),
                WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
            };
            let size = [b.size.width, b.size.height].map(|x| f32::from(x).round() as u16);
            let now = prefs::get();
            // (a minimized window has next to no size)
            if size[0] < 300 || size[1] < 300 || (now.size, now.maximized) == (size, maximized) {
                return;
            }
            prefs::update(false, |p| (p.size, p.maximized) = (size, maximized));
            // (saved once it has come to rest)
            m.resting = Some(cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                prefs::update(true, |_| {});
            }));
        })
        .detach();
        let first = prefs::get().start as usize;
        let wanted = start.as_deref().unwrap_or_default();
        let at = Page::ALL.into_iter().find(|p| p.id() == wanted).unwrap_or(Page::ALL[first.min(6)]);
        let mut m = Main {
            glass: Glass::default(),
            at,
            feed: Feed::start(tx),
            shot: None,
            facts: Default::default(),
            past: HashMap::new(),
            startup: None,
            history: None,
            search,
            line,
            lines: Rc::default(),
            stale: true,
            chosen: None,
            sort: HashMap::new(),
            only: None,
            unfolded: HashSet::new(),
            list: UniformListScrollHandle::new(),
            side: ScrollHandle::new(),
            resting: None,
            pull: None,
            name_wide: Rc::default(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            root: cx.focus_handle(),
            dialog: None,
            trouble: None,
            part: "cpu".into(),
            engines: HashMap::new(),
            admin: sys::elevated(),
            on_top: false,
        };
        m.fetch(cx);
        m.take_keys(window, cx);
        m
    }

    fn take(&mut self, n: News, cx: &mut Context<Self>) {
        match n {
            News::Facts(f) => self.facts = *f,
            News::Shot(s) => {
                self.remember(&s);
                self.shot = Some(*s);
            }
            News::Icons => {}
        }
        self.renew(cx);
    }

    fn renew(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        cx.notify();
    }

    fn go(&mut self, at: Page, window: &mut Window, cx: &mut Context<Self>) {
        popup::close(cx);
        self.pull = None;
        self.at = at;
        self.chosen = None;
        self.trouble = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.side.set_offset(point(px(0.), px(0.)));
        self.list.scroll_to_item(0, ScrollStrategy::Top);
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.fetch(cx);
        self.take_keys(window, cx);
        self.renew(cx);
    }

    fn take_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(if matches!(self.at, Page::Performance | Page::Settings) { &self.root } else { &self.focus }, cx);
    }

    /// The lists that are read once for each visit.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        match self.at {
            Page::Startup => {
                let all = cx.background_executor().spawn(async {
                    let l = startup::list();
                    l.iter().filter(|e| !e.path.is_empty()).for_each(|e| _ = sys::info::load_icon(&e.path));
                    l
                });
                cx.spawn(async move |this, cx| {
                    let l = all.await;
                    let _ = this.update(cx, |m, cx| {
                        m.startup = Some(l);
                        m.renew(cx);
                    });
                })
                .detach();
            }
            Page::History => {
                let all = cx.background_executor().spawn(async { history::list() });
                cx.spawn(async move |this, cx| {
                    let l = all.await;
                    let paths: Vec<String> = l.iter().flatten().map(|e| e.path.clone()).collect();
                    let _ = this.update(cx, |m, cx| {
                        m.history = Some(l);
                        m.renew(cx);
                    });
                    // (hundreds of pictures: the list does not wait for them)
                    cx.background_executor().spawn(async move { paths.iter().for_each(|p| _ = sys::info::load_icon(p)) }).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ the parts

    fn nav(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let narrow = prefs::get().narrow;
        let dark = p.dark;
        let entry = |page: Page, cx: &mut Context<Self>| {
            let on = self.at == page;
            h_flex()
                .id(page.id())
                .relative()
                .h(px(38.))
                .px_3()
                .gap_3()
                .items_center()
                .flex_shrink_0()
                .map(|d| if p.liquid { d.rounded(px(liquid::LENS_RADIUS)) } else { d.rounded(theme::RADIUS_SM) })
                .when(on, |d| if p.liquid { d.child(liquid::lens(page as u64, dark)) } else { d.bg(p.selection) })
                .when(!on, |d| d.hover(|s| s.bg(p.hover)))
                .cursor_pointer()
                .tab_index(0)
                .when(on && !p.liquid, |d| d.child(div().absolute().left_0().top(px(11.)).w(px(3.)).h(px(16.)).rounded_full().bg(p.accent)))
                .child(icon(page.glyph()).size(px(17.)).flex_shrink_0().text_color(if on { p.accent } else { p.text }))
                .when(!narrow, |d| d.child(div().flex_1().min_w_0().text_sm().overflow_hidden().text_ellipsis().whitespace_nowrap().child(page.title())))
                .on_click(cx.listener(move |m, _, w, cx| m.go(page, w, cx)))
        };
        let mut list = v_flex().flex_1().min_h_0().gap_0p5();
        for page in &Page::ALL[..7] {
            list = list.child(entry(*page, cx));
        }
        v_flex()
            .w(px(if narrow { 60. } else { 208. }))
            .h_full()
            .flex_shrink_0()
            .px_2()
            .pb_3()
            .child(
                h_flex().id("narrow").size(px(36.)).mb_1().ml(px(4.)).items_center().justify_center().rounded(theme::RADIUS_SM).cursor_pointer().hover(|s| s.bg(p.hover)).child(icon("menu").size(px(17.)).text_color(p.text)).on_click(cx.listener(|_, _, _, cx| {
                    prefs::update(true, |p| p.narrow = !p.narrow);
                    cx.notify();
                })),
            )
            .child(list)
            .child(div().h(px(1.)).my_2().bg(p.divider))
            .child(entry(Page::Settings, cx))
            .into_any_element()
    }

    /// The line at the lower edge when something did not work.
    fn trouble_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let why = self.trouble.clone()?;
        let admin = (!self.admin).then(|| {
            let this = cx.entity();
            kit::button("as-admin", p, Some("shield"), tr("Restart as administrator", "Als Administrator neu starten"), move |_, cx| this.update(cx, |m, cx| m.as_admin(cx)))
        });
        let this = cx.entity();
        Some(
            h_flex()
                .mx_4()
                .mb_3()
                .px_4()
                .py_2()
                .gap_3()
                .items_center()
                .flex_wrap()
                .rounded(theme::RADIUS)
                .bg(p.card_bg)
                .border_1()
                .border_color(p.danger.opacity(0.5))
                .child(icon("triangle-alert").size(px(16.)).flex_shrink_0().text_color(p.danger))
                .child(div().flex_1().min_w(px(180.)).text_sm().whitespace_normal().child(why))
                .children(admin)
                .child(kit::button("trouble-gone", p, None, tr("Close", "Schließen"), move |_, cx| {
                    this.update(cx, |m, cx| {
                        m.trouble = None;
                        cx.notify();
                    })
                }))
                .into_any_element(),
        )
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Glass::follow(self, window, cx);
        self.stay_on_top(window);
        let p = Palette::now(window, self.glass.shown);
        if !p.liquid {
            liquid::no_lens(hwnd_of(window));
        }
        if std::mem::take(&mut self.stale) {
            self.lines = Rc::new(self.make_lines(cx));
        }
        let body = match self.at {
            Page::Performance => self.performance(&p, cx),
            Page::Settings => self.settings(&p, cx),
            _ => self.table(&p, cx),
        };
        let title = h_flex()
            .size_full()
            .pl_1()
            .gap_3()
            .items_center()
            .child(icon("activity").size(px(15.)).text_color(p.accent))
            .child(div().text_xs().text_color(p.text_secondary).child(if self.admin { tr("RustyTasks (Administrator)", "RustyTasks (Administrator)") } else { "RustyTasks" }))
            .child(
                h_flex().flex_1().justify_center().when(!matches!(self.at, Page::Performance | Page::Settings), |d| {
                    d.child(
                        h_flex()
                            .id("search-box")
                            .w(px(340.))
                            .h(px(30.))
                            .px_3()
                            .gap_1()
                            .items_center()
                            .bg(p.field())
                            .map(|d| if p.liquid { d.rounded_full() } else { d.rounded(theme::RADIUS_SM).border_1().border_color(p.border) })
                            // (the title bar would take the click to move the window)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(icon("search").size(px(14.)).flex_shrink_0().text_color(p.text_secondary))
                            .child(Input::new(&self.search).appearance(false).cleanable(true)),
                    )
                }),
            );
        let head = h_flex()
            .w_full()
            .min_h(px(52.))
            .px_5()
            .py_2()
            .gap_2()
            .items_center()
            .flex_shrink_0()
            .flex_wrap()
            .child(div().flex_1().min_w(px(100.)).text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(self.at.title()))
            .children(self.buttons(&p, cx));
        v_flex()
            .relative()
            .size_full()
            .bg(p.window_bg)
            .text_color(p.text)
            .track_focus(&self.root)
            .on_key_down(cx.listener(|m, e: &KeyDownEvent, window, cx| m.key(e, window, cx)))
            .child(TitleBar::new().h(px(42.)).bg(transparent_black()).border_color(transparent_black()).child(title))
            .child(
                h_flex().flex_1().min_h_0().w_full().items_start().child(self.nav(&p, cx)).child(
                    v_flex().flex_1().min_w_0().h_full().overflow_hidden().bg(p.content_bg).rounded_tl(theme::RADIUS).border_t_1().border_l_1().border_color(p.border).child(head).child(div().flex_1().min_h_0().w_full().child(body)).children(self.trouble_bar(&p, cx)),
                ),
            )
            .children(self.dialog(&p, cx))
    }
}

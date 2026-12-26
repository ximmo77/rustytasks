//! A list of choices as a window of its own on real glass, after rustyfiles' select box (MIT, Copyright its authors).

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_glass::GlassState;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};

use crate::glass::hwnd_of;
use crate::kit::icon;
use crate::liquid::{self, Glide, black, white};
use crate::theme::Palette;

const ROW: f32 = 34.;
const CAPSULE: f32 = 29.;
/// A dividing line with the room around it.
const LINE: f32 = 9.;
const PAD: (f32, f32) = (8., 6.);
const LIST_MAX: f32 = 420.;
const PAGE: usize = 8;

/// One choice.
pub struct Row {
    pub text: String,
    /// Can be chosen; else it is only shown.
    pub on: bool,
    pub tick: bool,
    /// Leads to another list.
    pub more: bool,
    /// Has a dividing line over it.
    pub line: bool,
}

impl From<String> for Row {
    fn from(text: String) -> Self {
        Row { text, on: true, tick: false, more: false, line: false }
    }
}

fn height(rows: &[Row]) -> f32 {
    rows.iter().map(|r| if r.line { ROW + LINE } else { ROW }).sum()
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

struct Open {
    window: AnyWindowHandle,
    field: Bounds<Pixels>,
}

/// The open list, and which field had the last one: the click that closes a list must not open it again.
#[derive(Default)]
struct Host {
    open: Option<Open>,
    closed: Option<(Bounds<Pixels>, Instant)>,
}
impl Global for Host {}

pub fn close(cx: &mut App) {
    if !cx.has_global::<Host>() {
        return;
    }
    let host = cx.global_mut::<Host>();
    let Some(o) = host.open.take() else { return };
    host.closed = Some((o.field, Instant::now()));
    cx.defer(move |cx| {
        let _ = o.window.update(cx, |_, w, _| w.remove_window());
    });
}

/// Under the field when there is room on the display, else above it. All in the display's coordinates: `area` is the display.
fn place(field: Bounds<Pixels>, w: f32, h: f32, area: Bounds<Pixels>) -> Point<Pixels> {
    let edge = 8.;
    let (left, top) = (f32::from(area.left()) + edge, f32::from(area.top()) + edge);
    let x = (f32::from(field.right()) - w).min(f32::from(area.right()) - edge - w).max(left);
    let below = f32::from(field.bottom()) + 4.;
    let y = if below + h <= f32::from(area.bottom()) - edge { below } else { (f32::from(field.top()) - 4. - h).max(top) };
    point(px(x), px(y))
}

/// Opens the list for `field` (in the window's coordinates).
pub fn open(field: Bounds<Pixels>, options: Vec<impl Into<Row>>, now: Option<usize>, window: &mut Window, cx: &mut App, pick: impl Fn(usize, &mut Window, &mut App) + 'static) {
    let rows = options.into_iter().map(Into::into).collect();
    show(field, rows, now.or(Some(0)), now, window, cx, pick);
}

/// `at` is the row that is marked at first.
fn show(field: Bounds<Pixels>, options: Vec<Row>, at: Option<usize>, now: Option<usize>, window: &mut Window, cx: &mut App, pick: impl Fn(usize, &mut Window, &mut App) + 'static) {
    close(cx);
    let again = cx.default_global::<Host>().closed.is_some_and(|(f, at)| f == field && at.elapsed() < Duration::from_millis(250));
    if again || options.is_empty() {
        return;
    }
    let longest = options.iter().map(|o| o.text.chars().count()).max().unwrap_or(0) as f32;
    let fw = f32::from(field.size.width);
    let w = (longest * 7.4 + 86.).clamp(fw.max(180.), fw.max(460.));
    let h = height(&options).min(LIST_MAX) + 2. * PAD.1;
    let win = window.bounds();
    let on_screen = Bounds::new(win.origin + field.origin, field.size);
    let area = window.display(cx).map_or(win, |d| d.bounds());
    let dark = crate::prefs::is_dark(window.appearance());
    let main = window.window_handle();
    let made = cx.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(place(on_screen, w, h, area), size(px(w), px(h))))),
            display_id: window.display(cx).map(|d| d.id()),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |w, cx| cx.new(|cx| List::new(options, at, now, main, dark, Rc::new(pick), w, cx)),
    );
    if let Ok(made) = made {
        cx.global_mut::<Host>().open = Some(Open { window: made.into(), field });
    }
}

/// The list as a context menu at the pointer.
pub fn menu(at: Point<Pixels>, options: Vec<impl Into<Row>>, now: Option<usize>, window: &mut Window, cx: &mut App, pick: impl Fn(usize, &mut Window, &mut App) + 'static) {
    let rows: Vec<Row> = options.into_iter().map(Into::into).collect();
    let longest = rows.iter().map(|o| o.text.chars().count()).max().unwrap_or(0) as f32;
    let w = (longest * 7.4 + 60.).clamp(200., 460.);
    // (nothing is marked before the pointer or a key gets there: the first one may end a program)
    show(Bounds::new(at, size(px(w), px(0.))), rows, now, now, window, cx, pick);
}

struct List {
    options: Vec<Row>,
    now: Option<usize>,
    /// The row under the pointer or the keys.
    at: Option<usize>,
    main: AnyWindowHandle,
    pick: Pick,
    hwnd: isize,
    dark: bool,
    /// The glass is there; until then, and when it fails, the list has a fill of its own.
    glass: bool,
    plain: bool,
    glide: Glide,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _lost: Subscription,
}

fn capsule_top(rows: &[Row], at: usize) -> f32 {
    height(&rows[..=at.min(rows.len() - 1)]) - ROW + (ROW - CAPSULE) / 2.
}

/// The next row from `at` that can be chosen, beginning anew at the end.
fn next(rows: &[Row], at: Option<usize>, down: bool) -> Option<usize> {
    let n = rows.len();
    let first = at.map_or(if down { 0 } else { n - 1 }, |a| if down { a + 1 } else { a + n - 1 });
    (0..n).map(|i| if down { first + i } else { first + n - i } % n).find(|i| rows[*i].on)
}

impl List {
    fn new(options: Vec<Row>, at: Option<usize>, now: Option<usize>, main: AnyWindowHandle, dark: bool, pick: Pick, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = hwnd_of(window);
        unsafe {
            let h = HWND(hwnd as *mut _);
            let (tone, corners) = (dark as i32, DWMWCP_ROUND);
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const tone).cast(), 4);
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), 4);
        }
        // (the main window's glass must not show the list that lies over it)
        rf_glass::exclude_from_capture(hwnd, true);
        let on = rf_glass::attach(hwnd, dark);
        if on {
            cx.spawn(async move |this, cx| {
                let start = Instant::now();
                loop {
                    let state = rf_glass::state(hwnd);
                    let (glass, failed) = (state == GlassState::Running, matches!(state, GlassState::Failed(_) | GlassState::Off));
                    let plain = failed || !glass && start.elapsed() > Duration::from_millis(250);
                    let told = this.update(cx, |l: &mut Self, cx| {
                        if (l.glass, l.plain) != (glass, plain) {
                            (l.glass, l.plain) = (glass, plain);
                            cx.notify();
                        }
                    });
                    if told.is_err() || failed {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(if glass { 500 } else { 16 })).await;
                }
            })
            .detach();
        }
        let scroll = ScrollHandle::new();
        // (the capsule is the list's first child)
        scroll.scroll_to_item(at.map_or(0, |a| a + 1));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let lost = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                close(cx);
            }
        });
        let glide = Glide::at(capsule_top(&options, at.unwrap_or(0)), 120);
        List { options, now, at, main, pick, hwnd, dark, glass: false, plain: !on, glide, focus, scroll, _lost: lost }
    }

    fn mark(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.at.is_none() {
            self.glide = Glide::at(capsule_top(&self.options, row), 120);
        }
        self.at = Some(row);
        cx.notify();
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.options[row].on {
            return;
        }
        let (main, pick, same) = (self.main, self.pick.clone(), self.now == Some(row));
        close(cx);
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                window.activate_window();
                if !same {
                    pick(row, window, cx);
                }
            });
        });
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let (rows, last, now) = (&self.options, self.options.len() - 1, self.at.unwrap_or(0));
        let to = match e.keystroke.key.as_str() {
            "escape" => {
                // (else Windows brings whatever window was in front before ours)
                let main = self.main;
                let _ = main.update(cx, |_, window, _| window.activate_window());
                return close(cx);
            }
            "enter" | "space" => {
                if let Some(at) = self.at {
                    self.choose(at, cx);
                }
                return;
            }
            "down" => next(rows, self.at, true),
            "up" => next(rows, self.at, false),
            "pagedown" => Some((now + PAGE).min(last)).filter(|n| rows[*n].on).or_else(|| next(rows, None, false)),
            "pageup" => Some(now.saturating_sub(PAGE)).filter(|n| rows[*n].on).or_else(|| next(rows, None, true)),
            "home" => next(rows, None, true),
            "end" => next(rows, None, false),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.scroll.scroll_to_item(to + 1);
            self.mark(to, cx);
        }
    }
}

impl Drop for List {
    fn drop(&mut self) {
        rf_glass::detach(self.hwnd);
        rf_glass::exclude_from_capture(self.hwnd, false);
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::now(window, true);
        let (top, moves) = self.glide.aim(capsule_top(&self.options, self.at.unwrap_or(0)), Instant::now(), liquid::animations());
        let capsule = div().absolute().left_0().right_0().top(px(top)).h(px(CAPSULE)).rounded_full().bg(if self.dark { white(0.12) } else { black(0.06) }).when(self.at.is_none(), |d| d.invisible());
        // (room for ticks only where there are some)
        let ticks = self.now.is_some() || self.options.iter().any(|o| o.tick);
        let rows = self.options.iter().enumerate().map(|(i, o)| {
            let row = h_flex()
                .id(("option", i))
                .h(px(ROW))
                .flex_shrink_0()
                .px_3()
                .items_center()
                .text_sm()
                .map(|d| if o.on { d.cursor_pointer() } else { d.text_color(p.text_tertiary) })
                .when(ticks, |d| d.child(div().w(px(22.)).flex_shrink_0().when(o.tick || self.now == Some(i), |d| d.child(icon("check").size(px(14.)).text_color(p.text)))))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(o.text.clone()))
                .when(o.more, |d| d.child(icon("chevron-right").size(px(14.)).flex_shrink_0().text_color(p.text_secondary)))
                .on_hover(cx.listener(move |l, on: &bool, _, cx| {
                    if *on && l.at != Some(i) && l.options[i].on {
                        l.mark(i, cx);
                    }
                }))
                .on_click(cx.listener(move |l, _, _, cx| l.choose(i, cx)));
            let line = o.line.then(|| div().h(px(LINE)).flex_shrink_0().py(px((LINE - 1.) / 2.)).child(div().h(px(1.)).bg(if self.dark { white(0.12) } else { black(0.12) })));
            v_flex().flex_shrink_0().children(line).child(row)
        });
        let list = v_flex().id("options").relative().flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(capsule).children(rows);
        // over the glass only a wash; without it a dense panel, never see-through on nothing
        let fill: Hsla = match (self.dark, self.plain) {
            (true, false) => black(0.28),
            (false, false) => white(0.45),
            (true, true) => rgb(0x1C1C1E).into(),
            (false, true) => rgb(0xF5F5F7).into(),
        };
        v_flex()
            .relative()
            .size_full()
            .px(px(PAD.0))
            .py(px(PAD.1))
            .bg(fill)
            .font_family(gpui_kit::component::theme::Theme::global(cx).font_family.clone())
            .text_color(p.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|l, e, _, cx| l.key(e, cx)))
            .child(liquid::next_frame(moves))
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, capsule_top, next, place};
    use gpui_kit::{Bounds, Pixels, point, px, size};

    fn b(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn keys_leave_out_what_cannot_be_chosen() {
        let mut rows: Vec<Row> = ["a", "b", "c"].map(|t| Row::from(t.to_string())).into();
        (rows[1].on, rows[2].line) = (false, true);
        assert_eq!([next(&rows, None, true), next(&rows, Some(0), true), next(&rows, Some(2), true)], [Some(0), Some(2), Some(0)]);
        assert_eq!([next(&rows, None, false), next(&rows, Some(2), false), next(&rows, Some(0), false)], [Some(2), Some(0), Some(2)]);
        // (the line pushes the third row down)
        assert_eq!(capsule_top(&rows, 2) - capsule_top(&rows, 0), 77.);
        rows.iter_mut().for_each(|r| r.on = false);
        assert_eq!(next(&rows, None, true), None);
    }

    #[test]
    fn a_list_stays_on_its_display() {
        let display = b(-1920., 0., 1920., 1080.);
        assert_eq!(place(b(-500., 100., 180., 32.), 180., 200., display), point(px(-500.), px(136.)));
        // no room below: above
        assert_eq!(place(b(-500., 1000., 180., 32.), 180., 200., display), point(px(-500.), px(796.)));
        // no room to the left
        assert_eq!(place(b(-1900., 100., 180., 32.), 400., 200., display).x, px(-1912.));
    }
}

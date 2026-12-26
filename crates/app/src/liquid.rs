//! The controls over glass, after rustyfiles' "liquid" look (MIT, Copyright its authors; numbers and motion are its own): a switch and
//! a slider whose thumb turns into a glass lens while it is held, and the lens behind the selected entry.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_glass::LensSpec;
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};

use crate::glass::hwnd_of;
use crate::theme::Palette;

pub fn white(a: f32) -> Hsla {
    hsla(0., 0., 1., a)
}

pub fn black(a: f32) -> Hsla {
    hsla(0., 0., 0., a)
}

/// Windows' "Animation effects".
pub fn animations() -> bool {
    let mut on = windows_core::BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    on.as_bool()
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Something that moves from one place to another and can be sent elsewhere on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: f32,
    to: f32,
    since: Option<Instant>,
    time: Duration,
}

impl Glide {
    pub fn at(to: f32, ms: u64) -> Self {
        Glide { from: to, to, since: None, time: Duration::from_millis(ms) }
    }

    fn pos(&self, now: Instant) -> f32 {
        match self.since.map(|s| now.saturating_duration_since(s)) {
            Some(d) if d < self.time => self.from + (self.to - self.from) * ease_out(d.as_secs_f32() / self.time.as_secs_f32()),
            _ => self.to,
        }
    }

    /// Sends it to `to`; where it is now, and whether it still moves.
    pub fn aim(&mut self, to: f32, now: Instant, animate: bool) -> (f32, bool) {
        if (to - self.to).abs() > 0.01 {
            (self.from, self.to, self.since) = (self.pos(now), to, animate.then_some(now));
        }
        let moves = self.since.is_some_and(|s| now.saturating_duration_since(s) < self.time);
        (self.pos(now), moves)
    }
}

/// Asks for another frame while something moves.
pub fn next_frame(moves: bool) -> impl IntoElement {
    let ask = move |_: Bounds<Pixels>, w: &mut Window, _: &mut App| {
        if moves {
            w.request_animation_frame();
        }
    };
    canvas(ask, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

/// A box in a control: x, y, w, h.
type Box4 = [f32; 4];

fn grown([x, y, w, h]: Box4, to_w: f32, to_h: f32) -> Box4 {
    [x - (to_w - w) / 2., y - (to_h - h) / 2., to_w, to_h]
}

fn shadow(y: f32, blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(y), black(alpha)).blur_radius(px(blur))]
}

/// The knob of a switch or slider: white at rest, a lens with a bright rim while it is held (`held`: it is being dragged).
fn thumb(id: ElementId, group: SharedString, rest: Box4, lens: Box4, held: bool, enabled: bool) -> impl IntoElement {
    let put = |s: &mut StyleRefinement, [x, y, w, h]: Box4| {
        *s = std::mem::take(s).left(px(x)).top(px(y)).w(px(w)).h(px(h));
    };
    let as_lens = move |mut s: StyleRefinement| {
        put(&mut s, lens);
        s = s.bg(white(0.55)).border_1().border_color(white(0.9));
        s.box_shadow = Some(shadow(3., 10., 0.28));
        s
    };
    let mut d = div().id(id).absolute().rounded_full().bg(if enabled { white(1.) } else { rgb(0xC8C8C8).into() });
    put(d.style(), rest);
    d.style().box_shadow = Some(shadow(1., 2., 0.18));
    if held {
        let s = as_lens(std::mem::take(d.style()));
        *d.style() = s;
    }
    d.when(enabled, |d| d.group_active(group, as_lens))
}

// ------------------------------------------------------------ the switch

const SW: (f32, f32) = (46., 20.);
const SW_THUMB: (f32, f32) = (SW.0 * 0.58, SW.1 * 0.9);

/// `at`: 0 off, 1 on.
fn switch_thumb(at: f32) -> Box4 {
    [1. + at.clamp(0., 1.) * (SW.0 - 2. - SW_THUMB.0), (SW.1 - SW_THUMB.1) / 2., SW_THUMB.0, SW_THUMB.1]
}

/// Where each switch's knob is, and when it was last on the screen: one that comes back does not slide.
static SWITCHES: LazyLock<Mutex<HashMap<String, (Glide, Instant)>>> = LazyLock::new(Mutex::default);

pub fn switch(id: ElementId, p: &Palette, on: bool, enabled: bool, flip: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let now = Instant::now();
    let to = if on { 1. } else { 0. };
    let (at, moves) = {
        let mut all = lock(&SWITCHES);
        all.retain(|_, s| now.saturating_duration_since(s.1) < Duration::from_secs(4));
        let s = all.entry(id.to_string()).or_insert((Glide::at(to, 180), now));
        s.1 = now;
        s.0.aim(to, now, animations())
    };
    let group: SharedString = format!("switch-{id}").into();
    let rest = switch_thumb(at);
    let knob = thumb((id.clone(), "thumb").into(), group.clone(), rest, grown(rest, rest[2] * 1.3, rest[3] * 1.3), false, enabled);
    div()
        .id(id)
        .group(group)
        .relative()
        .flex_shrink_0()
        .w(px(SW.0))
        .h(px(SW.1))
        .rounded_full()
        .bg(if on { p.accent } else { p.track() })
        .child(next_frame(moves))
        .child(knob)
        .when(enabled, |d| d.cursor_pointer().tab_index(0).on_click(move |_, w, cx| flip(w, cx)))
        .into_any_element()
}

// ------------------------------------------------------------ the slider's thumb

pub const SL_THUMB: f32 = 22.;

/// In a lane as wide as the thumb's way, 24 high; `at` 0 to 1.
pub fn slider_thumb(id: &SharedString, group: SharedString, at: f32, held: bool, enabled: bool) -> impl IntoElement {
    let rest = [0., 5., SL_THUMB, 14.];
    div()
        .absolute()
        .top_0()
        .left_0()
        .right(px(SL_THUMB))
        .h(px(24.))
        .child(div().absolute().top_0().left(relative(at)).w(px(SL_THUMB)).h(px(24.)).child(thumb((ElementId::from(id.clone()), "thumb").into(), group, rest, grown(rest, 34., 22.), held, enabled)))
}

// ------------------------------------------------------------ the lens behind the selected entry

/// A lens is at most this round.
pub const LENS_RADIUS: f32 = 14.;
/// The engine draws the lens a frame or two after the scene. While its entry moves (scrolling, resizing) it would trail behind, so the
/// entry paints a plain stand-in until it has stood still this long.
const SETTLE: Duration = Duration::from_millis(140);
const OVERLAP: Duration = Duration::from_millis(70);
/// The way to a newly selected entry: what moves meanwhile belongs to it.
const SLIDE: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Rest,
    Moving,
    Settling,
}

#[derive(Clone, Copy)]
struct Track {
    key: u64,
    rect: Box4,
    clip: Box4,
    moved: Option<Instant>,
    since: Instant,
}

static TRACK: Mutex<Option<Track>> = Mutex::new(None);

fn phase(moved: Option<Instant>, now: Instant) -> Phase {
    match moved.map(|t| now.saturating_duration_since(t)) {
        Some(d) if d < SETTLE => Phase::Moving,
        Some(d) if d < SETTLE + OVERLAP => Phase::Settling,
        _ => Phase::Rest,
    }
}

fn note(track: &mut Option<Track>, key: u64, rect: Box4, clip: Box4, now: Instant) -> Phase {
    let near = |a: Box4, b: Box4| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.05);
    let (moved, since) = match track {
        Some(t) if t.key == key => {
            let still = near(t.rect, rect) && near(t.clip, clip) || now.saturating_duration_since(t.since) < SLIDE;
            (if still { t.moved } else { Some(now) }, t.since)
        }
        _ => (None, now),
    };
    *track = Some(Track { key, rect, clip, moved, since });
    phase(moved, now)
}

/// For the selected entry, filling it: puts the lens there.
pub fn lens(key: u64, dark: bool) -> impl IntoElement {
    let stand_in = phase(lock(&TRACK).and_then(|t| t.moved), Instant::now()) != Phase::Rest;
    let (fill, edge) = if dark { (0.085, 0.20) } else { (0.55, 0.60) };
    let probe = canvas(
        move |b, window, _| {
            let four = |b: Bounds<Pixels>| [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)];
            let (rect, clip) = (four(b), four(window.content_mask().bounds));
            let phase = note(&mut lock(&TRACK), key, rect, clip, Instant::now());
            let k = window.scale_factor();
            let spec = LensSpec { key, rect: rect.map(|v| v * k), clip: clip.map(|v| v * k), radius: (rect[3] / 2.).min(LENS_RADIUS) * k };
            rf_glass::set_lens(hwnd_of(window), 0, (phase != Phase::Moving).then_some(spec), phase == Phase::Rest && animations());
            if phase != Phase::Rest {
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    );
    let fill_all = |d: Div| d.absolute().top_0().left_0().size_full();
    fill_all(div())
        .when(stand_in, |d| d.child(fill_all(div()).rounded(px(LENS_RADIUS)).bg(white(fill)).border_1().border_color(white(edge))))
        .child(probe.absolute().top_0().left_0().size_full())
}

/// The window shows no glass (any more).
pub fn no_lens(hwnd: isize) {
    if lock(&TRACK).take().is_some() {
        rf_glass::set_lens(hwnd, 0, None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{Box4, Duration, Glide, Instant, Phase, SETTLE, SLIDE, SW, grown, note, switch_thumb};

    #[test]
    fn the_knob_stays_in_its_track_and_grows_about_its_middle() {
        let (off, on) = (switch_thumb(0.), switch_thumb(1.));
        assert!((off[0] - 1.).abs() < 0.01 && (on[0] + on[2] - (SW.0 - 1.)).abs() < 0.01);
        let g = grown(on, on[2] * 1.3, on[3] * 1.3);
        assert!((g[0] + g[2] / 2. - on[0] - on[2] / 2.).abs() < 0.01);
    }

    #[test]
    fn a_glide_can_turn_round() {
        let t = Instant::now();
        let mut g = Glide::at(0., 100);
        assert_eq!(g.aim(1., t, true), (0., true));
        let (mid, moves) = g.aim(0., t + Duration::from_millis(50), true);
        assert!(mid > 0.5 && mid < 1. && moves);
        assert_eq!(g.aim(0., t + Duration::from_millis(200), true), (0., false));
        assert_eq!(g.aim(1., t, false), (1., false));
    }

    #[test]
    fn the_lens_leaves_a_moving_entry_and_comes_back() {
        const R: Box4 = [0., 100., 200., 36.];
        const C: Box4 = [0., 0., 200., 500.];
        let t = Instant::now();
        let mut k = None;
        assert_eq!(note(&mut k, 1, R, C, t), Phase::Rest);
        // another entry: the lens slides, nothing moved
        assert_eq!(note(&mut k, 2, [0., 140., 200., 36.], C, t), Phase::Rest);
        // scrolled
        let s = t + SLIDE;
        assert_eq!(note(&mut k, 2, [0., 120., 200., 36.], C, s), Phase::Moving);
        assert_eq!(note(&mut k, 2, [0., 120., 200., 36.], C, s + SETTLE), Phase::Settling);
        assert_eq!(note(&mut k, 2, [0., 120., 200., 36.], C, s + SETTLE * 2), Phase::Rest);
    }
}

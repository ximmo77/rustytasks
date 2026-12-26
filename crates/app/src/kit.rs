//! The controls and rows of the pages, in rustyfiles' look: switches, sliders, fields, cards.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::liquid;
use crate::prefs::tr;
use crate::theme::{self, Palette};

pub fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

pub fn switch(id: impl Into<ElementId>, p: &Palette, on: bool, enabled: bool, flip: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let track = if p.liquid {
        liquid::switch(id.into(), p, on, enabled, flip)
    } else {
        h_flex()
            .id(id)
            .w(px(40.))
            .h(px(20.))
            .px(px(3.))
            .items_center()
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .border_color(if on { p.accent } else { p.text_secondary })
            .when(on, |d| d.bg(p.accent).justify_end())
            .child(div().size(px(12.)).rounded_full().bg(if on { p.accent_text } else { p.text_secondary }))
            .when(enabled, |d| d.cursor_pointer().tab_index(0).on_click(move |_, w, cx| flip(w, cx)))
            .into_any_element()
    };
    h_flex()
        .gap_3()
        .items_center()
        .when(!enabled, |d| d.opacity(0.5))
        .child(div().text_sm().text_color(p.text_secondary).child(if on { tr("On", "Ein") } else { tr("Off", "Aus") }))
        .child(track)
        .into_any_element()
}

/// The place of an element of the last paint, for a list that opens under it.
pub type Place = Rc<Cell<Bounds<Pixels>>>;

pub fn field(id: impl Into<ElementId>, p: &Palette, label: &str, enabled: bool, open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> AnyElement {
    field_from(180., id, p, label, enabled, open)
}

/// The same with another least width.
pub fn field_from(least: f32, id: impl Into<ElementId>, p: &Palette, label: &str, enabled: bool, open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> AnyElement {
    let at: Place = Rc::default();
    let seen = at.clone();
    h_flex()
        .id(id)
        .relative()
        .h(px(32.))
        .min_w(px(least))
        .max_w(px(320.))
        .gap_2()
        .items_center()
        .text_sm()
        .bg(p.field())
        .map(|d| if p.liquid { d.px(px(14.)).rounded_full() } else { d.px_3().rounded(theme::RADIUS_SM).border_1().border_color(p.border) })
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label.to_string()))
        .child(icon("chevron-down").size(px(14.)).text_color(p.text_secondary))
        .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
        .map(|d| match enabled {
            true => d.cursor_pointer().tab_index(0).hover(|s| s.bg(p.field_hover())).on_click(move |_, w, cx| open(at.get(), w, cx)),
            false => d.opacity(0.5),
        })
        .into_any_element()
}

pub fn button(id: impl Into<ElementId>, p: &Palette, glyph: Option<&str>, label: &str, run: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    h_flex()
        .id(id)
        .h(px(32.))
        .px(px(14.))
        .gap_2()
        .items_center()
        .flex_shrink_0()
        .text_sm()
        .bg(p.field())
        .map(|d| if p.liquid { d.rounded_full() } else { d.rounded(theme::RADIUS_SM).border_1().border_color(p.border) })
        .cursor_pointer()
        .tab_index(0)
        .hover(|s| s.bg(p.field_hover()))
        .active(|s| s.opacity(0.8))
        .children(glyph.map(|g| icon(g).size(px(14.)).text_color(p.text_secondary)))
        .child(label.to_string())
        .on_click(move |_, w, cx| run(w, cx))
        .into_any_element()
}

#[derive(Clone)]
struct Drag(SharedString);

struct Ghost;
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

const SLIDER_W: f32 = 220.;
const THUMB: f32 = 18.;

thread_local! {
    /// The slider that is being dragged: its thumb stays a lens (the toolkit forgets the press when a drag begins).
    static DRAGGED: RefCell<Option<SharedString>> = const { RefCell::new(None) };
}

pub struct Slide {
    pub min: f64,
    pub max: f64,
    pub value: f64,
    pub enabled: bool,
}

/// The step under the pointer: whole numbers from `min` to `max`.
fn slide_at(x: f32, left: f32, width: f32, thumb: f32, min: f64, max: f64) -> f64 {
    let t = ((x - left - thumb / 2.) / (width - thumb).max(1.)).clamp(0., 1.) as f64;
    (min + t * (max - min)).round()
}

fn slide_key(key: &str, s: &Slide) -> Option<f64> {
    let big = ((s.max - s.min) / 10.).round().max(1.);
    let v = match key {
        "left" | "down" => s.value - 1.,
        "right" | "up" => s.value + 1.,
        "pagedown" => s.value - big,
        "pageup" => s.value + big,
        "home" => s.min,
        "end" => s.max,
        _ => return None,
    };
    Some(v.clamp(s.min, s.max))
}

fn is_dragged(id: &SharedString) -> bool {
    DRAGGED.with(|d| d.borrow().as_ref() == Some(id))
}

/// `moved(value, done)`: `done` when the pointer is let go (then the value is written).
pub fn slider(id: SharedString, p: &Palette, s: Slide, moved: impl Fn(f64, bool, &mut Window, &mut App) + 'static) -> AnyElement {
    let moved = Rc::new(moved);
    let at: Place = Rc::default();
    let frac = (((s.value - s.min) / (s.max - s.min)).clamp(0., 1.)) as f32;
    let (min, max) = (s.min, s.max);
    let thumb = if p.liquid { liquid::SL_THUMB } else { THUMB };
    let group: SharedString = format!("slider-{id}").into();
    let dragged = is_dragged(&id);
    let value = div().text_sm().min_w(px(36.)).text_right().text_color(p.text_secondary).child(format!("{}", s.value.round()));
    let track = div()
        .id(id.clone())
        .group(group.clone())
        .relative()
        .w(px(SLIDER_W))
        .h(px(24.))
        .flex_shrink_0()
        .child({
            let at = at.clone();
            canvas(move |b, _, _| at.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
        })
        .child(
            div()
                .absolute()
                .left(px(thumb / 2.))
                .right(px(thumb / 2.))
                .top(px(10.))
                .h(px(4.))
                .rounded_full()
                .bg(p.track())
                .child(div().h_full().rounded_full().bg(p.accent).w(relative(frac))),
        )
        .map(|d| match p.liquid {
            true => d.child(liquid::slider_thumb(&id, group, frac, dragged, s.enabled)),
            false => d.child(div().absolute().top(px(3.)).left_0().right(px(THUMB)).h(px(THUMB)).child(
                div().absolute().top_0().left(relative(frac)).size(px(THUMB)).rounded_full().bg(p.card_bg).border_1().border_color(p.border).child(div().m(px(4.)).size(px(8.)).rounded_full().bg(p.accent)),
            )),
        });
    let track = if s.enabled {
        let (at_down, at_drag, at_up, at_out) = (at.clone(), at.clone(), at.clone(), at);
        let (down, drag, up, out, key) = (moved.clone(), moved.clone(), moved.clone(), moved.clone(), moved);
        let pick = move |b: Bounds<Pixels>, x: Pixels| slide_at(f32::from(x), f32::from(b.left()), f32::from(b.size.width), thumb, min, max);
        // the pointer went down on this one: only then letting go elsewhere ends its move
        let held = Rc::new(Cell::new(false));
        let (held_down, held_up, held_out) = (held.clone(), held.clone(), held);
        let mine = id.clone();
        track
            .cursor_pointer()
            .tab_index(0)
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                held_down.set(true);
                down(pick(at_down.get(), e.position.x), false, w, cx);
                cx.stop_propagation();
            })
            .on_drag(Drag(id), |_, _, _, cx| cx.new(|_| Ghost))
            .on_drag_move(move |e: &DragMoveEvent<Drag>, w, cx| {
                if e.drag(cx).0 == mine {
                    DRAGGED.with(|d| *d.borrow_mut() = Some(mine.clone()));
                    drag(pick(at_drag.get(), e.event.position.x), false, w, cx);
                }
            })
            .on_mouse_up(MouseButton::Left, move |e, w, cx| {
                held_up.set(false);
                DRAGGED.take();
                up(pick(at_up.get(), e.position.x), true, w, cx);
            })
            .on_mouse_up_out(MouseButton::Left, move |e, w, cx| {
                if held_out.replace(false) || cx.has_active_drag() {
                    DRAGGED.take();
                    out(pick(at_out.get(), e.position.x), true, w, cx);
                }
            })
            .on_key_down(move |e, w, cx| {
                if let Some(v) = slide_key(&e.keystroke.key, &s) {
                    key(v, true, w, cx);
                    cx.stop_propagation();
                }
            })
    } else {
        track.opacity(0.5)
    };
    h_flex().gap_3().items_center().child(value).child(track).into_any_element()
}

pub fn shell(p: &Palette) -> Div {
    v_flex().w_full().rounded(theme::RADIUS).bg(p.hover).border_1().border_color(p.border)
}

/// Picture, words and control of a setting; the control goes under the words when there is no room beside them.
pub fn row(p: &Palette, glyph: Option<&str>, title: &str, sub: Option<&str>, control: Option<AnyElement>) -> Div {
    h_flex()
        .w_full()
        .min_h(px(if glyph.is_some() { 60. } else { 48. }))
        .px_4()
        .py_2()
        .gap_x_4()
        .gap_y_2()
        .items_center()
        .flex_wrap()
        .child(
            h_flex().flex_1().min_w(px(200.)).gap_4().items_center().children(glyph.map(|g| icon(g).size(px(18.)).flex_shrink_0().text_color(p.text))).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_sm().whitespace_normal().child(title.to_string()))
                    .children(sub.map(|s| div().text_xs().whitespace_normal().text_color(p.text_secondary).child(s.to_string()))),
            ),
        )
        .children(control.map(|c| h_flex().flex_shrink_0().max_w_full().ml_auto().child(c)))
}

pub fn section(p: &Palette, title: &str) -> AnyElement {
    div().pt_4().pb_1().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.to_string()).into_any_element()
}

/// A quiet line of words between the cards.
pub fn note(p: &Palette, glyph: &str, text: &str, color: Hsla) -> AnyElement {
    h_flex()
        .w_full()
        .px_4()
        .py_2()
        .gap_3()
        .rounded(theme::RADIUS)
        .bg(p.hover)
        .child(icon(glyph).size(px(16.)).flex_shrink_0().text_color(color))
        .child(div().flex_1().min_w_0().text_xs().whitespace_normal().text_color(p.text_secondary).child(text.to_string()))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // (not all of it: gpui has a `test` of its own)
    use super::{Slide, slide_at, slide_key};

    #[test]
    fn slider_ends_and_middle() {
        assert_eq!(slide_at(0., 0., 220., 18., 1., 11.), 1.);
        assert_eq!(slide_at(400., 0., 220., 18., 1., 11.), 11.);
        assert_eq!(slide_at(110., 0., 220., 22., 0., 100.), 50.);
    }

    #[test]
    fn slider_keys() {
        let s = Slide { min: 0., max: 100., value: 99., enabled: true };
        assert_eq!(slide_key("pageup", &s), Some(100.));
        assert_eq!(slide_key("left", &s), Some(98.));
        assert_eq!(slide_key("a", &s), None);
    }
}

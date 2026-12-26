//! The curves of the Performance page: a minute, newest on the right.

use gpui_kit::component::h_flex;
use gpui_kit::*;

use crate::theme::Palette;

pub const POINTS: usize = 61;

/// Where the points lie, from 0 to 1 in both directions, y downwards.
fn places(values: &[f32], top: f32) -> Vec<(f32, f32)> {
    let n = values.len().min(POINTS);
    values[values.len() - n..].iter().enumerate().map(|(i, v)| (1. - (n - 1 - i) as f32 / (POINTS - 1) as f32, 1. - (v / top.max(f32::MIN_POSITIVE)).clamp(0., 1.))).collect()
}

/// The next round number at or above: 1, 2, 5, 10, 20 ...
pub fn round_up(v: f32) -> f32 {
    if v <= 0. {
        return 1.;
    }
    let ten = 10f32.powf(v.log10().floor());
    [1., 2., 5., 10.].into_iter().map(|s| s * ten).find(|s| *s >= v * 0.9999).unwrap_or(v)
}

pub struct Curve {
    pub values: Vec<f32>,
    pub thin: bool,
}

/// `top`: the value at the upper edge. `grid`: with lines behind it.
pub fn graph(p: &Palette, color: Hsla, top: f32, grid: bool, curves: Vec<Curve>) -> impl IntoElement {
    let line = color.opacity(if p.dark { 0.22 } else { 0.28 });
    h_flex().size_full().overflow_hidden().rounded(px(if grid { 6. } else { 3. })).border_1().border_color(color.opacity(0.7)).bg(color.opacity(0.05)).child(
        canvas(
            |_, _, _| {},
            move |b, _, w, _| {
                let at = |(x, y): (f32, f32)| point(b.left() + b.size.width * x, b.top() + b.size.height * y);
                if grid {
                    for i in 1..10 {
                        let y = b.top() + b.size.height * (i as f32 / 10.);
                        w.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.))), line));
                    }
                    for i in 1..20 {
                        let x = b.left() + b.size.width * (i as f32 / 20.);
                        w.paint_quad(fill(Bounds::new(point(x, b.top()), size(px(1.), b.size.height)), line));
                    }
                }
                for c in curves {
                    let pts = places(&c.values, top);
                    if pts.len() < 2 {
                        continue;
                    }
                    if !c.thin {
                        let mut f = PathBuilder::fill();
                        f.move_to(at((pts[0].0, 1.)));
                        pts.iter().for_each(|p| f.line_to(at(*p)));
                        f.line_to(at((1., 1.)));
                        f.close();
                        if let Ok(f) = f.build() {
                            w.paint_path(f, color.opacity(0.22));
                        }
                    }
                    let mut l = PathBuilder::stroke(px(1.3));
                    if c.thin {
                        l = l.dash_array(&[px(4.), px(3.)]);
                    }
                    l.move_to(at(pts[0]));
                    pts[1..].iter().for_each(|p| l.line_to(at(*p)));
                    if let Ok(l) = l.build() {
                        w.paint_path(l, color);
                    }
                }
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::{POINTS, places, round_up};

    #[test]
    fn newest_is_right() {
        let p = places(&[0., 50., 100.], 100.);
        assert_eq!((p[2], p[1].1, p[0].1), ((1., 0.), 0.5, 1.));
        assert_eq!(places(&vec![1.; 200], 1.).len(), POINTS);
        assert!(places(&[], 1.).is_empty());
    }

    #[test]
    fn round_tops() {
        assert_eq!([0., 3., 10., 11., 700.].map(round_up), [1., 5., 10., 20., 1000.]);
    }
}

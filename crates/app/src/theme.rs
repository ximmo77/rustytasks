//! Colours and measures, after rustyfiles' palette (MIT, Copyright its authors): Fluent surfaces, soft corners.

use gpui_kit::*;

use crate::prefs::{self, Material, Tone};

pub const RADIUS: Pixels = px(8.);
pub const RADIUS_SM: Pixels = px(6.);

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub window_bg: Hsla,
    pub content_bg: Hsla,
    pub card_bg: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selection: Hsla,
    pub danger: Hsla,
    /// The window shows glass: controls are capsules without borders.
    pub liquid: bool,
}

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

fn hexa(c: u32, a: f32) -> Hsla {
    Hsla { a, ..hex(c) }
}

/// Windows' accent: the shade for dark surfaces (`light2`) or for light ones (`dark1`).
fn accent(dark: bool) -> Option<u32> {
    let k = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent").ok()?;
    let raw = k.get_value("AccentPalette").ok()?;
    let c = raw.get(if dark { 4..7 } else { 16..19 })?;
    Some((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
}

pub fn material(m: Material) -> WindowBackgroundAppearance {
    match m {
        // (glass starts over Mica and turns see-through with its first frame)
        Material::Glass | Material::Mica => WindowBackgroundAppearance::MicaBackdrop,
        Material::MicaAlt => WindowBackgroundAppearance::MicaAltBackdrop,
        Material::Solid => WindowBackgroundAppearance::Opaque,
    }
}

impl Palette {
    fn light() -> Self {
        Self {
            dark: false,
            window_bg: hexa(0xF3F3F3, 0.30),
            content_bg: hexa(0xFFFFFF, 0.50),
            card_bg: hex(0xF9F9F9),
            border: hexa(0x000000, 0.07),
            divider: hexa(0x000000, 0.07),
            text: hexa(0x000000, 0.90),
            text_secondary: hexa(0x000000, 0.62),
            text_tertiary: hexa(0x000000, 0.45),
            accent: hex(accent(false).unwrap_or(0x005FB8)),
            accent_text: hex(0xFFFFFF),
            hover: hexa(0x000000, 0.04),
            pressed: hexa(0x000000, 0.07),
            selection: hexa(0x000000, 0.06),
            danger: hex(0xC42B1C),
            liquid: false,
        }
    }

    fn dark() -> Self {
        Self {
            dark: true,
            window_bg: hexa(0x202020, 0.40),
            content_bg: hexa(0x141414, 0.45),
            card_bg: hex(0x2C2C2C),
            border: hexa(0xFFFFFF, 0.08),
            divider: hexa(0xFFFFFF, 0.07),
            text: hexa(0xFFFFFF, 0.94),
            text_secondary: hexa(0xFFFFFF, 0.70),
            text_tertiary: hexa(0xFFFFFF, 0.46),
            accent: hex(accent(true).unwrap_or(0x60CDFF)),
            accent_text: hexa(0x000000, 0.90),
            hover: hexa(0xFFFFFF, 0.06),
            pressed: hexa(0xFFFFFF, 0.10),
            selection: hexa(0xFFFFFF, 0.085),
            danger: hex(0xFF99A4),
            liquid: false,
        }
    }

    fn black() -> Self {
        Self {
            window_bg: hex(0),
            content_bg: hex(0),
            card_bg: hex(0x0A0A0A),
            border: hexa(0xFFFFFF, 0.14),
            divider: hexa(0xFFFFFF, 0.12),
            text: hex(0xFFFFFF),
            text_secondary: hexa(0xFFFFFF, 0.72),
            text_tertiary: hexa(0xFFFFFF, 0.50),
            hover: hexa(0xFFFFFF, 0.08),
            pressed: hexa(0xFFFFFF, 0.12),
            selection: hexa(0xFFFFFF, 0.11),
            ..Self::dark()
        }
    }

    /// `glass`: the window's glass is on the screen now.
    pub fn now(window: &Window, glass: bool) -> Self {
        let set = prefs::get();
        if set.tone == Tone::Black {
            return Self::black();
        }
        let mut p = if prefs::is_dark(window.appearance()) { Self::dark() } else { Self::light() };
        if set.material == Material::Solid {
            p.window_bg = hex(if p.dark { 0x202020 } else { 0xF3F3F3 });
        }
        if glass {
            p.liquid = true;
            (p.window_bg.a, p.content_bg.a) = washes(p.dark, set.surface);
        }
        p
    }

    /// The fill of a field or button over glass.
    pub fn field(&self) -> Hsla {
        if self.liquid { hexa(if self.dark { 0xFFFFFF } else { 0x000000 }, if self.dark { 0.10 } else { 0.06 }) } else { self.hover }
    }

    /// The same under the pointer.
    pub fn field_hover(&self) -> Hsla {
        if self.liquid { hexa(if self.dark { 0xFFFFFF } else { 0x000000 }, if self.dark { 0.15 } else { 0.10 }) } else { self.pressed }
    }

    /// The empty part of a slider, a switch that is off.
    pub fn track(&self) -> Hsla {
        hexa(if self.dark { 0xFFFFFF } else { 0x000000 }, 0.16)
    }
}

/// The veil over the glass for the surface value: 0 none, 50 the usual one, 100 as strong as over Mica (rustyfiles' `glass_washes`).
fn washes(dark: bool, surface: u8) -> (f32, f32) {
    let ((w50, c50), (w100, c100)) = if dark { ((0.18, 0.22), (0.40, 0.45)) } else { ((0.20, 0.35), (0.30, 0.50)) };
    let v = f32::from(surface.min(100)) / 50.;
    let at = |mid: f32, end: f32| if v <= 1. { mid * v } else { mid + (end - mid) * (v - 1.) };
    (at(w50, w100), at(c50, c100))
}

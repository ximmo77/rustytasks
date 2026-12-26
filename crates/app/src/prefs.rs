//! The app's own choices (its look, not Windows'), kept in %APPDATA%\RustyTasks\settings.json.

use std::path::PathBuf;
use std::sync::Mutex;

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, WindowAppearance};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tone {
    System,
    Light,
    Dark,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Material {
    Glass,
    Mica,
    MicaAlt,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    System,
    English,
    German,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub tone: Tone,
    pub material: Material,
    pub lang: Lang,
    pub frost: u8,
    pub tint: u8,
    pub refraction: u8,
    pub saturation: u8,
    pub surface: u8,
    /// The page the app begins with, by its place in the list.
    pub start: u8,
    /// Milliseconds between two looks; 0 pauses.
    pub speed: u16,
    pub on_top: bool,
    pub narrow: bool,
    /// (another name than at first: then Task Manager's file had wrongly switched it off)
    #[serde(rename = "in_groups")]
    pub grouped: bool,
    pub cores: bool,
    /// The columns of Details, one bit each.
    pub columns: u32,
    /// The columns of Processes.
    pub shown: crate::columns::Shown,
    /// The pages that are lists, in the order of `Page`.
    pub lays: [crate::columns::Lay; 7],
    /// The settings of Windows' Task Manager were taken over.
    pub taken: bool,
    /// The window as it was left: width and height, and whether it filled the screen.
    pub size: [u16; 2],
    pub maximized: bool,
    /// Opens the app, if the user wants that.
    pub keys: crate::keys::Keys,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { tone: Tone::System, material: Material::Glass, lang: Lang::System, frost: 52, tint: 50, refraction: 67, saturation: 62, surface: 50, start: 0, speed: 1000, on_top: false, narrow: false, grouped: true, cores: false, columns: crate::view::DETAILS_AT_FIRST, shown: Default::default(), lays: Default::default(), taken: false, size: [1120, 760], maximized: false, keys: Default::default() }
    }
}

static NOW: Mutex<Option<Prefs>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("RustyTasks").join("settings.json"))
}

pub fn get() -> Prefs {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    *now.get_or_insert_with(|| {
        let p: Prefs = file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        look(&p);
        p
    })
}

/// Changes a choice; `save` false while a slider is still moving.
pub fn update(save: bool, f: impl FnOnce(&mut Prefs)) {
    let mut p = get();
    f(&mut p);
    look(&p);
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    if save && let Some(f) = file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_vec_pretty(&p).unwrap_or_default());
    }
}

fn look(p: &Prefs) {
    rf_glass::set_look(rf_glass::LookParams { frost: p.frost as f32, tint: p.tint as f32, refraction: p.refraction as f32, saturation: p.saturation as f32 });
}

pub fn is_dark(system: WindowAppearance) -> bool {
    match get().tone {
        Tone::Light => false,
        Tone::Dark | Tone::Black => true,
        Tone::System => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
    }
}

/// Keeps the toolkit's own parts (text boxes, scroll bars, the caption buttons) in our light or dark.
pub fn apply_theme(cx: &mut App) {
    match get().tone {
        Tone::Light => Theme::change(ThemeMode::Light, None, cx),
        Tone::Dark | Tone::Black => Theme::change(ThemeMode::Dark, None, cx),
        Tone::System => Theme::sync_system_appearance(None, cx),
    }
    Theme::update(cx, |t| {
        t.background = gpui_kit::transparent_black();
        t.danger = gpui_kit::rgb(0xC42B1C).into();
        t.danger_active = gpui_kit::rgb(0xB3271A).into();
        t.danger_foreground = gpui_kit::white();
    });
}

pub fn german() -> bool {
    match get().lang {
        Lang::English => false,
        Lang::German => true,
        Lang::System => (unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF) == 0x07,
    }
}

/// The app's own words: English and German.
pub fn tr(en: &'static str, de: &'static str) -> &'static str {
    if german() { de } else { en }
}

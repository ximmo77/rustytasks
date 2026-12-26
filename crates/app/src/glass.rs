//! The window's glass: put on, watched, taken off. The engine works on a thread of its own and is asked how it is doing.

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rf_glass::GlassState;

use crate::prefs::{self, Material};
use crate::theme;
use crate::view::Main;

#[derive(Default)]
pub struct Glass {
    hwnd: isize,
    dark: bool,
    material: Option<Material>,
    turn: u32,
    pub shown: bool,
    pub failed: Option<String>,
}

pub fn hwnd_of(window: &Window) -> isize {
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

impl Glass {
    /// Brings the window's material in line with the choice; cheap when nothing changed.
    pub fn follow(main: &mut Main, window: &mut Window, cx: &mut Context<Main>) {
        let want = prefs::get().material;
        let dark = prefs::is_dark(window.appearance());
        let g = &mut main.glass;
        if g.hwnd != 0 && g.dark != dark {
            g.dark = dark;
            rf_glass::set_dark(g.hwnd, dark);
        }
        if g.material == Some(want) {
            return;
        }
        g.off();
        g.material = Some(want);
        g.failed = None;
        g.turn += 1;
        // (a see-through window keeps a policy the Mica calls do not clear: plain first)
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        window.set_background_appearance(theme::material(want));
        if want != Material::Glass {
            return;
        }
        let hwnd = hwnd_of(window);
        g.dark = dark;
        if hwnd == 0 || !rf_glass::attach(hwnd, dark) {
            g.failed = Some(match rf_glass::state(hwnd) {
                GlassState::Failed(why) => why,
                _ => "no window".into(),
            });
            return;
        }
        g.hwnd = hwnd;
        let turn = g.turn;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(shown) = this.read_with(cx, |m, _| m.glass.shown) else { break };
                cx.background_executor().timer(std::time::Duration::from_millis(if shown { 500 } else { 16 })).await;
                if !this.update_in(cx, |m, window, cx| m.glass.look(turn, window, cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn look(&mut self, turn: u32, window: &mut Window, cx: &mut Context<Main>) -> bool {
        if turn != self.turn || self.hwnd == 0 {
            return false;
        }
        match rf_glass::state(self.hwnd) {
            GlassState::Starting => true,
            GlassState::Running => {
                if !self.shown {
                    self.shown = true;
                    window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                    cx.notify();
                }
                true
            }
            GlassState::Off => {
                self.lost(None, window, cx);
                false
            }
            GlassState::Failed(why) => {
                self.lost(Some(why), window, cx);
                false
            }
        }
    }

    fn lost(&mut self, why: Option<String>, window: &mut Window, cx: &mut Context<Main>) {
        self.off();
        self.failed = why;
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
        cx.notify();
    }

    fn off(&mut self) {
        if self.hwnd != 0 {
            rf_glass::detach(self.hwnd);
        }
        self.hwnd = 0;
        self.shown = false;
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        self.off();
    }
}

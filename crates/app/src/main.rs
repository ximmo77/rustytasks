//! RustyTasks: Windows' Task Manager in a native Rust window. The look follows rustyfiles (MIT, see crates/glass/LICENSE).
#![windows_subsystem = "windows"]

mod feed;
mod glass;
mod graph;
mod groups;
mod columns;
mod keys;
mod kit;
mod liquid;
mod popup;
mod prefs;
mod replace;
mod sys;
mod theme;
mod view;
mod words;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

fn main() {
    let start = std::env::args().nth(1);
    if start.as_deref() == Some(replace::ARG) {
        return replace::run();
    }
    columns::first_start();
    replace::refresh();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        prefs::apply_theme(cx);
        let now = prefs::get();
        let least = size(px(560.), px(400.));
        let screen = cx.primary_display().map_or(size(px(1920.), px(1080.)), |d| d.bounds().size);
        let wanted = size(px(now.size[0] as f32), px(now.size[1] as f32)).min(&screen).max(&least);
        let bounds = Bounds::centered(None, wanted, cx);
        let options = WindowOptions {
            window_bounds: Some(if now.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
            window_min_size: Some(least),
            window_background: theme::material(prefs::get().material),
            ..TitleBar::window_options()
        };
        let made = cx.open_window_sync(options, move |window, cx| {
            window.set_window_title("RustyTasks");
            let view = cx.new(|cx| view::Main::new(start, window, cx));
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        });
        let Ok(main) = made else { return cx.quit() };
        // (a menu is a window too: it must not keep the program alive)
        cx.on_window_closed(move |cx, id| {
            if id == main.window_id() {
                prefs::update(true, |_| {});
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

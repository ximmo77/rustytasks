//! The settings of this program.

use super::*;

impl Main {
    fn pick(&self, p: &Palette, id: &'static str, options: Vec<String>, now: usize, cx: &mut Context<Self>, f: impl Fn(&mut prefs::Prefs, usize) + 'static) -> AnyElement {
        let (this, f) = (cx.entity(), Rc::new(f));
        kit::field(id, p, &options[now].clone(), true, move |b, w, cx| {
            let (this, f) = (this.clone(), f.clone());
            popup::open(b, options.clone(), Some(now), w, cx, move |n, _, cx| {
                prefs::update(true, |p| f(p, n));
                prefs::apply_theme(cx);
                this.update(cx, |m, cx| {
                    m.feed.now();
                    cx.notify();
                });
            });
        })
    }

    pub fn settings(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = prefs::get();
        let mut out: Vec<AnyElement> = Vec::new();
        let card = |glyph: &str, title: &str, sub: Option<&str>, c: AnyElement| kit::shell(p).child(kit::row(p, Some(glyph), title, sub, Some(c))).into_any_element();
        out.push(kit::section(p, tr("General", "Allgemein")));
        let pages = Page::ALL[..7].iter().map(|x| x.title().to_string()).collect();
        let c = self.pick(p, "start", pages, s.start.min(6) as usize, cx, |p, n| p.start = n as u8);
        out.push(card("house", tr("Default start page", "Standardstartseite"), Some(tr("The page the app opens with", "Die Seite, mit der die App öffnet")), c));
        const SPEEDS: [u16; 4] = [500, 1000, 4000, 0];
        let names = [tr("High", "Hoch"), "Normal", tr("Low", "Niedrig"), tr("Paused", "Angehalten")].map(str::to_string).to_vec();
        let c = self.pick(p, "speed", names, SPEEDS.iter().position(|x| *x == s.speed).unwrap_or(1), cx, |p, n| p.speed = SPEEDS[n]);
        out.push(card("gauge", tr("Real-time update speed", "Echtzeit-Aktualisierungsgeschwindigkeit"), Some(tr("How often the figures are read. F5 reads them at once", "Wie oft die Werte gelesen werden. F5 liest sie sofort")), c));
        let this = cx.entity();
        let c = kit::switch("on-top", p, s.on_top, true, move |_, cx| {
            prefs::update(true, |p| p.on_top = !p.on_top);
            this.update(cx, |_, cx| cx.notify());
        });
        out.push(card("pin", tr("Always on top", "Immer im Vordergrund"), None, c));

        out.push(kit::section(p, tr("Instead of Windows' Task Manager", "Statt des Windows-Task-Managers")));
        let on = replace::hotkey_on();
        let this = cx.entity();
        let c = kit::switch("hotkey", p, on, true, move |_, cx| {
            this.update(cx, |m, cx| {
                m.trouble = replace::set_hotkey(!on).err();
                cx.notify();
            })
        });
        let this = cx.entity();
        let change = kit::button("keys", p, Some("keyboard"), tr("Change keys", "Tasten ändern"), move |w, cx| this.update(cx, |m, cx| m.keys_dialog(w, cx)));
        let c = h_flex().gap_4().items_center().child(change).child(c).into_any_element();
        out.push(card("keyboard", &format!("{} {}", s.keys.name(), tr("opens RustyTasks", "öffnet RustyTasks")), Some(tr("A small helper of this program waits for these keys. Turning it off gives them back to Windows", "Ein kleiner Helfer dieses Programms wartet auf die Tasten. Ausgeschaltet gehören sie wieder Windows")), c));
        let this = cx.entity();
        let c = kit::button("take-over", p, Some("rotate-cw"), tr("Take over again", "Neu übernehmen"), move |_, cx| {
            this.update(cx, |m, cx| {
                m.trouble = columns::from_windows().err();
                cx.notify();
            })
        });
        out.push(card("list-tree", tr("Settings of Windows' Task Manager", "Einstellungen des Windows-Task-Managers"), Some(tr("Columns, sorting, grouping and percent values. This happens by itself at the first start", "Spalten, Sortierung, Gruppierung und Prozentwerte. Beim ersten Start passiert das von selbst")), c));
        let on = replace::in_start();
        let this = cx.entity();
        let c = kit::switch("in-start", p, on, true, move |_, cx| {
            this.update(cx, |m, cx| {
                m.trouble = replace::set_start(!on).err();
                cx.notify();
            })
        });
        out.push(card("app-window", tr("In the Start menu", "Im Startmenü"), None, c));
        if !self.admin {
            let this = cx.entity();
            let c = kit::button("admin", p, Some("shield"), tr("Restart as administrator", "Als Administrator neu starten"), move |_, cx| this.update(cx, |m, cx| m.as_admin(cx)));
            out.push(card("shield", tr("Administrator rights", "Administratorrechte"), Some(tr("Needed to end processes of Windows, to change services and to see the start-up impact", "Nötig, um Prozesse von Windows zu beenden, Dienste zu ändern und die Startauswirkungen zu sehen")), c));
        }

        out.push(kit::section(p, tr("Appearance", "Aussehen")));
        let tones = [tr("Like Windows", "Wie Windows"), tr("Light", "Hell"), tr("Dark", "Dunkel"), tr("Black", "Schwarz")].map(str::to_string).to_vec();
        const TONES: [Tone; 4] = [Tone::System, Tone::Light, Tone::Dark, Tone::Black];
        let c = self.pick(p, "tone", tones, TONES.iter().position(|t| *t == s.tone).unwrap_or(0), cx, |p, n| p.tone = TONES[n]);
        out.push(card("sun-moon", tr("App theme", "App-Design"), None, c));
        const MATERIALS: [Material; 4] = [Material::Glass, Material::Mica, Material::MicaAlt, Material::Solid];
        let names = [tr("Glass", "Glas"), "Mica", "Mica Alt", tr("Solid", "Einfarbig")].map(str::to_string).to_vec();
        let c = self.pick(p, "material", names, MATERIALS.iter().position(|t| *t == s.material).unwrap_or(0), cx, |p, n| p.material = MATERIALS[n]);
        out.push(card("blend", tr("Material", "Material"), self.glass.failed.as_deref(), c));
        if s.material == Material::Glass {
            type Dial = (&'static str, &'static str, u8, fn(&mut prefs::Prefs, u8));
            let dials: [Dial; 5] = [
                ("frost", tr("Frost", "Milchigkeit"), s.frost, |p, v| p.frost = v),
                ("tint", tr("Tint", "Tönung"), s.tint, |p, v| p.tint = v),
                ("refraction", tr("Refraction", "Lichtbrechung"), s.refraction, |p, v| p.refraction = v),
                ("saturation", tr("Saturation", "Sättigung"), s.saturation, |p, v| p.saturation = v),
                ("surface", tr("Surface", "Oberfläche"), s.surface, |p, v| p.surface = v),
            ];
            let rows = dials.into_iter().enumerate().map(|(i, (id, title, v, set))| {
                let this = cx.entity();
                let c = kit::slider(id.into(), p, Slide { min: 0., max: 100., value: v as f64, enabled: true }, move |v, done, _, cx| {
                    prefs::update(done, |p| set(p, v as u8));
                    this.update(cx, |_, cx| cx.notify());
                });
                div().when(i > 0, |d| d.border_t_1().border_color(p.divider)).child(kit::row(p, None, title, None, Some(c)))
            });
            out.push(kit::shell(p).children(rows).into_any_element());
        }
        const LANGS: [Lang; 3] = [Lang::System, Lang::English, Lang::German];
        let names = [tr("Like Windows", "Wie Windows"), "English", "Deutsch"].map(str::to_string).to_vec();
        let c = self.pick(p, "lang", names, LANGS.iter().position(|t| *t == s.lang).unwrap_or(0), cx, |p, n| p.lang = LANGS[n]);
        out.push(card("languages", tr("Language", "Sprache"), None, c));
        out.push(kit::note(p, "info", concat!("RustyTasks ", env!("CARGO_PKG_VERSION"), " · MIT · HyperGlass & look: rustyfiles (MIT)"), p.text_secondary));
        div()
            .relative()
            .size_full()
            .child(v_flex().id("settings").size_full().overflow_y_scroll().track_scroll(&self.scroll).px_5().pb_6().gap_1().items_center().children(out.into_iter().map(|b| div().w_full().max_w(px(900.)).flex_shrink_0().child(b))))
            .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll).id("settings-bar"))
            .into_any_element()
    }
}

//! The Performance page: processor, memory, disks, network and graphics cards with a minute of history.

use super::*;
use crate::graph::{Curve, POINTS, graph, round_up};
use crate::sys::perf::{Disk, Gpu, Machine, Net};

const CPU: u32 = 0x3FA7E0;
const MEMORY: u32 = 0xA878E0;
const DISK: u32 = 0x6DBB4A;
const NET: u32 = 0xE0964A;
const GPU: u32 = 0x4CC2B0;

struct Part {
    key: String,
    title: String,
    lines: Vec<String>,
    color: Hsla,
    top: f32,
    curves: Vec<Curve>,
}

type Pairs = Vec<(&'static str, String)>;

fn color(c: u32) -> Hsla {
    rgb(c).into()
}

impl Main {
    /// Adds the figures of a look to the curves.
    pub fn remember(&mut self, s: &Shot) {
        // (the first look has no time behind it, so its rates mean nothing)
        if self.shot.is_none() {
            return;
        }
        let m = &s.machine;
        let mut now: Vec<(String, f32)> = vec![("cpu".into(), m.cpu.percent), ("mem".into(), m.memory.percent())];
        now.extend(m.cpu.each.iter().enumerate().map(|(i, v)| (format!("cpu{i}"), *v)));
        for d in &m.disks {
            let k = format!("d{}", d.index);
            now.extend([(format!("{k}r"), d.read as f32), (format!("{k}w"), d.write as f32), (k, d.active)]);
        }
        for n in &m.nets {
            now.extend([(format!("n{}r", n.key), n.received as f32 * 8.), (format!("n{}s", n.key), n.sent as f32 * 8.)]);
        }
        for g in &m.gpus {
            let k = format!("g{}", g.key);
            now.extend(g.engines.iter().map(|(e, v)| (format!("{k}/{e}"), *v)));
            now.extend([(format!("{k}+d"), g.dedicated as f32), (format!("{k}+s"), g.shared as f32), (k, g.percent)]);
        }
        // (what is gone, a drive that was pulled out, is forgotten)
        let keys: HashSet<&String> = now.iter().map(|n| &n.0).collect();
        self.past.retain(|k, _| keys.contains(k));
        for (k, v) in now {
            let c = self.past.entry(k).or_default();
            c.push_back(v);
            while c.len() > POINTS {
                c.pop_front();
            }
        }
    }

    fn curve(&self, key: &str) -> Vec<f32> {
        self.past.get(key).map(|c| c.iter().copied().collect()).unwrap_or_default()
    }

    /// The curves of several keys under one top, a round number above the highest.
    fn scaled(&self, keys: &[String]) -> (f32, Vec<Curve>) {
        let all: Vec<_> = keys.iter().enumerate().map(|(i, k)| Curve { values: self.curve(k), thin: i > 0 }).collect();
        let most = all.iter().flat_map(|c| &c.values).copied().fold(0., f32::max);
        (round_up(most.max(100e3)), all)
    }

    fn parts(&self, m: &Machine) -> Vec<Part> {
        let one = |key: &str| vec![Curve { values: self.curve(key), thin: false }];
        let mut out = vec![
            Part { key: "cpu".into(), title: "CPU".into(), lines: vec![format!("{}%  {} GHz", m.cpu.percent.round(), words::number(m.cpu.mhz as f64 / 1000., 2))], color: color(CPU), top: 100., curves: one("cpu") },
            Part {
                key: "mem".into(),
                title: tr("Memory", "Arbeitsspeicher").into(),
                lines: vec![format!("{} / {} ({}%)", words::number(m.memory.used() as f64 / 1_073_741_824., 1), words::size(m.memory.total), m.memory.percent().round())],
                color: color(MEMORY),
                top: 100.,
                curves: one("mem"),
            },
        ];
        out.extend(m.disks.iter().map(|d| Part {
            key: format!("d{}", d.index),
            title: disk_title(d),
            lines: [d.kind.to_string(), format!("{}%", d.active.round())].into_iter().filter(|l| !l.is_empty()).collect(),
            color: color(DISK),
            top: 100.,
            curves: one(&format!("d{}", d.index)),
        }));
        out.extend(m.nets.iter().map(|n| {
            let (top, curves) = self.scaled(&[format!("n{}r", n.key), format!("n{}s", n.key)]);
            Part { key: format!("n{}", n.key), title: n.name.clone(), lines: vec![if n.wifi { tr("WiFi", "WLAN").into() } else { "Ethernet".to_string() }, format!("{}: {}  {}: {}", tr("S", "G"), words::bits(n.sent), tr("R", "E"), words::bits(n.received))], color: color(NET), top, curves }
        }));
        out.extend(m.gpus.iter().enumerate().map(|(i, g)| {
            let heat = g.celsius.map(|c| format!(" ({} °C)", c.round())).unwrap_or_default();
            Part { key: format!("g{}", g.key), title: format!("GPU {i}"), lines: vec![g.name.clone(), format!("{}%{heat}", g.percent.round())], color: color(GPU), top: 100., curves: one(&format!("g{}", g.key)) }
        }));
        out
    }

    pub fn performance(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = &self.shot else { return div().p_5().child(kit::note(p, "loader-circle", tr("Reading…", "Wird gelesen…"), p.text_secondary)).into_any_element() };
        let parts = self.parts(&s.machine);
        // (its drive or connection may be gone)
        let at = parts.iter().position(|x| x.key == self.part).unwrap_or(0);
        let key = parts[at].key.clone();
        let list = v_flex().id("parts").w(px(236.)).h_full().flex_shrink_0().px_2().pb_3().gap_1().overflow_y_scroll().children(parts.into_iter().enumerate().map(|(i, x)| {
            let key = x.key.clone();
            h_flex()
                .id(("part", i))
                .w_full()
                .p_2()
                .gap_3()
                .items_center()
                .flex_shrink_0()
                .rounded(theme::RADIUS_SM)
                .cursor_pointer()
                .when(i == at, |d| d.bg(p.selection))
                .hover(|s| s.bg(p.hover))
                .child(div().w(px(64.)).h(px(44.)).flex_shrink_0().child(graph(p, x.color, x.top, false, x.curves)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).overflow_hidden().text_ellipsis().whitespace_nowrap().child(x.title))
                        .children(x.lines.into_iter().map(|l| div().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(l))),
                )
                .on_click(cx.listener(move |m, _, _, cx| {
                    m.part = key.clone();
                    m.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }))
        }));
        let m = &s.machine;
        let page = match key.as_str() {
            "cpu" => self.cpu_page(p, m),
            "mem" => self.memory_page(p, m),
            k => {
                let disk = m.disks.iter().find(|d| format!("d{}", d.index) == k).map(|d| self.disk_page(p, d));
                let net = || m.nets.iter().find(|n| format!("n{}", n.key) == k).map(|n| self.net_page(p, n));
                let gpu = || m.gpus.iter().find(|g| format!("g{}", g.key) == k).map(|g| self.gpu_page(p, g, cx));
                disk.or_else(net).or_else(gpu).unwrap_or_default()
            }
        };
        h_flex()
            .size_full()
            .items_start()
            .child(list)
            .child(v_flex().id("part-page").flex_1().min_w_0().h_full().overflow_y_scroll().track_scroll(&self.scroll).px_5().pb_6().gap_3().children(page))
            .into_any_element()
    }

    fn cpu_page(&self, p: &Palette, m: &Machine) -> Vec<AnyElement> {
        let (c, f) = (&m.cpu, &self.facts.0);
        let ghz = |mhz: f64| format!("{} GHz", words::number(mhz / 1000., 2));
        let mut out = vec![head(p, "CPU", &f.name)];
        let n = c.each.len();
        if prefs::get().cores && n > 1 {
            out.push(over(p, tr("% utilisation of each logical processor, 60 seconds", "% Auslastung je logischem Prozessor, 60 Sekunden"), ""));
            // rows of about one and a half times as many as there are columns
            let wide = ((n as f32 * 1.6).sqrt().ceil() as usize).clamp(2, 16);
            let each: Vec<usize> = (0..n).collect();
            let rows = each.chunks(wide).map(|r| {
                let tiles = r.iter().map(|i| div().flex_1().h_full().child(graph(p, color(CPU), 100., false, vec![Curve { values: self.curve(&format!("cpu{i}")), thin: false }])));
                h_flex().w_full().flex_1().gap_1().children(tiles).children((r.len()..wide).map(|_| div().flex_1()))
            });
            out.push(v_flex().w_full().h(px(300.)).gap_1().children(rows).into_any_element());
        } else {
            out.push(over(p, tr("% utilisation, 60 seconds", "% Auslastung, 60 Sekunden"), "100%"));
            out.push(self.big(p, CPU, 100., &["cpu".to_string()], 300.));
        }
        let left: Pairs = vec![
            (tr("Utilisation", "Auslastung"), format!("{}%", c.percent.round())),
            (tr("Speed", "Geschwindigkeit"), ghz(c.mhz as f64)),
            (tr("Processes", "Prozesse"), c.processes.to_string()),
            ("Threads", words::number(c.threads as f64, 0)),
            ("Handles", words::number(c.handles as f64, 0)),
            (tr("Up time", "Betriebszeit"), words::uptime(c.uptime)),
        ];
        let right: Pairs = vec![
            (tr("Base speed:", "Basisgeschwindigkeit:"), ghz(f.base_mhz as f64)),
            ("Sockets:", f.sockets.to_string()),
            (tr("Cores:", "Kerne:"), f.cores.to_string()),
            (tr("Logical processors:", "Logische Prozessoren:"), f.logical.to_string()),
            (tr("Virtualisation:", "Virtualisierung:"), if f.virtualization { tr("Enabled", "Aktiviert") } else { tr("Disabled", "Deaktiviert") }.into()),
            (tr("L1 cache:", "L1-Cache:"), words::size(f.cache[0])),
            (tr("L2 cache:", "L2-Cache:"), words::size(f.cache[1])),
            (tr("L3 cache:", "L3-Cache:"), words::size(f.cache[2])),
        ];
        out.push(figures(p, left, right));
        out
    }

    fn memory_page(&self, p: &Palette, m: &Machine) -> Vec<AnyElement> {
        let (x, f) = (&m.memory, &self.facts.1);
        let used = x.used();
        // what is used, what waits to be written, what is only kept, what is empty
        let modified = x.modified.min(x.total - used);
        let free = x.free.min(x.available);
        let standby = x.available.saturating_sub(free);
        let shares = [(used.saturating_sub(modified), 0.55), (modified, 0.75), (standby, 0.18), (free, 0.04)];
        let bar = h_flex().w_full().h(px(46.)).rounded(px(6.)).overflow_hidden().border_1().border_color(color(MEMORY).opacity(0.7)).children(
            shares.into_iter().map(|(b, a)| div().h_full().w(relative(b as f32 / x.total.max(1) as f32)).flex_shrink_0().bg(color(MEMORY).opacity(a)).border_r_1().border_color(color(MEMORY).opacity(0.7))),
        );
        let legend = [tr("In use", "In Verwendung"), tr("Modified", "Geändert"), "Standby", tr("Free", "Frei")].into_iter().zip(shares).map(|(t, (b, a))| {
            h_flex().gap_2().items_center().text_xs().text_color(p.text_secondary).child(div().size(px(10.)).rounded(px(2.)).bg(color(MEMORY).opacity(a)).border_1().border_color(color(MEMORY))).child(format!("{t}: {}", words::size(b)))
        });
        let installed = if f.installed > 0 { f.installed } else { x.total };
        let left: Pairs = vec![
            (tr("In use", "In Verwendung"), words::size(used)),
            (tr("Available", "Verfügbar"), words::size(x.available)),
            (tr("Committed", "Zugesichert"), format!("{} / {}", words::number(x.committed as f64 / 1_073_741_824., 1), words::size(x.limit))),
            (tr("Cached", "Im Cache"), words::size(x.cached)),
            (tr("Paged pool", "Ausgelagerter Pool"), words::size(x.paged)),
            (tr("Non-paged pool", "Nicht ausgelagerter Pool"), words::size(x.nonpaged)),
        ];
        let right: Pairs = vec![
            (tr("Speed:", "Geschwindigkeit:"), if f.speed > 0 { format!("{} MT/s", f.speed) } else { String::new() }),
            (tr("Slots used:", "Verwendete Steckplätze:"), if f.slots > 0 { format!("{} {} {}", f.used_slots, tr("of", "von"), f.slots) } else { String::new() }),
            (tr("Form factor:", "Formfaktor:"), f.form.clone()),
            (tr("Type:", "Typ:"), f.kind.clone()),
            (tr("Hardware reserved:", "Für Hardware reserviert:"), words::megabytes(installed.saturating_sub(x.total))),
        ];
        vec![
            head(p, tr("Memory", "Arbeitsspeicher"), &words::size(installed)),
            over(p, tr("Memory usage, 60 seconds", "Speichernutzung, 60 Sekunden"), &words::size(x.total)),
            self.big(p, MEMORY, 100., &["mem".to_string()], 260.),
            over(p, tr("Memory composition", "Speicherzusammensetzung"), ""),
            bar.into_any_element(),
            h_flex().gap_4().flex_wrap().children(legend).into_any_element(),
            figures(p, left, right),
        ]
    }

    fn disk_page(&self, p: &Palette, d: &Disk) -> Vec<AnyElement> {
        let k = format!("d{}", d.index);
        let keys = [format!("{k}r"), format!("{k}w")];
        let (top, _) = self.scaled(&keys);
        let yes = |b: bool| if b { tr("Yes", "Ja") } else { tr("No", "Nein") }.to_string();
        let left: Pairs = vec![
            (tr("Active time", "Aktive Zeit"), format!("{}%", d.active.round())),
            (tr("Average response time", "Durchschnittl. Antwortzeit"), format!("{} ms", words::number(d.response_ms as f64, 1))),
            (tr("Read speed", "Lesegeschwindigkeit"), words::rate(d.read)),
            (tr("Write speed", "Schreibgeschwindigkeit"), words::rate(d.write)),
        ];
        let right: Pairs = vec![
            (tr("Capacity:", "Kapazität:"), words::size(d.capacity)),
            (tr("Formatted:", "Formatiert:"), words::size(d.formatted)),
            (tr("System disk:", "Systemdatenträger:"), yes(d.system)),
            (tr("Page file:", "Auslagerungsdatei:"), yes(d.page_file)),
            (tr("Type:", "Typ:"), d.kind.into()),
        ];
        vec![
            head(p, &disk_title(d), &d.model),
            over(p, tr("Active time, 60 seconds", "Aktive Zeit, 60 Sekunden"), "100%"),
            self.big(p, DISK, 100., &[k], 220.),
            over(p, tr("Transfer rate: read, write (dashed)", "Übertragungsrate: Lesen, Schreiben (gestrichelt)"), &words::rate(top as f64)),
            self.big(p, DISK, top, &keys, 110.),
            figures(p, left, right),
        ]
    }

    fn net_page(&self, p: &Palette, n: &Net) -> Vec<AnyElement> {
        let keys = [format!("n{}r", n.key), format!("n{}s", n.key)];
        let (top, _) = self.scaled(&keys);
        let left: Pairs = vec![(tr("Send", "Senden"), words::bits(n.sent)), (tr("Receive", "Empfangen"), words::bits(n.received))];
        let right: Pairs = vec![
            (tr("Adapter name:", "Adaptername:"), n.name.clone()),
            (tr("Connection type:", "Verbindungstyp:"), if n.wifi { tr("WiFi", "WLAN").into() } else { "Ethernet".into() }),
            (tr("Link speed:", "Verbindungsgeschwindigkeit:"), if n.link > 0 && n.link != u64::MAX { words::bits(n.link as f64 / 8.) } else { String::new() }),
            (tr("IPv4 address:", "IPv4-Adresse:"), n.v4.clone()),
            (tr("IPv6 address:", "IPv6-Adresse:"), n.v6.clone()),
        ];
        vec![
            head(p, &n.name, &n.adapter),
            over(p, tr("Throughput: receive, send (dashed), 60 seconds", "Durchsatz: Empfangen, Senden (gestrichelt), 60 Sekunden"), &words::bits(top as f64 / 8.)),
            self.big(p, NET, top, &keys, 300.),
            figures(p, left, right),
        ]
    }

    fn gpu_page(&self, p: &Palette, g: &Gpu, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let k = format!("g{}", g.key);
        let names: Vec<String> = g.engines.iter().map(|e| e.0.clone()).collect();
        let tile = |place: usize| {
            let n = self.engines.get(&(g.key, place)).copied().unwrap_or(place).min(names.len().saturating_sub(1));
            let (name, v) = &g.engines[n];
            let (this, words, key) = (cx.entity(), names.clone(), g.key);
            // (the title chooses another engine for this curve)
            let at: kit::Place = Rc::default();
            let seen = at.clone();
            let title = h_flex()
                .id(("engine", place))
                .relative()
                .gap_1()
                .items_center()
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.text_color(p.text))
                .child(icon("chevron-down").size(px(12.)))
                .child(name.clone())
                .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                .on_click(move |_, w, cx| {
                    let this = this.clone();
                    popup::menu(at.get().bottom_left(), words.clone(), Some(n), w, cx, move |n, _, cx| {
                        this.update(cx, |m, cx| {
                            m.engines.insert((key, place), n);
                            cx.notify();
                        })
                    });
                });
            v_flex().flex_1().min_w_0().gap_1().child(h_flex().justify_between().child(title).child(div().text_xs().text_color(p.text_secondary).child(format!("{}%", v.round())))).child(self.big(p, GPU, 100., &[format!("{k}/{name}")], 120.))
        };
        let mut out = vec![head(p, "GPU", &g.name)];
        let n = names.len().min(4);
        let places: Vec<usize> = (0..n).collect();
        for r in places.chunks(2) {
            out.push(h_flex().w_full().gap_3().children(r.iter().map(|i| tile(*i))).children((r.len()..2).map(|_| div().flex_1())).into_any_element());
        }
        for (title, key, total) in [(tr("Dedicated GPU memory usage", "Auslastung des dedizierten GPU-Speichers"), format!("{k}+d"), g.dedicated_total), (tr("Shared GPU memory usage", "Auslastung des gemeinsamen GPU-Speichers"), format!("{k}+s"), g.shared_total)] {
            if total > 0 {
                out.push(over(p, title, &words::size(total)));
                out.push(self.big(p, GPU, total as f32, &[key], 64.));
            }
        }
        let of = |a: u64, b: u64| format!("{} / {}", words::number(a as f64 / 1_073_741_824., 1), words::size(b));
        let mut left: Pairs = vec![
            (tr("Utilisation", "Auslastung"), format!("{}%", g.percent.round())),
            (tr("Dedicated GPU memory", "Dedizierter GPU-Speicher"), of(g.dedicated, g.dedicated_total)),
            (tr("Shared GPU memory", "Gemeinsamer GPU-Speicher"), of(g.shared, g.shared_total)),
            (tr("GPU memory", "GPU-Speicher"), of(g.dedicated + g.shared, g.dedicated_total + g.shared_total)),
        ];
        left.extend(g.celsius.map(|c| (tr("GPU temperature", "GPU-Temperatur"), format!("{} °C", c.round()))));
        let right: Pairs = vec![
            (tr("Driver version:", "Treiberversion:"), g.driver.clone()),
            (tr("Driver date:", "Treiberdatum:"), g.driver_date.clone()),
            (tr("DirectX version:", "DirectX-Version:"), g.directx.clone()),
            (tr("Physical location:", "Physischer Ort:"), g.place.clone()),
        ];
        out.push(figures(p, left, right));
        out
    }

    fn big(&self, p: &Palette, c: u32, top: f32, keys: &[String], height: f32) -> AnyElement {
        let curves = keys.iter().enumerate().map(|(i, k)| Curve { values: self.curve(k), thin: i > 0 }).collect();
        div().w_full().h(px(height)).flex_shrink_0().child(graph(p, color(c), top, true, curves)).into_any_element()
    }
}

fn disk_title(d: &Disk) -> String {
    let name = tr("Disk", "Datenträger");
    if d.letters.is_empty() { format!("{name} {}", d.index) } else { format!("{name} {} ({})", d.index, d.letters) }
}

fn head(p: &Palette, title: &str, what: &str) -> AnyElement {
    h_flex()
        .w_full()
        .items_end()
        .justify_between()
        .gap_4()
        .child(div().flex_shrink_0().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .child(div().min_w_0().pb_1().text_sm().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(what.to_string()))
        .into_any_element()
}

/// The words over a curve: what it is, and the value of its upper edge.
fn over(p: &Palette, what: &str, top: &str) -> AnyElement {
    h_flex().w_full().justify_between().text_xs().text_color(p.text_secondary).child(what.to_string()).child(top.to_string()).into_any_element()
}

/// Large figures of now on the left, what stays the same on the right.
fn figures(p: &Palette, left: Pairs, right: Pairs) -> AnyElement {
    let big = left.into_iter().map(|(t, v)| v_flex().w(px(156.)).child(div().text_xs().text_color(p.text_secondary).child(t)).child(div().text_size(px(19.)).child(v)));
    let small = right.into_iter().filter(|x| !x.1.is_empty()).map(|(t, v)| h_flex().gap_3().items_start().text_sm().child(div().w(px(170.)).flex_shrink_0().text_color(p.text_secondary).child(t)).child(div().flex_1().min_w_0().whitespace_normal().child(v)));
    h_flex().w_full().pt_2().gap_6().items_start().flex_wrap().child(h_flex().flex_1().min_w(px(330.)).gap_y_3().gap_x_2().flex_wrap().items_start().children(big)).child(v_flex().flex_1().min_w(px(300.)).gap_1().children(small)).into_any_element()
}

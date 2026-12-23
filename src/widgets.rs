//! The desktop widgets. `KINDS` lists them, `size` gives their layout size, `draw` paints one.

use crate::config::{Config, General, Widget};
use crate::fmt;
use crate::gfx::*;
use crate::services::{weather_text, Cmd, BANDS};
use crate::ui::*;

pub struct Kind {
    pub key: &'static str,
    pub name: &'static str,
    pub icon: char,
    pub variants: &'static [&'static str],
}

const fn k(key: &'static str, name: &'static str, icon: char, variants: &'static [&'static str]) -> Kind {
    Kind { key, name, icon, variants }
}

pub const KINDS: &[Kind] = &[
    k("clock", "Clock", '\u{E121}', &["Digital", "Wordmark", "Analog", "Mond", "Summit"]),
    k("system", "System", '\u{EC4A}', &["Rings", "Meters", "Strip", "Terminal", "Line"]),
    k("player", "Player", '\u{E8D6}', &["Card", "Wide", "Cover", "Slim", "Mond", "Summit"]),
    k("cpu", "Processor", '\u{E950}', &["Cores", "Graph"]),
    k("gpu", "Graphics card", '\u{E7F4}', &[]),
    k("network", "Network", '\u{E968}', &[]),
    k("storage", "Storage", '\u{EDA2}', &[]),
    k("visualizer", "Visualizer", '\u{E9E9}', &["Bars", "Mirrored", "Dots", "Mond"]),
    k("weather", "Weather", '\u{E753}', &[]),
    k("processes", "Top apps", '\u{E71D}', &["By CPU", "By memory"]),
    k("calendar", "Calendar", '\u{E787}', &[]),
    k("links", "Links", '\u{E71B}', &[]),
    k("custom", "Custom", '\u{E70F}', &[]),
];

pub fn kind(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// Whether a widget moves with the music, and so repaints many times a second.
pub fn uses_spectrum(w: &Widget) -> bool {
    w.kind == "visualizer" || w.kind == "player" && w.variant < 4
}

/// Column width shared by most widgets, so stacks line up.
pub const W: f32 = 320.0;
const P: f32 = 18.0;

pub fn default_lines() -> Vec<String> {
    ["- {cpu_name}", "# {cpu}%  {cpu_temp}", "bar cpu", "- {gpu_name}", "# {gpu}%  {gpu_temp}", "bar gpu", "Up {uptime}"].map(String::from).to_vec()
}

fn line_height(l: &str) -> f32 {
    match l.split_once(' ').map_or(l, |x| x.0) {
        "#" => 38.0,
        "##" => 28.0,
        "bar" => 22.0,
        "graph" => 54.0,
        "-" => 20.0,
        "" => 10.0,
        _ => 22.0,
    }
}

pub fn size(w: &Widget, d: &Data) -> (f32, f32) {
    match (w.kind.as_str(), w.variant) {
        ("clock", 1) => (480.0, 138.0),
        ("clock", 2) => (184.0, 184.0),
        ("clock", 3) => (760.0, 124.0),
        ("clock", 4) => (420.0, 520.0),
        ("clock", _) => (W, 112.0),
        ("system", 1) => (W, 96.0),
        ("system", 2) => (480.0, 58.0),
        ("system", 3) => (W, 2.0 * P + 5.0 * 25.0 - 4.0),
        ("system", 4) => (480.0, 36.0),
        ("system", _) => (W, 132.0),
        ("cpu", _) => (W, 178.0),
        ("gpu", _) => (W, 196.0),
        ("network", _) => (W, 124.0),
        ("storage", _) => (W, 46.0 + 46.0 * d.s.disks.len().max(1) as f32),
        ("player", 1) => (640.0, 124.0),
        ("player", 2) => (W, 462.0),
        ("player", 3) => (480.0, 104.0),
        ("player", 4) => (520.0, 98.0),
        ("player", 5) => (420.0, 96.0),
        ("player", _) => (W, 178.0),
        ("links", _) => (66.0 * d.links.max(1) as f32, 52.0),
        ("visualizer", 3) => (50.0 * 4.6 + 49.0 * 3.0, 100.0),
        ("visualizer", _) => (W, 96.0),
        ("weather", _) => (W, if d.weather.is_some() { 168.0 } else { 84.0 }),
        ("processes", _) => (W, 186.0),
        ("calendar", _) => (W, 274.0),
        ("custom", _) => (W, 2.0 * P + w.lines.iter().map(|l| line_height(l)).sum::<f32>().max(20.0)),
        _ => (W, 80.0),
    }
}

/// White until it matters, amber when warm, red when hot.
pub fn heat(cv: &Cv, t: Option<f32>, g: &General) -> Col {
    match t {
        Some(t) if t >= g.hot_at => Col(1.0, 0.42, 0.36, 1.0),
        Some(t) if t >= g.warm_at => Col(1.0, 0.76, 0.36, 1.0),
        _ => cv.hi(),
    }
}

fn load(v: f32) -> String {
    format!("{v:.0}%")
}

pub fn draw(cv: &mut Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data) {
    if !w.glass {
        // Widgets without glass are drawn straight on the wallpaper and follow `[style]`.
        cv.text = Col::hex(&cfg.style.color).unwrap_or(WHITE);
        cv.accent = Col::hex(&cfg.style.accent).unwrap_or(WHITE);
        let themed = matches!((w.kind.as_str(), w.variant), ("clock", 3 | 4) | ("player", 4 | 5));
        if themed || cfg.styled() {
            cv.font = cv.g.pick(&[&cfg.style.text_font, "Quicksand"], "");
        }
    }
    if let Some(c) = w.accent.as_deref().and_then(Col::hex) {
        cv.accent = c;
    }
    let (ww, hh) = size(w, d);
    let b = r(0.0, 0.0, ww, hh);
    if w.glass {
        let radius = if w.kind == "clock" && w.variant == 2 { cfg.theme.radius.max(26.0) } else { cfg.theme.radius };
        cv.glass(b, radius.min(hh / 2.0), &cfg.theme, w.opacity.unwrap_or(cfg.theme.opacity));
    }
    match w.kind.as_str() {
        "clock" if w.variant > 2 => lettered(cv, w, cfg, d, b),
        "clock" => clock(cv, w, cfg, d, b),
        "system" if w.variant == 2 => strip(cv, cfg, d, b),
        "system" if w.variant == 3 => terminal(cv, ui, cfg, d),
        "system" if w.variant == 4 => stat_line(cv, cfg, d, b),
        "links" => links(cv, ui, cfg),
        "system" => gauges(cv, ui, w, cfg, d),
        "player" => player(cv, ui, w, cfg, d, b),
        "cpu" => cpu(cv, ui, w, cfg, d),
        "gpu" => gpu(cv, ui, cfg, d),
        "network" => network(cv, d),
        "storage" => storage(cv, ui, d),
        "visualizer" => visualizer(cv, w, cfg, d, b),
        "weather" => weather(cv, ui, d, b),
        "processes" => processes(cv, ui, w, d),
        "calendar" => calendar(cv, d),
        "custom" => custom(cv, ui, w, cfg, d),
        other => cv.label(&format!("Unknown widget \"{other}\""), b, 13.0, REG, cv.mid(), Al::C),
    }
}

fn header(cv: &Cv, name: &str, right: &str) {
    cv.label(name, r(P, 13.0, W - 2.0 * P, 18.0), 12.0, MED, cv.mid(), Al::L);
    cv.label(right, r(P, 13.0, W - 2.0 * P, 18.0), 12.0, MED, cv.mid(), Al::R);
}

/// The Mond and Summit clocks, set in the fonts and measurements of the originals.
fn lettered(cv: &Cv, w: &Widget, cfg: &Config, d: &Data, b: R) {
    let s = &cfg.style;
    let mond = w.variant == 3;
    let case = |t: String| if s.capitals { t.to_uppercase() } else { t };
    let or = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
    let (day, hours) = match (mond, s.clock_24h) {
        (true, true) => ("dddd", "'- 'HH:mm' -'"),
        (true, false) => ("dddd", "'- 'h:mm tt' -'"),
        (false, true) => ("ddd", "HH:mm"),
        (false, false) => ("ddd", "hh:mm tt"),
    };
    let day = case(fmt::time(&d.now, &or(&w.format, day)));
    let sub = or(&w.subtitle, &format!("{}|{hours}", if mond { "dd MMMM, yyyy" } else { "d MMMM" }));
    let lines: Vec<String> = sub.split('|').map(|p| case(fmt::time(&d.now, p.trim()))).collect();
    let face = cv.g.pick(&[&s.day_font, if mond { "Anurati" } else { "Electroharmonix" }, "Quicksand"], &day);
    let (ink, digits) = (cv.text.a(1.0), cv.accent.a(1.0));
    let big = |y: f32, size: f32, gap: f32| {
        let gap = gap * s.spacing;
        let k = ((b.w - 12.0) / cv.spaced_width(&face, &day, size, REG, gap)).min(1.0);
        cv.on_line(&face, &day, b.cx(), y, size * k, REG, ink, digits, gap * k);
    };
    let text = |t: &str, y: f32, size: f32, weight: u32, gap: f32| cv.on_line(&cv.font, t, b.cx(), y, size, weight, ink, digits, gap * s.spacing);
    if mond {
        big(50.0, 53.3, 8.0);
        for (i, l) in lines.iter().enumerate() {
            text(l, 84.0 + 25.0 * i as f32, [18.7, 16.0][i.min(1)], 700, [1.2, 0.4][i.min(1)]);
        }
        return;
    }
    big(297.0, 110.0, 0.0);
    text(&case("Good".into()), 133.0, 19.6, SEMI, 2.4);
    let part = ["night", "morning", "afternoon", "evening"][match d.now.wHour { 5..=11 => 1, 12..=17 => 2, 18..=21 => 3, _ => 0 }];
    text(&case(part.into()), 178.0, 19.6, SEMI, 2.4);
    for (i, l) in lines.iter().enumerate() {
        text(l, 352.0 + 47.0 * i as f32, 19.6, SEMI, 2.4);
    }
    for y in [0.0, 433.0] {
        cv.fill(r(b.cx() - 1.0, y, 2.0, 86.0), 0.0, ink);
    }
}

fn clock(cv: &Cv, w: &Widget, cfg: &Config, d: &Data, b: R) {
    let or = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
    match w.variant {
        1 => {
            let name = fmt::time(&d.now, &or(&w.format, "dddd")).to_uppercase();
            let face = cv.g.pick(&[&cfg.theme.display, &cv.font], &name);
            let k = ((b.w - 40.0) / cv.spaced_width(&face, &name, 50.0, SEMI, 12.0)).min(1.0);
            cv.on_line(&face, &name, b.cx(), 64.0, 50.0 * k, SEMI, cv.hi(), cv.hi(), 12.0 * k);
            let sub = fmt::time(&d.now, &or(&w.subtitle, "d MMMM yyyy  '·'  h:mm tt"));
            cv.on_line(&cv.font, &sub, b.cx(), 100.0, 15.0, REG, cv.text.a(0.80), cv.text.a(0.80), 2.0);
        }
        2 => {
            let (cx, cy, rad) = (b.cx(), b.cy(), b.w / 2.0 - 20.0);
            for i in 0..60 {
                let a = (i as f32 * 6.0).to_radians();
                let major = i % 5 == 0;
                let r0 = rad - if major { 9.0 } else { 4.0 };
                let p = |q: f32| (cx + q * a.sin(), cy - q * a.cos());
                cv.line(p(r0), p(rad), if major { 2.0 } else { 1.0 }, cv.text.a(if major { 0.85 } else { 0.32 }));
            }
            let t = &d.now;
            let hand = |deg: f32, len: f32, back: f32, wd: f32, c: Col| {
                let a = deg.to_radians();
                cv.line((cx - back * a.sin(), cy + back * a.cos()), (cx + len * a.sin(), cy - len * a.cos()), wd, c);
            };
            let m = t.wMinute as f32 + t.wSecond as f32 / 60.0;
            hand((t.wHour % 12) as f32 * 30.0 + m * 0.5, rad * 0.50, 0.0, 5.0, cv.hi());
            hand(m * 6.0, rad * 0.78, 0.0, 3.0, cv.hi());
            hand(t.wSecond as f32 * 6.0, rad * 0.86, 14.0, 1.4, if cv.accent == WHITE { cv.mid() } else { cv.accent });
            cv.dot(cx, cy, 4.0, cv.accent);
        }
        _ => {
            let s = fmt::time(&d.now, &or(&w.format, "h:mm tt"));
            let face = cv.g.pick(&[&cfg.theme.display, &cv.font], &s);
            let size = 50.0 * ((b.w - 2.0 * P) / cv.g.text_width(&face, &s, 50.0, SEMI).max(1.0)).min(1.0);
            cv.text_in(&face, &s, r(P - 1.0, 12.0, b.w - P, 58.0), size, SEMI, cv.hi(), Al::L);
            let sub = fmt::time(&d.now, &or(&w.subtitle, "dddd, MMMM d"));
            cv.label(&sub, r(P, 72.0, b.w - 2.0 * P, 22.0), 15.0, MED, cv.mid(), Al::L);
        }
    }
}

fn gauges(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data) {
    let f = cfg.general.fahrenheit;
    let items = [
        ("CPU", d.s.cpu, d.s.cpu_temp.map(|t| fmt::temp(Some(t), f)), d.s.cpu_temp),
        ("GPU", d.s.gpu.unwrap_or(0.0), d.s.gpu_temp.map(|t| fmt::temp(Some(t), f)), d.s.gpu_temp),
        ("RAM", d.s.ram_pct(), None, None),
    ];
    for (i, (name, v, sub, t)) in items.iter().enumerate() {
        let col = (W - 2.0 * P) / 3.0;
        let c = r(P + col * i as f32, 0.0, col, 0.0);
        let shown = ui.ease(id("gauge", i), *v, 9.0);
        if w.variant == 1 {
            let top = if i == 2 { fmt::bytes(d.s.ram_used) } else { load(*v) };
            cv.label(&top, r(c.x, 15.0, col - 14.0, 22.0), 15.0, SEMI, cv.hi(), Al::L);
            cv.level(r(c.x, 43.0, col - 14.0, 13.0), shown / 100.0, cv.accent.a(0.92));
            cv.label(name, r(c.x, 63.0, col - 14.0, 18.0), 12.0, REG, cv.mid(), Al::L);
            continue;
        }
        let (x, y, rad) = (c.cx(), 53.0, 33.0);
        cv.arc(x, y, rad, 225.0, 270.0, 5.0, cv.off());
        cv.arc(x, y, rad, 225.0, 270.0 * shown / 100.0, 5.0, cv.accent.a(0.95));
        cv.label(&load(*v), r(c.x, y - 13.0, col, 24.0), 17.0, SEMI, cv.hi(), Al::C);
        if let Some(s) = sub {
            cv.label(s, r(c.x, y + 14.0, col + 3.0, 18.0), 12.0, SEMI, heat(cv, *t, &cfg.general), Al::C);
        }
        cv.label(name, r(c.x, 98.0, col, 18.0), 12.0, REG, cv.mid(), Al::C);
    }
}

fn big_row(cv: &Cv, cfg: &Config, v: f32, t: Option<f32>, power: Option<f32>, extra: Option<(String, &str)>) {
    let n = format!("{v:.0}");
    cv.label(&n, r(P - 1.0, 35.0, 120.0, 44.0), 38.0, SEMI, cv.hi(), Al::L);
    cv.label("%", r(P + cv.width(&n, 38.0, SEMI) + 1.0, 46.0, 30.0, 26.0), 18.0, MED, cv.mid(), Al::L);
    let mut x = W - P;
    let mut cell = |val: &str, name: &str, c: Col| {
        x -= 58.0;
        cv.label(val, r(x, 38.0, 58.0, 20.0), 15.0, SEMI, c, Al::R);
        cv.label(name, r(x, 57.0, 58.0, 16.0), 12.0, REG, cv.mid(), Al::R);
    };
    if let Some((v, n)) = extra {
        cell(&v, n, cv.hi());
    }
    cell(&power.map_or("–".into(), |p| format!("{p:.0} W")), "Power", cv.hi());
    cell(&fmt::temp(t, cfg.general.fahrenheit), "Temp", heat(cv, t, &cfg.general));
}

fn cpu(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data) {
    header(cv, if d.s.cpu_name.is_empty() { "Processor" } else { &d.s.cpu_name }, &format!("{:.2} GHz", d.s.cpu_clock / 1000.0));
    big_row(cv, cfg, d.s.cpu, d.s.cpu_temp, d.s.cpu_power, None);
    let area = r(P, 90.0, W - 2.0 * P, 70.0);
    if w.variant == 1 {
        let v: Vec<f32> = d.s.hist.cpu.iter().map(|v| v / 100.0).collect();
        cv.graph(area, &v, 60, cv.accent.a(0.9));
        return;
    }
    // One lit column per logical core.
    let n = d.s.cores.len().max(1);
    let cw = area.w / n as f32;
    let rows = 9;
    let dot = (cw * 0.62).min(7.0);
    for (i, v) in d.s.cores.iter().enumerate() {
        let v = ui.ease(id("core", i), *v, 9.0) / 100.0 * rows as f32;
        for row in 0..rows {
            let k = (v - row as f32).clamp(0.0, 1.0);
            let y = area.y + area.h - (row as f32 + 1.0) * area.h / rows as f32;
            cv.fill(r(area.x + cw * i as f32 + (cw - dot) / 2.0, y + 1.5, dot, area.h / rows as f32 - 3.0), 1.5, cv.off().fade(0.75).mix(cv.accent.a(0.95), k));
        }
    }
}

fn gpu(cv: &Cv, ui: &mut Ui, cfg: &Config, d: &Data) {
    let s = &d.s;
    let clock = s.gpu_clock.map_or(String::new(), |c| format!("{:.2} GHz", c / 1000.0));
    header(cv, if s.gpu_name.is_empty() { "Graphics card" } else { &s.gpu_name }, &clock);
    let Some(load) = s.gpu else {
        cv.label("No NVIDIA driver or Afterburner data", r(P, 60.0, W - 2.0 * P, 40.0), 13.0, REG, cv.mid(), Al::L);
        return;
    };
    big_row(cv, cfg, load, s.gpu_temp, s.gpu_power, s.gpu_fan.map(|f| (format!("{f:.0}%"), "Fan")));
    let v: Vec<f32> = s.hist.gpu.iter().map(|v| v / 100.0).collect();
    cv.graph(r(P, 86.0, W - 2.0 * P, 46.0), &v, 60, cv.accent.a(0.9));
    let pct = ui.ease(id("vram", 0), s.vram_pct(), 9.0);
    let used = if s.vram_total > 0 { format!("{} of {}", fmt::bytes(s.vram_used), fmt::bytes(s.vram_total)) } else { fmt::bytes(s.vram_used) };
    cv.label("Video memory", r(P, 141.0, 140.0, 16.0), 12.0, REG, cv.mid(), Al::L);
    cv.label(&used, r(P, 141.0, W - 2.0 * P, 16.0), 12.0, MED, cv.hi(), Al::R);
    cv.level(r(P, 163.0, W - 2.0 * P, 12.0), pct / 100.0, cv.accent.a(0.92));
}

/// One line of figures. Temperatures sit beside the load they belong to.
fn strip(cv: &Cv, cfg: &Config, d: &Data, b: R) {
    let f = cfg.general.fahrenheit;
    let items = [
        ("CPU", load(d.s.cpu), d.s.cpu_temp),
        ("GPU", d.s.gpu.map_or("–".into(), load), d.s.gpu_temp),
        ("RAM", load(d.s.ram_pct()), None),
        ("NET", format!("{}/s", fmt::rate_short(d.s.down)), None),
    ];
    let col = (b.w - 24.0) / items.len() as f32;
    for (i, (name, v, t)) in items.iter().enumerate() {
        let x = 12.0 + col * i as f32;
        let (vw, temp) = (cv.width(v, 17.0, SEMI), t.map(|t| fmt::temp(Some(t), f)));
        let tw = temp.as_ref().map_or(0.0, |s| cv.width(s, 14.0, MED) + 7.0);
        let start = x + (col - vw - tw) / 2.0;
        cv.label(v, r(start, 8.0, vw + 4.0, 24.0), 17.0, SEMI, cv.hi(), Al::L);
        if let Some(s) = temp {
            let c = heat(cv, *t, &cfg.general);
            cv.label(&s, r(start + vw + 7.0, 9.0, 60.0, 24.0), 14.0, MED, if c == cv.hi() { cv.mid() } else { c }, Al::L);
        }
        cv.label(name, r(x, 31.0, col, 17.0), 12.0, REG, cv.mid(), Al::C);
    }
}

/// A small status readout: one row per part, meters in the middle.
fn terminal(cv: &Cv, ui: &mut Ui, cfg: &Config, d: &Data) {
    let row = |n: usize| P - 2.0 + 25.0 * n as f32;
    let name = |s: &str, y: f32| cv.label(s, r(P, y, 40.0, 21.0), 14.0, MED, cv.low().a(0.6), Al::L);
    let right = W - P;
    let rows = [
        ("cpu", d.s.cpu, load(d.s.cpu), d.s.cpu_temp),
        ("gpu", d.s.gpu.unwrap_or(0.0), d.s.gpu.map_or("–".into(), load), d.s.gpu_temp),
        ("ram", d.s.ram_pct(), load(d.s.ram_pct()), None),
    ];
    for (n, (s, v, val, t)) in rows.iter().enumerate() {
        let y = row(n);
        name(s, y);
        let k = ui.ease(id("term", n), *v, 9.0);
        cv.level(r(P + 42.0, y + 5.0, 140.0, 11.0), k / 100.0, cv.accent.a(0.92));
        cv.label(val, r(right - 100.0, y, 58.0, 21.0), 14.0, SEMI, cv.hi(), Al::R);
        if t.is_some() {
            let c = heat(cv, *t, &cfg.general);
            cv.label(&fmt::temp(*t, cfg.general.fahrenheit), r(right - 42.0, y, 42.0, 21.0), 14.0, MED, if c == cv.hi() { cv.mid() } else { c }, Al::R);
        }
    }
    name("net", row(3));
    cv.label(&format!("↓ {}", fmt::rate(d.s.down)), r(P + 42.0, row(3), 130.0, 21.0), 14.0, SEMI, cv.hi(), Al::L);
    cv.label(&format!("↑ {}", fmt::rate(d.s.up)), r(right - 120.0, row(3), 120.0, 21.0), 14.0, MED, cv.mid(), Al::R);
    name("up", row(4));
    cv.label(&fmt::uptime(d.s.uptime), r(P + 42.0, row(4), 200.0, 21.0), 14.0, MED, cv.mid(), Al::L);
}

/// The quietest readout: load and temperature in one centred line.
fn stat_line(cv: &Cv, cfg: &Config, d: &Data, b: R) {
    let deg = |t: Option<f32>| t.map(|v| fmt::temp(Some(v), cfg.general.fahrenheit)).unwrap_or_default();
    let mut parts: Vec<(String, Col)> = vec![];
    for (n, v, t) in [("cpu", Some(d.s.cpu), d.s.cpu_temp), ("gpu", d.s.gpu, d.s.gpu_temp), ("ram", Some(d.s.ram_pct()), None)] {
        let Some(v) = v else { continue };
        parts.push((format!("{}{n} ", if parts.is_empty() { "" } else { "    " }), cv.text.a(0.66)));
        parts.push((load(v), cv.hi()));
        if t.is_some() {
            parts.push((format!(" {}", deg(t)), heat(cv, t, &cfg.general)));
        }
    }
    if let Some(p) = d.s.battery {
        parts.push(("    battery ".into(), cv.text.a(0.66)));
        parts.push((format!("{p}%"), cv.hi()));
    }
    let w = |s: &str| cv.width(s, 15.0, MED);
    let mut x = b.cx() - parts.iter().map(|p| w(&p.0)).sum::<f32>() / 2.0;
    for (s, c) in &parts {
        cv.label(s, r(x, 0.0, w(s) + 4.0, b.h), 15.0, MED, *c, Al::L);
        x += w(s);
    }
}

/// Icon names for the Links widget. Anything else is a hex code in Segoe Fluent Icons.
pub const GLYPHS: &[(&str, &str, char)] = &[
    ("display", SOLID, '\u{E163}'),
    ("laptop", SOLID, '\u{F109}'),
    ("folder", SOLID, '\u{F07B}'),
    ("download", SOLID, '\u{F019}'),
    ("trash", SOLID, '\u{F2ED}'),
    ("gear", SOLID, '\u{F013}'),
    ("power", SOLID, '\u{F011}'),
    ("sleep", SOLID, '\u{F186}'),
    ("lock", SOLID, '\u{F023}'),
    ("globe", SOLID, '\u{F0AC}'),
    ("terminal", SOLID, '\u{F120}'),
    ("code", SOLID, '\u{F121}'),
    ("music", SOLID, '\u{F001}'),
    ("headphones", SOLID, '\u{F025}'),
    ("film", SOLID, '\u{F008}'),
    ("image", SOLID, '\u{F03E}'),
    ("gamepad", SOLID, '\u{F11B}'),
    ("envelope", SOLID, '\u{F0E0}'),
    ("star", SOLID, '\u{F005}'),
    ("heart", SOLID, '\u{F004}'),
    ("chrome", BRANDS, '\u{F268}'),
    ("firefox", BRANDS, '\u{F269}'),
    ("edge", BRANDS, '\u{F282}'),
    ("discord", BRANDS, '\u{F392}'),
    ("spotify", BRANDS, '\u{F1BC}'),
    ("steam", BRANDS, '\u{F1B6}'),
    ("youtube", BRANDS, '\u{F167}'),
    ("twitch", BRANDS, '\u{F1E8}'),
    ("github", BRANDS, '\u{F09B}'),
    ("windows", BRANDS, '\u{F17A}'),
];

pub fn glyph(cv: &Cv, name: &str, b: R, size: f32, c: Col) {
    let n = name.trim().to_lowercase();
    if let Some((_, font, g)) = GLYPHS.iter().find(|g| g.0 == n) {
        cv.text_in(font, &g.to_string(), b, size, if *font == SOLID { 900 } else { REG }, c, Al::C);
        if n == "sleep" {
            for (dx, dy, s) in [(0.10, -0.02, 0.36), (0.34, -0.30, 0.30)] {
                let q = r(b.cx() + size * dx - size / 2.0, b.cy() + size * dy - size / 2.0, size, size);
                cv.text_in("Quicksand", "z", q, size * s, 700, c, Al::C);
            }
        }
    } else {
        cv.icon(u32::from_str_radix(&n, 16).ok().and_then(char::from_u32).unwrap_or('\u{E8A7}'), b, size, c);
    }
}

fn links(cv: &Cv, ui: &mut Ui, cfg: &Config) {
    for (n, l) in cfg.links.iter().enumerate() {
        let c = r(66.0 * n as f32 + 8.0, 1.0, 50.0, 50.0);
        let i = id("link", n);
        let hit = ui.hit(i, c);
        let g = ui.glow(i, hit.hover);
        cv.zoomed(1.0 + 0.12 * g - if hit.held { 0.1 } else { 0.0 }, c.cx(), c.cy(), || glyph(cv, &l.glyph, c, 28.0, cv.text.a(0.92 + 0.08 * g)));
        if hit.clicked {
            ui.acts.push(Act::Open(l.target.clone()));
        }
    }
}

fn network(cv: &Cv, d: &Data) {
    header(cv, "Network", "");
    let half = (W - 2.0 * P) / 2.0;
    cv.label(&format!("↓ {}", fmt::rate(d.s.down)), r(P, 35.0, half, 24.0), 17.0, SEMI, cv.hi(), Al::L);
    cv.label(&format!("↑ {}", fmt::rate(d.s.up)), r(P + half, 35.0, half, 24.0), 17.0, SEMI, cv.mid(), Al::R);
    let h = &d.s.hist;
    // Scale to the recent peak, but never below 100 KB/s so idle chatter stays flat.
    let top = h.down.iter().chain(&h.up).fold(100_000f32, |a, b| a.max(*b)) * 1.05;
    let area = r(P, 66.0, W - 2.0 * P, 42.0);
    let v = |q: &std::collections::VecDeque<f32>| q.iter().map(|x| (x / top).sqrt()).collect::<Vec<_>>();
    cv.graph(area, &v(&h.up), 60, cv.text.a(0.35));
    cv.graph(area, &v(&h.down), 60, cv.accent.a(0.95));
}

fn storage(cv: &Cv, ui: &mut Ui, d: &Data) {
    header(cv, "Storage", &format!("{} R   {} W", fmt::rate(d.s.disk_read), fmt::rate(d.s.disk_write)));
    for (i, k) in d.s.disks.iter().enumerate() {
        let y = 40.0 + 46.0 * i as f32;
        let row = r(P - 8.0, y - 3.0, W - 2.0 * P + 16.0, 42.0);
        let h = ui.hit(id("disk", i), row);
        let g = ui.glow(id("disk", i), h.hover);
        cv.fill(row, 10.0, cv.text.a(0.07 * g));
        cv.label(&format!("{}:  {}", k.letter, k.label), r(P, y, 170.0, 18.0), 13.0, MED, cv.hi(), Al::L);
        cv.label(&format!("{} free", fmt::bytes(k.total - k.used)), r(P, y, W - 2.0 * P, 18.0), 12.0, REG, cv.mid(), Al::R);
        cv.level(r(P, y + 23.0, W - 2.0 * P, 10.0), k.used as f32 / k.total as f32, cv.accent.a(0.92));
        if h.clicked {
            ui.acts.push(Act::Open(format!("{}:\\", k.letter)));
        }
    }
}

pub fn art(cv: &Cv, d: &Data, b: R, radius: f32) {
    match &d.art {
        Some(a) => cv.image(a, b, radius, 1.0),
        None => {
            cv.fill(b, radius, cv.text.a(0.08));
            cv.icon('\u{E8D6}', b, b.w * 0.34, cv.low());
        }
    }
    cv.stroke(b.inset(0.5), radius, 1.0, cv.text.a(0.16));
}

/// Previous, play and next buttons, 34 units apart, centred on `cx`.
pub fn transport(cv: &Cv, ui: &mut Ui, d: &Data, cx: f32, cy: f32, size: f32) {
    let s = size * 2.1;
    let step = size * 2.3;
    let cell = |i: f32| r(cx + step * i - s / 2.0, cy - s / 2.0, s, s);
    if ui.icon_button(cv, "prev", '\u{E892}', cell(-1.0), size) {
        ui.acts.push(Act::Send(Cmd::Prev));
    }
    if ui.icon_button(cv, "play", if d.media.playing { '\u{E769}' } else { '\u{E768}' }, cell(0.0), size * 1.15) {
        ui.acts.push(Act::Send(Cmd::PlayPause));
    }
    if ui.icon_button(cv, "next", '\u{E893}', cell(1.0), size) {
        ui.acts.push(Act::Send(Cmd::Next));
    }
}

/// The spectrum, which is also the progress bar: the played part is lit, and a click seeks.
/// Silent bars shrink to dots, so a paused track still reads as a timeline.
fn timeline(cv: &Cv, ui: &mut Ui, d: &Data, b: R, c: Col) {
    let m = &d.media;
    let i = id("seek", 0);
    let live = m.active && m.dur >= 1.0;
    let mut hover = None;
    if live {
        let h = ui.hit(i, b);
        if h.hover {
            hover = Some(((ui.mouse.0 - b.x) / b.w).clamp(0.0, 1.0));
        }
        if h.clicked {
            ui.acts.push(Act::Send(Cmd::Seek(hover.unwrap_or(0.0) as f64 * m.dur)));
        }
    }
    let done = if live { (m.position() / m.dur) as f32 } else { m.active as u8 as f32 };
    let n = BANDS;
    let step = b.w / n as f32;
    let wd = (step * 0.52).clamp(2.5, 6.0);
    for k in 0..n {
        let v = if m.playing { d.bands[k] } else { 0.0 };
        let h = (b.h * v).max(wd);
        let x = b.x + step * (k as f32 + 0.5);
        let lit = (done * n as f32 - k as f32).clamp(0.0, 1.0);
        let near = hover.map_or(0.0, |p| (1.0 - (p * n as f32 - k as f32 - 0.5).abs() / 2.0).clamp(0.0, 1.0));
        let ink = cv.text.a(0.26 + 0.14 * v).mix(c.a(0.96), lit).mix(cv.hi(), near * 0.7);
        cv.fill(r(x - wd / 2.0, b.cy() - h / 2.0, wd, h), wd / 2.0, ink);
    }
}

fn track<'a>(d: &'a Data) -> (&'a str, &'a str) {
    let m = &d.media;
    match (m.active, m.artist.is_empty()) {
        (false, _) => ("Nothing playing", "Start a song or video"),
        (_, true) => (&m.title, &m.app),
        _ => (&m.title, &m.artist),
    }
}

/// Song and artist side by side, or just the song when both don't fit.
fn one_line(cv: &Cv, d: &Data, b: R) {
    let (title, by) = track(d);
    let (tw, gap) = (cv.width(title, 14.0, SEMI), 14.0);
    let full = tw + gap + cv.width(by, 14.0, REG);
    if full < b.w {
        let x = b.cx() - full / 2.0;
        cv.label(title, r(x, b.y, tw + 4.0, b.h), 14.0, SEMI, cv.hi(), Al::L);
        cv.label(by, r(x + tw + gap, b.y, full, b.h), 14.0, REG, cv.mid(), Al::L);
    } else {
        cv.label(title, b, 14.0, SEMI, cv.hi(), Al::C);
    }
}

/// Mond's position bar: a hairline, a rounded played part and a dot. Clicking it seeks.
fn progress(cv: &Cv, ui: &mut Ui, d: &Data, b: R) {
    let m = &d.media;
    let live = m.dur >= 1.0;
    let hit = ui.hit(id("seek", 0), r(b.x - 6.0, b.cy() - 11.0, b.w + 12.0, 22.0));
    let g = ui.glow(id("seek", 1), hit.hover && live);
    cv.fill(r(b.x, b.cy() - 0.5, b.w, 1.0), 0.0, cv.text.a(0.41));
    if !live {
        return;
    }
    let done = (m.position() / m.dur).clamp(0.0, 1.0) as f32 * b.w;
    cv.fill(r(b.x, b.cy() - 2.5, done.max(5.0), 5.0), 2.5, cv.text.a(1.0));
    cv.dot(b.x + done, b.cy(), 10.0 + 1.5 * g, cv.text.a(0.20));
    cv.dot(b.x + done, b.cy(), 4.0 + g, cv.accent.a(if cv.accent == cv.text { 1.0 } else { 0.9 }));
    if hit.clicked {
        ui.acts.push(Act::Send(Cmd::Seek(((ui.mouse.0 - b.x) / b.w).clamp(0.0, 1.0) as f64 * m.dur)));
    }
}

/// Solid previous, play and next, as the desktop themes have them.
fn buttons(cv: &Cv, ui: &mut Ui, d: &Data, cx: f32, cy: f32, size: f32, step: f32) {
    let play = if d.media.playing { '\u{F04C}' } else { '\u{F04B}' };
    for (i, g, act) in [(-1.0, '\u{F048}', Cmd::Prev), (0.0, play, Cmd::PlayPause), (1.0, '\u{F051}', Cmd::Next)] {
        let c = r(cx + step * i - step / 2.0, cy - 14.0, step, 28.0);
        let k = id("media", (i + 2.0) as usize);
        let hit = ui.hit(k, c);
        let glow = ui.glow(k, hit.hover);
        cv.zoomed(1.0 + 0.14 * glow, c.cx(), c.cy(), || cv.text_in(SOLID, &g.to_string(), c, size, 900, cv.text.a(0.88 + 0.12 * glow), Al::C));
        if hit.clicked {
            ui.acts.push(Act::Send(act));
        }
    }
}

/// The players of the Mond and Summit themes.
fn themed_player(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data, b: R) {
    let m = &d.media;
    let g = ui.glow(id("slim", 0), ui.inside);
    let (title, by) = track(d);
    if !m.active {
        return cv.label(title, r(0.0, b.cy() - 14.0, b.w, 28.0), 15.0, REG, cv.text.a(0.72 * g), Al::C);
    }
    if w.variant == 4 {
        if m.dur >= 1.0 {
            for (t, x, al) in [(m.position(), 10.0, Al::L), (m.dur, b.w - 70.0, Al::R)] {
                cv.label(&fmt::clock(t), r(x, 8.0, 60.0, 18.0), 13.3, 700, cv.text.a(1.0), al);
            }
        }
        progress(cv, ui, d, r(68.0, 12.0, b.w - 136.0, 10.0));
        let line = if by.is_empty() { title.to_string() } else { format!("{by} - {title}") };
        cv.label(&if cfg.style.capitals { line.to_uppercase() } else { line }, r(10.0, 32.0, b.w - 20.0, 26.0), 18.7, REG, cv.text.a(1.0), Al::C);
        buttons(cv, ui, d, b.cx(), 78.0, 19.0, 42.0);
        return;
    }
    cv.label(if m.playing { "You're Listening" } else { "Paused" }, r(0.0, 0.0, b.w, 26.0), 19.0, 700, cv.text.a(1.0), Al::C);
    if g > 0.5 {
        return buttons(cv, ui, d, b.cx(), 66.0, 20.0, 52.0);
    }
    cv.label(title, r(8.0, 44.0, b.w - 16.0, 26.0), 19.0, 300, cv.text.a(0.95), Al::C);
    cv.label(&format!("-{by}-"), r(8.0, 68.0, b.w - 16.0, 26.0), 19.0, 300, cv.text.a(0.5), Al::C);
}

fn player(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data, b: R) {
    let m = &d.media;
    let (title, by) = track(d);
    let c = d.art_color.filter(|_| cfg.theme.art_accent && w.accent.is_none()).unwrap_or(cv.accent);
    let times = |x: f32, y: f32, wd: f32| {
        if m.dur >= 1.0 {
            cv.label(&fmt::clock(m.position()), r(x, y, wd, 18.0), 12.0, MED, cv.mid(), Al::L);
            cv.label(&fmt::clock(m.dur), r(x, y, wd, 18.0), 12.0, MED, cv.mid(), Al::R);
        }
    };
    match w.variant {
        1 => {
            art(cv, d, r(P, P, 88.0, 88.0), 12.0);
            let x = P + 88.0 + 18.0;
            cv.label(title, r(x, 20.0, 186.0, 22.0), 15.0, SEMI, cv.hi(), Al::L);
            cv.label(by, r(x, 42.0, 186.0, 18.0), 13.0, REG, cv.mid(), Al::L);
            transport(cv, ui, d, x + 44.0, 87.0, 15.0);
            let vx = x + 186.0 + 22.0;
            timeline(cv, ui, d, r(vx, 20.0, b.w - vx - P, 62.0), c);
            times(vx, 88.0, b.w - vx - P);
        }
        2 => {
            let a = b.w - 2.0 * P;
            art(cv, d, r(P, P, a, a), 14.0);
            let y = P + a + 14.0;
            cv.label(title, r(P, y, a, 22.0), 17.0, SEMI, cv.hi(), Al::C);
            cv.label(by, r(P, y + 23.0, a, 18.0), 13.0, REG, cv.mid(), Al::C);
            timeline(cv, ui, d, r(P, y + 50.0, a, 40.0), c);
            times(P, y + 103.0, a);
            transport(cv, ui, d, b.cx(), y + 112.0, 16.0);
        }
        4 | 5 => themed_player(cv, ui, w, cfg, d, b),
        3 => {
            // Controls take the place of the song name while the pointer is over the widget.
            let g = ui.glow(id("slim", 0), ui.inside);
            if !m.active {
                cv.label(title, r(0.0, 7.0, b.w, 24.0), 13.0, MED, cv.text.a(0.72 * g), Al::C);
                return;
            }
            timeline(cv, ui, d, r(20.0, 8.0, b.w - 40.0, 48.0), c);
            if g > 0.5 {
                times(20.0, 70.0, b.w - 40.0);
                transport(cv, ui, d, b.cx(), 79.0, 15.0);
            } else {
                one_line(cv, d, r(30.0, 67.0, b.w - 60.0, 24.0));
            }
        }
        _ => {
            art(cv, d, r(P, P, 60.0, 60.0), 10.0);
            let x = P + 60.0 + 14.0;
            cv.label(title, r(x, 25.0, b.w - x - P, 22.0), 15.0, SEMI, cv.hi(), Al::L);
            cv.label(by, r(x, 47.0, b.w - x - P, 18.0), 13.0, REG, cv.mid(), Al::L);
            timeline(cv, ui, d, r(P, 88.0, b.w - 2.0 * P, 38.0), c);
            times(P, 139.0, b.w - 2.0 * P);
            transport(cv, ui, d, b.cx(), 148.0, 15.0);
        }
    }
}

fn visualizer(cv: &Cv, w: &Widget, cfg: &Config, d: &Data, b: R) {
    let accent = d.art_color.filter(|_| cfg.theme.art_accent && w.accent.is_none() && d.media.playing).unwrap_or(cv.accent);
    if w.variant == 3 {
        return cv.fading_bars(b, 4.6, 3.0, &d.bands, cv.text.a(1.0));
    }
    let a = r(P, 16.0, b.w - 2.0 * P, b.h - 32.0);
    let step = a.w / BANDS as f32;
    for (i, v) in d.bands.iter().enumerate() {
        let x = a.x + step * i as f32 + 1.5;
        let wd = step - 3.0;
        let c = cv.off().mix(accent.a(0.95), (v * 6.0).min(1.0));
        match w.variant {
            1 => {
                let h = (a.h * v).max(2.0);
                cv.fill(r(x, a.cy() - h / 2.0, wd, h), wd / 2.0, c);
            }
            2 => {
                for row in 0..9 {
                    let k = (v * 9.0 - row as f32).clamp(0.0, 1.0);
                    let y = a.y + a.h - (row as f32 + 0.5) * a.h / 9.0;
                    cv.dot(x + wd / 2.0, y, 1.9, cv.off().fade(0.7).mix(accent.a(0.95), k));
                }
            }
            _ => {
                let h = (a.h * v).max(2.0);
                cv.fill(r(x, a.y + a.h - h, wd, h), 1.5, c);
            }
        }
    }
}

/// Simple weather pictogram built from shapes, so it follows the text colour.
fn sky(cv: &Cv, code: u32, day: bool, cx: f32, cy: f32, s: f32) {
    let c = cv.hi();
    let sun = |x: f32, y: f32, q: f32| {
        if day {
            cv.dot(x, y, q * 0.42, c);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                cv.line((x + q * 0.62 * a.cos(), y + q * 0.62 * a.sin()), (x + q * 0.82 * a.cos(), y + q * 0.82 * a.sin()), q * 0.12, c);
            }
        } else {
            cv.arc(x, y, q * 0.45, 20.0, 230.0, q * 0.2, c);
        }
    };
    let cloud = |x: f32, y: f32, q: f32, c: Col| {
        cv.fill(r(x - q * 0.72, y - q * 0.08, q * 1.44, q * 0.5), q * 0.25, c);
        cv.dot(x - q * 0.24, y - q * 0.10, q * 0.33, c);
        cv.dot(x + q * 0.22, y - q * 0.02, q * 0.27, c);
    };
    match code {
        0 => sun(cx, cy, s),
        1 | 2 => {
            sun(cx + s * 0.32, cy - s * 0.28, s * 0.72);
            cloud(cx - s * 0.1, cy + s * 0.2, s * 0.85, Col(0.86, 0.88, 0.91, 1.0));
        }
        3 => cloud(cx, cy, s, c),
        45 | 48 => (0..4).for_each(|i| {
            let y = cy - s * 0.42 + s * 0.28 * i as f32;
            cv.line((cx - s * 0.6, y), (cx + s * 0.6, y), s * 0.11, if i % 2 == 0 { c } else { cv.mid() });
        }),
        _ => {
            cloud(cx, cy - s * 0.2, s * 0.92, c);
            let snow = matches!(code, 71..=77 | 85 | 86);
            for i in 0..3 {
                let x = cx + s * 0.36 * (i as f32 - 1.0);
                if snow {
                    cv.dot(x, cy + s * (0.45 + 0.18 * (i % 2) as f32), s * 0.08, c);
                } else if code >= 95 && i == 1 {
                    cv.line((x + s * 0.08, cy + s * 0.32), (x - s * 0.1, cy + s * 0.56), s * 0.1, c);
                    cv.line((x - s * 0.1, cy + s * 0.56), (x + s * 0.1, cy + s * 0.56), s * 0.1, c);
                    cv.line((x + s * 0.1, cy + s * 0.56), (x - s * 0.06, cy + s * 0.82), s * 0.1, c);
                } else {
                    cv.line((x, cy + s * 0.38), (x - s * 0.1, cy + s * 0.68), s * 0.09, cv.text.a(0.8));
                }
            }
        }
    }
}

fn weather(cv: &Cv, ui: &mut Ui, d: &Data, b: R) {
    let Some(w) = &d.weather else {
        let msg = d.weather_error.as_deref().unwrap_or("No city set");
        cv.label(msg, r(P, 18.0, W - 2.0 * P, 22.0), 15.0, SEMI, cv.hi(), Al::L);
        let hint = if d.weather_error.as_deref() == Some("Can't reach the weather service") { "Trying again shortly" } else { "Choose one in Settings" };
        cv.label(hint, r(P, 42.0, W - 2.0 * P, 20.0), 12.0, REG, cv.mid(), Al::L);
        if ui.hit(id("weather", 0), b).clicked {
            ui.acts.push(Act::Settings);
        }
        return;
    };
    sky(cv, w.code, w.day, P + 25.0, 46.0, 25.0);
    let n = format!("{:.0}°", w.temp);
    cv.label(&n, r(P + 64.0, 20.0, 100.0, 48.0), 40.0, SEMI, cv.hi(), Al::L);
    cv.label(&w.city, r(P + 130.0, 19.0, W - 2.0 * P - 130.0, 18.0), 14.0, SEMI, cv.hi(), Al::R);
    cv.label(weather_text(w.code), r(P + 130.0, 37.0, W - 2.0 * P - 130.0, 17.0), 12.0, REG, cv.mid(), Al::R);
    cv.label(&format!("Feels {:.0}°, wind {:.0}", w.feels, w.wind), r(P + 130.0, 54.0, W - 2.0 * P - 130.0, 17.0), 12.0, REG, cv.mid(), Al::R);
    cv.fill(r(P, 82.0, W - 2.0 * P, 1.0), 0.0, cv.text.a(0.12));
    let col = (W - 2.0 * P) / w.days.len().max(1) as f32;
    for (i, (wd, code, hi, lo)) in w.days.iter().enumerate() {
        let x = P + col * i as f32;
        cv.label(if i == 0 { "Today" } else { &fmt::DAYS[*wd as usize % 7][..3] }, r(x, 90.0, col, 16.0), 12.0, REG, cv.mid(), Al::C);
        sky(cv, *code, true, x + col / 2.0, 119.0, 11.0);
        cv.label(&format!("{hi:.0}° {lo:.0}°"), r(x, 135.0, col, 18.0), 12.0, MED, cv.hi(), Al::C);
    }
}

fn processes(cv: &Cv, ui: &mut Ui, w: &Widget, d: &Data) {
    let mem = w.variant == 1;
    header(cv, "Top apps", if mem { "Memory" } else { "CPU" });
    let mut v: Vec<_> = d.s.procs.iter().collect();
    if mem {
        v.sort_by(|a, b| b.mem.cmp(&a.mem));
    } else {
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    }
    let top = v.first().map_or(1.0, |p| if mem { p.mem as f32 } else { p.cpu.max(5.0) }).max(1.0);
    for (i, p) in v.iter().take(5).enumerate() {
        let y = 39.0 + 27.0 * i as f32;
        let k = if mem { p.mem as f32 } else { p.cpu } / top;
        let k = ui.ease(id("proc", i), k, 9.0);
        cv.label(&p.name, r(P, y, 190.0, 18.0), 13.0, MED, cv.hi(), Al::L);
        let val = if mem { fmt::bytes(p.mem) } else { format!("{:.1}%", p.cpu) };
        cv.label(&val, r(P, y, W - 2.0 * P, 18.0), 12.0, REG, cv.mid(), Al::R);
        cv.fill(r(P, y + 20.0, W - 2.0 * P, 2.0), 1.0, cv.text.a(0.10));
        cv.fill(r(P, y + 20.0, ((W - 2.0 * P) * k).max(2.0), 2.0), 1.0, cv.accent.a(0.8));
    }
}

fn calendar(cv: &Cv, d: &Data) {
    let t = &d.now;
    let (y, m) = (t.wYear as i32, t.wMonth.max(1) as u32);
    cv.label(fmt::MONTHS[m as usize - 1], r(P, 14.0, 200.0, 24.0), 17.0, SEMI, cv.hi(), Al::L);
    cv.label(&y.to_string(), r(P, 14.0, W - 2.0 * P, 24.0), 14.0, MED, cv.mid(), Al::R);
    let col = (W - 2.0 * P) / 7.0;
    for i in 0..7 {
        cv.label(&fmt::DAYS[i][..2], r(P + col * i as f32, 46.0, col, 16.0), 12.0, MED, cv.mid(), Al::C);
    }
    let first = fmt::weekday(y, m, 1);
    for day in 1..=fmt::days_in_month(y, m) {
        let c = first + day - 1;
        let b = r(P + col * (c % 7) as f32, 67.0 + 31.5 * (c / 7) as f32, col, 29.0);
        if day == t.wDay as u32 {
            cv.dot(b.cx(), b.cy(), 14.5, cv.accent.a(0.95));
            cv.label(&day.to_string(), b, 13.0, SEMI, Col(0.03, 0.03, 0.04, 1.0), Al::C);
        } else {
            cv.label(&day.to_string(), b, 13.0, REG, if day < t.wDay as u32 { cv.mid() } else { cv.hi() }, Al::C);
        }
    }
}

fn custom(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data) {
    let v = fmt::Vars { s: &d.s, media: &d.media, weather: d.weather.as_ref(), now: &d.now, fahrenheit: cfg.general.fahrenheit };
    let mut y = P;
    if w.lines.is_empty() {
        cv.label("Empty custom widget", r(P, y, W - 2.0 * P, 20.0), 13.0, REG, cv.mid(), Al::L);
    }
    for (i, l) in w.lines.iter().enumerate() {
        let h = line_height(l);
        let b = r(P, y, W - 2.0 * P, h);
        y += h;
        let (tag, rest) = l.split_once(' ').unwrap_or((l.as_str(), ""));
        match tag {
            "#" => cv.label(&v.expand(rest), b, 28.0, SEMI, cv.hi(), Al::L),
            "##" => cv.label(&v.expand(rest), b, 19.0, SEMI, cv.hi(), Al::L),
            "-" => cv.label(&v.expand(rest), b, 12.0, REG, cv.mid(), Al::L),
            "bar" => {
                let k = ui.ease(id("cbar", i), v.number(rest.trim()).unwrap_or(0.0), 9.0);
                cv.level(r(b.x, b.y + 5.0, b.w, 11.0), k / 100.0, cv.accent.a(0.92));
            }
            "graph" => {
                let q = match rest.trim() {
                    "gpu" => &d.s.hist.gpu,
                    "cpu_temp" => &d.s.hist.cpu_temp,
                    "gpu_temp" => &d.s.hist.gpu_temp,
                    "down" => &d.s.hist.down,
                    "up" => &d.s.hist.up,
                    _ => &d.s.hist.cpu,
                };
                let top = if matches!(rest.trim(), "down" | "up") { q.iter().fold(100_000f32, |a, b| a.max(*b)) } else { 100.0 };
                let pts: Vec<f32> = q.iter().map(|x| x / top).collect();
                cv.graph(r(b.x, b.y + 6.0, b.w, b.h - 12.0), &pts, 60, cv.accent.a(0.9));
            }
            _ => cv.label(&v.expand(l), b, 14.0, MED, cv.hi(), Al::L),
        }
    }
}

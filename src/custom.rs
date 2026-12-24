//! Widgets made of lines: the ready-made ones, how a line is drawn, and the editor for them.

use crate::config::{Config, Widget};
use crate::fmt;
use crate::gfx::*;
use crate::ui::*;

const P: f32 = 18.0;
const TEXT: f32 = 14.0;
pub const WIDTH: f32 = 320.0;

pub struct Premade {
    pub name: &'static str,
    lines: &'static [&'static str],
}

const fn p(name: &'static str, lines: &'static [&'static str]) -> Premade {
    Premade { name, lines }
}

pub const PREMADES: &[Premade] = &[
    p("Stats", &["> Stats", "meter cpu", "meter gpu", "meter ram", "meter vram", "rule", "pair Net | ↓ {down}  ↑ {up}", "pair Up | {uptime}"]),
    p("Fetch", &["> Fetch", "pair CPU | {cpu_name}", "pair GPU | {gpu_name}", "pair RAM | {ram_used} / {ram_total}", "pair Temp | {cpu_temp}  {gpu_temp}", "pair Up | {uptime}"]),
    p("Gaming", &["> Game", "meter gpu", "meter vram", "meter cpu", "rule", "pair Power | {gpu_power}", "pair Fan | {gpu_fan}"]),
    p("Time", &["# {time:HH:mm}", "- {time:dddd d MMMM}"]),
    p("Heat", &["pair CPU | {cpu_temp}", "graph cpu_temp", "pair GPU | {gpu_temp}", "graph gpu_temp"]),
    p("Traffic", &["pair Down | {down}", "graph down", "pair Up | {up}", "graph up"]),
    p("Song", &["> Playing", "## {title}", "- {artist}", "bar media"]),
    p("Drive", &["> Disk", "meter disk", "pair Read | {disk_read}", "pair Write | {disk_write}"]),
    p("Note", &["> Note", "Write Anything Here"]),
];

impl Premade {
    pub fn widget(&self) -> Widget {
        Widget { kind: "custom".into(), meter: "text".into(), lines: self.lines.iter().map(|l| l.to_string()).collect(), ..Default::default() }
    }
}

/// What a line can be, and the word it starts with. A line without one is plain text.
const KINDS: &[(&str, &str)] = &[
    ("Text", ""),
    ("Large", "#"),
    ("Medium", "##"),
    ("Dim", "-"),
    ("Prompt", ">"),
    ("Pair", "pair"),
    ("Meter", "meter"),
    ("Bar", "bar"),
    ("Graph", "graph"),
    ("Divider", "rule"),
];
const SOURCES: &[&str] = &["cpu", "gpu", "ram", "vram", "cpu_temp", "gpu_temp", "gpu_fan", "disk", "media"];
const GRAPHS: &[&str] = &["cpu", "gpu", "cpu_temp", "gpu_temp", "down", "up"];

/// Name, value, and what follows it.
const VALUES: &[(&str, &str, &str)] = &[
    ("CPU Load", "cpu", "%"),
    ("CPU Heat", "cpu_temp", ""),
    ("CPU Power", "cpu_power", ""),
    ("CPU Speed", "cpu_clock", ""),
    ("CPU Name", "cpu_name", ""),
    ("GPU Load", "gpu", "%"),
    ("GPU Heat", "gpu_temp", ""),
    ("GPU Power", "gpu_power", ""),
    ("GPU Fan", "gpu_fan", ""),
    ("GPU Name", "gpu_name", ""),
    ("Memory", "ram", "%"),
    ("Memory Used", "ram_used", ""),
    ("Video Memory", "vram", "%"),
    ("Download", "down", ""),
    ("Upload", "up", ""),
    ("Disk Read", "disk_read", ""),
    ("Disk Write", "disk_write", ""),
    ("Uptime", "uptime", ""),
    ("Song", "title", ""),
    ("Artist", "artist", ""),
    ("Time", "time:h:mm tt", ""),
    ("Date", "time:ddd d MMM", ""),
    ("Weather", "weather", ""),
    ("City", "city", ""),
];

fn split(l: &str) -> (&str, &str) {
    let (tag, rest) = l.split_once(' ').unwrap_or((l, ""));
    if !tag.is_empty() && KINDS.iter().any(|k| k.1 == tag) {
        (tag, rest)
    } else {
        ("", l)
    }
}

fn join(tag: &str, rest: &str) -> String {
    if tag.is_empty() { rest.into() } else { format!("{tag} {rest}") }
}

fn height(l: &str) -> f32 {
    match split(l) {
        ("#", _) => 38.0,
        ("##" | ">", _) => 28.0,
        ("meter", _) => 24.0,
        ("graph", _) => 54.0,
        ("-", _) => 20.0,
        ("rule", _) => 14.0,
        ("", "") => 10.0,
        _ => 22.0,
    }
}

pub fn size(w: &Widget) -> (f32, f32) {
    (w.width.unwrap_or(WIDTH), 2.0 * P + w.lines.iter().map(|l| height(l)).sum::<f32>().max(20.0))
}

/// "cpu_temp" as a label: "CPU Temp".
fn title(source: &str) -> String {
    let word = |w: &str| match w {
        "cpu" | "gpu" | "ram" | "vram" => w.to_uppercase(),
        _ => w[..1].to_uppercase() + &w[1..],
    };
    source.split('_').filter(|w| w.is_ascii() && !w.is_empty()).map(word).collect::<Vec<_>>().join(" ")
}

/// The parts of `meter source | label | value`.
fn meter(rest: &str, v: &fmt::Vars) -> (f32, String, String) {
    let mut it = rest.split('|').map(str::trim);
    let source = it.next().unwrap_or("");
    let label = it.next().filter(|s| !s.is_empty()).map_or_else(|| title(source), |s| v.expand(s));
    let n = v.number(source);
    let value = match it.next() {
        Some(t) => v.expand(t),
        None if source.ends_with("_temp") => v.expand(&format!("{{{source}}}")),
        None => {
            let heat = if matches!(source, "cpu" | "gpu") { v.expand(&format!(" {{{source}_temp}}")) } else { String::new() };
            n.map_or("–".into(), |n| format!("{n:.0}%{heat:>5}"))
        }
    };
    (n.unwrap_or(0.0), label, value)
}

pub fn draw(cv: &Cv, ui: &mut Ui, w: &Widget, cfg: &Config, d: &Data) {
    let v = fmt::Vars { s: &d.s, media: &d.media, weather: d.weather.as_ref(), now: &d.now, fahrenheit: cfg.general.fahrenheit };
    let wd = size(w).0 - 2.0 * P;
    let al = match w.align.as_str() {
        "center" => Al::C,
        "right" => Al::R,
        _ => Al::L,
    };
    if w.lines.is_empty() {
        cv.label("Empty Widget", r(P, P, wd, 20.0), TEXT, REG, cv.mid(), al);
    }
    let wide = |s: &str| cv.width(s, TEXT, REG);
    // Meters share their columns, so the bars line up and don't move as figures change.
    let (mut names, mut values) = (0f32, wide("100%"));
    for l in &w.lines {
        if let ("meter", rest) = split(l) {
            let (_, name, value) = meter(rest, &v);
            names = names.max(wide(&name));
            values = values.max(wide(&value));
            if value.contains('°') {
                values = values.max(wide("100%  100°"));
            }
        }
    }
    let mut y = P;
    for (i, l) in w.lines.iter().enumerate() {
        let h = height(l);
        let b = r(P, y, wd, h);
        y += h;
        let (tag, rest) = split(l);
        match tag {
            "#" => cv.label(&v.expand(rest), b, 28.0, SEMI, cv.hi(), al),
            "##" => cv.label(&v.expand(rest), b, 19.0, SEMI, cv.hi(), al),
            "-" => cv.label(&v.expand(rest), b, 12.0, REG, cv.mid(), al),
            ">" => {
                let (b, t) = (r(b.x, b.y - 4.0, b.w, b.h), v.expand(rest));
                let x = b.x + wide("> ");
                cv.label(">", b, TEXT, SEMI, cv.accent.a(0.96), Al::L);
                cv.label(&t, r(x, b.y, b.w, b.h), TEXT, SEMI, cv.hi(), Al::L);
                let end = x + cv.width(&t, TEXT, SEMI) + 5.0;
                if end < b.x + b.w {
                    cv.fill(r(end, b.cy() - 7.5, 8.0, 15.0), 0.0, cv.accent.a(0.85));
                }
            }
            "pair" => {
                let (name, value) = rest.split_once('|').unwrap_or((rest, ""));
                let name = v.expand(name.trim());
                let left = wide(&name) + 12.0;
                cv.label(&name, b, TEXT, REG, cv.mid(), Al::L);
                cv.label(&v.expand(value.trim()), r(b.x + left, b.y, b.w - left, b.h), TEXT, REG, cv.hi(), Al::R);
            }
            "meter" => {
                let (n, name, value) = meter(rest, &v);
                let n = ui.ease(id("cbar", i), n, 9.0);
                cv.label(&name, b, TEXT, REG, cv.mid(), Al::L);
                let bar = b.w - names - values - 22.0;
                if bar > 24.0 {
                    cv.level(r(b.x + names + 12.0, b.cy() - 5.5, bar, 11.0), n / 100.0, cv.accent.a(0.92));
                }
                cv.label(&value, b, TEXT, REG, cv.hi(), Al::R);
            }
            "bar" => {
                let k = ui.ease(id("cbar", i), v.number(rest.trim()).unwrap_or(0.0), 9.0);
                cv.level(r(b.x, b.y + 5.0, b.w, 11.0), k / 100.0, cv.accent.a(0.92));
            }
            "graph" => {
                let hist = &d.s.hist;
                let q = match rest.trim() {
                    "gpu" => &hist.gpu,
                    "cpu_temp" => &hist.cpu_temp,
                    "gpu_temp" => &hist.gpu_temp,
                    "down" => &hist.down,
                    "up" => &hist.up,
                    _ => &hist.cpu,
                };
                let top = if matches!(rest.trim(), "down" | "up") { q.iter().fold(100_000f32, |a, b| a.max(*b)) } else { 100.0 };
                let pts: Vec<f32> = q.iter().map(|x| x / top).collect();
                cv.graph(r(b.x, b.y + 6.0, b.w, b.h - 12.0), &pts, 60, cv.accent.a(0.9));
            }
            "rule" => cv.fill(r(b.x, b.cy() - 0.5, b.w, 1.0), 0.0, cv.text.a(0.22)),
            _ => cv.label(&v.expand(l), b, TEXT, REG, cv.hi(), al),
        }
    }
}

/// Turns a line into the next kind, keeping what it says where that still makes sense.
fn next_kind(l: &str) -> String {
    let (tag, rest) = split(l);
    let at = KINDS.iter().position(|k| k.1 == tag).unwrap_or(0);
    let tag = KINDS[(at + 1) % KINDS.len()].1;
    let source = rest.split('|').next().unwrap_or("").trim();
    match tag {
        "pair" if !rest.contains('|') => format!("pair {rest} | {{cpu}}%"),
        "meter" | "bar" if !SOURCES.contains(&source) => format!("{tag} cpu"),
        "graph" if !GRAPHS.contains(&source) => "graph cpu".into(),
        "" if KINDS[at].1 == "rule" => "Text".into(),
        _ => join(tag, rest),
    }
}

/// Puts a value into line `at`, or into a new line where it can't go there.
fn insert(lines: &mut Vec<String>, at: usize, (name, key, unit): (&str, &str, &str)) {
    if let Some(l) = lines.get_mut(at) {
        let (tag, rest) = split(l);
        match tag {
            "meter" | "bar" if SOURCES.contains(&key) => return *l = format!("{tag} {key}"),
            "graph" if GRAPHS.contains(&key) => return *l = format!("graph {key}"),
            "meter" | "bar" | "graph" | "rule" => {}
            _ => {
                let gap = if rest.is_empty() || rest.ends_with(' ') { "" } else { " " };
                return *l = format!("{l}{gap}{{{key}}}{unit}");
            }
        }
    }
    lines.push(format!("pair {name} | {{{key}}}{unit}"));
}

/// The list of lines, then every value that can go in them. `at` is the line last typed in.
/// Returns where the next setting goes.
pub fn editor(cv: &Cv, ui: &mut Ui, w: &mut Widget, at: &mut usize, x: f32, y: f32, wd: f32) -> f32 {
    let mut y = y;
    let (mut del, mut up) = (None, None);
    for (n, l) in w.lines.iter_mut().enumerate() {
        let (tag, rest) = split(l);
        let name = KINDS.iter().find(|k| k.1 == tag).map_or("Text", |k| k.0);
        let c = r(x, y, 74.0, 32.0);
        let i = id("line-kind", n);
        let hit = ui.hit(i, c);
        let g = ui.glow(i, hit.hover);
        cv.fill(c, 9.0, cv.text.a(0.10 + 0.07 * g));
        cv.label(name, c, 12.0, REG, cv.hi(), Al::C);
        let field = format!("line{n}");
        let mut rest = rest.to_string();
        let tag = tag.to_string();
        if tag != "rule" && ui.input(cv, &field, r(x + 80.0, y, wd - 80.0 - 68.0, 32.0), &mut rest, "An Empty Line Adds Space") {
            *l = join(&tag, &rest);
            ui.changed = true;
        }
        if ui.focus == id(&field, 4) {
            *at = n;
        }
        if hit.clicked {
            *l = next_kind(l);
            *at = n;
            ui.changed = true;
        }
        if n > 0 && ui.icon_button(cv, &format!("up{n}"), '\u{E70E}', r(x + wd - 64.0, y + 1.0, 30.0, 30.0), 10.0) {
            up = Some(n);
        }
        if ui.icon_button(cv, &format!("del{n}"), '\u{E711}', r(x + wd - 32.0, y + 1.0, 30.0, 30.0), 11.0) {
            del = Some(n);
        }
        y += 38.0;
    }
    if let Some(n) = up {
        w.lines.swap(n, n - 1);
        *at = n - 1;
    }
    if let Some(n) = del {
        w.lines.remove(n);
    }
    if up.or(del).is_some() {
        ui.focus = 0;
        ui.changed = true;
    }
    if w.lines.len() < 24 && ui.button(cv, "Add Line", r(x, y, 100.0, 30.0), false) {
        w.lines.push(String::new());
        *at = w.lines.len() - 1;
        ui.changed = true;
    }
    cv.label("Left Button: What The Line Is.", r(x + 112.0, y, wd - 112.0, 30.0), 12.0, REG, cv.mid(), Al::L);
    y += 42.0;
    cv.label("Click A Value To Put It In The Line You Last Edited", r(x, y, wd, 18.0), 12.0, REG, cv.mid(), Al::L);
    y += 24.0;
    let cw = (wd - 12.0) / 3.0;
    for (n, v) in VALUES.iter().enumerate() {
        let c = r(x + (cw + 6.0) * (n % 3) as f32, y + 32.0 * (n / 3) as f32, cw, 26.0);
        let i = id("value", n);
        let hit = ui.hit(i, c);
        let g = ui.glow(i, hit.hover);
        cv.fill(c, 8.0, cv.text.a(0.06 + 0.10 * g));
        cv.label(v.0, c, 12.0, REG, cv.hi(), Al::C);
        if hit.clicked && w.lines.len() < 24 {
            insert(&mut w.lines, *at, *v);
            *at = (*at).min(w.lines.len() - 1);
            ui.changed = true;
        }
    }
    y + 32.0 * VALUES.len().div_ceil(3) as f32 + 12.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_change_kind_and_take_values() {
        let mut l = "hello there".to_string();
        for _ in 0..KINDS.len() {
            l = next_kind(&l);
        }
        assert_eq!(split(&l).0, "", "goes round to plain text");
        assert_eq!(split("## a b"), ("##", "a b"));
        assert_eq!(split("barely"), ("", "barely"));

        let mut v = vec!["meter cpu".to_string(), "Load".into()];
        insert(&mut v, 0, ("Memory", "ram", "%"));
        insert(&mut v, 1, ("CPU load", "cpu", "%"));
        insert(&mut v, 0, ("Song", "title", ""));
        assert_eq!(v, ["meter ram", "Load {cpu}%", "pair Song | {title}"]);
        insert(&mut v, 99, ("Uptime", "uptime", ""));
        assert_eq!(v[3], "pair Uptime | {uptime}");
    }

    #[test]
    fn ready_made_widgets_only_use_values_that_exist() {
        for l in PREMADES.iter().flat_map(|p| p.lines) {
            let (tag, rest) = split(l);
            match tag {
                "meter" | "bar" => assert!(SOURCES.contains(&rest), "{l}"),
                "graph" => assert!(GRAPHS.contains(&rest), "{l}"),
                _ => {
                    for k in rest.split('{').skip(1).filter_map(|s| s.split('}').next()) {
                        assert!(k.starts_with("time:") || VALUES.iter().any(|v| v.1 == k) || k == "ram_total", "{l}");
                    }
                }
            }
        }
    }
}

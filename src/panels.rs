//! Shell surfaces: the taskbar, what opens from it (Start, clock, controls, window previews,
//! labels), and the optional top bar.

use crate::config::Config;
use crate::fmt;
use crate::gfx::*;
use crate::looks::{self, Mark, Shape};
use crate::net::{NetCmd, Network};
use crate::shell::{search, sum, AppEntry};
use crate::ui::*;
use crate::widgets::{heat, transport};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// An app that wants attention.
const CALL: Col = Col(1.0, 0.62, 0.27, 1.0);
/// Text sizes shared by everything here: captions, body, headings.
const T1: f32 = 12.0;
const T2: f32 = 13.0;
const T3: f32 = 15.0;
const DARK: Col = Col(0.03, 0.03, 0.04, 1.0);
const AMBER: Col = Col(1.0, 0.76, 0.36, 1.0);

// ---------------------------------------------------------------- top bar

pub fn bar(cv: &Cv, ui: &mut Ui, w: f32, cfg: &Config, d: &Data) {
    let h = cfg.bar.height;
    let b = r(0.0, 0.0, w, h);
    let tint = Col::hex(&cfg.theme.tint).unwrap_or(Col(0.0, 0.0, 0.0, 1.0));
    cv.fill(b, 0.0, tint.a(cfg.theme.opacity));
    cv.fill(r(0.0, 0.0, w, h * 0.5), 0.0, WHITE.a(0.035 * cfg.theme.gloss));
    cv.fill(r(0.0, h - 1.0, w, 1.0), 0.0, WHITE.a(0.22 * cfg.theme.rim));

    let chip = |ui: &mut Ui, name: &str, c: R| {
        let i = id(name, 9);
        let hit = ui.hit(i, c);
        let g = ui.glow(i, hit.hover);
        cv.fill(r(c.x, 3.0, c.w, h - 6.0), 6.0, cv.text.a(0.13 * g));
        hit
    };

    let start = r(6.0, 0.0, 36.0, h);
    if chip(ui, "start", start).clicked {
        ui.acts.push(Act::Start);
    }
    logo(cv, r(start.cx() - 8.0, h / 2.0 - 8.0, 16.0, 16.0), &cfg.dock.start_icon);
    if cfg.bar.show_title {
        cv.label(&d.title, r(52.0, 0.0, w * 0.32, h), T2, REG, cv.hi(), Al::L);
    }

    let mut x = w - 8.0;
    let mut take = |width: f32| {
        x -= width;
        r(x, 0.0, width, h)
    };

    let time = fmt::time(&d.now, &cfg.bar.clock_format);
    let c = take(cv.width(&time, T2, REG) + 20.0);
    if chip(ui, "clock", c).clicked {
        ui.acts.push(Act::Clock);
    }
    cv.label(&time, c, T2, REG, cv.hi(), Al::C);

    let c = take(36.0);
    if chip(ui, "controls", c).clicked {
        ui.acts.push(Act::Controls);
    }
    wheel_volume(ui, d, c);
    cv.icon(net_glyph(d), c, 15.0, cv.hi());

    if let Some(p) = d.s.battery {
        cv.label(&format!("{p}%"), take(44.0), T1, REG, cv.hi(), Al::C);
    }

    if cfg.bar.show_stats {
        let f = cfg.general.fahrenheit;
        let mut stat = |name: &str, v: String, t: Option<f32>, wd: f32| {
            let c = take(wd);
            cv.label(name, r(c.x, 0.0, 34.0, h), T1, REG, cv.mid(), Al::L);
            cv.label(&v, r(c.x + 30.0, 0.0, 44.0, h), T1, SEMI, cv.hi(), Al::L);
            if t.is_some() {
                cv.label(&fmt::temp(t, f), r(c.x + 66.0, 0.0, 40.0, h), T1, SEMI, heat(cv, t, &cfg.general), Al::L);
            }
        };
        stat("NET", format!("{}/s", fmt::rate_short(d.s.down)), None, 92.0);
        stat("RAM", format!("{:.0}%", d.s.ram_pct()), None, 76.0);
        stat("GPU", d.s.gpu.map_or("–".into(), |v| format!("{v:.0}%")), d.s.gpu_temp, 110.0);
        stat("CPU", format!("{:.0}%", d.s.cpu), d.s.cpu_temp, 110.0);
    }

    if cfg.bar.show_media && d.media.active && x - w * 0.36 > 260.0 {
        let tw = cv.width(&d.media.title, T1, REG).min(190.0);
        let c = {
            x -= tw + 118.0;
            r(x, 0.0, tw + 118.0, h)
        };
        transport(cv, ui, d, c.x + 42.0, h / 2.0, 11.0);
        cv.label(&d.media.title, r(c.x + 84.0, 0.0, tw + 2.0, h), T1, REG, cv.hi(), Al::L);
    }
}

fn volume_glyph(d: &Data) -> char {
    match () {
        _ if d.muted || d.volume < 0.005 => '\u{E74F}',
        _ if d.volume < 0.34 => '\u{E993}',
        _ if d.volume < 0.67 => '\u{E994}',
        _ => '\u{E995}',
    }
}

fn signal_glyph(n: &Network) -> char {
    match n.signal {
        0..=25 => '\u{E872}',
        26..=50 => '\u{E873}',
        51..=75 => '\u{E874}',
        _ => '\u{E701}',
    }
}

fn net_glyph(d: &Data) -> char {
    match d.net.network() {
        Some(n) => signal_glyph(n),
        None if d.net.online => '\u{E839}',
        None => '\u{F384}',
    }
}

fn wheel_volume(ui: &mut Ui, d: &Data, b: R) {
    if ui.over(b) && ui.wheel != 0.0 {
        let to = ((d.volume + ui.wheel * 0.02) * 50.0).round() / 50.0;
        ui.acts.push(Act::Volume(to.clamp(0.0, 1.0)));
    }
}

// ---------------------------------------------------------------- Start button

/// The Start button's picture: the waving four-colour flag, the Windows 11 tiles, or plain.
pub fn logo(cv: &Cv, b: R, kind: &str) {
    if kind != "classic" {
        let (q, gap) = (b.w * 0.46, b.w * 0.08);
        for (n, (i, j)) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].into_iter().enumerate() {
            let c = if kind == "plain" { cv.hi() } else { [Col(0.44, 0.83, 1.0, 1.0), Col(0.25, 0.70, 0.98, 1.0), Col(0.20, 0.66, 0.96, 1.0), Col(0.04, 0.50, 0.87, 1.0)][n] };
            cv.fill(r(b.x + (q + gap) * i, b.y + (q + gap) * j, q, q), b.w * 0.045, c);
        }
        return;
    }
    // Each pane is half a wave wide: the left ones arch up, the right ones sag.
    const WAVE: f32 = 0.075;
    let at = |u: f32, v: f32, lift: f32| (b.x + b.w * (u * 0.90 + 0.10 * (1.0 - v)), b.y + b.h * (0.08 + v * 0.84 - lift));
    let gap = 0.026;
    for (right, low, c) in [(false, false, "#F25022"), (true, false, "#7FBA00"), (false, true, "#00A4EF"), (true, true, "#FFB900")] {
        let half = |second: bool| if second { (0.5 + gap, 1.0) } else { (0.0, 0.5 - gap) };
        let ((u0, u1), (v0, v1)) = (half(right), half(low));
        let bend = WAVE / 0.75 * if right { -1.0 } else { 1.0 };
        let (a, z) = (u0 + (u1 - u0) / 3.0, u0 + (u1 - u0) * 2.0 / 3.0);
        let straight = |p: (f32, f32), q: (f32, f32)| [p, q, q];
        cv.blob(
            at(u0, v0, 0.0),
            &[
                [at(a, v0, bend), at(z, v0, bend), at(u1, v0, 0.0)],
                straight(at(u1, v0, 0.0), at(u1, v1, 0.0)),
                [at(z, v1, bend), at(a, v1, bend), at(u0, v1, 0.0)],
                straight(at(u0, v1, 0.0), at(u0, v0, 0.0)),
            ],
            Col::hex(c).unwrap_or(WHITE),
        );
    }
}

// ---------------------------------------------------------------- taskbar

/// Where things on the taskbar go, in layout units.
pub struct Plan {
    pub w: f32,
    pub h: f32,
    /// The visible bar inside the window.
    pub plate: R,
    x: f32,
    step: f32,
    icon: f32,
    tray: f32,
    clock: f32,
    two_lines: bool,
}

/// Width of the strip at the far right that shows the desktop.
const CORNER: f32 = 9.0;

pub fn plan(g: &Gfx, cfg: &Config, d: &Data) -> Plan {
    let look = looks::find(&cfg.dock.look);
    let want = cfg.dock.icon_size;
    let (h, plate_h) = match look.shape {
        _ if look.tall > 0.0 => (look.tall, look.tall),
        Shape::Full => ((want + 16.0).max(48.0), (want + 16.0).max(48.0)),
        Shape::Float => ((want + 14.0).max(43.0) + 3.0, (want + 14.0).max(43.0)),
        Shape::Dock => ((want + 14.0).max(42.0) + 3.0, (want + 14.0).max(42.0)),
    };
    let (top, bottom) = clock_text(cfg, d);
    let two_lines = !bottom.is_empty() && plate_h >= 38.0;
    let line = |s: &str| g.text_width(&cfg.theme.font, s, T1, REG);
    let clock = line(&top).max(if two_lines { line(&bottom) } else { 0.0 }).ceil() + 20.0;
    let tray = clock + 72.0 + if d.s.battery.is_some() { 36.0 } else { 0.0 } + if cfg.tweaks.hide_taskbar { 26.0 } else { 0.0 } + CORNER;
    let n = d.dock.len() as f32 + 1.0;
    let icon = want.min(plate_h - 12.0);
    let step = icon + 14.0;
    let fit = |space: f32| step.min(space / n);
    if look.shape == Shape::Dock {
        let pad = (look.glass.radius.min(plate_h / 2.0) * 0.4).max(5.0);
        let step = fit(d.screen_w - 40.0 - tray - 2.0 * pad);
        let w = 2.0 * pad + step * n + 18.0 + tray;
        return Plan { w, h, plate: r(0.0, 0.0, w, plate_h), x: pad, step, icon: icon.min(step - 4.0), tray: w - pad - tray, clock, two_lines };
    }
    let side = if look.shape == Shape::Float { 8.0 } else { 0.0 };
    let plate = r(side, 0.0, d.screen_w - 2.0 * side, plate_h);
    let end = plate.x + plate.w - if side > 0.0 { 6.0 } else { 0.0 };
    let (lo, hi) = (plate.x + 6.0, end - tray - 18.0);
    let step = fit(hi - lo);
    let x = if cfg.dock.align == "left" { lo } else { (d.screen_w / 2.0 - step * n / 2.0).min(hi - step * n).max(lo) };
    Plan { w: d.screen_w, h, plate, x, step, icon: icon.min(step - 4.0), tray: end - tray, clock, two_lines }
}

fn clock_text(cfg: &Config, d: &Data) -> (String, String) {
    (fmt::time(&d.now, &cfg.dock.clock_top), fmt::time(&d.now, &cfg.dock.clock_bottom))
}

/// An app being dragged along the taskbar.
struct Carry {
    key: String,
    grab: f32,
    from: f32,
    moved: bool,
}

#[derive(Default)]
pub struct Taskbar {
    carry: Option<Carry>,
}

/// The bar itself, without anything on it.
pub fn dock_glass(cv: &Cv, p: &Plan, cfg: &Config, d: &Data) {
    let look = looks::find(&cfg.dock.look);
    if look.name == looks::OWN {
        cv.glass(p.plate, look.glass.radius.min(p.plate.h / 2.0), &cfg.theme, cfg.theme.opacity);
    } else if look.shape == Shape::Full {
        let edge = look.glass.edge;
        looks::Glass { edge: ("#FFFFFF", 0.0), ..look.glass }.draw(cv, p.plate, d.win_accent, 1.0);
        cv.fill(r(0.0, 0.0, p.w, 1.0), 0.0, looks::ink(edge.0, d.win_accent).a(edge.1));
    } else {
        look.glass.draw(cv, p.plate, d.win_accent, 1.0);
    }
}

pub fn dock(cv: &Cv, ui: &mut Ui, st: &mut Taskbar, p: &Plan, cfg: &Config, d: &Data, front: isize) {
    let look = looks::find(&cfg.dock.look);
    let accent = d.win_accent;
    let mut hover = None;
    let mut busy = tray(cv, ui, cfg, d, p);

    // Buttons reach the screen edge, so a pointer pushed against it still hits them.
    let cell = |x: f32| r(x, 0.0, p.step, p.h);
    let plate_of = |c: R| {
        let q = r(c.x + 2.0, p.plate.y + 4.0, c.w - 4.0, p.plate.h - 8.0);
        if look.plate.radius < 90.0 {
            return q;
        }
        let s = q.w.min(q.h);
        r(q.cx() - s / 2.0, q.cy() - s / 2.0, s, s)
    };
    let lift = if matches!(look.mark, Mark::Line(..) | Mark::Under(_)) { 1.5 } else { 0.0 };
    let icon_of = |c: R| r(c.cx() - p.icon / 2.0, p.plate.cy() - p.icon / 2.0 - lift, p.icon, p.icon);

    // Start
    let c = cell(p.x);
    let i = id("dock-start", 0);
    let hit = ui.hit(i, c);
    let g = ui.glow(i, hit.hover);
    let q = plate_of(c);
    let old = match look.name {
        "WinXP" => Some(["#7ED57E", "#3DB43D", "#1F7A25"]),
        "WinXP Zune" => Some(["#F08A45", "#D76A27", "#772E01"]),
        _ => None,
    };
    if let Some(s) = old {
        let col = |n: usize| Col::hex(s[n]).unwrap_or(WHITE).mix(WHITE, 0.10 * g);
        cv.shade(r(c.x, p.plate.y, c.w, p.plate.h), 6.0, &[(0.0, col(0)), (0.18, col(1)), (0.75, col(1)), (1.0, col(2))]);
    } else {
        cv.fill(q, look.plate.radius.min(q.h / 2.0), looks::ink(look.plate.color, accent).a(look.plate.idle));
        cv.fill(q, look.plate.radius.min(q.h / 2.0), cv.text.a(0.10 * g + if hit.held { 0.06 } else { 0.0 }));
    }
    let k = p.icon * 0.88;
    let zoom = 1.0 + 0.06 * g - if hit.held { 0.08 } else { 0.0 };
    cv.zoomed(zoom, c.cx(), p.plate.cy(), || logo(cv, r(c.cx() - k / 2.0, p.plate.cy() - k / 2.0, k, k), &cfg.dock.start_icon));
    if hit.hover {
        busy = true;
        if ui.right {
            ui.acts.push(Act::BarMenu);
        }
    }
    if hit.clicked {
        ui.acts.push(Act::Start);
    }

    // Apps
    let x0 = p.x + p.step;
    if !ui.down && !ui.released {
        st.carry = None;
    }
    if let Some(m) = &mut st.carry {
        m.moved |= (ui.mouse.0 - m.from).abs() > 6.0;
    }
    let mut order: Vec<usize> = (0..d.dock.len()).collect();
    let mut held = None;
    if let Some(m) = st.carry.as_ref().filter(|m| m.moved) {
        if let Some(from) = d.dock.iter().position(|i| i.key == m.key) {
            let last = order.len() as f32 - 1.0;
            let x = (ui.mouse.0 - m.grab - x0).clamp(-p.step * 0.5, p.step * (last + 0.5));
            order.remove(from);
            order.insert((x / p.step).round().clamp(0.0, last) as usize, from);
            held = Some((from, x));
        }
    }
    let mut slots: Vec<(usize, usize)> = order.iter().copied().enumerate().collect();
    slots.sort_by_key(|s| held.is_some_and(|h| h.0 == s.1)); // the carried one is drawn on top
    for (slot, n) in slots {
        let item = &d.dock[n];
        let i = id(&item.key, 0);
        let carried = held.filter(|h| h.0 == n);
        let off = match carried {
            // Remembered, so it glides from here into its slot when let go.
            Some((_, x)) => {
                ui.values.insert(i ^ 0x3, x);
                x
            }
            None => ui.ease(i ^ 0x3, slot as f32 * p.step, 20.0),
        };
        let c = cell(x0 + off);
        let hit = ui.hit(i, c);
        let g = ui.glow(i, hit.hover || carried.is_some());
        let running = !item.windows.is_empty();
        let on = item.windows.contains(&front);
        let q = plate_of(c);
        let pl = &look.plate;
        let radius = pl.radius.min(q.h / 2.0);
        let a = ui.ease(i ^ 0x71, if on { pl.on } else if running { pl.run } else { pl.idle }, 18.0);
        cv.fill(q, radius, looks::ink(pl.color, accent).a(a));
        cv.fill(q, radius, cv.text.a(0.09 * g));
        let call = ui.ease(i ^ 0xCA11, item.calling as u8 as f32, 8.0);
        cv.fill(q, radius, CALL.a(0.34 * call));
        if pl.edge > 0.0 && a > 0.02 {
            cv.stroke(q.inset(0.5), (radius - 0.5).max(0.0), 1.0, cv.text.a(pl.edge * (0.5 + 0.5 * (a / pl.on.max(0.01)).min(1.0))));
        }
        let ic = icon_of(c);
        let zoom = 1.0 + 0.07 * g - if hit.held && carried.is_none() { 0.08 } else { 0.0 };
        cv.zoomed(zoom, ic.cx(), ic.cy(), || app_icon(cv, d, &item.key, &item.name, ic));
        if running {
            let (lit, dim) = (looks::ink(look.mark_color.0, accent), looks::ink(look.mark_color.1, accent));
            let t = ui.ease(i ^ 0x99, on as u8 as f32, 18.0);
            let foot = q.y + q.h;
            match look.mark {
                Mark::None => {}
                Mark::Line(wide, small, thick) => {
                    let wd = (small + (wide - small) * t).min(q.w);
                    cv.fill(r(c.cx() - wd / 2.0, foot - thick, wd, thick), thick / 2.0, dim.mix(lit, t).mix(CALL, call));
                }
                Mark::Under(thick) => cv.fill(r(c.x + 1.0, p.plate.y + p.plate.h - thick, c.w - 2.0, thick), 0.0, dim.a(0.75).mix(lit, t).mix(CALL, call)),
                Mark::Ring(wd) => cv.stroke(q.inset(wd / 2.0), (radius - wd / 2.0).max(0.0), wd, dim.a(0.8).mix(lit, t).mix(CALL, call)),
            }
        }
        if ui.pressed && hit.hover {
            st.carry = Some(Carry { key: item.key.clone(), grab: ui.mouse.0 - c.x, from: ui.mouse.0, moved: false });
        }
        if hit.hover && held.is_none() {
            busy = true;
            hover = Some((item.name.clone(), c.cx(), Some(n)));
            if ui.right {
                ui.acts.push(Act::DockMenu(n));
            }
            if ui.middle {
                ui.acts.push(Act::Open(item.key.clone()));
            }
        }
        if hit.clicked && held.is_none() {
            match item.windows.as_slice() {
                [] => ui.acts.push(Act::Open(item.key.clone())),
                [one] => ui.acts.push(Act::Activate(*one)),
                many => {
                    // Several windows: step to the one after whichever is in front.
                    let next = many.iter().position(|h| *h == front).map_or(0, |p| (p + 1) % many.len());
                    ui.acts.push(Act::Focus(many[next]));
                }
            }
        }
    }
    if ui.released {
        if held.is_some() {
            ui.acts.push(Act::Order(order.iter().map(|n| d.dock[*n].key.clone()).collect()));
        }
        st.carry = None;
    }
    if ui.right && !busy && ui.inside {
        ui.acts.push(Act::BarMenu);
    }
    ui.acts.push(Act::Hover(hover.filter(|_| ui.inside && held.is_none())));
}

/// The tray icons, each where Windows' invisible pop-up has it. `at` is the window's corner.
pub fn tray_icons(cv: &Cv, size: (f32, f32), at: (i32, i32), scale: f32, cfg: &Config, d: &Data, t: &crate::tray::Shown, maps: &[Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>]) {
    looks::menu_plate(cv, r(0.0, 0.0, size.0, size.1), &cfg.dock.panel_look, &cfg.theme, d.win_accent);
    for (n, (i, m)) in t.icons.iter().zip(maps).enumerate() {
        let b = r((i.at.left - at.0) as f32 / scale, (i.at.top - at.1) as f32 / scale, (i.at.right - i.at.left) as f32 / scale, (i.at.bottom - i.at.top) as f32 / scale);
        if t.hot == Some(n) {
            cv.fill(b.inset(-9.0), 8.0, cv.text.a(0.12));
        }
        if let Some(m) = m {
            cv.image(m, b, 0.0, 1.0);
        }
    }
}

/// Right end of the taskbar. Returns whether the pointer is on one of its buttons.
fn tray(cv: &Cv, ui: &mut Ui, cfg: &Config, d: &Data, p: &Plan) -> bool {
    let mut x = p.tray;
    let mut busy = false;
    // Lines between the parts: Start, the apps, the tray arrow, Wi-Fi with volume, the clock.
    let line = |x: f32| cv.fill(r(x - 0.5, p.plate.cy() - 10.0, 1.0, 20.0), 0.5, cv.text.a(0.30));
    line(p.x + p.step);
    line(p.tray - 9.0);
    let mut take = |ui: &mut Ui, name: &str, wd: f32| {
        let c = r(x, 0.0, wd, p.h);
        x += wd;
        let hit = ui.hit(id(name, 12), c);
        let g = ui.glow(id(name, 12), hit.hover);
        cv.fill(r(c.x, p.plate.y + 4.0, c.w, p.plate.h - 8.0), 6.0, cv.text.a(0.12 * g));
        busy |= hit.hover;
        (r(c.x, p.plate.y, c.w, p.plate.h), hit)
    };
    if cfg.tweaks.hide_taskbar {
        let (c, hit) = take(ui, "t-tray", 26.0);
        cv.icon('\u{E70E}', c, 10.0, cv.hi());
        if hit.clicked {
            ui.acts.push(Act::PeekTaskbar);
        }
        line(c.x + c.w);
    }
    // One button: both icons open the same menu.
    let icons = 72.0;
    let (c, hit) = take(ui, "t-controls", icons + if d.s.battery.is_some() { 36.0 } else { 0.0 });
    line(c.x + c.w);
    cv.icon(net_glyph(d), r(c.x + 7.0, c.y, 28.0, c.h), 16.0, cv.hi());
    cv.icon(volume_glyph(d), r(c.x + 37.0, c.y, 28.0, c.h), 16.0, cv.hi());
    if let Some(b) = d.s.battery {
        cv.label(&format!("{b}%"), r(c.x + icons - 4.0, c.y, 36.0, c.h), T1, REG, cv.hi(), Al::L);
    }
    if hit.clicked {
        ui.acts.push(Act::Controls);
    }
    let (top, bottom) = clock_text(cfg, d);
    let (c, hit) = take(ui, "t-clock", p.clock);
    let right = r(c.x, c.y, c.w - 10.0, c.h);
    if p.two_lines {
        cv.label(&top, r(right.x, c.cy() - 17.0, right.w, 17.0), T1, REG, cv.hi(), Al::R);
        cv.label(&bottom, r(right.x, c.cy() - 0.5, right.w, 17.0), T1, REG, cv.hi(), Al::R);
    } else {
        cv.label(&top, right, T1, REG, cv.hi(), Al::R);
    }
    if hit.clicked {
        ui.acts.push(Act::Clock);
    }
    wheel_volume(ui, d, r(p.tray, 0.0, p.w - p.tray, p.h));

    // Show desktop: out to the very corner of the screen.
    let c = r(x, 0.0, p.w - x, p.h);
    let hit = ui.hit(id("t-desktop", 12), c);
    let g = ui.glow(id("t-desktop", 12), hit.hover);
    cv.fill(r(x + 3.0, p.plate.cy() - p.plate.h * (0.16 + 0.10 * g), 1.0 + g, p.plate.h * (0.32 + 0.20 * g)), 0.5, cv.text.a(0.40 + 0.5 * g));
    if hit.hover {
        busy = true;
    }
    if hit.clicked {
        ui.acts.push(Act::ShowDesktop);
    }
    busy
}

pub fn app_icon(cv: &Cv, d: &Data, key: &str, name: &str, b: R) {
    if key.starts_with("ms-settings:") {
        return cv.icon('\u{E713}', b, b.w * 0.72, cv.mid());
    }
    match d.icons.get(key) {
        Some(i) => cv.image(&i, b, 0.0, 1.0),
        None => {
            cv.fill(b, b.w * 0.24, cv.text.a(0.10));
            let c: String = name.chars().take(1).collect();
            cv.label(&c.to_uppercase(), b, b.w * 0.46, SEMI, cv.mid(), Al::C);
        }
    }
}

// ---------------------------------------------------------------- labels and window previews

pub fn tip_size(text: f32) -> (f32, f32) {
    (text.ceil() + 22.0, 28.0)
}

pub fn tip(cv: &Cv, w: f32, h: f32, cfg: &Config, d: &Data, text: &str) {
    let cv = &menu_ink(cv, &cfg.dock.panel_look);
    looks::menu_plate(cv, r(0.0, 0.0, w, h), &cfg.dock.panel_look, &cfg.theme, d.win_accent);
    cv.label(text, r(0.0, 0.0, w, h), T1, REG, cv.hi(), Al::C);
}

/// One window of the app under the pointer.
pub struct Shot {
    pub hwnd: isize,
    pub title: String,
    /// Width over height.
    pub shape: f32,
}

const SHOT_H: f32 = 124.0;
const HEAD: f32 = 28.0;

/// Size of the preview strip, and for each window its cell and the box for its live picture.
pub fn preview_plan(shots: &[Shot], max_w: f32) -> ((f32, f32), Vec<(R, R)>) {
    let pad = 8.0;
    let wide = |s: &Shot, k: f32| (SHOT_H * k * s.shape).clamp(130.0 * k, 224.0 * k);
    let total = |k: f32| shots.iter().map(|s| wide(s, k) + 2.0 * pad).sum::<f32>() + 12.0;
    let mut k = 1.0;
    while total(k) > max_w && k > 0.3 {
        k -= 0.02;
    }
    let mut x = 6.0;
    let cells = shots
        .iter()
        .map(|s| {
            let w = wide(s, k);
            let c = r(x, 6.0, w + 2.0 * pad, HEAD + SHOT_H * k + pad);
            x += c.w;
            let (iw, ih) = if w / s.shape <= SHOT_H * k { (w, w / s.shape) } else { (SHOT_H * k * s.shape, SHOT_H * k) };
            (c, r(c.cx() - iw / 2.0, c.y + HEAD + (SHOT_H * k - ih) / 2.0, iw, ih))
        })
        .collect();
    ((x + 6.0, HEAD + SHOT_H * k + pad + 12.0), cells)
}

pub fn preview(cv: &Cv, ui: &mut Ui, size: (f32, f32), shots: &[Shot], cells: &[(R, R)], cfg: &Config, d: &Data) {
    let cv = &menu_ink(cv, &cfg.dock.panel_look);
    looks::menu_plate(cv, r(0.0, 0.0, size.0, size.1), &cfg.dock.panel_look, &cfg.theme, d.win_accent);
    for (s, (c, shot)) in shots.iter().zip(cells) {
        let i = id("shot", s.hwnd as usize);
        let x = r(c.x + c.w - 28.0, c.y + 3.0, 23.0, 23.0);
        let on_x = ui.over(x);
        let hit = ui.hit(i, *c);
        let g = ui.glow(i, hit.hover);
        cv.fill(*c, 8.0, cv.text.a(0.11 * g));
        cv.label(&s.title, r(c.x + 10.0, c.y, c.w - 40.0, HEAD), T1, REG, cv.hi(), Al::L);
        cv.fill(*shot, 0.0, Col(0.0, 0.0, 0.0, 0.35));
        let gx = ui.glow(i ^ 5, on_x);
        cv.fill(x, 5.0, Col(0.90, 0.22, 0.20, gx));
        cv.icon('\u{E8BB}', x, 9.0, cv.text.a(0.35 + 0.6 * g));
        if hit.clicked || (hit.hover && ui.middle) {
            ui.acts.push(if on_x || ui.middle { Act::CloseWindow(s.hwnd) } else { Act::Focus(s.hwnd) });
        }
    }
}

// ---------------------------------------------------------------- menus

/// Text is white on every named style; only "Nihonium" follows the text colour of the theme.
fn menu_ink<'a>(cv: &'a Cv, look: &str) -> Cv<'a> {
    let mut c = cv.again();
    if looks::menu(look).is_some() {
        c.text = WHITE;
    }
    c
}

fn hours(cfg: &Config) -> &'static str {
    if cfg.dock.clock_top.contains('H') { "HH:mm" } else { "h:mm tt" }
}

/// Month shown in the clock menu, counted from the current one.
#[derive(Default)]
pub struct Cal {
    off: i32,
}

pub const CLOCK: (f32, f32) = (320.0, 398.0);

pub fn clock_menu(cv: &Cv, ui: &mut Ui, st: &mut Cal, cfg: &Config, d: &Data) {
    let (w, h) = CLOCK;
    let p = 20.0;
    let cv = &menu_ink(cv, &cfg.dock.panel_look);
    looks::menu_plate(cv, r(0.0, 0.0, w, h), &cfg.dock.panel_look, &cfg.theme, d.win_accent);
    if ui.key(VK_ESCAPE) {
        ui.acts.push(Act::CloseSelf);
    }
    let time = fmt::time(&d.now, hours(cfg));
    let face = cv.g.pick(&[&cfg.theme.display, &cv.font], &time);
    cv.on_line(&face, &time, w / 2.0, 62.0, 42.0, REG, cv.hi(), cv.hi(), 0.0);
    cv.label(&fmt::time(&d.now, "dddd, d MMMM"), r(p, 76.0, w - 2.0 * p, 20.0), T2, REG, cv.mid(), Al::C);

    let t = &d.now;
    let months = t.wYear as i32 * 12 + t.wMonth.max(1) as i32 - 1 + st.off;
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) as u32 + 1);
    let col = (w - 2.0 * p) / 7.0;
    let top = 116.0;
    let back = ui.hit(id("month", 0), r(p, top, 180.0, 28.0));
    cv.label(&format!("{} {y}", fmt::MONTHS[m as usize - 1]), r(p + col / 2.0 - 7.0, top, 200.0, 28.0), T3, SEMI, cv.hi(), Al::L);
    if ui.icon_button(cv, "prev-month", '\u{E76B}', r(w - p - 2.0 * col + 6.0, top, 28.0, 28.0), 11.0) {
        st.off -= 1;
    }
    if ui.icon_button(cv, "next-month", '\u{E76C}', r(w - p - col + 6.0, top, 28.0, 28.0), 11.0) {
        st.off += 1;
    }
    if back.clicked {
        st.off = 0;
    }
    if ui.over(r(0.0, top, w, h - top)) && ui.wheel != 0.0 {
        st.off -= ui.wheel.signum() as i32;
    }
    st.off = st.off.clamp(-1200, 1200);
    for i in 0..7 {
        cv.label(&fmt::DAYS[i][..2], r(p + col * i as f32, top + 38.0, col, 18.0), T1, REG, cv.text.a(0.55), Al::C);
    }
    // Six full weeks, so the menu keeps its shape from month to month.
    let first = fmt::weekday(y, m, 1) as i32;
    let days = fmt::days_in_month(y, m) as i32;
    let before = if m == 1 { 31 } else { fmt::days_in_month(y, m - 1) as i32 };
    for c in 0..42 {
        let b = r(p + col * (c % 7) as f32, top + 62.0 + 34.0 * (c / 7) as f32, col, 32.0);
        let day = c - first + 1;
        if day < 1 || day > days {
            let other = if day < 1 { before + day } else { day - days };
            cv.label(&other.to_string(), b, T2, REG, cv.text.a(0.26), Al::C);
            continue;
        }
        let today = st.off == 0 && day == t.wDay as i32;
        if today {
            cv.dot(b.cx(), b.cy(), 15.0, cv.accent.a(0.95));
        }
        cv.label(&day.to_string(), b, T2, if today { SEMI } else { REG }, if today { DARK } else { cv.hi() }, Al::C);
    }
}

// ---------------------------------------------------------------- controls

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Page {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    Output,
}

#[derive(Default)]
pub struct Controls {
    pub page: Page,
    /// The network a password is being typed for.
    join: Option<String>,
    key: String,
}

const CW: f32 = 332.0;
const ROW: f32 = 46.0;
const LINK: f32 = 44.0;

/// Breaks a sentence into lines that fit `w`.
fn wrap(g: &Gfx, font: &str, s: &str, w: f32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in s.split_whitespace() {
        match out.last_mut() {
            Some(l) if g.text_width(font, &format!("{l} {word}"), T1, REG) <= w => *l += &format!(" {word}"),
            _ => out.push(word.into()),
        }
    }
    out
}

pub fn controls_size(g: &Gfx, st: &Controls, cfg: &Config, d: &Data) -> (f32, f32) {
    let error = match wrap(g, &cfg.theme.font, &d.net.error, CW - 40.0).len() {
        0 => 0.0,
        n => n as f32 * 17.0 + 10.0,
    };
    let rows = match st.page {
        Page::Main => return (CW, 244.0 + error),
        Page::Wifi => d.net.networks.len(),
        Page::Bluetooth => d.net.devices.len(),
        Page::Output => d.net.outputs.len(),
    };
    (CW, 58.0 + ROW * rows.clamp(1, 7) as f32 + if st.join.is_some() { ROW } else { 0.0 } + LINK + error)
}

pub fn controls(cv: &Cv, ui: &mut Ui, st: &mut Controls, size: (f32, f32), cfg: &Config, d: &Data) {
    let (w, h) = size;
    let p = 20.0;
    let cv = &menu_ink(cv, &cfg.dock.panel_look);
    looks::menu_plate(cv, r(0.0, 0.0, w, h), &cfg.dock.panel_look, &cfg.theme, d.win_accent);
    if ui.key(VK_ESCAPE) {
        if st.join.take().is_some() {
            st.key.clear();
        } else if st.page != Page::Main {
            st.page = Page::Main;
        } else {
            ui.acts.push(Act::CloseSelf);
        }
        ui.keys.clear();
        ui.animating = true;
    }
    let error = wrap(cv.g, &cfg.theme.font, &d.net.error, CW - 40.0);
    let foot = h - if error.is_empty() { 0.0 } else { error.len() as f32 * 17.0 + 10.0 };
    for (n, l) in error.iter().enumerate() {
        cv.label(l, r(p, foot + 17.0 * n as f32, w - 2.0 * p, 17.0), T1, REG, AMBER, Al::L);
    }
    if st.page != Page::Main {
        return page(cv, ui, st, r(0.0, 0.0, w, foot), d);
    }
    let line = |y: f32| cv.fill(r(p, y, w - 2.0 * p, 1.0), 0.0, cv.text.a(0.10));
    let n = &d.net;
    let on_off = |v: Option<bool>| match v {
        Some(true) => "On",
        Some(false) => "Off",
        None => "No Adapter",
    };
    let wifi = match n.network() {
        _ if n.busy == "Wi-Fi" => "Switching",
        Some(x) if n.wifi == Some(true) => x.ssid.as_str(),
        None if n.wifi == Some(true) => "Not Connected",
        _ => on_off(n.wifi),
    };
    let linked: Vec<&str> = n.devices.iter().filter(|x| x.connected).map(|x| x.name.as_str()).collect();
    let blue = match linked.as_slice() {
        _ if n.busy == "Bluetooth" => "Switching".to_string(),
        _ if n.bluetooth != Some(true) => on_off(n.bluetooth).to_string(),
        [] => "Nothing Connected".into(),
        [one] => one.to_string(),
        [one, more @ ..] => format!("{one} +{}", more.len()),
    };
    let radios = [
        ("Wi-Fi", '\u{E701}', wifi, n.wifi, Page::Wifi, NetCmd::Wifi as fn(bool) -> NetCmd),
        ("Bluetooth", '\u{E702}', blue.as_str(), n.bluetooth, Page::Bluetooth, NetCmd::Bluetooth as fn(bool) -> NetCmd),
    ];
    for (k, (name, glyph, state, on, to, set)) in radios.into_iter().enumerate() {
        let y = 8.0 + 54.0 * k as f32;
        let b = r(8.0, y, w - 16.0, 52.0);
        let on_switch = on.is_some() && ui.over(r(w - p - 64.0, y, 48.0, 52.0));
        let hit = ui.hit(id(name, 60), if on_switch { R::default() } else { b });
        let g = ui.glow(id(name, 60), hit.hover);
        cv.fill(b, 9.0, cv.text.a(0.07 * g));
        cv.icon(glyph, r(p - 2.0, y, 24.0, 52.0), 17.0, if on == Some(true) { cv.hi() } else { cv.low() });
        cv.label(name, r(p + 36.0, y + 8.0, 160.0, 18.0), T2, SEMI, cv.hi(), Al::L);
        cv.label(state, r(p + 36.0, y + 26.0, 168.0, 17.0), T1, REG, cv.mid(), Al::L);
        cv.icon('\u{E76C}', r(w - p - 12.0, y, 14.0, 52.0), 10.0, cv.text.a(0.5 + 0.4 * g));
        if let Some(o) = on {
            if ui.toggle(cv, name, o, w - p - 58.0, y + 15.0) {
                ui.acts.push(Act::Net(set(!o)));
            } else if hit.clicked {
                st.page = to;
                ui.acts.push(Act::Net(NetCmd::Look));
            }
        }
    }
    line(121.0);
    // Sound
    let y = 126.0;
    if ui.icon_button(cv, "mute", volume_glyph(d), r(p - 6.0, y + 8.0, 32.0, 32.0), 17.0) {
        ui.acts.push(Act::Mute(!d.muted));
    }
    let v = if d.muted { 0.0 } else { d.volume };
    if let Some(n) = ui.slider(cv, "volume", r(p + 36.0, y + 17.0, w - 2.0 * p - 36.0 - 66.0, 14.0), v) {
        ui.acts.push(Act::Volume(n));
    } else {
        wheel_volume(ui, d, r(0.0, y, w, 48.0));
    }
    cv.label(&format!("{:.0}%", v * 100.0), r(w - p - 60.0, y, 38.0, 48.0), T1, REG, cv.hi(), Al::R);
    if ui.icon_button(cv, "outputs", '\u{E76C}', r(w - p - 19.0, y + 10.0, 28.0, 28.0), 10.0) {
        st.page = Page::Output;
        ui.acts.push(Act::Net(NetCmd::Look));
    }
    line(179.0);
    // Small switches
    let cw = (w - 24.0) / 3.0;
    for (k, (glyph, name, on)) in [('\u{EC32}', "Awake", d.awake), ('\u{F7ED}', "Snip", false), ('\u{E713}', "Settings", false)].into_iter().enumerate() {
        let c = r(12.0 + cw * k as f32, 186.0, cw, 50.0);
        let hit = ui.hit(id(name, 31), c);
        let g = ui.glow(id(name, 31), hit.hover);
        cv.fill(c.inset(1.0), 9.0, cv.text.a(if on { 0.12 } else { 0.0 } + 0.08 * g));
        let ink = cv.text.a(if on { 0.96 } else { 0.66 + 0.3 * g });
        cv.icon(glyph, r(c.x, c.y + 7.0, cw, 22.0), 16.0, ink);
        cv.label(name, r(c.x, c.y + 29.0, cw, 16.0), T1, REG, ink, Al::C);
        if hit.clicked {
            match k {
                0 => ui.acts.push(Act::Awake(!d.awake)),
                1 => ui.acts.extend([Act::CloseSelf, Act::Snip]),
                _ => ui.acts.extend([Act::CloseSelf, Act::Settings]),
            }
        }
    }
}

/// The list of networks, devices or outputs behind one row of the control menu.
fn page(cv: &Cv, ui: &mut Ui, st: &mut Controls, b: R, d: &Data) {
    let p = 20.0;
    let n = &d.net;
    let (title, on) = match st.page {
        Page::Wifi => ("Wi-Fi", n.wifi),
        Page::Bluetooth => ("Bluetooth", n.bluetooth),
        _ => ("Sound Output", None),
    };
    if ui.icon_button(cv, "back", '\u{E76B}', r(12.0, 11.0, 32.0, 32.0), 12.0) {
        st.page = Page::Main;
        st.join = None;
        ui.animating = true;
        return;
    }
    cv.label(title, r(52.0, 11.0, 180.0, 32.0), T3, SEMI, cv.hi(), Al::L);
    if let Some(o) = on {
        if ui.toggle(cv, title, o, b.w - p - 38.0, 16.0) {
            ui.acts.push(Act::Net(if st.page == Page::Wifi { NetCmd::Wifi(!o) } else { NetCmd::Bluetooth(!o) }));
        }
    }

    // glyph, name, note, lit, can be clicked
    let list: Vec<(char, &str, &str, bool, bool)> = match st.page {
        Page::Wifi => {
            let note = |x: &Network| match () {
                _ if x.connected => "Connected",
                _ if x.saved => "Saved",
                _ if x.secured => "Locked",
                _ => "Open",
            };
            n.networks.iter().map(|x| (signal_glyph(x), x.ssid.as_str(), note(x), x.connected, true)).collect()
        }
        Page::Bluetooth => {
            let glyph = |x: &crate::net::Device| match x.class {
                _ if x.audio => '\u{E7F6}',
                2 => '\u{E8EA}',
                5 => '\u{E765}',
                _ => '\u{E702}',
            };
            n.devices.iter().map(|x| (glyph(x), x.name.as_str(), if x.connected { "Connected" } else { "" }, x.connected, x.audio)).collect()
        }
        _ => n.outputs.iter().map(|x| ('\u{E7F5}', x.name.as_str(), "", x.current, true)).collect(),
    };
    let extra = if st.join.is_some() { ROW } else { 0.0 };
    let view = r(8.0, 54.0, b.w - 16.0, b.h - 54.0 - LINK - 4.0);
    if list.is_empty() {
        let why = match (st.page, on) {
            (Page::Wifi | Page::Bluetooth, Some(false)) => "Turned Off",
            (Page::Wifi, _) if n.blocked => "Needs Location Turned On In Windows",
            (Page::Wifi, _) => "Looking For Networks",
            (Page::Bluetooth, _) => "No Paired Devices",
            _ => "No Sound Outputs",
        };
        cv.label(why, view, T1, REG, cv.mid(), Al::C);
    }
    let off = ui.scroll(cv, title, view, list.len() as f32 * ROW + extra);
    ui.clip = Some(view);
    cv.clip(view, || {
        let mut y = view.y - off;
        for (k, (glyph, name, note, lit, can)) in list.iter().enumerate() {
            let c = r(view.x, y, view.w, ROW);
            y += ROW;
            let i = id(name, 70 + k);
            let hit = ui.hit(i, c);
            let g = ui.glow(i, hit.hover && *can);
            cv.fill(c.inset(1.0), 8.0, cv.text.a(if *lit { 0.10 } else { 0.0 } + 0.07 * g));
            cv.icon(*glyph, r(c.x + 10.0, c.y, 24.0, c.h), 16.0, if *lit { cv.hi() } else { cv.mid() });
            let note = match () {
                _ if n.busy == *name => "Working",
                _ if hit.hover && *can && st.page != Page::Output => if *lit { "Disconnect" } else { "Connect" },
                _ => note,
            };
            let nw = if note.is_empty() { 0.0 } else { cv.width(note, T1, REG) + 12.0 };
            cv.label(name, r(c.x + 44.0, c.y, c.w - 58.0 - nw, c.h), T2, if *lit { SEMI } else { REG }, cv.hi(), Al::L);
            cv.label(note, r(c.x, c.y, c.w - 14.0, c.h), T1, REG, cv.mid(), Al::R);
            if *lit && st.page == Page::Output {
                cv.icon('\u{E73E}', r(c.x + c.w - 32.0, c.y, 20.0, c.h), 12.0, cv.hi());
            }
            if hit.clicked && *can && n.busy.is_empty() {
                match st.page {
                    Page::Wifi => {
                        let x = &n.networks[k];
                        st.key.clear();
                        st.join = None;
                        if x.connected {
                            ui.acts.push(Act::Net(NetCmd::Leave));
                        } else if x.secured && !x.saved {
                            st.join = Some(x.ssid.clone());
                            ui.focus = id("wifi-key", 4);
                            ui.caret = 0;
                        } else {
                            ui.acts.push(Act::Net(NetCmd::Join(x.ssid.clone(), String::new())));
                        }
                    }
                    Page::Bluetooth => ui.acts.push(Act::Net(NetCmd::Device(name.to_string(), !lit))),
                    _ if !*lit => ui.acts.push(Act::Net(NetCmd::Output(n.outputs[k].id.clone()))),
                    _ => {}
                }
            }
            if st.page == Page::Wifi && st.join.as_deref() == Some(*name) {
                let enter = ui.key(VK_RETURN);
                ui.secret = true;
                ui.input(cv, "wifi-key", r(c.x + 10.0, y + 4.0, c.w - 114.0, 34.0), &mut st.key, "Password");
                ui.secret = false;
                let go = ui.button(cv, "Connect", r(c.x + c.w - 96.0, y + 4.0, 86.0, 34.0), true);
                if (go || enter) && st.key.chars().count() >= 8 {
                    ui.acts.push(Act::Net(NetCmd::Join(name.to_string(), std::mem::take(&mut st.key))));
                    st.join = None;
                }
                y += ROW;
            }
        }
    });
    ui.clip = None;
    let (more, page) = match st.page {
        Page::Wifi if n.blocked => ("Location Settings", "ms-settings:privacy-location"),
        Page::Wifi => ("More Wi-Fi Settings", "ms-settings:network-wifi"),
        Page::Bluetooth => ("Pair A New Device", "ms-settings:bluetooth"),
        _ => ("Volume Mixer", "ms-settings:apps-volume"),
    };
    cv.fill(r(p, b.h - LINK - 1.0, b.w - 2.0 * p, 1.0), 0.0, cv.text.a(0.10));
    let c = r(8.0, b.h - LINK + 3.0, b.w - 16.0, LINK - 9.0);
    let hit = ui.hit(id("more", 0), c);
    let g = ui.glow(id("more", 0), hit.hover);
    cv.fill(c, 8.0, cv.text.a(0.07 * g));
    cv.label(more, r(p, c.y, 240.0, c.h), T2, REG, cv.text.a(0.78 + 0.18 * g), Al::L);
    if hit.clicked {
        ui.acts.extend([Act::Open(page.into()), Act::CloseSelf]);
    }
}

// ---------------------------------------------------------------- Start

#[derive(Default)]
pub struct Start {
    query: String,
    pick: usize,
    power: bool,
}

pub const START: (f32, f32) = (580.0, 620.0);

pub fn start(cv: &Cv, ui: &mut Ui, st: &mut Start, cfg: &Config, d: &Data) {
    let (w, h) = START;
    let p = 22.0;
    let cv = &menu_ink(cv, &cfg.dock.start_look);
    looks::menu_plate(cv, r(0.0, 0.0, w, h), &cfg.dock.start_look, &cfg.theme, d.win_accent);
    ui.focus = id("query", 0);
    let (enter, up, down) = (ui.key(VK_RETURN), ui.key(VK_UP), ui.key(VK_DOWN));
    if ui.key(VK_ESCAPE) {
        if st.power {
            st.power = false;
        } else if !st.query.is_empty() {
            st.query.clear();
        } else {
            ui.acts.push(Act::CloseSelf);
        }
    }
    let row = r(p, 20.0, w - 2.0 * p, 38.0);
    let side = r(row.x + row.w - 38.0, row.y, 38.0, 38.0);
    if st.power {
        let cw = (row.w - 38.0) / 4.0;
        for (k, (name, act)) in [("Lock", Power::Lock), ("Sleep", Power::Sleep), ("Restart", Power::Restart), ("Shut Down", Power::Off)].into_iter().enumerate() {
            if ui.button(cv, name, r(row.x + cw * k as f32, row.y, cw - 8.0, row.h), false) {
                ui.acts.extend([Act::CloseSelf, Act::Power(act)]);
            }
        }
        if ui.icon_button(cv, "power-back", '\u{E711}', side, 12.0) {
            st.power = false;
            ui.animating = true;
        }
    } else {
        let f = r(row.x, row.y, row.w - 46.0, row.h);
        if ui.edit(&mut st.query) {
            st.pick = 0;
            ui.values.insert(id("apps", 5), 0.0);
            ui.animating = true;
        }
        cv.fill(f, 9.0, cv.text.a(0.08));
        cv.stroke(f.inset(0.5), 8.5, 1.0, cv.text.a(0.12));
        cv.icon('\u{E721}', r(f.x + 8.0, f.y, 26.0, f.h), 14.0, cv.mid());
        let q = st.query.clone();
        ui.text_line(cv, &q, "Search", r(f.x + 40.0, f.y, f.w - 52.0, f.h), T2, true);
        if ui.icon_button(cv, "power", '\u{E7E8}', side, 15.0) {
            st.power = true;
            ui.animating = true;
        }
    }

    let view = r(p - 8.0, 70.0, w - 2.0 * p + 16.0, h - 82.0);
    let mut run: Option<String> = None;
    let mut menu: Option<(String, String)> = None;
    if st.query.trim().is_empty() {
        let mut pins: Vec<(String, String)> = d.dock.iter().filter(|i| i.pinned).map(|i| (i.name.clone(), i.key.clone())).collect();
        for k in &cfg.dock.start_pins {
            let name = d.apps.iter().find(|a| a.key == *k).map(|a| a.name.clone());
            if let Some(name) = name.filter(|n| !pins.iter().any(|p| p.0 == *n)) {
                pins.push((name, k.clone()));
            }
        }
        let all: Vec<&AppEntry> = d.apps.iter().filter(|a| !a.is_setting()).collect();
        // Five in a row leaves room for a name like "Microsoft Store" in full.
        let per = 5;
        let (pw, ph) = ((view.w - 8.0) / per as f32, 90.0);
        let (aw, ah) = ((view.w - 8.0) / 2.0, 40.0);
        let grid = pins.len().div_ceil(per) as f32 * ph;
        let head = if pins.is_empty() { 4.0 } else { 38.0 };
        let y0 = view.y - ui.scroll(cv, "apps", view, grid + head + all.len().div_ceil(2) as f32 * ah);
        ui.clip = Some(view);
        cv.clip(view, || {
            let mut cell = |ui: &mut Ui, c: R, name: &str, key: &str, tall: bool| {
                if c.y > view.y + view.h || c.y + c.h < view.y {
                    return;
                }
                let i = id(key, if tall { 40 } else { 41 });
                let hit = ui.hit(i, c.inset(1.0));
                let g = ui.glow(i, hit.hover);
                cv.fill(c.inset(1.0), 9.0, cv.text.a(0.10 * g));
                let ink = cv.text.a(0.84 + 0.14 * g);
                if tall {
                    app_icon(cv, d, key, name, r(c.cx() - 18.0, c.y + 14.0, 36.0, 36.0));
                    cv.label(name, r(c.x + 2.0, c.y + 58.0, c.w - 4.0, 18.0), T1, REG, ink, Al::C);
                } else {
                    app_icon(cv, d, key, name, r(c.x + 10.0, c.cy() - 12.0, 24.0, 24.0));
                    cv.label(name, r(c.x + 46.0, c.y, c.w - 56.0, c.h), T2, REG, ink, Al::L);
                }
                if hit.clicked {
                    run = Some(key.into());
                }
                if hit.hover && ui.right {
                    menu = Some((key.into(), name.into()));
                }
            };
            for (n, (name, key)) in pins.iter().enumerate() {
                cell(ui, r(view.x + pw * (n % per) as f32, y0 + ph * (n / per) as f32, pw, ph), name, key, true);
            }
            let y1 = y0 + grid + head;
            for (n, a) in all.iter().enumerate() {
                cell(ui, r(view.x + aw * (n % 2) as f32, y1 + ah * (n / 2) as f32, aw, ah), &a.name, &a.key, false);
            }
            if !pins.is_empty() {
                cv.label("All Apps", r(view.x + 10.0, y0 + grid + 10.0, 200.0, 20.0), T1, REG, cv.mid(), Al::L);
            }
        });
        ui.clip = None;
        if d.apps.is_empty() {
            cv.label("Loading Your Apps", r(view.x, view.y + grid + head, view.w, 120.0), T2, REG, cv.mid(), Al::C);
        }
    } else {
        let found: Vec<&AppEntry> = search(&d.apps, &st.query, 10);
        let answer = sum(&st.query);
        // The web is only offered when nothing on this PC matches.
        let web = found.is_empty() && answer.is_none();
        let first = answer.is_some() as usize;
        let total = found.len() + first + web as usize;
        if down {
            st.pick = (st.pick + 1) % total;
        }
        if up {
            st.pick = (st.pick + total - 1) % total;
        }
        st.pick = st.pick.min(total - 1);
        for n in 0..total {
            let c = r(view.x, view.y + 48.0 * n as f32, view.w, 46.0);
            let hit = ui.hit(id("result", n), c);
            let on = n == st.pick;
            let g = ui.glow(id("result", n), hit.hover);
            cv.fill(c, 9.0, cv.text.a(if on { 0.13 } else { 0.07 * g }));
            let icon = r(c.x + 11.0, c.y + 9.0, 28.0, 28.0);
            let go = hit.clicked || (on && enter);
            let text = |s: &str, note: &str| {
                cv.label(s, r(c.x + 52.0, c.y, c.w - 52.0 - 130.0, c.h), T3, REG, cv.hi(), Al::L);
                cv.label(note, r(c.x, c.y, c.w - 14.0, c.h), T1, REG, cv.mid(), Al::R);
            };
            if let Some(a) = answer.as_ref().filter(|_| n == 0) {
                cv.label("=", icon, 21.0, REG, cv.mid(), Al::C);
                text(a, "Enter Copies It");
                if go {
                    ui.acts.extend([Act::Copy(a.clone()), Act::CloseSelf]);
                }
            } else if let Some(a) = found.get(n - first) {
                app_icon(cv, d, &a.key, &a.name, icon);
                text(&a.name, if a.is_setting() { "Windows Setting" } else { "" });
                if go {
                    run = Some(a.key.clone());
                }
                if hit.hover && ui.right && !a.is_setting() {
                    menu = Some((a.key.clone(), a.name.clone()));
                }
            } else {
                cv.icon('\u{E774}', icon, 18.0, cv.mid());
                text(&format!("Search The Web For {}", st.query.trim()), "");
                if go {
                    let q: String = st.query.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                    run = Some(format!("https://www.google.com/search?q={q}"));
                }
            }
        }
    }
    if let Some((key, name)) = menu {
        ui.acts.push(Act::AppMenu(key, name));
    }
    if let Some(k) = run {
        ui.acts.extend([Act::Open(k), Act::CloseSelf]);
    }
}

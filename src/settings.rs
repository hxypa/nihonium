//! The settings window. Changes apply immediately; there is no save button.

use crate::config::*;
use crate::fmt;
use crate::gfx::*;
use crate::layouts::{arrange, template, LAYOUTS};
use crate::looks::{self, Glass, Look, Mark, Shape, LOOKS, MENUS};
use crate::panels::{app_icon, logo};
use crate::services::Update;
use crate::ui::*;
use crate::custom::{self, PREMADES};
use crate::widgets::{self, glyph, kind, KINDS, PARTS};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub const SIZE: (f32, f32) = (940.0, 660.0);
const SIDE: f32 = 178.0;

const PAGES: &[(&str, char)] = &[
    ("Presets", '\u{E80A}'),
    ("Widgets", '\u{F246}'),
    ("Styles", '\u{E771}'),
    ("Glass", '\u{E790}'),
    ("Fonts", '\u{E8D2}'),
    ("Taskbar", '\u{E90E}'),
    ("Shortcuts", '\u{E765}'),
    ("System", '\u{E9D9}'),
];
pub const WIDGETS: usize = 1;
pub const TASKBAR: usize = 5;

const ACCENTS: &[&str] = &["#FFFFFF", "#8FB4FF", "#6FE3D2", "#9BE27A", "#FFC95C", "#FF8A5C", "#FF6F91", "#C79BFF"];
const TINTS: &[&str] = &["#050608", "#000000", "#14161A", "#060B1E", "#04140F", "#120605", "#12081C"];

/// Name, what it is, title font, text font.
const FONT_SETS: &[(&str, &str, &str, &str)] = &[
    ("Mixed", "Arrancar And Consolas", "Arrancar", "Consolas"),
    ("Terminal", "Consolas", "Consolas", "Consolas"),
    ("Pixel", "Departure Mono", "Departure Mono", "Departure Mono"),
    ("Classy", "Arrancar And Palatino", "Arrancar", "Palatino Linotype"),
];
const TERMINAL: &[&str] = &["Consolas", "Cascadia Mono", "JetBrains Mono", "Geist Mono", "Lucida Console"];
const PIXEL: &[&str] = &["Departure Mono", "Monocraft", "VT323", "Pixelify Sans"];
const CLASSY: &[&str] = &["Arrancar", "Palatino Linotype", "Georgia", "Constantia", "Sitka Display", "Gabriola"];

pub const REPO: &str = "https://github.com/hxypa/nihonium";

#[derive(Default)]
pub struct Settings {
    pub page: usize,
    pub pick: Option<u32>,
    pub adding: bool,
    /// Line of a custom widget that a clicked value goes into.
    line: usize,
    /// Which list the Styles page shows.
    styles: usize,
    /// What a click on a font changes: titles and text, titles, or text.
    fonts: usize,
    /// Name being typed for a new preset.
    name: String,
}

/// Lays out label + control rows down a column.
struct Form<'a, 'b> {
    cv: &'a Cv<'b>,
    ui: &'a mut Ui,
    x: f32,
    y: f32,
    w: f32,
}

const NAME: f32 = 176.0;

impl Form<'_, '_> {
    fn title(&mut self, s: &str) {
        self.cv.label(s, r(self.x, self.y, self.w, 24.0), 15.0, SEMI, self.cv.hi(), Al::L);
        self.y += 34.0;
    }
    fn note(&mut self, s: &str) {
        self.cv.label(s, r(self.x, self.y, self.w, 18.0), 12.0, REG, self.cv.mid(), Al::L);
        self.y += 24.0;
    }
    /// Tells how to add a font that can't be shipped with Nihonium.
    fn get_font(&mut self, name: &str, why: &str, url: &str) {
        let (cv, b) = (self.cv, r(self.x, self.y, self.w, 78.0));
        cv.fill(b, 10.0, cv.text.a(0.05));
        cv.label(why, r(b.x + 14.0, b.y + 8.0, b.w - 28.0, 20.0), 12.0, REG, cv.hi(), Al::L);
        if self.ui.button(cv, &format!("Get {name}"), r(b.x + 14.0, b.y + 36.0, 130.0, 30.0), false) {
            self.ui.acts.push(Act::Open(url.into()));
        }
        if self.ui.button(cv, "Open Fonts Folder", r(b.x + 154.0, b.y + 36.0, 150.0, 30.0), false) {
            self.ui.acts.push(Act::FontsFolder);
        }
        cv.label("Drop The Font File In; It Loads By Itself.", r(b.x + 318.0, b.y + 36.0, b.w - 330.0, 30.0), 12.0, REG, cv.mid(), Al::L);
        self.y += 94.0;
    }
    fn gap(&mut self, h: f32) {
        self.y += h;
    }
    fn name(&self, s: &str, h: f32) {
        self.cv.label(s, r(self.x, self.y, NAME - 6.0, h), 13.0, REG, self.cv.hi(), Al::L);
    }
    fn toggle(&mut self, s: &str, v: &mut bool) -> bool {
        self.cv.label(s, r(self.x, self.y, self.w - 50.0, 26.0), 13.0, REG, self.cv.hi(), Al::L);
        let c = self.ui.toggle(self.cv, s, *v, self.x + self.w - 40.0, self.y + 2.0);
        self.y += 36.0;
        if c {
            *v = !*v;
            self.ui.changed = true;
        }
        c
    }
    fn slider(&mut self, s: &str, v: &mut f32, lo: f32, hi: f32, show: impl Fn(f32) -> String) -> bool {
        self.name(s, 26.0);
        let b = r(self.x + NAME, self.y + 6.0, self.w - NAME - 62.0, 14.0);
        let new = self.ui.slider(self.cv, s, b, (*v - lo) / (hi - lo));
        self.cv.label(&show(*v), r(self.x, self.y, self.w, 26.0), 13.0, REG, self.cv.mid(), Al::R);
        self.y += 36.0;
        if let Some(n) = new {
            *v = lo + n * (hi - lo);
            self.ui.changed = true;
        }
        new.is_some()
    }
    fn choice(&mut self, s: &str, items: &[&str], cur: usize) -> Option<usize> {
        self.name(s, 30.0);
        // More than four choices wrap, so no name is ever cut short.
        let per = if items.len() > 4 { 3 } else { items.len() };
        let mut n = None;
        for (row, part) in items.chunks(per).enumerate() {
            let b = r(self.x + NAME, self.y, (self.w - NAME) * part.len() as f32 / per as f32, 30.0);
            let at = self.ui.segments(self.cv, &format!("{s}{row}"), b, part, cur.wrapping_sub(row * per));
            n = n.or(at.map(|i| i + row * per));
            self.y += 34.0;
        }
        self.y += 7.0;
        if n.is_some() {
            self.ui.changed = true;
        }
        n
    }
    /// A choice between values that are stored by name.
    fn named(&mut self, s: &str, items: &[(&str, &str)], v: &mut String) -> bool {
        let names: Vec<&str> = items.iter().map(|i| i.0).collect();
        let cur = items.iter().position(|i| i.1 == v.as_str()).unwrap_or(99);
        let n = self.choice(s, &names, cur);
        if let Some(n) = n {
            *v = items[n].1.into();
        }
        n.is_some()
    }
    fn color(&mut self, s: &str, cols: &[&str], v: &mut String) {
        self.name(s, 30.0);
        if let Some(c) = self.ui.swatches(self.cv, s, self.x + NAME, self.y + 4.0, cols, v) {
            *v = c;
            self.ui.changed = true;
        }
        let b = r(self.x + self.w - 90.0, self.y, 90.0, 30.0);
        if self.ui.input(self.cv, &format!("{s} hex"), b, v, "#RRGGBB") {
            self.ui.changed = true;
        }
        self.y += 41.0;
    }
    fn text(&mut self, s: &str, v: &mut String, hint: &str) -> bool {
        self.name(s, 32.0);
        let c = self.ui.input(self.cv, s, r(self.x + NAME, self.y, self.w - NAME, 32.0), v, hint);
        self.y += 41.0;
        self.ui.changed |= c;
        c
    }
    /// A clickable picture with an outline that shows whether it is the one in use.
    fn card(&mut self, key: &str, n: usize, face: R, radius: f32, on: bool) -> (bool, f32) {
        let i = id(key, n);
        let hit = self.ui.hit(i, r(face.x, face.y, face.w, face.h + 24.0));
        (hit.clicked, self.ui.glow(i, hit.hover)).also(|(_, g)| {
            if on || *g > 0.01 {
                self.cv.stroke(face.inset(-3.0), radius + 3.0, if on { 2.0 } else { 1.5 }, self.cv.text.a(if on { 0.95 } else { 0.40 * *g }));
            }
        })
    }
    fn caption(&self, s: &str, face: R, on: bool, g: f32) {
        self.cv.label(s, r(face.x + 1.0, face.y + face.h + 6.0, face.w - 2.0, 18.0), 12.0, if on { SEMI } else { REG }, self.cv.text.a(if on { 0.96 } else { 0.72 + 0.24 * g }), Al::L);
    }
}

trait Also: Sized {
    fn also(self, f: impl FnOnce(&Self)) -> Self {
        f(&self);
        self
    }
}
impl<T> Also for T {}

fn pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// Where card `n` of a grid goes.
fn grid(x: f32, y: f32, w: f32, per: usize, gap: f32, h: f32, pitch: f32, n: usize) -> R {
    let cw = (w - gap * (per - 1) as f32) / per as f32;
    r(x + (cw + gap) * (n % per) as f32, y + pitch * (n / per) as f32, cw, h)
}

/// A dusk scene behind the previews. The streaks show how much a style lets through.
fn wallpaper(cv: &Cv, b: R, radius: f32) {
    let c = |s| Col::hex(s).unwrap_or(WHITE);
    cv.shade(b, radius, &[(0.0, c("#1C2747")), (0.55, c("#4A4470")), (1.0, c("#A8675F"))]);
    cv.clip_round(b, radius, || {
        for i in 0..7 {
            let x = b.x + b.w * (i as f32 * 0.17 - 0.1);
            cv.line((x, b.y + b.h), (x + b.h * 0.9, b.y), 3.0, WHITE.a(0.10));
        }
    });
}

pub fn draw(cv: &Cv, ui: &mut Ui, st: &mut Settings, cfg: &mut Config, d: &Data) {
    let (w, h) = SIZE;
    let radius = 18.0;
    // Settings must stay readable whatever the theme, so its glass is never thin.
    cv.glass(r(0.0, 0.0, w, h), radius, &cfg.theme, cfg.theme.opacity.max(0.80));
    cv.fill(r(SIDE, 1.0, 1.0, h - 2.0), 0.0, cv.text.a(0.09));

    // The same tile as the program's icon.
    let tile = r(18.0, 20.0, 28.0, 28.0);
    cv.fill(tile, 7.0, cv.text.a(0.10));
    cv.stroke(tile.inset(0.5), 6.5, 1.0, cv.text.a(0.45));
    cv.text_in("Consolas", "Nh", tile, 17.0, 700, cv.hi(), Al::C);
    cv.label("Nihonium", r(52.0, 20.0, 100.0, 28.0), 17.0, SEMI, cv.hi(), Al::L);

    for (i, (name, icon)) in PAGES.iter().enumerate() {
        let b = r(12.0, 68.0 + 40.0 * i as f32, SIDE - 24.0, 36.0);
        let hit = ui.hit(id("page", i), b);
        let g = ui.glow(id("page", i), hit.hover);
        let on = st.page == i;
        cv.fill(b, 9.0, cv.text.a(if on { 0.13 } else { 0.06 * g }));
        cv.icon(*icon, r(b.x + 8.0, b.y, 24.0, b.h), 15.0, if on { cv.hi() } else { cv.mid() });
        cv.label(name, r(b.x + 42.0, b.y, 110.0, b.h), 13.0, if on { SEMI } else { REG }, if on { cv.hi() } else { cv.mid() }, Al::L);
        if hit.clicked {
            st.page = i;
            ui.focus = 0;
            ui.values.insert(id("page-body", 5), 0.0);
        }
    }
    if ui.button(cv, "Quit Nihonium", r(12.0, h - 46.0, SIDE - 24.0, 32.0), false) {
        ui.acts.push(Act::Quit);
    }
    if ui.icon_button(cv, "close", '\u{E8BB}', r(w - 44.0, 12.0, 30.0, 30.0), 11.0) || (ui.key(VK_ESCAPE) && ui.focus == 0) {
        ui.acts.push(Act::CloseSelf);
    }
    let enter = ui.key(VK_RETURN);
    if ui.key(VK_ESCAPE) || (enter && ui.focus != id("preset-name", 4)) {
        ui.focus = 0;
    }

    st.page = st.page.min(PAGES.len() - 1);
    cv.label(PAGES[st.page].0, r(SIDE + 28.0, 18.0, 300.0, 34.0), 21.0, SEMI, cv.hi(), Al::L);
    if st.page == WIDGETS {
        widget_page(cv, ui, st, cfg, d, r(SIDE + 28.0, 64.0, w - SIDE - 56.0, h - 84.0));
        return;
    }
    let view = r(SIDE + 20.0, 58.0, w - SIDE - 28.0, h - 72.0);
    let key = id("content", st.page * 10 + if st.page == 2 { st.styles } else { 0 });
    let height = *ui.values.get(&key).unwrap_or(&0.0);
    let off = ui.scroll(cv, "page-body", view, height);
    ui.clip = Some(view);
    let mut end = 0.0;
    cv.clip(view, || {
        let mut f = Form { cv, ui, x: SIDE + 28.0, y: 66.0 - off, w: w - SIDE - 64.0 };
        match st.page {
            0 => presets(&mut f, st, cfg, d, view, enter),
            2 => styles(&mut f, st, cfg, d, view),
            3 => glass(&mut f, cfg),
            4 => fonts(&mut f, st, cfg, d),
            5 => taskbar(&mut f, cfg, d),
            6 => shortcuts(&mut f, cfg, d),
            _ => system(&mut f, cfg, d),
        }
        end = f.y + off - view.y + 14.0;
    });
    ui.clip = None;
    if (end - height).abs() > 0.5 {
        ui.values.insert(key, end);
        ui.animating = true;
    }
}

// ---------------------------------------------------------------- presets

fn presets(f: &mut Form, st: &mut Settings, cfg: &mut Config, d: &Data, view: R, enter: bool) {
    let cv = f.cv;
    let (per, gap) = (4, 14.0);
    let vh = (f.w - gap * 3.0) / 4.0 * 0.5625;
    let pitch = vh + 40.0;
    let top = f.y;
    let mut hovered = None;
    let total = LAYOUTS.len() + 1;
    for n in 0..total {
        let c = grid(f.x, top, f.w, per, gap, vh, pitch, n);
        let own = n == LAYOUTS.len();
        let name = if own { "Yours" } else { LAYOUTS[n].0 };
        let on = if own { cfg.layout.is_empty() } else { cfg.layout == name };
        if own && !on && cfg.previous.is_empty() {
            continue;
        }
        let (clicked, g) = f.card("layout", n, c, 10.0, on);
        if g > 0.5 {
            hovered = Some(n);
        }
        if c.y < view.y + view.h && c.y + c.h > view.y {
            wallpaper(cv, c, 10.0);
            // The real widgets, placed by the real arranging code, so this is what you get.
            let mut small = cfg.clone();
            let mut v: Vec<Widget> = if !own {
                template(name).into_iter().map(|x| x.0).collect()
            } else if on {
                cfg.widgets.clone()
            } else {
                cfg.previous.clone()
            };
            let screen = if own { own_screen(&v, d) } else { r(0.0, 0.0, 1440.0, 810.0) };
            let k = c.w / screen.w;
            let mut by = 1.0;
            if !own {
                small.layout = name.into();
                if small.styled() {
                    for w in &mut v {
                        if let Some(on) = small.style.shows(&w.kind) {
                            w.enabled = *on;
                        }
                    }
                }
                let size_by = if small.styled() { cfg.style.size } else { 1.0 };
                by = arrange(name, &cfg.layout_side, &mut v, screen, 1.0, size_by, d).unwrap_or(1.0) * size_by;
            }
            cv.clip_round(c, 10.0, || {
                for w in v.iter().filter(|w| w.enabled) {
                    let s = w.scale * if own { d.dpi * cfg.theme.scale } else { by };
                    cv.scaled(k * s, c.x + (w.x as f32 - screen.x) * k, c.y + (w.y as f32 - screen.y) * k, |cv| {
                        widgets::draw(cv, &mut Ui::still(), w, &small, d);
                    });
                }
            });
        }
        f.caption(name, c, on, g);
        if clicked && !own {
            f.ui.acts.push(Act::Layout(name.to_string()));
        } else if clicked && !on {
            f.ui.acts.push(Act::UndoLayout);
        }
    }
    f.y = top + pitch * total.div_ceil(per) as f32 - 4.0;
    let at = hovered.or(LAYOUTS.iter().position(|l| l.0 == cfg.layout));
    f.note(match at {
        Some(n) if n < LAYOUTS.len() => LAYOUTS[n].1,
        _ => "Your Own Arrangement. Presets Replace It, And It Stays Here To Go Back To.",
    });
    f.gap(8.0);

    if !cfg.layout.is_empty() {
        f.title(&cfg.layout.clone());
        f.named("Position", &[("Left", "left"), ("Centre", "center"), ("Right", "right")], &mut cfg.layout_side);
    }
    if cfg.styled() {
        let summit = cfg.layout == "Summit";
        let s = &mut cfg.style;
        if !summit && s.day_font.is_empty() && !cv.g.usable("Anurati") {
            f.get_font("Anurati", "Mond's Own Lettering For The Day, Anurati, Can't Be Shipped With Nihonium.", "https://befonts.com/anurati-font.html");
        }
        f.slider("Size", &mut s.size, 0.5, 1.8, pct);
        f.slider("Letter Spacing", &mut s.spacing, 0.0, 2.5, pct);
        f.color("Colour", ACCENTS, &mut s.color);
        f.color("Digits", ACCENTS, &mut s.accent);
        let sets = [("", ""), ("Consolas", "Consolas"), ("Arrancar", "Palatino Linotype")];
        let cur = sets.iter().position(|x| x.0 == s.day_font && x.1 == s.text_font).unwrap_or(99);
        if let Some(n) = f.choice("Lettering", &["Original", "Terminal", "Classy"], cur) {
            (s.day_font, s.text_font) = (sets[n].0.into(), sets[n].1.into());
        }
        f.text("Font For The Day", &mut s.day_font, "The Original");
        f.text("Font For The Rest", &mut s.text_font, "The Original");
        f.toggle("Capital Letters", &mut s.capitals);
        f.toggle("24-hour clock", &mut s.clock_24h);
        f.toggle("Song", &mut s.player);
        if summit {
            f.toggle("Icons", &mut s.links);
        } else {
            f.toggle("Music Bars", &mut s.visualizer);
        }
        f.toggle("PC Load And Temperatures", &mut s.stats);
        let original = Style { fit: s.fit, ..Default::default() };
        if *s != original {
            if f.ui.button(cv, "Back To The Original", r(f.x, f.y, 170.0, 32.0), false) {
                *s = original;
                f.ui.changed = true;
            }
            f.gap(38.0);
        }
    } else if !cfg.layout.is_empty() {
        f.note("Drag Any Widget To Take Over By Hand. Ctrl And The Mouse Wheel Resize It.");
    }
    f.gap(10.0);

    f.title("Your Presets");
    f.note("Saves The Layout, Glass, Fonts And Styles Together.");
    let b = r(f.x, f.y, f.w - 108.0, 32.0);
    f.ui.input(cv, "preset-name", b, &mut st.name, "Name");
    let save = f.ui.button(cv, "Save", r(f.x + f.w - 98.0, f.y, 98.0, 32.0), true);
    if (save || (enter && f.ui.focus == id("preset-name", 4))) && !st.name.trim().is_empty() {
        f.ui.acts.push(Act::SavePreset(std::mem::take(&mut st.name)));
        f.ui.focus = 0;
    }
    f.gap(42.0);
    for (n, name) in d.saved.iter().enumerate() {
        let c = r(f.x, f.y, f.w, 38.0);
        let del = r(c.x + c.w - 36.0, c.y + 4.0, 30.0, 30.0);
        let hit = f.ui.hit(id("saved", n), r(c.x, c.y, c.w - 40.0, c.h));
        let g = f.ui.glow(id("saved", n), hit.hover);
        cv.fill(c, 9.0, cv.text.a(0.05 + 0.06 * g));
        cv.label(name, r(c.x + 14.0, c.y, c.w - 180.0, c.h), 13.0, REG, cv.hi(), Al::L);
        cv.label("Apply", r(c.x, c.y, c.w - 52.0, c.h), 12.0, REG, cv.text.a(0.72 * g), Al::R);
        if f.ui.icon_button(cv, &format!("saved-x{n}"), '\u{E74D}', del, 13.0) {
            f.ui.acts.push(Act::DeletePreset(name.clone()));
        } else if hit.clicked {
            f.ui.acts.push(Act::LoadPreset(name.clone()));
        }
        f.gap(44.0);
    }
}

/// The part of the desktop that shows the user's own widgets.
fn own_screen(v: &[Widget], d: &Data) -> R {
    if let Some(s) = v.iter().find(|w| w.enabled).and_then(|w| w.screen) {
        return r(s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32);
    }
    let s = d.screen;
    let on = || v.iter().filter(|w| w.enabled).map(|w| (w.x as f32, w.y as f32));
    if on().all(|p| s.inset(-60.0).has(p)) {
        return s;
    }
    // On another screen: frame whatever is there.
    let (x, y) = on().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    r(x - 60.0, y - 60.0, s.w, s.h)
}

// ---------------------------------------------------------------- styles

fn styles(f: &mut Form, st: &mut Settings, cfg: &mut Config, d: &Data, view: R) {
    let cv = f.cv;
    let b = r(f.x, f.y, f.w, 32.0);
    if let Some(n) = f.ui.segments(cv, "styles", b, &["Taskbar", "Start Menu", "Clock And Controls"], st.styles) {
        st.styles = n;
        f.ui.values.insert(id("page-body", 5), 0.0);
        f.ui.animating = true;
    }
    f.gap(42.0);
    f.note(match st.styles {
        0 if !cfg.dock.enabled => "Picking One Replaces The Windows Taskbar With Nihonium's, Until You Close Nihonium.",
        _ => "Recreated From The Windhawk Styles Of The Same Names. \"Nihonium\" Follows The Glass Page.",
    });
    f.gap(6.0);
    let top = f.y;
    let (per, gap) = (3, 16.0);
    let (vh, pitch) = if st.styles == 0 { (66.0, 104.0) } else { (92.0, 130.0) };
    let names: Vec<&str> = std::iter::once(looks::OWN).chain(if st.styles == 0 { LOOKS.iter().map(|l| l.name).collect::<Vec<_>>() } else { MENUS.iter().map(|m| m.0).collect() }).collect();
    for (n, name) in names.iter().enumerate() {
        let c = grid(f.x, top, f.w, per, gap, vh, pitch, n);
        if c.y > view.y + view.h || c.y + pitch < view.y {
            continue;
        }
        let on = match st.styles {
            0 => cfg.dock.enabled && cfg.dock.look == *name,
            1 => cfg.dock.start_look == *name,
            _ => cfg.dock.panel_look == *name,
        };
        let (clicked, g) = f.card(["look", "start-look", "panel-look"][st.styles], n, c, 10.0, on);
        wallpaper(cv, c, 10.0);
        cv.clip_round(c, 10.0, || match st.styles {
            0 => mini_bar(cv, c, looks::find(name), cfg, d),
            1 => mini_start(cv, c, name, cfg, d),
            _ => mini_clock(cv, c, name, cfg, d),
        });
        f.caption(name, c, on, g);
        if clicked {
            match st.styles {
                0 => {
                    cfg.dock.look = name.to_string();
                    if !cfg.dock.enabled {
                        cfg.dock.enabled = true;
                        cfg.tweaks.hide_taskbar = true;
                    }
                }
                1 => cfg.dock.start_look = name.to_string(),
                _ => cfg.dock.panel_look = name.to_string(),
            }
            if st.styles > 0 {
                f.ui.acts.push(Act::Sample(st.styles == 1));
            }
            f.ui.changed = true;
        }
    }
    f.y = top + pitch * names.len().div_ceil(per) as f32;
}

/// Hides the streaks behind blurred glass, as real blur would.
fn fake_blur(cv: &Cv, b: R, radius: f32, blur: f32) {
    cv.fill(b, radius, Col::hex("#7A5668").unwrap_or(WHITE).a(0.75 * blur));
}

fn mini_glass(cv: &Cv, b: R, g: &Glass, k: f32, accent: Col) {
    let g = Glass { radius: (g.radius * k).min(b.h / 2.0), ..*g };
    fake_blur(cv, b, g.radius, g.blur);
    g.draw(cv, b, accent, 1.0);
}

fn mini_bar(cv: &Cv, c: R, look: &Look, cfg: &Config, d: &Data) {
    let accent = d.win_accent;
    let k = 0.62;
    let h = 28.0;
    let step = 25.0;
    let n = d.dock.len().min(4);
    let icons = step * (n + 1) as f32;
    let b = match look.shape {
        Shape::Full => r(c.x, c.y + c.h - h, c.w, h),
        Shape::Float => r(c.x + 7.0, c.y + c.h - h - 6.0, c.w - 14.0, h),
        Shape::Dock => r(c.cx() - icons / 2.0 - 24.0, c.y + c.h - h - 6.0, icons + 48.0, h),
    };
    if look.name == looks::OWN {
        fake_blur(cv, b, 12.0, cfg.theme.frost);
        cv.glass(b, 12.0, &cfg.theme, cfg.theme.opacity);
    } else {
        mini_glass(cv, b, &look.glass, k, accent);
    }
    let x = if look.shape == Shape::Dock { b.x + 7.0 } else { c.cx() - icons / 2.0 };
    for i in 0..=n {
        let q = r(x + step * i as f32 + 1.0, b.y + 2.5, step - 2.0, h - 5.0);
        let q = if look.plate.radius > 90.0 { r(q.cx() - 11.5, q.cy() - 11.5, 23.0, 23.0) } else { q };
        // One open and in front, one only open, the rest closed.
        let (on, run) = (i == 2, i == 3);
        let a = if on { look.plate.on } else if run { look.plate.run } else { look.plate.idle };
        let radius = (look.plate.radius * k).min(q.h / 2.0);
        cv.fill(q, radius, looks::ink(look.plate.color, accent).a(a));
        if look.plate.edge > 0.0 && a > 0.02 {
            cv.stroke(q.inset(0.5), radius, 0.8, cv.text.a(look.plate.edge));
        }
        let ic = r(q.cx() - 7.5, b.cy() - 8.0, 15.0, 15.0);
        match i {
            0 => logo(cv, ic.inset(0.5), &cfg.dock.start_icon),
            _ => app_icon(cv, d, &d.dock[i - 1].key, &d.dock[i - 1].name, ic),
        }
        if on || run {
            let ink = looks::ink(if on { look.mark_color.0 } else { look.mark_color.1 }, accent);
            match look.mark {
                Mark::None => {}
                Mark::Line(wide, small, thick) => {
                    let wd = ((if on { wide } else { small }) * k).min(q.w);
                    let t = (thick * k).max(1.4);
                    cv.fill(r(q.cx() - wd / 2.0, q.y + q.h - t, wd, t), t / 2.0, ink);
                }
                Mark::Under(t) => cv.fill(r(q.x - 0.5, b.y + b.h - t * k, step - 1.0, t * k), 0.0, ink),
                Mark::Ring(wd) => cv.stroke(q.inset(wd * k / 2.0), radius, wd * k, ink),
            }
        }
    }
    let t = fmt::time(&d.now, "h:mm");
    cv.label(&t, r(b.x, b.y, b.w - 9.0, b.h), 8.5, REG, WHITE.a(0.95), Al::R);
}

/// The plate of a small menu. Named styles always carry white text.
fn mini_menu(cv: &Cv, b: R, name: &str, cfg: &Config, d: &Data) -> Col {
    match looks::menu(name) {
        Some(g) => {
            mini_glass(cv, b, g, 0.5, d.win_accent);
            WHITE
        }
        None => {
            let radius = cfg.theme.radius * 0.5;
            fake_blur(cv, b, radius, cfg.theme.frost);
            cv.glass(b, radius, &cfg.theme, (cfg.theme.opacity + 0.12).min(1.0));
            cv.text
        }
    }
}

fn mini_start(cv: &Cv, c: R, name: &str, cfg: &Config, d: &Data) {
    let b = r(c.cx() - 62.0, c.y + 9.0, 124.0, c.h - 18.0);
    let ink = mini_menu(cv, b, name, cfg, d);
    cv.fill(r(b.x + 12.0, b.y + 9.0, b.w - 24.0, 10.0), 3.0, ink.a(0.14));
    for i in 0..8 {
        let q = r(b.x + 14.0 + 27.0 * (i % 4) as f32, b.y + 27.0 + 21.0 * (i / 4) as f32, 15.0, 15.0);
        match d.apps.iter().filter(|a| !a.is_setting()).nth(i) {
            Some(a) => app_icon(cv, d, &a.key, &a.name, q),
            None => cv.fill(q, 4.0, ink.a(0.25)),
        }
    }
}

fn mini_clock(cv: &Cv, c: R, name: &str, cfg: &Config, d: &Data) {
    let b = r(c.cx() - 48.0, c.y + 7.0, 96.0, c.h - 14.0);
    let ink = mini_menu(cv, b, name, cfg, d);
    cv.label(&fmt::time(&d.now, "h:mm"), r(b.x, b.y + 5.0, b.w, 20.0), 15.0, REG, ink.a(0.95), Al::C);
    for i in 0..28 {
        let (x, y) = (b.x + 15.0 + 11.0 * (i % 7) as f32, b.y + 36.0 + 10.0 * (i / 7) as f32);
        let today = i == 16;
        cv.dot(x, y, if today { 3.4 } else { 1.5 }, ink.a(if today { 0.95 } else { 0.5 }));
    }
}

// ---------------------------------------------------------------- glass

fn glass(f: &mut Form, cfg: &mut Config) {
    let cv = f.cv;
    let top = f.y;
    let mut hovered = None;
    for (i, p) in PRESETS.iter().enumerate() {
        let c = grid(f.x, top, f.w, 4, 14.0, 84.0, 122.0, i);
        let on = cfg.theme.is_preset(i);
        let (clicked, g) = f.card("preset", i, c, 10.0, on);
        if g > 0.5 {
            hovered = Some(i);
        }
        wallpaper(cv, c, 10.0);
        let t = cfg.theme.with_preset(i);
        let b = c.inset(10.0);
        let radius = (t.radius * 0.65).min(b.h / 2.0);
        fake_blur(cv, b, radius, t.frost);
        cv.glass(b, radius, &t, t.opacity);
        let accent = Col::hex(&t.accent).unwrap_or(WHITE);
        cv.label("12:45", r(b.x + 12.0, b.y + 8.0, b.w - 24.0, 24.0), 17.0, SEMI, WHITE.a(0.96), Al::L);
        let mut m = cv.again();
        m.set_meter(&t.meter);
        m.level(r(b.x + 12.0, b.y + b.h - 22.0, b.w - 24.0, 10.0), 0.6, accent);
        f.caption(p.name, c, on, g);
        if clicked {
            cfg.theme = t;
            f.ui.changed = true;
        }
    }
    f.y = top + 122.0 * PRESETS.len().div_ceil(4) as f32 - 4.0;
    let at = hovered.or((0..PRESETS.len()).find(|i| cfg.theme.is_preset(*i)));
    f.note(at.map_or("Your Own Mix.", |i| PRESETS[i].about));
    f.gap(8.0);
    let t = &mut cfg.theme;
    f.slider("Tint Strength", &mut t.opacity, 0.0, 1.0, pct);
    f.slider("Background Blur", &mut t.frost, 0.0, 1.0, pct);
    f.slider("Shine", &mut t.gloss, 0.0, 1.0, pct);
    f.slider("Edge Light", &mut t.rim, 0.0, 1.0, pct);
    f.slider("Corner Radius", &mut t.radius, 0.0, 40.0, |v| format!("{v:.0}"));
    f.color("Tint", TINTS, &mut t.tint);
    f.color("Accent", ACCENTS, &mut t.accent);
    f.color("Text", &["#FFFFFF", "#E8ECF4", "#FFF4E2", "#0A0B0D"], &mut t.text);
    f.named("Meters", &[("Ticks", "ticks"), ("Bar", "bar"), ("Dots", "dots"), ("Blocks", "blocks"), ("Text", "text")], &mut t.meter);
    f.slider("Size Of Everything", &mut t.scale, 0.6, 2.0, pct);
    f.toggle("Colour The Player From Album Art", &mut t.art_accent);
}

// ---------------------------------------------------------------- fonts

fn fonts(f: &mut Form, st: &mut Settings, cfg: &mut Config, d: &Data) {
    let cv = f.cv;
    let here = |n: &str| cv.g.usable(n);
    let top = f.y;
    for (n, (name, about, title, text)) in FONT_SETS.iter().enumerate() {
        let c = grid(f.x, top, f.w, 4, 12.0, 100.0, 142.0, n);
        let on = cfg.theme.display == *title && cfg.theme.font == *text;
        let (clicked, g) = f.card("font-set", n, c, 10.0, on);
        cv.fill(c, 10.0, cv.text.a(0.06 + 0.03 * g));
        let time = fmt::time(&d.now, "h:mm tt");
        let face = cv.g.pick(&[title, text], &time);
        cv.on_line(&face, &time, c.cx(), c.y + 48.0, 24.0, REG, cv.hi(), cv.hi(), 0.0);
        let body = cv.g.pick(&[text, "Consolas"], "Ag");
        cv.text_in(&body, &fmt::time(&d.now, "dddd, d MMMM"), r(c.x, c.y + 60.0, c.w, 20.0), 12.0, REG, cv.mid(), Al::C);
        f.caption(name, c, on, g);
        cv.label(about, r(c.x + 1.0, c.y + c.h + 25.0, c.w, 16.0), 12.0, REG, cv.low(), Al::L);
        if clicked {
            (cfg.theme.display, cfg.theme.font) = (title.to_string(), text.to_string());
            f.ui.changed = true;
        }
    }
    f.y = top + 156.0;
    if !here("Arrancar") {
        f.get_font("Arrancar", "Arrancar Isn't On This PC Yet, So Its Place Is Taken By The Text Font.", "https://www.fontspace.com/arrancar-font-f77176");
    }
    if let Some(n) = f.choice("A Click Below Sets", &["Titles And Text", "Titles", "Text"], st.fonts) {
        st.fonts = n;
    }
    for (group, list) in [("Pixel", PIXEL), ("Terminal", TERMINAL), ("Classy", CLASSY)] {
        f.title(group);
        let top = f.y;
        for (n, name) in list.iter().enumerate() {
            let c = grid(f.x, top, f.w, 3, 12.0, 52.0, 62.0, n);
            let (title, text) = (cfg.theme.display.eq_ignore_ascii_case(name), cfg.theme.font.eq_ignore_ascii_case(name));
            let has = here(name);
            let i = id(group, 500 + n);
            let hit = f.ui.hit(i, c);
            let g = f.ui.glow(i, hit.hover && has);
            cv.fill(c, 9.0, cv.text.a(if title || text { 0.12 } else { 0.05 } + 0.05 * g));
            let face = cv.g.pick(&[name, &cv.font], name);
            cv.text_in(&face, name, r(c.x + 14.0, c.y + 5.0, c.w - 24.0, 26.0), 16.0, REG, if has { cv.hi() } else { cv.low() }, Al::L);
            let used = match (title, text) {
                _ if !has => "Not On This PC",
                (true, true) => "Titles And Text",
                (true, false) => "Titles",
                (false, true) => "Text",
                _ => "",
            };
            cv.label(if used.is_empty() { "0123456789" } else { used }, r(c.x + 14.0, c.y + 30.0, c.w - 24.0, 16.0), 12.0, REG, if used.is_empty() { cv.low() } else { cv.mid() }, Al::L);
            if hit.clicked && has {
                if st.fonts != 2 {
                    cfg.theme.display = name.to_string();
                }
                if st.fonts != 1 {
                    cfg.theme.font = name.to_string();
                }
                f.ui.changed = true;
            }
        }
        f.y = top + 62.0 * list.len().div_ceil(3) as f32 + 12.0;
    }
    f.title("Any Other Font");
    f.text("Titles", &mut cfg.theme.display, "Font Name");
    f.text("Text", &mut cfg.theme.font, "Font Name");
    if f.ui.button(cv, "Open Fonts Folder", r(f.x, f.y, 150.0, 32.0), false) {
        f.ui.acts.push(Act::FontsFolder);
    }
    f.gap(44.0);
    f.note("Mond And Summit Keep Their Original Lettering Unless You Change It Under Presets.");
}

// ---------------------------------------------------------------- widgets

/// Every widget that can be added: the ready-made ones as they will look, then the plain kinds.
fn add_page(cv: &Cv, ui: &mut Ui, st: &mut Settings, cfg: &mut Config, d: &Data, area: R) {
    let key = id("add-height", 0);
    let height = *ui.values.get(&key).unwrap_or(&0.0);
    let off = ui.scroll(cv, "adding", area, height);
    ui.clip = Some(area);
    let (mut new, mut end) = (None, 0.0);
    cv.clip(area, || {
        let mut f = Form { cv, ui, x: area.x + 4.0, y: area.y - off, w: area.w - 18.0 };
        f.title("Ready-Made");
        f.note("Everything Inside These Can Be Changed After You Add One.");
        let top = f.y + 2.0;
        for (n, p) in PREMADES.iter().enumerate() {
            let c = grid(f.x, top, f.w, 2, 14.0, 126.0, 162.0, n);
            let (clicked, g) = f.card("premade", n, c, 10.0, false);
            let w = p.widget();
            wallpaper(cv, c, 10.0);
            let s = widgets::size(&w, d);
            let k = ((c.w - 24.0) / s.0).min((c.h - 20.0) / s.1);
            cv.scaled(k, c.cx() - s.0 * k / 2.0, c.cy() - s.1 * k / 2.0, |cv| widgets::draw(cv, &mut Ui::still(), &w, cfg, d));
            f.caption(p.name, c, false, g);
            if clicked {
                new = Some(w);
            }
        }
        f.y = top + 162.0 * PREMADES.len().div_ceil(2) as f32 + 6.0;
        f.title("Everything Else");
        let top = f.y;
        for (n, k) in KINDS.iter().enumerate() {
            let c = grid(f.x, top, f.w, 3, 12.0, 78.0, 90.0, n);
            let hit = f.ui.hit(id("add", n), c);
            let g = f.ui.glow(id("add", n), hit.hover);
            cv.fill(c, 12.0, cv.text.a(0.06 + 0.08 * g));
            cv.icon(k.icon, r(c.x, c.y + 12.0, c.w, 28.0), 20.0, cv.hi());
            cv.label(k.name, r(c.x, c.y + 46.0, c.w, 20.0), 13.0, REG, cv.hi(), Al::C);
            if hit.clicked {
                new = Some(Widget { kind: k.key.into(), ..Default::default() });
            }
        }
        end = top + 90.0 * KINDS.len().div_ceil(3) as f32 + off - area.y;
    });
    ui.clip = None;
    if (end - height).abs() > 0.5 {
        ui.values.insert(key, end);
        ui.animating = true;
    }
    if let Some(w) = new {
        let w = Widget { id: cfg.next_id(), x: i32::MIN, ..w };
        st.pick = Some(w.id);
        st.line = 0;
        st.adding = false;
        cfg.free();
        cfg.widgets.push(w);
        ui.changed = true;
    }
}

fn widget_page(cv: &Cv, ui: &mut Ui, st: &mut Settings, cfg: &mut Config, d: &Data, b: R) {
    let lw = 256.0;
    if st.pick.is_none_or(|p| !cfg.widgets.iter().any(|w| w.id == p)) {
        st.pick = cfg.widgets.first().map(|w| w.id);
    }

    // left: what is on the desktop
    let view = r(b.x - 6.0, b.y, lw + 6.0, b.h - 48.0);
    let off = ui.scroll(cv, "widget-list", view, cfg.widgets.len() as f32 * 44.0);
    ui.clip = Some(view);
    cv.clip(view, || {
        for (n, w) in cfg.widgets.iter().enumerate() {
            let c = r(view.x, view.y + 44.0 * n as f32 - off, lw - 4.0, 40.0);
            let t = ui.toggle(cv, &format!("on{}", w.id), w.enabled, c.x + c.w - 48.0, c.y + 9.0);
            let hit = ui.hit(id("pick", w.id as usize), r(c.x, c.y, c.w - 56.0, c.h));
            let on = st.pick == Some(w.id) && !st.adding;
            let g = ui.glow(id("pick", w.id as usize), hit.hover);
            cv.fill(c, 10.0, cv.text.a(if on { 0.11 } else { 0.05 * g }));
            let k = kind(&w.kind);
            let ink = if w.enabled { cv.hi() } else { cv.mid() };
            cv.icon(k.map_or('\u{E897}', |k| k.icon), r(c.x + 8.0, c.y, 26.0, c.h), 15.0, ink);
            cv.label(&widgets::title(w), r(c.x + 42.0, c.y, 150.0, c.h), 13.0, REG, ink, Al::L);
            if t {
                ui.acts.push(Act::Enable(w.id, !w.enabled));
            }
            if hit.clicked {
                st.pick = Some(w.id);
                st.adding = false;
                ui.focus = 0;
                ui.values.insert(id("options", 5), 0.0);
            }
        }
    });
    ui.clip = None;
    if ui.button(cv, if st.adding { "Back To Options" } else { "Add A Widget" }, r(b.x - 6.0, b.y + b.h - 36.0, lw - 4.0, 36.0), !st.adding) {
        st.adding = !st.adding;
    }

    let x = b.x + lw + 24.0;
    let area = r(x, b.y, b.x + b.w - x, b.h);
    if st.adding {
        add_page(cv, ui, st, cfg, d, area);
        return;
    }

    let Some(at) = cfg.widgets.iter().position(|w| Some(w.id) == st.pick) else {
        cv.label("No Widgets Yet. Add One To Get Started.", r(area.x, area.y, area.w, 30.0), 13.0, REG, cv.mid(), Al::L);
        return;
    };
    let theme_opacity = cfg.theme.opacity;
    let styled = cfg.styled();
    let mut remove = false;
    let mut copy = false;
    let key = id("options-height", 0);
    let height = *ui.values.get(&key).unwrap_or(&0.0);
    let off = ui.scroll(cv, "options", area, height);
    ui.clip = Some(area);
    let mut end = 0.0;
    cv.clip(area, || {
        let w = &mut cfg.widgets[at];
        let k = kind(&w.kind);
        let mut f = Form { cv, ui, x: area.x, y: area.y - off, w: area.w - 12.0 };
        f.title(&widgets::title(w));
        if let Some(v) = k.map(|k| k.variants).filter(|v| !v.is_empty()) {
            if let Some(n) = f.choice("Style", v, w.variant as usize) {
                w.variant = n as u32;
                w.format.clear();
                w.subtitle.clear();
            }
        }
        if w.kind == "clock" && w.variant != 2 {
            let (a, b) = match w.variant {
                1 => ("dddd", "d MMMM yyyy  '·'  h:mm tt"),
                3 => ("dddd", "dd MMMM, yyyy|'- 'h:mm tt' -'"),
                4 => ("ddd", "d MMMM|hh:mm tt"),
                _ => ("h:mm tt", "dddd, MMMM d"),
            };
            f.text("Main Line", &mut w.format, a);
            f.text("Second Line", &mut w.subtitle, b);
            f.note("h m s tt, d dddd, M MMMM, yyyy. Plain text in 'quotes'.");
            if w.variant > 2 {
                f.note("A | Starts Another Line.");
            }
            f.gap(6.0);
        }
        if w.kind == "custom" {
            f.y = custom::editor(cv, f.ui, w, &mut st.line, f.x, f.y, f.w);
            let mut wd = w.width.unwrap_or(custom::WIDTH);
            if f.slider("Width", &mut wd, 180.0, 640.0, |v| format!("{v:.0}")) {
                w.width = Some(wd.round());
            }
            f.named("Text Sits", &[("Left", ""), ("Centre", "center"), ("Right", "right")], &mut w.align);
        }
        if w.kind == "weather" {
            f.text("City", &mut cfg.weather.city, "For Example Lisbon");
            f.toggle("Fahrenheit And Mph", &mut cfg.weather.fahrenheit);
            f.note("The City Name Is Sent To Open-Meteo.com To Get The Forecast.");
            f.gap(6.0);
        }
        if w.kind == "system" {
            f.gap(2.0);
            for (key, name, _) in PARTS.iter().filter(|p| p.2.contains(&w.variant)) {
                let mut on = w.shows(key);
                // The last figure stays: an empty widget couldn't be found again.
                let last = on && *key != "temp" && !PARTS.iter().any(|p| p.0 != *key && p.0 != "temp" && p.2.contains(&w.variant) && w.shows(p.0));
                if f.toggle(name, &mut on) && !last {
                    w.hide.retain(|h| h != key);
                    if !on {
                        w.hide.push(key.to_string());
                    }
                }
            }
            f.gap(4.0);
        }
        if w.kind == "links" {
            f.note("Choose The Icons Under Shortcuts.");
            f.gap(4.0);
        }
        if styled {
            f.note("Size, Colours And Fonts Are Under Presets.");
            f.gap(4.0);
        } else {
            f.slider("Size", &mut w.scale, 0.5, 2.5, pct);
            f.toggle("Glass Background", &mut w.glass);
            if w.glass {
                let mut v = w.opacity.unwrap_or(theme_opacity);
                if f.slider("Tint Strength", &mut v, 0.0, 1.0, pct) {
                    w.opacity = Some(v);
                }
            }
            let mut a = w.accent.clone().unwrap_or_else(|| cfg.theme.accent.clone());
            let before = a.clone();
            f.color("Accent", &ACCENTS[..4], &mut a);
            if a != before {
                w.accent = Some(a);
            }
            let mut a = w.color.clone().unwrap_or_else(|| cfg.theme.text.clone());
            let before = a.clone();
            f.color("Text", &ACCENTS[..4], &mut a);
            if a != before {
                w.color = Some(a);
            }
            f.named("Font", &[("Theme", ""), ("Consolas", "Consolas"), ("Pixel", "Departure Mono")], &mut w.font);
            f.text("Or Any Font", &mut w.font, "Same As Everywhere");
            if matches!(w.kind.as_str(), "system" | "gpu" | "storage" | "custom") {
                f.named("Meters", &[("Theme", ""), ("Ticks", "ticks"), ("Bar", "bar"), ("Dots", "dots"), ("Blocks", "blocks"), ("Text", "text")], &mut w.meter);
            }
        }
        f.toggle("Keep Above Other Windows", &mut w.on_top);
        f.toggle("Click Through", &mut w.click_through);
        f.toggle("Lock Position", &mut w.locked);
        f.gap(6.0);
        copy = f.ui.button(cv, "Duplicate", r(f.x, f.y, 104.0, 32.0), false);
        remove = f.ui.button(cv, "Remove", r(f.x + 114.0, f.y, 104.0, 32.0), false);
        if (w.opacity.is_some() || w.accent.is_some() || w.color.is_some() || !w.font.is_empty() || !w.meter.is_empty()) && f.ui.button(cv, "Match Theme", r(f.x + 228.0, f.y, 120.0, 32.0), false) {
            w.opacity = None;
            w.accent = None;
            w.color = None;
            w.font.clear();
            w.meter.clear();
            f.ui.changed = true;
        }
        f.gap(40.0);
        end = f.y + off - area.y;
    });
    ui.clip = None;
    if (end - height).abs() > 0.5 {
        ui.values.insert(key, end);
        ui.animating = true;
    }
    if copy {
        cfg.free();
        let mut n = cfg.widgets[at].clone();
        n.id = cfg.next_id();
        n.x += 30;
        n.y += 30;
        st.pick = Some(n.id);
        cfg.widgets.push(n);
        ui.changed = true;
    }
    if remove {
        cfg.free();
        cfg.widgets.remove(at);
        st.pick = None;
        ui.changed = true;
    }
}

// ---------------------------------------------------------------- taskbar

fn taskbar(f: &mut Form, cfg: &mut Config, d: &Data) {
    let cur = match (cfg.dock.enabled, cfg.tweaks.hide_taskbar) {
        (true, true) => 1,
        (false, false) => 0,
        _ => 9,
    };
    if let Some(n) = f.choice("Taskbar", &["Windows", "Nihonium"], cur) {
        cfg.dock.enabled = n == 1;
        cfg.tweaks.hide_taskbar = n == 1;
    }
    f.note("The Windows Taskbar Comes Back Whenever Nihonium Closes.");
    f.gap(6.0);
    if d.screens > 1 {
        let names = ["Main", "Second", "Third", "Fourth"];
        let names = &names[..d.screens.min(4)];
        let widgets = cfg.general.widgets_screen.unwrap_or(cfg.general.screen);
        if let Some(n) = f.choice("Taskbar Screen", names, cfg.general.screen as usize) {
            // The widgets stay where they are.
            cfg.general.widgets_screen = Some(widgets);
            cfg.general.screen = n as u32;
        }
        if !cfg.layout.is_empty() {
            if let Some(n) = f.choice("Widgets Screen", names, widgets as usize) {
                cfg.general.widgets_screen = Some(n as u32);
            }
        }
    }
    if cfg.dock.enabled {
        let k = &mut cfg.dock;
        f.slider("Icon Size", &mut k.icon_size, 18.0, 56.0, |v| format!("{v:.0}"));
        if looks::find(&k.look).shape != Shape::Dock {
            f.named("Icons", &[("Centre", "center"), ("Left", "left")], &mut k.align);
        }
        f.named("Start Icon", &[("Classic", "classic"), ("Windows 11", "windows11"), ("Plain", "plain")], &mut k.start_icon);
        f.text("Clock, First Line", &mut k.clock_top, "h:mm tt");
        f.text("Clock, Second Line", &mut k.clock_bottom, "Empty For One Line");
        f.gap(4.0);
        f.toggle("Nihonium's Own Start Menu", &mut k.own_start);
        f.toggle("Close Menus When You Click Elsewhere", &mut k.close_outside);
        f.toggle("Show Windows When You Point At An App", &mut k.previews);
        f.toggle("Show Names When You Point At A Button", &mut k.labels);
        f.toggle("Show Open Apps That Aren't Pinned", &mut k.show_running);
        f.toggle("Hide Until The Pointer Reaches The Edge", &mut k.auto_hide);
        if !k.auto_hide {
            f.toggle("Keep Windows Above It", &mut k.reserve_space);
        }
        f.note("Drag Icons To Reorder Them. Right-Click One To Pin, Unpin Or Close It.");
    }
    f.gap(8.0);
    f.title("Top Bar");
    f.toggle("Show A Bar Along The Top", &mut cfg.bar.enabled);
    if cfg.bar.enabled {
        let b = &mut cfg.bar;
        f.slider("Height", &mut b.height, 24.0, 48.0, |v| format!("{v:.0}"));
        f.toggle("Keep Windows Below It", &mut b.reserve_space);
        f.toggle("Active Window Title", &mut b.show_title);
        f.toggle("Load And Temperatures", &mut b.show_stats);
        f.toggle("Song", &mut b.show_media);
        f.text("Clock", &mut b.clock_format, "ddd, MMM d   h:mm tt");
    }
}

// ---------------------------------------------------------------- shortcuts

fn shortcuts(f: &mut Form, cfg: &mut Config, d: &Data) {
    f.title("Keyboard");
    f.text("Start Menu", &mut cfg.general.launcher_hotkey, "Off. For Example Alt+Space");
    f.text("Controls", &mut cfg.general.controls_hotkey, "Off. For Example Ctrl+Alt+C");
    f.note("Ctrl, Alt, Shift Or Win With A Key. Leave Empty To Turn One Off.");
    for n in &d.notices {
        f.cv.label(n, r(f.x, f.y, f.w, 18.0), 12.0, REG, Col(1.0, 0.76, 0.36, 1.0), Al::L);
        f.y += 24.0;
    }
    f.gap(12.0);
    f.title("Icons");
    f.note("Shown By Summit And The Links Widget.");
    let mut del = None;
    let cv = f.cv;
    for (n, i) in cfg.links.iter_mut().enumerate() {
        let y = f.y;
        glyph(cv, &i.glyph, r(f.x, y, 32.0, 32.0), 17.0, cv.hi());
        f.ui.changed |= f.ui.input(cv, &format!("rn{n}"), r(f.x + 42.0, y, 130.0, 32.0), &mut i.name, "Name");
        f.ui.changed |= f.ui.input(cv, &format!("rt{n}"), r(f.x + 180.0, y, f.w - 180.0 - 156.0, 32.0), &mut i.target, "Program, Folder Or Link");
        f.ui.changed |= f.ui.input(cv, &format!("rg{n}"), r(f.x + f.w - 148.0, y, 108.0, 32.0), &mut i.glyph, "Icon");
        if f.ui.icon_button(cv, &format!("rd{n}"), '\u{E711}', r(f.x + f.w - 32.0, y + 1.0, 30.0, 30.0), 11.0) {
            del = Some(n);
        }
        f.y += 40.0;
    }
    if let Some(n) = del {
        cfg.links.remove(n);
        f.ui.changed = true;
    }
    if cfg.links.len() < 10 && f.ui.button(cv, "Add Icon", r(f.x, f.y + 2.0, 100.0, 32.0), false) {
        cfg.links.push(Link { name: "New".into(), target: String::new(), glyph: "star".into() });
        f.ui.changed = true;
    }
    f.gap(46.0);
    f.note("Icon Names You Can Type:");
    let names: Vec<&str> = widgets::GLYPHS.iter().map(|g| g.0).collect();
    for part in names.chunks(10) {
        f.y -= 3.0;
        f.note(&part.join("  "));
    }
    f.note("Or A Code From Segoe Fluent Icons, Such As E774.");
}

/// How the windows of other programs look.
fn frames(f: &mut Form, cfg: &mut Config) {
    f.title("Other Windows");
    let t = &mut cfg.tweaks;
    f.named("Corners", &[("Default", "default"), ("Round", "round"), ("Slight", "small"), ("Square", "square")], &mut t.corners);
    f.toggle("Colour The Borders", &mut t.color_borders);
    if t.color_borders {
        f.color("Active Window", &["#FFFFFF", "#8A8F98", "#8FB4FF", "#6FE3D2", "#FF8A5C"], &mut t.border_active);
        f.color("Other Windows", &["#000000", "#24262A", "#4A4E57"], &mut t.border_inactive);
    }
    f.toggle("Colour The Title Bars", &mut t.color_titlebars);
    if t.color_titlebars {
        f.color("Title Bar", &["#000000", "#0B0C0F", "#16181D", "#060B1E"], &mut t.titlebar);
        f.note("Apps That Draw Their Own Title Bar, Such As Browsers, Keep Theirs.");
    }
    f.note("Undone When You Turn It Off Or Close Nihonium.");
}

// ---------------------------------------------------------------- system

fn system(f: &mut Form, cfg: &mut Config, d: &Data) {
    let cv = f.cv;
    f.title("Temperatures");
    let line = |f: &mut Form, a: &str, b: String| {
        cv.label(a, r(f.x, f.y, NAME, 20.0), 13.0, REG, cv.hi(), Al::L);
        cv.label(&b, r(f.x + NAME, f.y, f.w - NAME, 20.0), 13.0, REG, cv.mid(), Al::L);
        f.y += 28.0;
    };
    let cpu = match d.s.cpu_temp {
        Some(t) => format!("{:.0} °C From {}", t, d.s.cpu_source),
        None => "Needs MSI Afterburner Or HWiNFO Running".into(),
    };
    line(f, "Processor", cpu);
    let gpu = d.s.gpu_temp.map_or("Not Found".into(), |t| format!("{:.0} °C From The {}", t, d.s.gpu_source));
    line(f, "Graphics Card", gpu);
    f.gap(6.0);
    f.toggle("Fahrenheit", &mut cfg.general.fahrenheit);
    f.slider("Amber From", &mut cfg.general.warm_at, 50.0, 100.0, |v| format!("{v:.0} °C"));
    f.slider("Red From", &mut cfg.general.hot_at, 50.0, 110.0, |v| format!("{v:.0} °C"));
    let mut ms = cfg.general.refresh_ms as f32;
    if f.slider("Refresh Every", &mut ms, 250.0, 5000.0, |v| format!("{:.2} s", v / 1000.0)) {
        cfg.general.refresh_ms = ((ms / 250.0).round() * 250.0) as u32;
    }
    f.gap(8.0);
    f.title("Behaviour");
    if f.toggle("Start With Windows", &mut cfg.general.start_with_windows) {
        f.ui.acts.push(Act::Autostart(cfg.general.start_with_windows));
    }
    f.toggle("Pause Widgets Behind A Full-Screen Game", &mut cfg.general.pause_in_games);
    f.toggle("Smooth Animations", &mut cfg.general.smooth);
    f.toggle("Snap Widgets To Edges And Each Other", &mut cfg.general.snap);
    f.toggle("Lock All Widgets In Place", &mut cfg.general.lock_layout);
    f.gap(8.0);
    frames(f, cfg);
    f.gap(14.0);
    f.title(&format!("Nihonium {}", env!("CARGO_PKG_VERSION")));
    let (label, go) = match &d.update {
        Update::New(v) => (format!("Get Version {v}"), Act::Open(format!("{REPO}/releases/latest"))),
        _ => ("Check For Updates".into(), Act::CheckUpdate),
    };
    if f.ui.button(cv, &label, r(f.x, f.y, 164.0, 32.0), matches!(d.update, Update::New(_))) {
        f.ui.acts.push(go);
    }
    if f.ui.button(cv, "Open Config File", r(f.x + 174.0, f.y, 150.0, 32.0), false) {
        f.ui.acts.push(Act::OpenConfig);
    }
    if f.ui.button(cv, "Nihonium On GitHub", r(f.x + 334.0, f.y, 150.0, 32.0), false) {
        f.ui.acts.push(Act::Open(REPO.into()));
    }
    f.gap(42.0);
    f.note(match &d.update {
        Update::Idle => "Nihonium Only Looks For Updates When You Ask It To.",
        Update::Checking => "Looking For A Newer Version...",
        Update::Latest => "You Have The Newest Version.",
        Update::New(_) => "Opens The Download Page. Your Settings Stay As They Are.",
        Update::Failed => "Couldn't Reach GitHub. Check Your Connection And Try Again.",
    });
}

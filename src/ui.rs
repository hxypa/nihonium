//! Small immediate-mode toolkit. Every window is redrawn by one function that both
//! paints its controls and reads their input; results come back as return values or `Act`s.

use crate::gfx::*;
use crate::services::*;
use crate::shell::{AppEntry, DockItem, Icons};
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Things a window asks the app to do.
pub enum Act {
    Send(Cmd),
    Open(String),
    Activate(isize),
    /// Brings a window forward, never minimises it.
    Focus(isize),
    CloseWindow(isize),
    DockMenu(usize),
    /// Right-click on an empty part of the taskbar.
    BarMenu,
    /// Right-click on an app in the Start menu.
    AppMenu(String, String),
    /// The taskbar's apps, in the order the user dragged them into.
    Order(Vec<String>),
    /// What the pointer rests on: name, middle of the button, and which app.
    Hover(Option<(String, f32, Option<usize>)>),
    ShowDesktop,
    Net(crate::net::NetCmd),
    Power(Power),
    Copy(String),
    CheckUpdate,
    Volume(f32),
    Mute(bool),
    Awake(bool),
    DesktopIcons,
    Snip,
    PeekTaskbar,
    Settings,
    Start,
    Controls,
    /// Shows the Start menu (true) or the control menu beside the settings, to try a style on.
    Sample(bool),
    Clock,
    CloseSelf,
    Edit(u32),
    /// Switch to a layout by name.
    Layout(String),
    UndoLayout,
    SavePreset(String),
    LoadPreset(String),
    DeletePreset(String),
    /// Turns a widget on or off, along with the `[style]` switch it belongs to.
    Enable(u32, bool),
    FontsFolder,
    Autostart(bool),
    OpenConfig,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Power {
    Lock,
    Sleep,
    Restart,
    Off,
}

/// Everything drawing code may read.
pub struct Data {
    pub s: Arc<crate::sensors::Snapshot>,
    pub media: Media,
    pub net: crate::net::Net,
    /// The Windows accent colour, which many taskbar styles use.
    pub win_accent: Col,
    /// Names of the user's saved presets.
    pub saved: Vec<String>,
    pub bands: [f32; BANDS],
    pub weather: Option<Weather>,
    pub weather_error: Option<String>,
    pub now: SYSTEMTIME,
    pub art: Option<ID2D1Bitmap1>,
    pub art_color: Option<Col>,
    pub icons: Icons,
    pub apps: Arc<Vec<AppEntry>>,
    pub dock: Vec<DockItem>,
    pub title: String,
    pub volume: f32,
    pub muted: bool,
    pub awake: bool,
    pub notices: Vec<String>,
    pub screens: usize,
    /// How many icons the Links widget shows.
    pub links: usize,
    /// Width of the bar's screen in layout units.
    pub screen_w: f32,
    /// The main screen in pixels, and pixels per layout unit there.
    pub screen: R,
    pub dpi: f32,
    pub update: crate::services::Update,
}

#[derive(Default)]
pub struct Ui {
    pub mouse: (f32, f32),
    pub inside: bool,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    pub middle: bool,
    /// Text boxes drawn while this is set show dots.
    pub secret: bool,
    pub wheel: f32,
    pub chars: String,
    pub keys: Vec<u16>,
    pub active: u64,
    pub focus: u64,
    pub caret: usize,
    pub all: bool,
    pub values: HashMap<u64, f32>,
    pub animating: bool,
    pub instant: bool,
    pub dt: f32,
    pub zones: Vec<R>,
    pub hand: bool,
    pub acts: Vec<Act>,
    pub changed: bool,
    pub clip: Option<R>,
    high: Option<u16>,
}

pub struct Hit {
    pub hover: bool,
    pub held: bool,
    pub clicked: bool,
}

/// Stable id from a label and an index.
pub fn id(s: &str, n: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h | 1
}

impl Ui {
    /// For pictures of widgets: ignores the pointer and doesn't animate.
    pub fn still() -> Ui {
        Ui { instant: true, ..Default::default() }
    }

    pub fn begin(&mut self, dt: f32, instant: bool) {
        self.dt = dt.min(0.05);
        self.instant = instant;
        self.zones.clear();
        self.hand = false;
        self.animating = false;
        self.clip = None;
        if self.pressed {
            self.active = 0;
        }
    }

    pub fn end(&mut self) {
        if self.released {
            self.active = 0;
        }
        self.pressed = false;
        self.released = false;
        self.right = false;
        self.middle = false;
        self.wheel = 0.0;
        self.chars.clear();
        self.keys.clear();
    }

    pub fn over(&self, b: R) -> bool {
        self.inside && b.has(self.mouse) && self.clip.map_or(true, |c| c.has(self.mouse))
    }

    pub fn hit(&mut self, id: u64, b: R) -> Hit {
        let hover = self.over(b);
        self.zones.push(match self.clip {
            Some(c) => {
                let (x, y) = (b.x.max(c.x), b.y.max(c.y));
                r(x, y, ((b.x + b.w).min(c.x + c.w) - x).max(0.0), ((b.y + b.h).min(c.y + c.h) - y).max(0.0))
            }
            None => b,
        });
        if hover {
            self.hand = true;
            if self.pressed {
                self.active = id;
            }
        }
        Hit { hover, held: self.active == id && self.down, clicked: self.released && hover && self.active == id }
    }

    /// Moves a stored value toward `to` and keeps the window animating until it arrives.
    pub fn ease(&mut self, id: u64, to: f32, speed: f32) -> f32 {
        let k = 1.0 - (-self.dt * speed).exp();
        let instant = self.instant;
        let v = self.values.entry(id).or_insert(to);
        if instant || (*v - to).abs() < 0.003 * to.abs().max(1.0) {
            *v = to;
        } else {
            *v += (to - *v) * k;
            self.animating = true;
        }
        *v
    }

    pub fn glow(&mut self, id: u64, on: bool) -> f32 {
        self.ease(id ^ 0x51, on as u8 as f32, 16.0)
    }

    /// Characters outside the BMP arrive as two WM_CHAR messages.
    pub fn push_utf16(&mut self, u: u16) {
        match (self.high.take(), u) {
            (Some(h), 0xDC00..=0xDFFF) => self.chars.extend(char::decode_utf16([h, u]).flatten()),
            (_, 0xD800..=0xDBFF) => self.high = Some(u),
            _ => self.chars.extend(char::from_u32(u as u32)),
        }
    }

    pub fn key(&self, k: VIRTUAL_KEY) -> bool {
        self.keys.contains(&k.0)
    }

    // controls

    pub fn icon_button(&mut self, cv: &Cv, name: &str, glyph: char, b: R, size: f32) -> bool {
        let i = id(name, glyph as usize);
        let h = self.hit(i, b);
        let g = self.glow(i, h.hover);
        cv.fill(b, b.h.min(b.w) / 2.0, cv.text.a(0.12 * g + if h.held { 0.08 } else { 0.0 }));
        cv.icon(glyph, b, size, cv.text.a(0.78 + 0.2 * g));
        h.clicked
    }

    pub fn button(&mut self, cv: &Cv, label: &str, b: R, primary: bool) -> bool {
        let i = id(label, (b.x * 7.0 + b.y * 13.0) as usize);
        let h = self.hit(i, b);
        let g = self.glow(i, h.hover);
        let press = if h.held { 0.06 } else { 0.0 };
        if primary {
            cv.fill(b, 9.0, cv.text.a(0.90 + 0.1 * g - press));
            cv.label(label, b, 13.0, SEMI, Col(0.03, 0.03, 0.04, 1.0), Al::C);
        } else {
            cv.fill(b, 9.0, cv.text.a(0.08 + 0.07 * g + press));
            cv.stroke(b.inset(0.5), 8.5, 1.0, cv.text.a(0.10));
            cv.label(label, b, 13.0, MED, cv.hi(), Al::C);
        }
        h.clicked
    }

    pub fn toggle(&mut self, cv: &Cv, name: &str, on: bool, x: f32, y: f32) -> bool {
        let b = r(x, y, 38.0, 22.0);
        let i = id(name, 1);
        let h = self.hit(i, b.inset(-5.0));
        let t = self.ease(i, on as u8 as f32, 20.0);
        let g = self.glow(i, h.hover);
        cv.fill(b, 11.0, cv.text.a(0.13 + 0.05 * g + 0.75 * t));
        cv.stroke(b.inset(0.5), 10.5, 1.0, cv.text.a(0.22 * (1.0 - t)));
        cv.dot(x + 11.0 + 16.0 * t, y + 11.0, 7.5, cv.text.a(0.85).mix(Col(0.04, 0.04, 0.05, 1.0), t));
        h.clicked
    }

    /// A slider drawn with the theme's level meter. Returns the new value while dragging.
    pub fn slider(&mut self, cv: &Cv, name: &str, b: R, v: f32) -> Option<f32> {
        let i = id(name, 2);
        let h = self.hit(i, r(b.x - 4.0, b.y - 6.0, b.w + 8.0, b.h + 12.0));
        let g = self.glow(i, h.hover || h.held);
        cv.level(b, v, cv.accent.a(0.82 + 0.18 * g));
        let x = b.x + b.w * v.clamp(0.0, 1.0);
        cv.fill(r(x - 1.5, b.y - 3.0, 3.0, b.h + 6.0), 1.5, cv.accent.a(g));
        if h.held {
            let n = ((self.mouse.0 - b.x) / b.w).clamp(0.0, 1.0);
            return ((n - v).abs() > 0.0005).then_some(n);
        }
        None
    }

    pub fn segments(&mut self, cv: &Cv, name: &str, b: R, items: &[&str], cur: usize) -> Option<usize> {
        cv.fill(b, 9.0, cv.text.a(0.06));
        let w = (b.w - 4.0) / items.len() as f32;
        let at = self.ease(id(name, 3), cur as f32, 20.0);
        if cur < items.len() {
            cv.fill(r(b.x + 2.0 + w * at, b.y + 2.0, w, b.h - 4.0), 7.0, cv.text.a(0.92));
        }
        let mut out = None;
        for (n, s) in items.iter().enumerate() {
            let c = r(b.x + 2.0 + w * n as f32, b.y + 2.0, w, b.h - 4.0);
            let h = self.hit(id(name, 100 + n), c);
            let near = (1.0 - (at - n as f32).abs()).clamp(0.0, 1.0);
            let ink = (if h.hover { cv.hi() } else { cv.mid() }).mix(Col(0.03, 0.03, 0.04, 1.0), if cur < items.len() { near } else { 0.0 });
            cv.label(s, c, 12.5, MED, ink, Al::C);
            if h.clicked && n != cur {
                out = Some(n);
            }
        }
        out
    }

    /// Row of colour dots. Returns the picked one.
    pub fn swatches(&mut self, cv: &Cv, name: &str, x: f32, y: f32, cols: &[&str], cur: &str) -> Option<String> {
        let mut out = None;
        for (n, c) in cols.iter().enumerate() {
            let cx = x + 11.0 + 30.0 * n as f32;
            let i = id(name, 200 + n);
            let h = self.hit(i, r(cx - 13.0, y - 2.0, 26.0, 26.0));
            let on = c.eq_ignore_ascii_case(cur);
            cv.dot(cx, y + 11.0, 8.5, Col::hex(c).unwrap_or(WHITE));
            cv.ring(cx, y + 11.0, 8.5, 1.0, cv.text.a(0.25));
            let g = self.glow(i, h.hover || on);
            cv.ring(cx, y + 11.0, 12.0, 1.5, cv.text.a(if on { 0.95 } else { 0.4 * g }));
            if h.clicked && !on {
                out = Some(c.to_string());
            }
        }
        out
    }

    /// Single-line text box. Returns true when the text changed.
    pub fn input(&mut self, cv: &Cv, name: &str, b: R, s: &mut String, hint: &str) -> bool {
        let i = id(name, 4);
        let h = self.hit(i, b);
        if self.pressed {
            if h.hover {
                if self.focus != i {
                    self.focus = i;
                }
                self.all = false;
                self.caret = nearest_caret(cv, s, self.mouse.0 - b.x - 10.0);
            } else if self.focus == i {
                self.focus = 0;
            }
        }
        let on = self.focus == i;
        cv.fill(b, 9.0, cv.text.a(if on { 0.11 } else { 0.07 }));
        cv.stroke(b.inset(0.5), 8.5, 1.0, cv.text.a(if on { 0.55 } else { 0.12 }));
        let changed = on && self.edit(s);
        let inner = r(b.x + 10.0, b.y, b.w - 20.0, b.h);
        self.text_line(cv, s, hint, inner, 13.0, on);
        changed
    }

    /// Draws editable text, scrolled so the caret stays visible.
    pub fn text_line(&mut self, cv: &Cv, s: &str, hint: &str, b: R, size: f32, on: bool) {
        let mut at = self.caret.min(s.len());
        while !s.is_char_boundary(at) {
            at -= 1;
        }
        let dots = self.secret.then(|| {
            at = s[..at].chars().count() * '\u{2022}'.len_utf8();
            "\u{2022}".repeat(s.chars().count())
        });
        let s = dots.as_deref().unwrap_or(s);
        cv.clip(b, || {
            if s.is_empty() {
                cv.label(hint, r(b.x + if on { 5.0 } else { 0.0 }, b.y, b.w, b.h), size, REG, cv.low(), Al::L);
            }
            let cx = if on { cv.width(&s[..at], size, REG) } else { 0.0 };
            let shift = (cx - b.w + 4.0).max(0.0);
            let full = cv.width(s, size, REG);
            if on && self.all && !s.is_empty() {
                cv.fill(r(b.x, b.cy() - size * 0.75, full, size * 1.5), 3.0, cv.accent.a(0.28));
            }
            cv.label(s, r(b.x - shift, b.y, full + 40.0, b.h), size, REG, cv.hi(), Al::L);
            if on {
                cv.fill(r(b.x - shift + cx, b.cy() - size * 0.65, 1.5, size * 1.3), 0.7, cv.accent);
            }
        });
    }

    /// Applies this frame's typing to `s`.
    pub fn edit(&mut self, s: &mut String) -> bool {
        let before = s.clone();
        self.caret = self.caret.min(s.len());
        while !s.is_char_boundary(self.caret) {
            self.caret -= 1;
        }
        let prev = |s: &str, c: usize| s[..c].char_indices().next_back().map_or(0, |x| x.0);
        let next = |s: &str, c: usize| s[c..].chars().next().map_or(c, |x| c + x.len_utf8());
        for k in std::mem::take(&mut self.keys) {
            match VIRTUAL_KEY(k) {
                VK_LEFT => self.caret = prev(s, self.caret),
                VK_RIGHT => self.caret = next(s, self.caret),
                VK_HOME => self.caret = 0,
                VK_END => self.caret = s.len(),
                VK_DELETE if self.all => s.clear(),
                VK_DELETE if self.caret < s.len() => {
                    s.remove(self.caret);
                }
                other => {
                    self.keys.push(other.0);
                    continue;
                }
            }
            self.all = false;
        }
        for c in std::mem::take(&mut self.chars).chars() {
            if c == '\u{1}' {
                self.all = true;
                self.caret = s.len();
                continue;
            }
            if self.all && (c == '\u{8}' || !c.is_control()) {
                s.clear();
                self.caret = 0;
                self.all = false;
                if c == '\u{8}' {
                    continue;
                }
            }
            if c == '\u{8}' {
                if self.caret > 0 {
                    self.caret = prev(s, self.caret);
                    s.remove(self.caret);
                }
            } else if !c.is_control() && s.len() < 400 {
                s.insert(self.caret, c);
                self.caret += c.len_utf8();
            }
        }
        if s.len() < self.caret {
            self.caret = s.len();
        }
        *s != before
    }

    /// Wheel scrolling for a clipped area. Returns the offset to draw content at.
    pub fn scroll(&mut self, cv: &Cv, name: &str, view: R, content: f32) -> f32 {
        let i = id(name, 5);
        let max = (content - view.h).max(0.0);
        let mut to = *self.values.get(&i).unwrap_or(&0.0);
        if self.inside && view.has(self.mouse) {
            to -= self.wheel * 70.0;
        }
        to = to.clamp(0.0, max);
        self.values.insert(i, to);
        let y = self.ease(i ^ 0x77, to, 22.0).clamp(0.0, max);
        if max > 1.0 {
            let len = (view.h * view.h / content).max(28.0);
            cv.fill(r(view.x + view.w - 4.0, view.y + (view.h - len) * y / max, 3.0, len), 1.5, cv.text.a(0.22));
        }
        y
    }
}

fn nearest_caret(cv: &Cv, s: &str, x: f32) -> usize {
    let ends = s.char_indices().map(|c| c.0).chain([s.len()]);
    ends.min_by(|a, b| {
        let d = |i: usize| (cv.width(&s[..i], 13.0, REG) - x).abs();
        d(*a).total_cmp(&d(*b))
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_handles_unicode_and_select_all() {
        let mut ui = Ui { caret: 0, ..Default::default() };
        let mut s = String::new();
        ui.chars = "a絶é".into();
        assert!(ui.edit(&mut s));
        ui.keys = vec![VK_LEFT.0];
        ui.chars = "\u{8}".into();
        ui.edit(&mut s);
        assert_eq!(s, "aé");
        ui.chars = "\u{1}z".into();
        ui.edit(&mut s);
        assert_eq!((s.as_str(), ui.caret), ("z", 1));
    }

    #[test]
    fn click_needs_press_and_release_on_the_same_control() {
        let b = r(0.0, 0.0, 10.0, 10.0);
        let mut ui = Ui { inside: true, mouse: (5.0, 5.0), pressed: true, down: true, ..Default::default() };
        ui.begin(0.0, true);
        assert!(!ui.hit(7, b).clicked);
        ui.end();
        ui.down = false;
        ui.released = true;
        ui.begin(0.0, true);
        assert!(ui.hit(7, b).clicked);
        ui.end();
        ui.released = true;
        ui.begin(0.0, true);
        assert!(!ui.hit(7, b).clicked);
    }
}

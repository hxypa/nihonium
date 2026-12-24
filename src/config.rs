//! User configuration: one TOML file, reloaded live when it changes on disk.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Which defaults this file was written with. Older files are brought up to date once.
    pub version: u32,
    /// Name of the active layout. Empty once widgets are placed by hand.
    pub layout: String,
    /// Where a layout sits: "left", "center" or "right". Column layouts treat center as right.
    pub layout_side: String,
    pub style: Style,
    pub theme: Theme,
    pub general: General,
    pub bar: Bar,
    pub dock: Dock,
    pub tweaks: Tweaks,
    pub weather: WeatherCfg,
    /// Icons of the Links widget.
    pub links: Vec<Link>,
    pub widgets: Vec<Widget>,
    /// Widgets as they were before a layout replaced them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previous: Vec<Widget>,
}

/// The short list of things people change about Mond and Summit.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Style {
    pub size: f32,
    pub color: String,
    pub accent: String,
    pub day_font: String,
    pub text_font: String,
    pub spacing: f32,
    pub capitals: bool,
    pub clock_24h: bool,
    pub player: bool,
    pub visualizer: bool,
    pub links: bool,
    pub stats: bool,
    /// How far the layout had to shrink to fit this screen. Worked out, not saved.
    #[serde(skip)]
    pub fit: Fit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit(pub f32);

impl Default for Fit {
    fn default() -> Self {
        Fit(1.0)
    }
}

/// What each line of `[style]` does, written beside it in the file.
const STYLE_NOTES: &[(&str, &str)] = &[
    ("size", "1.0 is the original size"),
    ("color", "text, bars and icons"),
    ("accent", "digits in the date and time, and the progress dot"),
    ("day_font", "empty keeps the theme's own font"),
    ("text_font", "empty keeps the theme's own font"),
    ("spacing", "letter spacing, 1.0 is the original"),
    ("capitals", "false writes Friday instead of FRIDAY"),
    ("clock_24h", ""),
    ("player", "show the song"),
    ("visualizer", "show the moving bars"),
    ("links", "show the icon row (Summit)"),
    ("stats", "show the PC load and temperature line"),
];

impl Default for Style {
    fn default() -> Self {
        Style {
            size: 1.0,
            color: "#FFFFFF".into(),
            accent: "#FFFFFF".into(),
            day_font: String::new(),
            text_font: String::new(),
            spacing: 1.0,
            capitals: true,
            clock_24h: false,
            player: true,
            visualizer: true,
            links: true,
            stats: false,
            fit: Fit(1.0),
        }
    }
}

impl Style {
    /// The switch that shows widgets of this kind in Mond and Summit.
    pub fn shows(&mut self, kind: &str) -> Option<&mut bool> {
        Some(match kind {
            "player" => &mut self.player,
            "visualizer" => &mut self.visualizer,
            "links" => &mut self.links,
            "system" => &mut self.stats,
            _ => return None,
        })
    }
}

/// A look saved under a name of the user's choosing.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Saved {
    pub layout: String,
    pub layout_side: String,
    pub look: String,
    pub start_look: String,
    pub panel_look: String,
    pub style: Style,
    pub theme: Theme,
    pub widgets: Vec<Widget>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Theme {
    /// Glass body colour.
    pub tint: String,
    /// How solid the glass body is, 0..1.
    pub opacity: f32,
    /// How much of the live background blur shows, 0..1. 0 is fully clear glass.
    pub frost: f32,
    /// Strength of the reflection across the top.
    pub gloss: f32,
    /// Brightness of the lit edge.
    pub rim: f32,
    pub radius: f32,
    pub accent: String,
    pub text: String,
    pub font: String,
    /// Big clocks and titles. Falls back to `font` while it isn't available.
    pub display: String,
    pub scale: f32,
    /// "ticks", "bar" or "dots".
    pub meter: String,
    /// Colour the player and visualizer from the album art.
    pub art_accent: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct General {
    pub first_run: bool,
    pub start_with_windows: bool,
    pub pause_in_games: bool,
    pub smooth: bool,
    pub snap: bool,
    pub lock_layout: bool,
    /// Screen for the bar and dock: 0 is the main display, then left to right.
    pub screen: u32,
    /// Screen for the layouts, counted the same way. Left out, they share the taskbar's.
    pub widgets_screen: Option<u32>,
    pub refresh_ms: u32,
    pub fahrenheit: bool,
    pub warm_at: f32,
    pub hot_at: f32,
    /// Opens the search box. Empty means the search box is off.
    pub launcher_hotkey: String,
    pub controls_hotkey: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Bar {
    pub enabled: bool,
    pub height: f32,
    pub reserve_space: bool,
    pub show_stats: bool,
    pub show_media: bool,
    pub show_title: bool,
    pub clock_format: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Dock {
    pub enabled: bool,
    /// Style of the taskbar, the Start menu, and the clock and control menus.
    pub look: String,
    pub start_look: String,
    pub panel_look: String,
    /// "classic", "windows11" or "plain".
    pub start_icon: String,
    /// Start opens Nihonium's own menu rather than the Windows one.
    pub own_start: bool,
    /// The Start, clock and control menus go away when something else is clicked.
    pub close_outside: bool,
    /// Icons sit at the "center" or the "left".
    pub align: String,
    /// Pictures of an app's windows on hover.
    pub previews: bool,
    pub clock_top: String,
    pub clock_bottom: String,
    pub icon_size: f32,
    pub auto_hide: bool,
    pub reserve_space: bool,
    pub show_running: bool,
    pub labels: bool,
    /// Imported from the Windows taskbar on first run. Paths, or AppsFolder ids.
    pub pins: Vec<String>,
    /// Apps in the order they were dragged into, pinned or not.
    pub order: Vec<String>,
    /// Extra apps at the top of the Start menu.
    pub start_pins: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Tweaks {
    pub hide_taskbar: bool,
    pub color_borders: bool,
    pub border_active: String,
    pub border_inactive: String,
    pub color_titlebars: bool,
    pub titlebar: String,
    /// "default", "round", "small" or "square".
    pub corners: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct WeatherCfg {
    pub city: String,
    pub fahrenheit: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Link {
    pub name: String,
    pub target: String,
    /// A name such as "chrome" or "music", or a hex code point in Segoe Fluent Icons.
    pub glyph: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Widget {
    pub id: u32,
    pub kind: String,
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    /// The screen it was placed on: left, top, width, height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<[i32; 4]>,
    pub scale: f32,
    pub variant: u32,
    pub glass: bool,
    pub on_top: bool,
    pub click_through: bool,
    pub locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Empty means the same as everywhere else.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub meter: String,
    /// Parts of the System widget that are left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<String>,
    /// Width and text position of a custom widget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub align: String,
    /// Clock text, or the first/second line where a widget has one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub format: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    /// Template lines of a custom widget.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            tint: "#050608".into(),
            opacity: 0.56,
            frost: 1.0,
            gloss: 0.55,
            rim: 0.75,
            radius: 22.0,
            accent: "#FFFFFF".into(),
            text: "#FFFFFF".into(),
            font: "Consolas".into(),
            display: "Arrancar".into(),
            scale: 1.0,
            meter: "ticks".into(),
            art_accent: true,
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General {
            first_run: true,
            start_with_windows: false,
            pause_in_games: true,
            smooth: true,
            snap: true,
            lock_layout: false,
            screen: 0,
            widgets_screen: None,
            refresh_ms: 1000,
            fahrenheit: false,
            warm_at: 78.0,
            hot_at: 88.0,
            launcher_hotkey: String::new(),
            controls_hotkey: "Ctrl+Alt+C".into(),
        }
    }
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            enabled: false,
            height: 32.0,
            reserve_space: true,
            show_stats: false,
            show_media: false,
            show_title: true,
            clock_format: "ddd, MMM d   h:mm tt".into(),
        }
    }
}

impl Default for Dock {
    fn default() -> Self {
        Dock {
            enabled: false,
            look: String::new(),
            start_look: String::new(),
            panel_look: String::new(),
            start_icon: "classic".into(),
            own_start: true,
            close_outside: false,
            align: "center".into(),
            previews: true,
            clock_top: "h:mm tt".into(),
            clock_bottom: "ddd, MMM d".into(),
            icon_size: 28.0,
            auto_hide: false,
            reserve_space: true,
            show_running: true,
            labels: true,
            pins: vec![],
            order: vec![],
            start_pins: vec![],
        }
    }
}

impl Default for Tweaks {
    fn default() -> Self {
        Tweaks {
            hide_taskbar: false,
            color_borders: false,
            border_active: "#8A8F98".into(),
            border_inactive: "#24262A".into(),
            color_titlebars: false,
            titlebar: "#000000".into(),
            corners: "default".into(),
        }
    }
}

impl Default for Widget {
    fn default() -> Self {
        Widget {
            id: 0,
            kind: "clock".into(),
            enabled: true,
            x: 60,
            y: 60,
            screen: None,
            scale: 1.0,
            variant: 0,
            glass: true,
            on_top: false,
            click_through: false,
            locked: false,
            opacity: None,
            accent: None,
            color: None,
            font: String::new(),
            meter: String::new(),
            hide: vec![],
            width: None,
            align: String::new(),
            format: String::new(),
            subtitle: String::new(),
            lines: vec![],
        }
    }
}

impl Widget {
    pub fn shows(&self, part: &str) -> bool {
        !self.hide.iter().any(|h| h == part)
    }
}

fn link(n: &str, t: &str, g: &str) -> Link {
    Link { name: n.into(), target: t.into(), glyph: g.into() }
}

const VERSION: u32 = 2;

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 0,
            layout: String::new(),
            layout_side: "center".into(),
            style: Style::default(),
            theme: Theme::default(),
            general: General::default(),
            bar: Bar::default(),
            dock: Dock::default(),
            tweaks: Tweaks::default(),
            weather: WeatherCfg::default(),
            links: vec![
                link("This PC", "shell:MyComputerFolder", "display"),
                link("Power", "nihonium:power", "power"),
                link("Sleep", "nihonium:sleep", "sleep"),
                link("Browser", "https://www.google.com", "chrome"),
                link("Music", "mswindowsmusic:", "headphones"),
                link("Recycle Bin", "shell:RecycleBinFolder", "trash"),
                link("Settings", "ms-settings:", "gear"),
            ],
            widgets: vec![],
            previous: vec![],
        }
    }
}

pub fn dir() -> PathBuf {
    if let Ok(p) = std::env::var("NIHONIUM_HOME") {
        return PathBuf::from(p);
    }
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join(".nihonium")
}

/// Settings from when the app was called Radon come along once; the old folder is left alone.
fn adopt() {
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for f in std::fs::read_dir(from)?.flatten() {
            let (a, b) = (f.path(), to.join(f.file_name()));
            if a.is_dir() {
                copy(&a, &b)?;
            } else if a.extension().is_some_and(|e| e == "toml") {
                let t = std::fs::read_to_string(&a)?;
                std::fs::write(&b, t.replace("\"radon:", "\"nihonium:").replace("\"Radon\"", "\"Nihonium\""))?;
            } else if from.file_name().is_some_and(|n| n == "fonts") {
                std::fs::copy(&a, &b)?;
            }
        }
        Ok(())
    }
    let old = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join(".radon");
    if std::env::var_os("NIHONIUM_HOME").is_none() && !dir().exists() && old.exists() {
        let _ = copy(&old, &dir());
    }
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

fn damaged(s: &str) -> bool {
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).is_empty()
}

/// Reaches the disk before it takes the old file's place, so a power cut leaves one or the other.
fn replace(to: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = to.with_extension("toml.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, to)
}

impl Config {
    /// Returns the config and, when the file exists but cannot be parsed, why.
    pub fn load() -> (Config, Option<String>) {
        adopt();
        let mut text = std::fs::read_to_string(path());
        let backup = dir().join("config.backup.toml");
        // A power cut can leave the file empty or full of zeros.
        if text.as_ref().is_ok_and(|s| damaged(s)) {
            text = std::fs::read_to_string(&backup);
        }
        match text {
            Err(_) => (Config::default().upgrade(), None),
            Ok(s) => match toml::from_str::<Config>(&s) {
                Ok(c) => {
                    if std::fs::read_to_string(&backup).ok().as_ref() != Some(&s) {
                        let _ = replace(&backup, &s);
                    }
                    let mut c = c.upgrade();
                    c.sanitize();
                    (c, None)
                }
                Err(e) => {
                    // Never overwrite a file the user was editing by hand.
                    let _ = std::fs::copy(path(), dir().join("config.broken.toml"));
                    (Config::default().upgrade(), Some(e.message().to_string()))
                }
            },
        }
    }

    /// Fills in what older files didn't have, and defaults that have changed since.
    fn upgrade(mut self) -> Config {
        if self.version < 2 {
            if self.theme.font == "Geist Mono" {
                self.theme.font = "Consolas".into();
            }
            if self.links.len() == 6 && self.links[2].target == "wt.exe" && self.links[0].glyph == "E977" {
                self.links = Config::default().links;
            }
        }
        if self.dock.look.is_empty() {
            let (bar, start, center) = crate::shell::windhawk_styles();
            (self.dock.look, self.dock.start_look, self.dock.panel_look) = crate::looks::from_windhawk(&bar, &start, &center);
        }
        self.version = VERSION;
        self
    }

    /// Turns a widget on or off. In Mond and Summit that is one of the `[style]` switches.
    pub fn enable(&mut self, id: u32, on: bool) {
        let styled = self.styled();
        if let Some(w) = self.widgets.iter_mut().find(|w| w.id == id) {
            w.enabled = on;
            if let Some(s) = self.style.shows(&w.kind).filter(|_| styled) {
                *s = on;
            }
        }
    }

    /// How large a widget is drawn, before DPI and the overall size.
    pub fn widget_scale(&self, w: &Widget) -> f32 {
        w.scale * if self.styled() { self.style.size * self.style.fit.0 } else { 1.0 }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        if let Ok(s) = toml::to_string_pretty(self) {
            let _ = replace(&path(), &annotate(&s));
        }
    }

    /// Mond and Summit take their look from `[style]`.
    pub fn styled(&self) -> bool {
        matches!(self.layout.as_str(), "Mond" | "Summit")
    }

    /// Turns the active layout into the user's own arrangement, keeping it as it looks now.
    pub fn free(&mut self) {
        if self.styled() {
            let k = self.style.size * self.style.fit.0;
            self.widgets.iter_mut().for_each(|w| w.scale = (w.scale * k).clamp(0.4, 3.0));
            self.style.size = 1.0;
        }
        self.layout.clear();
    }

    pub fn saved_names() -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir().join("presets"))
            .map(|d| d.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".toml").map(String::from)).collect())
            .unwrap_or_default();
        v.sort_by_key(|n| n.to_lowercase());
        v
    }

    pub fn save_as(&self, name: &str) -> bool {
        let name: String = name.trim().chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(40).collect();
        let s = Saved {
            layout: self.layout.clone(),
            layout_side: self.layout_side.clone(),
            look: self.dock.look.clone(),
            start_look: self.dock.start_look.clone(),
            panel_look: self.dock.panel_look.clone(),
            style: self.style.clone(),
            theme: self.theme.clone(),
            widgets: if self.layout.is_empty() { self.widgets.clone() } else { vec![] },
        };
        let d = dir().join("presets");
        let _ = std::fs::create_dir_all(&d);
        !name.trim().is_empty() && toml::to_string_pretty(&s).is_ok_and(|t| std::fs::write(d.join(format!("{}.toml", name.trim())), annotate(&t)).is_ok())
    }

    /// Takes on a saved look. Widgets are only touched when the preset had its own arrangement.
    pub fn load_saved(&mut self, name: &str) -> bool {
        let Some(s) = std::fs::read_to_string(dir().join("presets").join(format!("{name}.toml"))).ok().and_then(|t| toml::from_str::<Saved>(&t).ok()) else { return false };
        (self.layout, self.layout_side) = (s.layout, s.layout_side);
        (self.dock.look, self.dock.start_look, self.dock.panel_look) = (s.look, s.start_look, s.panel_look);
        (self.style, self.theme) = (s.style, s.theme);
        if self.layout.is_empty() && !s.widgets.is_empty() {
            self.widgets = s.widgets;
        }
        true
    }

    pub fn sanitize(&mut self) {
        let s = &mut self.style;
        s.size = s.size.clamp(0.4, 2.5);
        s.spacing = s.spacing.clamp(0.0, 4.0);
        let t = &mut self.theme;
        t.opacity = t.opacity.clamp(0.0, 1.0);
        t.frost = t.frost.clamp(0.0, 1.0);
        t.gloss = t.gloss.clamp(0.0, 1.0);
        t.rim = t.rim.clamp(0.0, 1.0);
        t.radius = t.radius.clamp(0.0, 40.0);
        t.scale = t.scale.clamp(0.5, 2.5);
        self.general.refresh_ms = self.general.refresh_ms.clamp(250, 10_000);
        self.bar.height = self.bar.height.clamp(24.0, 56.0);
        self.dock.icon_size = self.dock.icon_size.clamp(16.0, 72.0);
        self.dock.order.truncate(60);
        self.links.truncate(10);
        let mut seen = std::collections::HashSet::new();
        let mut next = self.widgets.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        for w in &mut self.widgets {
            w.scale = w.scale.clamp(0.4, 3.0);
            w.width = w.width.map(|v| v.clamp(180.0, 640.0));
            if w.id == 0 || !seen.insert(w.id) {
                w.id = next;
                seen.insert(next);
                next += 1;
            }
        }
    }

    pub fn next_id(&self) -> u32 {
        self.widgets.iter().map(|w| w.id).max().unwrap_or(0) + 1
    }
}

/// Adds a short explanation after each line of the `[style]` part.
fn annotate(s: &str) -> String {
    let mut inside = false;
    let mut out = String::from("# Nihonium reads this file again whenever you save it.\n# [style] is the quick part for Mond and Summit.\n\n");
    for l in s.lines() {
        if l.starts_with('[') {
            inside = l == "[style]";
        }
        let note = STYLE_NOTES.iter().find(|n| inside && l.split(" = ").next() == Some(n.0)).map_or("", |n| n.1);
        // 0.56 is stored as 0.5600000023841858; write the short form.
        match l.split_once(" = ").and_then(|(k, v)| Some((k, v.contains('.').then(|| v.parse::<f32>().ok())??))) {
            Some((k, v)) => out += &format!("{k} = {v:?}"),
            None => out += l,
        }
        if !note.is_empty() {
            out += &format!("{}# {note}", " ".repeat(24usize.saturating_sub(l.chars().count()).max(2)));
        }
        out.push('\n');
    }
    out
}

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    tint: &'static str,
    opacity: f32,
    frost: f32,
    gloss: f32,
    rim: f32,
    accent: &'static str,
    radius: f32,
    meter: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn preset(name: &'static str, about: &'static str, tint: &'static str, opacity: f32, frost: f32, gloss: f32, rim: f32, accent: &'static str, radius: f32, meter: &'static str) -> Preset {
    Preset { name, about, tint, opacity, frost, gloss, rim, accent, radius, meter }
}

/// Each one differs in at least two things you can see at a glance.
pub const PRESETS: &[Preset] = &[
    preset("Obsidian", "Dark, Blurred, Soft Shine", "#050608", 0.56, 1.0, 0.55, 0.75, "#FFFFFF", 22.0, "ticks"),
    preset("Clear", "See-Through, Bright Edge", "#000000", 0.18, 0.0, 0.25, 1.0, "#FFFFFF", 26.0, "ticks"),
    preset("Smoke", "Grey Fog, No Shine", "#3A3F47", 0.58, 1.0, 0.0, 0.12, "#FFFFFF", 14.0, "bar"),
    preset("Piano", "Solid Black, Strong Shine", "#000000", 0.94, 1.0, 1.0, 0.45, "#FFFFFF", 18.0, "bar"),
    preset("Flat", "Solid Black, Square, Plain", "#000000", 0.90, 0.0, 0.0, 0.0, "#FFFFFF", 0.0, "bar"),
    preset("Midnight", "Deep Blue, Ice Accent", "#0A1C52", 0.66, 1.0, 0.40, 0.55, "#8FB4FF", 22.0, "dots"),
    preset("Ember", "Dark Red, Orange Accent", "#4A1006", 0.66, 1.0, 0.40, 0.55, "#FF8A5C", 22.0, "bar"),
    preset("Phosphor", "Black, Terminal Green", "#020A04", 0.86, 0.0, 0.0, 0.25, "#5CFF8F", 4.0, "text"),
    preset("Console", "See-Through, Square, Written", "#050608", 0.62, 1.0, 0.0, 0.35, "#FFFFFF", 3.0, "text"),
];

impl Theme {
    pub fn with_preset(&self, i: usize) -> Theme {
        let p = &PRESETS[i];
        Theme {
            tint: p.tint.into(),
            opacity: p.opacity,
            frost: p.frost,
            gloss: p.gloss,
            rim: p.rim,
            accent: p.accent.into(),
            radius: p.radius,
            meter: p.meter.into(),
            ..self.clone()
        }
    }
    pub fn is_preset(&self, i: usize) -> bool {
        let p = self.with_preset(i);
        let near = |a: f32, b: f32| (a - b).abs() < 0.006;
        self.tint.eq_ignore_ascii_case(&p.tint)
            && near(self.opacity, p.opacity)
            && near(self.frost, p.frost)
            && near(self.gloss, p.gloss)
            && near(self.rim, p.rim)
            && near(self.radius, p.radius)
            && self.meter == p.meter
            && self.accent.eq_ignore_ascii_case(&p.accent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        assert!(annotate("opacity = 0.5600000023841858\nfont = \"A 1.5\"").ends_with("opacity = 0.56\nfont = \"A 1.5\"\n"));
        let mut c = Config::default();
        c.widgets.push(Widget { id: 3, kind: "custom".into(), lines: vec!["# {cpu}%".into()], ..Default::default() });
        c.style.day_font = "Quicksand".into();
        let text = annotate(&toml::to_string_pretty(&c).unwrap());
        assert!(text.contains("size = 1.0              # 1.0 is the original size"), "{text}");
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.style, c.style);
        assert_eq!(back.widgets[0].lines, c.widgets[0].lines);
        assert_eq!(back.theme, c.theme);
    }

    #[test]
    fn partial_file_keeps_defaults_and_fixes_ids() {
        let mut c: Config = toml::from_str("[theme]\nopacity = 9.0\n[[widgets]]\nkind='cpu'\n[[widgets]]\nkind='gpu'").unwrap();
        c.sanitize();
        assert_eq!(c.theme.opacity, 1.0);
        assert_eq!(c.theme.radius, 22.0);
        assert_ne!(c.widgets[0].id, c.widgets[1].id);
    }
}

#[cfg(test)]
mod power_cut {
    #[test]
    fn a_damaged_file_is_noticed() {
        assert!(super::damaged("\0\0\0\0"));
        assert!(super::damaged(" \n"));
        assert!(!super::damaged("version = 2"));
    }

    #[test]
    fn replacing_leaves_the_new_text() {
        let p = std::env::temp_dir().join("nihonium-replace-test.toml");
        super::replace(&p, "a").unwrap();
        super::replace(&p, "b").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b");
        let _ = std::fs::remove_file(p);
    }
}

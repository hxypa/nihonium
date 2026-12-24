//! Taskbar and menu styles. The named ones recreate themes from Windhawk's Taskbar Styler,
//! Start Menu Styler and Notification Center Styler: their colours, corner sizes, borders and
//! running marks, drawn by Nihonium on its own windows.

use crate::config::Theme;
use crate::gfx::*;

/// A colour in the tables: "#RRGGBB", or "accent", "accent-dark" and "accent-light" for
/// shades of the Windows accent colour.
pub fn ink(s: &str, accent: Col) -> Col {
    match s {
        "accent" => accent,
        "accent-dark" => accent.mix(Col(0.0, 0.0, 0.0, 1.0), 0.45),
        "accent-light" => accent.mix(WHITE, 0.35),
        s => Col::hex(s).unwrap_or(WHITE),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Glass {
    /// Colour and strength down the surface: position, colour, opacity.
    pub fill: &'static [(f32, &'static str, f32)],
    /// How much of the live blur shows.
    pub blur: f32,
    pub radius: f32,
    pub edge: (&'static str, f32),
}

const fn g(fill: &'static [(f32, &'static str, f32)], blur: f32, radius: f32, edge: f32) -> Glass {
    Glass { fill, blur, radius, edge: ("#FFFFFF", edge) }
}

const CLEAR: Glass = g(&[], 0.0, 0.0, 0.0);

impl Glass {
    const fn edged(mut self, c: &'static str, a: f32) -> Glass {
        self.edge = (c, a);
        self
    }

    pub fn draw(&self, cv: &Cv, b: R, accent: Col, strength: f32) {
        let radius = self.radius.min(b.h / 2.0);
        let at = |c: &(f32, &str, f32)| (c.0, ink(c.1, accent).a((c.2 * strength).min(1.0)));
        match self.fill {
            [] => {}
            [one] => cv.fill(b, radius, at(one).1),
            many => cv.shade(b, radius, &many.iter().map(at).collect::<Vec<_>>()),
        }
        if self.edge.1 > 0.0 {
            // Brighter along the top, as light from above would be.
            cv.stroke(b.inset(0.5), (radius - 0.5).max(0.0), 1.0, ink(self.edge.0, accent).a(self.edge.1));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    /// Edge to edge.
    Full,
    /// Nearly full width, lifted off the edges.
    Float,
    /// Only as wide as what is on it.
    Dock,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    None,
    /// Width when active, width when only running, thickness.
    Line(f32, f32, f32),
    /// The full width of the button.
    Under(f32),
    /// A ring around the active button.
    Ring(f32),
}

/// The plate behind each app button.
#[derive(Clone, Copy, PartialEq)]
pub struct Plate {
    pub color: &'static str,
    /// Opacity for an app that is closed, running, and in front.
    pub idle: f32,
    pub run: f32,
    pub on: f32,
    pub radius: f32,
    pub edge: f32,
}

const fn plate(color: &'static str, idle: f32, run: f32, on: f32, radius: f32, edge: f32) -> Plate {
    Plate { color, idle, run, on, radius, edge }
}

pub struct Look {
    pub name: &'static str,
    pub shape: Shape,
    pub glass: Glass,
    pub plate: Plate,
    pub mark: Mark,
    pub mark_color: (&'static str, &'static str),
    /// Height, or 0 for the usual one.
    pub tall: f32,
}

const SOFT: Plate = plate("#FFFFFF", 0.0, 0.0, 0.10, 6.0, 0.0);
const LINE: Mark = Mark::Line(16.0, 6.0, 3.0);

const fn look(name: &'static str, shape: Shape, glass: Glass, plate: Plate, mark: Mark) -> Look {
    Look { name, shape, glass, plate, mark, mark_color: ("accent-light", "#B8B8B8"), tall: 0.0 }
}

impl Look {
    const fn marks(mut self, on: &'static str, run: &'static str) -> Look {
        self.mark_color = (on, run);
        self
    }
    const fn tall(mut self, h: f32) -> Look {
        self.tall = h;
        self
    }
}

use Shape::{Dock, Float, Full};

pub static LOOKS: &[Look] = &[
    look("SimplyTransparent", Full, CLEAR, SOFT, LINE),
    look("TranslucentTaskbar", Full, g(&[(0.0, "#323232", 0.15)], 1.0, 0.0, 0.0), SOFT, LINE),
    look("TintedGlass", Full, g(&[(0.0, "#000000", 0.50)], 1.0, 0.0, 0.10), SOFT, LINE),
    look("Lucent", Full, g(&[(0.3, "#000000", 0.0), (0.9, "#000000", 0.67)], 0.0, 0.0, 0.0), plate("accent-dark", 0.0, 0.35, 0.75, 4.0, 0.0), Mark::None),
    look("CleanSlate", Full, g(&[(0.0, "accent-dark", 0.40)], 1.0, 0.0, 0.0), plate("accent-dark", 0.0, 0.45, 0.85, 99.0, 0.18), Mark::None),
    look("SunValley", Full, g(&[(0.0, "#202020", 0.50)], 1.0, 0.0, 0.08), plate("#FFFFFF", 0.0, 0.0, 0.08, 3.0, 0.0), Mark::Line(40.0, 35.0, 3.0)),
    look("21996Taskbar", Full, g(&[(0.0, "#1C2A3A", 0.50)], 1.0, 0.0, 0.0), plate("#FFFFFF", 0.0, 0.0, 0.13, 4.0, 0.0), LINE),
    look("Squircle", Full, CLEAR, plate("#1E1E1E", 0.35, 0.62, 0.92, 12.0, 0.0), Mark::None),
    look("Matter", Full, CLEAR, plate("#2B2B2B", 0.70, 0.70, 1.0, 8.0, 0.0), Mark::Line(21.0, 12.0, 4.0)).marks("accent-light", "#FFFFFF"),
    look("Bubbles", Full, g(&[(0.0, "#171717", 1.0)], 0.0, 0.0, 0.0), plate("#8A8A8A", 0.18, 0.30, 0.42, 99.0, 0.25), Mark::Ring(3.0)).marks("#5F87B9", "#767676"),
    look("RosePine", Full, CLEAR, plate("#302D47", 1.0, 1.0, 1.0, 6.0, 0.0), Mark::Ring(2.0)).marks("#EBBCBA", "#302D47"),
    look("xdark", Full, CLEAR, plate("#000000", 1.0, 1.0, 1.0, 13.0, 0.0), Mark::Line(16.0, 6.0, 3.0)).marks("#FACC15", "#6B6B6B"),
    look("BottomDensy", Full, CLEAR, plate("#FFFFFF", 0.0, 0.0, 0.0, 4.0, 0.0), Mark::Line(32.0, 2.0, 2.0)).marks("#FEF9F0", "#8F8F8F").tall(40.0),
    look("FluentGlass", Full, CLEAR, plate("accent", 0.0, 0.0, 0.32, 8.0, 0.0), Mark::Line(30.0, 30.0, 4.0)).marks("accent", "accent-dark"),
    look("Pills", Full, CLEAR, plate("#D8D8D8", 0.20, 0.20, 0.42, 99.0, 0.22), Mark::Line(14.0, 5.0, 3.0)),
    look(
        "WinXP",
        Full,
        g(&[(0.0, "#3168D5", 1.0), (0.1, "#4993E6", 1.0), (0.35, "#2157D7", 1.0), (0.8, "#2663E0", 1.0), (1.0, "#1941A5", 1.0)], 0.0, 0.0, 0.0),
        plate("#1A3F9C", 0.0, 0.35, 0.90, 3.0, 0.12),
        Mark::None,
    )
    .tall(40.0),
    look(
        "WinXP Zune",
        Full,
        g(&[(0.0, "#656565", 1.0), (0.1, "#363636", 1.0), (0.8, "#363636", 1.0), (1.0, "#1E1E1E", 1.0)], 0.0, 0.0, 0.0),
        plate("#6B6B6B", 0.0, 0.45, 0.95, 2.0, 0.15),
        Mark::None,
    )
    .tall(40.0),
    look(
        "WinVista",
        Full,
        g(&[(0.0, "#B5B9BC", 0.7), (0.03, "#909296", 0.7), (0.5, "#464B51", 0.7), (0.501, "#060F15", 0.7), (1.0, "#000000", 0.7)], 1.0, 0.0, 0.0),
        plate("#BBBBBB", 0.0, 0.08, 0.28, 2.0, 0.18),
        Mark::Line(30.0, 8.0, 2.0),
    )
    .marks("#00BEE0", "#DDDDDD"),
    look(
        "Windows7",
        Full,
        g(&[(0.0, "#DCEBFA", 0.55), (0.04, "#7F9DB9", 0.35), (0.5, "#4C6A88", 0.32), (0.501, "#1D3247", 0.45), (1.0, "#2B4763", 0.45)], 1.0, 0.0, 0.0),
        plate("#FFFFFF", 0.0, 0.16, 0.38, 3.0, 0.35),
        Mark::None,
    ),
    look("Aeris", Full, g(&[(0.0, "#1C1C1C", 0.45)], 1.0, 0.0, 0.0), plate("#33AAFF", 0.0, 0.0, 0.22, 0.0, 0.0), Mark::Under(3.0)).marks("#33AAFF", "#33AAFF"),
    look("Plasma", Full, g(&[(0.0, "#1B1E20", 0.60)], 1.0, 0.0, 0.0), plate("accent", 0.0, 0.18, 0.50, 0.0, 0.0), Mark::Under(3.0)).marks("accent-light", "#808080"),
    look("Oversimplified&Accentuated", Full, g(&[(0.0, "#000000", 0.60)], 1.0, 0.0, 0.0), SOFT, Mark::Line(25.0, 8.0, 4.0)).marks("accent", "#9A9A9A"),
    look("Luminosity (Classic)", Full, g(&[(0.0, "#D8D8D8", 0.12)], 1.0, 0.0, 0.10), plate("#FFFFFF", 0.0, 0.05, 0.14, 12.0, 0.14), LINE),
    look("TaskbarToStatusbar", Full, g(&[(0.0, "#000000", 1.0)], 0.0, 0.0, 0.0), plate("#FFFFFF", 0.0, 0.0, 0.14, 4.0, 0.0), Mark::Line(10.0, 4.0, 2.0)).tall(28.0),
    look("One UI 8.5 (Taskbar)", Full, g(&[(0.0, "#17171A", 0.72)], 1.0, 0.0, 0.0), plate("#FFFFFF", 0.0, 0.0, 0.10, 12.0, 0.0), Mark::Line(12.0, 4.0, 4.0)).marks("#FFFFFF", "#9A9AA0"),
    look("WindowGlass", Float, g(&[(0.0, "#808080", 0.08)], 1.0, 10.0, 0.30), plate("#808080", 0.0, 0.10, 0.28, 8.0, 0.16), LINE),
    look("Surface", Float, g(&[(0.0, "#FFFFFF", 0.07)], 1.0, 20.0, 0.25), plate("#000000", 0.0, 0.55, 0.88, 12.0, 0.0), LINE),
    look("Borderless", Float, g(&[(0.0, "#202020", 0.70)], 1.0, 6.0, 0.0), SOFT, LINE),
    look("LiquidGlass2", Float, g(&[(0.0, "#101010", 0.22)], 1.0, 30.0, 0.0).edged("#D3D3D3", 0.44), plate("#FFFFFF", 0.0, 0.0, 0.0, 14.0, 0.0), Mark::Line(4.5, 4.5, 4.2)).marks("#FFFFFF", "#B0B0B0"),
    look("OS26 Liquid Glass (Clear taskbar)", Float, g(&[(0.0, "#FFFFFF", 0.09)], 1.0, 20.0, 0.25), plate("#FFFFFF", 0.08, 0.14, 0.24, 13.0, 0.28), Mark::Line(12.0, 6.0, 5.0)).marks("#60CDFF", "#FFFFFF"),
    look("OS26 Liquid Glass (Dark taskbar)", Float, g(&[(0.0, "#101010", 0.40)], 1.0, 20.0, 0.19), plate("#2F2F2F", 0.60, 0.80, 1.0, 13.0, 0.20), Mark::Line(12.0, 6.0, 5.0)).marks("#60CDFF", "#FFFFFF"),
    look("FrostyGlass", Float, g(&[(0.0, "#1F1F1F", 0.20)], 1.0, 10.0, 0.0).edged("#808080", 0.45), plate("#FFFFFF", 0.0, 0.04, 0.12, 7.0, 0.0), LINE),
    look("FrostedAcrylic", Float, g(&[(0.0, "#2C2C2C", 0.55)], 1.0, 22.0, 0.14), plate("#FFFFFF", 0.0, 0.05, 0.12, 14.0, 0.0), LINE),
    look("DockLike", Dock, g(&[(0.0, "#000000", 0.80)], 1.0, 10.0, 0.0), SOFT, LINE),
    look("TaskbarXII", Dock, g(&[(0.0, "#202020", 0.88)], 1.0, 4.0, 0.08), SOFT, LINE),
    look("Luminosity (Dock)", Dock, g(&[(0.0, "#D8D8D8", 0.12)], 1.0, 16.0, 0.14), plate("#FFFFFF", 0.0, 0.05, 0.14, 12.0, 0.14), LINE),
    look("LayerMicaUI", Dock, g(&[(0.0, "#1F1F1F", 0.62)], 1.0, 8.0, 0.0).edged("#757575", 0.40), plate("#FFFFFF", 0.05, 0.07, 0.14, 5.0, 0.07), Mark::Line(18.0, 8.0, 3.0)),
    look("Fluid", Dock, g(&[(0.0, "#2A2A2A", 0.55)], 1.0, 12.0, 0.10), plate("#FFFFFF", 0.0, 0.03, 0.09, 9.0, 0.09), Mark::Line(12.0, 5.0, 3.0)),
    look("UltraWideFriendly", Dock, g(&[(0.0, "#000000", 0.40)], 0.0, 10.0, 0.0), SOFT, LINE),
    look("LiquidGlass", Dock, g(&[(0.0, "#333333", 0.22)], 1.0, 12.0, 0.0).edged("#A0A0A0", 0.45), plate("#333333", 0.0, 0.20, 0.55, 8.0, 0.22), Mark::Line(14.0, 14.0, 3.0)).marks("accent-light", "#8A8A8A"),
    look("Command Center", Dock, CLEAR, plate("#808080", 0.22, 0.30, 0.55, 8.0, 0.26), Mark::Line(21.0, 12.0, 4.0)).marks("accent", "#C8C8C8"),
    look("OS26 Liquid Glass (Clear dock)", Dock, g(&[(0.0, "#FFFFFF", 0.09)], 1.0, 20.0, 0.25), plate("#FFFFFF", 0.08, 0.14, 0.24, 15.0, 0.28), Mark::Line(12.0, 6.0, 5.0)).marks("#60CDFF", "#FFFFFF"),
    look("OS26 Liquid Glass (Dark dock)", Dock, g(&[(0.0, "#101010", 0.40)], 1.0, 20.0, 0.19), plate("#2F2F2F", 0.60, 0.80, 1.0, 15.0, 0.20), Mark::Line(12.0, 6.0, 5.0)).marks("#60CDFF", "#FFFFFF"),
    look("Blob", Dock, g(&[(0.0, "#101010", 0.96)], 0.0, 99.0, 0.0), plate("#FFFFFF", 0.0, 0.0, 0.16, 99.0, 0.0), Mark::Line(5.0, 5.0, 5.0)).marks("#FFFFFF", "#7A7A7A"),
    look("Minecraft Hotbar", Dock, g(&[(0.0, "#1A1A1A", 0.62)], 0.0, 0.0, 0.0).edged("#0A0A0A", 1.0), plate("#8B8B8B", 0.45, 0.45, 0.60, 0.0, 0.35), Mark::Ring(3.0)).marks("#FFFFFF", "#5A5A5A"),
    look("One UI 8.5 (Dock)", Dock, g(&[(0.0, "#2A2A2E", 0.60)], 1.0, 24.0, 0.08), plate("#FFFFFF", 0.0, 0.0, 0.10, 14.0, 0.0), Mark::Line(12.0, 4.0, 4.0)).marks("#FFFFFF", "#9A9AA0"),
];

/// Styles for the Start menu, clock and control menus.
pub const MENUS: &[(&str, Glass)] = &[
    ("Translucent", g(&[(0.0, "#323232", 0.30)], 1.0, 15.0, 0.0)),
    ("TintedGlass", g(&[(0.0, "#000000", 0.50)], 1.0, 14.0, 0.0)),
    ("Oversimplified&Accentuated", g(&[(0.0, "#000000", 0.60)], 1.0, 20.0, 0.0)),
    ("Raycast", g(&[(0.0, "#1A1A1C", 0.90)], 1.0, 12.0, 0.14)),
    ("WindowGlass", g(&[(0.0, "#2C2C2C", 0.55)], 1.0, 12.0, 0.22)),
    ("LiquidGlass", g(&[(0.0, "#333333", 0.40)], 1.0, 12.0, 0.0).edged("#A0A0A0", 0.45)),
    ("LiquidGlass2", g(&[(0.0, "#2C2C2C", 0.35)], 1.0, 40.0, 0.0).edged("#A8A8A8", 0.45)),
    ("OS26 Tahoe", g(&[(0.0, "#1E1E1E", 0.46)], 1.0, 34.0, 0.0).edged("#878787", 0.41)),
    ("FrostyGlass", g(&[(0.0, "#1F1F1F", 0.38)], 1.0, 10.0, 0.0).edged("#808080", 0.45)),
    ("Matter", g(&[(0.0, "#2B2B2B", 0.94)], 1.0, 16.0, 0.0)),
    ("Fluent2Inspired", g(&[(0.0, "#242424", 0.92)], 1.0, 12.0, 0.09)),
    ("Fluid", g(&[(0.0, "#2A2A2A", 0.72)], 1.0, 12.0, 0.12)),
    ("LayerMicaUI", g(&[(0.0, "#1F1F1F", 0.80)], 1.0, 10.0, 0.0).edged("#757575", 0.40)),
    ("Command Center", g(&[(0.0, "#2C2C2C", 0.62)], 1.0, 18.0, 0.26)),
    ("Down Aero", g(&[(0.0, "#2F3B4A", 0.50)], 1.0, 30.0, 0.18)),
    ("UniMenu", g(&[(0.0, "#232323", 0.72)], 1.0, 8.0, 0.0)),
    ("SunValley", g(&[(0.0, "#202020", 0.70)], 1.0, 8.0, 0.10)),
    ("21996", g(&[(0.0, "#1C2A3A", 0.62)], 1.0, 8.0, 0.0)),
    ("Metro10", g(&[(0.0, "accent-dark", 0.62)], 1.0, 20.0, 0.0)),
    ("Windows10", g(&[(0.0, "#1F1F1F", 0.80)], 1.0, 0.0, 0.10)),
    ("Windows10X", g(&[(0.0, "#1C1C1C", 0.78)], 1.0, 4.0, 0.08)),
    ("LegacyFluent", g(&[(0.0, "#171717", 0.72)], 1.0, 0.0, 0.0)),
    ("Densy", g(&[(0.0, "#1C1C1C", 0.90)], 1.0, 0.0, 0.0)),
    ("Borderless", g(&[(0.0, "#202020", 0.80)], 1.0, 8.0, 0.0)),
    ("RosePine", g(&[(0.0, "#191724", 1.0)], 0.0, 25.0, 0.0).edged("#EBBCBA", 1.0)),
    ("Everblush", g(&[(0.0, "#141B1E", 1.0)], 0.0, 8.0, 0.0).edged("#8CCF7E", 0.25)),
];

/// Nihonium's own dock, coloured by the Appearance page.
pub const OWN: &str = "Nihonium";

pub fn find(name: &str) -> &'static Look {
    static MINE: Look = look(OWN, Dock, g(&[], 1.0, 24.0, 0.0), SOFT, LINE);
    if name == OWN {
        return &MINE;
    }
    LOOKS.iter().find(|l| l.name == name).unwrap_or(&LOOKS[0])
}

/// None means the menu follows the Appearance page.
pub fn menu(name: &str) -> Option<&'static Glass> {
    MENUS.iter().find(|m| m.0 == name).map(|m| &m.1)
}

/// Blur and corner radius of a menu's window.
pub fn menu_shape(name: &str, t: &Theme) -> (f32, f32) {
    menu(name).map_or((t.radius, t.frost), |g| (g.radius, g.blur))
}

pub fn menu_plate(cv: &Cv, b: R, name: &str, t: &Theme, accent: Col) {
    match menu(name) {
        Some(g) => g.draw(cv, b, accent, 1.0),
        None => cv.glass(b, t.radius.min(b.h / 2.0), t, (t.opacity + 0.12).min(1.0)),
    }
}

/// The names Windhawk itself uses, where they differ from the ones above.
pub fn from_windhawk(taskbar: &str, start: &str, center: &str) -> (String, String, String) {
    let bar = taskbar.replace('_', " ");
    let bar = LOOKS.iter().find(|l| l.name == taskbar || l.name == bar || l.name.starts_with(&format!("{bar} ("))).unwrap_or(&LOOKS[0]).name;
    let menu = |s: &str| {
        let short = s.replace("TranslucentStartMenu", "Translucent").replace("TranslucentShell", "Translucent").replace('_', " ");
        MENUS.iter().find(|m| m.0 == short || (!short.is_empty() && (short.starts_with(m.0) || m.0.starts_with(&short)))).unwrap_or(&MENUS[0]).0
    };
    (bar.into(), menu(start).into(), menu(center).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_are_named_once_and_all_differ() {
        for (i, a) in LOOKS.iter().enumerate() {
            for b in &LOOKS[..i] {
                assert!(a.name != b.name);
                assert!(a.glass != b.glass || a.plate != b.plate || a.mark != b.mark || a.shape != b.shape, "{} looks like {}", a.name, b.name);
            }
            assert!(std::ptr::eq(find(a.name), a));
        }
        for (i, a) in MENUS.iter().enumerate() {
            assert!(MENUS[..i].iter().all(|b| a.0 != b.0 && a.1 != b.1), "{}", a.0);
        }
    }

    #[test]
    fn windhawk_names_carry_over() {
        let v = from_windhawk("SimplyTransparent", "TranslucentStartMenu", "Oversimplified&Accentuated");
        assert_eq!((v.0.as_str(), v.1.as_str(), v.2.as_str()), ("SimplyTransparent", "Translucent", "Oversimplified&Accentuated"));
        let v = from_windhawk("Luminosity", "", "nonsense");
        assert_eq!((v.0.as_str(), v.1.as_str(), v.2.as_str()), ("Luminosity (Classic)", "Translucent", "Translucent"));
    }
}

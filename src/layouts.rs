//! Ready-made desktops. A layout is a list of widgets with anchors; `arrange` turns the
//! anchors into positions, and runs again whenever sizes or the free screen area change,
//! so a layout stays aligned until the user moves something by hand.

use crate::config::Widget;
use crate::gfx::{r, R};
use crate::ui::Data;
use crate::widgets::size;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    /// Stacked down the chosen side, wrapping into another column when full.
    Side,
    /// Stacked down from the top, centred.
    Top,
    /// Centred, with its middle at this part of the screen's height. Neighbours at the same
    /// height form one group.
    Y(f32),
    /// Stacked up from the bottom, centred.
    Bottom,
    TopLeft,
    TopRight,
}

pub const LAYOUTS: &[(&str, &str)] = &[
    ("Mond", "The day in wide letters, song below"),
    ("Summit", "Greeting, day, song and icons"),
    ("Terminal", "Plain text status rows and music"),
    ("Minimal", "Day, one line of stats, music"),
    ("Essential", "Clock, system and player, one column"),
    ("Performance", "Full processor and graphics detail"),
    ("Showcase", "Spread to the corners, player below"),
];

const MARGIN: f32 = 28.0;
const GAP: f32 = 14.0;

fn w(kind: &str, variant: u32, at: At) -> (Widget, At) {
    (Widget { kind: kind.into(), variant, ..Default::default() }, at)
}

fn bare(mut x: (Widget, At)) -> (Widget, At) {
    x.0.glass = false;
    x
}

pub fn template(name: &str) -> Vec<(Widget, At)> {
    let mut v = match name {
        "Mond" => vec![
            bare(w("clock", 3, At::Y(0.15))),
            bare(w("visualizer", 3, At::Y(0.85))),
            bare(w("player", 4, At::Y(0.85))),
            bare(w("system", 4, At::Y(0.85))),
        ],
        "Summit" => vec![
            bare(w("clock", 4, At::Y(0.374))),
            bare(w("player", 5, At::Y(0.7325))),
            bare(w("links", 0, At::Y(0.904))),
            bare(w("system", 4, At::Y(0.978))),
        ],
        "Terminal" => vec![w("clock", 0, At::Side), w("system", 3, At::Side), w("player", 0, At::Side)],
        "Minimal" => vec![bare(w("clock", 1, At::Top)), w("system", 2, At::Top), bare(w("player", 3, At::Bottom))],
        "Essential" => vec![w("clock", 0, At::Side), w("system", 0, At::Side), w("player", 0, At::Side)],
        "Performance" => vec![
            w("clock", 0, At::Side),
            w("cpu", 0, At::Side),
            w("gpu", 0, At::Side),
            w("player", 0, At::Side),
            w("network", 0, At::Side),
            w("storage", 0, At::Side),
            w("processes", 0, At::Side),
        ],
        "Showcase" => {
            let mut day = bare(w("clock", 1, At::Top));
            day.0.subtitle = "d MMMM yyyy".into(); // the dial already tells the time
            vec![w("system", 0, At::TopLeft), day, w("clock", 2, At::TopRight), w("player", 1, At::Bottom)]
        }
        _ => vec![],
    };
    for (i, x) in v.iter_mut().enumerate() {
        x.0.id = i as u32 + 1;
    }
    v
}

/// Heights the originals were designed for: a 1080p desktop less its taskbar.
const DESIGN_H: f32 = 1032.0;

/// Centres each group of widgets on its height, from the top down. None when they don't fit.
fn stack(v: &[(f32, f32, f32)], area: R, k: f32) -> Option<Vec<f32>> {
    let gap = GAP * 0.6 * k;
    let mut out = vec![0.0; v.len()];
    let mut floor = area.y;
    let mut i = 0;
    while i < v.len() {
        let n = v[i..].iter().take_while(|x| x.0 == v[i].0).count();
        let tall = v[i..i + n].iter().map(|x| x.2 * k).sum::<f32>() + gap * (n - 1) as f32;
        let mut y = (area.y + area.h * v[i].0 - tall / 2.0).min(area.y + area.h - tall).max(area.y);
        if y < floor - 0.5 || v[i..i + n].iter().any(|x| x.1 * k > area.w) || tall > area.h {
            return None;
        }
        for x in 0..n {
            out[i + x] = y;
            y += v[i + x].2 * k + gap;
        }
        floor = y;
        i += n;
    }
    Some(out)
}

/// Positions `widgets` for layout `name` inside `work` (pixels). `scale` is DPI times theme
/// size, `size` the user's own factor for Mond and Summit. Returns what those two were scaled
/// by to match their original proportions on this screen, or None if the widgets are no
/// longer the ones the layout started with.
pub fn arrange(name: &str, side: &str, widgets: &mut [Widget], work: R, scale: f32, size_by: f32, d: &Data) -> Option<f32> {
    let t = template(name);
    if t.is_empty() || t.len() != widgets.len() || t.iter().zip(widgets.iter()).any(|(a, b)| a.0.kind != b.kind) {
        return None;
    }
    let shown: Vec<usize> = (0..t.len()).filter(|i| widgets[*i].enabled).collect();
    if matches!(t[0].1, At::Y(_)) {
        let area = work_inset(work, MARGIN * 0.6 * scale);
        let v: Vec<(f32, f32, f32)> = shown
            .iter()
            .map(|i| {
                let (w, h) = size(&widgets[*i], d);
                let At::Y(y) = t[*i].1 else { unreachable!() };
                (y, w * widgets[*i].scale, h * widgets[*i].scale)
            })
            .collect();
        let mut fit = work.h / DESIGN_H / scale;
        let ys = loop {
            if let Some(ys) = stack(&v, area, scale * size_by * fit) {
                break ys;
            }
            fit *= 0.97;
            if fit < 0.05 {
                return Some(fit);
            }
        };
        let k = scale * size_by * fit;
        let widest = v.iter().map(|x| x.1 * k).fold(0.0, f32::max);
        let axis = match side {
            "left" => area.x + widest / 2.0,
            "right" => area.x + area.w - widest / 2.0,
            _ => work.x + work.w / 2.0,
        };
        for ((i, x), y) in shown.iter().zip(&v).zip(ys) {
            (widgets[*i].x, widgets[*i].y) = ((axis - x.1 * k / 2.0).round() as i32, y.round() as i32);
        }
        return Some(fit);
    }
    let (m, gap) = (MARGIN * scale, GAP * scale);
    let area = work_inset(work, m);
    let (mut y, mut edge, mut col_w) = (area.y, 0.0f32, 0.0f32);
    let mut top = area.y;
    // Centred groups share one axis, moved over together for the left and right sides.
    let widest = shown.iter().filter(|i| matches!(t[**i].1, At::Bottom | At::Top)).map(|i| size(&widgets[*i], d).0 * scale * widgets[*i].scale).fold(0.0, f32::max);
    let axis = match side {
        _ if widest == 0.0 || t.iter().any(|x| matches!(x.1, At::TopLeft | At::TopRight)) => area.x + area.w / 2.0,
        "left" => area.x + widest / 2.0,
        "right" => area.x + area.w - widest / 2.0,
        _ => area.x + area.w / 2.0,
    };
    let below: Vec<f32> = shown.iter().filter(|i| t[**i].1 == At::Bottom).map(|i| size(&widgets[*i], d).1 * scale * widgets[*i].scale).collect();
    let mut low = area.y + area.h - below.iter().sum::<f32>() - gap * below.len().saturating_sub(1) as f32;
    for i in shown {
        let w = &mut widgets[i];
        let (lw, lh) = size(w, d);
        let (pw, ph) = (lw * scale * w.scale, lh * scale * w.scale);
        let (x, py) = match t[i].1 {
            At::Side => {
                if y > area.y && y + ph > area.y + area.h + 1.0 {
                    edge += col_w + gap;
                    y = area.y;
                    col_w = 0.0;
                }
                let x = if side == "left" { area.x + edge } else { area.x + area.w - edge - pw };
                let at = y;
                y += ph + gap;
                col_w = col_w.max(pw);
                (x, at)
            }
            At::Top => {
                let at = top;
                top += ph + gap;
                (axis - pw / 2.0, at)
            }
            At::Bottom | At::Y(_) => {
                let at = low;
                low += ph + gap;
                (axis - pw / 2.0, at)
            }
            At::TopLeft => (area.x, area.y),
            At::TopRight => (area.x + area.w - pw, area.y),
        };
        (w.x, w.y, w.screen) = (x.round() as i32, py.round() as i32, None);
    }
    Some(1.0)
}

/// Where a hand-placed widget goes while the screen it was placed on is away: the same spot in
/// proportion, and somewhat smaller on a smaller screen. Gives the place and the extra scale.
pub fn adapt(at: (i32, i32), size: (f32, f32), from: [i32; 4], full: R, work: R) -> (i32, i32, f32) {
    let from = from.map(|v| v as f32);
    let k = (full.w / from[2].max(1.0)).min(full.h / from[3].max(1.0)).min(1.0).sqrt().max(0.6);
    let spot = |p: f32, s: f32, a: f32, l: f32, b: f32, m: f32| {
        let mid = ((p - a + s / 2.0) / l.max(1.0)).clamp(0.0, 1.0);
        // Whatever stood a little off an edge still does.
        let (near, far) = ((p - a).clamp(0.0, 42.0) * k, (a + l - p - s).clamp(0.0, 42.0) * k);
        (b + mid * m - s * k / 2.0).min(b + m - s * k - far).max(b + near).round() as i32
    };
    (spot(at.0 as f32, size.0, from[0], from[2], work.x, work.w), spot(at.1 as f32, size.1, from[1], from[3], work.y, work.h), k)
}

/// Settings from before version 1 don't name the screen: take the smallest common one that
/// holds every widget.
pub fn guess_screen(v: &[Widget]) -> Option<[i32; 4]> {
    let old = || v.iter().filter(|w| w.enabled && w.screen.is_none() && w.x != i32::MIN);
    if old().any(|w| w.x < 0 || w.y < 0) {
        return None;
    }
    let (x, y) = (old().map(|w| w.x).max()? + 60, old().map(|w| w.y).max()? + 40);
    [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160), (5120, 2880)].into_iter().find(|s| x <= s.0 && y <= s.1).map(|s| [0, 0, s.0, s.1])
}
fn work_inset(b: R, m: f32) -> R {
    r(b.x + m, b.y + m, b.w - 2.0 * m, b.h - 2.0 * m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_its_place_on_another_screen() {
        let (full, work) = (r(0.0, 0.0, 1920.0, 1080.0), r(0.0, 0.0, 1920.0, 1008.0));
        let big = [0, 0, 3840, 2160];
        // Centred stays centred.
        let (x, _, k) = adapt((1560, 1869), (720.0, 144.0), big, full, work);
        assert!((x as f32 + 360.0 * k - 960.0).abs() <= 1.0, "{x} {k}");
        // Corners stay inside the work area.
        let (x, y, k) = adapt((3400, 2100), (720.0, 144.0), big, full, work);
        assert!(x as f32 + 720.0 * k <= 1921.0 && y as f32 + 144.0 * k <= 1009.0);
        assert_eq!(adapt((0, 0), (100.0, 100.0), big, full, work).0, 0);
        assert_eq!(adapt((42, 42), (280.0, 280.0), big, full, work).0, 30);
        // A larger screen leaves the size alone.
        assert_eq!(adapt((100, 100), (100.0, 100.0), [0, 0, 1920, 1080], r(0.0, 0.0, 3840.0, 2160.0), r(0.0, 0.0, 3840.0, 2160.0)).2, 1.0);
        let at = |x, y| Widget { enabled: true, x, y, ..Default::default() };
        assert_eq!(guess_screen(&[at(42, 42), at(1560, 1869)]), Some(big));
        assert_eq!(guess_screen(&[at(-1900, 40)]), None);
    }


    /// What each widget tells the user, for spotting repeats.
    fn facts(w: &Widget) -> Vec<&'static str> {
        match (w.kind.as_str(), w.variant) {
            ("clock", 1) if !w.subtitle.is_empty() => vec!["date"],
            ("clock", 2) => vec!["time"],
            ("clock", _) => vec!["date", "time"],
            ("system", 2 | 3) => vec!["cpu", "gpu", "ram", "net"],
            ("links", _) => vec!["links"],
            ("visualizer", _) => vec!["spectrum"],
            ("system", _) => vec!["cpu", "gpu", "ram"],
            ("cpu", _) => vec!["cpu"],
            ("gpu", _) => vec!["gpu"],
            ("network", _) => vec!["net"],
            ("storage", _) => vec!["disk"],
            ("processes", _) => vec!["apps"],
            ("player", _) => vec!["music"],
            other => panic!("unlisted {other:?}"),
        }
    }

    #[test]
    fn layouts_never_repeat_a_stat() {
        for (name, _) in LAYOUTS {
            let mut seen = std::collections::HashSet::new();
            for (w, _) in template(name) {
                for f in facts(&w) {
                    assert!(seen.insert(f), "{name} shows {f} twice");
                }
            }
        }
    }

    #[test]
    fn layouts_fit_without_overlap() {
        let d = crate::sample_data(2);
        // 4K at 150%, 1080p at 100% and 150%, ultrawide.
        for (work, scale) in [
            (r(0.0, 0.0, 3840.0, 2088.0), 1.5),
            (r(0.0, 0.0, 1920.0, 1032.0), 1.0),
            (r(1008.0, 2160.0, 1920.0, 1008.0), 1.5),
            (r(-3440.0, 0.0, 3440.0, 1400.0), 1.0),
        ] {
            for (name, _) in LAYOUTS {
                for side in ["left", "center", "right"] {
                    let mut v: Vec<Widget> = template(name).into_iter().map(|x| x.0).collect();
                    let k = scale * arrange(name, side, &mut v, work, scale, 1.0, &d).unwrap();
                    assert!(k > 0.6, "{name} shrank to {k} in {work:?}");
                    let boxes: Vec<R> = v
                        .iter()
                        .map(|w| {
                            let s = size(w, &d);
                            r(w.x as f32, w.y as f32, s.0 * k, s.1 * k)
                        })
                        .collect();
                    for (i, a) in boxes.iter().enumerate() {
                        assert!(a.x >= work.x && a.y >= work.y && a.x + a.w <= work.x + work.w && a.y + a.h <= work.y + work.h, "{name} {i} off screen: {a:?} in {work:?}");
                        for b in &boxes[..i] {
                            let apart = a.x >= b.x + b.w || b.x >= a.x + a.w || a.y >= b.y + b.h || b.y >= a.y + a.h;
                            assert!(apart, "{name}: {a:?} overlaps {b:?}");
                        }
                    }
                }
            }
        }
    }

    /// Measured from the picture of the original, at 1920 x 1080.
    #[test]
    fn summit_matches_its_original_positions() {
        let d = crate::sample_data(2);
        let mut v: Vec<Widget> = template("Summit").into_iter().map(|x| x.0).collect();
        v[3].enabled = false;
        let fit = arrange("Summit", "center", &mut v, r(0.0, 0.0, 1920.0, 1080.0), 1.0, 1.0, &d).unwrap();
        let near = |a: i32, b: i32| assert!((a - b).abs() <= 14, "{a} is not near {b}");
        assert!((fit - 1.0).abs() < 0.06, "{fit}");
        near(v[0].y, 144);
        near(v[1].y + (13.0 * fit) as i32, 757);
        near(v[2].y + (26.0 * fit) as i32, 976);
    }

    #[test]
    fn edited_layouts_are_left_alone() {
        let d = crate::sample_data(2);
        let mut v: Vec<Widget> = template("Essential").into_iter().skip(1).map(|x| x.0).collect();
        assert!(arrange("Essential", "right", &mut v, r(0.0, 0.0, 1920.0, 1080.0), 1.0, 1.0, &d).is_none());
    }
}
//! Dates, units and the `{variable}` templates used by custom widgets.

use crate::sensors::Snapshot;
use crate::services::{Media, Weather};
use windows::Win32::Foundation::SYSTEMTIME;

pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// 0 = Sunday (Sakamoto's method).
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = m.clamp(1, 12);
    let y = if m < 3 { y - 1 } else { y };
    (y + y / 4 - y / 100 + y / 400 + t[m as usize - 1] + d as i32).rem_euclid(7) as u32
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Windows-style date pictures: `h hh H HH m mm s ss t tt d dd ddd dddd M MM MMM MMMM yy yyyy`,
/// with literal text in single quotes.
pub fn time(t: &SYSTEMTIME, f: &str) -> String {
    let c: Vec<char> = f.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch == '\'' {
            i += 1;
            while i < c.len() && c[i] != '\'' {
                out.push(c[i]);
                i += 1;
            }
            i += 1;
            continue;
        }
        let mut n = 1;
        while i + n < c.len() && c[i + n] == ch {
            n += 1;
        }
        let num = |v: u16| if n >= 2 { format!("{v:02}") } else { v.to_string() };
        let h12 = if t.wHour % 12 == 0 { 12 } else { t.wHour % 12 };
        match ch {
            'h' => out += &num(h12),
            'H' => out += &num(t.wHour),
            'm' => out += &num(t.wMinute),
            's' => out += &num(t.wSecond),
            't' => {
                let s = if t.wHour < 12 { "AM" } else { "PM" };
                out += if n == 1 { &s[..1] } else { s };
            }
            'd' => match n {
                1 | 2 => out += &num(t.wDay),
                3 => out += &DAYS[t.wDayOfWeek as usize % 7][..3],
                _ => out += DAYS[t.wDayOfWeek as usize % 7],
            },
            'M' => {
                let name = MONTHS[(t.wMonth.max(1) as usize - 1) % 12];
                match n {
                    1 | 2 => out += &num(t.wMonth),
                    3 => out += &name[..3],
                    _ => out += name,
                }
            }
            'y' => out += &if n <= 2 { format!("{:02}", t.wYear % 100) } else { t.wYear.to_string() },
            _ => out.extend(std::iter::repeat_n(ch, n)),
        }
        i += n;
    }
    out
}

pub fn bytes(b: u64) -> String {
    let g = b as f64 / 1073741824.0;
    if g >= 1000.0 {
        format!("{:.2} TB", g / 1024.0)
    } else if g >= 100.0 {
        format!("{g:.0} GB")
    } else if g >= 1.0 {
        format!("{g:.1} GB")
    } else {
        format!("{:.0} MB", b as f64 / 1048576.0)
    }
}

pub fn rate(b: f64) -> String {
    if b >= 1e6 {
        format!("{:.1} MB/s", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB/s", b / 1e3)
    } else {
        format!("{b:.0} B/s")
    }
}

/// Compact form for the bar and HUD.
pub fn rate_short(b: f64) -> String {
    if b >= 1e6 {
        format!("{:.1}M", b / 1e6)
    } else {
        format!("{:.0}K", b / 1e3)
    }
}

pub fn temp(c: Option<f32>, fahrenheit: bool) -> String {
    match c {
        None => "–".into(),
        Some(c) => format!("{:.0}°", if fahrenheit { c * 1.8 + 32.0 } else { c }),
    }
}

pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn uptime(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else {
        format!("{h}h {m}m")
    }
}

pub struct Vars<'a> {
    pub s: &'a Snapshot,
    pub media: &'a Media,
    pub weather: Option<&'a Weather>,
    pub now: &'a SYSTEMTIME,
    pub fahrenheit: bool,
}

impl Vars<'_> {
    /// Value on a 0..100 scale, for bars and graphs.
    pub fn number(&self, name: &str) -> Option<f32> {
        let s = self.s;
        Some(match name {
            "cpu" => s.cpu,
            "gpu" => s.gpu?,
            "ram" => s.ram_pct(),
            "vram" => s.vram_pct(),
            "cpu_temp" => s.cpu_temp?,
            "gpu_temp" => s.gpu_temp?,
            "gpu_fan" => s.gpu_fan?,
            "disk" => s.disks.first().map(|d| d.used as f32 / d.total.max(1) as f32 * 100.0)?,
            "media" if self.media.dur > 0.0 => (self.media.position() / self.media.dur * 100.0) as f32,
            _ => return None,
        })
    }

    fn text(&self, name: &str) -> Option<String> {
        if let Some(f) = name.strip_prefix("time:") {
            return Some(time(self.now, f));
        }
        let s = self.s;
        let opt = |v: Option<f32>, unit: &str| v.map_or("–".into(), |v| format!("{v:.0}{unit}"));
        Some(match name {
            "cpu" => format!("{:.0}", s.cpu),
            "gpu" => opt(s.gpu, ""),
            "ram" => format!("{:.0}", s.ram_pct()),
            "vram" => format!("{:.0}", s.vram_pct()),
            "cpu_temp" => temp(s.cpu_temp, self.fahrenheit),
            "gpu_temp" => temp(s.gpu_temp, self.fahrenheit),
            "cpu_power" => opt(s.cpu_power, " W"),
            "gpu_power" => opt(s.gpu_power, " W"),
            "gpu_fan" => opt(s.gpu_fan, "%"),
            "cpu_clock" => format!("{:.2} GHz", s.cpu_clock / 1000.0),
            "gpu_clock" => opt(s.gpu_clock, " MHz"),
            "cpu_name" => s.cpu_name.clone(),
            "gpu_name" => s.gpu_name.clone(),
            "ram_used" => bytes(s.ram_used),
            "ram_total" => bytes(s.ram_total),
            "vram_used" => bytes(s.vram_used),
            "vram_total" => bytes(s.vram_total),
            "down" => rate(s.down),
            "up" => rate(s.up),
            "disk_read" => rate(s.disk_read),
            "disk_write" => rate(s.disk_write),
            "uptime" => uptime(s.uptime),
            "title" => if self.media.active { self.media.title.clone() } else { "Nothing playing".into() },
            "artist" => self.media.artist.clone(),
            "weather" => self.weather.map_or("–".into(), |w| format!("{:.0}°", w.temp)),
            "city" => self.weather.map_or(String::new(), |w| w.city.clone()),
            "user" => std::env::var("USERNAME").unwrap_or_default(),
            _ => return None,
        })
    }

    /// Replaces every known `{name}`; unknown ones stay visible so typos are easy to spot.
    pub fn expand(&self, t: &str) -> String {
        let mut out = String::new();
        let mut rest = t;
        while let Some(i) = rest.find('{') {
            out += &rest[..i];
            let tail = &rest[i + 1..];
            match tail.find('}') {
                Some(j) => {
                    match self.text(&tail[..j]) {
                        Some(v) => out += &v,
                        None => out += &rest[i..i + j + 2],
                    }
                    rest = &tail[j + 1..];
                }
                None => {
                    out += &rest[i..];
                    return out;
                }
            }
        }
        out + rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> SYSTEMTIME {
        SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 24, wDayOfWeek: 4, wHour: 0, wMinute: 5, wSecond: 9, wMilliseconds: 0 }
    }

    #[test]
    fn date_pictures() {
        assert_eq!(time(&t(), "h:mm tt"), "12:05 AM");
        assert_eq!(time(&t(), "HH:mm:ss"), "00:05:09");
        assert_eq!(time(&t(), "dddd, MMMM d yyyy"), "Thursday, December 24 2026");
        assert_eq!(time(&t(), "ddd dd.MM.yy 'at' H"), "Thu 24.12.26 at 0");
    }

    #[test]
    fn calendar_math() {
        assert_eq!(weekday(2026, 12, 24), 4);
        assert_eq!(weekday(2000, 2, 29), 2);
        assert_eq!((days_in_month(2024, 2), days_in_month(1900, 2), days_in_month(2026, 12)), (29, 28, 31));
    }

    #[test]
    fn templates() {
        let s = Snapshot { cpu: 41.6, cpu_temp: Some(70.0), ..Default::default() };
        let m = Media::default();
        let v = Vars { s: &s, media: &m, weather: None, now: &t(), fahrenheit: false };
        assert_eq!(v.expand("CPU {cpu}% {cpu_temp} {time:H:mm}"), "CPU 42% 70° 0:05");
        assert_eq!(v.expand("{nope} {gpu} {open"), "{nope} – {open");
    }
}

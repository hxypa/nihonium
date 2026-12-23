//! Background services: now playing, audio spectrum, weather, volume, radios, system toggles.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

// ---------------------------------------------------------------- media

#[derive(Clone, Default)]
pub struct Media {
    pub active: bool,
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub art: Option<Arc<Vec<u8>>>,
    /// Changes whenever `art` does.
    pub art_key: u64,
    pub pos: f64,
    pub dur: f64,
    pub at: Option<Instant>,
}

impl Media {
    pub fn position(&self) -> f64 {
        let extra = if self.playing { self.at.map_or(0.0, |t| t.elapsed().as_secs_f64()) } else { 0.0 };
        (self.pos + extra).clamp(0.0, self.dur.max(0.0))
    }
}


pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    Seek(f64),
}

pub fn start_media(notify: impl Fn() + Send + 'static) -> (Arc<Mutex<Media>>, Sender<Cmd>) {
    let state = Arc::new(Mutex::new(Media::default()));
    let (tx, rx) = channel();
    let out = state.clone();
    std::thread::Builder::new()
        .name("media".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|o| o.get()).ok();
            let mut track = String::new();
            let mut art_tries = 0;
            loop {
                let cmd = match rx.recv_timeout(Duration::from_millis(700)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
                let asked = cmd.is_some();
                if let (Some(c), Some(s)) = (cmd, &session) {
                    let r = match c {
                        Cmd::PlayPause => s.TryTogglePlayPauseAsync(),
                        Cmd::Next => s.TrySkipNextAsync(),
                        Cmd::Prev => s.TrySkipPreviousAsync(),
                        Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * 1e7) as i64),
                    };
                    let _ = r.and_then(|o| o.get());
                    std::thread::sleep(Duration::from_millis(120));
                }
                if publish(&out, session.as_ref(), &mut track, &mut art_tries) || asked {
                    notify();
                }            }
        })
        .expect("media thread");
    (state, tx)
}

/// Copies the current session into `out`. Returns whether anything a widget shows changed.
fn publish(
    out: &Mutex<Media>,
    session: Option<&GlobalSystemMediaTransportControlsSession>,
    track: &mut String,
    art_tries: &mut u32,
) -> bool {
    let new = session.and_then(|s| read_session(s).ok()).filter(|m| !m.title.is_empty());
    let Some(mut m) = new else {
        let mut g = out.lock().unwrap();
        let changed = g.active;
        *g = Media::default();
        track.clear();
        return changed;
    };
    let key = format!("{}\u{1}{}\u{1}{}", m.title, m.artist, m.app);
    let new_track = key != *track;
    if new_track {
        *track = key;
        *art_tries = 0;
    }
    let old = out.lock().unwrap().clone();
    m.art = if new_track { None } else { old.art.clone() };
    m.art_key = old.art_key;
    // Players often publish the cover a moment after the title.
    if m.art.is_none() && *art_tries < 6 {
        *art_tries += 1;
        m.art = session.and_then(|s| read_art(s).ok()).filter(|b| !b.is_empty()).map(Arc::new);
    }
    if new_track || m.art.is_some() != old.art.is_some() {
        m.art_key += 1;
    }
    let jumped = (m.position() - old.position()).abs() > 1.5;
    let changed = new_track || m.playing != old.playing || m.art_key != old.art_key || jumped || (m.dur - old.dur).abs() > 0.5;
    *out.lock().unwrap() = m;
    changed
}

fn read_session(s: &GlobalSystemMediaTransportControlsSession) -> Result<Media> {
    let p = s.TryGetMediaPropertiesAsync()?.get()?;
    let info = s.GetPlaybackInfo()?;
    let t = s.GetTimelineProperties()?;
    let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let mut pos = t.Position()?.Duration as f64 / 1e7;
    let dur = (t.EndTime()?.Duration - t.StartTime()?.Duration) as f64 / 1e7;
    if playing {
        let f = unsafe { GetSystemTimeAsFileTime() };
        let now = ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
        let age = (now - t.LastUpdatedTime()?.UniversalTime) as f64 / 1e7;
        if (0.0..86_400.0).contains(&age) {
            pos += age;
        }
    }
    Ok(Media {
        active: true,
        title: p.Title()?.to_string_lossy(),
        artist: p.Artist()?.to_string_lossy(),
        app: nice_app(&s.SourceAppUserModelId()?.to_string_lossy()),
        playing,
        art: None,
        art_key: 0,
        pos: pos.min(dur.max(0.0)),
        dur,
        at: Some(Instant::now()),
    })
}

fn nice_app(id: &str) -> String {
    let id = id.rsplit(['!', '\\']).next().unwrap_or(id);
    let id = id.strip_suffix(".exe").unwrap_or(id);
    let id = id.split(['.', '_']).next().unwrap_or(id);
    let mut c = id.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

fn read_art(s: &GlobalSystemMediaTransportControlsSession) -> Result<Vec<u8>> {
    let stream = s.TryGetMediaPropertiesAsync()?.get()?.Thumbnail()?.OpenReadAsync()?.get()?;
    let n = stream.Size()?.min(16 << 20) as u32;
    let r = DataReader::CreateDataReader(&stream)?;
    let n = r.LoadAsync(n)?.get()?;
    let mut b = vec![0u8; n as usize];
    r.ReadBytes(&mut b)?;
    Ok(b)
}

// ---------------------------------------------------------------- audio spectrum

pub const BANDS: usize = 50;

pub struct Spectrum {
    pub bands: Mutex<[f32; BANDS]>,
    /// Set while a visualizer is on screen; the capture is closed otherwise.
    pub wanted: AtomicBool,
}

pub fn start_spectrum(notify: impl Fn() + Send + 'static) -> Arc<Spectrum> {
    let s = Arc::new(Spectrum { bands: Mutex::new([0.0; BANDS]), wanted: AtomicBool::new(false) });
    let out = s.clone();
    std::thread::Builder::new()
        .name("spectrum".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            loop {
                if out.wanted.load(Ordering::Relaxed) {
                    // Returns on device change, error, or when no longer wanted.
                    let _ = capture(&out, &notify);
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        })
        .expect("spectrum thread");
    s
}

const FFT: usize = 2048;

fn capture(out: &Spectrum, notify: &impl Fn()) -> Result<()> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = e.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let dev_id = take_string(dev.GetId()?);
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt = client.GetMixFormat()?;
        let (channels, rate, bits) = ((*fmt).nChannels as usize, (*fmt).nSamplesPerSec as f32, (*fmt).wBitsPerSample);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None);
        CoTaskMemFree(Some(fmt as _));
        init?;
        if bits != 32 || channels == 0 {
            // The shared mix format is always 32-bit float in practice.
            std::thread::sleep(Duration::from_secs(5));
            return Ok(());
        }
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut ring = vec![0f32; FFT];
        let mut at = 0usize;
        let mut shown = [0f32; BANDS];
        let mut checked = Instant::now();
        let mut quiet = true;
        while out.wanted.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(16));
            if checked.elapsed() > Duration::from_secs(2) {
                checked = Instant::now();
                if take_string(e.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?) != dev_id {
                    return Ok(());
                }
            }
            let mut got = false;
            while cap.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let samples = std::slice::from_raw_parts(data as *const f32, if silent { 0 } else { frames as usize * channels });
                for i in 0..frames as usize {
                    let v = if silent { 0.0 } else { samples[i * channels..(i + 1) * channels].iter().sum::<f32>() / channels as f32 };
                    ring[at] = v;
                    at = (at + 1) % FFT;
                }
                got |= !silent;
                cap.ReleaseBuffer(frames)?;
            }
            let target = if got { bands_of(&ring, at, rate) } else { [0.0; BANDS] };
            let mut peak = 0f32;
            for (s, t) in shown.iter_mut().zip(target) {
                // Quick attack, slow release.
                *s = if t > *s { *s + (t - *s) * 0.6 } else { *s + (t - *s) * 0.14 };
                peak = peak.max(*s);
            }
            if peak > 0.004 || !quiet {
                quiet = peak <= 0.004;
                *out.bands.lock().unwrap() = if quiet { [0.0; BANDS] } else { shown };
                notify();
            }
        }
        client.Stop()
    }
}

unsafe fn take_string(p: windows::core::PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

fn bands_of(ring: &[f32], at: usize, rate: f32) -> [f32; BANDS] {
    let mut re: Vec<f32> = (0..FFT)
        .map(|i| {
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos();
            ring[(at + i) % FFT] * hann
        })
        .collect();
    let mut im = vec![0f32; FFT];
    fft(&mut re, &mut im);
    let (lo, hi) = (40f32, 15_000f32.min(rate / 2.0));
    let bin = |f: f32| f / rate * FFT as f32;
    std::array::from_fn(|b| {
        let a = bin(lo * (hi / lo).powf(b as f32 / BANDS as f32));
        let z = bin(lo * (hi / lo).powf((b + 1) as f32 / BANDS as f32));
        let (i0, i1) = (a.floor() as usize, (z.ceil() as usize).min(FFT / 2));
        let peak = (i0..i1.max(i0 + 1)).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).fold(0f32, f32::max);
        let db = 20.0 * (peak / (FFT as f32 / 4.0) + 1e-7).log10();
        // Music rolls off with frequency; tilt it back so the right side moves too.
        ((db + 62.0 + b as f32 * 0.36) / 62.0).clamp(0.0, 1.0).powf(1.5)
    })
}

/// In-place radix-2 FFT. Length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

// ---------------------------------------------------------------- volume

fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

/// Current output volume (0..1) and mute state.
pub fn volume() -> Option<(f32, bool)> {
    let e = endpoint().ok()?;
    unsafe { Some((e.GetMasterVolumeLevelScalar().ok()?, e.GetMute().ok()?.as_bool())) }
}

pub fn set_volume(v: f32) {
    if let Ok(e) = endpoint() {
        unsafe {
            let _ = e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
            if v > 0.0 {
                let _ = e.SetMute(false, std::ptr::null());
            }
        }
    }
}

pub fn set_mute(m: bool) {
    if let Ok(e) = endpoint() {
        unsafe {
            let _ = e.SetMute(m, std::ptr::null());
        }
    }
}

// ---------------------------------------------------------------- weather

#[derive(Clone, Default, Debug)]
pub struct Weather {
    pub city: String,
    pub temp: f32,
    pub feels: f32,
    pub wind: f32,
    pub code: u32,
    pub day: bool,
    /// (weekday 0=Sunday, code, high, low)
    pub days: Vec<(u32, u32, f32, f32)>,
}

#[derive(Default)]
pub struct WeatherState {
    pub data: Option<Weather>,
    pub error: Option<String>,
}

/// Keeps `state` fresh for the city in `cfg`. Only the city name typed by the user is sent.
pub fn start_weather(notify: impl Fn() + Send + 'static) -> (Arc<Mutex<WeatherState>>, Sender<crate::config::WeatherCfg>) {
    let state = Arc::new(Mutex::new(WeatherState::default()));
    let (tx, rx) = channel::<crate::config::WeatherCfg>();
    let out = state.clone();
    std::thread::Builder::new()
        .name("weather".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut cfg = crate::config::WeatherCfg::default();
            let mut wait = Duration::from_secs(3600);
            loop {
                match rx.recv_timeout(wait) {
                    Ok(c) => cfg = c,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                // Typing in the city box sends one message per key; act on the last.
                while let Ok(c) = rx.recv_timeout(Duration::from_millis(900)) {
                    cfg = c;
                }
                if cfg.city.trim().is_empty() {
                    *out.lock().unwrap() = WeatherState::default();
                    wait = Duration::from_secs(3600);
                } else {
                    let r = fetch_weather(&cfg);
                    wait = Duration::from_secs(if r.is_ok() { 900 } else { 60 });
                    let mut g = out.lock().unwrap();
                    match r {
                        Ok(w) => *g = WeatherState { data: Some(w), error: None },
                        Err(e) => {
                            if e == "City not found" {
                                g.data = None;
                            }
                            g.error = Some(e);
                        }
                    }
                }
                notify();
            }
        })
        .expect("weather thread");
    (state, tx)
}

struct Http(*mut std::ffi::c_void);

impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn https_get(host: &str, path: &str) -> Result<Vec<u8>> {
    unsafe {
        let open = |h: *mut std::ffi::c_void| if h.is_null() { Err(windows::core::Error::from_win32()) } else { Ok(Http(h)) };
        let s = open(WinHttpOpen(w!("Radon"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 8000, 8000, 8000, 8000)?;
        let c = open(WinHttpConnect(s.0, &HSTRING::from(host), 443, 0))?;
        let r = open(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let mut out = vec![];
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0u32;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n)?;
            if n == 0 || out.len() > 1 << 20 {
                return Ok(out);
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
    }
}

fn get_json(host: &str, path: &str) -> std::result::Result<serde_json::Value, String> {
    let body = https_get(host, path).map_err(|_| "Can't reach the weather service".to_string())?;
    serde_json::from_slice(&body).map_err(|_| "Unexpected weather reply".to_string())
}

/// What is known about newer versions of Radon.
#[derive(Clone, Default, Debug, PartialEq)]
pub enum Update {
    #[default]
    Idle,
    Checking,
    Latest,
    New(String),
    Failed,
}

fn version(s: &str) -> Option<Vec<u32>> {
    s.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect()
}

fn newer(tag: &str, mine: &str) -> Option<bool> {
    Some(version(tag)? > version(mine)?)
}

/// Asks GitHub for the newest release, once.
pub fn check_update(repo: &str, done: impl FnOnce(Update) + Send + 'static) {
    let path = format!("/repos/{}/releases/latest", repo.trim_start_matches("https://github.com/"));
    std::thread::spawn(move || {
        let tag = get_json("api.github.com", &path).ok().and_then(|j| Some(j.get("tag_name")?.as_str()?.to_string()));
        done(match tag.as_deref().and_then(|t| Some((t, newer(t, env!("CARGO_PKG_VERSION"))?))) {
            Some((t, true)) => Update::New(t.trim_start_matches('v').into()),
            Some(_) => Update::Latest,
            None => Update::Failed,
        });
    });
}

fn fetch_weather(cfg: &crate::config::WeatherCfg) -> std::result::Result<Weather, String> {
    let q: String = cfg
        .city
        .trim()
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let g = get_json("geocoding-api.open-meteo.com", &format!("/v1/search?count=1&name={q}"))?;
    let place = g["results"].get(0).ok_or("City not found")?;
    let (lat, lon) = (place["latitude"].as_f64().ok_or("City not found")?, place["longitude"].as_f64().ok_or("City not found")?);
    let unit = if cfg.fahrenheit { "&temperature_unit=fahrenheit&wind_speed_unit=mph" } else { "" };
    let v = get_json("api.open-meteo.com", &format!(
        "/v1/forecast?latitude={lat:.2}&longitude={lon:.2}&timezone=auto&forecast_days=5{unit}\
         &current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min"
    ))?;
    let c = &v["current"];
    let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0) as f32;
    let d = &v["daily"];
    let days = d["time"]
        .as_array()
        .map(|a| {
            a.iter()
                .enumerate()
                .map(|(i, t)| {
                    let mut p = t.as_str().unwrap_or("").split('-').map(|n| n.parse::<i32>().unwrap_or(1));
                    let (y, m, day) = (p.next().unwrap_or(2000), p.next().unwrap_or(1), p.next().unwrap_or(1));
                    (
                        crate::fmt::weekday(y, m as u32, day as u32),
                        d["weather_code"][i].as_u64().unwrap_or(0) as u32,
                        f(&d["temperature_2m_max"][i]),
                        f(&d["temperature_2m_min"][i]),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Weather {
        city: place["name"].as_str().unwrap_or(&cfg.city).to_string(),
        temp: c["temperature_2m"].as_f64().ok_or("Unexpected weather reply")? as f32,
        feels: f(&c["apparent_temperature"]),
        wind: f(&c["wind_speed_10m"]),
        code: c["weather_code"].as_u64().unwrap_or(0) as u32,
        day: c["is_day"].as_u64() != Some(0),
        days,
    })
}

pub fn weather_text(code: u32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "",
    }
}

// ---------------------------------------------------------------- system toggles

const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

pub fn dark_mode() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        );
    }
    v == 0
}

pub fn set_dark_mode(on: bool) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let v: u32 = !on as u32;
    unsafe {
        for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PERSONALIZE, name, REG_DWORD.0, Some(&v as *const u32 as _), 4);
        }
        let area = w!("ImmersiveColorSet");
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.0 as isize), SMTO_ABORTIFHUNG, 100, None);
    }
}

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

/// Whether Windows starts Radon, as its installer or the switch in the settings left it.
pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Radon"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Radon"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Radon"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(newer("v1.10.0", "1.9.3"), Some(true));
        assert_eq!(newer("1.0.0", "1.0.0"), Some(false));
        assert_eq!(newer("v0.9.9", "1.0.0"), Some(false));
        assert_eq!(newer("nightly", "1.0.0"), None);
    }


    #[test]
    fn spectrum_finds_a_tone() {
        let rate = 48_000.0;
        let ring: Vec<f32> = (0..FFT).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / rate).sin()).collect();
        let b = bands_of(&ring, 0, rate);
        let top = (0..BANDS).max_by(|a, c| b[*a].total_cmp(&b[*c])).unwrap();
        let want = ((1000f32 / 40.0).ln() / (15_000f32 / 40.0).ln() * BANDS as f32) as usize;
        assert!(top.abs_diff(want) <= 1, "peak in band {top}, wanted about {want}");
        assert!(bands_of(&vec![0.0; FFT], 0, rate).iter().all(|v| *v == 0.0));
    }

    #[test]
    #[ignore = "needs the network"]
    fn weather_online() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let w = fetch_weather(&crate::config::WeatherCfg { city: "São Paulo".into(), fahrenheit: false }).unwrap();
        println!("{w:?}");
        assert_eq!(w.days.len(), 5);
    }

    #[test]
    fn app_names() {
        assert_eq!(nice_app("chrome.exe"), "Chrome");
        assert_eq!(nice_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
    }
}

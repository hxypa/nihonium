//! Talking to Windows Explorer and other programs' windows: running apps, installed apps,
//! icons, the taskbar, and window frame colours. Nothing is injected into other processes.

use crate::config::Tweaks;
use crate::gfx::{Col, Gfx};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{w, Interface, Result, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut c_void)
}

// ---------------------------------------------------------------- windows

#[derive(Clone, Debug)]
pub struct AppWindow {
    pub hwnd: isize,
    pub exe: String,
    pub aumid: String,
}

pub fn class_of(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn title_of(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn exe_of(h: HWND) -> String {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    }
}

fn aumid_of(h: HWND) -> String {
    unsafe {
        SHGetPropertyStoreForWindow::<IPropertyStore>(h)
            .and_then(|s| s.GetValue(&PKEY_AppUserModel_ID))
            .map(|v| v.to_string())
            .unwrap_or_default()
    }
}

/// The windows Alt+Tab would show, minus our own.
pub fn app_windows(cache: &mut HashMap<isize, AppWindow>) -> Vec<AppWindow> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<isize>);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if !IsWindowVisible(h).as_bool() || ex & WS_EX_TOOLWINDOW.0 != 0 || (owned && ex & WS_EX_APPWINDOW.0 == 0) {
            return true.into();
        }
        if GetWindowTextLengthW(h) == 0 {
            return true.into();
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
        if cloaked == 0 {
            out.push(h.0 as isize);
        }
        true.into()
    }
    let mut list: Vec<isize> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    let me = unsafe { GetCurrentProcessId() };
    let mut out = vec![];
    for h in list {
        let w = cache.entry(h).or_insert_with(|| {
            let win = hwnd(h);
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(win, Some(&mut pid)) };
            let class = class_of(win);
            let skip = pid == me || class == "Progman" || class == "WorkerW" || class == "Windows.UI.Core.CoreWindow";
            AppWindow { hwnd: h, exe: if skip { String::new() } else { exe_of(win) }, aumid: if skip { String::new() } else { aumid_of(win) } }
        });
        if !w.exe.is_empty() {
            out.push(w.clone());
        }
    }
    cache.retain(|h, _| unsafe { IsWindow(Some(hwnd(*h))) }.as_bool());
    out.sort_by_key(|w| w.hwnd);
    out
}

pub fn activate(h: isize) {
    let w = hwnd(h);
    unsafe {
        if GetForegroundWindow() == w && !IsIconic(w).as_bool() {
            let _ = ShowWindowAsync(w, SW_MINIMIZE);
        } else {
            if IsIconic(w).as_bool() {
                let _ = ShowWindowAsync(w, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w);
        }
    }
}

/// Width over height of a window, or of its normal size while it is minimised.
pub fn window_shape(h: HWND) -> f32 {
    unsafe {
        let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() || IsIconic(h).as_bool() {
            let _ = GetWindowPlacement(h, &mut p);
            r = p.rcNormalPosition;
        }
        ((r.right - r.left) as f32 / (r.bottom - r.top).max(1) as f32).clamp(0.4, 3.0)
    }
}

/// Brings a window forward without the minimise toggle of `activate`.
pub fn focus(h: isize) {
    unsafe {
        if IsIconic(hwnd(h)).as_bool() {
            let _ = ShowWindowAsync(hwnd(h), SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd(h));
    }
}

pub fn close_window(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}

/// Minimises everything, or brings it all back.
pub fn show_desktop() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let s: Result<IShellDispatch4> = CoCreateInstance(&Shell, None, CLSCTX_ALL);
        if s.as_ref().is_ok_and(|s| s.ToggleDesktop().is_ok()) {
            // Windows finishes the job through this thread, so it has to stay a moment.
            let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut m = MSG::default();
            while std::time::Instant::now() < end {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    });
}

pub fn power(p: crate::ui::Power) {
    use crate::ui::Power;
    use std::os::windows::process::CommandExt;
    let run = |a: &str| {
        let _ = std::process::Command::new("shutdown.exe").args([a, "/t", "0"]).creation_flags(CREATE_NO_WINDOW.0).spawn();
    };
    match p {
        Power::Lock => unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        },
        Power::Sleep => {
            // Returns only after the PC wakes up again.
            std::thread::spawn(|| unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) });
        }
        Power::Restart => run("/r"),
        Power::Off => run("/s"),
    }
}

/// Is something covering the whole monitor that `h` is on (a game or full-screen video)?
pub fn fullscreen_monitor() -> Option<isize> {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || matches!(class_of(h).as_str(), "Progman" | "WorkerW" | "XamlExplorerHostIslandWindow" | "RadonWindow") {
            return None;
        }
        let mut rc = RECT::default();
        GetWindowRect(h, &mut rc).ok()?;
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut mi).as_bool() {
            return None;
        }
        let f = mi.rcMonitor;
        // A maximized window with a normal frame reaches past the edges but is not full screen.
        let framed = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        let covers = rc.left <= f.left && rc.top <= f.top && rc.right >= f.right && rc.bottom >= f.bottom;
        (covers && !framed).then_some(m.0 as isize)
    }
}

// ---------------------------------------------------------------- launching

pub fn open(target: &str) {
    launch(target, "", "");
}

pub fn open_with(target: &str, args: &str) {
    launch(target, args, "");
}

pub fn open_as_admin(target: &str) {
    launch(target, "", "runas");
}

fn launch(target: &str, args: &str, verb: &str) {
    let (t, a, v) = (wide(target), wide(args), wide(verb));
    // Shell verbs can block on slow handlers; keep that off the UI thread.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, if v.len() > 1 { PCWSTR(v.as_ptr()) } else { PCWSTR::null() }, PCWSTR(t.as_ptr()), PCWSTR(a.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL);
    });
}

// ---------------------------------------------------------------- dock model

#[derive(Clone, Debug, Default)]
pub struct DockItem {
    /// What to launch and whose icon to show.
    pub key: String,
    pub name: String,
    pub pinned: bool,
    pub windows: Vec<isize>,
    /// One of its windows is asking for attention.
    pub calling: bool,
}

#[derive(Clone, Default, Debug)]
struct Pin {
    name: String,
    exe: String,
    aumid: String,
}

#[derive(Default)]
pub struct DockModel {
    pins: HashMap<String, Pin>,
    names: HashMap<String, String>,
    pub windows: HashMap<isize, AppWindow>,
}

impl DockModel {
    /// Pinned and running apps, in the order the user dragged them into. Apps that were never
    /// moved come after those, pins first.
    pub fn build(&mut self, pins: &[String], order: &[String], running: bool) -> Vec<DockItem> {
        let mut out: Vec<DockItem> = vec![];
        for p in pins {
            let pin = self.pins.entry(p.clone()).or_insert_with(|| resolve_pin(p));
            out.push(DockItem { key: p.clone(), name: pin.name.clone(), pinned: true, windows: vec![], calling: false });
        }
        for w in app_windows(&mut self.windows) {
            let exe = w.exe.to_lowercase();
            let hosted = exe.ends_with("applicationframehost.exe");
            let at = pins.iter().position(|p| {
                let i = &self.pins[p];
                (!i.aumid.is_empty() && i.aumid.eq_ignore_ascii_case(&w.aumid)) || (!hosted && !i.exe.is_empty() && i.exe == exe)
            });
            if let Some(i) = at {
                out[i].windows.push(w.hwnd);
                continue;
            }
            if !running {
                continue;
            }
            let key = if hosted && !w.aumid.is_empty() { format!("shell:AppsFolder\\{}", w.aumid) } else { w.exe.clone() };
            if let Some(d) = out.iter_mut().find(|d| d.key.eq_ignore_ascii_case(&key)) {
                d.windows.push(w.hwnd);
            } else {
                let name = self.names.entry(key.clone()).or_insert_with(|| display_name(&key)).clone();
                out.push(DockItem { key, name, pinned: false, windows: vec![w.hwnd], calling: false });
            }
        }
        out.sort_by_key(|d| order.iter().position(|o| *o == d.key).unwrap_or(usize::MAX));
        out
    }
}

fn stem(p: &str) -> String {
    std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.into())
}

fn display_name(key: &str) -> String {
    let file_description = windows::Win32::Foundation::PROPERTYKEY {
        fmtid: GUID::from_u128(0x0CEF7D53_FA64_11D1_A203_0000F81FEDEE),
        pid: 3,
    };
    unsafe {
        let item: Result<IShellItem2> = SHCreateItemFromParsingName(&HSTRING::from(key), None);
        let Ok(i) = item else { return stem(key) };
        let take = |p: Result<PWSTR>| {
            p.ok().map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            })
        };
        if key.starts_with("shell:") {
            return take(i.GetDisplayName(SIGDN_NORMALDISPLAY)).unwrap_or_else(|| stem(key));
        }
        take(i.GetString(&file_description)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| stem(key))
    }
}

fn resolve_pin(p: &str) -> Pin {
    if let Some(id) = p.strip_prefix("shell:AppsFolder\\") {
        return Pin { name: display_name(p), exe: String::new(), aumid: id.to_string() };
    }
    if !p.to_lowercase().ends_with(".lnk") {
        return Pin { name: display_name(p), exe: p.to_lowercase(), aumid: String::new() };
    }
    let mut pin = Pin { name: stem(p), ..Default::default() };
    unsafe {
        let link: Result<IShellLinkW> = CoCreateInstance(&ShellLink, None, CLSCTX_ALL);
        if let Ok(l) = link {
            if l.cast::<IPersistFile>().and_then(|f| f.Load(&HSTRING::from(p), STGM_READ)).is_ok() {
                let mut b = [0u16; 1024];
                if l.GetPath(&mut b, std::ptr::null_mut(), 0).is_ok() {
                    let n = b.iter().position(|c| *c == 0).unwrap_or(0);
                    pin.exe = String::from_utf16_lossy(&b[..n]).to_lowercase();
                }
                if let Ok(s) = l.cast::<IPropertyStore>() {
                    pin.aumid = s.GetValue(&PKEY_AppUserModel_ID).map(|v| v.to_string()).unwrap_or_default();
                }
            }
        }
    }
    if pin.exe.is_empty() && (pin.aumid == "Microsoft.Windows.Explorer" || pin.name == "File Explorer") {
        pin.exe = format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).to_lowercase();
    }
    pin
}

/// The user's current taskbar pins, used to seed the dock.
pub fn taskbar_pins() -> Vec<String> {
    let Ok(base) = std::env::var("APPDATA") else { return vec![] };
    let dir = std::path::Path::new(&base).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    // The list Explorer keeps names shortcuts by file and Store apps by id, in taskbar order.
    let band = taskband();
    let mut v: Vec<(usize, String)> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let name: Vec<u8> = p.file_name().unwrap_or_default().to_string_lossy().encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            (band.windows(name.len()).position(|w| w == name).unwrap_or(usize::MAX), p.to_string_lossy().into_owned())
        })
        .collect();
    v.extend(store_ids(&band).into_iter().map(|(at, id)| (at, format!("shell:AppsFolder\\{id}"))));
    v.sort();
    let mut seen = HashSet::new();
    v.into_iter().map(|x| x.1).filter(|p| seen.insert(p.clone())).collect()
}

fn taskband() -> Vec<u8> {
    use windows::Win32::System::Registry::*;
    let mut b = vec![0u8; 1 << 16];
    let mut n = b.len() as u32;
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband");
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("Favorites"), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.is_ok();
    b.truncate(if ok { n as usize } else { 0 });
    b
}

/// Finds ids such as "Claude_pzs8sxrjxfjjc!Claude" in Explorer's pin list.
fn store_ids(band: &[u8]) -> Vec<(usize, String)> {
    let mut out = vec![];
    for odd in 0..2 {
        let text: Vec<u16> = band.get(odd..).unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let part = |c: u16| u8::try_from(c).is_ok_and(|c| c.is_ascii_alphanumeric() || b"._-!".contains(&c));
        let mut at = 0;
        for run in text.split(|c| !part(*c)) {
            let s = String::from_utf16_lossy(run);
            if let Some((family, app)) = s.split_once('!') {
                if !app.is_empty() && family.rsplit_once('_').is_some_and(|f| !f.0.is_empty() && f.1.len() == 13) {
                    out.push((at * 2 + odd, s.clone()));
                }
            }
            at += run.len() + 1;
        }
    }
    out
}

// ---------------------------------------------------------------- installed apps

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub name: String,
    pub lower: String,
    pub key: String,
}

pub fn load_apps(out: Arc<Mutex<Arc<Vec<AppEntry>>>>, done: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let v = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            installed_apps().unwrap_or_default()
        };
        let settings = SETTINGS.iter().map(|(name, page)| AppEntry { name: name.to_string(), lower: name.to_lowercase(), key: format!("ms-settings:{page}") });
        *out.lock().unwrap() = Arc::new(v.into_iter().chain(settings).collect());
        done();
    });
}

unsafe fn installed_apps() -> Result<Vec<AppEntry>> {
    let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
    let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut v = vec![];
    let mut seen = HashSet::new();
    loop {
        let mut one = [None];
        let mut n = 0;
        if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
            break;
        }
        let Some(i) = one[0].take() else { break };
        let get = |k| -> Option<String> {
            let p = i.GetDisplayName(k).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        };
        let (Some(name), Some(id)) = (get(SIGDN_NORMALDISPLAY), get(SIGDN_PARENTRELATIVEPARSING)) else { continue };
        let lower = name.to_lowercase();
        let junk = id.starts_with("http") || lower.contains("uninstall") || lower.ends_with(" help") || lower.contains("readme");
        if !junk && seen.insert(lower.clone()) {
            v.push(AppEntry { name, lower, key: format!("shell:AppsFolder\\{id}") });
        }
    }
    v.sort_by(|a, b| a.lower.cmp(&b.lower));
    Ok(v)
}

impl AppEntry {
    /// Pages of Windows settings can be searched for but aren't listed as apps.
    pub fn is_setting(&self) -> bool {
        self.key.starts_with("ms-settings:")
    }
}

const SETTINGS: &[(&str, &str)] = &[
    ("Bluetooth and devices", "bluetooth"),
    ("Wi-Fi settings", "network-wifi"),
    ("Network and internet", "network"),
    ("VPN", "network-vpn"),
    ("Sound settings", "sound"),
    ("Volume mixer", "apps-volume"),
    ("Display settings", "display"),
    ("Night light", "nightlight"),
    ("Mouse settings", "mousetouchpad"),
    ("Keyboard settings", "keyboard"),
    ("Printers and scanners", "printers"),
    ("Wallpaper", "personalization-background"),
    ("Windows colours", "colors"),
    ("Windows Update", "windowsupdate"),
    ("Installed apps", "appsfeatures"),
    ("Default apps", "defaultapps"),
    ("Startup apps", "startupapps"),
    ("Storage settings", "storagesense"),
    ("Power and battery", "powersleep"),
    ("Date and time", "dateandtime"),
    ("Language and region", "regionlanguage"),
    ("Notifications", "notifications"),
    ("Accounts", "yourinfo"),
    ("Privacy", "privacy"),
    ("About this PC", "about"),
];

/// Works out plain sums such as "12.5*4 + 3". None for anything that isn't one.
pub fn sum(q: &str) -> Option<String> {
    fn number(s: &mut &[u8]) -> Option<f64> {
        if s.first() == Some(&b'-') {
            *s = &s[1..];
            return Some(-number(s)?);
        }
        if s.first() == Some(&b'(') {
            *s = &s[1..];
            let v = adds(s)?;
            *s = s.strip_prefix(b")")?;
            return Some(v);
        }
        let n = s.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
        let v = std::str::from_utf8(&s[..n]).ok()?.parse().ok()?;
        *s = &s[n..];
        Some(v)
    }
    fn times(s: &mut &[u8]) -> Option<f64> {
        let mut v = number(s)?;
        while let Some(c @ (b'*' | b'/' | b'%' | b'^')) = s.first().copied() {
            *s = &s[1..];
            let n = number(s)?;
            v = match c {
                b'*' => v * n,
                b'/' => v / n,
                b'%' => v % n,
                _ => v.powf(n),
            };
        }
        Some(v)
    }
    fn adds(s: &mut &[u8]) -> Option<f64> {
        let mut v = times(s)?;
        while let Some(c @ (b'+' | b'-')) = s.first().copied() {
            *s = &s[1..];
            let n = times(s)?;
            v += if c == b'+' { n } else { -n };
        }
        Some(v)
    }
    let t: String = q.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if t.len() > 80 || !t.contains(|c: char| c.is_ascii_digit()) || !t.contains(['+', '-', '*', '/', '%', '^']) {
        return None;
    }
    let mut s = t.as_bytes();
    let v = adds(&mut s).filter(|v| s.is_empty() && v.is_finite())?;
    let text = format!("{v:.8}");
    Some(text.trim_end_matches('0').trim_end_matches('.').to_string())
}

/// Best matches first: prefix, then word start, then anywhere, then letters in order.
pub fn search<'a>(apps: &'a [AppEntry], q: &str, max: usize) -> Vec<&'a AppEntry> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let mut v: Vec<(u32, &AppEntry)> = apps
        .iter()
        .filter_map(|a| {
            let rank = if a.lower == q {
                0
            } else if a.lower.starts_with(&q) {
                1
            } else if a.lower.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                2
            } else if a.lower.contains(&q) {
                3
            } else {
                let mut it = a.lower.chars();
                if q.len() < 2 || !q.chars().all(|c| it.any(|x| x == c)) {
                    return None;
                }
                4
            };
            // Of two equal matches the app goes before the settings page.
            Some((rank * 1000 + a.is_setting() as u32 * 500 + a.lower.len() as u32, a))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    // Scattered-letter matches are noise once something real was found.
    if v.first().is_some_and(|x| x.0 < 4000) {
        v.retain(|x| x.0 < 4000);
    }
    v.into_iter().take(max).map(|x| x.1).collect()
}

// ---------------------------------------------------------------- icons

type Pixels = (String, u32, u32, Vec<u8>);

/// Shell icons, fetched on a worker and cached. `get` returns None until one arrives.
pub struct Icons {
    ask: Sender<String>,
    got: Receiver<Pixels>,
    map: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
}

impl Icons {
    pub fn new(notify: impl Fn() + Send + 'static) -> Icons {
        let (ask, rx) = channel::<String>();
        let (tx, got) = channel::<Pixels>();
        std::thread::Builder::new()
            .name("icons".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                }
                for key in rx {
                    if let Ok((w, h, px)) = unsafe { icon_pixels(&key, 96) } {
                        if tx.send((key, w, h, px)).is_err() {
                            return;
                        }
                        notify();
                    }
                }
            })
            .expect("icon thread");
        Icons { ask, got, map: Default::default() }
    }

    pub fn get(&self, key: &str) -> Option<ID2D1Bitmap1> {
        if let Some(v) = self.map.borrow().get(key) {
            return v.clone();
        }
        self.map.borrow_mut().insert(key.to_string(), None);
        let _ = self.ask.send(key.to_string());
        None
    }

    /// Moves finished icons into the cache.
    pub fn collect(&self, g: &Gfx) -> bool {
        let mut any = false;
        while let Ok((k, w, h, px)) = self.got.try_recv() {
            self.map.borrow_mut().insert(k, g.bitmap(w, h, &px).ok());
            any = true;
        }
        any
    }
}

unsafe fn icon_pixels(key: &str, size: i32) -> Result<(u32, u32, Vec<u8>)> {
    let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(key), None)?;
    let bmp = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?;
    let mut info = BITMAP::default();
    GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _));
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = GetDC(None);
    let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    let _ = DeleteObject(bmp.into());
    if lines == 0 {
        return Err(E_FAIL.into());
    }
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    } else {
        // Direct2D needs valid premultiplied colour.
        px.chunks_exact_mut(4).for_each(|p| (0..3).for_each(|i| p[i] = p[i].min(p[3])));
    }
    Ok((w as u32, h as u32, px))
}

// ---------------------------------------------------------------- taskbar

fn taskbars() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) {
            v.push(h);
        }
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            v.push(h);
            after = Some(h);
        }
    }
    v
}

fn appbar_state(set: Option<isize>) -> isize {
    unsafe {
        let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
        d.hWnd = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
        match set {
            Some(v) => {
                d.lParam = LPARAM(v);
                SHAppBarMessage(ABM_SETSTATE, &mut d);
                v
            }
            None => SHAppBarMessage(ABM_GETSTATE, &mut d) as isize,
        }
    }
}

/// Whether `h` is the Windows Start menu, just opened with the Windows key. Win+S and Win+Q
/// open the search in the same window; those are left alone.
pub fn is_start(h: HWND) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    if class_of(h) != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let exe = exe_of(h).to_lowercase();
    let searching = || unsafe { GetAsyncKeyState(VK_S.0 as i32) != 0 || GetAsyncKeyState(VK_Q.0 as i32) != 0 };
    exe.ends_with("startmenuexperiencehost.exe") || exe.ends_with("searchhost.exe") && !searching()
}

/// Closes the Windows Start menu, which has the focus.
pub fn dismiss_start() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_ESCAPE, dwFlags: f, ..Default::default() } } };
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32) };
}

/// Gives `h` the focus even though the user last touched another program.
pub fn take_focus(h: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    unsafe {
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
        let joined = other != 0 && other != me && AttachThreadInput(me, other, true).as_bool();
        let _ = SetForegroundWindow(h);
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));
        if joined {
            let _ = AttachThreadInput(me, other, false);
        }
    }
}

/// Opens the Start menu the way the Windows key does, which works with the taskbar hidden.
pub fn start_menu() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LWIN, dwFlags: f, ..Default::default() } } };
    unsafe { SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32) };
}

/// Opens the Windows notification list.
pub fn notifications() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |k, f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: f, ..Default::default() } } };
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    unsafe { SendInput(&[key(VK_LWIN, down), key(VK_N, down), key(VK_N, up), key(VK_LWIN, up)], std::mem::size_of::<INPUT>() as i32) };
}

/// Themes chosen in Windhawk's taskbar, Start menu and notification center stylers.
pub fn windhawk_styles() -> (String, String, String) {
    use windows::Win32::System::Registry::*;
    let get = |id: &str| unsafe {
        let mut b = [0u16; 128];
        let mut n = 256u32;
        let key = HSTRING::from(format!(r"SOFTWARE\Windhawk\Engine\Mods\{id}\Settings"));
        let ok = RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("theme"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).is_ok();
        if ok { String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]) } else { String::new() }
    };
    (get("windows-11-taskbar-styler"), get("windows-11-start-menu-styler"), get("windows-11-notification-center-styler"))
}

/// The accent colour chosen in Windows.
pub fn accent() -> Col {
    use windows::Win32::System::Registry::*;
    let (mut v, mut n) = (0u32, 4u32);
    let key = w!(r"Software\Microsoft\Windows\DWM");
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("AccentColor"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut n)) }.is_ok();
    let c = |s: u32| (v >> s & 255) as f32 / 255.0;
    if ok { Col(c(0), c(8), c(16), 1.0) } else { Col(0.0, 0.47, 0.83, 1.0) }
}

/// Clock lines from the Windhawk taskbar clock mod, if the user has it set up.
pub fn windhawk_clock() -> Option<(String, String)> {
    use windows::Win32::System::Registry::*;
    let get = |name: PCWSTR| unsafe {
        let mut b = [0u16; 256];
        let mut n = 512u32;
        let key = w!(r"SOFTWARE\Windhawk\Engine\Mods\taskbar-clock-customization\Settings");
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        Some(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    };
    let (time, date) = (get(w!("TimeFormat"))?, get(w!("DateFormat"))?);
    Some((clock_line(&get(w!("TopLine"))?, &time, &date)?, clock_line(&get(w!("BottomLine"))?, &time, &date)?))
}

/// "%time% now" -> "h:mm' now'". Only %time% and %date% are understood.
fn clock_line(s: &str, time: &str, date: &str) -> Option<String> {
    let mut out = String::new();
    for (i, part) in s.split('%').enumerate() {
        match (i % 2, part) {
            (0, "") => {}
            (0, text) => out += &format!("'{}'", text.replace('\'', "\u{2019}")),
            (_, "time") => out += time,
            (_, "date") => out += date,
            _ => return None,
        }
    }
    Some(out)
}

fn marker() -> std::path::PathBuf {
    crate::config::dir().join("taskbar.state")
}

/// Whether hiding the Windows taskbar leaves its strip of `monitor` reserved.
pub fn taskbar_holds_space(monitor: isize) -> bool {
    let normal = std::fs::read_to_string(marker()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or_else(|| appbar_state(None));
    normal & ABS_AUTOHIDE as isize == 0 && taskbars().iter().any(|h| unsafe { MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) }.0 as isize == monitor)
}

/// Hides the Windows taskbar. The previous auto-hide setting is written to disk first, so
/// it can be put back even if this process is killed.
///
/// With `keep_space` the area it reserved stays reserved, for a replacement drawn in the
/// same place. Otherwise auto-hide is switched on so Windows gives the space to other windows.
pub fn hide_taskbar(monitor: isize, keep_space: bool) {
    let saved = std::fs::read_to_string(marker()).ok().and_then(|s| s.trim().parse().ok());
    let normal = saved.unwrap_or_else(|| {
        let now = appbar_state(None);
        let _ = std::fs::create_dir_all(crate::config::dir());
        let _ = std::fs::write(marker(), now.to_string());
        now
    });
    let want = if keep_space { normal } else { ABS_AUTOHIDE as isize };
    if appbar_state(None) != want {
        appbar_state(Some(want));
    }
    show_taskbars(false, monitor);
    cloak(false);
}

/// Shows the taskbar for a moment, at its normal position.
pub fn peek_taskbar(monitor: isize) {
    if let Some(n) = std::fs::read_to_string(marker()).ok().and_then(|s| s.trim().parse().ok()) {
        if appbar_state(None) != n {
            appbar_state(Some(n));
        }
    }
    show_taskbars(true, monitor);
}

/// The Windows pop-up of tray icons.
fn tray_popup() -> Option<HWND> {
    unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok() }
}

/// Whether the tray icons, or the menu of one of them, are showing.
pub fn tray_open() -> bool {
    tray_popup().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Makes the Windows taskbar see-through and untouchable, for while it has to be there.
fn cloak(on: bool) {
    for h in taskbars() {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let bit = WS_EX_LAYERED.0 as isize;
            if on {
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex | bit);
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
            } else if ex & bit != 0 {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !bit);
            }
        }
    }
}

/// Opens the tray icons with their bottom edge at `bottom`, centred on `x`, by pressing the
/// arrow on the hidden Windows taskbar. Pressing it again closes them.
pub fn open_tray(x: i32, bottom: i32) {
    use windows::Win32::UI::Accessibility::*;
    // Its buttons only exist while it shows, in its normal place: so it does, see-through.
    cloak(true);
    peek_taskbar(0);
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let press = || -> Result<()> {
            let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
            let mut pid = 0;
            GetWindowThreadProcessId(bar, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
            // The arrow comes first among the tray's plain buttons; its name depends on the language.
            let is = a.CreatePropertyCondition(UIA_ClassNamePropertyId, &windows::Win32::System::Variant::VARIANT::from("SystemTray.NormalButton"))?;
            let root = a.ElementFromHandle(bar)?;
            let mut found = root.FindFirst(TreeScope_Descendants, &is);
            for _ in 0..40 {
                if found.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
                found = root.FindFirst(TreeScope_Descendants, &is);
            }
            let b = found?;
            b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()
        };
        if press().is_err() {
            return;
        }
        for _ in 0..40 {
            if let Some(h) = tray_popup().filter(|h| IsWindowVisible(*h).as_bool()) {
                let mut rc = RECT::default();
                let _ = GetWindowRect(h, &mut rc);
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), x - (rc.right - rc.left) / 2, bottom - (rc.bottom - rc.top), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    });
}

/// `monitor` 0 means every screen.
fn show_taskbars(on: bool, monitor: isize) {
    for h in taskbars() {
        unsafe {
            if monitor != 0 && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
                continue;
            }
            if IsWindowVisible(h).as_bool() != on {
                let _ = ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

/// Undoes `hide_taskbar`. Safe to call when nothing was hidden.
pub fn restore_taskbar() {
    if let Ok(s) = std::fs::read_to_string(marker()) {
        cloak(false);
        show_taskbars(true, 0);
        appbar_state(Some(s.trim().parse().unwrap_or(0)));
        let _ = std::fs::remove_file(marker());
    }
}

/// Body of `radon --guard <pid>`: waits for the main process to end, then restores the taskbar.
pub fn guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    restore_taskbar();
}

/// Same command Explorer's own "Show desktop icons" menu entry sends.
pub fn toggle_desktop_icons() {
    unsafe {
        let Ok(progman) = FindWindowW(w!("Progman"), None) else { return };
        let mut view = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok();
        let mut worker = None;
        while view.is_none() {
            let Ok(next) = FindWindowExW(None, worker, w!("WorkerW"), None) else { return };
            worker = Some(next);
            view = FindWindowExW(Some(next), None, w!("SHELLDLL_DefView"), None).ok();
        }
        if let Some(v) = view {
            let _ = PostMessageW(Some(v), WM_COMMAND, WPARAM(0x7402), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------- window frames

/// Colours window borders and title bars through DWM. Remembers what it touched so
/// switching the option off returns those windows to normal.
#[derive(Default)]
pub struct Frames {
    done: HashMap<isize, (u32, u32, u32)>,
}

impl Frames {
    pub fn apply(&mut self, t: &Tweaks, windows: &HashMap<isize, AppWindow>) {
        const DEFAULT: u32 = 0xFFFF_FFFF;
        let on = t.color_borders || t.color_titlebars || t.corners != "default";
        if !on && self.done.is_empty() {
            return;
        }
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        let color = |s: &str| Col::hex(s).map_or(DEFAULT, |c| c.colorref());
        let corner = match t.corners.as_str() {
            "round" => DWMWCP_ROUND,
            "small" => DWMWCP_ROUNDSMALL,
            "square" => DWMWCP_DONOTROUND,
            _ => DWMWCP_DEFAULT,
        }
        .0 as u32;
        for (h, w) in windows {
            if w.exe.is_empty() {
                continue;
            }
            let border = match t.color_borders {
                true if *h == fg => color(&t.border_active),
                true => color(&t.border_inactive),
                false => DEFAULT,
            };
            let caption = if t.color_titlebars { color(&t.titlebar) } else { DEFAULT };
            let want = (border, caption, corner);
            if self.done.get(h).copied().unwrap_or((DEFAULT, DEFAULT, 0)) == want {
                continue;
            }
            set_frame(*h, want);
            self.done.insert(*h, want);
        }
        self.done.retain(|h, _| windows.contains_key(h));
        if !on {
            self.done.clear();
        }
    }

    pub fn reset(&mut self) {
        for (h, _) in self.done.drain() {
            set_frame(h, (0xFFFF_FFFF, 0xFFFF_FFFF, 0));
        }
    }
}

fn set_frame(h: isize, v: (u32, u32, u32)) {
    for (a, v) in [(DWMWA_BORDER_COLOR, v.0), (DWMWA_CAPTION_COLOR, v.1), (DWMWA_WINDOW_CORNER_PREFERENCE, v.2)] {
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd(h), a, &v as *const u32 as _, 4);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hides the real taskbar for a second or two, then lets the watchdog bring it back.
    /// Run with RADON_HOME set to a scratch folder and RADON_EXE to a built radon.exe.
    #[test]
    #[ignore = "touches the real taskbar"]
    fn taskbar_comes_back_after_a_crash() {
        let shown = || taskbars().iter().filter(|h| unsafe { IsWindowVisible(**h).as_bool() }).count();
        let (before, state) = (shown(), appbar_state(None));
        assert!(before > 0);
        let mut victim = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let mut guard = std::process::Command::new(std::env::var("RADON_EXE").unwrap()).args(["--guard", &victim.id().to_string()]).spawn().unwrap();
        hide_taskbar(0, true);
        let hidden = shown();
        peek_taskbar(0);
        let peeked = shown();
        hide_taskbar(0, false);
        victim.kill().unwrap();
        let _ = victim.wait();
        let _ = guard.wait();
        let (after, end) = (shown(), appbar_state(None));
        restore_taskbar();
        assert_eq!((hidden, peeked, after, end), (0, before, before, state));
        assert!(!marker().exists());
    }

    #[test]
    fn imports_windhawk_clock_lines() {
        assert_eq!(clock_line("%time%", "h:mm", "d").as_deref(), Some("h:mm"));
        assert_eq!(clock_line("on %date%!", "h", "ddd").as_deref(), Some("'on 'ddd'!'"));
        assert_eq!(clock_line("%web1%", "h", "d"), None);
    }

    #[test]
    fn sums() {
        let s = |q| sum(q).unwrap_or_default();
        assert_eq!((s("2+3*4"), s("(1 + 2) / 4"), s("-2^2 + 1,000"), s("0.1+0.2")), ("14".into(), "0.75".into(), "1004".into(), "0.3".into()));
        for q in ["7-zip", "c++", "1/0", "visual", "2024", "(1+2", "3 +"] {
            assert_eq!(sum(q), None, "{q}");
        }
    }

    #[test]
    fn finds_store_pins() {
        let mut b = vec![7u8];
        b.extend("x\0Claude_pzs8sxrjxfjjc!Claude\0a_b!c\0".encode_utf16().flat_map(|c| c.to_le_bytes()));
        assert_eq!(store_ids(&b), [(5, "Claude_pzs8sxrjxfjjc!Claude".to_string())]);
    }

    #[test]
    fn search_ranks_sensibly() {
        let apps: Vec<AppEntry> = ["Visual Studio Code", "Code Writer", "Encoder", "Notepad"]
            .iter()
            .map(|n| AppEntry { name: n.to_string(), lower: n.to_lowercase(), key: String::new() })
            .collect();
        let names = |q| search(&apps, q, 9).iter().map(|a| a.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("code"), ["Code Writer", "Visual Studio Code", "Encoder"].to_vec());
        assert_eq!(names("ntpd"), ["Notepad"]);
        assert!(names("").is_empty() && names("zzz").is_empty());
    }
}

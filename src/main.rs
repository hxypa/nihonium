#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Nihonium: glass widgets, a taskbar and a Start menu for Windows 11.
//!
//! One UI thread owns every window. The window procedure only queues messages; `App`
//! drains the queue, so no handler ever runs while another one is borrowing state.

mod config;
mod custom;
mod fmt;
mod gfx;
mod layouts;
mod looks;
mod net;
mod panels;
mod sensors;
mod services;
mod settings;
mod shell;
mod tray;
mod ui;
mod widgets;

use config::Config;
use gfx::{Gfx, Scene, R};
use shell::hwnd;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use ui::{Act, Data, Ui};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_WAKE: u32 = WM_APP + 1;
const WM_SPECTRUM: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_FOREGROUND: u32 = WM_APP + 4;
const WM_APPBAR: u32 = WM_APP + 5;
const WM_SHOW: u32 = WM_APP + 6;
/// Test hook: clicks through the window's own input path without moving the real pointer.
const WM_FAKE: u32 = WM_APP + 7;

// The demo build can run beside the real one.
const HOST_CLASS: PCWSTR = if cfg!(feature = "demo") { w!("NihoniumDemoHost") } else { w!("NihoniumHost") };
const MUTEX: PCWSTR = if cfg!(feature = "demo") { w!("NihoniumDemoInstance") } else { w!("NihoniumSingleInstance") };

const HK_LAUNCHER: i32 = 1;
const HK_CONTROLS: i32 = 2;

type Msg = (isize, u32, usize, isize);

thread_local! {
    static QUEUE: RefCell<VecDeque<Msg>> = const { RefCell::new(VecDeque::new()) };
    static HAND: Cell<bool> = const { Cell::new(false) };
}
static HOST: AtomicIsize = AtomicIsize::new(0);
static SCREEN: AtomicU32 = AtomicU32::new(0);

fn wake() {
    post(WM_WAKE);
}

fn post(m: u32) {
    let h = HOST.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), m, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let queue = || QUEUE.with(|q| q.borrow_mut().push_back((h.0 as isize, m, wp.0, lp.0)));
    match m {
        WM_MOUSEACTIVATE => {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            return LRESULT(if ex & WS_EX_NOACTIVATE.0 != 0 { MA_NOACTIVATE } else { MA_ACTIVATE } as isize);
        }
        WM_SETCURSOR => {
            let c = if HAND.get() { IDC_HAND } else { IDC_ARROW };
            if let Ok(c) = LoadCursorW(None, c) {
                SetCursor(Some(c));
            }
            return LRESULT(1);
        }
        WM_PAINT => {
            let _ = ValidateRect(Some(h), None);
            queue();
            return LRESULT(0);
        }
        WM_CLOSE => {
            queue();
            return LRESULT(0);
        }
        // Reached when Explorer restarts or the user signs out.
        WM_ENDSESSION if wp.0 != 0 => shell::restore_taskbar(),
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_FONTCHANGE | WM_MOUSEWHEEL | WM_CHAR | WM_KEYDOWN | WM_HOTKEY
        | WM_ACTIVATE | WM_DPICHANGED | WM_DISPLAYCHANGE | WM_DESTROY | WM_CAPTURECHANGED | WM_WAKE..=WM_FAKE => queue(),
        _ if m == taskbar_created() || m == shell_hook() => queue(),
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

fn taskbar_created() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// Windows tells every window registered for it when an app flashes its taskbar button.
fn shell_hook() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Explorer brought its taskbar back: react now rather than at the next tick.
unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 && matches!(shell::class_of(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        post(WM_FOREGROUND);
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    post(WM_FOREGROUND);
}

// ---------------------------------------------------------------- windows

#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Widget(u32),
    Bar,
    Dock,
    Tip,
    Tray,
    Preview,
    Settings,
    Controls,
    Clock,
    Start,
}

impl Role {
    /// Menus that open from the taskbar, one at a time.
    fn is_menu(self) -> bool {
        matches!(self, Role::Controls | Role::Clock | Role::Start)
    }
}

struct Win {
    hwnd: HWND,
    role: Role,
    scene: Scene,
    ui: Ui,
    dirty: bool,
    pos: (i32, i32),
    px: (i32, i32),
    scale: f32,
    /// How much smaller a widget is drawn while its own, larger screen is away.
    shrink: f32,
    painted: Instant,
}

struct Drag {
    hwnd: isize,
    grab: (i32, i32),
    moved: bool,
}

/// The live pictures of one app's windows, above its taskbar button.
struct Peek {
    key: String,
    x: f32,
    shots: Vec<panels::Shot>,
    cells: Vec<(R, R)>,
    size: (f32, f32),
    thumbs: Vec<isize>,
}

struct App {
    g: Gfx,
    cfg: Config,
    data: Data,
    wins: Vec<Win>,
    drag: Option<Drag>,
    settings: settings::Settings,
    start: panels::Start,
    controls: panels::Controls,
    cal: panels::Cal,
    taskbar: panels::Taskbar,
    tip: Option<(String, f32)>,
    /// What the pointer rests on, and since when. The time is cleared once it was acted on.
    hover: Option<(String, f32, Option<usize>)>,
    hover_at: Option<Instant>,
    away_at: Option<Instant>,
    peek: Option<Peek>,
    net: Arc<Mutex<net::Net>>,
    net_tx: Sender<net::NetCmd>,
    update: Arc<Mutex<services::Update>>,
    /// Windows that flashed and haven't been looked at since.
    alerts: std::collections::HashSet<isize>,
    fonts_time: Option<SystemTime>,
    fonts_at: Option<Instant>,
    dock_model: shell::DockModel,
    frames: shell::Frames,
    sensors: Arc<sensors::Shared>,
    media: Arc<Mutex<services::Media>>,
    media_tx: Sender<services::Cmd>,
    spectrum: Arc<services::Spectrum>,
    weather: Arc<Mutex<services::WeatherState>>,
    weather_tx: Sender<config::WeatherCfg>,
    weather_sent: config::WeatherCfg,
    apps: Arc<Mutex<Arc<Vec<shell::AppEntry>>>>,
    art_key: u64,
    front: isize,
    save_at: Option<Instant>,
    file_time: Option<SystemTime>,
    slow_at: Instant,
    second: u16,
    minute: u16,
    work: R,
    fullscreen: Option<isize>,
    peek_until: Option<Instant>,
    /// What the open tray shows, and its pictures.
    tray: Option<(std::sync::Arc<tray::Shown>, Vec<Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>>)>,
    /// A menu shown beside the settings to try a style on.
    sampling: Option<Role>,
    dock_hidden: bool,
    dock_away: Option<Instant>,
    guard: bool,
    hotkeys: [String; 2],
    config_error: Option<String>,
    closed: Vec<(Role, Instant)>,
    quit: bool,
}

fn scr(h: HWND) -> (R, R, isize, f32) {
    monitor(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}

/// Full area, work area, handle and DPI scale of a monitor.
fn monitor(m: HMONITOR) -> (R, R, isize, f32) {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let f = |r: RECT| gfx::r(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        (f(mi.rcMonitor), f(mi.rcWork), m.0 as isize, x as f32 / 96.0)
    }
}

/// A screen as it is written in the settings file.
fn corners(s: R) -> [i32; 4] {
    [s.x as i32, s.y as i32, s.w as i32, s.h as i32]
}

/// The main display first, then the others from left to right.
fn screens() -> Vec<HMONITOR> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows::core::BOOL {
        (*(out.0 as *mut Vec<HMONITOR>)).push(m);
        true.into()
    }
    let mut v: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
        let first = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        v.sort_by_key(|m| (*m != first, monitor(*m).0.x as i32));
    }
    v
}

/// The screen chosen for the bar and dock.
fn primary() -> (R, R, isize, f32) {
    nth_screen(SCREEN.load(Ordering::Relaxed))
}

/// A screen by its number, or the main one while that is away.
fn nth_screen(n: u32) -> (R, R, isize, f32) {
    let v = screens();
    monitor(v.get(n as usize).or(v.first()).copied().unwrap_or_default())
}

/// Stands in for the pointer while a drag is being tested.
#[cfg(feature = "demo")]
static FAKE_CURSOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);

fn cursor() -> (i32, i32) {
    #[cfg(feature = "demo")]
    if let Some(p) = *FAKE_CURSOR.lock().unwrap() {
        return p;
    }
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

impl App {
    fn new() -> Result<App> {
        let (cfg, config_error) = Config::load();
        let (media, media_tx) = services::start_media(wake);
        let (net, net_tx) = net::start(wake);
        let (weather, weather_tx) = services::start_weather(wake);
        let apps = Arc::new(Mutex::new(Arc::new(vec![])));
        shell::load_apps(apps.clone(), wake);
        let vol = services::volume().unwrap_or((0.0, false));
        let mut a = App {
            g: Gfx::new()?,
            data: Data {
                s: Default::default(),
                media: Default::default(),
                net: Default::default(),
                win_accent: shell::accent(),
                saved: Config::saved_names(),
                bands: [0.0; services::BANDS],
                weather: None,
                weather_error: None,
                now: unsafe { GetLocalTime() },
                art: None,
                art_color: None,
                icons: shell::Icons::new(wake),
                apps: Default::default(),
                dock: vec![],
                title: String::new(),
                volume: vol.0,
                muted: vol.1,
                    awake: false,
                notices: vec![],
                screens: 1,
                links: 6,
                screen_w: 1920.0,
                screen: gfx::r(0.0, 0.0, 1920.0, 1080.0),
                dpi: 1.0,
                update: Default::default(),
            },
            sensors: sensors::start(cfg.general.refresh_ms, wake),
            spectrum: services::start_spectrum(|| post(WM_SPECTRUM)),
            cfg,
            wins: vec![],
            drag: None,
            settings: Default::default(),
            start: Default::default(),
            controls: Default::default(),
            cal: Default::default(),
            taskbar: Default::default(),
            tip: None,
            hover: None,
            hover_at: None,
            away_at: None,
            peek: None,
            net,
            net_tx,
            update: Default::default(),
            alerts: Default::default(),
            fonts_time: fonts_mtime(),
            fonts_at: None,
            dock_model: Default::default(),
            frames: Default::default(),
            media,
            media_tx,
            weather,
            weather_tx,
            weather_sent: Default::default(),
            apps,
            art_key: 0,
            front: 0,
            save_at: None,
            file_time: None,
            slow_at: Instant::now(),
            second: 99,
            minute: 99,
            work: R::default(),
            fullscreen: None,
            peek_until: None,
            tray: None,
            sampling: None,
            dock_hidden: false,
            dock_away: None,
            guard: false,
            hotkeys: Default::default(),
            config_error,
            closed: vec![],
            quit: false,
        };
        // A leftover marker means the last run was killed while hiding the taskbar.
        if !a.cfg.tweaks.hide_taskbar {
            shell::restore_taskbar();
        }
        let first = a.cfg.general.first_run && a.config_error.is_none();
        if first {
            a.cfg.general.first_run = false;
            a.cfg.dock.pins = shell::taskbar_pins();
            if let Some(c) = shell::windhawk_clock() {
                (a.cfg.dock.clock_top, a.cfg.dock.clock_bottom) = c;
            }
            a.set_layout("Mond");
            a.cfg.save();
        }
        a.cfg.general.start_with_windows = services::autostart();
        a.file_time = a.config_mtime();
        a.data.links = a.cfg.links.len();
        a.note_screen();
        a.data.dock = a.dock_items();
        a.realign();
        a.apply();
        if first || a.config_error.is_some() {
            a.open_panel(Role::Settings);
        }
        Ok(a)
    }

    fn dock_items(&mut self) -> Vec<shell::DockItem> {
        #[cfg(feature = "demo")]
        if posing() {
            self.front = 2;
            self.data.title = "Notes".into();
            let all = self.apps.lock().unwrap().clone();
            let find = |n: &&str| all.iter().find(|a| a.name == **n);
            return STOCK.iter().filter_map(find).take(6).enumerate().map(|(i, a)| shell::DockItem { key: a.key.clone(), name: a.name.clone(), pinned: true, windows: if i < 3 { vec![i as isize + 1] } else { vec![] }, calling: false }).collect();
        }
        self.alerts.remove(&self.front);
        let k = &self.cfg.dock;
        let mut v = self.dock_model.build(&k.pins, &k.order, k.show_running);
        for i in &mut v {
            i.calling = i.windows.iter().any(|w| self.alerts.contains(w));
        }
        v
    }

    fn set_layout(&mut self, name: &str) {
        self.cfg.layout = name.to_string();
        self.cfg.widgets = layouts::template(name).into_iter().map(|x| x.0).collect();
        // New ids, so windows of the old layout close instead of morphing.
        let base = self.wins.iter().filter_map(|w| if let Role::Widget(i) = w.role { Some(i) } else { None }).max().unwrap_or(0);
        self.cfg.widgets.iter_mut().for_each(|w| w.id += base);
        self.realign();
    }

    /// The screen chosen for the layouts.
    fn widget_screen(&self) -> (R, R, isize, f32) {
        nth_screen(self.cfg.general.widgets_screen.unwrap_or(self.cfg.general.screen))
    }

    /// Puts an untouched layout back in line with the free screen area.
    fn realign(&mut self) {
        if self.cfg.layout.is_empty() {
            return;
        }
        let (_, work, _, dpi) = self.widget_screen();
        let c = &mut self.cfg;
        let k = dpi * c.theme.scale;
        let mut by = 1.0;
        if c.styled() {
            by = c.style.size;
            for w in &mut c.widgets {
                if let Some(on) = c.style.shows(&w.kind) {
                    w.enabled = *on;
                }
            }
        }
        match layouts::arrange(&c.layout, &c.layout_side, &mut c.widgets, work, k, by, &self.data) {
            Some(fit) => c.style.fit = config::Fit(fit),
            None => c.free(),
        }
        self.work = work;
    }

    /// Notes the main screen's size for the previews in settings.
    fn note_screen(&mut self) {
        (self.data.screen, _, _, self.data.dpi) = primary();
    }

    fn config_mtime(&self) -> Option<SystemTime> {
        std::fs::metadata(config::path()).and_then(|m| m.modified()).ok()
    }

    // ------------------------------------------------------------ window set

    fn find(&self, role: Role) -> Option<usize> {
        self.wins.iter().position(|w| w.role == role)
    }

    fn create(&mut self, role: Role) -> Result<usize> {
        let (mut ex, mut title) = (WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("Nihonium"));
        match role {
            Role::Widget(_) => ex |= WS_EX_NOACTIVATE,
            Role::Bar | Role::Dock | Role::Preview | Role::Tray => ex |= WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            Role::Tip => ex |= WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            Role::Settings => {
                ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_TOPMOST;
                title = w!("Nihonium Settings");
            }
            Role::Controls | Role::Clock | Role::Start => ex |= WS_EX_TOPMOST,
        }
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let h = CreateWindowExW(ex, w!("NihoniumWindow"), title, WS_POPUP, 0, 0, 10, 10, None, None, Some(inst.into()), None)?;
            let on = 1u32;
            // Both are needed for blur behind a window with no frame of its own.
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const u32 as _, 4);
            let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const u32 as _, 4);
            if matches!(role, Role::Widget(_) | Role::Bar | Role::Dock | Role::Preview | Role::Tray) {
                let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const u32 as _, 4);
            }
            if role == Role::Tip {
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            }
            let scene = Scene::new(&self.g, h)?;
            self.wins.push(Win {
                hwnd: h,
                role,
                scene,
                ui: Ui::default(),
                dirty: true,
                pos: (0, 0),
                px: (0, 0),
                scale: 1.0,
                shrink: 1.0,
                painted: Instant::now(),
            });
        }
        Ok(self.wins.len() - 1)
    }

    fn close(&mut self, role: Role) {
        if let Some(i) = self.find(role) {
            let w = self.wins.remove(i);
            self.closed.retain(|c| c.0 != role);
            self.closed.push((role, Instant::now()));
            unsafe {
                if role == Role::Bar || role == Role::Dock {
                    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: w.hwnd, ..Default::default() };
                    SHAppBarMessage(ABM_REMOVE, &mut d);
                }
                let _ = DestroyWindow(w.hwnd);
            }
        }
    }

    /// Moves/resizes a window and its drawing surface, in physical pixels.
    fn place(&mut self, i: usize, x: i32, y: i32, w: i32, h: i32) {
        let win = &mut self.wins[i];
        if win.pos == (x, y) && win.px == (w, h) {
            return;
        }
        if win.px != (w, h) {
            win.dirty = true;
            let _ = win.scene.resize(w, h);
        }
        win.pos = (x, y);
        win.px = (w, h);
        unsafe {
            let _ = SetWindowPos(win.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// Brings every window in line with the config. Cheap when nothing changed.
    fn apply(&mut self) {
        if SCREEN.swap(self.cfg.general.screen, Ordering::Relaxed) != self.cfg.general.screen {
            self.close(Role::Bar);
            self.close(Role::Dock);
        }
        self.data.screens = screens().len();
        self.data.links = self.cfg.links.len();
        let wanted: Vec<u32> = self.cfg.widgets.iter().filter(|w| w.enabled).map(|w| w.id).collect();
        let stale: Vec<Role> = self
            .wins
            .iter()
            .map(|w| w.role)
            .filter(|r| match r {
                Role::Widget(id) => !wanted.contains(id),
                Role::Bar => !self.cfg.bar.enabled,
                Role::Dock | Role::Tip | Role::Preview | Role::Tray => !self.cfg.dock.enabled,
                _ => false,
            })
            .collect();
        stale.into_iter().for_each(|r| self.close(r));
        if !self.cfg.dock.enabled || !self.cfg.dock.previews {
            self.end_hover();
        }

        for id in wanted {
            let role = Role::Widget(id);
            let is_new = self.find(role).is_none();
            let i = match self.find(role).map(Ok).unwrap_or_else(|| self.create(role)) {
                Ok(i) => i,
                Err(_) => continue,
            };
            self.fit_widget(i, id);
            let w = self.cfg.widgets.iter().find(|w| w.id == id).unwrap();
            let h = self.wins[i].hwnd;
            let (top, through) = (w.on_top, w.click_through);
            unsafe {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                let bits = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
                let want = if through { ex | bits } else { ex & !bits };
                if want != ex {
                    SetWindowLongPtrW(h, GWL_EXSTYLE, want);
                    if through {
                        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
                    }
                }
                let is_top = ex as u32 & WS_EX_TOPMOST.0 != 0;
                if is_new || is_top != top {
                    self.stack(h, top);
                }
                if is_new {
                    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                    self.wins[i].scene.appear(&self.g, 0.97, 260);
                }
            }
            self.wins[i].dirty = true;
        }
        if self.cfg.bar.enabled {
            self.sync_edge(Role::Bar);
        }
        if self.cfg.dock.enabled {
            self.sync_edge(Role::Dock);
        }
        self.wins.iter_mut().for_each(|w| w.dirty = true);

        if self.cfg.tweaks.hide_taskbar {
            if self.peek_until.is_none() {
                shell::hide_taskbar(0, self.borrows());
            }
            if !self.guard {
                self.guard = true;
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).args(["--guard", &std::process::id().to_string()]).spawn();
                }
            }
        } else {
            self.peek_until = None;
            shell::restore_taskbar();
        }
        self.frames.apply(&self.cfg.tweaks, &self.dock_model.windows);
        self.sensors.interval_ms.store(self.cfg.general.refresh_ms, Ordering::Relaxed);
        self.want_spectrum();
        if self.weather_sent != self.cfg.weather {
            self.weather_sent = self.cfg.weather.clone();
            let _ = self.weather_tx.send(self.cfg.weather.clone());
        }
        self.register_hotkeys();
    }

    /// Desktop widgets sit just above the wallpaper. Being owned by the desktop window
    /// keeps them visible when Win+D sends everything else away.
    fn stack(&self, h: HWND, top: bool) {
        unsafe {
            let progman = FindWindowW(w!("Progman"), None).unwrap_or_default();
            SetWindowLongPtrW(h, GWLP_HWNDPARENT, if top { 0 } else { progman.0 as isize });
            let after = if top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, f);
            if !top {
                let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, f);
            }
        }
    }

    /// Makes where a widget stands right now its saved place.
    fn settle(&mut self, id: u32) {
        let (Some(i), Some(n)) = (self.find(Role::Widget(id)), self.cfg.widgets.iter().position(|w| w.id == id)) else { return };
        let (win, w) = (&mut self.wins[i], &mut self.cfg.widgets[n]);
        (w.x, w.y) = win.pos;
        w.screen = Some(corners(scr(win.hwnd).0));
        w.scale *= std::mem::replace(&mut win.shrink, 1.0);
    }

    fn fit_widget(&mut self, i: usize, id: u32) {
        let Some(n) = self.cfg.widgets.iter().position(|w| w.id == id) else { return };
        let (lw, lh) = widgets::size(&self.cfg.widgets[n], &self.data);
        if self.cfg.widgets[n].x == i32::MIN {
            // Just added: drop it beside the settings window, or in the middle of the screen.
            let (full, work, _, dpi) = self.find(Role::Settings).map_or_else(primary, |s| scr(self.wins[s].hwnd));
            let step = (id % 6) as f32 * 26.0 * dpi;
            self.cfg.widgets[n].x = (work.x + 40.0 * dpi + step) as i32;
            self.cfg.widgets[n].y = (work.y + 40.0 * dpi + step) as i32;
            self.cfg.widgets[n].screen = Some(corners(full));
        }
        let all: Vec<R> = screens().into_iter().map(|m| monitor(m).0).collect();
        let seen = |w: &config::Widget| all.iter().any(|s| s.has((w.x as f32 + 20.0, w.y as f32 + 20.0)));
        let w = &self.cfg.widgets[n];
        let m = unsafe { MonitorFromPoint(POINT { x: w.x + 20, y: w.y + 20 }, MONITOR_DEFAULTTONEAREST) };
        let (full, work, _, dpi) = monitor(m);
        let scale = dpi * self.cfg.theme.scale * self.cfg.widget_scale(w);
        self.wins[i].shrink = 1.0;
        if self.cfg.layout.is_empty() {
            let lost = self.cfg.widgets.iter().any(|w| w.enabled && w.screen.is_none() && !seen(w));
            let from = w.screen.or_else(|| layouts::guess_screen(&self.cfg.widgets).filter(|_| lost));
            // Its screen is away: keep the arrangement in proportion, and the saved spot as it is.
            if let Some(from) = from.filter(|s| !all.iter().any(|r| corners(*r) == *s)) {
                let (x, y, k) = layouts::adapt((w.x, w.y), (lw * scale, lh * scale), from, full, work);
                self.wins[i].shrink = k;
                self.wins[i].scale = scale * k;
                return self.place(i, x, y, (lw * scale * k).round() as i32, (lh * scale * k).round() as i32);
            }
            if from.is_none() && seen(w) {
                self.cfg.widgets[n].screen = Some(corners(full));
            }
        }
        let w = &self.cfg.widgets[n];
        let (pw, ph) = ((lw * scale).round() as i32, (lh * scale).round() as i32);
        let x = w.x.clamp(full.x as i32 - pw / 2, (full.x + full.w) as i32 - pw / 2);
        let y = w.y.clamp(full.y as i32, ((full.y + full.h) as i32 - ph / 2).max(full.y as i32));
        self.wins[i].scale = scale;
        self.place(i, x, y, pw, ph);
    }

    /// Whether the taskbar sits in the strip that the hidden Windows one still holds.
    fn borrows(&self) -> bool {
        let c = &self.cfg;
        c.dock.enabled
            && c.tweaks.hide_taskbar
            && !c.dock.auto_hide
            && panels::plan(&self.g, c, &self.data).h * c.theme.scale <= 48.5
            // Space held on every screen would leave an empty strip on the ones without Nihonium.
            && screens().len() == 1
            && shell::taskbar_holds_space(primary().2)
    }

    /// Sizes and docks the bar or dock, reserving screen space when asked to.
    fn sync_edge(&mut self, role: Role) {
        let is_new = self.find(role).is_none();
        let Ok(i) = self.find(role).map(Ok).unwrap_or_else(|| self.create(role)) else { return };
        let (full, _, _, dpi) = primary();
        let h = self.wins[i].hwnd;
        let scale = dpi * self.cfg.theme.scale;
        self.wins[i].scale = scale;
        self.data.screen_w = full.w / scale;
        let plan = panels::plan(&self.g, &self.cfg, &self.data);
        let (reserve, thick) = match role {
            Role::Bar => (self.cfg.bar.reserve_space, self.cfg.bar.height),
            // A floating bar keeps some air between itself and maximized windows.
            _ => (self.cfg.dock.reserve_space && !self.cfg.dock.auto_hide && !self.borrows(), plan.h + if plan.h > plan.plate.h { 7.0 } else { 0.0 }),
        };
        unsafe {
            let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_APPBAR, ..Default::default() };
            if is_new {
                SHAppBarMessage(ABM_NEW, &mut d);
            }
            let t = if reserve { (thick * scale).round() as i32 } else { 0 };
            let (l, top, rr, bot) = (full.x as i32, full.y as i32, (full.x + full.w) as i32, (full.y + full.h) as i32);
            d.uEdge = if role == Role::Bar { ABE_TOP } else { ABE_BOTTOM };
            d.rc = if role == Role::Bar { RECT { left: l, top, right: rr, bottom: top + t } } else { RECT { left: l, top: bot - t, right: rr, bottom: bot } };
            // ABM_SETPOS makes Windows rearrange other windows, so only send real changes.
            let key = ui::id("reserved", 0);
            let last = self.wins[i].ui.values.get(&key).copied();
            if last != Some(t as f32) {
                self.wins[i].ui.values.insert(key, t as f32);
                if !is_new {
                    // Registering afresh, as a strip Windows dropped doesn't come back by moving it.
                    SHAppBarMessage(ABM_REMOVE, &mut d);
                    SHAppBarMessage(ABM_NEW, &mut d);
                }
                SHAppBarMessage(ABM_SETPOS, &mut d);
            }
        }
        if role == Role::Bar {
            self.place(i, full.x as i32, full.y as i32, full.w as i32, (self.cfg.bar.height * scale).round() as i32);
        } else {
            let (pw, ph) = ((plan.w * scale).round() as i32, (plan.h * scale).round() as i32);
            let y = (full.y + full.h) as i32 - if self.dock_hidden { 2 } else { ph };
            self.place(i, (full.x + (full.w - pw as f32) / 2.0) as i32, y, pw, ph);
        }
        if is_new {
            unsafe {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            self.wins[i].scene.appear(&self.g, 1.0, 260);
        }
    }

    fn open_panel(&mut self, role: Role) {
        if let Some(i) = self.find(role) {
            unsafe {
                let _ = SetForegroundWindow(self.wins[i].hwnd);
            }
            return;
        }
        if role.is_menu() {
            for other in [Role::Start, Role::Clock, Role::Controls] {
                self.close(other);
            }
        }
        let c = cursor();
        let under = monitor(unsafe { MonitorFromPoint(POINT { x: c.0, y: c.1 }, MONITOR_DEFAULTTONEAREST) });
        let docked = self.cfg.bar.enabled || self.cfg.dock.enabled;
        let (full, work, _, dpi) = if (role.is_menu() && docked) || std::env::var_os("NIHONIUM_PIN_PANELS").is_some() { primary() } else { under };
        match role {
            Role::Start => self.start = Default::default(),
            Role::Clock => self.cal = Default::default(),
            Role::Controls => {
                self.controls = Default::default();
                self.data.net.error.clear();
                let _ = self.net_tx.send(net::NetCmd::Look);
                self.poll_volume();
            }
            _ => {
                self.data.saved = Config::saved_names();
                self.cfg.general.start_with_windows = services::autostart();
            }
        }
        let (lw, lh) = match role {
            Role::Settings => settings::SIZE,
            Role::Controls => panels::controls_size(&self.g, &self.controls, &self.cfg, &self.data),
            Role::Clock => panels::CLOCK,
            _ => panels::START,
        };
        // Panels never outgrow the screen, however far the size slider is pushed.
        let scale = (dpi * self.cfg.theme.scale).min((work.h - 20.0) / lh).min((work.w - 20.0) / lw);
        let (pw, ph) = (lw * scale, lh * scale);
        let gap = 10.0 * dpi;
        let bar = self.find(Role::Dock).map(|i| (self.wins[i].pos.0 as f32, self.wins[i].px.0 as f32, self.wins[i].px.1 as f32));
        let tight = looks::find(&self.cfg.dock.look).shape == looks::Shape::Dock;
        let (x, y) = if role == Role::Settings {
            (work.x + (work.w - pw) / 2.0, work.y + (work.h - ph) / 2.0)
        } else {
            // Beside the button that opened it: above the taskbar, or below the top bar.
            let y = match bar {
                Some(b) => full.y + full.h - b.2 - ph - gap,
                None if self.cfg.bar.enabled => work.y + gap,
                None => work.y + work.h - ph - gap,
            };
            let x = match (role, bar) {
                (Role::Start, None) if self.cfg.bar.enabled => work.x + gap,
                (Role::Start, Some(_)) if self.cfg.dock.align == "left" && !tight => work.x + gap,
                (Role::Start, _) => full.x + (full.w - pw) / 2.0,
                (_, Some(b)) if tight => (b.0 + b.1 - pw).max(work.x + gap),
                _ => work.x + work.w - pw - gap,
            };
            (x, y.max(work.y + 4.0))
        };
        self.end_hover();
        let Ok(i) = self.create(role) else { return };
        self.wins[i].scale = scale;
        self.place(i, x as i32, y as i32, pw.round() as i32, ph.round() as i32);
        self.paint(i);
        unsafe {
            let h = self.wins[i].hwnd;
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        self.wins[i].scene.appear(&self.g, 0.97, 200);
    }

    /// Opens a menu beside the settings, so a style can be seen on the real thing.
    fn sample(&mut self, role: Role) {
        if self.find(role).is_none() {
            self.open_panel(role);
        }
        let (Some(s), Some(m)) = (self.find(Role::Settings), self.find(role)) else { return };
        self.sampling = Some(role);
        let (at, size, own) = (self.wins[s].pos, self.wins[s].px, self.wins[m].px);
        let h = self.wins[s].hwnd;
        let (_, work, ..) = monitor(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
        let right = at.0 + size.0 + 14;
        let left = at.0 - own.0 - 14;
        let x = if (right + own.0) as f32 <= work.x + work.w {
            right
        } else if left as f32 >= work.x {
            left
        } else {
            // No room on either side: the settings give way as far as the screen allows.
            self.place(s, (work.x + work.w) as i32 - size.0, at.1, size.0, size.1);
            work.x as i32
        };
        self.place(m, x, at.1, own.0, own.1);
        self.wins[m].dirty = true;
        unsafe {
            let _ = SetForegroundWindow(h);
        }
    }

    /// Opens, redraws or closes the glass behind Windows' tray icons.
    fn sync_tray(&mut self) {
        let Some(t) = tray::shown() else {
            if self.tray.take().is_some() {
                self.close(Role::Tray);
            }
            return;
        };
        let maps = match self.tray.take() {
            Some((old, maps)) if old.icons == t.icons => maps,
            _ => t.icons.iter().map(|i| self.g.bitmap((i.at.right - i.at.left) as u32, (i.at.bottom - i.at.top) as u32, &i.px).ok()).collect(),
        };
        let v = || t.icons.iter().map(|i| i.at);
        let scale = self.find(Role::Dock).map_or(primary().3, |i| self.wins[i].scale);
        let m = (18.0 * scale).round() as i32;
        let (l, top) = (v().map(|b| b.left).min().unwrap_or(0) - m, v().map(|b| b.top).min().unwrap_or(0) - m);
        let (rt, bot) = (v().map(|b| b.right).max().unwrap_or(0) + m, v().map(|b| b.bottom).max().unwrap_or(0) + m);
        self.tray = Some((t.clone(), maps));
        let is_new = self.find(Role::Tray).is_none();
        let Ok(i) = self.find(Role::Tray).map(Ok).unwrap_or_else(|| self.create(Role::Tray)) else { return };
        self.wins[i].scale = scale;
        self.place(i, l, top, rt - l, bot - top);
        self.paint(i);
        if is_new {
            unsafe {
                let _ = SetWindowPos(self.wins[i].hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            self.wins[i].scene.appear(&self.g, 0.97, 160);
            tray::raise();
        }
    }

    /// The settings closed: a menu that was only there to try a style goes too.
    fn end_sample(&mut self, closed: Role) {
        if closed == Role::Settings {
            if let Some(r) = self.sampling.take() {
                self.close(r);
            }
        }
    }

    /// The Windows key opened the Windows Start menu: show Nihonium's in its place.
    fn windows_key(&mut self) {
        self.toggle_panel(Role::Start);
        match self.find(Role::Start) {
            // Windows closes its own as soon as it loses the focus.
            Some(i) => shell::take_focus(self.wins[i].hwnd),
            None => shell::dismiss_start(),
        }
    }

    fn toggle_panel(&mut self, role: Role) {
        // Clicking the button that opened a panel first deactivates (closes) it;
        // treat that click as "close", not as "open again".
        let just_closed = self.closed.iter().any(|c| c.0 == role && c.1.elapsed() < Duration::from_millis(250));
        if self.find(role).is_some() {
            self.close(role);
        } else if !just_closed {
            self.open_panel(role);
        }
    }

    // ------------------------------------------------------------ painting

    fn paint(&mut self, i: usize) {
        let role = self.wins[i].role;
        if role == Role::Controls {
            self.fit_controls(i);
        }
        let mut plan = None;
        if role == Role::Dock {
            let p = panels::plan(&self.g, &self.cfg, &self.data);
            let k = self.wins[i].scale;
            if self.wins[i].px != ((p.w * k).round() as i32, (p.h * k).round() as i32) {
                self.sync_edge(Role::Dock); // an app opened, or the clock got wider
            }
            plan = Some(panels::plan(&self.g, &self.cfg, &self.data));
        }
        let mut ui = std::mem::take(&mut self.wins[i].ui);
        let (scale, px) = (self.wins[i].scale, self.wins[i].px);
        let now = Instant::now();
        // After an idle spell, treat the gap as one frame so animations start gently.
        let dt = if ui.animating { (now - self.wins[i].painted).as_secs_f32() } else { 0.016 };
        self.wins[i].painted = now;
        self.wins[i].dirty = false;
        ui.begin(dt, !self.cfg.general.smooth);
        ui.changed = false;

        let size = (px.0 as f32 / scale, px.1 as f32 / scale);
        let App { g, cfg, data, wins, settings, start, controls, cal, taskbar, tip, peek, front, tray, .. } = self;
        let theme = cfg.theme.clone();
        let win = &wins[i];
        let mut area = gfx::r(0.0, 0.0, px.0 as f32, px.1 as f32);
        let menu = |look: &str| {
            let (radius, blur) = looks::menu_shape(look, &theme);
            (radius.min(size.1 / 2.0) * scale, blur)
        };
        let round = |v: f32| v.min(size.1 / 2.0).min(size.0 / 2.0) * scale;
        let (radius, frost) = match role {
            Role::Widget(id) => match cfg.widgets.iter().find(|w| w.id == id) {
                Some(w) => (round(if w.kind == "clock" && w.variant == 2 { theme.radius.max(26.0) } else { theme.radius }), if w.glass { theme.frost } else { 0.0 }),
                None => return,
            },
            Role::Bar => (0.0, theme.frost),
            Role::Dock => {
                let look = looks::find(&cfg.dock.look);
                let p = plan.as_ref().unwrap().plate;
                area = gfx::r(p.x * scale, p.y * scale, p.w * scale, p.h * scale);
                (look.glass.radius.min(p.h / 2.0) * scale, if look.name == looks::OWN { theme.frost } else { look.glass.blur })
            }
            Role::Settings => (18.0 * scale, theme.frost.max(0.9)),
            Role::Start => menu(&cfg.dock.start_look),
            Role::Controls | Role::Clock | Role::Tip | Role::Preview | Role::Tray => menu(&cfg.dock.panel_look),
        };
        let _ = win.scene.frost(area, radius, frost);
        let result = win.scene.draw(g, scale, &theme, |cv| match role {
            Role::Widget(id) => {
                if let Some(w) = cfg.widgets.iter().find(|w| w.id == id) {
                    let ui = RefCell::new(&mut ui);
                    let draw = |cv: &gfx::Cv| widgets::draw(&mut cv.again(), &mut ui.borrow_mut(), w, cfg, data);
                    if w.glass { draw(cv) } else { cv.halo(widgets::uses_spectrum(w), draw) }
                }
            }
            Role::Bar => panels::bar(cv, &mut ui, size.0, cfg, data),
            Role::Dock => {
                let p = plan.as_ref().unwrap();
                panels::dock_glass(cv, p, cfg, data);
                let look = looks::find(&cfg.dock.look);
                let solid = look.name == looks::OWN || look.glass.fill.iter().any(|f| f.2 >= 0.4);
                let state = RefCell::new((&mut ui, taskbar));
                let draw = |cv: &gfx::Cv| {
                    let (ui, bar) = &mut *state.borrow_mut();
                    panels::dock(cv, ui, bar, p, cfg, data, *front);
                };
                // On thin glass a soft shadow keeps icons and text readable over any wallpaper.
                if solid { draw(cv) } else { cv.halo(false, draw) }
            }
            Role::Tip => {
                if let Some((t, _)) = tip {
                    panels::tip(cv, size.0, size.1, cfg, data, t);
                }
            }
            Role::Tray => {
                if let Some((t, maps)) = tray {
                    panels::tray_icons(cv, size, win.pos, scale, cfg, data, t, maps);
                }
            }
            Role::Preview => {
                if let Some(p) = peek {
                    panels::preview(cv, &mut ui, p.size, &p.shots, &p.cells, cfg, data);
                }
            }
            Role::Settings => settings::draw(cv, &mut ui, settings, cfg, data),
            Role::Controls => panels::controls(cv, &mut ui, controls, size, cfg, data),
            Role::Clock => panels::clock_menu(cv, &mut ui, cal, cfg, data),
            Role::Start => panels::start(cv, &mut ui, start, cfg, data),
        });
        if let Err(e) = result {
            // The graphics driver was reset or updated: nothing on the old device is usable.
            if e.code().0 as u32 >> 16 == 0x887A {
                self.restart();
                return;
            }
        }
        ui.end();
        if ui.inside {
            HAND.set(ui.hand);
        }
        let acts = std::mem::take(&mut ui.acts);
        let changed = ui.changed;
        self.wins[i].ui = ui;
        if changed {
            self.changed();
        }
        for a in acts {
            self.act(a, role);
        }
    }

    fn restart(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--after").arg(std::process::id().to_string()).spawn();
        }
        self.quit = true;
    }

    fn changed(&mut self) {
        self.cfg.sanitize();
        self.data.links = self.cfg.links.len();
        self.realign();
        self.save_at = Some(Instant::now() + Duration::from_millis(500));
        self.data.dock = self.dock_items();
        self.apply();
    }

    /// Resizes the control menu to its page, keeping the edge nearest the bar in place.
    fn fit_controls(&mut self, i: usize) {
        let (lw, lh) = panels::controls_size(&self.g, &self.controls, &self.cfg, &self.data);
        let w = &self.wins[i];
        let (pw, ph) = ((lw * w.scale).round() as i32, (lh * w.scale).round() as i32);
        let hangs = self.cfg.bar.enabled && !self.cfg.dock.enabled;
        let (x, y) = (w.pos.0, if hangs { w.pos.1 } else { w.pos.1 + w.px.1 - ph });
        if w.px != (pw, ph) {
            self.place(i, x, y, pw, ph);
        }
    }

    fn dirty(&mut self, f: impl Fn(Role) -> bool) {
        self.wins.iter_mut().filter(|w| f(w.role)).for_each(|w| w.dirty = true);
    }

    // ------------------------------------------------------------ actions

    fn act(&mut self, a: Act, from: Role) {
        match a {
            Act::Send(c) => {
                if matches!(c, services::Cmd::PlayPause) {
                    self.data.media.playing = !self.data.media.playing;
                }
                let _ = self.media_tx.send(c);
            }
            Act::Open(t) => {
                self.end_hover();
                match t.trim() {
                    "" => {}
                    "nihonium:power" => self.power_menu(),
                    "nihonium:sleep" => shell::power(ui::Power::Sleep),
                    "nihonium:lock" => shell::power(ui::Power::Lock),
                    "nihonium:start" => self.toggle_panel(Role::Start),
                    "nihonium:controls" => self.toggle_panel(Role::Controls),
                    "nihonium:settings" => self.open_panel(Role::Settings),
                    t => shell::open(t),
                }
            }
            Act::Activate(h) => {
                self.end_hover();
                shell::activate(h);
            }
            Act::Focus(h) => {
                self.end_hover();
                shell::focus(h);
            }
            Act::CloseWindow(h) => {
                shell::close_window(h);
                self.slow_at = Instant::now() + Duration::from_millis(150);
            }
            Act::DockMenu(n) => self.dock_menu(n),
            Act::BarMenu => self.bar_menu(),
            Act::AppMenu(key, name) => self.app_menu(key, name),
            Act::Order(keys) => {
                let d = &mut self.cfg.dock;
                let rest: Vec<String> = d.order.iter().filter(|k| !keys.contains(k)).cloned().collect();
                d.order = keys.into_iter().chain(rest).collect();
                let order = d.order.clone();
                d.pins.sort_by_key(|p| order.iter().position(|o| o == p).unwrap_or(usize::MAX));
                self.changed();
            }
            Act::Hover(h) => self.hovered(h),
            Act::ShowDesktop => shell::show_desktop(),
            Act::Net(c) => {
                self.data.net.error.clear();
                let _ = self.net_tx.send(c);
                self.dirty(|r| r == Role::Controls);
            }
            Act::Power(p) => shell::power(p),
            Act::CheckUpdate => {
                *self.update.lock().unwrap() = services::Update::Checking;
                let out = self.update.clone();
                services::check_update(settings::REPO, move |u| {
                    *out.lock().unwrap() = u;
                    wake();
                });
                wake();
            }
            Act::Copy(s) => copy_text(&s),
            Act::Clock => self.toggle_panel(Role::Clock),
            Act::Enable(id, on) => {
                self.cfg.enable(id, on);
                self.changed();
            }
            Act::SavePreset(name) => {
                self.cfg.save_as(&name);
                self.data.saved = Config::saved_names();
                self.dirty(|r| r == Role::Settings);
            }
            Act::LoadPreset(name) => {
                if self.cfg.layout.is_empty() {
                    self.cfg.previous = self.cfg.widgets.clone();
                }
                if self.cfg.load_saved(&name) {
                    let l = self.cfg.layout.clone();
                    if !l.is_empty() {
                        self.set_layout(&l);
                    }
                    self.changed();
                }
            }
            Act::DeletePreset(name) => {
                let _ = std::fs::remove_file(config::dir().join("presets").join(format!("{name}.toml")));
                self.data.saved = Config::saved_names();
                self.dirty(|r| r == Role::Settings);
            }
            Act::FontsFolder => {
                let d = config::dir().join("fonts");
                let _ = std::fs::create_dir_all(&d);
                self.fonts_time = fonts_mtime();
                shell::open(&d.to_string_lossy());
            }
            Act::Volume(v) => {
                services::set_volume(v);
                self.data.volume = v;
                self.data.muted = false;
                self.dirty(|r| matches!(r, Role::Bar | Role::Dock | Role::Controls));
            }
            Act::Mute(m) => {
                services::set_mute(m);
                self.data.muted = m;
                self.dirty(|r| matches!(r, Role::Bar | Role::Dock | Role::Controls));
            }
            Act::Awake(on) => {
                self.data.awake = on;
                unsafe {
                    SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
                }
                self.dirty(|r| r == Role::Controls);
            }
            Act::DesktopIcons => shell::toggle_desktop_icons(),
            Act::Snip => shell::open("ms-screenclip:"),
            Act::PeekTaskbar => {
                if self.cfg.tweaks.hide_taskbar {
                    self.peek_until = Some(Instant::now() + Duration::from_secs(3));
                    self.end_hover();
                    let (x, y) = cursor();
                    let (x, y) = self.find(Role::Dock).map_or((x, y), |i| {
                        let mut b = RECT::default();
                        let _ = unsafe { GetWindowRect(self.wins[i].hwnd, &mut b) };
                        (x.clamp(b.left, b.right.max(b.left)), b.top)
                    });
                    tray::toggle(x, y + 4, wake);
                }
            }
            Act::Settings => self.open_panel(Role::Settings),
            Act::Start if self.cfg.dock.own_start => self.toggle_panel(Role::Start),
            Act::Start => shell::start_menu(),
            Act::Controls => self.toggle_panel(Role::Controls),
            Act::Sample(start) => self.sample(if start { Role::Start } else { Role::Controls }),
            Act::CloseSelf => self.close(from),
            Act::Edit(id) => {
                self.settings.page = 1;
                self.settings.pick = Some(id);
                self.settings.adding = false;
                self.open_panel(Role::Settings);
                self.dirty(|r| r == Role::Settings);
            }
            Act::Layout(name) => {
                if self.cfg.layout.is_empty() {
                    self.cfg.previous = std::mem::take(&mut self.cfg.widgets);
                }
                self.set_layout(&name);
                self.changed();
            }
            Act::UndoLayout => {
                self.cfg.layout.clear();
                self.cfg.widgets = std::mem::take(&mut self.cfg.previous);
                self.changed();
            }
            Act::Autostart(on) => services::set_autostart(on),
            Act::OpenConfig => {
                self.cfg.save();
                self.file_time = self.config_mtime();
                shell::open_with("notepad.exe", &config::path().to_string_lossy());
            }
            Act::Quit => self.quit = true,
        }
    }

    // ------------------------------------------------------------ names and window previews

    /// The taskbar reports what is under the pointer each time it is drawn.
    fn hovered(&mut self, h: Option<(String, f32, Option<usize>)>) {
        let same = match (&h, &self.hover) {
            (Some(a), Some(b)) => a.0 == b.0 && a.2 == b.2,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.hover_at = h.as_ref().map(|_| Instant::now());
            self.hover = h;
            self.hover_step();
        }
    }

    /// Opens and closes labels and previews. Returns whether it is waiting for something.
    fn hover_step(&mut self) -> bool {
        const SHOW: Duration = Duration::from_millis(400);
        const HIDE: Duration = Duration::from_millis(300);
        let menu = self.wins.iter().any(|w| w.role.is_menu());
        let pictured = |a: &App, n: Option<usize>| n.filter(|_| a.cfg.dock.previews && !menu).filter(|n| a.data.dock.get(*n).is_some_and(|d| !d.windows.is_empty()));
        match (self.hover.clone(), self.hover_at) {
            (Some((_, x, n)), Some(since)) if pictured(self, n).is_some() => {
                self.away_at = None;
                self.show_tip(None);
                // Once one is open, moving along the taskbar switches straight away.
                if self.peek.is_none() && since.elapsed() < SHOW {
                    return true;
                }
                self.hover_at = None;
                self.open_peek(n.unwrap(), x);
                false
            }
            (Some((name, x, _)), Some(_)) => {
                self.close_peek();
                self.hover_at = None;
                self.show_tip(Some((name, x)).filter(|_| self.cfg.dock.labels && !menu));
                false
            }
            (Some(_), None) => {
                self.away_at = None;
                false
            }
            (None, _) => {
                self.show_tip(None);
                if self.peek.is_none() {
                    return false;
                }
                if self.find(Role::Preview).is_some_and(|i| self.wins[i].ui.inside) {
                    self.away_at = None;
                    return false;
                }
                if self.away_at.get_or_insert_with(Instant::now).elapsed() < HIDE {
                    return true;
                }
                self.close_peek();
                false
            }
        }
    }

    /// Puts labels and previews away until the pointer moves to another button.
    fn end_hover(&mut self) {
        self.hover_at = None;
        self.show_tip(None);
        self.close_peek();
    }

    fn close_peek(&mut self) {
        self.away_at = None;
        if let Some(p) = self.peek.take() {
            p.thumbs.iter().for_each(|t| unsafe {
                let _ = DwmUnregisterThumbnail(*t);
            });
            if let Some(i) = self.find(Role::Preview) {
                self.wins[i].ui.inside = false;
                unsafe {
                    let _ = ShowWindow(self.wins[i].hwnd, SW_HIDE);
                }
            }
        }
    }

    fn open_peek(&mut self, n: usize, x: f32) {
        self.close_peek();
        let (Some(item), Some(d)) = (self.data.dock.get(n).cloned(), self.find(Role::Dock)) else { return };
        let (scale, pos) = (self.wins[d].scale, self.wins[d].pos);
        let Ok(i) = self.find(Role::Preview).map(Ok).unwrap_or_else(|| self.create(Role::Preview)) else { return };
        let h = self.wins[i].hwnd;
        let mut p = Peek { key: item.key, x, shots: vec![], cells: vec![], size: (0.0, 0.0), thumbs: vec![] };
        for w in item.windows.iter().take(8) {
            let Ok(t) = (unsafe { DwmRegisterThumbnail(h, hwnd(*w)) }) else { continue };
            p.thumbs.push(t);
            p.shots.push(panels::Shot { hwnd: *w, title: shell::title_of(hwnd(*w)), shape: shell::window_shape(hwnd(*w)) });
        }
        if p.shots.is_empty() {
            return;
        }
        let (full, ..) = primary();
        (p.size, p.cells) = panels::preview_plan(&p.shots, full.w / scale - 24.0);
        let (pw, ph) = ((p.size.0 * scale).round(), (p.size.1 * scale).round());
        let left = (pos.0 as f32 + x * scale - pw / 2.0).min(full.x + full.w - pw - 8.0 * scale).max(full.x + 8.0 * scale);
        self.wins[i].scale = scale;
        self.place(i, left as i32, (pos.1 as f32 - ph - 8.0 * scale) as i32, pw as i32, ph as i32);
        for (t, (_, b)) in p.thumbs.iter().zip(&p.cells) {
            let (l, top) = ((b.x * scale).round() as i32, (b.y * scale).round() as i32);
            let to = RECT { left: l, top, right: l + (b.w * scale).round() as i32, bottom: top + (b.h * scale).round() as i32 };
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: to,
                fVisible: true.into(),
                opacity: 255,
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(*t, &props);
            }
        }
        self.peek = Some(p);
        self.paint(i);
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    /// Follows windows opening and closing while their previews are on screen.
    fn refresh_peek(&mut self) {
        let Some((key, x, old)) = self.peek.as_ref().map(|p| (p.key.clone(), p.x, p.shots.iter().map(|s| s.hwnd).collect::<Vec<_>>())) else { return };
        match self.data.dock.iter().position(|d| d.key == key && !d.windows.is_empty()) {
            Some(n) if self.data.dock[n].windows.iter().take(8).ne(old.iter()) => self.open_peek(n, x),
            Some(_) => {}
            None => self.close_peek(),
        }
    }
    fn show_tip(&mut self, t: Option<(String, f32)>) {
        if t == self.tip {
            return;
        }
        self.tip = t;
        let Some((text, x)) = self.tip.clone() else {
            if let Some(i) = self.find(Role::Tip) {
                unsafe {
                    let _ = ShowWindow(self.wins[i].hwnd, SW_HIDE);
                }
            }
            return;
        };
        let Some(d) = self.find(Role::Dock) else { return };
        let Ok(i) = self.find(Role::Tip).map(Ok).unwrap_or_else(|| self.create(Role::Tip)) else { return };
        let (scale, pos) = (self.wins[d].scale, self.wins[d].pos);
        let (lw, lh) = panels::tip_size(self.g.text_width(&self.cfg.theme.font, &text, 12.0, gfx::REG));
        self.wins[i].scale = scale;
        let (pw, ph) = ((lw * scale).round(), (lh * scale).round());
        let (full, ..) = primary();
        let left = (pos.0 as f32 + x * scale - pw / 2.0).min(full.x + full.w - pw - 8.0 * scale).max(full.x + 8.0 * scale);
        self.place(i, left as i32, (pos.1 as f32 - ph - 8.0 * scale) as i32, pw as i32, ph as i32);
        self.paint(i);
        unsafe {
            let _ = SetWindowPos(self.wins[i].hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    fn menu(&self, items: &[(usize, &str, bool)]) -> usize {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return 0 };
            for (id, name, checked) in items {
                if name.is_empty() {
                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
                } else {
                    let s = shell::wide(name);
                    let _ = AppendMenuW(m, if *checked { MF_CHECKED } else { MF_STRING }, *id, PCWSTR(s.as_ptr()));
                }
            }
            let c = cursor();
            let host = hwnd(HOST.load(Ordering::Relaxed));
            // Without this the menu would not close when clicking elsewhere.
            let _ = SetForegroundWindow(host);
            let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, c.0, c.1, None, host, None);
            let _ = DestroyMenu(m);
            r.0 as usize
        }
    }

    fn dock_menu(&mut self, n: usize) {
        self.end_hover();
        let Some(item) = self.data.dock.get(n).cloned() else { return };
        let mut items = vec![(1, "Open New Window", false), (2, if item.pinned { "Unpin From Taskbar" } else { "Pin To Taskbar" }, false)];
        if !item.windows.is_empty() {
            items.push((0, "", false));
            items.push((3, if item.windows.len() > 1 { "Close All Windows" } else { "Close Window" }, false));
        }
        match self.menu(&items) {
            1 => shell::open(&item.key),
            2 => {
                if item.pinned {
                    self.cfg.dock.pins.retain(|p| *p != item.key);
                } else {
                    self.cfg.dock.pins.push(item.key);
                }
                self.changed();
            }
            3 => item.windows.iter().for_each(|h| shell::close_window(*h)),
            _ => {}
        }
    }

    /// Right-click on an empty part of the taskbar.
    fn bar_menu(&mut self) {
        self.end_hover();
        let mut items = vec![(1, "Task Manager", false), (2, "Notifications", false), (3, "Show Desktop", false), (7, "Show Or Hide Desktop Icons", false), (0, "", false)];
        if self.cfg.tweaks.hide_taskbar {
            items.push((4, "Show Tray Icons", false));
        }
        items.extend([(5, "Window Previews", self.cfg.dock.previews), (6, "Taskbar Settings", false)]);
        match self.menu(&items) {
            1 => shell::open("taskmgr.exe"),
            2 => shell::notifications(),
            3 => shell::show_desktop(),
            4 => self.act(Act::PeekTaskbar, Role::Dock),
            5 => {
                self.cfg.dock.previews ^= true;
                self.changed();
            }
            7 => self.act(Act::DesktopIcons, Role::Dock),
            6 => {
                self.settings.page = settings::TASKBAR;
                self.open_panel(Role::Settings);
                self.dirty(|r| r == Role::Settings);
            }
            _ => {}
        }
    }

    /// Right-click on an app in the Start menu.
    fn app_menu(&mut self, key: String, name: String) {
        let on_bar = self.data.dock.iter().find(|d| d.pinned && (d.key == key || d.name == name)).map(|d| d.key.clone());
        let on_start = self.cfg.dock.start_pins.contains(&key);
        let mut items = vec![(1, "Open", false), (2, "Run As Administrator", false), (0, "", false)];
        items.push((3, if on_bar.is_some() { "Unpin From Taskbar" } else { "Pin To Taskbar" }, false));
        if on_bar.is_none() {
            items.push((4, if on_start { "Unpin From Start" } else { "Pin To Start" }, false));
        }
        let pick = self.menu(&items);
        // The popup took the focus; that alone shouldn't close Start.
        QUEUE.with(|q| q.borrow_mut().retain(|m| m.1 != WM_ACTIVATE));
        if let Some(i) = self.find(Role::Start) {
            unsafe {
                let _ = SetForegroundWindow(self.wins[i].hwnd);
            }
        }
        match pick {
            1 => shell::open(&key),
            2 => shell::open_as_admin(&key),
            3 => {
                match on_bar {
                    Some(k) => self.cfg.dock.pins.retain(|p| *p != k),
                    None => self.cfg.dock.pins.push(key),
                }
                return self.changed();
            }
            4 => {
                if on_start {
                    self.cfg.dock.start_pins.retain(|p| *p != key);
                } else {
                    self.cfg.dock.start_pins.push(key);
                }
                return self.changed();
            }
            _ => return,
        }
        self.close(Role::Start);
    }

    fn power_menu(&mut self) {
        use ui::Power::*;
        match self.menu(&[(1, "Lock", false), (2, "Sleep", false), (3, "Restart", false), (4, "Shut Down", false)]) {
            1 => shell::power(Lock),
            2 => shell::power(Sleep),
            3 => shell::power(Restart),
            4 => shell::power(Off),
            _ => {}
        }
    }

    fn widget_menu(&mut self, id: u32) {
        let Some(w) = self.cfg.widgets.iter().find(|w| w.id == id).cloned() else { return };
        let items = [
            (1, "Customize", false),
            (0, "", false),
            (6, "Centre Across", false),
            (7, "Centre Up And Down", false),
            (2, "Lock Position", w.locked),
            (3, "Keep Above Other Windows", w.on_top),
            (0, "", false),
            (4, "Hide Widget", false),
            (5, "Nihonium Settings", false),
        ];
        let pick = self.menu(&items);
        if let (6 | 7, Some(i)) = (pick, self.find(Role::Widget(id))) {
            let (_, work, ..) = scr(self.wins[i].hwnd);
            let px = self.wins[i].px;
            self.settle(id);
            self.cfg.free();
            let w = self.cfg.widgets.iter_mut().find(|w| w.id == id).unwrap();
            if pick == 6 {
                w.x = (work.x + (work.w - px.0 as f32) / 2.0) as i32;
            } else {
                w.y = (work.y + (work.h - px.1 as f32) / 2.0) as i32;
            }
            return self.changed();
        }
        if pick == 4 {
            return self.act(Act::Enable(id, false), Role::Widget(id));
        }
        let w = self.cfg.widgets.iter_mut().find(|w| w.id == id).unwrap();
        match pick {
            1 => return self.act(Act::Edit(id), Role::Widget(id)),
            2 => w.locked = !w.locked,
            3 => w.on_top = !w.on_top,
            5 => return self.open_panel(Role::Settings),
            _ => return,
        }
        self.changed();
    }

    fn tray_menu(&mut self) {
        let g = &self.cfg.general;
        let items = [(1, "Settings", false), (2, "Start Menu", false), (3, "Controls", false), (0, "", false), (4, "Lock All Widgets", g.lock_layout), (0, "", false), (5, "Quit Nihonium", false)];
        match self.menu(&items) {
            1 => self.open_panel(Role::Settings),
            2 => self.open_panel(Role::Start),
            3 => self.open_panel(Role::Controls),
            4 => {
                self.cfg.general.lock_layout ^= true;
                self.changed();
            }
            5 => self.quit = true,
            _ => {}
        }
    }

    // ------------------------------------------------------------ input

    fn message(&mut self, (h, m, wp, lp): Msg) {
        if h == HOST.load(Ordering::Relaxed) {
            return self.host_message(m, wp, lp);
        }
        let Some(i) = self.wins.iter().position(|w| w.hwnd.0 as isize == h) else { return };
        let role = self.wins[i].role;
        let at = |w: &Win| ((lp & 0xFFFF) as i16 as f32 / w.scale, (lp >> 16 & 0xFFFF) as i16 as f32 / w.scale);
        let ui = &mut self.wins[i].ui;
        match m {
            WM_MOUSEMOVE => {
                if self.drag.as_ref().is_some_and(|d| d.hwnd == h) {
                    return self.dragging();
                }
                if !ui.inside {
                    ui.inside = true;
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd(h), dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                }
                let p = at(&self.wins[i]);
                let w = &mut self.wins[i];
                w.ui.mouse = p;
                w.dirty = true;
            }
            WM_MOUSELEAVE => {
                ui.inside = false;
                self.wins[i].dirty = true;
            }
            WM_LBUTTONDOWN => {
                let p = at(&self.wins[i]);
                let w = &mut self.wins[i];
                w.ui.mouse = p;
                w.ui.inside = true;
                w.ui.down = true;
                w.ui.pressed = true;
                let on_control = w.ui.zones.iter().any(|z| z.has(p));
                unsafe {
                    SetCapture(hwnd(h));
                }
                let free = match role {
                    Role::Widget(id) => !self.cfg.general.lock_layout && !self.cfg.widgets.iter().any(|w| w.id == id && w.locked),
                    Role::Settings => p.1 < 60.0,
                    _ => false,
                };
                if free && !on_control {
                    let c = cursor();
                    self.drag = Some(Drag { hwnd: h, grab: (c.0 - self.wins[i].pos.0, c.1 - self.wins[i].pos.1), moved: false });
                }
                self.paint(i);
            }
            WM_LBUTTONUP => {
                let p = at(&self.wins[i]);
                let w = &mut self.wins[i];
                w.ui.mouse = p;
                w.ui.down = false;
                w.ui.released = true;
                unsafe {
                    let _ = ReleaseCapture();
                }
                self.end_drag();
                self.paint(i);
            }
            WM_CAPTURECHANGED => {
                if ui.down {
                    ui.down = false;
                    ui.active = 0;
                    self.wins[i].dirty = true;
                }
                self.end_drag();
            }
            WM_RBUTTONUP => {
                if let Role::Widget(id) = role {
                    return self.widget_menu(id);
                }
                ui.right = true;
                self.paint(i);
            }
            WM_MBUTTONUP => {
                ui.middle = true;
                self.paint(i);
            }
            // Ctrl and the wheel resize a widget where it stands.
            WM_MOUSEWHEEL if wp & 8 != 0 && matches!(role, Role::Widget(_)) => {
                let Role::Widget(id) = role else { return };
                let c = &mut self.cfg;
                if c.general.lock_layout || c.widgets.iter().any(|w| w.id == id && w.locked) {
                    return;
                }
                let k = 1.0 + 0.05 * ((wp >> 16) as u16 as i16).signum() as f32;
                if c.layout.is_empty() {
                    self.settle(id);
                }
                let c = &mut self.cfg;
                if c.styled() {
                    c.style.size *= k;
                } else if let Some(w) = c.widgets.iter_mut().find(|w| w.id == id) {
                    let (old, px) = (w.scale, self.wins[i].px);
                    w.scale = (w.scale * k).clamp(0.4, 3.0);
                    let grown = w.scale / old - 1.0;
                    w.x -= (px.0 as f32 * grown / 2.0) as i32;
                    w.y -= (px.1 as f32 * grown / 2.0) as i32;
                }
                self.changed();
            }
            WM_MOUSEWHEEL => {
                // Right after a window opens, the wheel can turn before the pointer moves.
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
                let w = &mut self.wins[i];
                w.ui.mouse = ((x - w.pos.0) as f32 / w.scale, (y - w.pos.1) as f32 / w.scale);
                w.ui.inside = true;
                w.ui.wheel += (wp >> 16) as u16 as i16 as f32 / 120.0;
                self.paint(i);
            }
            WM_CHAR => {
                if wp == 22 {
                    ui.chars += &clipboard_text();
                } else {
                    ui.push_utf16(wp as u16);
                }
                self.paint(i);
            }
            WM_KEYDOWN => {
                ui.keys.push(wp as u16);
                self.paint(i);
            }
            WM_ACTIVATE if wp & 0xFFFF == 0 => {
                if role.is_menu() && self.cfg.dock.close_outside {
                    self.close(role);
                }
            }
            WM_CLOSE => {
                self.close(role);
                self.end_sample(role);
            }
            WM_DPICHANGED | WM_PAINT => match role {
                Role::Widget(id) if m == WM_DPICHANGED && self.drag.is_none() => self.fit_widget(i, id),
                _ => self.wins[i].dirty = true,
            },
            WM_APPBAR if wp as u32 == ABN_POSCHANGED => {
                // Another bar moved. Ours is anchored to the monitor edge, so nothing to do.
            }
            WM_DESTROY => {
                // Explorer took its desktop window down and our owned widgets with it.
                self.wins.remove(i);
                self.slow_at = Instant::now();
            }
            // Drag: 2 presses at a point in the window, 3 moves to a screen point and lets go.
            #[cfg(feature = "demo")]
            WM_FAKE if wp > 1 => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
                let pos = self.wins[i].pos;
                *FAKE_CURSOR.lock().unwrap() = Some(if wp == 2 { (pos.0 + x, pos.1 + y) } else { (x, y) });
                if wp == 2 {
                    self.message((h, WM_LBUTTONDOWN, 0, lp));
                } else {
                    self.message((h, WM_MOUSEMOVE, 0, 0));
                    self.message((h, WM_LBUTTONUP, 0, 0));
                    *FAKE_CURSOR.lock().unwrap() = None;
                }
            }
            WM_FAKE => {
                let p = at(&self.wins[i]);
                self.wins[i].ui.mouse = p;
                self.wins[i].ui.inside = true;
                for step in 0..3 {
                    let Some(i) = self.wins.iter().position(|w| w.hwnd.0 as isize == h) else { return };
                    let ui = &mut self.wins[i].ui;
                    (ui.pressed, ui.down, ui.released) = (step == 1 && wp == 1, step == 1 && wp == 1, step == 2 && wp == 1);
                    self.paint(i);
                }
            }
            _ => {}
        }
    }

    fn host_message(&mut self, m: u32, wp: usize, lp: isize) {
        match m {
            WM_WAKE => {
                self.collect();
                self.sync_tray();
            }
            WM_SPECTRUM => {
                self.data.bands = *self.spectrum.bands.lock().unwrap();
                let ids: Vec<u32> = self.cfg.widgets.iter().filter(|w| widgets::uses_spectrum(w)).map(|w| w.id).collect();
                self.dirty(|r| matches!(r, Role::Widget(i) if ids.contains(&i)));
            }
            WM_TRAY => match lp as u32 & 0xFFFF {
                WM_LBUTTONUP => self.open_panel(Role::Settings),
                WM_RBUTTONUP => self.tray_menu(),
                _ => {}
            },
            WM_FOREGROUND => {
                self.slow_at = Instant::now();
                if self.cfg.dock.enabled && self.cfg.dock.own_start && self.cfg.tweaks.hide_taskbar && shell::is_start(unsafe { GetForegroundWindow() }) {
                    self.windows_key();
                }
            }
            WM_SHOW => match wp {
                1 => self.toggle_panel(Role::Start),
                2 => self.toggle_panel(Role::Controls),
                3 => self.toggle_panel(Role::Clock),
                4 => self.quit = true,
                5 => self.act(Act::PeekTaskbar, Role::Dock),
                n if n >= 10 && n - 10 < layouts::LAYOUTS.len() => {
                    self.act(Act::Layout(layouts::LAYOUTS[n - 10].0.into()), Role::Settings);
                }
                _ => self.open_panel(Role::Settings),
            },
            WM_HOTKEY => match wp as i32 {
                HK_LAUNCHER => self.toggle_panel(Role::Start),
                HK_CONTROLS => self.toggle_panel(Role::Controls),
                _ => {}
            },
            WM_FONTCHANGE => self.reload_fonts(),
            WM_DISPLAYCHANGE => {
                self.note_screen();
                for r in [Role::Bar, Role::Dock] {
                    self.close(r);
                }
                self.apply();
            }
            WM_CLOSE => self.quit = true,
            _ if m == shell_hook() => {
                const FLASH: usize = 0x8006;
                match wp {
                    FLASH if lp != self.front => {
                        self.alerts.insert(lp);
                    }
                    // Closed, or brought to the front (two codes for that).
                    2 | 4 | 0x8004 if self.alerts.remove(&lp) => {}
                    _ => return,
                }
                self.slow_at = Instant::now();
            }
            _ if m == taskbar_created() => {
                add_tray();
                for r in [Role::Bar, Role::Dock] {
                    self.close(r);
                }
                self.apply();
                let ids: Vec<(HWND, bool)> = self
                    .wins
                    .iter()
                    .filter_map(|w| match w.role {
                        Role::Widget(id) => self.cfg.widgets.iter().find(|c| c.id == id).map(|c| (w.hwnd, c.on_top)),
                        _ => None,
                    })
                    .collect();
                ids.into_iter().for_each(|(h, t)| self.stack(h, t));
            }
            _ => {}
        }
    }

    fn dragging(&mut self) {
        let Some(d) = &mut self.drag else { return };
        let c = cursor();
        let (mut x, mut y) = (c.0 - d.grab.0, c.1 - d.grab.1);
        let Some(i) = self.wins.iter().position(|w| w.hwnd.0 as isize == d.hwnd) else { return };
        let (pw, ph) = self.wins[i].px;
        if !d.moved && (x - self.wins[i].pos.0).abs() + (y - self.wins[i].pos.1).abs() < 4 {
            return;
        }
        d.moved = true;
        if self.cfg.general.snap && matches!(self.wins[i].role, Role::Widget(_)) {
            let (_, work, _, dpi) = scr(self.wins[i].hwnd);
            let (near, edge, gap) = ((10.0 * dpi) as i32, (28.0 * dpi) as i32, (14.0 * dpi) as i32);
            let (l, t, rr, b) = (work.x as i32, work.y as i32, (work.x + work.w) as i32, (work.y + work.h) as i32);
            let mut xs = vec![l + edge, rr - edge - pw, l + (rr - l - pw) / 2];
            let mut ys = vec![t + edge, b - edge - ph, t + (b - t - ph) / 2];
            for (j, o) in self.wins.iter().enumerate() {
                if j != i && matches!(o.role, Role::Widget(_)) {
                    let (ox, oy, ow, oh) = (o.pos.0, o.pos.1, o.px.0, o.px.1);
                    if y < oy + oh + near && oy < y + ph + near {
                        xs.extend([ox + ow + gap, ox - gap - pw]);
                    }
                    if x < ox + ow + near && ox < x + pw + near {
                        ys.extend([oy + oh + gap, oy - gap - ph]);
                    }
                    xs.extend([ox, ox + ow - pw]);
                    ys.extend([oy, oy + oh - ph]);
                }
            }
            let snap = |v: i32, to: &[i32]| to.iter().copied().filter(|t| (t - v).abs() <= near).min_by_key(|t| (t - v).abs()).unwrap_or(v);
            x = snap(x, &xs);
            y = snap(y, &ys);
        }
        self.place(i, x, y, pw, ph);
    }

    fn end_drag(&mut self) {
        let Some(d) = self.drag.take() else { return };
        if !d.moved {
            return;
        }
        let Some(i) = self.wins.iter().position(|w| w.hwnd.0 as isize == d.hwnd) else { return };
        if let Role::Widget(id) = self.wins[i].role {
            self.settle(id);
            self.cfg.free(); // placed by hand from here on
            self.fit_widget(i, id); // the new monitor may use another scale
            self.save_at = Some(Instant::now() + Duration::from_millis(300));
        }
    }

    // ------------------------------------------------------------ periodic work

    /// Takes in whatever the background threads finished.
    fn collect(&mut self) {
        let s = self.sensors.latest.lock().unwrap().clone();
        let fresh = !Arc::ptr_eq(&s, &self.data.s);
        let disks = s.disks.len() != self.data.s.disks.len();
        self.data.s = s;
        self.data.media = self.media.lock().unwrap().clone();
        let net = self.net.lock().unwrap().clone();
        let news = net != self.data.net;
        self.data.net = net;
        let update = self.update.lock().unwrap().clone();
        if update != self.data.update {
            self.data.update = update;
            self.dirty(|r| r == Role::Settings);
        }
        #[cfg(feature = "demo")]
        {
            if posing() {
                self.data.net = demo_net();
            }
            self.data.media = demo_track();
        }
        if self.data.media.art_key != self.art_key {
            self.art_key = self.data.media.art_key;
            let art = self.data.media.art.as_ref().and_then(|b| self.g.decode(b).ok());
            self.data.art_color = art.as_ref().and_then(|a| a.1);
            self.data.art = art.map(|a| a.0);
        }
        let had = self.data.weather.is_some();
        {
            let w = self.weather.lock().unwrap();
            self.data.weather = w.data.clone();
            self.data.weather_error = w.error.clone();
        }
        self.want_spectrum();
        self.data.apps = self.apps.lock().unwrap().clone();
        #[cfg(feature = "demo")]
        if posing() {
            self.data.apps = std::sync::Arc::new(self.data.apps.iter().filter(|a| a.is_setting() || STOCK.contains(&a.name.as_str())).cloned().collect());
        }
        let icons = self.data.icons.collect(&self.g);
        if disks || had != self.data.weather.is_some() {
            self.realign();
            for i in 0..self.wins.len() {
                if let Role::Widget(id) = self.wins[i].role {
                    self.fit_widget(i, id);
                }
            }
        }
        // Static widgets need no repaint for a sensor sample.
        let still: Vec<u32> = self.cfg.widgets.iter().filter(|w| matches!(w.kind.as_str(), "clock" | "calendar" | "visualizer" | "links")).map(|w| w.id).collect();
        self.dirty(|r| match r {
            Role::Widget(i) => !still.contains(&i),
            Role::Dock => icons || news,
            Role::Start => icons || !fresh,
            Role::Controls => news,
            Role::Tip | Role::Preview | Role::Clock | Role::Tray => false,
            _ => true,
        });
    }

    fn poll_volume(&mut self) {
        if let Some(v) = services::volume() {
            if v != (self.data.volume, self.data.muted) {
                (self.data.volume, self.data.muted) = v;
                self.dirty(|r| matches!(r, Role::Bar | Role::Dock | Role::Controls));
            }
        }
    }

    /// Runs about twice a second and on every foreground change.
    fn slow(&mut self) {
        let me = unsafe { GetCurrentProcessId() };
        let fg = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        if pid != me {
            self.front = fg.0 as isize;
            let class = shell::class_of(fg);
            let t = if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") { "Desktop".into() } else { shell::title_of(fg) };
            if t != self.data.title {
                self.data.title = t;
                self.dirty(|r| r == Role::Bar);
            }
            self.dirty(|r| r == Role::Dock);
        }

        let accent = shell::accent();
        if accent != self.data.win_accent {
            self.data.win_accent = accent;
            self.dirty(|r| !matches!(r, Role::Widget(_)));
        }
        let fonts = fonts_mtime();
        if fonts != self.fonts_time {
            // Give the files a moment to finish copying.
            self.fonts_time = fonts;
            self.fonts_at = Some(Instant::now() + Duration::from_millis(1500));
        } else if self.fonts_at.is_some_and(|t| t < Instant::now()) {
            self.reload_fonts();
        }

        let full = shell::fullscreen_monitor();
        if full != self.fullscreen {
            self.fullscreen = full;
            self.end_hover();
            // Never cover a game or a full-screen video.
            let on_main = full == Some(primary().2);
            for w in self.wins.iter().filter(|w| matches!(w.role, Role::Bar | Role::Dock)) {
                unsafe {
                    let _ = ShowWindow(w.hwnd, if on_main { SW_HIDE } else { SW_SHOWNOACTIVATE });
                }
            }
            self.want_spectrum();
            self.dirty(|_| true);
        }

        if self.cfg.dock.enabled || !self.frames_idle() {
            let dock = self.dock_items();
            let same = dock.len() == self.data.dock.len()
                && dock.iter().zip(&self.data.dock).all(|(a, b)| a.key == b.key && a.windows == b.windows && a.pinned == b.pinned && a.calling == b.calling);
            if !same {
                self.data.dock = dock;
                if self.cfg.dock.enabled {
                    self.sync_edge(Role::Dock);
                }
                self.refresh_peek();
                self.dirty(|r| r == Role::Dock);
            }
            self.frames.apply(&self.cfg.tweaks, &self.dock_model.windows);
        }
        if self.cfg.tweaks.hide_taskbar {
            if self.peek_until.is_some() && tray::is_open() {
                self.peek_until = Some(Instant::now() + Duration::from_millis(700));
            }
            if self.peek_until.is_some_and(|t| t < Instant::now()) {
                self.peek_until = None;
                self.show_dock(true);
            }
            if self.peek_until.is_none() {
                // Explorer shows it again on some events, so this repeats.
                shell::hide_taskbar(0, self.borrows());
                self.keep_space();
            }
        }
        if self.cfg.bar.enabled || self.cfg.dock.enabled || self.find(Role::Controls).is_some() {
            self.poll_volume();
        }
        // Recreate widgets Explorer destroyed.
        if self.cfg.widgets.iter().any(|w| w.enabled && self.find(Role::Widget(w.id)).is_none()) {
            self.apply();
        }
        if !self.cfg.layout.is_empty() && self.work != self.widget_screen().1 {
            self.realign();
            self.apply();
        }
        if self.save_at.is_none() {
            let t = self.config_mtime();
            if t.is_some() && t != self.file_time {
                self.file_time = t;
                let (c, e) = Config::load();
                self.config_error = e;
                if self.config_error.is_none() {
                    self.cfg = c;
                    self.data.links = self.cfg.links.len();
                    self.data.dock = self.dock_items();
                    self.realign();
                    self.apply();
                }
                self.notices();
            }
        }
    }

    fn reload_fonts(&mut self) {
        self.fonts_at = None;
        self.g.reload_fonts();
        if self.cfg.dock.enabled {
            self.sync_edge(Role::Dock);
        }
        self.dirty(|_| true);
    }

    /// Audio is only captured while a visualizer can actually be seen.
    fn want_spectrum(&self) {
        let on = self.wins.iter().any(|w| match w.role {
            Role::Widget(id) => {
                self.cfg.widgets.iter().any(|c| c.id == id && widgets::uses_spectrum(c) && (c.kind == "visualizer" || self.data.media.playing))
                    && !(self.cfg.general.pause_in_games && self.fullscreen == Some(scr(w.hwnd).2))
            }
            _ => false,
        });
        self.spectrum.wanted.store(on, Ordering::Relaxed);
    }

    fn frames_idle(&self) -> bool {
        let t = &self.cfg.tweaks;
        !t.color_borders && !t.color_titlebars && t.corners == "default"
    }

    /// Windows forgets the reserved strip when its own taskbar changes state. Asks again.
    fn keep_space(&mut self) {
        let Some(i) = self.find(Role::Dock) else { return };
        let (reserved, tries) = (ui::id("reserved", 0), ui::id("reserved", 1));
        let v = &mut self.wins[i].ui.values;
        let want = v.get(&reserved).copied().unwrap_or(0.0);
        let (full, work, ..) = primary();
        if full.y + full.h - (work.y + work.h) >= want - 1.0 {
            v.remove(&tries);
            return;
        }
        let n = v.get(&tries).copied().unwrap_or(0.0);
        if n < 10.0 {
            v.insert(tries, n + 1.0);
            v.remove(&reserved);
            self.sync_edge(Role::Dock);
        }
    }

    fn show_dock(&self, on: bool) {
        if let Some(i) = self.find(Role::Dock) {
            unsafe {
                let _ = ShowWindow(self.wins[i].hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    fn autohide(&mut self) {
        let Some(i) = self.find(Role::Dock) else { return };
        let want = if !self.cfg.dock.auto_hide {
            false
        } else {
            let c = cursor();
            let w = &self.wins[i];
            let (full, _, _, _) = primary();
            let bottom = (full.y + full.h) as i32;
            let inside = c.0 >= w.pos.0 && c.0 < w.pos.0 + w.px.0 && c.1 < bottom;
            let near = inside && c.1 >= if self.dock_hidden { bottom - 3 } else { bottom - w.px.1 - 30 };
            if near || self.data.dock.iter().any(|d| d.calling) || self.peek.is_some() || self.wins.iter().any(|w| w.role.is_menu()) {
                self.dock_away = None;
                false
            } else {
                self.dock_away.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(500)
            }
        };
        if want != self.dock_hidden {
            self.dock_hidden = want;
            self.end_hover();
            self.sync_edge(Role::Dock);
        }
    }

    /// One pass of the main loop. Returns how long it may sleep.
    fn tick(&mut self) -> u32 {
        let now = Instant::now();
        self.autohide();
        let waiting = self.hover_step();
        if now >= self.slow_at {
            self.slow_at = now + Duration::from_millis(500);
            self.slow();
        }
        if self.save_at.is_some_and(|t| now >= t) {
            self.save_at = None;
            self.cfg.save();
            self.file_time = self.config_mtime();
        }
        let t = unsafe { GetLocalTime() };
        if t.wSecond != self.second {
            self.second = t.wSecond;
            self.data.now = t;
            let ids: Vec<u32> = self
                .cfg
                .widgets
                .iter()
                .filter(|w| matches!(w.kind.as_str(), "clock" | "custom") || (w.kind == "player" && self.data.media.playing) || (w.kind == "calendar" && t.wSecond == 0))
                .map(|w| w.id)
                .collect();
            let minute = t.wMinute != self.minute;
            self.minute = t.wMinute;
            let bar = minute || self.cfg.bar.clock_format.contains('s');
            let dock = minute || self.cfg.dock.clock_top.contains('s') || self.cfg.dock.clock_bottom.contains('s');
            self.dirty(|r| match r {
                Role::Widget(i) => ids.contains(&i),
                Role::Bar => bar,
                Role::Dock => dock,
                Role::Clock => minute,
                _ => false,
            });
        }
        #[cfg(feature = "demo")]
        {
            let s = now.duration_since(*DEMO_START.get_or_init(Instant::now)).as_secs_f32();
            self.data.bands = std::array::from_fn(|i| {
                let x = i as f32;
                let v = 0.5 + 0.28 * (x * 0.55 + s * 5.0).sin() + 0.22 * (x * 1.7 - s * 7.3).sin();
                (v * (1.0 - x / 60.0) * (0.75 + 0.25 * (s * 9.0).sin())).clamp(0.02, 1.0)
            });
            self.dirty(|r| matches!(r, Role::Widget(_)));
        }
        let paused = self.cfg.general.pause_in_games && self.fullscreen.is_some();
        let mut animating = false;
        let mut i = 0;
        while i < self.wins.len() {
            let w = &self.wins[i];
            let frame = w.painted.elapsed() >= Duration::from_millis(if matches!(w.role, Role::Widget(_)) { 15 } else { 6 });
            // Only the screen the game covers; widgets on other screens stay live.
            let hold = paused && matches!(w.role, Role::Widget(_) | Role::Bar | Role::Dock) && Some(scr(w.hwnd).2) == self.fullscreen;
            if (w.dirty || w.ui.animating) && !hold {
                if frame {
                    self.paint(i);
                }
                animating |= !hold;
            }
            i += 1;
        }
        // Painting can close windows, so look again rather than trusting indexes.
        let more = self.wins.iter().any(|w| w.dirty || w.ui.animating);
        let until_second = 1000 - (unsafe { GetLocalTime() }.wMilliseconds as u32).min(999);
        if animating && more {
            7
        } else if waiting {
            40
        } else if self.cfg.dock.enabled && self.cfg.dock.auto_hide {
            60
        } else {
            until_second.clamp(10, 500)
        }
    }

    // ------------------------------------------------------------ hotkeys

    fn register_hotkeys(&mut self) {
        let g = &self.cfg.general;
        let want = [g.launcher_hotkey.clone(), g.controls_hotkey.clone()];
        if want == self.hotkeys {
            return;
        }
        self.hotkeys = want;
        self.notices();
    }

    fn notices(&mut self) {
        self.data.notices.clear();
        if let Some(e) = &self.config_error {
            self.data.notices.push(format!("config.toml was not loaded: {e}"));
        }
        let host = Some(hwnd(HOST.load(Ordering::Relaxed)));
        for (n, s) in self.hotkeys.iter().enumerate() {
            unsafe {
                let _ = UnregisterHotKey(host, n as i32 + 1);
                if s.trim().is_empty() {
                    continue;
                }
                match parse_hotkey(s) {
                    None => self.data.notices.push(format!("\"{s}\" isn't a shortcut Nihonium understands.")),
                    Some((m, k)) => {
                        if RegisterHotKey(host, n as i32 + 1, m | MOD_NOREPEAT, k as u32).is_err() {
                            self.data.notices.push(format!("{s} is already used by another program."));
                        }
                    }
                }
            }
        }
    }

    fn shutdown(&mut self) {
        if self.save_at.is_some() {
            self.cfg.save();
        }
        self.frames.reset();
        shell::restore_taskbar();
        let all: Vec<Role> = self.wins.iter().map(|w| w.role).collect();
        all.into_iter().for_each(|r| self.close(r));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data());
        }
    }
}

/// When the user's fonts folder last changed.
fn fonts_mtime() -> Option<SystemTime> {
    std::fs::metadata(config::dir().join("fonts")).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
fn sample_data(disks: usize) -> Data {
    Data {
        s: Arc::new(sensors::Snapshot { disks: vec![Default::default(); disks], ..Default::default() }),
        media: Default::default(),
        net: Default::default(),
        win_accent: gfx::WHITE,
        saved: vec![],
        bands: [0.0; services::BANDS],
        weather: None,
        weather_error: None,
        now: Default::default(),
        art: None,
        art_color: None,
        icons: shell::Icons::new(|| ()),
        apps: Default::default(),
        dock: vec![],
        title: String::new(),
        volume: 0.0,
        muted: false,
        awake: false,
        notices: vec![],
        screens: 1,
        links: 7,
        screen_w: 1920.0,
        screen: gfx::r(0.0, 0.0, 1920.0, 1080.0),
        dpi: 1.0,
        update: Default::default(),
    }
}

fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u16)> {
    let mut m = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for p in s.split('+').map(|p| p.trim().to_lowercase()) {
        match p.as_str() {
            "ctrl" | "control" => m |= MOD_CONTROL,
            "alt" => m |= MOD_ALT,
            "shift" => m |= MOD_SHIFT,
            "win" | "windows" => m |= MOD_WIN,
            _ if key.is_some() => return None,
            "space" => key = Some(VK_SPACE.0),
            "tab" => key = Some(VK_TAB.0),
            "enter" => key = Some(VK_RETURN.0),
            "`" => key = Some(VK_OEM_3.0),
            _ if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(p.to_uppercase().as_bytes()[0] as u16),
            _ => match p.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                Some(n @ 1..=24) => key = Some(VK_F1.0 + n - 1),
                _ => return None,
            },
        }
    }
    let key = key?;
    // A bare letter would swallow normal typing everywhere.
    (m.0 != 0 || (VK_F1.0..=VK_F24.0).contains(&key)).then_some((m, key))
}

fn clipboard_text() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(h) = GetClipboardData(13 /* CF_UNICODETEXT */) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                out = PCWSTR(p).to_string().unwrap_or_default();
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out.lines().next().unwrap_or("").chars().take(400).collect()
    }
}

fn copy_text(s: &str) {
    let t = shell::wide(s);
    unsafe {
        let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2) else { return };
        let p = GlobalLock(m) as *mut u16;
        if p.is_null() || OpenClipboard(Some(hwnd(HOST.load(Ordering::Relaxed)))).is_err() {
            return;
        }
        std::ptr::copy_nonoverlapping(t.as_ptr(), p, t.len());
        let _ = GlobalUnlock(m);
        let _ = EmptyClipboard();
        let _ = SetClipboardData(13 /* CF_UNICODETEXT */, Some(HANDLE(m.0)));
        let _ = CloseClipboard();
    }
}

#[cfg(feature = "demo")]
static DEMO_START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Screenshots for the public show stand-ins for this PC's apps and networks.
#[cfg(feature = "demo")]
fn posing() -> bool {
    std::env::var_os("NIHONIUM_POSE").is_some()
}

#[cfg(feature = "demo")]
const STOCK: &[&str] = &[
    "File Explorer", "Microsoft Edge", "Notepad", "Photos", "Calculator", "Paint", "Camera", "Clock", "Calendar", "Media Player", "Microsoft Store", "Snipping Tool", "Sound Recorder",
    "Sticky Notes", "Task Manager", "Terminal", "Weather", "Windows Security", "Settings", "Character Map", "Command Prompt", "Control Panel", "Magnifier", "Maps",
];

#[cfg(feature = "demo")]
fn demo_net() -> net::Net {
    let n = |ssid: &str, signal, saved, connected| net::Network { ssid: ssid.into(), signal, secured: true, saved, connected, ..Default::default() };
    let d = |name: &str, connected, class, audio| net::Device { name: name.into(), connected, class, audio };
    net::Net {
        wifi: Some(true),
        bluetooth: Some(true),
        networks: vec![n("Home", 92, true, true), n("Home 5G", 74, true, false), n("Library", 48, false, false), n("Cafe Aurora", 30, false, false)],
        devices: vec![d("Headphones", true, 4, true), d("Keyboard", true, 5, false), d("Speaker", false, 4, true)],
        outputs: vec![net::Output { id: "1".into(), name: "Headphones".into(), current: true }, net::Output { id: "2".into(), name: "Desk Speakers".into(), current: false }],
        online: true,
        ..Default::default()
    }
}

#[cfg(feature = "demo")]
fn demo_track() -> services::Media {
    // A 64 x 64 bitmap: dusk sky with a low sun.
    let mut art = vec![0u8; 54];
    art[..2].copy_from_slice(b"BM");
    for (at, v) in [(2, 54 + 64 * 64 * 4), (10, 54), (14, 40), (18, 64), (22, 64), (26, 1 | 32 << 16)] {
        art[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
    }
    for y in 0..64i32 {
        for x in 0..64i32 {
            let t = y as f32 / 63.0;
            let sun = (((x - 38).pow(2) + (y - 26).pow(2)) as f32).sqrt() < 11.0 && y > 17;
            let ground = y < 18 + (x % 13) / 4;
            let c = if sun { [150.0, 205.0, 255.0] } else if ground { [38.0, 14.0, 24.0] } else { [150.0 - 60.0 * t, 90.0 - 65.0 * t, 235.0 - 170.0 * t] };
            art.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
    services::Media {
        active: true,
        title: "Slow Neon".into(),
        artist: "Harbour Lights".into(),
        app: "Spotify".into(),
        playing: true,
        art: Some(Arc::new(art)),
        art_key: 1,
        pos: 83.0,
        dur: 214.0,
        at: Some(*DEMO_START.get_or_init(Instant::now)),
    }
}

fn tray_data() -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd(HOST.load(Ordering::Relaxed)), uID: 1, ..Default::default() };
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    for (a, b) in d.szTip.iter_mut().zip("Nihonium".encode_utf16()) {
        *a = b;
    }
    unsafe {
        if let Ok(m) = GetModuleHandleW(None) {
            d.hIcon = LoadIconW(Some(m.into()), PCWSTR(1 as _)).unwrap_or_default();
        }
    }
    d
}

fn add_tray() {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &tray_data());
    }
}

/// Lets popup menus follow the dark theme. Undocumented but stable since Windows 10 1903.
unsafe fn dark_menus() {
    if let Ok(l) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(f) = GetProcAddress(l, windows::core::PCSTR(135 as _)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(2);
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pid = |i: usize| args.get(i).and_then(|s| s.parse::<u32>().ok());
    match args.first().map(|s| s.as_str()) {
        Some("--guard") => {
            if let Some(p) = pid(1) {
                shell::guard(p);
            }
            return Ok(());
        }
        Some("--restore") => {
            shell::restore_taskbar();
            return Ok(());
        }
        Some("--after") => {
            if let Some(p) = pid(1) {
                unsafe {
                    if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, p) {
                        WaitForSingleObject(h, 10_000);
                    }
                }
            }
        }
        _ => {}
    }
    unsafe {
        let _mutex = CreateMutexW(None, false, MUTEX)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Hand the request to the running copy.
            if let Ok(h) = FindWindowW(HOST_CLASS, None) {
                let what = match args.first().map(|s| s.as_str()) {
                    Some("--start" | "--launcher") => 1,
                    Some("--controls") => 2,
                    Some("--clock") => 3,
                    Some("--quit") => 4,
                    Some("--tray") => 5,
                    Some("--layout") => {
                        let want = args.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
                        layouts::LAYOUTS.iter().position(|l| l.0.to_lowercase() == want).map_or(0, |n| n + 10)
                    }
                    _ => 0,
                };
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), WM_SHOW, WPARAM(what), LPARAM(0));
            }
            return Ok(());
        }
        if args.first().is_some_and(|a| a == "--quit") {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })?;
        dark_menus();

        let inst = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        for name in [w!("NihoniumWindow"), HOST_CLASS] {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: inst.into(),
                hIcon: icon,
                lpszClassName: name,
                ..Default::default()
            });
        }
        // A real (hidden) top-level window: message-only windows miss TaskbarCreated.
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, HOST_CLASS, w!("Nihonium Host"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)?;
        HOST.store(host.0 as isize, Ordering::Relaxed);
        let _ = RegisterShellHookWindow(host);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), 0, 0, WINEVENT_OUTOFCONTEXT);
        add_tray();

        let mut app = App::new()?;
        app.collect();
        let mut msg = MSG::default();
        while !app.quit {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    app.quit = true;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                while let Some(m) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
                    app.message(m);
                }
                if app.quit {
                    break;
                }
            }
            while let Some(m) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
                app.message(m);
            }
            let wait = app.tick();
            if !app.quit && QUEUE.with(|q| q.borrow().is_empty()) {
                MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        app.shutdown();
    }
    Ok(())
}

fn main() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        // Never leave the user without a taskbar.
        shell::restore_taskbar();
        let _ = std::fs::write(config::dir().join("crash.log"), format!("{i}\n"));
        default(i);
    }));
    if let Err(e) = run() {
        let _ = std::fs::create_dir_all(config::dir());
        let _ = std::fs::write(config::dir().join("crash.log"), format!("{e:?}\n"));
        std::process::exit(1);
    }
    // Worker threads block on COM and sockets; there is nothing left to save.
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Alt+Space"), Some((MOD_ALT, VK_SPACE.0)));
        assert_eq!(parse_hotkey("ctrl + shift + k"), Some((MOD_CONTROL | MOD_SHIFT, b'K' as u16)));
        assert_eq!(parse_hotkey("F9"), Some((HOT_KEY_MODIFIERS(0), VK_F9.0)));
        assert_eq!(parse_hotkey("k"), None);
        assert_eq!(parse_hotkey("Alt+"), None);
        assert_eq!(parse_hotkey("Ctrl+a+b"), None);
    }
}

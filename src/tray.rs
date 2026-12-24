//! The tray icons on Nihonium's own glass. Windows' pop-up stays on top of it, too faint to see,
//! so every click, menu and tip still comes from there. This only copies what it shows.

use crate::shell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq)]
pub struct Icon {
    /// On the screen, in pixels.
    pub at: RECT,
    /// Premultiplied BGRA.
    pub px: Vec<u8>,
}

#[derive(Clone, PartialEq, Default)]
pub struct Shown {
    pub icons: Vec<Icon>,
    /// The icon under the pointer.
    pub hot: Option<usize>,
}

static SHOWN: Mutex<Option<Arc<Shown>>> = Mutex::new(None);
static CLOSED: Mutex<Option<Instant>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

/// The icons to draw, while the tray is open.
pub fn shown() -> Option<Arc<Shown>> {
    SHOWN.lock().unwrap().clone()
}

fn popup() -> Option<HWND> {
    unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok() }
}

pub fn is_open() -> bool {
    popup().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Makes Windows' pop-up invisible while it still takes clicks, or visible again.
pub fn veil(on: bool) {
    let Some(h) = popup() else { return };
    unsafe {
        let (ex, bit) = (GetWindowLongPtrW(h, GWL_EXSTYLE), WS_EX_LAYERED.0 as isize);
        if on {
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | bit);
            // Fully transparent windows let clicks through; one step above that doesn't.
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
        } else if ex & bit != 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !bit);
        }
    }
}

/// Puts Windows' pop-up above the glass drawn for it.
pub fn raise() {
    if let Some(h) = popup() {
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Opens the tray with its bottom edge at `bottom`, centred on `x`, by pressing the arrow on the
/// hidden Windows taskbar. Closes it when it is open. `changed` runs whenever `shown` differs.
pub fn toggle(x: i32, bottom: i32, changed: fn()) {
    // The click that got here has already closed an open tray.
    let just_closed = CLOSED.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(350));
    let was_open = is_open();
    if !was_open && (just_closed || BUSY.swap(true, Ordering::SeqCst)) {
        return;
    }
    // The arrow only exists while the taskbar shows, in its normal place: so it does, see-through.
    veil(true);
    shell::cloak(true);
    shell::peek_taskbar(0);
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let ui = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_ALL) };
        let Ok(ui) = ui else { return BUSY.store(false, Ordering::SeqCst) };
        let pressed = press(&ui).is_ok();
        if was_open {
            return;
        }
        if pressed {
            follow(&ui, x, bottom, changed);
        }
        *SHOWN.lock().unwrap() = None;
        *CLOSED.lock().unwrap() = Some(Instant::now());
        BUSY.store(false, Ordering::SeqCst);
        changed();
    });
}

fn press(ui: &IUIAutomation) -> Result<()> {
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let mut pid = 0;
        GetWindowThreadProcessId(bar, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        // The arrow comes first among the tray's plain buttons; its name depends on the language.
        let arrow = ui.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("SystemTray.NormalButton"))?;
        let root = ui.ElementFromHandle(bar)?;
        let mut found = root.FindFirst(TreeScope_Descendants, &arrow);
        for _ in 0..40 {
            if found.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            found = root.FindFirst(TreeScope_Descendants, &arrow);
        }
        found?.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()
    }
}

/// Keeps `SHOWN` up to date until the pop-up closes.
fn follow(ui: &IUIAutomation, x: i32, bottom: i32, changed: fn()) {
    let pause = || std::thread::sleep(Duration::from_millis(25));
    let Some(h) = (0..40).find_map(|_| {
        pause();
        popup().filter(|h| unsafe { IsWindowVisible(*h).as_bool() })
    }) else {
        return;
    };
    veil(true); // it may be new
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut rc);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), x - (rc.right - rc.left) / 2, bottom - (rc.bottom - rc.top), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
    let mut icons = vec![];
    for turn in 0u32.. {
        if !is_open() {
            return;
        }
        // Icons can change while it is open; the first ones may take a moment to appear.
        if turn % 16 == 0 || icons.is_empty() {
            if let Ok(v) = read(ui, h) {
                icons = v;
            }
        }
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        let hot = icons.iter().position(|i: &Icon| {
            let (dx, dy) = (i.at.right - i.at.left, i.at.bottom - i.at.top);
            let near = |v: i32, a: i32, b: i32, d: i32| v >= a - d * 3 / 4 && v < b + d * 3 / 4;
            near(p.x, i.at.left, i.at.right, dx) && near(p.y, i.at.top, i.at.bottom, dy)
        });
        let new = Shown { icons: icons.clone(), hot };
        let mut now = SHOWN.lock().unwrap();
        if !new.icons.is_empty() && now.as_deref() != Some(&new) {
            *now = Some(Arc::new(new));
            drop(now);
            changed();
        } else {
            drop(now);
        }
        pause();
    }
}

fn read(ui: &IUIAutomation, h: HWND) -> Result<Vec<Icon>> {
    let mut out = vec![];
    unsafe {
        let image = ui.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("Image"))?;
        let all = ui.ElementFromHandle(h)?.FindAll(TreeScope_Descendants, &image)?;
        let mut rc = RECT::default();
        GetWindowRect(h, &mut rc)?;
        let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
        let px = print(h, w, ht)?;
        for n in 0..all.Length()? {
            let at = all.GetElement(n)?.CurrentBoundingRectangle()?;
            let inside = at.left - rc.left >= 6 && at.top >= rc.top && at.right <= rc.right && at.bottom <= rc.bottom && at.right > at.left && at.bottom > at.top;
            if inside {
                out.push(Icon { at, px: cut(&px, w as usize, RECT { left: at.left - rc.left, top: at.top - rc.top, right: at.right - rc.left, bottom: at.bottom - rc.top }) });
            }
        }
    }
    Ok(out)
}

/// What the window shows, as BGRA, however faint it is on the screen.
fn print(h: HWND, w: i32, ht: i32) -> Result<Vec<u8>> {
    unsafe {
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -ht, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut out = vec![];
        if let Ok(b) = bmp {
            let old = SelectObject(dc, b.into());
            const RENDER_FULL_CONTENT: u32 = 2;
            if PrintWindow(h, dc, PRINT_WINDOW_FLAGS(RENDER_FULL_CONTENT)).as_bool() {
                let _ = GdiFlush();
                out = std::slice::from_raw_parts(bits as *const u8, (w * ht * 4) as usize).to_vec();
            }
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(dc);
        if out.is_empty() {
            return Err(windows::core::Error::from(E_FAIL));
        }
        Ok(out)
    }
}

/// One icon out of the picture, with the grey it sits on made transparent.
fn cut(px: &[u8], w: usize, b: RECT) -> Vec<u8> {
    let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..3];
    let bg: Vec<f32> = at(b.left as usize - 5, b.top as usize).iter().map(|v| *v as f32).collect();
    let mut out = vec![];
    for y in b.top as usize..b.bottom as usize {
        for x in b.left as usize..b.right as usize {
            let p = at(x, y);
            let far = p.iter().zip(&bg).map(|(p, b)| (*p as f32 - b).abs()).fold(0.0, f32::max);
            // A few steps of difference are the grain of the background.
            let a = ((far - 6.0) / 40.0).clamp(0.0, 1.0);
            out.extend(p.iter().zip(&bg).map(|(p, b)| (*p as f32 - b * (1.0 - a)).clamp(0.0, 255.0 * a) as u8));
            out.push((255.0 * a) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_lose_their_grey_background() {
        // 8 x 1 pixels of grey, with a white and a black one at the end.
        let mut px = [44u8, 44, 44, 255].repeat(8);
        px[24..27].copy_from_slice(&[255; 3]);
        px[28..31].copy_from_slice(&[0; 3]);
        let out = cut(&px, 8, RECT { left: 5, top: 0, right: 8, bottom: 1 });
        assert_eq!(out[..4], [0; 4]);
        assert_eq!(out[4..8], [255; 4]);
        assert!(out[8] == 0 && out[11] > 230);
    }
}

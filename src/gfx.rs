//! Direct2D drawing on Windows.UI.Composition surfaces, and the glass material.

use crate::config::Theme;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{w, Interface, Result, HSTRING};
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub const ICONS: &str = "Segoe Fluent Icons";

/// Fonts inside the exe, so they work without being installed.
const BUNDLED: [&[u8]; 10] = [
    include_bytes!("../assets/fonts/Monocraft.ttf"),
    include_bytes!("../assets/fonts/VT323.ttf"),
    include_bytes!("../assets/fonts/PixelifySans.ttf"),
    include_bytes!("../assets/fonts/DepartureMono.otf"),
    include_bytes!("../assets/fonts/GeistMono.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono.ttf"),
    include_bytes!("../assets/fonts/Quicksand.ttf"),
    include_bytes!("../assets/fonts/Electroharmonix.otf"),
    include_bytes!("../assets/fonts/FontAwesome-Solid.ttf"),
    include_bytes!("../assets/fonts/FontAwesome-Brands.ttf"),
];
pub const SOLID: &str = "Font Awesome 6 Free Solid";
pub const BRANDS: &str = "Font Awesome 6 Brands";

struct Fonts {
    set: IDWriteFontCollection,
    _loader: IDWriteInMemoryFontFileLoader,
    /// Family names in `set`, in lower case.
    names: Vec<String>,
}

/// Font files dropped into `~/.nihonium/fonts` or a `fonts` folder beside the program.
fn font_files() -> Vec<std::path::PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("fonts")));
    let mut v: Vec<_> = [Some(crate::config::dir().join("fonts")), beside]
        .into_iter()
        .flatten()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| ["ttf", "otf"].iter().any(|x| e.eq_ignore_ascii_case(x))))
        .collect();
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| seen.insert(p.file_name().map(|n| n.to_ascii_lowercase())));
    v
}

fn load_fonts(dw: &IDWriteFactory) -> Result<Fonts> {
    unsafe {
        let f: IDWriteFactory5 = dw.cast()?;
        let loader = f.CreateInMemoryFontFileLoader()?;
        f.RegisterFontFileLoader(&loader)?;
        let set = f.CreateFontSetBuilder()?;
        for data in BUNDLED {
            set.AddFontFile(&loader.CreateInMemoryFontFileReference(&f, data.as_ptr() as _, data.len() as u32, None)?)?;
        }
        for p in font_files() {
            // A damaged file is skipped; the rest still load.
            let _ = f.CreateFontFileReference(&HSTRING::from(p.as_path()), None).and_then(|file| set.AddFontFile(&file));
        }
        let set: IDWriteFontCollection = f.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()?;
        let mut names = vec![];
        for i in 0..set.GetFontFamilyCount() {
            let n = set.GetFontFamily(i)?.GetFamilyNames()?;
            let mut b = [0u16; 128];
            if n.GetString(0, &mut b).is_ok() {
                names.push(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).to_lowercase());
            }
        }
        Ok(Fonts { set, _loader: loader, names })
    }
}

// ---------------------------------------------------------------- colour and geometry

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Col(pub f32, pub f32, pub f32, pub f32);

pub const WHITE: Col = Col(1.0, 1.0, 1.0, 1.0);

impl Col {
    pub fn hex(s: &str) -> Option<Col> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Col((v >> 16) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0))
    }
    pub fn a(self, a: f32) -> Col {
        Col(self.0, self.1, self.2, a)
    }
    pub fn fade(self, k: f32) -> Col {
        Col(self.0, self.1, self.2, self.3 * k)
    }
    pub fn mix(self, o: Col, t: f32) -> Col {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Col(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2), f(self.3, o.3))
    }
    pub fn colorref(self) -> u32 {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        b(self.0) | b(self.1) << 8 | b(self.2) << 16
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn inset(self, d: f32) -> R {
        r(self.x + d, self.y + d, (self.w - 2.0 * d).max(0.0), (self.h - 2.0 * d).max(0.0))
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al {
    L,
    C,
    R,
}

/// Font weights used across the app.
pub const REG: u32 = 400;
pub const MED: u32 = 500;
pub const SEMI: u32 = 600;

// ---------------------------------------------------------------- device

pub struct Gfx {
    pub compositor: Compositor,
    device: CompositionGraphicsDevice,
    factory: ID2D1Factory1,
    res: ID2D1DeviceContext,
    /// Records drawings that need an effect applied to them as a whole.
    side: ID2D1DeviceContext,
    dw: IDWriteFactory,
    wic: IWICImagingFactory,
    round: ID2D1StrokeStyle,
    fonts: Option<Fonts>,
    covered: RefCell<HashMap<(String, String), bool>>,
    formats: RefCell<HashMap<(String, u32, u32, Al), IDWriteTextFormat>>,
    _d2d: ID2D1Device,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                let r = D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                );
                if r.is_ok() {
                    break;
                }
            }
            let dxgi: IDXGIDevice = d3d.ok_or_else(windows::core::Error::from_win32)?.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&dxgi)?;
            let res = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let compositor = Compositor::new()?;
            let device = compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let base: ID2D1Factory = factory.cast()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Gfx {
                compositor,
                device,
                res,
                side: d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?,
                fonts: load_fonts(&dw).ok(),
                dw,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?,
                round: base.CreateStrokeStyle(&props, None)?,
                formats: Default::default(),
                covered: Default::default(),
                factory,
                _d2d: d2d,
            })
        }
    }

    /// Picks up fonts that were added or removed while running.
    pub fn reload_fonts(&mut self) {
        self.formats.borrow_mut().clear();
        self.covered.borrow_mut().clear();
        self.fonts = load_fonts(&self.dw).ok();
    }

    /// Whether a font is on this PC, installed or in a fonts folder.
    pub fn usable(&self, name: &str) -> bool {
        self.covers(&self.full_name(name), "Ag12")
    }

    /// The first of `names` that is usable on this PC and has every letter of `s`.
    pub fn pick(&self, names: &[&str], s: &str) -> String {
        names
            .iter()
            .filter(|n| !n.is_empty())
            .map(|n| self.full_name(n))
            .find(|n| self.covers(n, s))
            .or(names.last().map(|n| n.to_string()))
            .unwrap_or_default()
    }

    /// Font files don't always use the plain name: "Arrancar" also finds "Arrancar Regular".
    fn full_name(&self, name: &str) -> String {
        let n = name.trim().to_lowercase();
        let known = self.fonts.iter().flat_map(|f| &f.names);
        known.clone().find(|k| **k == n).or(known.clone().find(|k| k.starts_with(&n))).cloned().unwrap_or(name.trim().to_string())
    }

    /// Whether `font` exists, here or in Windows, and can write `s`.
    pub fn covers(&self, font: &str, s: &str) -> bool {
        let look = |set: &IDWriteFontCollection| unsafe {
            let (mut i, mut found) = (0, windows::core::BOOL(0));
            set.FindFamilyName(&HSTRING::from(font), &mut i, &mut found).ok()?;
            let f = found.as_bool().then(|| set.GetFontFamily(i))?.ok()?.GetFont(0).ok()?;
            Some(s.chars().filter(|c| !c.is_whitespace()).all(|c| f.HasCharacter(c as u32).is_ok_and(|b| b.as_bool())))
        };
        let key = (font.to_string(), s.to_string());
        if let Some(b) = self.covered.borrow().get(&key) {
            return *b;
        }
        let own = self.fonts.as_ref().and_then(|f| look(&f.set));
        let ok = own.unwrap_or_else(|| unsafe {
            let mut all = None;
            let _ = self.dw.GetSystemFontCollection(&mut all, true);
            all.as_ref().and_then(look).unwrap_or(false)
        });
        let mut c = self.covered.borrow_mut();
        if c.len() > 500 {
            c.clear();
        }
        c.insert(key, ok);
        ok
    }

    /// Whether Nihonium carries this font itself, or found it in a fonts folder.
    pub fn has_font(&self, name: &str) -> bool {
        let n = name.to_lowercase();
        self.fonts.as_ref().is_some_and(|f| f.names.contains(&n))
    }

    fn format(&self, font: &str, size: f32, weight: u32, al: Al) -> Result<IDWriteTextFormat> {
        let key = (font.to_string(), (size * 20.0).round() as u32, weight, al);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        // Fixed-width type runs wide and dark, so it is set slightly smaller and lighter.
        let ours = self.has_font(font);
        let light = if weight == SEMI { 500 } else { 400 };
        let (size, weight) = match font.to_lowercase().as_str() {
            "monocraft" => (size * 0.86, 400),
            "vt323" => (size * 1.24, 400),
            f if f.contains("mono") => (size * 0.93, light),
            _ => (size, weight),
        };
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                &HSTRING::from(font),
                self.fonts.as_ref().filter(|_| ours).map(|f| &f.set),
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetTextAlignment(match al {
                Al::L => DWRITE_TEXT_ALIGNMENT_LEADING,
                Al::C => DWRITE_TEXT_ALIGNMENT_CENTER,
                Al::R => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign)?;
            f
        };
        self.formats.borrow_mut().insert(key, f.clone());
        Ok(f)
    }

    pub fn text_width(&self, font: &str, s: &str, size: f32, weight: u32) -> f32 {
        let t: Vec<u16> = s.encode_utf16().collect();
        self.format(font, size, weight, Al::L)
            .and_then(|f| unsafe {
                let l = self.dw.CreateTextLayout(&t, &f, 8000.0, 100.0)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m)?;
                Ok(m.widthIncludingTrailingWhitespace)
            })
            .unwrap_or(0.0)
    }

    /// Decodes album art. Also returns its main colour, if it has one.
    pub fn decode(&self, bytes: &[u8]) -> Result<(ID2D1Bitmap1, Option<Col>)> {
        unsafe {
            let s = self.wic.CreateStream()?;
            s.InitializeFromMemory(bytes)?;
            let d = self.wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
            let frame = d.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let k = (512.0 / w.max(h).max(1) as f32).min(1.0);
            let scaler = self.wic.CreateBitmapScaler()?;
            let to = |v: u32| ((v as f32 * k) as u32).max(1);
            scaler.Initialize(&frame, to(w), to(h), WICBitmapInterpolationModeFant)?;
            let c = self.wic.CreateFormatConverter()?;
            c.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let bmp = self.res.CreateBitmapFromWicBitmap(&c, None)?;
            let small = self.wic.CreateBitmapScaler()?;
            small.Initialize(&c, 32, 32, WICBitmapInterpolationModeFant)?;
            let mut px = vec![0u8; 32 * 32 * 4];
            small.CopyPixels(std::ptr::null(), 32 * 4, &mut px)?;
            Ok((bmp, main_color(&px)))
        }
    }

    /// `px` is premultiplied BGRA, tightly packed.
    pub fn bitmap(&self, w: u32, h: u32, px: &[u8]) -> Result<ID2D1Bitmap1> {
        assert!(px.len() >= (w * h * 4) as usize);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        unsafe { self.res.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props) }
    }
}

/// The strongest hue in BGRA pixels, lifted until it reads on black glass.
/// None for greyscale art, which looks best left white.
fn main_color(px: &[u8]) -> Option<Col> {
    let mut bins = [(0f32, [0f32; 3]); 12];
    for p in px.chunks_exact(4) {
        let c = [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0];
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let d = hi - lo;
        if d < 0.12 {
            continue;
        }
        let h = if hi == c[0] {
            ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if hi == c[1] {
            (c[2] - c[0]) / d + 2.0
        } else {
            (c[0] - c[1]) / d + 4.0
        };
        let b = &mut bins[(h * 2.0) as usize % 12];
        b.0 += d;
        (0..3).for_each(|i| b.1[i] += c[i] * d);
    }
    let best = bins.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if best.0 < px.len() as f32 / 4.0 * 0.02 {
        return None;
    }
    let mut c = Col(best.1[0] / best.0, best.1[1] / best.0, best.1[2] / best.0, 1.0);
    let top = c.0.max(c.1).max(c.2).max(0.01);
    c = Col(c.0 / top, c.1 / top, c.2 / top, 1.0);
    let light = |c: Col| 0.2126 * c.0 + 0.7152 * c.1 + 0.0722 * c.2;
    while light(c) < 0.62 {
        c = c.mix(WHITE, 0.08);
    }
    Some(c)
}

// ---------------------------------------------------------------- one window's visuals

pub struct Scene {
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    backdrop: SpriteVisual,
    content: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
    surface: CompositionDrawingSurface,
    size: (i32, i32),
}

impl Scene {
    pub fn new(g: &Gfx, hwnd: HWND) -> Result<Scene> {
        let c = &g.compositor;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = c.CreateContainerVisual()?;
        let backdrop = c.CreateSpriteVisual()?;
        backdrop.SetBrush(&c.CreateHostBackdropBrush()?)?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        backdrop.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        let surface = g.device.CreateDrawingSurface(
            Size { Width: 1.0, Height: 1.0 },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        let content = c.CreateSpriteVisual()?;
        content.SetBrush(&brush)?;
        root.Children()?.InsertAtBottom(&backdrop)?;
        root.Children()?.InsertAtTop(&content)?;
        target.SetRoot(&root)?;
        Ok(Scene { _target: target, root, backdrop, content, shape, surface, size: (1, 1) })
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        if self.size == (w, h) {
            return Ok(());
        }
        self.size = (w, h);
        let v = Vector2 { X: w as f32, Y: h as f32 };
        self.root.SetSize(v)?;
        self.content.SetSize(v)?;
        self.root.SetCenterPoint(Vector3 { X: v.X / 2.0, Y: v.Y / 2.0, Z: 0.0 })?;
        self.surface.Resize(SizeInt32 { Width: w, Height: h })
    }

    /// Places the live blur. `area` is in pixels; `frost` 0 turns it off.
    pub fn frost(&self, area: R, radius: f32, frost: f32) -> Result<()> {
        self.backdrop.SetIsVisible(frost > 0.01)?;
        self.backdrop.SetOpacity(frost)?;
        // Half a pixel in, so blur never fringes outside the drawn edge.
        let a = area.inset(0.5);
        self.backdrop.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        let v = Vector2 { X: a.w, Y: a.h };
        self.backdrop.SetSize(v)?;
        self.shape.SetSize(v)?;
        self.shape.SetCornerRadius(Vector2 { X: radius, Y: radius })
    }

    /// Fades and scales the window in, on the compositor.
    pub fn appear(&self, g: &Gfx, from_scale: f32, ms: i64) {
        let mut on = windows::core::BOOL(1);
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some(&mut on as *mut _ as _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        if !on.as_bool() {
            return;
        }
        let _ = (|| -> Result<()> {
            let c = &g.compositor;
            let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })?;
            let d = windows::Foundation::TimeSpan { Duration: ms * 10_000 };
            let o = c.CreateScalarKeyFrameAnimation()?;
            o.InsertKeyFrame(0.0, 0.0)?;
            o.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease)?;
            o.SetDuration(d)?;
            let s = c.CreateVector3KeyFrameAnimation()?;
            s.InsertKeyFrame(0.0, Vector3 { X: from_scale, Y: from_scale, Z: 1.0 })?;
            s.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 }, &ease)?;
            s.SetDuration(d)?;
            self.root.StartAnimation(&HSTRING::from("Opacity"), &o)?;
            self.root.StartAnimation(&HSTRING::from("Scale"), &s)
        })();
    }

    /// Repaints the whole surface. `scale` maps layout units to pixels.
    pub fn draw(&self, g: &Gfx, scale: f32, theme: &Theme, f: impl FnOnce(&Cv)) -> Result<()> {
        let interop: ICompositionDrawingSurfaceInterop = self.surface.cast()?;
        unsafe {
            let mut off = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut off)?;
            dc.SetDpi(96.0, 96.0);
            dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);
            dc.Clear(None);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: off.x as f32, M32: off.y as f32 };
            dc.SetTransform(&base);
            let br = dc.CreateSolidColorBrush(&WHITE.d2d(), None)?;
            let cv = Cv {
                g,
                br,
                base,
                font: g.pick(&[&theme.font, "Consolas"], ""),
                text: Col::hex(&theme.text).unwrap_or(WHITE),
                accent: Col::hex(&theme.accent).unwrap_or(WHITE),
                meter: theme.meter.clone(),
                dc,
            };
            f(&cv);
            drop(cv);
            interop.EndDraw()
        }
    }
}

// ---------------------------------------------------------------- canvas

pub struct Cv<'a> {
    pub g: &'a Gfx,
    dc: ID2D1DeviceContext,
    br: ID2D1SolidColorBrush,
    base: Matrix3x2,
    pub font: String,
    pub text: Col,
    pub accent: Col,
    meter: String,
}

impl Cv<'_> {
    pub fn hi(&self) -> Col {
        self.text.a(0.96)
    }
    pub fn mid(&self) -> Col {
        self.text.a(0.72)
    }
    pub fn low(&self) -> Col {
        self.text.a(0.44)
    }
    pub fn off(&self) -> Col {
        self.text.a(0.17)
    }

    fn c(&self, c: Col) -> &ID2D1SolidColorBrush {
        unsafe { self.br.SetColor(&c.d2d()) };
        &self.br
    }

    // text

    pub fn text_in(&self, font: &str, s: &str, b: R, size: f32, weight: u32, c: Col, al: Al) {
        if s.is_empty() || b.w <= 0.0 {
            return;
        }
        if let Ok(f) = self.g.format(font, size, weight, al) {
            let t: Vec<u16> = s.encode_utf16().collect();
            unsafe {
                self.dc.DrawText(&t, &f, &b.d2d(), self.c(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL)
            }
        }
    }

    pub fn label(&self, s: &str, b: R, size: f32, weight: u32, c: Col, al: Al) {
        self.text_in(&self.font, s, b, size, weight, c, al);
    }

    pub fn width(&self, s: &str, size: f32, weight: u32) -> f32 {
        self.g.text_width(&self.font, s, size, weight)
    }

    pub fn set_meter(&mut self, style: &str) {
        self.meter = style.into();
    }

    /// A second handle on the same drawing, for code that changes colours locally.
    pub fn again(&self) -> Cv<'_> {
        Cv { g: self.g, dc: self.dc.clone(), br: self.br.clone(), font: self.font.clone(), meter: self.meter.clone(), ..*self }
    }

    /// Draws `f` with a soft dark halo, so it stays readable on any wallpaper without glass.
    /// `light` is one cheap pass, for things that repaint many times a second.
    pub fn halo(&self, light: bool, f: impl Fn(&Cv)) {
        let drawn = (|| unsafe {
            let dc = &self.g.side;
            let list = dc.CreateCommandList()?;
            dc.SetTarget(&list);
            dc.BeginDraw();
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let base = Matrix3x2 { M31: 0.0, M32: 0.0, ..self.base };
            dc.SetTransform(&base);
            let br = dc.CreateSolidColorBrush(&WHITE.d2d(), None)?;
            f(&Cv { g: self.g, dc: dc.clone(), br, base, font: self.font.clone(), meter: self.meter.clone(), text: self.text, accent: self.accent });
            let ended = dc.EndDraw(None, None);
            dc.SetTarget(None);
            ended?;
            list.Close()?;
            self.dc.SetTransform(&Matrix3x2 { M11: 1.0, M22: 1.0, ..self.base });
            let passes: &[(f32, f32)] = if light { &[(1.8, 0.95), (0.8, 0.75)] } else { &[(4.0, 0.85), (1.6, 0.90), (0.7, 0.75)] };
            for (blur, alpha) in passes {
                let e = self.dc.CreateEffect(&CLSID_D2D1Shadow)?;
                e.SetInput(0, &list, true);
                e.SetValue(D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(blur * self.base.M11).to_ne_bytes())?;
                e.SetValue(D2D1_SHADOW_PROP_OPTIMIZATION.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &D2D1_SHADOW_OPTIMIZATION_SPEED.0.to_ne_bytes())?;
                let ink: Vec<u8> = [0.0, 0.0, 0.0, *alpha].iter().flat_map(|v: &f32| v.to_ne_bytes()).collect();
                e.SetValue(D2D1_SHADOW_PROP_COLOR.0 as u32, D2D1_PROPERTY_TYPE_VECTOR4, &ink)?;
                self.dc.DrawImage(&e.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            self.dc.DrawImage(&list, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            Result::Ok(())
        })();
        unsafe { self.dc.SetTransform(&self.base) };
        if drawn.is_err() {
            f(self);
        }
    }

    /// Letter-spaced text centred on `cx`, standing on the line `y`. Digits take their own colour.
    #[allow(clippy::too_many_arguments)]
    pub fn on_line(&self, font: &str, s: &str, cx: f32, y: f32, size: f32, weight: u32, c: Col, digits: Col, spacing: f32) {
        let t: Vec<u16> = s.encode_utf16().collect();
        let _ = self.g.format(font, size, weight, Al::C).and_then(|f| unsafe {
            let l: IDWriteTextLayout1 = self.g.dw.CreateTextLayout(&t, &f, 4000.0, 1000.0)?.cast()?;
            l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            l.SetCharacterSpacing(spacing / 2.0, spacing / 2.0, 0.0, DWRITE_TEXT_RANGE { startPosition: 0, length: t.len() as u32 })?;
            if digits != c {
                let br = self.dc.CreateSolidColorBrush(&digits.d2d(), None)?;
                for (i, _) in t.iter().enumerate().filter(|(_, u)| (48..58).contains(*u)) {
                    l.SetDrawingEffect(&br, DWRITE_TEXT_RANGE { startPosition: i as u32, length: 1 })?;
                }
            }
            let mut m = [DWRITE_LINE_METRICS::default()];
            let mut n = 0;
            l.GetLineMetrics(Some(&mut m), &mut n)?;
            self.dc.DrawTextLayout(Vector2 { X: cx - 2000.0, Y: y - m[0].baseline }, &l, self.c(c), D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(())
        });
    }

    /// Bars standing on the bottom of `b`, each fading out toward its foot.
    pub fn fading_bars(&self, b: R, wd: f32, gap: f32, v: &[f32], c: Col) {
        let Ok(g) = self.linear((0.0, 0.0), (0.0, 1.0), &[(0.0, c), (0.8, c.a(0.0))]) else { return };
        for (i, v) in v.iter().enumerate() {
            let h = (b.h * v).max(wd);
            let bar = r(b.x + (wd + gap) * i as f32, b.y + b.h - h, wd, h);
            unsafe {
                g.SetStartPoint(Vector2 { X: 0.0, Y: bar.y });
                g.SetEndPoint(Vector2 { X: 0.0, Y: bar.y + bar.h });
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bar.d2d(), radiusX: wd / 2.0, radiusY: wd / 2.0 }, &g);
            }
        }
    }

    /// Width of `s` as `spaced` sets it.
    pub fn spaced_width(&self, font: &str, s: &str, size: f32, weight: u32, spacing: f32) -> f32 {
        self.g.text_width(font, s, size, weight) + s.chars().count() as f32 * spacing
    }

    /// A filled outline of curves: each step is two control points and an end point.
    pub fn blob(&self, from: (f32, f32), steps: &[[(f32, f32); 3]], c: Col) {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        let shape = self.path(|s| unsafe {
            s.BeginFigure(v(from), D2D1_FIGURE_BEGIN_FILLED);
            steps.iter().for_each(|p| s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(p[0]), point2: v(p[1]), point3: v(p[2]) }));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Ok(p) = shape {
            unsafe { self.dc.FillGeometry(&p, self.c(c), None) };
        }
    }

    /// A rounded box shaded through `stops` from top to bottom.
    pub fn shade(&self, b: R, radius: f32, stops: &[(f32, Col)]) {
        if let Ok(g) = self.linear((0.0, b.y), (0.0, b.y + b.h), stops) {
            let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
            unsafe { self.dc.FillRoundedRectangle(&rr, &g) };
        }
    }

    pub fn icon(&self, glyph: char, b: R, size: f32, c: Col) {
        self.text_in(ICONS, &glyph.to_string(), b, size, REG, c, Al::C);
    }

    // shapes

    pub fn fill(&self, b: R, radius: f32, c: Col) {
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.dc.FillRoundedRectangle(&rr, self.c(c)) }
    }

    pub fn stroke(&self, b: R, radius: f32, width: f32, c: Col) {
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.dc.DrawRoundedRectangle(&rr, self.c(c), width, None) }
    }

    pub fn dot(&self, x: f32, y: f32, rad: f32, c: Col) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: rad, radiusY: rad };
        unsafe { self.dc.FillEllipse(&e, self.c(c)) }
    }

    pub fn ring(&self, x: f32, y: f32, rad: f32, width: f32, c: Col) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: rad, radiusY: rad };
        unsafe { self.dc.DrawEllipse(&e, self.c(c), width, None) }
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, c: Col) {
        unsafe {
            self.dc.DrawLine(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 }, self.c(c), width, &self.g.round);
        }
    }

    /// Angles in degrees, clockwise from 12 o'clock.
    pub fn arc(&self, x: f32, y: f32, rad: f32, start: f32, sweep: f32, width: f32, c: Col) {
        if sweep <= 0.2 {
            return;
        }
        if sweep >= 359.9 {
            return self.ring(x, y, rad, width, c);
        }
        let at = |deg: f32| {
            let a = (deg - 90.0).to_radians();
            Vector2 { X: x + rad * a.cos(), Y: y + rad * a.sin() }
        };
        let _ = self.path(|s| unsafe {
            s.BeginFigure(at(start), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(start + sweep),
                size: D2D_SIZE_F { width: rad, height: rad },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        })
        .map(|p| unsafe { self.dc.DrawGeometry(&p, self.c(c), width, &self.g.round) });
    }

    fn path(&self, f: impl FnOnce(&ID2D1GeometrySink)) -> Result<ID2D1PathGeometry1> {
        unsafe {
            let p = self.g.factory.CreatePathGeometry()?;
            let s = p.Open()?;
            f(&s);
            s.Close()?;
            Ok(p)
        }
    }

    fn stops(&self, stops: &[(f32, Col)]) -> Result<ID2D1GradientStopCollection> {
        let v: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        let rt: &ID2D1RenderTarget = &self.dc;
        unsafe { rt.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    fn linear(&self, a: (f32, f32), b: (f32, f32), stops: &[(f32, Col)]) -> Result<ID2D1LinearGradientBrush> {
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: a.0, Y: a.1 },
            endPoint: Vector2 { X: b.0, Y: b.1 },
        };
        unsafe { self.dc.CreateLinearGradientBrush(&p, None, &self.stops(stops)?) }
    }

    /// Area graph of values already scaled to 0..1, newest at the right edge.
    pub fn graph(&self, b: R, v: &[f32], slots: usize, c: Col) {
        let v = &v[v.len().saturating_sub(slots)..];
        if v.len() < 2 {
            return;
        }
        let step = b.w / (slots.max(2) - 1) as f32;
        let x0 = b.x + b.w - step * (v.len() - 1) as f32;
        let pt = |i: usize| Vector2 { X: x0 + step * i as f32, Y: b.y + b.h * (1.0 - v[i].clamp(0.0, 1.0)) };
        let build = |closed: bool| {
            self.path(|s| unsafe {
                if closed {
                    s.BeginFigure(Vector2 { X: x0, Y: b.y + b.h }, D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLine(pt(0));
                } else {
                    s.BeginFigure(pt(0), D2D1_FIGURE_BEGIN_HOLLOW);
                }
                // Horizontal tangents keep the curve from overshooting its samples.
                for i in 1..v.len() {
                    let (p, q) = (pt(i - 1), pt(i));
                    let mx = (p.X + q.X) / 2.0;
                    s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: Vector2 { X: mx, Y: p.Y }, point2: Vector2 { X: mx, Y: q.Y }, point3: q });
                }
                if closed {
                    s.AddLine(Vector2 { X: b.x + b.w, Y: b.y + b.h });
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                } else {
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                }
            })
        };
        let _ = (|| -> Result<()> {
            let g = self.linear((0.0, b.y), (0.0, b.y + b.h), &[(0.0, c.fade(0.30)), (1.0, c.fade(0.0))])?;
            unsafe {
                self.dc.FillGeometry(&build(true)?, &g, None);
                self.dc.DrawGeometry(&build(false)?, self.c(c), 1.5, &self.g.round);
            }
            Ok(())
        })();
    }

    /// Draws `bmp` covering `b`, cropped to fill, with rounded corners.
    pub fn image(&self, bmp: &ID2D1Bitmap1, b: R, radius: f32, alpha: f32) {
        unsafe {
            let s = bmp.GetSize();
            let k = (b.w / s.width).max(b.h / s.height);
            let m = Matrix3x2 {
                M11: k,
                M12: 0.0,
                M21: 0.0,
                M22: k,
                M31: b.x + (b.w - s.width * k) / 2.0,
                M32: b.y + (b.h - s.height * k) / 2.0,
            };
            let p = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            };
            let bp = D2D1_BRUSH_PROPERTIES { opacity: alpha, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(bmp, Some(&p), Some(&bp)) {
                let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
                self.dc.FillRoundedRectangle(&rr, &br);
            }
        }
    }

    pub fn clip(&self, b: R, f: impl FnOnce()) {
        unsafe {
            self.dc.PushAxisAlignedClip(&b.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            f();
            self.dc.PopAxisAlignedClip();
        }
    }

    /// Like `clip`, with rounded corners.
    pub fn clip_round(&self, b: R, radius: f32, f: impl FnOnce()) {
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
        let Ok(mask) = (unsafe { self.g.factory.CreateRoundedRectangleGeometry(&rr) }) else { return self.clip(b, f) };
        let p = D2D1_LAYER_PARAMETERS1 {
            contentBounds: b.d2d(),
            geometricMask: std::mem::ManuallyDrop::new(mask.cast().ok()),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.dc.PushLayer(&p, None);
            f();
            self.dc.PopLayer();
        }
        drop(std::mem::ManuallyDrop::into_inner(p.geometricMask));
    }

    /// Draws `f` as a small picture: `k` times the size, with its corner at `x`, `y`.
    pub fn scaled(&self, k: f32, x: f32, y: f32, f: impl FnOnce(&mut Cv)) {
        let b = &self.base;
        let mut c = self.again();
        c.base = Matrix3x2 { M11: b.M11 * k, M12: 0.0, M21: 0.0, M22: b.M22 * k, M31: b.M31 + b.M11 * x, M32: b.M32 + b.M22 * y };
        unsafe {
            self.dc.SetTransform(&c.base);
            f(&mut c);
            self.dc.SetTransform(b);
        }
    }

    /// Runs `f` with everything scaled by `k` around a point.
    pub fn zoomed(&self, k: f32, cx: f32, cy: f32, f: impl FnOnce()) {
        let b = &self.base;
        let s = b.M11;
        let m = Matrix3x2 { M11: s * k, M12: 0.0, M21: 0.0, M22: s * k, M31: b.M31 + s * cx * (1.0 - k), M32: b.M32 + s * cy * (1.0 - k) };
        unsafe {
            self.dc.SetTransform(&m);
            f();
            self.dc.SetTransform(b);
        }
    }

    // composite pieces

    /// Whether the look asks for things to be written the way a terminal would.
    pub fn terminal(&self) -> bool {
        matches!(self.meter.as_str(), "text" | "blocks")
    }

    /// The level meter used everywhere, in the style the theme asks for. `v` is 0..1.
    pub fn level(&self, b: R, v: f32, c: Col) {
        let v = v.clamp(0.0, 1.0);
        match self.meter.as_str() {
            "bar" => {
                let h = b.h.min(5.0);
                let t = r(b.x, b.cy() - h / 2.0, b.w, h);
                self.fill(t, h / 2.0, self.off());
                if v > 0.004 {
                    self.fill(R { w: (b.w * v).max(h), ..t }, h / 2.0, c);
                }
            }
            "text" => {
                // [||||||      ], in the letters of the font.
                let (size, cw) = (13.0, self.width("||||||||||", 13.0, REG) / 10.0);
                let n = ((b.w / cw).floor() as usize).clamp(3, 200) - 2;
                let cell = b.w / (n + 2) as f32;
                let at = |i: usize| r(b.x + cell * i as f32, b.cy() - 11.0, cell + 2.0, 22.0);
                let lit = (v * n as f32).round() as usize;
                self.label("[", at(0), size, REG, self.mid(), Al::L);
                for i in 0..n {
                    let on = i < lit;
                    self.label(if on { "|" } else { "·" }, at(i + 1), size, REG, if on { c } else { self.off() }, Al::L);
                }
                self.label("]", at(n + 1), size, REG, self.mid(), Al::L);
            }
            "blocks" => {
                let n = ((b.w + 1.0) / 7.0).floor().max(1.0) as usize;
                let step = (b.w + 1.0) / n as f32;
                for i in 0..n {
                    let k = (v * n as f32 - i as f32).clamp(0.0, 1.0);
                    self.fill(r(b.x + step * i as f32, b.y, step - 1.0, b.h), 0.0, self.off().mix(c, k));
                }
            }
            "dots" => {
                let n = (b.w / 7.0).floor().max(1.0) as usize;
                let step = b.w / n as f32;
                for i in 0..n {
                    let k = (v * n as f32 - i as f32).clamp(0.0, 1.0);
                    self.dot(b.x + step * (i as f32 + 0.5), b.cy(), 2.0, self.off().mix(c, k));
                }
            }
            _ => {
                let n = ((b.w + 2.5) / 5.0).floor().max(1.0) as usize;
                let step = (b.w - 2.0) / (n - 1).max(1) as f32;
                for i in 0..n {
                    let k = (v * n as f32 - i as f32).clamp(0.0, 1.0);
                    self.fill(r(b.x + step * i as f32, b.y, 2.0, b.h), 1.0, self.off().mix(c, k));
                }
            }
        }
    }

    /// The material: tinted body, reflection, then a lit edge that falls off inward.
    pub fn glass(&self, b: R, radius: f32, t: &Theme, opacity: f32) {
        let tint = Col::hex(&t.tint).unwrap_or(Col(0.02, 0.02, 0.03, 1.0));
        self.fill(b, radius, tint.a(opacity));
        let _ = (|| -> Result<()> {
            let body = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
            let gl = t.gloss;
            if gl > 0.01 {
                let sheen = self.linear(
                    (b.x, b.y),
                    (b.x + b.h.min(b.w) * 0.25, b.y + b.h),
                    &[(0.0, WHITE.a(0.15 * gl)), (0.38, WHITE.a(0.035 * gl)), (0.40, WHITE.a(0.0)), (0.86, WHITE.a(0.0)), (1.0, WHITE.a(0.05 * gl))],
                )?;
                unsafe { self.dc.FillRoundedRectangle(&body, &sheen) };
                let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 { X: b.x + b.w * 0.18, Y: b.y - b.h * 0.05 },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: b.w * 0.62,
                    radiusY: (b.h * 0.7).min(170.0),
                };
                let glow = unsafe { self.dc.CreateRadialGradientBrush(&p, None, &self.stops(&[(0.0, WHITE.a(0.15 * gl)), (1.0, WHITE.a(0.0))])?)? };
                unsafe { self.dc.FillRoundedRectangle(&body, &glow) };
            }
            let rim = t.rim;
            if rim > 0.01 {
                for i in 1..=6 {
                    let d = i as f32;
                    self.stroke(b.inset(d + 0.2), (radius - d).max(0.0), 1.2, WHITE.a(0.085 * rim * (1.0 - d / 7.0)));
                }
                let edge = self.linear(
                    (b.x, b.y),
                    (b.x + b.w, b.y + b.h),
                    &[(0.0, WHITE.a(0.80 * rim)), (0.35, WHITE.a(0.30 * rim)), (0.65, WHITE.a(0.22 * rim)), (1.0, WHITE.a(0.62 * rim))],
                )?;
                let e = b.inset(0.6);
                let rr = D2D1_ROUNDED_RECT { rect: e.d2d(), radiusX: (radius - 0.6).max(0.0), radiusY: (radius - 0.6).max(0.0) };
                unsafe { self.dc.DrawRoundedRectangle(&rr, &edge, 1.1, None) };
            }
            Ok(())
        })();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_and_font_is_in_the_exe() {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        let f = load_fonts(&dw).unwrap();
        for n in ["Departure Mono", "Monocraft", "VT323", "Pixelify Sans", "Geist Mono", "JetBrains Mono", "Quicksand", "Electroharmonix", SOLID, BRANDS] {
            assert!(f.names.contains(&n.to_lowercase()), "{n} is missing from {:?}", f.names);
        }
        for (name, font, c) in crate::widgets::GLYPHS {
            unsafe {
                let (mut i, mut found) = (0, windows::core::BOOL(0));
                f.set.FindFamilyName(&HSTRING::from(*font), &mut i, &mut found).unwrap();
                let face = f.set.GetFontFamily(i).unwrap().GetFont(0).unwrap();
                assert!(found.as_bool() && face.HasCharacter(*c as u32).unwrap().as_bool(), "{name}");
            }
        }
    }

    #[test]
    fn art_colour() {
        assert_eq!(main_color(&[90, 90, 90, 255].repeat(64)), None);
        let red = main_color(&[20, 20, 200, 255].repeat(64)).unwrap();
        assert!(red.0 > 0.95 && red.1 < 0.8 && (red.1 - red.2).abs() < 0.05, "{red:?}");
    }

    #[test]
    fn hex_colours() {
        assert_eq!(Col::hex("#FF0000"), Some(Col(1.0, 0.0, 0.0, 1.0)));
        assert_eq!(Col::hex("ff000"), None);
        assert_eq!(Col::hex("#éé1"), None);
        assert_eq!(Col::hex("#112233").unwrap().colorref(), 0x332211);
    }
}

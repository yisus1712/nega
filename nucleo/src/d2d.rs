//! Motor de pintado moderno: Direct2D + DirectWrite sobre DirectComposition.
//!
//! Lo que GDI no puede: bordes suaves (antialias), texto ClearType bien mezclado sobre
//! transparencia, iconos escalados con buena calidad y ventanas con el cristal de Windows 11
//! (acrílico) detrás. La ventana no tiene mapa de bits propio (WS_EX_NOREDIRECTIONBITMAP): lo que se
//! pinta va a una cadena de intercambio con alfa que DWM compone encima del cristal.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;

#[derive(Clone, Copy, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Color { Color(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0) }
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color { Color(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a) }
    pub fn alfa(self, a: f32) -> Color { Color(self.0, self.1, self.2, self.3 * a) }
    pub fn mezcla(self, o: Color, t: f32) -> Color {
        Color(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t, self.3 + (o.3 - self.3) * t)
    }
    fn d2d(self) -> D2D1_COLOR_F { D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 } }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F { D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h } }

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub enum Alinear { Izq, Centro, Der }

/// Pone a la ventana el cristal de Windows 11 (acrílico), esquinas redondeadas del sistema y modo
/// oscuro. En Windows 10 no hay cristal: queda el color de fondo que se pinte.
pub fn cristal(hwnd: HWND, oscuro: bool, tinte: u32) {
    unsafe {
        let osc: i32 = oscuro as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &osc as *const _ as _, 4);
        let esquina = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &esquina as *const _ as _, 4);
        // DWMWA_SYSTEMBACKDROP_TYPE no pinta nada en una ventana WS_POPUP sin marco; el «accent»
        // de la ventana (lo que usan las barras y menús de terceros) sí da el acrílico de verdad.
        acento_acrilico(hwnd, tinte);
    }
}

/// `tinte` en 0xAABBGGRR: el color y la opacidad del velo que Windows pone sobre el difuminado.
pub fn acento_acrilico(hwnd: HWND, tinte: u32) {
    #[repr(C)]
    struct Acento { estado: u32, banderas: u32, color: u32, animacion: u32 }
    #[repr(C)]
    struct Datos { atributo: u32, datos: *mut core::ffi::c_void, tam: usize }
    type Fn = unsafe extern "system" fn(HWND, *mut Datos) -> i32;
    unsafe {
        let Ok(user) = windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("user32.dll")) else { return };
        let Some(f) = windows::Win32::System::LibraryLoader::GetProcAddress(user, windows::core::s!("SetWindowCompositionAttribute")) else { return };
        let f: Fn = std::mem::transmute(f);
        // 4 = ACCENT_ENABLE_ACRYLICBLURBEHIND; banderas 2 = usar el color dado
        let mut a = Acento { estado: 4, banderas: 2, color: tinte, animacion: 0 };
        let mut d = Datos { atributo: 19 /* WCA_ACCENT_POLICY */, datos: &mut a as *mut _ as _, tam: std::mem::size_of::<Acento>() };
        f(hwnd, &mut d);
    }
}

#[allow(dead_code)]
pub struct Lienzo {
    _d3d: ID3D11Device,
    cadena: IDXGISwapChain1,
    ctx: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    _destino: IDCompositionTarget,
    _visual: IDCompositionVisual,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    pincel: ID2D1SolidColorBrush,
    formatos: RefCell<HashMap<(u32, u32, u8), IDWriteTextFormat>>,
    imagenes: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
    pub ancho: u32,
    pub alto: u32,
}

impl Lienzo {
    pub fn nuevo(hwnd: HWND, ancho: u32, alto: u32) -> Result<Lienzo> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut d3d: Option<ID3D11Device> = None;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            if D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_err() {
                // sin GPU usable (escritorio remoto, controlador roto): WARP, por software
                D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            }
            let d3d = d3d.unwrap();
            let dxgi_dev: IDXGIDevice = d3d.cast()?;
            let fabrica_dxgi: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: ancho.max(1),
                Height: alto.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let cadena = fabrica_dxgi.CreateSwapChainForComposition(&d3d, &desc, None)?;

            let opciones = D2D1_FACTORY_OPTIONS::default();
            let f2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opciones))?;
            let dev2d = f2d.CreateDevice(&dxgi_dev)?;
            let ctx = dev2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;
            let destino = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&cadena)?;
            destino.SetRoot(&visual)?;
            dcomp.Commit()?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let pincel = ctx.CreateSolidColorBrush(&Color(1.0, 1.0, 1.0, 1.0).d2d(), None)?;
            let l = Lienzo {
                _d3d: d3d, cadena, ctx, dcomp, _destino: destino, _visual: visual, dwrite, wic, pincel,
                formatos: RefCell::new(HashMap::new()), imagenes: RefCell::new(HashMap::new()), ancho, alto,
            };
            l.atar()?;
            Ok(l)
        }
    }

    fn atar(&self) -> Result<()> {
        unsafe {
            let sup: IDXGISurface = self.cadena.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self.ctx.CreateBitmapFromDxgiSurface(&sup, Some(&props))?;
            self.ctx.SetTarget(&bmp);
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn redimensionar(&mut self, ancho: u32, alto: u32) -> Result<()> {
        if ancho == self.ancho && alto == self.alto { return Ok(()); }
        unsafe {
            self.ctx.SetTarget(None);
            self.cadena.ResizeBuffers(0, ancho.max(1), alto.max(1), DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.ancho = ancho;
        self.alto = alto;
        self.atar()
    }

    /// Pinta un fotograma: borra a transparente, llama a `f` y lo presenta.
    pub fn fotograma(&self, f: impl FnOnce(&Lienzo)) {
        unsafe {
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            f(self);
            let _ = self.ctx.EndDraw(None, None);
            let _ = self.cadena.Present(1, DXGI_PRESENT(0));
            let _ = self.dcomp.Commit();
        }
    }

    fn pincel(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.pincel.SetColor(&c.d2d()); }
        &self.pincel
    }

    pub fn desplazar(&self, dx: f32, dy: f32) {
        unsafe { self.ctx.SetTransform(&Matrix3x2::translation(dx, dy)); }
    }

    pub fn recortar(&self, r: D2D_RECT_F) { unsafe { self.ctx.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED); } }
    pub fn fin_recorte(&self) { unsafe { self.ctx.PopAxisAlignedClip(); } }

    /// Todo lo que se pinte hasta `fin_capa` sale con esa opacidad (para fundidos).
    pub fn capa(&self, opacidad: f32) {
        unsafe {
            let p = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacidad.clamp(0.0, 1.0),
                ..Default::default()
            };
            self.ctx.PushLayer(&p, None);
        }
    }
    pub fn fin_capa(&self) { unsafe { self.ctx.PopLayer(); } }

    pub fn caja(&self, r: D2D_RECT_F, radio: f32, relleno: Color) {
        if relleno.3 <= 0.0 { return; }
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        unsafe { self.ctx.FillRoundedRectangle(&rr, self.pincel(relleno)); }
    }

    pub fn borde(&self, r: D2D_RECT_F, radio: f32, color: Color, grosor: f32) {
        let m = grosor / 2.0;
        let r = D2D_RECT_F { left: r.left + m, top: r.top + m, right: r.right - m, bottom: r.bottom - m };
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        unsafe { self.ctx.DrawRoundedRectangle(&rr, self.pincel(color), grosor, None); }
    }

    pub fn circulo(&self, cx: f32, cy: f32, radio: f32, relleno: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: radio, radiusY: radio };
        unsafe { self.ctx.FillEllipse(&e, self.pincel(relleno)); }
    }

    pub fn linea(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, grosor: f32) {
        unsafe { self.ctx.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 }, self.pincel(color), grosor, None); }
    }

    fn formato(&self, fuente: &str, tam: f32, peso: u32, alinear: Alinear) -> Option<IDWriteTextFormat> {
        let clave = ((tam * 10.0) as u32, peso + if fuente.starts_with("Segoe Fluent") { 100000 } else { 0 }, alinear as u8);
        if let Some(f) = self.formatos.borrow().get(&clave) { return Some(f.clone()); }
        let f = unsafe {
            self.dwrite.CreateTextFormat(&HSTRING::from(fuente), None, DWRITE_FONT_WEIGHT(peso as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, tam, w!("es-es")).ok()?
        };
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetTextAlignment(match alinear { Alinear::Izq => DWRITE_TEXT_ALIGNMENT_LEADING, Alinear::Centro => DWRITE_TEXT_ALIGNMENT_CENTER, Alinear::Der => DWRITE_TEXT_ALIGNMENT_TRAILING });
            // «…» al final si no cabe
            let signo = HSTRING::from("…");
            if let Ok(fondo) = self.dwrite.CreateEllipsisTrimmingSign(&f) {
                let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = f.SetTrimming(&t, &fondo);
            }
            let _ = signo;
        }
        self.formatos.borrow_mut().insert(clave, f.clone());
        Some(f)
    }

    /// Texto en una línea, centrado en vertical dentro de `r`.
    pub fn texto(&self, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) {
        self.texto_fuente("Segoe UI Variable Text", s, r, tam, peso, color, alinear);
    }

    /// Un símbolo de la fuente de iconos de Windows 11 (Segoe Fluent Icons).
    pub fn simbolo(&self, glifo: char, r: D2D_RECT_F, tam: f32, color: Color) {
        self.texto_fuente("Segoe Fluent Icons", &glifo.to_string(), r, tam, 400, color, Alinear::Centro);
    }

    fn texto_fuente(&self, fuente: &str, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) {
        if s.is_empty() || color.3 <= 0.0 { return; }
        let Some(f) = self.formato(fuente, tam, peso, alinear) else { return };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.ctx.DrawText(&u, &f, &r, self.pincel(color), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL); }
    }

    /// Ancho que ocupa un texto (para el cursor del buscador).
    pub fn medir(&self, s: &str, tam: f32, peso: u32) -> f32 {
        let Some(f) = self.formato("Segoe UI Variable Text", tam, peso, Alinear::Izq) else { return 0.0 };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(lay) = self.dwrite.CreateTextLayout(&u, &f, 4000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() { m.widthIncludingTrailingWhitespace } else { 0.0 }
        }
    }

    fn bitmap_de_wic(&self, fuente: &IWICBitmapSource) -> Option<ID2D1Bitmap1> {
        unsafe {
            let conv = self.wic.CreateFormatConverter().ok()?;
            conv.Initialize(fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            self.ctx.CreateBitmapFromWicBitmap(&conv, None).ok()
        }
    }

    /// Icono de una app: un PNG (las de la Tienda) o el HICON de un exe/acceso directo.
    /// Se guarda en memoria de vídeo la primera vez; las siguientes es gratis.
    pub fn icono(&self, clave: &str, cargar_hicon: impl FnOnce() -> isize) -> Option<ID2D1Bitmap1> {
        if let Some(b) = self.imagenes.borrow().get(clave) { return b.clone(); }
        let b = unsafe {
            if clave.to_lowercase().ends_with(".png") {
                self.wic
                    .CreateDecoderFromFilename(&HSTRING::from(clave), None, GENERIC_READ_ACCESS, WICDecodeMetadataCacheOnDemand)
                    .ok()
                    .and_then(|d| d.GetFrame(0).ok())
                    .and_then(|fr| self.bitmap_de_wic(&fr.cast().ok()?))
            } else {
                let h = cargar_hicon();
                if h == 0 { None } else {
                    self.wic.CreateBitmapFromHICON(HICON(h as *mut _)).ok().and_then(|b| self.bitmap_de_wic(&b.cast().ok()?))
                }
            }
        };
        self.imagenes.borrow_mut().insert(clave.to_string(), b.clone());
        b
    }

    pub fn imagen(&self, b: &ID2D1Bitmap1, r: D2D_RECT_F, opacidad: f32) {
        unsafe {
            self.ctx.DrawBitmap(b, Some(&r), opacidad, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
    }
}

const GENERIC_READ_ACCESS: windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS = windows::Win32::Foundation::GENERIC_READ;

#[allow(dead_code)]
pub fn rect_win(r: &RECT) -> D2D_RECT_F { D2D_RECT_F { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 } }

#[allow(dead_code)]
fn _sin_usar(_: PCWSTR) {}

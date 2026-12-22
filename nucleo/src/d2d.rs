//! Motor de pintado moderno: Direct2D + DirectWrite sobre DirectComposition.
//!
//! Lo que GDI no puede: bordes suaves (antialias), texto ClearType bien mezclado sobre
//! transparencia, iconos escalados con buena calidad y ventanas con el cristal de Windows 11
//! (acrílico) detrás. La ventana no tiene mapa de bits propio (WS_EX_NOREDIRECTIONBITMAP): lo que se
//! pinta va a una cadena de intercambio con alfa que DWM compone encima del cristal.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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
/// Solo prepara la ventana: el acrílico se pone al enseñarla y se quita al esconderla
/// (`acento_acrilico`). Con él puesto, Windows dibuja el cristal aunque la ventana esté oculta y
/// tras arrancar quedaba un cuadro translúcido en la esquina de la pantalla.
pub fn cristal(hwnd: HWND, oscuro: bool) {
    unsafe {
        let osc: i32 = oscuro as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &osc as *const _ as _, 4);
        let esquina = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &esquina as *const _ as _, 4);
    }
}

/// DWMWA_SYSTEMBACKDROP_TYPE no pinta nada en una ventana WS_POPUP sin marco; el «accent» de la
/// ventana (lo que usan las barras y menús de terceros) sí da el acrílico de verdad.
/// `tinte` en 0xAABBGGRR: el color y la opacidad del velo sobre el difuminado; `None` lo quita.
pub fn acento_acrilico(hwnd: HWND, tinte: Option<u32>) {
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
        let mut a = Acento { estado: if tinte.is_some() { 4 } else { 0 }, banderas: 2, color: tinte.unwrap_or(0), animacion: 0 };
        let mut d = Datos { atributo: 19 /* WCA_ACCENT_POLICY */, datos: &mut a as *mut _ as _, tam: std::mem::size_of::<Acento>() };
        f(hwnd, &mut d);
    }
}

/// Lo que comparten todas las ventanas de un proceso: un solo dispositivo de gráficos (Direct3D,
/// Direct2D, DirectComposition), las fuentes y los iconos ya subidos a la GPU. Cada ventana nueva
/// solo añade su cadena de intercambio, unos pocos MB, en vez de otro dispositivo entero (~40 MB).
pub struct Motor {
    d3d: ID3D11Device,
    fabrica_dxgi: IDXGIFactory2,
    ctx: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    pincel: ID2D1SolidColorBrush,
    formatos: RefCell<HashMap<(u32, u32, u8), IDWriteTextFormat>>,
    imagenes: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
    medidos: RefCell<HashMap<u64, f32>>,
    /// Iconos de línea ya convertidos en geometría, por su nombre.
    trazos: RefCell<HashMap<&'static str, Option<(ID2D1PathGeometry, ID2D1StrokeStyle)>>>,
    /// Fuentes que no están instaladas en Windows (la Nunito de la isla), por nombre.
    fuentes: RefCell<HashMap<String, IDWriteFontCollection>>,
    /// Para preparar imágenes sueltas (texto que luego se desenfoca) y los efectos de desenfoque y opacidad.
    aparte: RefCell<Option<(ID2D1DeviceContext, ID2D1Effect, ID2D1Effect)>>,
    /// Textos con emojis ya pintados, para moverlos y escalarlos sin repetir el trabajo.
    emojis: RefCell<HashMap<u64, ID2D1Bitmap1>>,
}

thread_local! {
    static MOTOR: RefCell<Option<Rc<Motor>>> = const { RefCell::new(None) };
}

impl Motor {
    /// El motor del hilo de ventanas; se crea la primera vez que se pide.
    pub fn del_hilo() -> Result<Rc<Motor>> {
        if let Some(m) = MOTOR.with(|c| c.borrow().clone()) { return Ok(m); }
        let m = Rc::new(Motor::crear()?);
        MOTOR.with(|c| *c.borrow_mut() = Some(m.clone()));
        Ok(m)
    }

    fn crear() -> Result<Motor> {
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
            let opciones = D2D1_FACTORY_OPTIONS::default();
            let f2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opciones))?;
            let dev2d = f2d.CreateDevice(&dxgi_dev)?;
            let ctx = dev2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let pincel = ctx.CreateSolidColorBrush(&Color(1.0, 1.0, 1.0, 1.0).d2d(), None)?;
            Ok(Motor { d3d, fabrica_dxgi, ctx, dcomp, dwrite, wic, pincel, formatos: RefCell::new(HashMap::new()), imagenes: RefCell::new(HashMap::new()), medidos: RefCell::new(HashMap::new()), trazos: RefCell::new(HashMap::new()), fuentes: RefCell::new(HashMap::new()), aparte: RefCell::new(None), emojis: RefCell::new(HashMap::new()) })
        }
    }
}

/// Una ventana donde pintar, sobre el motor compartido del hilo.
pub struct Lienzo {
    m: Rc<Motor>,
    cadena: IDXGISwapChain1,
    _destino: IDCompositionTarget,
    _visual: IDCompositionVisual,
    objetivo: RefCell<Option<ID2D1Bitmap1>>,
    /// Escala de la pantalla (1.0 = 96 ppp, 1.25 = 125 %). Se pinta en píxeles lógicos y Direct2D
    /// lo lleva a píxeles reales, así el texto sale nítido en cualquier monitor.
    pub escala: std::cell::Cell<f32>,
    /// «Tamaño del texto» de Ajustes: se aplica a las letras, no a los iconos.
    pub aumento: std::cell::Cell<f32>,
    /// Texto en movimiento: sin ajustar a píxeles enteros, que en marcha se ve como un temblor.
    pub suelto: std::cell::Cell<bool>,
    zoom: std::cell::Cell<Matrix3x2>,
    #[allow(dead_code)]
    pub ancho: u32,
    #[allow(dead_code)]
    pub alto: u32,
}

/// Para probarlo sin tocar la gráfica: la orden «isla gpu» lo pone a true.
pub static GRAFICA_PERDIDA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FALLOS_SEGUIDOS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// (0x8899000C es D2DERR_RECREATE_TARGET.) Si la gráfica se reinicia, cambia de controlador o se pierde al apagar un monitor, nada de lo creado
/// vuelve a dibujar: la isla y la barra se quedaban invisibles. Se sale limpio y Nega lanza otro al momento
/// (código 0: no cuenta como caída). Un error distinto que no cesa sí cuenta.
fn vigilar_grafica(error: Option<windows::core::HRESULT>) {
    use std::sync::atomic::Ordering::Relaxed;
    let perdida = GRAFICA_PERDIDA.load(Relaxed)
        || error.map_or(false, |e| [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DEVICE_HUNG, windows::core::HRESULT(0x8899000Cu32 as i32)].contains(&e));
    if perdida { println!("grafica perdida {error:?}"); std::process::exit(0); }
    if error.is_none() { FALLOS_SEGUIDOS.store(0, Relaxed); }
    else if FALLOS_SEGUIDOS.fetch_add(1, Relaxed) > 120 { println!("grafica sin respuesta {error:?}"); std::process::exit(1); }
}

impl Lienzo {
    pub fn nuevo(hwnd: HWND, ancho: u32, alto: u32) -> Result<Lienzo> {
        let m = Motor::del_hilo()?;
        unsafe {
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
            let cadena = m.fabrica_dxgi.CreateSwapChainForComposition(&m.d3d, &desc, None)?;
            let destino = m.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = m.dcomp.CreateVisual()?;
            visual.SetContent(&cadena)?;
            destino.SetRoot(&visual)?;
            m.dcomp.Commit()?;
            let l = Lienzo { m, cadena, _destino: destino, _visual: visual, objetivo: RefCell::new(None), escala: std::cell::Cell::new(1.0), aumento: std::cell::Cell::new(1.0), suelto: std::cell::Cell::new(false), zoom: std::cell::Cell::new(Matrix3x2::identity()), ancho, alto };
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
            *self.objetivo.borrow_mut() = Some(self.m.ctx.CreateBitmapFromDxgiSurface(&sup, Some(&props))?);
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn redimensionar(&mut self, ancho: u32, alto: u32) -> Result<()> {
        if ancho == self.ancho && alto == self.alto { return Ok(()); }
        unsafe {
            self.m.ctx.SetTarget(None);
            *self.objetivo.borrow_mut() = None;
            self.cadena.ResizeBuffers(0, ancho.max(1), alto.max(1), DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.ancho = ancho;
        self.alto = alto;
        self.atar()
    }

    /// Pinta un fotograma: borra a transparente, llama a `f` y lo presenta.
    pub fn fotograma(&self, f: impl FnOnce(&Lienzo)) {
        unsafe {
            if let Some(o) = self.objetivo.borrow().as_ref() { self.m.ctx.SetTarget(o); }
            let ppp = 96.0 * self.escala.get();
            self.m.ctx.SetDpi(ppp, ppp);
            self.m.ctx.BeginDraw();
            self.m.ctx.SetTransform(&Matrix3x2::identity());
            self.m.ctx.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            f(self);
            let fin = self.m.ctx.EndDraw(None, None);
            let pres = self.cadena.Present(*PRESENTAR, DXGI_PRESENT(0)).ok();
            vigilar_grafica(fin.err().or(pres.err()).map(|e| e.code()));
            let _ = self.m.dcomp.Commit();
        }
    }

    fn pincel(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.m.pincel.SetColor(&c.d2d()); }
        &self.m.pincel
    }

    pub fn desplazar(&self, dx: f32, dy: f32) {
        unsafe { self.m.ctx.SetTransform(&(Matrix3x2::translation(dx, dy) * self.zoom.get())); }
    }

    /// Todo lo que venga después sale a escala `k` desde el punto (cx, cy) de la ventana; 1.0 lo quita.
    /// Hay que llamar a `desplazar` a continuación para que se aplique.
    pub fn agrandar(&self, k: f32, cx: f32, cy: f32) {
        self.zoom.set(Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx * (1.0 - k), M32: cy * (1.0 - k) });
    }

    pub fn recortar(&self, r: D2D_RECT_F) { unsafe { self.m.ctx.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED); } }
    pub fn fin_recorte(&self) { unsafe { self.m.ctx.PopAxisAlignedClip(); } }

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
            self.m.ctx.PushLayer(&p, None);
        }
    }
    pub fn fin_capa(&self) { unsafe { self.m.ctx.PopLayer(); } }

    /// Como `capa`, pero dentro de `r` y desvaneciéndose en los dos bordes (arriba y abajo, o izquierda y derecha).
    pub fn capa_desvanecida(&self, r: D2D_RECT_F, vertical: bool, antes: f32, despues: f32, opacidad: f32) {
        let largo = (if vertical { r.bottom - r.top } else { r.right - r.left }).max(1.0);
        let c = |a: f32| Color(1.0, 1.0, 1.0, a);
        let (a, b) = ((antes / largo).clamp(0.0, 0.5), 1.0 - (despues / largo).clamp(0.0, 0.5));
        unsafe {
            let pincel = self.paradas(&[(0.0, c(if antes > 0.0 { 0.0 } else { 1.0 })), (a, c(1.0)), (b, c(1.0)), (1.0, c(if despues > 0.0 { 0.0 } else { 1.0 }))]).and_then(|col| {
                let fin = if vertical { Vector2 { X: r.left, Y: r.bottom } } else { Vector2 { X: r.right, Y: r.top } };
                let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.left, Y: r.top }, endPoint: fin };
                self.m.ctx.CreateLinearGradientBrush(&p, None, &col).ok()?.cast::<ID2D1Brush>().ok()
            });
            let mut p = D2D1_LAYER_PARAMETERS1 {
                contentBounds: r,
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacidad.clamp(0.0, 1.0),
                opacityBrush: std::mem::ManuallyDrop::new(pincel),
                ..Default::default()
            };
            self.m.ctx.PushLayer(&p, None);
            std::mem::ManuallyDrop::drop(&mut p.opacityBrush);
        }
    }

    /// Lo que pinte `f` sale a escala `k` desde (cx, cy), sobre lo que ya hubiera de escala y desplazamiento.
    pub fn escalado(&self, k: f32, cx: f32, cy: f32, f: impl FnOnce()) {
        let mut antes = Matrix3x2::identity();
        unsafe {
            self.m.ctx.GetTransform(&mut antes);
            self.m.ctx.SetTransform(&(Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx * (1.0 - k), M32: cy * (1.0 - k) } * antes));
        }
        f();
        unsafe { self.m.ctx.SetTransform(&antes); }
    }

    fn aparte(&self) -> Option<(ID2D1DeviceContext, ID2D1Effect, ID2D1Effect)> {
        let mut a = self.m.aparte.borrow_mut();
        if a.is_none() {
            unsafe {
                let c = self.m.ctx.GetDevice().ok()?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()?;
                c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                *a = Some((c, self.m.ctx.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?, self.m.ctx.CreateEffect(&CLSID_D2D1Opacity).ok()?));
            }
        }
        a.clone()
    }

    /// Textos (texto, x, y, alto, tamaño, grosor) ya pintados en una imagen, para desenfocarla sin repetir el trabajo.
    pub fn mancha_texto(&self, fuente: &str, piezas: &[(&str, f32, f32, f32, f32, u32)], color: Color, w: f32, h: f32) -> Option<ID2D1Bitmap1> {
        let (c, ..) = self.aparte()?;
        let (e, ppp) = (self.escala.get(), 96.0 * self.escala.get());
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: ppp, dpiY: ppp, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default()
            };
            let b = c.CreateBitmap(D2D_SIZE_U { width: ((w * e).ceil() as u32).clamp(1, 4096), height: ((h * e).ceil() as u32).clamp(1, 4096) }, None, 0, &props).ok()?;
            let pincel = c.CreateSolidColorBrush(&color.d2d(), None).ok()?;
            c.SetTarget(&b);
            c.SetDpi(ppp, ppp);
            c.BeginDraw();
            c.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            for (t, x, y, alto, tam, peso) in piezas {
                let Some(f) = self.formato(fuente, self.tam(fuente, *tam), *peso, Alinear::Izq) else { continue };
                let u: Vec<u16> = t.encode_utf16().collect();
                c.DrawText(&u, &f, &D2D_RECT_F { left: *x, top: *y, right: 4000.0, bottom: y + alto }, &pincel, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP, DWRITE_MEASURING_MODE_NATURAL);
            }
            let ok = c.EndDraw(None, None).is_ok();
            c.SetTarget(None);
            ok.then_some(b)
        }
    }

    /// Una imagen de `mancha_texto` en (x, y), desenfocada `radio` píxeles y con esa opacidad.
    pub fn pintar_mancha(&self, b: &ID2D1Bitmap1, x: f32, y: f32, radio: f32, opacidad: f32) {
        if opacidad <= 0.003 { return; }
        let Some((_, borra, opaca)) = self.aparte() else { return };
        unsafe {
            borra.SetInput(0, b, true);
            let _ = borra.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &radio.max(0.0).to_ne_bytes());
            let Ok(sale) = borra.GetOutput() else { return };
            opaca.SetInput(0, &sale, true);
            let _ = opaca.SetValue(D2D1_OPACITY_PROP_OPACITY.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &opacidad.clamp(0.0, 1.0).to_ne_bytes());
            let Ok(img) = opaca.GetOutput() else { return };
            self.m.ctx.DrawImage(&img, Some(&Vector2 { X: x, Y: y }), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        }
    }

    pub fn caja(&self, r: D2D_RECT_F, radio: f32, relleno: Color) {
        if relleno.3 <= 0.0 { return; }
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        unsafe { self.m.ctx.FillRoundedRectangle(&rr, self.pincel(relleno)); }
    }

    pub fn borde(&self, r: D2D_RECT_F, radio: f32, color: Color, grosor: f32) {
        let m = grosor / 2.0;
        let r = D2D_RECT_F { left: r.left + m, top: r.top + m, right: r.right - m, bottom: r.bottom - m };
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        unsafe { self.m.ctx.DrawRoundedRectangle(&rr, self.pincel(color), grosor, None); }
    }

    pub fn circulo(&self, cx: f32, cy: f32, radio: f32, relleno: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: radio, radiusY: radio };
        unsafe { self.m.ctx.FillEllipse(&e, self.pincel(relleno)); }
    }

    /// Contorno cerrado que une los puntos (iconos dibujados a mano, como las estrellas de la IA).
    pub fn poligono(&self, puntos: &[(f32, f32)], color: Color, grosor: f32) {
        if puntos.len() < 2 { return; }
        unsafe {
            let Ok(f) = self.m.ctx.GetFactory() else { return };
            let Ok(geo) = f.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(Vector2 { X: puntos[0].0, Y: puntos[0].1 }, D2D1_FIGURE_BEGIN_HOLLOW);
            for &(x, y) in &puntos[1..] { sink.AddLine(Vector2 { X: x, Y: y }); }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() { return; }
            let props = D2D1_STROKE_STYLE_PROPERTIES { lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() };
            let estilo = f.CreateStrokeStyle(&props, None).ok();
            self.m.ctx.DrawGeometry(&geo, self.pincel(color), grosor, estilo.as_ref());
        }
    }

    /// Polígono relleno (triángulos de play/prev/next).
    pub fn triangulo(&self, puntos: &[(f32, f32)], color: Color) {
        if puntos.len() < 3 { return; }
        unsafe {
            let Ok(f) = self.m.ctx.GetFactory() else { return };
            let Ok(geo) = f.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(Vector2 { X: puntos[0].0, Y: puntos[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
            for &(x, y) in &puntos[1..] { sink.AddLine(Vector2 { X: x, Y: y }); }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() { self.m.ctx.FillGeometry(&geo, self.pincel(color), None); }
        }
    }

    pub fn linea(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, grosor: f32) {
        unsafe { self.m.ctx.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 }, self.pincel(color), grosor, None); }
    }

    fn formato(&self, fuente: &str, tam: f32, peso: u32, alinear: Alinear) -> Option<IDWriteTextFormat> {
        let extra = if fuente.starts_with("Segoe Fluent") { 100000 } else if fuente.starts_with("Segoe UI") { 0 } else { 200000 + fuente.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 100000 * 1000 };
        let clave = ((tam * 10.0) as u32, peso + extra, alinear as u8);
        if let Some(f) = self.m.formatos.borrow().get(&clave) { return Some(f.clone()); }
        let f = unsafe {
            let col = self.m.fuentes.borrow().get(fuente).cloned();
            self.m.dwrite.CreateTextFormat(&HSTRING::from(fuente), col.as_ref(), DWRITE_FONT_WEIGHT(peso as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, tam, w!("es-es")).ok()?
        };
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetTextAlignment(match alinear { Alinear::Izq => DWRITE_TEXT_ALIGNMENT_LEADING, Alinear::Centro => DWRITE_TEXT_ALIGNMENT_CENTER, Alinear::Der => DWRITE_TEXT_ALIGNMENT_TRAILING });
            // «…» al final si no cabe
            let signo = HSTRING::from("…");
            if let Ok(fondo) = self.m.dwrite.CreateEllipsisTrimmingSign(&f) {
                let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = f.SetTrimming(&t, &fondo);
            }
            let _ = signo;
        }
        self.m.formatos.borrow_mut().insert(clave, f.clone());
        Some(f)
    }

    /// Texto en una línea, centrado en vertical dentro de `r`.
    pub fn texto(&self, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) {
        self.texto_fuente("Segoe UI Variable Text", s, r, tam, peso, color, alinear);
    }

    /// Un símbolo de la fuente de iconos de Windows 11 (Segoe Fluent Icons).
    /// Icono de línea de 24×24 (los mismos de la isla HTML), centrado en `r` con `lado` píxeles.
    pub fn icono_linea(&self, nombre: &'static str, r: D2D_RECT_F, lado: f32, color: Color, grosor: f32) {
        let mut mapa = self.m.trazos.borrow_mut();
        let Some((geo, estilo)) = mapa.entry(nombre).or_insert_with(|| {
            let d = crate::trazos::PESTANAS.iter().find(|x| x.0 == nombre)?.1;
            unsafe { self.geometria(&crate::trazos::partes(d)).ok() }
        }) else { return };
        let k = lado / 24.0;
        let (ox, oy) = ((r.left + r.right - lado) / 2.0, (r.top + r.bottom - lado) / 2.0);
        unsafe {
            let mut antes = Matrix3x2::identity();
            self.m.ctx.GetTransform(&mut antes);
            self.m.ctx.SetTransform(&(Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: ox, M32: oy } * antes));
            self.m.ctx.DrawGeometry(&*geo, self.pincel(color), grosor, &*estilo);
            self.m.ctx.SetTransform(&antes);
        }
    }

    unsafe fn geometria(&self, pasos: &[crate::trazos::Paso]) -> Result<(ID2D1PathGeometry, ID2D1StrokeStyle)> {
        use crate::trazos::Paso;
        let f = self.m.ctx.GetFactory()?;
        let geo = f.CreatePathGeometry()?;
        let s = geo.Open()?;
        let p = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let (mut abierta, mut ini) = (false, p(0.0, 0.0));
        for q in pasos {
            if !abierta && !matches!(q, Paso::Mueve(..) | Paso::Cierra) { s.BeginFigure(ini, D2D1_FIGURE_BEGIN_HOLLOW); abierta = true; }
            match *q {
                Paso::Mueve(x, y) => { if abierta { s.EndFigure(D2D1_FIGURE_END_OPEN); } ini = p(x, y); s.BeginFigure(ini, D2D1_FIGURE_BEGIN_HOLLOW); abierta = true; }
                Paso::Linea(x, y) => s.AddLine(p(x, y)),
                Paso::Curva(a, b, c, d, x, y) => s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(a, b), point2: p(c, d), point3: p(x, y) }),
                Paso::Arco(rx, ry, g, grande, horario, x, y) => s.AddArc(&D2D1_ARC_SEGMENT {
                    point: p(x, y), size: D2D_SIZE_F { width: rx, height: ry }, rotationAngle: g,
                    sweepDirection: if horario { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: if grande { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                }),
                Paso::Cierra => if abierta { s.EndFigure(D2D1_FIGURE_END_CLOSED); abierta = false; },
            }
        }
        if abierta { s.EndFigure(D2D1_FIGURE_END_OPEN); }
        s.Close()?;
        let red = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, ..Default::default() };
        Ok((geo, f.CreateStrokeStyle(&red, None)?))
    }

    /// Un símbolo girado `grados` sobre su centro.
    pub fn simbolo_girado(&self, glifo: char, r: D2D_RECT_F, tam: f32, color: Color, grados: f32) {
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let (sn, cs) = grados.to_radians().sin_cos();
        let mut antes = Matrix3x2::identity();
        unsafe { self.m.ctx.GetTransform(&mut antes); }
        let giro = Matrix3x2 { M11: cs, M12: sn, M21: -sn, M22: cs, M31: cx - cx * cs + cy * sn, M32: cy - cx * sn - cy * cs };
        unsafe { self.m.ctx.SetTransform(&(giro * antes)); }
        self.simbolo(glifo, r, tam, color);
        unsafe { self.m.ctx.SetTransform(&antes); }
    }

    pub fn simbolo(&self, glifo: char, r: D2D_RECT_F, tam: f32, color: Color) {
        self.texto_fuente("Segoe Fluent Icons", &glifo.to_string(), r, tam, 400, color, Alinear::Centro);
    }

    fn texto_fuente(&self, fuente: &str, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) {
        if s.is_empty() || color.3 <= 0.0 { return; }
        let Some(f) = self.formato(fuente, tam, peso, alinear) else { return };
        let u: Vec<u16> = s.encode_utf16().collect();
        // Windows vuelve a dibujar cada emoji a cada tamaño o posición nueva (unos 15 ms) y la isla iba a
        // tirones: se pinta una vez en una imagen y luego solo se mueve y se escala
        if con_emoji(s) && self.pintar_con_emoji(fuente, s, &u, &f, r, tam, peso, color, alinear) { return; }
        unsafe { self.m.ctx.DrawText(&u, &f, &r, self.pincel(color), self.modo_texto(), DWRITE_MEASURING_MODE_NATURAL); }
    }

    fn pintar_con_emoji(&self, fuente: &str, s: &str, u: &[u16], f: &IDWriteTextFormat, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) -> bool {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0.0 || h <= 0.0 { return true; }
        let mut m = Matrix3x2::identity();
        unsafe { self.m.ctx.GetTransform(&mut m); }
        let quieto = !self.suelto.get() && (m.M11 - 1.0).abs() < 1e-4;
        // la imagen mide lo que el texto, no lo que su hueco: así vale aunque el hueco cambie en cada fotograma
        let natural = self.medir_con(fuente, s, tam / self.tam(fuente, 1.0).max(0.01), peso);
        let cabe = natural <= w;
        // si no cabe, los puntos suspensivos dependen del hueco; mientras cambia, se corta por el borde
        let corta = !cabe && self.suelto.get() && (m.M11 - 1.0).abs() < 1e-4;
        let ancho = if cabe || corta { natural.min(2000.0) } else { w };
        let Some(b) = self.imagen_emoji(fuente, u, f, ancho, h, tam, peso, color, if corta { Alinear::Izq } else { alinear }) else { return false };
        let x = r.left + if !cabe { 0.0 } else { match alinear { Alinear::Izq => 0.0, Alinear::Centro => (w - ancho) / 2.0, Alinear::Der => w - ancho } };
        let (mut x, mut y) = (x - AIRE, r.top - AIRE);
        let e = self.escala.get();
        if quieto {
            // en reposo, al píxel justo: queda igual de nítido que el texto normal
            x = ((x + m.M31) * e).round() / e - m.M31;
            y = ((y + m.M32) * e).round() / e - m.M32;
        }
        let q = unsafe { b.GetSize() };
        if corta { self.recortar(r); }
        self.imagen(&b, D2D_RECT_F { left: x, top: y, right: x + q.width, bottom: y + q.height }, color.3);
        if corta { self.fin_recorte(); }
        true
    }

    fn imagen_emoji(&self, fuente: &str, u: &[u16], f: &IDWriteTextFormat, w: f32, h: f32, tam: f32, peso: u32, color: Color, alinear: Alinear) -> Option<ID2D1Bitmap1> {
        let e = self.escala.get();
        let clave = {
            use std::hash::{Hash, Hasher};
            let mut q = std::collections::hash_map::DefaultHasher::new();
            (fuente, u, peso, alinear as u8).hash(&mut q);
            // al medio píxel: las cuentas de la posición varían en la última cifra
            for v in [w * 2.0, h * 2.0, tam * 100.0, e * 100.0, color.0 * 255.0, color.1 * 255.0, color.2 * 255.0] { (v.round() as i32).hash(&mut q); }
            q.finish()
        };
        if let Some(b) = self.m.emojis.borrow().get(&clave) { return Some(b.clone()); }
        let (c, ..) = self.aparte()?;
        let ppp = 96.0 * e;
        let b = unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: ppp, dpiY: ppp, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default()
            };
            let lado = |v: f32| (((v + 2.0 * AIRE) * e).round() as u32).clamp(1, 4096);
            let b = c.CreateBitmap(D2D_SIZE_U { width: lado(w), height: lado(h) }, None, 0, &props).ok()?;
            let pincel = c.CreateSolidColorBrush(&Color(color.0, color.1, color.2, 1.0).d2d(), None).ok()?;
            c.SetTarget(&b);
            c.SetDpi(ppp, ppp);
            c.BeginDraw();
            c.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            c.DrawText(u, f, &D2D_RECT_F { left: AIRE, top: AIRE, right: AIRE + w, bottom: AIRE + h }, &pincel, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
            let ok = c.EndDraw(None, None).is_ok();
            c.SetTarget(None);
            ok.then_some(b)?
        };
        let mut mapa = self.m.emojis.borrow_mut();
        if mapa.len() >= 48 { mapa.clear(); }
        mapa.insert(clave, b.clone());
        Some(b)
    }

    fn modo_texto(&self) -> D2D1_DRAW_TEXT_OPTIONS {
        if self.suelto.get() { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP } else { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT }
    }

    /// Texto de karaoke: encendido hasta `corte` y apagado después, con un borde suave de `suave` píxeles.
    pub fn texto_barrido(&self, fuente: &str, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, apagado: f32, corte: f32, suave: f32) {
        if s.is_empty() || color.3 <= 0.0 { return; }
        let Some(f) = self.formato(fuente, self.tam(fuente, tam), peso, Alinear::Izq) else { return };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Some(col) = self.paradas(&[(0.0, color), (1.0, color.alfa(apagado))]) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: corte - suave, Y: 0.0 }, endPoint: Vector2 { X: corte, Y: 0.0 } };
            if let Ok(b) = self.m.ctx.CreateLinearGradientBrush(&p, None, &col) { self.m.ctx.DrawText(&u, &f, &r, &b, self.modo_texto(), DWRITE_MEASURING_MODE_NATURAL); }
        }
    }

    /// Ancho que ocupa un texto (para el cursor del buscador).
    pub fn medir(&self, s: &str, tam: f32, peso: u32) -> f32 {
        let Some(f) = self.formato("Segoe UI Variable Text", tam, peso, Alinear::Izq) else { return 0.0 };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(lay) = self.m.dwrite.CreateTextLayout(&u, &f, 4000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() { holgura(m.widthIncludingTrailingWhitespace) } else { 0.0 }
        }
    }

    fn bitmap_de_wic(&self, fuente: &IWICBitmapSource) -> Option<ID2D1Bitmap1> {
        unsafe {
            let conv = self.m.wic.CreateFormatConverter().ok()?;
            conv.Initialize(fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            self.m.ctx.CreateBitmapFromWicBitmap(&conv, None).ok()
        }
    }

    /// Icono de una app: un PNG (las de la Tienda) o el HICON de un exe/acceso directo.
    /// Se guarda en memoria de vídeo la primera vez; las siguientes es gratis.
    pub fn icono(&self, clave: &str, cargar_hicon: impl FnOnce() -> isize) -> Option<ID2D1Bitmap1> {
        if let Some(b) = self.m.imagenes.borrow().get(clave) { return b.clone(); }
        let b = unsafe {
            let bajo = clave.to_lowercase();
            if bajo.ends_with(".png") || bajo.ends_with(".jpg") || bajo.ends_with(".jpeg") || bajo.ends_with(".bmp") {
                self.m.wic
                    .CreateDecoderFromFilename(&HSTRING::from(clave), None, GENERIC_READ_ACCESS, WICDecodeMetadataCacheOnDemand)
                    .ok()
                    .and_then(|d| d.GetFrame(0).ok())
                    .and_then(|fr| self.bitmap_de_wic(&fr.cast().ok()?))
            } else {
                let h = cargar_hicon();
                if h == 0 { None } else {
                    self.m.wic.CreateBitmapFromHICON(HICON(h as *mut _)).ok().and_then(|b| self.bitmap_de_wic(&b.cast().ok()?))
                }
            }
        };
        self.m.imagenes.borrow_mut().insert(clave.to_string(), b.clone());
        b
    }

    /// Imagen recortada en círculo (fotos de perfil).
    pub fn imagen_redonda(&self, b: &ID2D1Bitmap1, cx: f32, cy: f32, radio: f32) {
        unsafe {
            let Ok(f) = self.m.ctx.GetFactory() else { return };
            let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: radio, radiusY: radio };
            let Ok(geo) = f.CreateEllipseGeometry(&e) else { return };
            let p = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().unwrap())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                ..Default::default()
            };
            self.m.ctx.PushLayer(&p, None);
            let r = D2D_RECT_F { left: cx - radio, top: cy - radio, right: cx + radio, bottom: cy + radio };
            self.m.ctx.DrawBitmap(b, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            self.m.ctx.PopLayer();
            std::mem::ManuallyDrop::drop(&mut { p }.geometricMask);
        }
    }

    /// Construye una forma con líneas, arcos y curvas (la muesca de la isla, por ejemplo).
    pub fn forma(&self, x0: f32, y0: f32, f: impl FnOnce(&Trazo)) -> Option<ID2D1PathGeometry> {
        unsafe {
            let fab = self.m.ctx.GetFactory().ok()?;
            let geo = fab.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            sink.BeginFigure(Vector2 { X: x0, Y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
            f(&Trazo { s: &sink });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geo)
        }
    }

    pub fn rellenar(&self, g: &ID2D1PathGeometry, c: Color) {
        unsafe { self.m.ctx.FillGeometry(g, self.pincel(c), None); }
    }

    pub fn contorno(&self, g: &ID2D1PathGeometry, c: Color, grosor: f32) {
        unsafe { self.m.ctx.DrawGeometry(g, self.pincel(c), grosor, None); }
    }

    fn paradas(&self, paradas: &[(f32, Color)]) -> Option<ID2D1GradientStopCollection> {
        let v: Vec<D2D1_GRADIENT_STOP> = paradas.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        unsafe { self.m.ctx.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok() }
    }

    /// Rellena la forma con un degradado lineal de (x0,y0) a (x1,y1).
    pub fn rellenar_lineal(&self, g: &ID2D1PathGeometry, x0: f32, y0: f32, x1: f32, y1: f32, paradas: &[(f32, Color)]) {
        unsafe {
            let Some(col) = self.paradas(paradas) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: x0, Y: y0 }, endPoint: Vector2 { X: x1, Y: y1 } };
            if let Ok(b) = self.m.ctx.CreateLinearGradientBrush(&p, None, &col) { self.m.ctx.FillGeometry(g, &b, None); }
        }
    }

    /// Un resplandor redondo: `color` en el centro y nada en el borde.
    pub fn halo(&self, cx: f32, cy: f32, radio: f32, color: Color) {
        if radio <= 0.0 || color.3 <= 0.003 { return; }
        unsafe {
            let Some(col) = self.paradas(&[(0.0, color), (1.0, Color(color.0, color.1, color.2, 0.0))]) else { return };
            let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: cx, Y: cy }, gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: radio, radiusY: radio };
            if let Ok(b) = self.m.ctx.CreateRadialGradientBrush(&p, None, &col) { self.m.ctx.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: radio, radiusY: radio }, &b); }
        }
    }

    /// Rellena la forma con un degradado radial (un «resplandor» de color centrado en cx,cy).
    pub fn rellenar_radial(&self, g: &ID2D1PathGeometry, cx: f32, cy: f32, rx: f32, ry: f32, paradas: &[(f32, Color)]) {
        unsafe {
            let Some(col) = self.paradas(paradas) else { return };
            let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: cx, Y: cy }, gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: rx, radiusY: ry };
            if let Ok(b) = self.m.ctx.CreateRadialGradientBrush(&p, None, &col) { self.m.ctx.FillGeometry(g, &b, None); }
        }
    }

    /// Contorno de la forma con un degradado radial (el reflejo del cristal que sigue al ratón).
    pub fn contorno_radial(&self, g: &ID2D1PathGeometry, cx: f32, cy: f32, radio: f32, paradas: &[(f32, Color)], grosor: f32) {
        unsafe {
            let Some(col) = self.paradas(paradas) else { return };
            let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: cx, Y: cy }, gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 }, radiusX: radio, radiusY: radio };
            if let Ok(b) = self.m.ctx.CreateRadialGradientBrush(&p, None, &col) { self.m.ctx.DrawGeometry(g, &b, grosor, None); }
        }
    }

    /// Todo lo que se pinte hasta `fin_capa` queda recortado por la forma y con esa opacidad.
    pub fn capa_forma(&self, g: &ID2D1PathGeometry, opacidad: f32) {
        unsafe {
            let p = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                geometricMask: std::mem::ManuallyDrop::new(g.cast().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacidad.clamp(0.0, 1.0),
                ..Default::default()
            };
            self.m.ctx.PushLayer(&p, None);
            std::mem::ManuallyDrop::drop(&mut { p }.geometricMask);
        }
    }

    /// Texto con otra fuente (la isla usa la que el usuario elige).
    pub fn texto_con(&self, fuente: &str, s: &str, r: D2D_RECT_F, tam: f32, peso: u32, color: Color, alinear: Alinear) {
        self.texto_fuente(fuente, s, r, self.tam(fuente, tam), peso, color, alinear);
    }
    fn tam(&self, fuente: &str, tam: f32) -> f32 { if fuente.starts_with("Segoe Fluent") { tam } else { tam * self.aumento.get() } }

    pub fn medir_con(&self, fuente: &str, s: &str, tam: f32, peso: u32) -> f32 {
        // se pregunta lo mismo en cada fotograma: medir de verdad una sola vez
        let clave = {
            use std::hash::{Hash, Hasher};
            let mut q = std::collections::hash_map::DefaultHasher::new();
            (fuente, s, self.tam(fuente, tam).to_bits(), peso).hash(&mut q);
            q.finish()
        };
        if let Some(v) = self.m.medidos.borrow().get(&clave) { return *v; }
        let Some(f) = self.formato(fuente, self.tam(fuente, tam), peso, Alinear::Izq) else { return 0.0 };
        let u: Vec<u16> = s.encode_utf16().collect();
        let v = unsafe {
            let Ok(lay) = self.m.dwrite.CreateTextLayout(&u, &f, 4000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() { holgura(m.widthIncludingTrailingWhitespace) } else { return 0.0 }
        };
        let mut mapa = self.m.medidos.borrow_mut();
        if mapa.len() > 3000 { mapa.clear(); }
        mapa.insert(clave, v);
        v
    }

    /// Imagen desde bytes en memoria (carátulas e iconos que da el servidor), guardada con su clave.
    pub fn imagen_de_bytes(&self, clave: &str, datos: &[u8]) -> Option<ID2D1Bitmap1> {
        if let Some(b) = self.m.imagenes.borrow().get(clave) { return b.clone(); }
        let b = unsafe {
            (|| {
                let st = self.m.wic.CreateStream().ok()?;
                st.InitializeFromMemory(datos).ok()?;
                let dec = self.m.wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
                let fr = dec.GetFrame(0).ok()?;
                self.bitmap_de_wic(&fr.cast().ok()?)
            })()
        };
        self.m.imagenes.borrow_mut().insert(clave.to_string(), b.clone());
        b
    }

    /// Imagen desde píxeles BGRA ya preparados (el fondo de la carátula), guardada con su clave.
    pub fn imagen_de_pixeles(&self, clave: &str, lado: u32, px: &[u8]) {
        if px.len() != (lado * lado * 4) as usize { return; }
        let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let b = unsafe { self.m.ctx.CreateBitmap(D2D_SIZE_U { width: lado, height: lado }, Some(px.as_ptr() as *const _), lado * 4, &props).ok() };
        self.m.imagenes.borrow_mut().insert(clave.to_string(), b);
    }

    /// Rellena la forma con una imagen cuadrada que cubre `r` entero, sin deformarla y centrada.
    pub fn rellenar_imagen(&self, g: &ID2D1PathGeometry, b: &ID2D1Bitmap1, r: D2D_RECT_F, opacidad: f32) {
        unsafe {
            let k = (r.right - r.left).max(r.bottom - r.top) / b.GetSize().width.max(1.0);
            let lado = k * b.GetSize().width;
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: (r.left + r.right - lado) / 2.0, M32: (r.top + r.bottom - lado) / 2.0 };
            let p = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            let q = D2D1_BRUSH_PROPERTIES { opacity: opacidad.clamp(0.0, 1.0), transform: m };
            if let Ok(pincel) = self.m.ctx.CreateBitmapBrush(b, Some(&p), Some(&q)) { self.m.ctx.FillGeometry(g, &pincel, None); }
        }
    }

    /// Registra una fuente desde un archivo .woff2/.ttf en memoria con el nombre de familia `nombre`.
    /// No hace falta instalarla en Windows. Devuelve si se pudo.
    pub fn cargar_fuente(&self, nombre: &str, datos: &[u8]) -> bool {
        if self.m.fuentes.borrow().contains_key(nombre) { return true; }
        self.m.medidos.borrow_mut().clear();
        let r = unsafe {
            (|| -> Result<IDWriteFontCollection> {
                let f5: IDWriteFactory5 = self.m.dwrite.cast()?;
                // .woff2 → fuente normal (DirectWrite sabe desempaquetarla)
                let ttf: Vec<u8> = if datos.starts_with(b"wOF2") || datos.starts_with(b"wOFF") {
                    let tipo = if datos.starts_with(b"wOF2") { DWRITE_CONTAINER_TYPE_WOFF2 } else { DWRITE_CONTAINER_TYPE_WOFF };
                    let st = f5.UnpackFontFile(tipo, datos.as_ptr() as *const _, datos.len() as u32)?;
                    let tam = st.GetFileSize()?;
                    let mut frag: *mut std::ffi::c_void = std::ptr::null_mut();
                    let mut ctx: *mut std::ffi::c_void = std::ptr::null_mut();
                    st.ReadFileFragment(&mut frag, 0, tam, &mut ctx)?;
                    let v = std::slice::from_raw_parts(frag as *const u8, tam as usize).to_vec();
                    st.ReleaseFileFragment(ctx);
                    v
                } else { datos.to_vec() };
                let cargador = f5.CreateInMemoryFontFileLoader()?;
                f5.RegisterFontFileLoader(&cargador)?;
                let archivo = cargador.CreateInMemoryFontFileReference(&f5, ttf.as_ptr() as *const _, ttf.len() as u32, None)?;
                let b = f5.CreateFontSetBuilder()?;
                b.AddFontFile(&archivo)?;
                let set = b.CreateFontSet()?;
                let col = f5.CreateFontCollectionFromFontSet(&set)?;
                Ok(col.cast()?)
            })()
        };
        match r {
            Ok(c) => { self.m.fuentes.borrow_mut().insert(nombre.to_string(), c); self.m.formatos.borrow_mut().clear(); true }
            Err(e) => { eprintln!("fuente {nombre}: {e}"); false }
        }
    }

    pub fn tiene_fuente(&self, nombre: &str) -> bool { self.m.fuentes.borrow().contains_key(nombre) }

    /// Ya hay una imagen guardada con esa clave (aunque sea «no se pudo»).
    pub fn tiene_imagen(&self, clave: &str) -> bool { self.m.imagenes.borrow().contains_key(clave) }
    /// Suelta de memoria las imágenes cuya clave cumpla `f` (carátulas viejas, miniaturas…).
    pub fn olvidar(&self, f: impl Fn(&str) -> bool) { self.m.imagenes.borrow_mut().retain(|k, _| !f(k)); }
    pub fn imagen_guardada(&self, clave: &str) -> Option<ID2D1Bitmap1> { self.m.imagenes.borrow().get(clave).cloned().flatten() }

    /// Aro (o el trozo `parte`, de 0 a 1, empezando arriba) con las puntas redondas.
    pub fn anillo(&self, cx: f32, cy: f32, r: f32, parte: f32, color: Color, grosor: f32) {
        if parte <= 0.001 { return; }
        unsafe {
            if parte >= 0.999 { return self.m.ctx.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, self.pincel(color), grosor, None); }
            let a = (parte * 360.0 - 90.0).to_radians();
            use crate::trazos::Paso;
            let Ok((g, e)) = self.geometria(&[Paso::Mueve(cx, cy - r), Paso::Arco(r, r, 0.0, parte > 0.5, true, cx + r * a.cos(), cy + r * a.sin())]) else { return };
            self.m.ctx.DrawGeometry(&g, self.pincel(color), grosor, &e);
        }
    }

    /// Dibuja `f` girado sobre un punto.
    pub fn girado(&self, cx: f32, cy: f32, grados: f32, f: impl FnOnce()) {
        let (sn, cs) = grados.to_radians().sin_cos();
        let mut antes = Matrix3x2::identity();
        let giro = Matrix3x2 { M11: cs, M12: sn, M21: -sn, M22: cs, M31: cx - cx * cs + cy * sn, M32: cy - cx * sn - cy * cs };
        unsafe { self.m.ctx.GetTransform(&mut antes); self.m.ctx.SetTransform(&(giro * antes)); }
        f();
        unsafe { self.m.ctx.SetTransform(&antes); }
    }

    /// Imagen puesta en `destino` y recortada a una caja de esquinas redondas.
    pub fn imagen_en_caja(&self, b: &ID2D1Bitmap1, caja: D2D_RECT_F, radio: f32, destino: D2D_RECT_F, opacidad: f32) {
        let Some(g) = (unsafe { self.m.ctx.GetFactory().and_then(|f| f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: caja, radiusX: radio, radiusY: radio })) }).ok() else { return };
        unsafe {
            let p = D2D1_LAYER_PARAMETERS1 {
                contentBounds: caja,
                geometricMask: std::mem::ManuallyDrop::new(g.cast().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                ..Default::default()
            };
            self.m.ctx.PushLayer(&p, None);
            self.imagen(b, destino, opacidad);
            self.m.ctx.PopLayer();
            std::mem::ManuallyDrop::drop(&mut { p }.geometricMask);
        }
    }

    pub fn imagen(&self, b: &ID2D1Bitmap1, r: D2D_RECT_F, opacidad: f32) {
        unsafe {
            self.m.ctx.DrawBitmap(b, Some(&r), opacidad, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
    }
}

/// Margen de la imagen de un texto con emojis: algunos asoman un poco de su línea.
const AIRE: f32 = 4.0;
/// ¿Lleva emojis en color? (Los símbolos de Segoe Fluent no cuentan: son letras normales.)
fn con_emoji(s: &str) -> bool { s.chars().any(|c| matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F)) }

/// Un pelo más de lo que mide: con el ancho justo, el redondeo hacía que «APP» saliera «A…».
fn holgura(w: f32) -> f32 { if w > 0.0 { w + 0.75 } else { 0.0 } }

const GENERIC_READ_ACCESS: windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS = windows::Win32::Foundation::GENERIC_READ;

#[allow(dead_code)]
pub fn rect_win(r: &RECT) -> D2D_RECT_F { D2D_RECT_F { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 } }

#[allow(dead_code)]
fn _sin_usar(_: PCWSTR) {}

/// Pasos de una forma: línea, arco circular y curva de Bézier cúbica.
pub struct Trazo<'a> { s: &'a ID2D1GeometrySink }

impl Trazo<'_> {
    pub fn linea(&self, x: f32, y: f32) { unsafe { self.s.AddLine(Vector2 { X: x, Y: y }); } }
    /// Arco de radio `r` hasta (x,y); `horario` marca el sentido.
    pub fn arco(&self, x: f32, y: f32, r: f32, horario: bool) {
        let a = D2D1_ARC_SEGMENT {
            point: Vector2 { X: x, Y: y },
            size: D2D_SIZE_F { width: r, height: r },
            rotationAngle: 0.0,
            sweepDirection: if horario { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        unsafe { self.s.AddArc(&a); }
    }
    pub fn curva(&self, c1: (f32, f32), c2: (f32, f32), p: (f32, f32)) {
        let b = D2D1_BEZIER_SEGMENT { point1: Vector2 { X: c1.0, Y: c1.1 }, point2: Vector2 { X: c2.0, Y: c2.1 }, point3: Vector2 { X: p.0, Y: p.1 } };
        unsafe { self.s.AddBezier(&b); }
    }
}

/// Miniatura de una foto del disco como BMP, con su giro (`giro` lo lee de la cabecera) y como mucho
/// `lado` px de lado: una foto del móvil entera ocuparía 48 MB de memoria de vídeo. Sirve en cualquier hilo.
pub fn miniatura(ruta: &str, lado: u32, giro: impl Fn(&[u8]) -> u16) -> Option<Vec<u8>> {
    miniatura_de(&std::fs::read(ruta).ok()?, lado, giro)
}

/// Lo mismo con la foto ya en memoria.
pub fn miniatura_de(datos: &[u8], lado: u32, giro: impl Fn(&[u8]) -> u16) -> Option<Vec<u8>> {
    let g = giro(datos);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(datos).ok()?;
        let dec = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 { return None; }
        let k = (lado as f32 / w.max(h) as f32).min(1.0);
        let (w, h) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let esc = wic.CreateBitmapScaler().ok()?;
        esc.Initialize(&fr, w, h, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&esc, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        let (w, h) = (w as usize, h as usize);
        let (nw, nh) = if g >= 5 { (h, w) } else { (w, h) };
        // BMP de 24 bits, de abajo arriba y con filas de múltiplo de 4; lo transparente, sobre gris oscuro
        let paso = (nw * 3 + 3) & !3;
        let mut b = Vec::with_capacity(54 + paso * nh);
        b.extend(b"BM");
        for v in [(54 + paso * nh) as u32, 0, 54, 40, nw as u32, nh as u32, 1 | 24 << 16, 0, (paso * nh) as u32, 2835, 2835, 0, 0] { b.extend(v.to_le_bytes()); }
        for y in (0..nh).rev() {
            for x in 0..nw {
                let (sx, sy) = match g { 2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y), 5 => (y, x), 6 => (y, h - 1 - x), 7 => (w - 1 - y, h - 1 - x), 8 => (w - 1 - y, x), _ => (x, y) };
                let i = (sy * w + sx) * 4;
                let a = px[i + 3] as u32;
                for c in 0..3 { b.push(((px[i + c] as u32 * a + 38 * (255 - a)) / 255) as u8); }
            }
            b.resize(b.len() + paso - nw * 3, 0);
        }
        Some(b)
    }
}

/// Lado de la imagen de fondo que saca `fondo_arte`.
pub const LADO_FONDO: u32 = 320;

/// El fondo de la isla con la paleta puesta: el color principal de la carátula, fundido, con los demás
/// como matices y sin que se reconozca la imagen. Es el mismo color de la barra y los botones. Solo se va a
/// negro si la carátula es negra. Se prepara una
/// vez por canción, fuera del hilo que pinta.
pub fn fondo_arte(datos: &[u8]) -> Option<Vec<u8>> {
    const N: usize = LADO_FONDO as usize;
    let mut px = vec![0u8; N * N * 4];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(datos).ok()?;
        let fr = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        // el cuadrado del centro (las de vídeo vienen apaisadas)
        let (mut w, mut h) = (0u32, 0u32);
        fr.GetSize(&mut w, &mut h).ok()?;
        let q = w.min(h).max(1);
        let rec = wic.CreateBitmapClipper().ok()?;
        rec.Initialize(&fr, &WICRect { X: ((w - q) / 2) as i32, Y: ((h - q) / 2) as i32, Width: q as i32, Height: q as i32 }).ok()?;
        let esc = wic.CreateBitmapScaler().ok()?;
        esc.Initialize(&rec, LADO_FONDO, LADO_FONDO, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&esc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        conv.CopyPixels(std::ptr::null(), LADO_FONDO * 4, &mut px).ok()?;
    }
    let tinte = tinte_arte(datos).map(|c| [c.0, c.1, c.2]);
    Some(fondo_de_pixeles(px, N, tinte))
}

fn fondo_de_pixeles(px: Vec<u8>, n: usize, tinte: Option<[f32; 3]>) -> Vec<u8> {
    let mut a: Vec<[f32; 3]> = px.chunks_exact(4).map(|p| [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0]).collect();
    let luz = |p: &[f32; 3]| p[0] * 0.213 + p[1] * 0.715 + p[2] * 0.072;
    let parte = |f: &dyn Fn(&[f32; 3]) -> bool| a.iter().filter(|p| f(p)).count() as f32 / a.len() as f32;
    let viva = parte(&|p| { let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2])); mx > 0.15 && mx - mn > 0.25 * mx });
    // 1 = carátula de colores, 0 = casi toda negra
    let color = (1.25 - 1.9 * parte(&|p| luz(p) < 0.16)).clamp(0.0, 1.0);
    let principal = tinte.filter(|_| viva > 0.3).unwrap_or_else(|| color_principal(&a));
    let luz_pr = luz(&principal).max(0.02);
    // tres pasadas de media en cada sentido: casi idéntico a un desenfoque gaussiano
    let radio = (n / 8).max(1) as isize;
    let mut b = a.clone();
    for _ in 0..3 {
        for (paso, linea) in [(1usize, n), (n, 1usize)] {
            for l in 0..n {
                let en = |k: isize| l * linea + k.clamp(0, n as isize - 1) as usize * paso;
                let mut s = [0.0f32; 3];
                for k in -radio..=radio { for c in 0..3 { s[c] += a[en(k)][c]; } }
                for k in 0..n as isize {
                    for c in 0..3 { b[en(k)][c] = s[c] / (2 * radio + 1) as f32; s[c] += a[en(k + radio + 1)][c] - a[en(k - radio)][c]; }
                }
            }
            std::mem::swap(&mut a, &mut b);
        }
    }
    let mut luces: Vec<f32> = a.iter().step_by(17).map(luz).collect();
    luces.sort_by(|x, y| x.total_cmp(y));
    let (bajo, alto) = (luces[luces.len() / 10], luces[luces.len() * 19 / 20]);
    // en una de colores el color llega a toda la isla; en una negra solo asoma en lo más claro
    let techo = (0.21 + 0.04 * color) * (alto / 0.5).sqrt().clamp(0.0, 1.0);
    let suelo = 0.12 + 0.33 * color;
    for p in &mut a {
        let l = luz(p);
        let k = 0.55 * ((l / luz_pr).min(1.5) * (1.0 - color) + (alto / luz_pr).min(1.0) * color);
        for c in 0..3 { p[c] = p[c] * 0.45 + principal[c] * k; }
        let g = luz(p);
        for c in p.iter_mut() { *c = (g + (*c - g) * 1.9).clamp(0.0, 1.0); }
        let t = (1.0 - (alto - l) / (alto - bajo).max(0.22)).clamp(0.0, 1.0).powf(1.4);
        let brillo = techo * (suelo + (1.0 - suelo) * t) / luz(p).max(0.03);
        // un rojo o un azul puros tienen poca luz: sin este tope saldrían encendidos
        let brillo = brillo.min((0.36 + 0.10 * color) / p[0].max(p[1]).max(p[2]).max(0.01));
        for c in p.iter_mut() { *c *= brillo; }
    }
    let mut azar = 0x9E37_79B9u32;
    a.iter().flat_map(|p| {
        // un grano invisible para que el degradado no haga escalones
        azar ^= azar << 13; azar ^= azar >> 17; azar ^= azar << 5;
        let grano = (azar & 0xFFFF) as f32 / 65535.0;
        let v = |c: f32| (c * 255.0 + grano).min(255.0) as u8;
        [v(p[2]), v(p[1]), v(p[0]), 255]
    }).collect()
}

/// El color que más pesa en la carátula. Los vivos cuentan más, pero si casi todo es gris, gana el gris.
fn color_principal(a: &[[f32; 3]]) -> [f32; 3] {
    let mut cajas = vec![[0.0f32; 4]; 216];
    for p in a.iter().step_by(7) {
        let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        let peso = mx * (0.10 + ((mx - mn) / mx.max(1e-6)).powf(1.35));
        let q = |c: f32| (c * 6.0).clamp(0.0, 5.0) as usize;
        let e = &mut cajas[q(p[0]) * 36 + q(p[1]) * 6 + q(p[2])];
        for c in 0..3 { e[c] += p[c] * peso; }
        e[3] += peso;
    }
    let m = cajas.iter().max_by(|x, y| x[3].total_cmp(&y[3])).copied().unwrap_or_default();
    let w = m[3].max(1e-6);
    [m[0] / w, m[1] / w, m[2] / w]
}

#[cfg(test)]
mod pruebas_fondo {
    use super::*;

    #[test]
    fn distingue_los_emojis_de_los_simbolos() {
        assert!(con_emoji("Marta \u{1F410}") && con_emoji("\u{2764}\u{FE0F}") && con_emoji("\u{1F1EA}\u{1F1F8}"));
        assert!(!con_emoji("Hola, ¿qué tal? «ñ» …") && !con_emoji("\u{E708}") && !con_emoji("\u{200E}a"));
    }

    fn de(c: [u8; 3]) -> [u8; 4] { let v = fondo_de_pixeles([c[2], c[1], c[0], 255].repeat(60 * 60), 60, None); v[v.len() / 2..][..4].try_into().unwrap() }

    #[test]
    fn el_fondo_guarda_el_color_y_nunca_queda_claro() {
        let blanco = de([255, 255, 255]);
        assert!((40..72).contains(&blanco[0]) && blanco[3] == 255, "{blanco:?}");
        let rojo = de([200, 40, 30]);
        assert!((80..125).contains(&rojo[2]) && rojo[1] < 12 && rojo[0] < 12, "{rojo:?}");
        assert!(de([0, 0, 0])[0] <= 1);
    }

    #[test]
    fn una_de_colores_no_se_va_a_negro_y_una_negra_si() {
        // mitad azul y mitad de otro tono; la isla enseña el azul en las dos mitades
        let img = |a: [u8; 3], b: [u8; 3]| (0..3600).flat_map(|i| { let c = if i % 60 < 30 { a } else { b }; [c[2], c[1], c[0], 255] }).collect::<Vec<u8>>();
        let v = fondo_de_pixeles(img([90, 180, 215], [190, 175, 60]), 60, Some([0.4, 0.75, 0.9]));
        assert!(v.chunks_exact(4).all(|p| p[0].max(p[1]) > 25), "sin huecos negros");
        assert!(v[30 * 240] > v[30 * 240 + 2], "la mitad azul sigue azul");
        let v = fondo_de_pixeles(img([0, 0, 0], [8, 8, 8]), 60, Some([0.4, 0.75, 0.9]));
        assert!(v.chunks_exact(4).all(|p| p[0] < 25));
    }

    #[test]
    fn manda_el_color_principal_y_una_gris_se_queda_gris() {
        // tres cuartos azul y uno naranja
        let v: Vec<[f32; 3]> = (0..4000).map(|i| if i % 4 == 0 { [0.9, 0.5, 0.1] } else { [0.1, 0.3, 0.8] }).collect();
        let p = color_principal(&v);
        assert!(p[2] > 0.7 && p[0] < 0.2, "{p:?}");
        // plateada con unas motas de color
        let v: Vec<[f32; 3]> = (0..4000).map(|i| if i % 40 == 0 { [0.1, 0.7, 0.2] } else { [0.6, 0.6, 0.62] }).collect();
        let p = color_principal(&v);
        assert!((p[0] - p[1]).abs() < 0.05, "{p:?}");
    }
}

/// Los dos tonos principales de un icono (para teñir el aviso con los colores de la app), con el
/// mismo método que `iconColors` de la isla HTML: se reduce a 24×24, se agrupan los píxeles con
/// color por tono en 12 cajones y se toma el más fuerte y otro alejado. Sirve en cualquier hilo.
/// Color dominante de una carátula como `tintFrom` de la isla HTML: el color con más peso
/// (saturación^1.35 × brillo) o un gris neutro según la luminancia media. Para el tinte del fondo.
pub fn tinte_arte(datos: &[u8]) -> Option<Color> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(datos).ok()?;
        let dec = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let esc = wic.CreateBitmapScaler().ok()?;
        esc.Initialize(&fr, 24, 24, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&esc, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; 24 * 24 * 4];
        conv.CopyPixels(std::ptr::null(), 24 * 4, &mut px).ok()?;
        let mut cajones: std::collections::HashMap<u32, (f32, f32, f32, f32)> = std::collections::HashMap::new();
        let (mut chrom, mut pix, mut luma) = (0.0f32, 0.0f32, 0.0f32);
        for py in 2..22usize {
            for pxi in 2..22usize {
                let i = (py * 24 + pxi) * 4;
                let (b, g, r, a) = (px[i] as f32, px[i + 1] as f32, px[i + 2] as f32, px[i + 3] as f32);
                if a < 128.0 { continue; }
                let mx = r.max(g).max(b);
                let mn = r.min(g).min(b);
                let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
                pix += 1.0;
                luma += r * 0.299 + g * 0.587 + b * 0.114;
                if mx < 32.0 || sat < 0.14 { continue; }
                chrom += 1.0;
                let key = (((r as u32) >> 5) << 10) | (((g as u32) >> 5) << 5) | ((b as u32) >> 5);
                let e = cajones.entry(key).or_insert((0.0, 0.0, 0.0, 0.0));
                let wt = sat.powf(1.35) * (mx / 255.0);
                e.0 += wt; e.1 += r * wt; e.2 += g * wt; e.3 += b * wt;
            }
        }
        let mut mejor: Option<(f32, f32, f32, f32)> = None;
        for v in cajones.values() { if mejor.map_or(true, |m| v.0 > m.0) { mejor = Some(*v); } }
        if let Some((w, r, g, b)) = mejor {
            if w > 0.45 && chrom / pix.max(1.0) >= 0.04 {
                let (mut r, mut g, mut b) = (r / w, g / w, b / w);
                let k = (205.0 / r.max(g).max(b).max(1.0)).clamp(1.0, 2.2);
                r = (r * k).round().min(255.0);
                g = (g * k).round().min(255.0);
                b = (b * k).round().min(255.0);
                return Some(Color::rgb(r as u8, g as u8, b as u8));
            }
        }
        let avg = luma / pix.max(1.0);
        let (r, g, b) = if avg >= 145.0 { (224, 228, 235) } else if avg >= 80.0 { (170, 176, 186) } else { (136, 142, 152) };
        Some(Color::rgb(r, g, b))
    }
}

pub fn colores_icono(datos: &[u8]) -> Option<(Color, Option<Color>)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(datos).ok()?;
        let dec = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let esc = wic.CreateBitmapScaler().ok()?;
        esc.Initialize(&fr, 24, 24, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&esc, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; 24 * 24 * 4];
        conv.CopyPixels(std::ptr::null(), 24 * 4, &mut px).ok()?;
        // (peso, cuenta, r, g, b) por cajón de tono
        let mut cajones = [(0f32, 0f32, 0f32, 0f32, 0f32); 12];
        for c in px.chunks_exact(4) {
            let (b, g, r, a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3]);
            if a < 140 { continue; }
            let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
            let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
            if mx < 40.0 || sat < 0.22 { continue; }
            let mut hh = 0.0;
            if mx != mn {
                hh = if mx == r { ((g - b) / (mx - mn)) % 6.0 } else if mx == g { (b - r) / (mx - mn) + 2.0 } else { (r - g) / (mx - mn) + 4.0 };
            }
            let k = ((((hh * 60.0 + 360.0) % 360.0) / 30.0).round() as usize) % 12;
            let e = &mut cajones[k];
            e.0 += 1.0 + sat; e.1 += 1.0; e.2 += r; e.3 += g; e.4 += b;
        }
        let mut orden: Vec<usize> = (0..12).filter(|&k| cajones[k].1 > 0.0).collect();
        orden.sort_by(|a, b| cajones[*b].0.partial_cmp(&cajones[*a].0).unwrap());
        let color = |k: usize| { let e = cajones[k]; let f = |v: f32| ((v / e.1) * 1.2).min(255.0) as u8; Color::rgb(f(e.2), f(e.3), f(e.4)) };
        let &k1 = orden.first()?;
        let k2 = orden.iter().copied().find(|&k| { let d = (k as i32 - k1 as i32).abs(); d.min(12 - d) >= 3 });
        Some((color(k1), k2.map(color)))
    }
}

/// 0 = no esperar al refresco al presentar (el compás ya lo pone `reloj`); NEGA_PRESENTA=1 para comparar.
static PRESENTAR: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| std::env::var("NEGA_PRESENTA").ok().and_then(|v| v.parse().ok()).unwrap_or(0));

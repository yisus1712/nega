//! Prototipo de la isla en Rust: ventana transparente, click-through, siempre arriba y con DPI
//! por monitor. Sin dependencias: solo Win32, para medir el arranque más bajo posible.
//!
//! Uso: nega-overlay-proto [--ms N] [--bmp ruta.bmp]
//!   --ms N     se cierra solo a los N ms (por defecto queda abierto hasta Ctrl+C)
//!   --bmp r     guarda el dibujo en un .bmp para revisarlo

#![allow(non_snake_case, non_camel_case_types)]

mod http;
mod texto;

use std::ffi::c_void;
use std::time::Instant;

type HWND = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HINSTANCE = *mut c_void;
type HMONITOR = *mut c_void;
type HANDLE = *mut c_void;
type LRESULT = isize;
type WPARAM = usize;
type LPARAM = isize;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const SW_SHOWNOACTIVATE: i32 = 4;
const ULW_ALPHA: u32 = 2;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const DIB_RGB_COLORS: u32 = 0;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const WM_DESTROY: u32 = 2;
const WM_DPICHANGED: u32 = 0x02E0;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: *mut c_void,
    hCursor: *mut c_void,
    hbrBackground: *mut c_void,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: *mut c_void,
}

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct BLENDFUNCTION {
    BlendOp: u8,
    BlendFlags: u8,
    SourceConstantAlpha: u8,
    AlphaFormat: u8,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [u32; 1],
}

#[repr(C)]
struct MONITORINFO {
    cbSize: u32,
    rcMonitor: RECT,
    rcWork: RECT,
    dwFlags: u32,
}

#[repr(C)]
struct PROCESS_MEMORY_COUNTERS {
    cb: u32,
    PageFaultCount: u32,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
}

#[repr(C)]
struct FILETIME {
    dwLowDateTime: u32,
    dwHighDateTime: u32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: *mut c_void,
        inst: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn ShowWindow(h: HWND, cmd: i32) -> i32;
    fn UpdateLayeredWindow(
        h: HWND,
        dst: HDC,
        dst_pt: *const POINT,
        size: *const SIZE,
        src: HDC,
        src_pt: *const POINT,
        key: u32,
        blend: *const BLENDFUNCTION,
        flags: u32,
    ) -> i32;
    fn GetMessageW(m: *mut MSG, h: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const MSG) -> i32;
    fn DispatchMessageW(m: *const MSG) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn GetSystemMetrics(index: i32) -> i32;
    fn MonitorFromPoint(pt: POINT, flags: u32) -> HMONITOR;
    fn GetMonitorInfoW(h: HMONITOR, info: *mut MONITORINFO) -> i32;
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    fn GetDpiForWindow(h: HWND) -> u32;
    fn DestroyWindow(h: HWND) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(h: HDC) -> HDC;
    fn CreateDIBSection(
        h: HDC,
        info: *const BITMAPINFO,
        usage: u32,
        bits: *mut *mut c_void,
        section: HANDLE,
        offset: u32,
    ) -> HBITMAP;
    fn SelectObject(h: HDC, obj: *mut c_void) -> *mut c_void;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn DeleteDC(h: HDC) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn SetProcessDPIAware() -> i32;
    fn GetCurrentProcess() -> HANDLE;
    fn GetProcessTimes(
        p: HANDLE,
        created: *mut FILETIME,
        exited: *mut FILETIME,
        kernel: *mut FILETIME,
        user: *mut FILETIME,
    ) -> i32;
    fn GetSystemTimePreciseAsFileTime(t: *mut FILETIME);
    fn K32GetProcessMemoryInfo(p: HANDLE, c: *mut PROCESS_MEMORY_COUNTERS, cb: u32) -> i32;
    fn Sleep(ms: u32);
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reservado: *mut c_void, modelo: u32) -> i32;
}

const COINIT_APARTMENTTHREADED: u32 = 0x2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn filetime_ms(t: &FILETIME) -> u64 {
    (((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64) / 10_000
}

/// Milisegundos desde que Windows creó el proceso: incluye lo que tarda en cargar el .exe.
fn ms_desde_creacion() -> u64 {
    unsafe {
        let mut c = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut x = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut k = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut u = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut x, &mut k, &mut u) == 0 {
            return 0;
        }
        let mut now = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        GetSystemTimePreciseAsFileTime(&mut now);
        filetime_ms(&now).saturating_sub(filetime_ms(&c))
    }
}

struct Config {
    ancho: i32,
    alto: i32,
    radio: f32,
    // colores en BGRA con alfa 0-255 (se premultiplican al pintar)
    fondo: [u8; 4],
    borde: [u8; 4],
    punto: [u8; 4],
}

impl Config {
    fn nuevo(escala: f32) -> Self {
        Config {
            ancho: (300.0 * escala).round() as i32,
            alto: (40.0 * escala).round() as i32,
            radio: 20.0 * escala,
            fondo: [27, 24, 24, 224],
            borde: [255, 255, 255, 30],
            punto: [246, 130, 59, 255],
        }
    }
}

/// Pinta una píldora con un punto a la izquierda en un búfer BGRA premultiplicado.
fn pintar(bits: *mut u8, ancho: i32, alto: i32, cfg: &Config) {
    let w = ancho as f32;
    let h = alto as f32;
    let r = cfg.radio.min(h / 2.0);
    for y in 0..alto {
        for x in 0..ancho {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // distancia al rectángulo interior (0 dentro)
            let dx = (r - px).max(px - (w - r)).max(0.0);
            let dy = (r - py).max(py - (h - r)).max(0.0);
            let d = (dx * dx + dy * dy).sqrt() - r + (h / 2.0 - r) * 0.0;
            let cobertura = (h / 2.0 - d).clamp(0.0, 1.0);
            if cobertura <= 0.0 {
                continue;
            }
            let mut px_bgra = [cfg.fondo[0] as f32, cfg.fondo[1] as f32, cfg.fondo[2] as f32];
            let mut alfa = cfg.fondo[3] as f32;
            // borde: 1 px por dentro
            let borde = (d + 1.0).clamp(0.0, 1.0);
            if borde > 0.0 {
                for i in 0..3 {
                    px_bgra[i] =
                        px_bgra[i] * (1.0 - 0.5 * borde) + cfg.borde[i] as f32 * 0.5 * borde;
                }
                alfa = alfa * (1.0 - 0.25 * borde) + cfg.borde[3] as f32 * 0.25 * borde;
            }
            // punto azul
            let cx = 20.0 * (cfg.alto as f32 / 40.0);
            let cy = h / 2.0;
            let pr = 4.5 * (cfg.alto as f32 / 40.0);
            let pd = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            let pc = (pr + 0.5 - pd).clamp(0.0, 1.0);
            if pc > 0.0 {
                let a = cfg.punto[3] as f32 / 255.0 * pc;
                for i in 0..3 {
                    px_bgra[i] = px_bgra[i] * (1.0 - a) + cfg.punto[i] as f32 * a;
                }
                alfa = alfa * (1.0 - a) + cfg.punto[3] as f32 * a;
            }
            let a = (alfa * cobertura).clamp(0.0, 255.0);
            let k = a / 255.0;
            let i = ((y * ancho + x) * 4) as usize;
            unsafe {
                *bits.add(i) = (px_bgra[0] * k) as u8;
                *bits.add(i + 1) = (px_bgra[1] * k) as u8;
                *bits.add(i + 2) = (px_bgra[2] * k) as u8;
                *bits.add(i + 3) = a as u8;
            }
        }
    }
}

/// Copia el búfer base desplazado `dy` píxeles en vertical (sobra sale transparente).
unsafe fn copiar_desplazado(dst: *mut u8, src: &[u8], ancho: i32, alto: i32, dy: i32) {
    let fila = (ancho * 4) as usize;
    for y in 0..alto {
        let d = dst.add(y as usize * fila);
        let sy = y - dy;
        if sy < 0 || sy >= alto {
            std::ptr::write_bytes(d, 0, fila);
        } else {
            std::ptr::copy_nonoverlapping(src.as_ptr().add(sy as usize * fila), d, fila);
        }
    }
}

/// CPU del proceso (user + kernel) en milisegundos, para medir el coste de la animación.
fn cpu_ms() -> f64 {
    unsafe {
        let mut c = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut x = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut k = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut u = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut x, &mut k, &mut u) == 0 {
            return 0.0;
        }
        (filetime_ms(&k) + filetime_ms(&u)) as f64
    }
}

unsafe fn bmp(bits: *const u8, ancho: i32, alto: i32, ruta: &str) {
    let fila = (ancho * 4) as usize;
    let mut out = Vec::with_capacity(54 + fila * alto as usize);
    out.extend_from_slice(b"BM");
    let total = (54 + fila * alto as usize) as u32;
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&ancho.to_le_bytes());
    out.extend_from_slice(&alto.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((fila * alto as usize) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in (0..alto).rev() {
        let base = (y as usize) * fila;
        out.extend_from_slice(std::slice::from_raw_parts(bits.add(base), fila));
    }
    let _ = std::fs::write(ruta, out);
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if m == WM_DPICHANGED {
        let dpi = ((w >> 16) & 0xFFFF) as u32;
        println!("dpi cambiado a {dpi} (rect sugerido 0x{l:x})");
    }
    DefWindowProcW(h, m, w, l)
}

fn main() {
    let t0 = Instant::now();
    let mut auto_ms: Option<u32> = None;
    let mut ruta_bmp: Option<String> = None;
    let mut fps: u32 = 60;
    let mut anim_s: f32 = 0.0;
    let mut ancho_px: Option<i32> = None;
    let mut alto_px: Option<i32> = None;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--ms" => {
                auto_ms = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--bmp" => {
                ruta_bmp = args.get(i + 1).cloned();
                i += 2;
            }
            "--w" => {
                ancho_px = args.get(i + 1).and_then(|v| v.parse().ok()).map(|v: i32| v.clamp(40, 4000));
                i += 2;
            }
            "--h" => {
                alto_px = args.get(i + 1).and_then(|v| v.parse().ok()).map(|v: i32| v.clamp(20, 1200));
                i += 2;
            }
            "--fps" => {
                fps = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(60).clamp(1, 240);
                i += 2;
            }
            "--anim" => {
                let v: f32 = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0.0);
                anim_s = v.clamp(0.0, 60.0);
                i += 2;
            }
            _ => i += 1,
        }
    }

    unsafe {
        // DPI por monitor (v2). Si el sistema es viejo, se usa el modo antiguo.
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            SetProcessDPIAware();
        }

        let inst = GetModuleHandleW(std::ptr::null());
        let clase = wide("NegaOverlayProto");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: clase.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            eprintln!("no se pudo registrar la clase");
            std::process::exit(1);
        }

        let estilo_ex = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOOLWINDOW
            | WS_EX_TOPMOST
            | WS_EX_NOACTIVATE;
        let titulo = wide("Nega");
        // se crea con tamaño provisional; el real se calcula al saber el DPI del monitor
        let h = CreateWindowExW(
            estilo_ex, clase.as_ptr(), titulo.as_ptr(), WS_POPUP,
            0, 0, 10, 10, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null_mut(),
        );
        if h.is_null() {
            eprintln!("no se pudo crear la ventana");
            std::process::exit(1);
        }

        let dpi = GetDpiForWindow(h);
        let escala = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let mut cfg = Config::nuevo(escala);
        if let Some(w) = ancho_px {
            cfg.ancho = w;
        }
        if let Some(a) = alto_px {
            cfg.alto = a;
            cfg.radio = a as f32 / 2.0;
        }

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            dwFlags: 0,
        };
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(mon, &mut mi);
        let x = mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - cfg.ancho) / 2;
        let y = mi.rcWork.top + (12.0 * escala) as i32;

        let screen = CreateCompatibleDC(std::ptr::null_mut());
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cfg.ancho,
                biHeight: -cfg.alto, // de arriba abajo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            eprintln!("no se pudo crear el búfer");
            std::process::exit(1);
        }
        SelectObject(screen, dib);
        std::ptr::write_bytes(bits, 0, (cfg.ancho * cfg.alto * 4) as usize);
        pintar(bits as *mut u8, cfg.ancho, cfg.alto, &cfg);

        // Texto con DirectWrite. El primer pintado lleva un texto fijo: la isla debe salir sin
        // esperar al servidor. Los datos reales llegan después y se vuelve a pintar.
        let _ = CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED);
        let ms_texto0 = ms_desde_creacion();
        let texto_pinta = texto::Texto::nuevo(screen as *mut c_void, cfg.ancho, cfg.alto, escala);
        let mut texto_ok = texto_pinta.as_ref().map(|t| t.dibujar("Nega")).unwrap_or(false);
        let ms_texto = ms_desde_creacion().saturating_sub(ms_texto0);
        if let Some(r) = &ruta_bmp {
            bmp(bits as *const u8, cfg.ancho, cfg.alto, r);
        }

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA,
        };
        let destino = POINT { x, y };
        let tam = SIZE { cx: cfg.ancho, cy: cfg.alto };
        let origen = POINT { x: 0, y: 0 };
        if UpdateLayeredWindow(
            h, std::ptr::null_mut(), &destino, &tam, screen, &origen, 0, &blend, ULW_ALPHA,
        ) == 0
        {
            eprintln!("no se pudo pintar (UpdateLayeredWindow)");
        }
        ShowWindow(h, SW_SHOWNOACTIVATE);

        let ms_proc = ms_desde_creacion();
        let ms_total = t0.elapsed().as_millis();

        // Llamada real al servidor local, ya con la ventana en pantalla.
        let t_http = Instant::now();
        let json = http::get("http://127.0.0.1:8765/api/local/state?lite=1");
        let ms_http = t_http.elapsed().as_millis();
        let (modo, conectados, leyenda) = match json {
            Some(j) if !j.is_empty() => {
                let (modo, n) = http::datos(&j);
                let leyenda = format!("{} · {} conectados", modo, n);
                (modo, n, leyenda)
            }
            _ => (String::from("sin servidor"), 0, String::from("Nega · sin servidor")),
        };
        let ms_datos = ms_desde_creacion();
        if let Some(t) = &texto_pinta {
            // Se repinta la píldora para borrar el texto provisional; el texto se pinta encima.
            pintar(bits as *mut u8, cfg.ancho, cfg.alto, &cfg);
            if t.dibujar(&leyenda) {
                texto_ok = true;
                if UpdateLayeredWindow(
                    h, std::ptr::null_mut(), &destino, &tam, screen, &origen, 0, &blend, ULW_ALPHA,
                ) == 0
                {
                    eprintln!("no se pudo repintar con los datos");
                }
            }
        }
        let ms_repintado = ms_desde_creacion();
        if let Some(r) = &ruta_bmp {
            bmp(bits as *const u8, cfg.ancho, cfg.alto, r);
        }

        // Animación: repinta la ventana cada frame (lo que hace la isla al moverse), con el
        // mismo contenido desplazado en vertical. Mide el coste real de UpdateLayeredWindow.
        if anim_s > 0.0 {
            let n = (cfg.ancho * cfg.alto * 4) as usize;
            let base = std::slice::from_raw_parts(bits as *const u8, n).to_vec();
            let iter_ms = 1000.0 / fps as f32;
            let t_anim = Instant::now();
            let cpu0 = cpu_ms();
            let mut frames: u32 = 0;
            loop {
                let el = t_anim.elapsed().as_secs_f32();
                if el >= anim_s {
                    break;
                }
                let dy = ((el * 2.0 * std::f32::consts::PI).sin() * 6.0 * escala).round() as i32;
                copiar_desplazado(bits as *mut u8, &base, cfg.ancho, cfg.alto, dy);
                let _ = UpdateLayeredWindow(
                    h, std::ptr::null_mut(), &destino, &tam, screen, &origen, 0, &blend, ULW_ALPHA,
                );
                frames += 1;
                let sobra = (frames as f32 * iter_ms / 1000.0) - t_anim.elapsed().as_secs_f32();
                if sobra > 0.001 {
                    Sleep((sobra * 1000.0) as u32);
                }
            }
            let seg = t_anim.elapsed().as_secs_f32();
            let cpu1 = cpu_ms();
            let cpu_anim = cpu1 - cpu0;
            println!(
                "animación: {frames} frames en {seg:.2} s = {:.1} fps, {:.2} ms/frame, CPU {:.1} % de un núcleo ({:.2} ms de CPU, {cpu0:.2} -> {cpu1:.2})",
                frames as f32 / seg.max(0.001),
                seg * 1000.0 / frames.max(1) as f32,
                cpu_anim * 100.0 / (seg as f64 * 1000.0),
                cpu_anim
            );
        }

        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        Sleep(1200); // deja que el sistema asiente la memoria
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb);

        println!("--- prototipo overlay (Rust + DirectWrite, red con WinInet) ---");
        println!("dpi {dpi}, escala {escala:.2}, ventana {}x{} en {x},{y}", cfg.ancho, cfg.alto);
        println!("primer frame: {ms_proc} ms desde que se creó el proceso ({ms_total} ms dentro de main)");
        println!("texto (DirectWrite): {ms_texto} ms, pintado: {texto_ok}");
        println!("servidor: {ms_http} ms, datos «{leyenda}» (modo {modo}, {conectados} conectados) a los {ms_datos} ms");
        println!("repintado con datos: {ms_repintado} ms desde que se creó el proceso");
        println!(
            "memoria: {:.1} MB en uso, {:.1} MB privada, pico {:.1} MB",
            pmc.WorkingSetSize as f64 / 1_048_576.0,
            pmc.PagefileUsage as f64 / 1_048_576.0,
            pmc.PeakWorkingSetSize as f64 / 1_048_576.0
        );
        println!("exe: {:.0} KB", std::fs::metadata(std::env::current_exe().unwrap()).map(|m| m.len() as f64 / 1024.0).unwrap_or(0.0));

        if let Some(ms) = auto_ms {
            Sleep(ms);
            DestroyWindow(h);
            return;
        }
        println!("ventana abierta: pasa el ratón por encima (no debe capturarlo). Ctrl+C para salir.");
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

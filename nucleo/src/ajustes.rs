//! Ajustes nativos en Rust (F9). Ventana nativa sin Chromium.
//!   nega-nucleo.exe --ajustes [--port P] [--segundos S]
//!
//! Muestra las 15 secciones de ajustes y el valor actual de cada una leído del backend.
//! La edición completa (cambiar valores) se hace por ahora en el panel web.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::bandeja::{Msg, WNDCLASSW};
use crate::http;
use crate::win;

pub type HWND = isize;
pub type HDC = isize;
pub type HGDIOBJ = isize;
pub type COLORREF = u32;

const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const SW_SHOW: i32 = 5;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const VK_T: usize = 0x54;
const VK_A: usize = 0x41;
const VK_F: usize = 0x46;
const VK_C: usize = 0x43;
const VK_O: usize = 0x4F;
const PM_REMOVE: u32 = 0x0001;
const PS_SOLID: i32 = 0;
const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DEFAULT_CHARSET: u32 = 1;
const FF_DONTCARE: u32 = 0;
const CLEARTYPE_QUALITY: u32 = 5;

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: i32,
    rcPaint: win::RECT,
    fRestore: i32,
    fIncUpdate: i32,
    rgbReserved: [u8; 32],
}

#[link(name = "kernel32")]
extern "system" { fn GetModuleHandleW(nombre: *const u16) -> isize; fn GetComputerNameW(buf: *mut u16, size: *mut u32) -> i32; }
#[link(name = "ntdll")]
extern "system" { fn RtlGetVersion(info: *mut AjustesOsVersionInfo) -> i32; }
#[link(name = "shell32")]
extern "system" { fn ShellExecuteW(hwnd: isize, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize; }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(ex: u32, clase: *const u16, titulo: *const u16, estilo: u32,
        x: i32, y: i32, w: i32, h: i32, padre: HWND, menu: isize, inst: isize, param: *mut c_void) -> HWND;
    fn DefWindowProcW(h: HWND, m: u32, w: usize, l: isize) -> isize;
    fn DestroyWindow(h: HWND) -> i32;
    fn ShowWindow(h: HWND, cmd: i32) -> i32;
    fn UpdateWindow(h: HWND) -> i32;
    fn PeekMessageW(m: *mut Msg, h: HWND, min: u32, max: u32, quit: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(codigo: i32);
    fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(h: HWND, r: *const win::RECT, borrar: i32) -> i32;
    fn LoadCursorW(inst: isize, nombre: *const u16) -> isize;
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(c: COLORREF) -> HGDIOBJ;
    fn CreateFontW(alto: i32, ancho: i32, escap: i32, orient: i32, peso: i32, cursiva: u32,
        subrayado: u32, tachado: u32, juego: u32, salida: u32, recorte: u32, calidad: u32,
        paso: u32, cara: *const u16) -> HGDIOBJ;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
    fn FillRect(hdc: HDC, r: *const win::RECT, pincel: HGDIOBJ) -> i32;
    fn SetBkMode(hdc: HDC, modo: i32) -> i32;
    fn SetTextColor(hdc: HDC, c: COLORREF) -> COLORREF;
    fn DrawTextW(hdc: HDC, texto: *const u16, largo: i32, r: *mut win::RECT, flags: u32) -> i32;
}

fn leer_equipo() -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let mut size = 256u32;
        if GetComputerNameW(buf.as_mut_ptr(), &mut size) != 0 {
            String::from_utf16_lossy(&buf[..size as usize])
        } else { String::new() }
    }
}
fn leer_ip_aj() -> String {
    let salida = std::process::Command::new("ipconfig").output();
    match salida {
        Ok(o) => {
            let texto = String::from_utf8_lossy(&o.stdout);
            for linea in texto.lines() {
                if linea.contains("IPv4") {
                    if let Some(idx) = linea.find(':') {
                        let ip = linea[idx+1..].trim();
                        if !ip.is_empty() { return ip.to_string(); }
                    }
                }
            }
            String::new()
        }
        Err(_) => String::new(),
    }
}

fn leer_fecha() -> String {
    use std::time::SystemTime;
    let now = SystemTime::now();
    let dur = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs();
    let days = secs / 86400;
    // fecha aproximada (sin calendario gregoriano exacto, pero útil)
    format!("día {}", days)
}

fn leer_windows_aj() -> String {
    unsafe {
        let mut info: AjustesOsVersionInfo = std::mem::zeroed();
        info.dw_os_version_info_size = std::mem::size_of::<AjustesOsVersionInfo>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            format!("Windows {}.{} (build {})", info.dw_major_version, info.dw_minor_version, info.dw_build_number)
        } else { String::new() }
    }
}
fn rgb(r: u8, g: u8, b: u8) -> COLORREF { r as u32 | ((g as u32) << 8) | ((b as u32) << 16) }
fn ancho(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
pub fn ancho_pub(s: &str) -> Vec<u16> { ancho(s) }
fn texto(hdc: HDC, s: &str, r: win::RECT, alto: i32, peso: i32, color: COLORREF, flags: u32) {
    unsafe {
        let t = ancho(s);
        let fuente = CreateFontW(alto, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, FF_DONTCARE, ancho("Segoe UI").as_ptr());
        let vieja = SelectObject(hdc, fuente);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut rr = r;
        DrawTextW(hdc, t.as_ptr(), -1, &mut rr, flags);
        SelectObject(hdc, vieja);
        DeleteObject(fuente);
    }
}

static SECCIONES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SEL: Mutex<usize> = Mutex::new(0);

#[repr(C)]
struct AjustesOsVersionInfo {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
    w_service_pack_major: u16,
    w_service_pack_minor: u16,
    w_suite_mask: u16,
    w_product_type: u8,
    w_reserved: u8,
}
static PUERTO_AJ: Mutex<u16> = Mutex::new(8765);
static TEMA: Mutex<String> = Mutex::new(String::new());
static ACENTO: Mutex<String> = Mutex::new(String::new());
static FUENTE: Mutex<String> = Mutex::new(String::new());
static CRISTAL: Mutex<String> = Mutex::new(String::new());
static BUSQUEDA_AJ: Mutex<String> = Mutex::new(String::new());
static EQUIPO: Mutex<String> = Mutex::new(String::new());
static WINDOWS_AJ: Mutex<String> = Mutex::new(String::new());
static FECHA: Mutex<String> = Mutex::new(String::new());
static IP_AJ: Mutex<String> = Mutex::new(String::new());
static USUARIO_AJ: Mutex<String> = Mutex::new(String::new());
static MODO_BUSQUEDA_AJ: Mutex<bool> = Mutex::new(false);

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 900, bottom: 600 });
            let ancho_v = r.right - r.left; let alto_v = r.bottom - r.top;
            let (bg, navbg) = if TEMA.lock().unwrap().clone() == "blanco" { (rgb(245, 245, 245), rgb(230, 230, 230)) } else { (rgb(24, 27, 33), rgb(30, 34, 42)) };
            unsafe { let br = CreateSolidBrush(bg); let rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v }; FillRect(hdc, &rr, br); DeleteObject(br); }
            let _ = navbg;
            // nav lateral
            let nav_w = 220i32;
            let navbg = if TEMA.lock().unwrap().clone() == "blanco" { rgb(230, 230, 230) } else { rgb(30, 34, 42) };
            unsafe { let br = CreateSolidBrush(navbg); let rr = win::RECT { left: 0, top: 0, right: nav_w, bottom: alto_v }; FillRect(hdc, &rr, br); DeleteObject(br); }
            let secs = SECCIONES.lock().unwrap().clone();
            let sel = *SEL.lock().unwrap();
            let busq = BUSQUEDA_AJ.lock().unwrap().clone();
            for (i, s) in secs.iter().enumerate() {
                if !busq.is_empty() && !s.to_lowercase().contains(&busq.to_lowercase()) { continue; }
                let y = 20 + i as i32 * 32;
                if i == sel {
                    unsafe { let br = CreateSolidBrush(rgb(44, 50, 60)); let rr = win::RECT { left: 8, top: y, right: nav_w - 8, bottom: y + 28 }; FillRect(hdc, &rr, br); DeleteObject(br); }
                }
                texto(hdc, s, win::RECT { left: 16, top: y, right: nav_w - 8, bottom: y + 28 }, 13, if i == sel { 700 } else { 400 }, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            // título
            if sel < secs.len() {
                texto(hdc, &secs[sel], win::RECT { left: nav_w + 20, top: 20, right: ancho_v - 20, bottom: 50 }, 20, 700, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let t = TEMA.lock().unwrap().clone();
                let a = ACENTO.lock().unwrap().clone();
                texto(hdc, &format!("Tema: {}  (T para alternar)", t), win::RECT { left: nav_w + 20, top: 50, right: ancho_v - 20, bottom: 75 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                texto(hdc, &format!("Acento: {}", a), win::RECT { left: nav_w + 20, top: 75, right: ancho_v - 20, bottom: 100 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let f = FUENTE.lock().unwrap().clone();
                texto(hdc, &format!("Fuente: {}  (F para alternar)", f), win::RECT { left: nav_w + 20, top: 100, right: ancho_v - 20, bottom: 125 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let c = CRISTAL.lock().unwrap().clone();
                texto(hdc, &format!("Cristal: {}  (C para alternar)", c), win::RECT { left: nav_w + 20, top: 125, right: ancho_v - 20, bottom: 150 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let nsec = SECCIONES.lock().unwrap().len();
                texto(hdc, &format!("{} secciones", nsec), win::RECT { left: nav_w + 20, top: 305, right: ancho_v - 20, bottom: 330 }, 11, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let eq = EQUIPO.lock().unwrap().clone();
                texto(hdc, &format!("Equipo: {}", eq), win::RECT { left: nav_w + 20, top: 155, right: ancho_v - 20, bottom: 180 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let wv = WINDOWS_AJ.lock().unwrap().clone();
                texto(hdc, &wv, win::RECT { left: nav_w + 20, top: 180, right: ancho_v - 20, bottom: 205 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let fecha = FECHA.lock().unwrap().clone();
                texto(hdc, &format!("Fecha: {}", fecha), win::RECT { left: nav_w + 20, top: 205, right: ancho_v - 20, bottom: 230 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let ip = IP_AJ.lock().unwrap().clone();
                texto(hdc, &format!("IP: {}", ip), win::RECT { left: nav_w + 20, top: 230, right: ancho_v - 20, bottom: 255 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let usr = USUARIO_AJ.lock().unwrap().clone();
                texto(hdc, &format!("Usuario: {}", usr), win::RECT { left: nav_w + 20, top: 255, right: ancho_v - 20, bottom: 280 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let home = std::env::var("USERPROFILE").unwrap_or_default();
                let datos = format!("{}\\Nega", home);
                texto(hdc, &datos, win::RECT { left: nav_w + 20, top: 280, right: ancho_v - 20, bottom: 305 }, 11, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            EndPaint(h, &ps);
            0
        }
        WM_LBUTTONUP => {
            let x = (l & 0xFFFF) as i32;
            let y = ((l >> 16) & 0xFFFF) as i32;
            if x < 220 {
                let idx = ((y - 20) / 32) as usize;
                let n = SECCIONES.lock().unwrap().len();
                if idx < n {
                    *SEL.lock().unwrap() = idx;
                    unsafe { InvalidateRect(h, std::ptr::null(), 0); }
                }
            }
            0
        }
        WM_KEYDOWN if w == VK_T => {
            let mut t = TEMA.lock().unwrap();
            *t = if *t == "negro" { "blanco".to_string() } else { "negro".to_string() };
            drop(t);
            let puerto = *PUERTO_AJ.lock().unwrap();
            if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                let nuevo = TEMA.lock().unwrap().clone();
                let cuerpo = format!("{{\"a\":\"set\",\"k\":\"theme\",\"v\":\"{}\"}}", nuevo);
                let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == VK_A => {
            let acentos = ["#eef3f8", "#60a5fa", "#34d399", "#f472b6", "#fbbf24"];
            let actual = ACENTO.lock().unwrap().clone();
            let mut idx = 0usize;
            for (i, a) in acentos.iter().enumerate() {
                if *a == actual { idx = (i + 1) % acentos.len(); break; }
            }
            let nuevo = acentos[idx].to_string();
            *ACENTO.lock().unwrap() = nuevo.clone();
            let puerto = *PUERTO_AJ.lock().unwrap();
            if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                let cuerpo = format!("{{\"a\":\"set\",\"k\":\"accent\",\"v\":\"{}\"}}", nuevo);
                let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == VK_F => {
            let fuentes = ["Segoe UI", "Consolas", "Calibri", "Tahoma"];
            let actual = FUENTE.lock().unwrap().clone();
            let mut idx = 0usize;
            for (i, f) in fuentes.iter().enumerate() {
                if *f == actual { idx = (i + 1) % fuentes.len(); break; }
            }
            let nuevo = fuentes[idx].to_string();
            *FUENTE.lock().unwrap() = nuevo.clone();
            let puerto = *PUERTO_AJ.lock().unwrap();
            if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                let cuerpo = format!("{{\"a\":\"set\",\"k\":\"font\",\"v\":\"{}\"}}", nuevo);
                let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == VK_C => {
            let cristales = ["bajo", "medio", "alto"];
            let actual = CRISTAL.lock().unwrap().clone();
            let mut idx = 0usize;
            for (i, c) in cristales.iter().enumerate() {
                if *c == actual { idx = (i + 1) % cristales.len(); break; }
            }
            let nuevo = cristales[idx].to_string();
            *CRISTAL.lock().unwrap() = nuevo.clone();
            let puerto = *PUERTO_AJ.lock().unwrap();
            if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                let cuerpo = format!("{{\"a\":\"set\",\"k\":\"glass\",\"v\":\"{}\"}}", nuevo);
                let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_CHAR => {
            let ch = w as u32;
            let mut modo = MODO_BUSQUEDA_AJ.lock().unwrap();
            if *modo {
                if ch == 8 { BUSQUEDA_AJ.lock().unwrap().pop(); }
                else if ch == 13 { *modo = false; }
                else if ch >= 32 { if let Some(c) = char::from_u32(ch) { BUSQUEDA_AJ.lock().unwrap().push(c); } }
            } else {
                if ch == 47 { *modo = true; BUSQUEDA_AJ.lock().unwrap().clear(); }
            }
            drop(modo);
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == VK_O => {
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            let datos = format!("{}\\Nega", home);
            unsafe {
                let op = crate::ajustes::ancho_pub("open");
                let file = crate::ajustes::ancho_pub(&datos);
                ShellExecuteW(0, op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}

pub fn prototipo(segundos: f64, puerto: u16) -> ! {
    let puerto = if puerto == 0 { 8765 } else { puerto };
    *PUERTO_AJ.lock().unwrap() = puerto;
    // leer secciones del backend (no hay endpoint específico; usamos lista fija)
    let secs: Vec<String> = vec![
        "General", "Accesibilidad", "Aspecto", "Isla", "Dock", "Pestañas", "Widgets",
        "Llamadas", "Streaming", "Juegos", "Agentes", "Herramientas", "Móvil", "Atajos",
    ].into_iter().map(|s| s.to_string()).collect();
    let nsec = secs.len();
    *SECCIONES.lock().unwrap() = secs;
    *EQUIPO.lock().unwrap() = leer_equipo();
    *WINDOWS_AJ.lock().unwrap() = leer_windows_aj();
    *FECHA.lock().unwrap() = leer_fecha();
    *IP_AJ.lock().unwrap() = leer_ip_aj();
    *USUARIO_AJ.lock().unwrap() = std::env::var("USERNAME").unwrap_or_default();
    // leer tema/acento del backend
    let puerto = *PUERTO_AJ.lock().unwrap();
    if let Some(mut sesion) = http::Sesion::nueva(puerto) {
        let (code, body) = sesion.get("/api/local/startapps");
        if code == 200 {
            let t = crate::menu::extraer_cadena_objeto(&body, "theme");
            let a = crate::menu::extraer_cadena_objeto(&body, "accent");
            let f = crate::menu::extraer_cadena_objeto(&body, "font");
            let c = crate::menu::extraer_cadena_objeto(&body, "glass");
            if !t.is_empty() { *TEMA.lock().unwrap() = t; }
            if !a.is_empty() { *ACENTO.lock().unwrap() = a; }
            if !f.is_empty() { *FUENTE.lock().unwrap() = f; }
            if !c.is_empty() { *CRISTAL.lock().unwrap() = c; }
        }
    }
    if TEMA.lock().unwrap().is_empty() { *TEMA.lock().unwrap() = "negro".to_string(); }
    if ACENTO.lock().unwrap().is_empty() { *ACENTO.lock().unwrap() = "#eef3f8".to_string(); }
    if FUENTE.lock().unwrap().is_empty() { *FUENTE.lock().unwrap() = "Segoe UI".to_string(); }
    if CRISTAL.lock().unwrap().is_empty() { *CRISTAL.lock().unwrap() = "medio".to_string(); }

    let clase = ancho("NegaAjustesProto");
    let titulo = ancho(&format!("Nega · Ajustes ({} secciones)", nsec));
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW { estilo: 0, wndproc: wndproc as *const () as usize, clase_extra: 0, ventana_extra: 0, instancia: inst, icono: 0, cursor: unsafe { LoadCursorW(0, 32512 as *const u16) }, fondo: 0, menu: std::ptr::null(), nombre_clase: clase.as_ptr() };
    unsafe { RegisterClassW(&wc); }
    let w = 900; let hgt = 600;
    let mons = win::monitores();
    let mon = mons.iter().find(|m| m.primario).unwrap_or(&mons[0]);
    let x = mon.x + (mon.w - w) / 2;
    let y = mon.y + (mon.h - hgt) / 2;
    let hh = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, clase.as_ptr(), titulo.as_ptr(), WS_POPUP | WS_VISIBLE, x, y, w, hgt, 0, 0, inst, std::ptr::null_mut()) };
    if hh == 0 { eprintln!("no pude crear ajustes"); std::process::exit(1); }
    unsafe { ShowWindow(hh, SW_SHOW); UpdateWindow(hh); InvalidateRect(hh, std::ptr::null(), 0); }

    let abierto = win::mem_mb_propia();
    println!("{{\"t\":\"ajustes\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1}}}");

    let limite = if segundos > 0.0 { Some(Instant::now() + Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = Instant::now();
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 { terminar(hh); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        if let Some(t) = limite { if Instant::now() >= t { break; } }
        if ultimo_aviso.elapsed() >= Duration::from_secs(1) {
            ultimo_aviso = Instant::now();
            println!("{{\"t\":\"ajustes\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}", win::mem_mb_propia());
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    terminar(hh)
}

fn terminar(h: HWND) -> ! {
    let memoria = win::mem_mb_propia();
    unsafe { DestroyWindow(h); }
    println!("{{\"t\":\"ajustes\",\"momento\":\"cerrado\",\"memoria_mb\":{memoria:.1}}}");
    std::process::exit(0)
}

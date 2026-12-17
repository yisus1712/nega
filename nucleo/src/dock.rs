//! Prototipo de barra de tareas en Rust (F7). Ventana nativa sin Chromium.
//!   nega-nucleo.exe --dock [--segundos S]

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
const WS_EX_LAYERED: u32 = 0x0008_0000;
const SW_SHOW: i32 = 5;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_TIMER: u32 = 0x0113;
const PM_REMOVE: u32 = 0x0001;
const PS_SOLID: i32 = 0;
const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_RIGHT: u32 = 0x0002;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DEFAULT_CHARSET: u32 = 1;
const FF_DONTCARE: u32 = 0;
const CLEARTYPE_QUALITY: u32 = 5;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const HWND_TOPMOST: isize = -1;
const LWA_ALPHA: u32 = 0x0000_0002;
const DI_NORMAL: u32 = 0x0003;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONUP: u32 = 0x0205;
const GWL_EXSTYLE: i32 = -20;
const WM_GETICON: u32 = 0x007F;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const SW_RESTORE: i32 = 9;
const SW_MINIMIZE: i32 = 6;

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
extern "system" {
    fn GetModuleHandleW(nombre: *const u16) -> isize;
    fn GetLocalTime(st: *mut SYSTEMTIME);
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
}

#[repr(C)]
struct SYSTEMTIME {
    wYear: u16, wMonth: u16, wDayOfWeek: u16, wDay: u16,
    wHour: u16, wMinute: u16, wSecond: u16, wMilliseconds: u16,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        ex: u32, clase: *const u16, titulo: *const u16, estilo: u32,
        x: i32, y: i32, w: i32, h: i32, padre: HWND, menu: isize, inst: isize, param: *mut c_void,
    ) -> HWND;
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
    fn SetTimer(h: HWND, id: usize, ms: u32, cb: *const c_void) -> usize;
    fn KillTimer(h: HWND, id: usize) -> i32;
    fn SetWindowPos(h: HWND, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetCursorPos(pt: *mut win::POINT) -> i32;
    fn LoadCursorW(inst: isize, nombre: *const u16) -> isize;
    fn SetLayeredWindowAttributes(h: HWND, key: u32, alpha: u8, flags: u32) -> i32;
    fn DrawIconEx(hdc: HDC, x: i32, y: i32, icono: isize, w: i32, h: i32, paso: u32, pincel: isize, accion: u32) -> i32;
    fn IsWindowVisible(h: HWND) -> i32;
    fn GetWindowTextW(h: HWND, buf: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
    fn GetWindowLongW(h: HWND, idx: i32) -> i32;
    fn SetForegroundWindow(h: HWND) -> i32;
    fn GetForegroundWindow() -> HWND;
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn PostMessageW(h: HWND, msg: u32, w: usize, l: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(c: COLORREF) -> HGDIOBJ;
    fn CreatePen(estilo: i32, grosor: i32, c: COLORREF) -> HGDIOBJ;
    fn CreateFontW(alto: i32, ancho: i32, escap: i32, orient: i32, peso: i32, cursiva: u32, subrayado: u32, tachado: u32, juego: u32, salida: u32, recorte: u32, calidad: u32, paso: u32, cara: *const u16) -> HGDIOBJ;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
    fn FillRect(hdc: HDC, r: *const win::RECT, pincel: HGDIOBJ) -> i32;
    fn SetBkMode(hdc: HDC, modo: i32) -> i32;
    fn SetTextColor(hdc: HDC, c: COLORREF) -> COLORREF;
    fn DrawTextW(hdc: HDC, texto: *const u16, largo: i32, r: *mut win::RECT, flags: u32) -> i32;
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateCompatibleBitmap(hdc: HDC, w: i32, h: i32) -> HGDIOBJ;
    fn BitBlt(hdc_dest: HDC, x: i32, y: i32, w: i32, h: i32, hdc_src: HDC, xsrc: i32, ysrc: i32, rop: u32) -> i32;
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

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

// Estado de animación
static ANIMANDO: Mutex<bool> = Mutex::new(false);
static PROGRESO: Mutex<f64> = Mutex::new(0.0);
static INICIO_ANIM: Mutex<Option<Instant>> = Mutex::new(None);

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 800, bottom: 60 });
            let ancho_v = r.right - r.left;
            let alto_v = r.bottom - r.top;
            // fondo oscuro
            unsafe {
                let br = CreateSolidBrush(rgb(18, 20, 26));
                let rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v };
                FillRect(hdc, &rr, br);
                DeleteObject(br);
            }
            // borde superior
            unsafe {
                let pen = CreatePen(PS_SOLID, 1, rgb(44, 50, 60));
                let op = SelectObject(hdc, pen);
                let rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: 1 };
                // línea
                let br = CreateSolidBrush(rgb(44, 50, 60));
                FillRect(hdc, &rr, br);
                DeleteObject(br);
                SelectObject(hdc, op);
                DeleteObject(pen);
            }
            // iconos: apps ancladas + ventanas abiertas
            let apps = APPS_DOCK.lock().unwrap().clone();
            let running = RUNNING.lock().unwrap().clone();
            let icon_size = 36i32;
            let gap = 12i32;
            let start_x = 16i32;
            let y_icon = (alto_v - icon_size) / 2;
            let mut x = start_x;
            // pinned apps
            for (name, _id, icon) in &apps {
                let caja = win::RECT { left: x, top: y_icon, right: x + icon_size, bottom: y_icon + icon_size };
                unsafe { let br = CreateSolidBrush(rgb(30, 34, 42)); FillRect(hdc, &caja, br); DeleteObject(br); }
                let low = icon.to_lowercase();
                if low.ends_with(".png") {
                    crate::menu::dibujar_png_pub(hdc, x + 2, y_icon + 2, icon_size - 4, icon);
                } else if low.ends_with(".exe") || low.ends_with(".ico") {
                    let hicon = crate::menu::icono_de_pub(icon);
                    if hicon != 0 { unsafe { DrawIconEx(hdc, x + 2, y_icon + 2, hicon, icon_size - 4, icon_size - 4, 0, 0, DI_NORMAL); } }
                    else { let ini = name.chars().next().unwrap_or('?').to_uppercase().to_string(); texto(hdc, &ini, caja, 16, 700, rgb(255,255,255), DT_CENTER | DT_VCENTER | DT_SINGLELINE); }
                } else {
                    let (cr, cg, cb) = crate::menu::color_de_pub(name);
                    unsafe { let br = CreateSolidBrush(rgb(cr, cg, cb)); FillRect(hdc, &caja, br); DeleteObject(br); }
                    let ini = name.chars().next().unwrap_or('?').to_uppercase().to_string();
                    texto(hdc, &ini, caja, 16, 700, rgb(255,255,255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                x += icon_size + gap;
            }
            // separator
            if !apps.is_empty() && !running.is_empty() {
                unsafe { let br = CreateSolidBrush(rgb(60, 66, 76)); let rr = win::RECT { left: x + 2, top: y_icon + 6, right: x + 3, bottom: y_icon + icon_size - 6 }; FillRect(hdc, &rr, br); DeleteObject(br); }
                x += gap + 4;
            }
            // running windows
            for (_hwnd, title, exe) in &running {
                let caja = win::RECT { left: x, top: y_icon, right: x + icon_size, bottom: y_icon + icon_size };
                unsafe { let br = CreateSolidBrush(rgb(30, 34, 42)); FillRect(hdc, &caja, br); DeleteObject(br); }
                if exe.to_lowercase().ends_with(".exe") {
                    let hicon = crate::menu::icono_de_pub(exe);
                    if hicon != 0 { unsafe { DrawIconEx(hdc, x + 2, y_icon + 2, hicon, icon_size - 4, icon_size - 4, 0, 0, DI_NORMAL); } }
                    else { let ini = title.chars().next().unwrap_or('?').to_uppercase().to_string(); texto(hdc, &ini, caja, 16, 700, rgb(255,255,255), DT_CENTER | DT_VCENTER | DT_SINGLELINE); }
                } else {
                    let ini = title.chars().next().unwrap_or('?').to_uppercase().to_string();
                    texto(hdc, &ini, caja, 16, 700, rgb(255,255,255), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
                x += icon_size + gap;
            }
            // reloj a la derecha
            let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
            unsafe { GetLocalTime(&mut st); }
            let hora = format!("{:02}:{:02}", st.wHour, st.wMinute);
            texto(hdc, &hora, win::RECT { left: ancho_v - 70, top: 0, right: ancho_v - 8, bottom: alto_v }, 13, 600, rgb(220, 224, 230), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            EndPaint(h, &ps);
            0
        }
        WM_LBUTTONUP => {
            let x = (l as i32) & 0xFFFF;
            let apps = APPS_DOCK.lock().unwrap().clone();
            let running = RUNNING.lock().unwrap().clone();
            let icon_size = 36i32;
            let gap = 12i32;
            let start_x = 16i32;
            let mut cx = start_x;
            // pinned apps
            for (i, app) in apps.iter().enumerate() {
                if x >= cx && x < cx + icon_size {
                    let id = app.1.clone();
                    if !id.is_empty() {
                        let puerto = *PUERTO_DOCK.lock().unwrap();
                        if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                            let cuerpo = format!("{{\"a\":\"startapp\",\"id\":\"{}\"}}", id.replace('"', "\\\""));
                            let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
                        }
                    }
                    return 0;
                }
                cx += icon_size + gap;
                let _ = i;
            }
            if !apps.is_empty() && !running.is_empty() { cx += gap + 4; }
            // running windows
            for (hwnd, _, _) in &running {
                if x >= cx && x < cx + icon_size {
                    unsafe { SetForegroundWindow(*hwnd); ShowWindow(*hwnd, SW_RESTORE); }
                    return 0;
                }
                cx += icon_size + gap;
                let _ = hwnd;
            }
            0
        }
        WM_RBUTTONUP => {
            let x = (l as i32) & 0xFFFF;
            let apps = APPS_DOCK.lock().unwrap().clone();
            let running = RUNNING.lock().unwrap().clone();
            let icon_size = 36i32;
            let gap = 12i32;
            let start_x = 16i32;
            let mut cx = start_x;
            for _ in &apps { cx += icon_size + gap; }
            if !apps.is_empty() && !running.is_empty() { cx += gap + 4; }
            for (hwnd, _, _) in &running {
                if x >= cx && x < cx + icon_size {
                    // clic derecho: minimizar; con Ctrl: cerrar
                    let ctrl = unsafe { GetAsyncKeyState(0x11) } < 0; // VK_CONTROL
                    if ctrl {
                        unsafe { PostMessageW(*hwnd, 0x0010, 0, 0); } // WM_CLOSE
                    } else {
                        unsafe { ShowWindow(*hwnd, SW_MINIMIZE); }
                    }
                    return 0;
                }
                cx += icon_size + gap;
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            // animar
            let mut prog = PROGRESO.lock().unwrap();
            if let Some(ini) = *INICIO_ANIM.lock().unwrap() {
                let elapsed = ini.elapsed().as_secs_f64();
                let dur = 0.25;
                let p = (elapsed / dur).min(1.0);
                // ease-out cubic
                *prog = 1.0 - (1.0 - p).powi(3);
                if p >= 1.0 {
                    *ANIMANDO.lock().unwrap() = false;
                    KillTimer(h, 1);
                    *INICIO_ANIM.lock().unwrap() = None;
                }
            }
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}

static APPS_DOCK: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
static PUERTO_DOCK: Mutex<u16> = Mutex::new(8765);
static RUNNING: Mutex<Vec<(isize, String, String)>> = Mutex::new(Vec::new());
static AUTO_HIDE: Mutex<bool> = Mutex::new(false);
static AUTO_HIDE_MODE: Mutex<String> = Mutex::new(String::new());
static CTX_OPEN: Mutex<bool> = Mutex::new(false);
static CTX_HWND: Mutex<isize> = Mutex::new(0);
static CTX_X: Mutex<i32> = Mutex::new(0);
static CTX_Y: Mutex<i32> = Mutex::new(0);

unsafe extern "system" fn enum_cb(hwnd: HWND, _lparam: isize) -> i32 {
    if unsafe { IsWindowVisible(hwnd) } == 0 { return 1; }
    let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if ex & WS_EX_TOOLWINDOW != 0 { return 1; }
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), 256) };
    if n <= 0 { return 1; }
    let title: String = String::from_utf16_lossy(&buf[..n as usize]);
    if title.trim().is_empty() { return 1; }
    // skip our own? keep simple
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid); }
    let mut exe = String::new();
    if pid != 0 {
        let hproc = unsafe { OpenProcess(0x1000, 0, pid) }; // PROCESS_QUERY_LIMITED_INFORMATION
        if hproc != 0 {
            let mut b = [0u16; 512];
            let mut sz: u32 = 512;
            if unsafe { QueryFullProcessImageNameW(hproc, 0, b.as_mut_ptr(), &mut sz) } != 0 {
                exe = String::from_utf16_lossy(&b[..sz as usize]);
            }
            unsafe { CloseHandle(hproc); }
        }
    }
    let mut r = RUNNING.lock().unwrap();
    r.push((hwnd, title, exe));
    1
}

pub fn refrescar_ventanas() {
    RUNNING.lock().unwrap().clear();
    unsafe { win::EnumWindows(enum_cb, 0); }
}

pub fn prototipo(segundos: f64, puerto: u16) -> ! {
    let puerto = if puerto == 0 { 8765 } else { puerto };
    *PUERTO_DOCK.lock().unwrap() = puerto;
    // fetch pinned apps from backend
    if let Some(mut sesion) = http::Sesion::nueva(puerto) {
        let (code, body) = sesion.get("/api/local/startapps");
        if code == 200 {
            let pinned = crate::menu::extraer_array_por_clave(&body, "pinned");
            if !pinned.is_empty() {
                *APPS_DOCK.lock().unwrap() = pinned;
            } else {
                let apps = crate::menu::extraer_apps(&body);
                *APPS_DOCK.lock().unwrap() = apps.into_iter().take(10).collect();
            }
        }
    }
    // fetch autohide mode
    if let Some(mut sesion) = http::Sesion::nueva(puerto) {
        let (code, body) = sesion.get("/api/local/state?lite=1");
        if code == 200 {
            let mode = crate::menu::extraer_cadena_objeto(&body, "dock_autohide_mode");
            if !mode.is_empty() { *AUTO_HIDE_MODE.lock().unwrap() = mode; }
        }
    }
    // posición: barra inferior del monitor principal
    let mons = win::monitores();
    let mon = mons.iter().find(|m| m.primario).unwrap_or(&mons[0]);
    struct MB { left: i32, top: i32, right: i32, bottom: i32 }
    let mb = MB { left: mon.x, top: mon.y, right: mon.x + mon.w, bottom: mon.y + mon.h };
    let dock_h = 52;
    let dock_w = mb.right - mb.left;
    let x = mb.left;
    let y = mb.bottom - dock_h;

    let clase = ancho("NegaDockProto");
    let titulo = ancho("Nega · barra (Rust)");
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        estilo: 0,
        wndproc: wndproc as *const () as usize,
        clase_extra: 0,
        ventana_extra: 0,
        instancia: inst,
        icono: 0,
        cursor: unsafe { LoadCursorW(0, 32512 as *const u16) },
        fondo: 0,
        menu: std::ptr::null(),
        nombre_clase: clase.as_ptr(),
    };
    unsafe { RegisterClassW(&wc); }

    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            clase.as_ptr(),
            titulo.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x, y, dock_w, dock_h,
            0, 0, inst, std::ptr::null_mut(),
        )
    };
    if h == 0 {
        eprintln!("no pude crear la barra");
        std::process::exit(1);
    }
    unsafe {
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        SetTimer(h, 2, 1000, std::ptr::null());
    }

    let abierto = win::mem_mb_propia();
    println!("{{\"t\":\"dock\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1}}}");

    refrescar_ventanas();
    // sin animación por ahora
    let _ = h;

    let limite = if segundos > 0.0 { Some(Instant::now() + Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = Instant::now();
    let mut ultimo_refresh = Instant::now();
    let mut ultimo_reveal = Instant::now();
    let mut oculto = false;
    let mut iter = 0u32;
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 { terminar(h); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        if ultimo_refresh.elapsed() >= Duration::from_secs(2) {
            ultimo_refresh = Instant::now();
            refrescar_ventanas();
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
        }
        // auto-hide
        let mode = AUTO_HIDE_MODE.lock().unwrap().clone();
        if !mode.is_empty() && mode != "off" {
            let mut pt: win::POINT = unsafe { std::mem::zeroed() };
            unsafe { GetCursorPos(&mut pt); }
            let en_borde = pt.y >= mb.bottom - 3 && pt.x >= mb.left && pt.x <= mb.right;
            if en_borde {
                ultimo_reveal = Instant::now();
                if oculto {
                    oculto = false;
                    unsafe { SetWindowPos(h, 0, mb.left, mb.bottom - dock_h, dock_w, dock_h, SWP_NOZORDER | SWP_NOACTIVATE); }
                }
            } else if !oculto && ultimo_reveal.elapsed() >= Duration::from_millis(900) {
                oculto = true;
                unsafe { SetWindowPos(h, 0, mb.left, mb.bottom - 2, dock_w, dock_h, SWP_NOZORDER | SWP_NOACTIVATE); }
            }
        } else if oculto {
            oculto = false;
            unsafe { SetWindowPos(h, 0, mb.left, mb.bottom - dock_h, dock_w, dock_h, SWP_NOZORDER | SWP_NOACTIVATE); }
        }
        iter += 1;
        if let Some(t) = limite {
            if Instant::now() >= t { eprintln!("breaking at iter={iter}"); break; }
        }
        if ultimo_aviso.elapsed() >= Duration::from_secs(1) {
            ultimo_aviso = Instant::now();
            println!("{{\"t\":\"dock\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}", win::mem_mb_propia());
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    terminar(h)
}

fn terminar(h: HWND) -> ! {
    let memoria = win::mem_mb_propia();
    unsafe { DestroyWindow(h); }
    println!("{{\"t\":\"dock\",\"momento\":\"cerrado\",\"memoria_mb\":{memoria:.1}}}");
    std::process::exit(0)
}

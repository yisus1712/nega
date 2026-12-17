//! Panel nativo en Rust (F9). Ventana nativa sin Chromium.
//!   nega-nucleo.exe --panel [--port P] [--segundos S]
//!
//! Muestra los archivos de la carpeta Estante. La funcionalidad completa (notas, portapapeles,
//! control remoto) sigue en el panel web.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::fs;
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
const WM_CHAR: u32 = 0x0102;
const WM_KEYDOWN: u32 = 0x0100;
const VK_BACK: usize = 0x08;
const VK_RETURN: usize = 0x0D;
const VK_C: usize = 0x43;
const VK_V: usize = 0x56;
const VK_S: usize = 0x53;
const VK_CONTROL: usize = 0x11;
const PM_REMOVE: u32 = 0x0001;
const PS_SOLID: i32 = 0;
const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DT_RIGHT: u32 = 0x0002;
const DEFAULT_CHARSET: u32 = 1;
const FF_DONTCARE: u32 = 0;
const CLEARTYPE_QUALITY: u32 = 5;
const CF_UNICODETEXT: u32 = 13;

#[repr(C)]
struct OsVersionInfoExW {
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

#[repr(C)]
struct SystemInfo {
    w_processor_architecture: u16,
    w_reserved: u16,
    dw_page_size: u32,
    lp_minimum_application_address: *mut u8,
    lp_maximum_application_address: *mut u8,
    dw_active_processor_mask: usize,
    dw_number_of_processors: u32,
    dw_processor_type: u32,
    dw_allocation_granularity: u32,
    w_processor_level: u16,
    w_processor_revision: u16,
}

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[repr(C)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[repr(C)]
struct PAINTSTRUCT { hdc: HDC, fErase: i32, rcPaint: win::RECT, fRestore: i32, fIncUpdate: i32, rgbReserved: [u8; 32] }

#[link(name = "ntdll")]
extern "system" { fn RtlGetVersion(info: *mut OsVersionInfoExW) -> i32; }

#[link(name = "shell32")]
extern "system" { fn ShellExecuteW(hwnd: HWND, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize; }

#[link(name = "kernel32")]
extern "system" { fn GetComputerNameW(buf: *mut u16, size: *mut u32) -> i32; }

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(nombre: *const u16) -> isize;
    fn GlobalLock(mem: isize) -> *mut u16;
    fn GlobalUnlock(mem: isize) -> i32;
    fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
    fn GlobalFree(mem: isize) -> isize;
    fn GetSystemPowerStatus(out: *mut SystemPowerStatus) -> i32;
    fn GlobalMemoryStatusEx(out: *mut MemoryStatusEx) -> i32;
    fn GetSystemInfo(out: *mut SystemInfo) -> ();
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}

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
    fn OpenClipboard(h: HWND) -> i32;
    fn EnumWindows(cb: extern "system" fn(HWND, isize) -> i32, lparam: isize) -> i32;
    fn IsWindowVisible(h: HWND) -> i32;
    fn GetWindowTextW(h: HWND, buf: *mut u16, max: i32) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(format: u32) -> isize;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, mem: isize) -> isize;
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

fn rgb(r: u8, g: u8, b: u8) -> COLORREF { r as u32 | ((g as u32) << 8) | ((b as u32) << 16) }
fn ancho(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
pub fn ancho_pub(s: &str) -> Vec<u16> { ancho(s) }
static VENTANAS_TMP: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "system" fn enum_cb(h: HWND, _l: isize) -> i32 {
    unsafe {
        if IsWindowVisible(h) != 0 {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), 256);
            if n > 0 {
                let s = String::from_utf16_lossy(&buf[..n as usize]);
                if !s.trim().is_empty() {
                    VENTANAS_TMP.lock().unwrap().push(s);
                }
            }
        }
    }
    1
}

fn enumerar_ventanas() -> Vec<String> {
    VENTANAS_TMP.lock().unwrap().clear();
    unsafe { EnumWindows(enum_cb, 0); }
    VENTANAS_TMP.lock().unwrap().clone()
}

fn leer_windows() -> String {
    unsafe {
        let mut info: OsVersionInfoExW = std::mem::zeroed();
        info.dw_os_version_info_size = std::mem::size_of::<OsVersionInfoExW>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            format!("Windows {}.{} (build {})", info.dw_major_version, info.dw_minor_version, info.dw_build_number)
        } else {
            String::new()
        }
    }
}

fn leer_equipo_panel() -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let mut size = 256u32;
        if GetComputerNameW(buf.as_mut_ptr(), &mut size) != 0 {
            String::from_utf16_lossy(&buf[..size as usize])
        } else { String::new() }
    }
}

fn leer_ip() -> String {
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

fn leer_conexion() -> String {
    // ping simple a 8.8.8.8
    let salida = std::process::Command::new("ping").args(["-n", "1", "-w", "1000", "8.8.8.8"]).output();
    match salida {
        Ok(o) => if o.status.success() { "Conectado".to_string() } else { "Sin conexión".to_string() },
        Err(_) => "Desconocido".to_string(),
    }
}

fn leer_hora() -> String {
    use std::time::SystemTime;
    let now = SystemTime::now();
    let dur = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let secs = dur.as_secs();
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

fn leer_cpu_uso() -> String {
    unsafe {
        let mut idle: u64 = 0; let mut kernel: u64 = 0; let mut user: u64 = 0;
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            let total = kernel + user;
            let prev_idle = *PREV_IDLE.lock().unwrap();
            let prev_total = *PREV_TOTAL.lock().unwrap();
            *PREV_IDLE.lock().unwrap() = idle;
            *PREV_TOTAL.lock().unwrap() = total;
            if prev_total > 0 && total > prev_total {
                let diff_total = total - prev_total;
                let diff_idle = idle - prev_idle;
                let uso = 100 - (diff_idle * 100 / diff_total);
                format!("{}%", uso)
            } else {
                String::new()
            }
        } else { String::new() }
    }
}

fn leer_cpu() -> String {
    unsafe {
        let mut s: SystemInfo = std::mem::zeroed();
        GetSystemInfo(&mut s);
        format!("{} núcleos", s.dw_number_of_processors)
    }
}

fn leer_memoria() -> String {
    unsafe {
        let mut s: MemoryStatusEx = std::mem::zeroed();
        s.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut s) != 0 {
            let total = s.ull_total_phys / (1024 * 1024);
            let avail = s.ull_avail_phys / (1024 * 1024);
            let used = total - avail;
            format!("{}/{} MB ({}%)", used, total, s.dw_memory_load)
        } else {
            String::new()
        }
    }
}

fn leer_bateria() -> String {
    unsafe {
        let mut s: SystemPowerStatus = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) != 0 {
            let pct = s.battery_life_percent;
            let estado = if s.ac_line_status == 1 { "cargando" } else { "batería" };
            format!("{}% ({})", pct, estado)
        } else {
            String::new()
        }
    }
}

fn ruta_notas() -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    format!("{}\\Nega\\notas.txt", home)
}

fn mtime_notas() -> String {
    let meta = std::fs::metadata(ruta_notas()).ok();
    match meta.and_then(|m| m.modified().ok()) {
        Some(t) => {
            let dur = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            format!("{}", dur.as_secs())
        }
        None => String::new(),
    }
}

fn cargar_notas() -> String {
    std::fs::read_to_string(ruta_notas()).unwrap_or_default()
}

fn guardar_notas(s: &str) {
    let ruta = ruta_notas();
    if let Some(d) = std::path::Path::new(&ruta).parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(ruta, s);
}

fn leer_portapapeles() -> String {
    unsafe {
        if OpenClipboard(0) == 0 { return String::new(); }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = String::new();
        if h != 0 {
            let ptr = GlobalLock(h);
            if !ptr.is_null() {
                let mut i = 0;
                while *ptr.add(i) != 0 { i += 1; }
                let slice = std::slice::from_raw_parts(ptr, i);
                out = String::from_utf16_lossy(slice);
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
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

static ARCHIVOS: Mutex<Vec<(String, u64, u64)>> = Mutex::new(Vec::new());
static RECIBIDOS: Mutex<Vec<(String, u64, u64)>> = Mutex::new(Vec::new());
static BATERIA: Mutex<String> = Mutex::new(String::new());
static VENTANAS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MEMORIA: Mutex<String> = Mutex::new(String::new());
static CPU: Mutex<String> = Mutex::new(String::new());
static CPU_USO: Mutex<String> = Mutex::new(String::new());
static PREV_IDLE: Mutex<u64> = Mutex::new(0);
static PREV_TOTAL: Mutex<u64> = Mutex::new(0);
static BUSQUEDA: Mutex<String> = Mutex::new(String::new());
static HORA: Mutex<String> = Mutex::new(String::new());
static TEMA_PANEL: Mutex<String> = Mutex::new(String::new());
static ULTIMO_GUARDADO: Mutex<String> = Mutex::new(String::new());
static NOTAS_MTIME: Mutex<String> = Mutex::new(String::new());
static ORDEN: Mutex<u8> = Mutex::new(0); // 0=nombre, 1=fecha
static CONEXION: Mutex<String> = Mutex::new(String::new());
static WINDOWS: Mutex<String> = Mutex::new(String::new());
static IP_LOCAL: Mutex<String> = Mutex::new(String::new());
static EQUIPO_PANEL: Mutex<String> = Mutex::new(String::new());
static USUARIO: Mutex<String> = Mutex::new(String::new());
static MODO_BUSQUEDA: Mutex<bool> = Mutex::new(false);
static CLIPBOARD: Mutex<String> = Mutex::new(String::new());
static NOTAS: Mutex<String> = Mutex::new(String::new());
static PUERTO_PANEL: Mutex<u16> = Mutex::new(8765);

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 700, bottom: 500 });
            let ancho_v = r.right - r.left; let alto_v = r.bottom - r.top;
            let bg = if TEMA_PANEL.lock().unwrap().clone() == "blanco" { rgb(245, 245, 245) } else { rgb(24, 27, 33) };
            unsafe { let br = CreateSolidBrush(bg); let rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v }; FillRect(hdc, &rr, br); DeleteObject(br); }
            let narch = ARCHIVOS.lock().unwrap().len();
            let nvent = VENTANAS.lock().unwrap().len();
            let nrec = RECIBIDOS.lock().unwrap().len();
            texto(hdc, &format!("Panel · Estante ({} arch, {} vent, {} rec)", narch, nvent, nrec), win::RECT { left: 20, top: 16, right: ancho_v - 140, bottom: 44 }, 18, 700, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let hora = HORA.lock().unwrap().clone();
            texto(hdc, &hora, win::RECT { left: ancho_v - 120, top: 16, right: ancho_v - 20, bottom: 44 }, 18, 700, rgb(238, 240, 244), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            let shelf = format!("{}\\Nega\\shelf", home);
            let mut y = 60i32;
            texto(hdc, &shelf, win::RECT { left: 20, top: y, right: ancho_v - 20, bottom: y + 18 }, 11, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            y += 20;
            let archivos = ARCHIVOS.lock().unwrap().clone();
            let busq = BUSQUEDA.lock().unwrap().clone();
            let modo = *MODO_BUSQUEDA.lock().unwrap();
            let orden = *ORDEN.lock().unwrap();
            let mut archivos_ord = archivos.clone();
            if orden == 1 { archivos_ord.sort_by(|a, b| b.2.cmp(&a.2)); } else { archivos_ord.sort_by(|a, b| a.0.cmp(&b.0)); }
            if modo || !busq.is_empty() {
                let label = if modo { format!("Buscar: {}_", busq) } else { format!("Filtro: {}", busq) };
                texto(hdc, &label, win::RECT { left: 20, top: y, right: ancho_v - 20, bottom: y + 20 }, 12, 600, rgb(255, 200, 100), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 22;
            }
            for (name, size, _mtime) in &archivos_ord {
                if !busq.is_empty() && !name.to_lowercase().contains(&busq.to_lowercase()) { continue; }
                let label = format!("{}  ({} bytes)", name, size);
                texto(hdc, &label, win::RECT { left: 20, top: y, right: ancho_v - 20, bottom: y + 24 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 24;
                if y > alto_v - 40 { break; }
            }
            if archivos.is_empty() {
                texto(hdc, "Sin archivos en el Estante.", win::RECT { left: 20, top: 60, right: ancho_v - 20, bottom: 84 }, 13, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            // recibidos
            let recibidos = RECIBIDOS.lock().unwrap().clone();
            if !recibidos.is_empty() {
                let ry = y + 8;
                texto(hdc, &format!("Recibidos del móvil ({}):", recibidos.len()), win::RECT { left: 20, top: ry, right: ancho_v - 20, bottom: ry + 20 }, 13, 600, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let mut ry2 = ry + 22;
                for (name, size, _mtime) in &recibidos {
                    let label = format!("{}  ({} bytes)", name, size);
                    texto(hdc, &label, win::RECT { left: 20, top: ry2, right: ancho_v - 20, bottom: ry2 + 20 }, 12, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    ry2 += 20;
                    if ry2 > alto_v - 120 { break; }
                }
                y = ry2;
            }
            // total
            let total: u64 = archivos.iter().map(|a| a.1).sum::<u64>() + recibidos.iter().map(|a| a.1).sum::<u64>();
            if total > 0 {
                texto(hdc, &format!("{} archivos · {} bytes", narch, total), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 12, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // batería
            let bat = BATERIA.lock().unwrap().clone();
            if !bat.is_empty() {
                texto(hdc, &format!("Batería: {}", bat), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // memoria
            let mem = MEMORIA.lock().unwrap().clone();
            if !mem.is_empty() {
                texto(hdc, &format!("Memoria: {}", mem), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // cpu
            let cpu = CPU.lock().unwrap().clone();
            if !cpu.is_empty() {
                let uso = CPU_USO.lock().unwrap().clone();
                texto(hdc, &format!("CPU: {} ({})", cpu, uso), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
                        // conexión
            let con = CONEXION.lock().unwrap().clone();
            if !con.is_empty() {
                texto(hdc, &format!("Red: {}", con), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // ip local
            let ip = IP_LOCAL.lock().unwrap().clone();
            if !ip.is_empty() {
                texto(hdc, &format!("IP: {}", ip), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // windows
            let winv = WINDOWS.lock().unwrap().clone();
            if !winv.is_empty() {
                texto(hdc, &winv, win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // equipo
            let eq = EQUIPO_PANEL.lock().unwrap().clone();
            if !eq.is_empty() {
                texto(hdc, &format!("Equipo: {}", eq), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // usuario
            let usr = USUARIO.lock().unwrap().clone();
            if !usr.is_empty() {
                texto(hdc, &format!("Usuario: {}", usr), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 28 }, 13, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 28;
            }
            // ventanas abiertas
            let vents = VENTANAS.lock().unwrap().clone();
            if !vents.is_empty() {
                texto(hdc, &format!("{} ventanas abiertas", vents.len()), win::RECT { left: 20, top: y + 8, right: ancho_v - 20, bottom: y + 24 }, 12, 600, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                y += 24;
                let vy = y + 8;
                texto(hdc, "Ventanas abiertas:", win::RECT { left: 20, top: vy, right: ancho_v - 20, bottom: vy + 20 }, 13, 600, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                let mut vy2 = vy + 22;
                for v in &vents {
                    texto(hdc, v, win::RECT { left: 20, top: vy2, right: ancho_v - 20, bottom: vy2 + 18 }, 12, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    vy2 += 18;
                    if vy2 > alto_v - 80 { break; }
                }
                y = vy2;
            }
            // portapapeles
            let clip = CLIPBOARD.lock().unwrap().clone();
            let cy = (y + 20).max(60);
            texto(hdc, "Portapapeles:", win::RECT { left: 20, top: cy, right: ancho_v - 20, bottom: cy + 20 }, 13, 600, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let preview = if clip.len() > 120 { format!("{}…", &clip[..120]) } else { clip };
            texto(hdc, &preview, win::RECT { left: 20, top: cy + 22, right: ancho_v - 20, bottom: cy + 60 }, 12, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            // notas
            let ny = cy + 70;
            texto(hdc, "Notas (escribe; Ctrl+S guarda):", win::RECT { left: 20, top: ny, right: ancho_v - 20, bottom: ny + 20 }, 13, 600, rgb(238, 240, 244), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let notas = NOTAS.lock().unwrap().clone();
            let preview_n = if notas.len() > 200 { format!("{}…", &notas[..200]) } else { notas };
            texto(hdc, &preview_n, win::RECT { left: 20, top: ny + 22, right: ancho_v - 20, bottom: alto_v - 40 }, 12, 400, rgb(220, 224, 230), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            let ug = ULTIMO_GUARDADO.lock().unwrap().clone();
            if !ug.is_empty() {
                texto(hdc, &format!("Guardado: {}", ug), win::RECT { left: 20, top: alto_v - 36, right: ancho_v - 20, bottom: alto_v - 16 }, 11, 400, rgb(150, 157, 168), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            let nm = NOTAS_MTIME.lock().unwrap().clone();
            if !nm.is_empty() {
                texto(hdc, &format!("mtime: {}", nm), win::RECT { left: 20, top: alto_v - 52, right: ancho_v - 20, bottom: alto_v - 36 }, 10, 400, rgb(120, 127, 138), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            let nchars = NOTAS.lock().unwrap().len();
            texto(hdc, &format!("{} caracteres", nchars), win::RECT { left: ancho_v - 140, top: alto_v - 36, right: ancho_v - 20, bottom: alto_v - 16 }, 11, 400, rgb(150, 157, 168), DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            EndPaint(h, &ps);
            0
        }
        WM_CHAR => {
            let ch = w as u32;
            if ch == 8 {
                NOTAS.lock().unwrap().pop();
            } else if ch >= 32 {
                if let Some(c) = char::from_u32(ch) {
                    NOTAS.lock().unwrap().push(c);
                }
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == 0x53 && unsafe { GetAsyncKeyState(VK_CONTROL as i32) } >= 0 => {
            // S sin Ctrl: alternar orden
            let mut o = ORDEN.lock().unwrap();
            *o = if *o == 0 { 1 } else { 0 };
            0
        }
        WM_KEYDOWN if w == VK_S => {
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0;
            if ctrl {
                guardar_notas(&NOTAS.lock().unwrap().clone());
                *ULTIMO_GUARDADO.lock().unwrap() = leer_hora();
                *NOTAS_MTIME.lock().unwrap() = mtime_notas();
            }
            0
        }
        WM_KEYDOWN if w == VK_V => {
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0;
            if ctrl {
                unsafe {
                    if OpenClipboard(0) != 0 {
                        let h = GetClipboardData(CF_UNICODETEXT);
                        if h != 0 {
                            let ptr = GlobalLock(h);
                            if !ptr.is_null() {
                                let mut i = 0;
                                while *ptr.add(i) != 0 { i += 1; }
                                let slice = std::slice::from_raw_parts(ptr, i);
                                let texto = String::from_utf16_lossy(slice);
                                NOTAS.lock().unwrap().push_str(&texto);
                                GlobalUnlock(h);
                            }
                        }
                        CloseClipboard();
                    }
                }

            }
            0
        }
        WM_KEYDOWN if w == VK_C => {
            let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0;
            if ctrl {
                let notas = NOTAS.lock().unwrap().clone();
                unsafe {
                    if OpenClipboard(0) != 0 {
                        EmptyClipboard();
                        let bytes = (notas.len() + 1) * 2;
                        let mem = GlobalAlloc(0x0042, bytes);
                        if mem != 0 {
                            let ptr = GlobalLock(mem) as *mut u16;
                            let utf16: Vec<u16> = notas.encode_utf16().chain(std::iter::once(0)).collect();
                            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
                            GlobalUnlock(mem);
                            SetClipboardData(CF_UNICODETEXT, mem);
                        }
                        CloseClipboard();
                    }
                }
            }
            0
        }
        WM_CHAR => {
            let ch = w as u32;
            let mut modo = MODO_BUSQUEDA.lock().unwrap();
            if *modo {
                if ch == 8 { BUSQUEDA.lock().unwrap().pop(); }
                else if ch == 13 { *modo = false; }
                else if ch >= 32 { if let Some(c) = char::from_u32(ch) { BUSQUEDA.lock().unwrap().push(c); } }
            } else {
                if ch == 47 { *modo = true; BUSQUEDA.lock().unwrap().clear(); } // /
                if ch == 111 || ch == 79 { // O
                    let home = std::env::var("USERPROFILE").unwrap_or_default();
                    let shelf = format!("{}\\Nega\\shelf", home);
                    unsafe {
                        let op = crate::panel::ancho_pub("open");
                        let file = crate::panel::ancho_pub(&shelf);
                        ShellExecuteW(0, op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
                    }
                }
            }
            drop(modo);
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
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
    *PUERTO_PANEL.lock().unwrap() = puerto;
    // listar archivos de la carpeta shelf (no tenemos la ruta; usamos la del backend por HTTP no disponible)
    // Intentar leer de la carpeta por defecto
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let shelf = format!("{}\\Nega\\shelf", home);
    let mut archivos = Vec::new();
    if let Ok(entries) = fs::read_dir(&shelf) {
        for e in entries.flatten() {
            if e.path().is_file() {
                let meta = e.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()).unwrap_or(0);
                archivos.push((e.file_name().to_string_lossy().to_string(), size, mtime));
            }
        }
    }
    *ARCHIVOS.lock().unwrap() = archivos;
    // recibidos
    let received = format!("{}\\Nega\\received", home);
    let mut recibidos = Vec::new();
    if let Ok(entries) = fs::read_dir(&received) {
        for e in entries.flatten() {
            if e.path().is_file() {
                let meta = e.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()).unwrap_or(0);
                recibidos.push((e.file_name().to_string_lossy().to_string(), size, mtime));
            }
        }
    }
    *RECIBIDOS.lock().unwrap() = recibidos;
    *CLIPBOARD.lock().unwrap() = leer_portapapeles();
    *NOTAS.lock().unwrap() = cargar_notas();
    *NOTAS_MTIME.lock().unwrap() = mtime_notas();
                *BATERIA.lock().unwrap() = leer_bateria();
            *VENTANAS.lock().unwrap() = enumerar_ventanas();
            *MEMORIA.lock().unwrap() = leer_memoria();
    *CPU.lock().unwrap() = leer_cpu();
    *CPU_USO.lock().unwrap() = leer_cpu_uso();
    *HORA.lock().unwrap() = leer_hora();
    *CONEXION.lock().unwrap() = leer_conexion();
    *MEMORIA.lock().unwrap() = leer_memoria();
    *CPU.lock().unwrap() = leer_cpu();
    *CPU_USO.lock().unwrap() = leer_cpu_uso();
    *HORA.lock().unwrap() = leer_hora();
    *CONEXION.lock().unwrap() = leer_conexion();
    *CONEXION.lock().unwrap() = leer_conexion();
    *WINDOWS.lock().unwrap() = leer_windows();
    *IP_LOCAL.lock().unwrap() = leer_ip();
    *EQUIPO_PANEL.lock().unwrap() = leer_equipo_panel();
    *USUARIO.lock().unwrap() = std::env::var("USERNAME").unwrap_or_default();
    // leer tema del backend
    let puerto = *PUERTO_PANEL.lock().unwrap();
    if let Some(mut sesion) = http::Sesion::nueva(puerto) {
        let (code, body) = sesion.get("/api/local/startapps");
        if code == 200 {
            let t = crate::menu::extraer_cadena_objeto(&body, "theme");
            if !t.is_empty() { *TEMA_PANEL.lock().unwrap() = t; }
        }
    }
    if TEMA_PANEL.lock().unwrap().is_empty() { *TEMA_PANEL.lock().unwrap() = "negro".to_string(); }

    let clase = ancho("NegaPanelProto");
    let titulo = ancho("Nega · Panel (Rust)");
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW { estilo: 0, wndproc: wndproc as *const () as usize, clase_extra: 0, ventana_extra: 0, instancia: inst, icono: 0, cursor: unsafe { LoadCursorW(0, 32512 as *const u16) }, fondo: 0, menu: std::ptr::null(), nombre_clase: clase.as_ptr() };
    unsafe { RegisterClassW(&wc); }
    let w = 700; let hgt = 500;
    let mons = win::monitores();
    let mon = mons.iter().find(|m| m.primario).unwrap_or(&mons[0]);
    let x = mon.x + (mon.w - w) / 2;
    let y = mon.y + (mon.h - hgt) / 2;
    let hh = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, clase.as_ptr(), titulo.as_ptr(), WS_POPUP | WS_VISIBLE, x, y, w, hgt, 0, 0, inst, std::ptr::null_mut()) };
    if hh == 0 { eprintln!("no pude crear panel"); std::process::exit(1); }
    unsafe { ShowWindow(hh, SW_SHOW); UpdateWindow(hh); InvalidateRect(hh, std::ptr::null(), 0); }

    let abierto = win::mem_mb_propia();
    println!("{{\"t\":\"panel\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1}}}");

    let limite = if segundos > 0.0 { Some(Instant::now() + Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = Instant::now();
    let mut refresh_counter = 0u32;
    let mut save_counter = 0u32;
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 { terminar(hh); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        if let Some(t) = limite { if Instant::now() >= t { break; } }
        if ultimo_aviso.elapsed() >= Duration::from_secs(1) {
            ultimo_aviso = Instant::now();
            *CLIPBOARD.lock().unwrap() = leer_portapapeles();
                        *BATERIA.lock().unwrap() = leer_bateria();
            *VENTANAS.lock().unwrap() = enumerar_ventanas();
            *MEMORIA.lock().unwrap() = leer_memoria();
    *CPU.lock().unwrap() = leer_cpu();
    *CPU_USO.lock().unwrap() = leer_cpu_uso();
    *HORA.lock().unwrap() = leer_hora();
    *CONEXION.lock().unwrap() = leer_conexion();
    *MEMORIA.lock().unwrap() = leer_memoria();
    *CPU.lock().unwrap() = leer_cpu();
    *CPU_USO.lock().unwrap() = leer_cpu_uso();
    *HORA.lock().unwrap() = leer_hora();
    *CONEXION.lock().unwrap() = leer_conexion();
            refresh_counter += 1;
            save_counter += 1;
            if save_counter >= 10 {
                save_counter = 0;
                guardar_notas(&NOTAS.lock().unwrap().clone());
                *ULTIMO_GUARDADO.lock().unwrap() = leer_hora();
                *NOTAS_MTIME.lock().unwrap() = mtime_notas();
            }
            if refresh_counter >= 5 {
                refresh_counter = 0;
                // releer archivos
                let home = std::env::var("USERPROFILE").unwrap_or_default();
                let shelf = format!("{}\\Nega\\shelf", home);
                let mut archivos = Vec::new();
                if let Ok(entries) = fs::read_dir(&shelf) {
                    for e in entries.flatten() {
                        if e.path().is_file() {
                            let meta = e.metadata().ok();
                            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                            let mtime = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()).unwrap_or(0);
                            archivos.push((e.file_name().to_string_lossy().to_string(), size, mtime));
                        }
                    }
                }
                *ARCHIVOS.lock().unwrap() = archivos;
                let received = format!("{}\\Nega\\received", home);
                let mut recibidos = Vec::new();
                if let Ok(entries) = fs::read_dir(&received) {
                    for e in entries.flatten() {
                        if e.path().is_file() {
                            let meta = e.metadata().ok();
                            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                            let mtime = meta.as_ref().and_then(|m| m.modified().ok()).map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()).unwrap_or(0);
                            recibidos.push((e.file_name().to_string_lossy().to_string(), size, mtime));
                        }
                    }
                }
                *RECIBIDOS.lock().unwrap() = recibidos;
            }
            unsafe { InvalidateRect(hh, std::ptr::null(), 0); }
            println!("{{\"t\":\"panel\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}", win::mem_mb_propia());
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    terminar(hh)
}

fn terminar(h: HWND) -> ! {
    let memoria = win::mem_mb_propia();
    unsafe { DestroyWindow(h); }
    println!("{{\"t\":\"panel\",\"momento\":\"cerrado\",\"memoria_mb\":{memoria:.1}}}");
    std::process::exit(0)
}

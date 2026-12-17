//! Prototipo de isla en Rust (F8). Ventana nativa sin Chromium.
//!   nega-nucleo.exe --isla [--segundos S]

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;

use crate::bandeja::{Msg, WNDCLASSW};
use crate::win;

pub type HWND = isize;
pub type HDC = isize;
pub type HGDIOBJ = isize;
pub type COLORREF = u32;

const PS_SOLID: i32 = 0;
const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const SW_SHOW: i32 = 5;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const PM_REMOVE: u32 = 0x0001;
const TRANSPARENT: i32 = 1;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DEFAULT_CHARSET: u32 = 1;
const FF_DONTCARE: u32 = 0;
const CLEARTYPE_QUALITY: u32 = 5;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOSIZE: u32 = 0x0001;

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
    fn LoadCursorW(inst: isize, nombre: *const u16) -> isize;
}

#[repr(C)]
struct SYSTEMTIME {
    wYear: u16, wMonth: u16, wDayOfWeek: u16, wDay: u16,
    wHour: u16, wMinute: u16, wSecond: u16, wMilliseconds: u16,
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(c: COLORREF) -> HGDIOBJ;
    fn CreatePen(estilo: i32, grosor: i32, c: COLORREF) -> HGDIOBJ;
    fn RoundRect(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> i32;
    fn CreateFontW(alto: i32, ancho: i32, escap: i32, orient: i32, peso: i32, cursiva: u32, subrayado: u32, tachado: u32, juego: u32, salida: u32, recorte: u32, calidad: u32, paso: u32, cara: *const u16) -> HGDIOBJ;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
    fn FillRect(hdc: HDC, r: *const win::RECT, pincel: HGDIOBJ) -> i32;
    fn SetBkMode(hdc: HDC, modo: i32) -> i32;
    fn SetTextColor(hdc: HDC, c: COLORREF) -> COLORREF;
    fn DrawTextW(hdc: HDC, texto: *const u16, largo: i32, r: *mut win::RECT, flags: u32) -> i32;
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
    fn SetWindowRgn(h: HWND, rgn: isize, redraw: i32) -> i32;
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

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 348, bottom: 440 });
            let ancho_v = r.right - r.left;
            let alto_v = r.bottom - r.top;
            unsafe {
                let br = CreateSolidBrush(rgb(18, 20, 26));
                let rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v };
                FillRect(hdc, &rr, br);
                DeleteObject(br);
            }
            // fondo píldora
            unsafe {
                let br = CreateSolidBrush(rgb(18, 20, 26));
                let _rr = win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v };
                // rounded via region already; fill
                // use round rect
                let pen = CreatePen(PS_SOLID, 1, rgb(44, 50, 60));
                let ob = SelectObject(hdc, br);
                let op = SelectObject(hdc, pen);
                RoundRect(hdc, 0, 0, ancho_v, alto_v, 24, 24);
                SelectObject(hdc, ob);
                SelectObject(hdc, op);
                DeleteObject(br);
                DeleteObject(pen);
            }
            let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
            unsafe { GetLocalTime(&mut st); }
            let hora = format!("{:02}:{:02}", st.wHour, st.wMinute);
            texto(hdc, &hora, win::RECT { left: 0, top: 0, right: ancho_v, bottom: alto_v }, 14, 700, rgb(220, 224, 230), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}

pub fn prototipo(segundos: f64) -> ! {
    let mons = win::monitores();
    let mon = mons.iter().find(|m| m.primario).unwrap_or(&mons[0]);
    let ancho_v = 420; let alto_v = 48;
    let x = mon.x + (mon.w - ancho_v) / 2;
    let y = mon.y + 8;
    let clase = ancho("NegaIslaProto");
    let titulo = ancho("Nega · isla (Rust)");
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
            clase.as_ptr(), titulo.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x, y, ancho_v, alto_v,
            0, 0, inst, std::ptr::null_mut(),
        )
    };
    if h == 0 { eprintln!("no pude crear la isla"); std::process::exit(1); }
    unsafe {
        let region = CreateRoundRectRgn(0, 0, ancho_v + 1, alto_v + 1, 24, 24);
        if region != 0 { SetWindowRgn(h, region, 1); }
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        InvalidateRect(h, std::ptr::null(), 0);
    }
    let abierto = win::mem_mb_propia();
    println!("{{\"t\":\"isla\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1}}}");

    let limite = if segundos > 0.0 { Some(std::time::Instant::now() + std::time::Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = std::time::Instant::now();
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 { terminar(h); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        if let Some(t) = limite { if std::time::Instant::now() >= t { break; } }
        if ultimo_aviso.elapsed() >= std::time::Duration::from_secs(1) {
            ultimo_aviso = std::time::Instant::now();
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            println!("{{\"t\":\"isla\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}", win::mem_mb_propia());
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    terminar(h)
}

fn terminar(h: HWND) -> ! {
    let memoria = win::mem_mb_propia();
    unsafe { DestroyWindow(h); }
    println!("{{\"t\":\"isla\",\"momento\":\"cerrado\",\"memoria_mb\":{memoria:.1}}}");
    std::process::exit(0)
}

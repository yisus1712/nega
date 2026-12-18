//! Prototipo del menú de Inicio dibujado por Nega, sin Chromium ni WebView.
//!
//! Una sola ventana nativa (Win32 + GDI) que pinta el mismo panel oscuro del menú de Inicio de
//! Nega. Sirve para medir lo único que importa antes de portar nada: cuánta memoria cuesta una
//! ventana de Nega cuando la dibuja Rust en vez de Electron.
//!
//!   nega-nucleo.exe --prototipo [--segundos S]
//!
//! Sin dependencias: solo `user32` y `gdi32`. La ventana se dibuja con una región redondeada, así
//! que no hay marco de Windows que pueda salir blanco.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::http;

use crate::bandeja::{Msg, WNDCLASSW};
use crate::win;

pub type HDC = isize;
pub type HWND = isize;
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
const WM_KEYDOWN: u32 = 0x0100;
const VK_ESCAPE: usize = 0x1B;
const VK_BACK: usize = 0x08;
const VK_RETURN: usize = 0x0D;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;
const WM_CHAR: u32 = 0x0102;
const WM_LBUTTONUP: u32 = 0x0202;
const WH_MOUSE_LL: i32 = 14;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_RBUTTONUP: u32 = 0x0205;
const DI_NORMAL: u32 = 0x0003;
const PM_REMOVE: u32 = 0x0001;
const PS_SOLID: i32 = 0;
const DT_END_ELLIPSIS: u32 = 0x8000;
const WM_MOUSEMOVE_M: u32 = 0x0200;
const WM_MOUSEWHEEL_M: u32 = 0x020A;

#[link(name = "gdi32")]
extern "system" {
    fn SaveDC(hdc: HDC) -> i32;
    fn RestoreDC(hdc: HDC, n: i32) -> i32;
    fn IntersectClipRect(hdc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn GetStockObject(i: i32) -> HGDIOBJ;
    fn MoveToEx(hdc: HDC, x: i32, y: i32, viejo: *mut win::POINT) -> i32;
    fn LineTo(hdc: HDC, x: i32, y: i32) -> i32;
}
const TRANSPARENT: i32 = 1;
const DT_LEFT: u32 = 0x0000;
const DT_RIGHT: u32 = 0x0002;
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
extern "system" {
    fn GetModuleHandleW(nombre: *const u16) -> isize;
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        clase: *const u16,
        titulo: *const u16,
        estilo: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        padre: HWND,
        menu: isize,
        inst: isize,
        param: *mut c_void,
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
    fn SetWindowRgn(h: HWND, region: isize, repintar: i32) -> i32;
    fn LoadCursorW(inst: isize, nombre: *const u16) -> isize;
    fn DrawIconEx(
        hdc: HDC,
        x: i32,
        y: i32,
        icono: isize,
        w: i32,
        h: i32,
        paso: u32,
        pincel: isize,
        accion: u32,
    ) -> i32;
    fn DestroyIcon(icono: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(c: COLORREF) -> HGDIOBJ;
    fn CreatePen(estilo: i32, grosor: i32, c: COLORREF) -> HGDIOBJ;
    fn CreateFontW(
        alto: i32,
        ancho: i32,
        escap: i32,
        orient: i32,
        peso: i32,
        cursiva: u32,
        subrayado: u32,
        tachado: u32,
        juego: u32,
        salida: u32,
        recorte: u32,
        calidad: u32,
        paso: u32,
        cara: *const u16,
    ) -> HGDIOBJ;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
    fn FillRect(hdc: HDC, r: *const win::RECT, pincel: HGDIOBJ) -> i32;
    fn FrameRect(hdc: HDC, r: *const win::RECT, pincel: HGDIOBJ) -> i32;
    fn RoundRect(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> i32;
    fn Ellipse(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32) -> i32;
    fn SetBkMode(hdc: HDC, modo: i32) -> i32;
    fn SetTextColor(hdc: HDC, c: COLORREF) -> COLORREF;
    fn DrawTextW(hdc: HDC, texto: *const u16, largo: i32, r: *mut win::RECT, flags: u32) -> i32;
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn GetDC(h: HWND) -> HDC;
    fn ReleaseDC(h: HWND, hdc: HDC) -> i32;
    fn BitBlt(hdc_dest: HDC, x: i32, y: i32, w: i32, h: i32, hdc_src: HDC, xsrc: i32, ysrc: i32, rop: u32) -> i32;
    fn SetDIBitsToDevice(hdc: HDC, xdest: i32, ydest: i32, w: u32, h: u32, xsrc: i32, ysrc: i32, start: u32, lines: u32, bits: *const c_void, bmi: *const c_void, coloruse: u32) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SetWindowsHookExW(id: i32, proc: *const c_void, inst: isize, thread: u32) -> isize;
    fn UnhookWindowsHookEx(hook: isize) -> i32;
    fn CallNextHookEx(hook: isize, code: i32, w: usize, l: isize) -> isize;
    fn GetWindowRect(h: HWND, r: *mut win::RECT) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ExtractIconExW(
        fichero: *const u16,
        indice: i32,
        iconos_grandes: *mut isize,
        iconos_pequenos: *mut isize,
        cantidad: u32,
    ) -> u32;
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn caja(hdc: HDC, r: win::RECT, radio: i32, relleno: COLORREF, borde: Option<COLORREF>) {
    unsafe {
        let br = CreateSolidBrush(relleno);
        let pen = CreatePen(PS_SOLID, 1, borde.unwrap_or(relleno));
        let ob = SelectObject(hdc, br);
        let op = SelectObject(hdc, pen);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radio, radio);
        SelectObject(hdc, ob);
        SelectObject(hdc, op);
        DeleteObject(br);
        DeleteObject(pen);
    }
}

fn texto(hdc: HDC, s: &str, r: win::RECT, alto: i32, peso: i32, color: COLORREF, flags: u32) {
    unsafe {
        let t = ancho(s);
        let fuente = CreateFontW(
            alto,
            0,
            0,
            0,
            peso,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            FF_DONTCARE,
            ancho("Segoe UI Variable Text").as_ptr(),
        );
        let vieja = SelectObject(hdc, fuente);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut rr = r;
        DrawTextW(hdc, t.as_ptr(), -1, &mut rr, flags);
        SelectObject(hdc, vieja);
        DeleteObject(fuente);
    }
}

fn texto_en(hdc: HDC, s: &str, x: i32, y: i32, alto: i32, peso: i32, color: COLORREF, flags: u32) {
    texto(
        hdc,
        s,
        win::RECT { left: x, top: y, right: 660, bottom: y + alto + 6 },
        alto,
        peso,
        color,
        flags | DT_SINGLELINE | DT_VCENTER,
    );
}

struct App {
    nombre: &'static str,
    inicial: &'static str,
    color: (u8, u8, u8),
}

const APPS: [App; 11] = [
    App { nombre: "Microsoft Store", inicial: "M", color: (60, 120, 200) },
    App { nombre: "WhatsApp", inicial: "W", color: (37, 211, 102) },
    App { nombre: "Paint", inicial: "P", color: (80, 160, 220) },
    App { nombre: "Bloc de notas", inicial: "B", color: (90, 150, 210) },
    App { nombre: "Explorador de ...", inicial: "E", color: (240, 190, 60) },
    App { nombre: "Brave", inicial: "B", color: (250, 90, 40) },
    App { nombre: "Discord", inicial: "D", color: (88, 101, 242) },
    App { nombre: "Steam", inicial: "S", color: (40, 90, 150) },
    App { nombre: "Calculadora", inicial: "C", color: (120, 150, 190) },
    App { nombre: "Outlook", inicial: "O", color: (40, 110, 200) },
    App { nombre: "OBS Studio", inicial: "O", color: (40, 40, 46) },
];

fn pintar(hdc: HDC, w: i32, h: i32) {
    let fondo = win::RECT { left: 0, top: 0, right: w, bottom: h };
    unsafe {
        let br = CreateSolidBrush(rgb(14, 17, 23));
        FillRect(hdc, &fondo, br);
        DeleteObject(br);
    }
    let panel = win::RECT { left: 1, top: 1, right: w - 1, bottom: h - 1 };
    caja(hdc, panel, 44, rgb(16, 19, 25), Some(rgb(44, 50, 60)));

    // buscador
    caja(
        hdc,
        win::RECT { left: 28, top: 28, right: w - 28, bottom: 68 },
        40,
        rgb(28, 32, 40),
        Some(rgb(52, 58, 68)),
    );
    texto_en(hdc, "Busca apps, ajustes o archivos", 74, 33, 15, 400, rgb(150, 157, 168), DT_LEFT);

    // secciones
    texto_en(hdc, "Ancladas", 30, 88, 15, 600, rgb(238, 240, 244), DT_LEFT);
    texto(
        hdc,
        "Todas las apps ›",
        win::RECT { left: 0, top: 88, right: w - 30, bottom: 108 },
        15,
        400,
        rgb(150, 157, 168),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
    );

    // rejilla de 6 columnas
    let mut col = 0;
    let mut fila = 0;
    for a in APPS.iter() {
        let x = 30 + col * 100;
        let y = 120 + fila * 110;
        caja(
            hdc,
            win::RECT { left: x + 25, top: y, right: x + 75, bottom: y + 50 },
            16,
            rgb(a.color.0, a.color.1, a.color.2),
            None,
        );
        texto(
            hdc,
            a.inicial,
            win::RECT { left: x + 25, top: y, right: x + 75, bottom: y + 50 },
            20,
            700,
            rgb(255, 255, 255),
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        texto(
            hdc,
            a.nombre,
            win::RECT { left: x, top: y + 56, right: x + 100, bottom: y + 74 },
            12,
            400,
            rgb(220, 224, 230),
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        col += 1;
        if col == 6 {
            col = 0;
            fila += 1;
        }
    }

    // pie
    let linea = win::RECT { left: 1, top: h - 62, right: w - 1, bottom: h - 61 };
    unsafe {
        let br = CreateSolidBrush(rgb(40, 45, 54));
        FillRect(hdc, &linea, br);
        DeleteObject(br);
    }
    unsafe {
        let br = CreateSolidBrush(rgb(120, 180, 220));
        let op = SelectObject(hdc, br);
        Ellipse(hdc, 30, h - 45, 60, h - 15);
        SelectObject(hdc, op);
        DeleteObject(br);
    }
    texto(
        hdc,
        "J",
        win::RECT { left: 30, top: h - 45, right: 60, bottom: h - 15 },
        15,
        700,
        rgb(20, 24, 30),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
    );
    texto_en(hdc, "jesus", 72, h - 40, 14, 400, rgb(225, 228, 233), DT_LEFT);
    texto(
        hdc,
        "⏻",
        win::RECT { left: 0, top: h - 45, right: w - 30, bottom: h - 15 },
        18,
        400,
        rgb(225, 228, 233),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
    );
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 660, bottom: 700 });
            pintar(hdc, r.right - r.left, r.bottom - r.top);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_KEYDOWN if w == VK_ESCAPE => {
            DestroyWindow(h);
            0
        }
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Abre el menú de Inicio de prueba y devuelve cuánta memoria privada cuesta tenerlo abierto.
/// Imprime JSON por stdout: memoria privada y RSS al abrir y al cerrar.
pub fn prototipo(segundos: f64) -> ! {
    let clase = ancho("NegaPrototipoMenu");
    let titulo = ancho("Nega · Inicio (Rust)");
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
    unsafe {
        RegisterClassW(&wc);
    }
    let ancho_v = 660;
    let alto_v = 700;
    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            clase.as_ptr(),
            titulo.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            120,
            90,
            ancho_v,
            alto_v,
            0,
            0,
            inst,
            std::ptr::null_mut(),
        )
    };
    if h == 0 {
        eprintln!("no pude crear la ventana del prototipo");
        std::process::exit(1);
    }
    unsafe {
        let region = CreateRoundRectRgn(0, 0, ancho_v + 1, alto_v + 1, 44, 44);
        if region != 0 {
            SetWindowRgn(h, region, 1);
        }
        ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        InvalidateRect(h, std::ptr::null(), 0);
    }

    let abierto = win::mem_mb_propia();
    println!(
        "{{\"t\":\"prototipo\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1}}}"
    );

    let limite = if segundos > 0.0 { Some(Instant::now() + Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = Instant::now();
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        while unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 {
                // WM_QUIT
                terminar(h);
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(t) = limite {
            if Instant::now() >= t {
                break;
            }
        }
        if ultimo_aviso.elapsed() >= Duration::from_secs(1) {
            ultimo_aviso = Instant::now();
            println!(
                "{{\"t\":\"prototipo\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}",
                win::mem_mb_propia()
            );
        }
        crate::win::esperar_mensajes(16);
    }
    terminar(h)
}

fn terminar(h: HWND) -> ! {
    let memoria = win::mem_mb_propia();
    unsafe {
        DestroyWindow(h);
    }
    println!("{{\"t\":\"prototipo\",\"momento\":\"cerrado\",\"memoria_mb\":{memoria:.1}}}");
    std::process::exit(0)
}
// ---------- menu real ----------
pub(crate) static APPS_REAL: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
pub(crate) static USUARIO_REAL: Mutex<String> = Mutex::new(String::new());
/// Foto de la cuenta de Windows (ruta a un .jpg/.png), vacía si no tiene.
pub(crate) static AVATAR_REAL: Mutex<String> = Mutex::new(String::new());
static BUSQUEDA: Mutex<String> = Mutex::new(String::new());
static SELECCION: Mutex<usize> = Mutex::new(0);
pub(crate) static PUERTO_REAL: Mutex<u16> = Mutex::new(8765);
pub(crate) static PINNED_REAL: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
pub(crate) static RECENT_REAL: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
static VIEW_ALL: Mutex<bool> = Mutex::new(false);
pub(crate) static THEME: Mutex<String> = Mutex::new(String::new());
pub(crate) static ACCENT: Mutex<String> = Mutex::new(String::new());
static POWER_MENU_OPEN: Mutex<bool> = Mutex::new(false);
static FLAT: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());
static ITEM_RECTS: Mutex<Vec<(i32, i32, i32, i32, usize)>> = Mutex::new(Vec::new());
static BTN_RECTS: Mutex<Vec<(i32, i32, i32, i32, String)>> = Mutex::new(Vec::new());
static HWND_MENU: Mutex<isize> = Mutex::new(0);

pub fn extraer_cadena_objeto(obj: &str, clave: &str) -> String {
    let patron = format!("\"{}\":", clave);
    if let Some(pos) = obj.find(&patron) {
        let resto = obj[pos + patron.len()..].trim_start();
        if resto.starts_with('"') {
            let barra = char::from(92);
            let mut out = String::new();
            let mut chars = resto[1..].chars();
            while let Some(c) = chars.next() {
                if c == barra {
                    match chars.next() {
                        Some('n') => out.push(char::from(10)),
                        Some('t') => out.push(char::from(9)),
                        Some('"') => out.push('"'),
                        Some(x) if x == barra => out.push(barra),
                        Some('/') => out.push('/'),
                        // aiohttp manda el JSON con ensure_ascii: «Música» llega como M\u00fasica
                        Some('u') => {
                            let hex: String = chars.by_ref().take(4).collect();
                            let mut cp = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                            if (0xD800..0xDC00).contains(&cp) {
                                // par sustituto (emoji y similares): \uD83D\uDE00
                                let resto: String = chars.clone().take(6).collect();
                                if resto.starts_with("\\u") {
                                    if let Ok(bajo) = u32::from_str_radix(&resto[2..6], 16) {
                                        if (0xDC00..0xE000).contains(&bajo) {
                                            for _ in 0..6 { chars.next(); }
                                            cp = 0x10000 + ((cp - 0xD800) << 10) + (bajo - 0xDC00);
                                        }
                                    }
                                }
                            }
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        Some(other) => out.push(other),
                        None => break,
                    }
                } else if c == '"' { break; }
                else { out.push(c); }
            }
            return out;
        }
    }
    String::new()
}

pub fn extraer_array_por_clave(json: &str, clave: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let key = format!("\"{}\"", clave);
    let idx = match json.find(&key) { Some(i) => i, None => return out };
    let after = &json[idx + key.len()..];
    let arr_start = match after.find('[') { Some(i) => i, None => return out };
    let arr = &after[arr_start..];
    let mut depth = 0; let mut end = arr.len();
    for (i, c) in arr.char_indices() {
        match c { '[' => depth += 1, ']' => { depth -= 1; if depth == 0 { end = i; break; } } _ => {} }
    }
    let contenido = &arr[1..end];
    let bytes = contenido.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut d = 0; let mut j = i;
            while j < bytes.len() {
                if bytes[j] == b'{' { d += 1; }
                else if bytes[j] == b'}' { d -= 1; if d == 0 { break; } }
                j += 1;
            }
            if j < bytes.len() {
                let obj = &contenido[i..=j];
                let name = extraer_cadena_objeto(obj, "name");
                let id = extraer_cadena_objeto(obj, "id");
                let icon = extraer_cadena_objeto(obj, "icon");
                if !name.is_empty() { out.push((name, id, icon)); }
                i = j + 1; continue;
            } else { break; }
        }
        i += 1;
    }
    out
}

pub fn extraer_apps(json: &str) -> Vec<(String, String, String)> {
    extraer_array_por_clave(json, "apps")
}
pub fn color_de_pub(nombre: &str) -> (u8, u8, u8) { color_de(nombre) }
fn color_de(nombre: &str) -> (u8, u8, u8) {
    let paleta: [(u8, u8, u8); 8] = [
        (60, 120, 200), (37, 211, 102), (250, 90, 40), (88, 101, 242),
        (240, 190, 60), (40, 110, 200), (120, 150, 190), (90, 150, 210),
    ];
    let mut h: u32 = 5381;
    for b in nombre.bytes() { h = h.wrapping_mul(33).wrapping_add(b as u32); }
    paleta[(h as usize) % paleta.len()]
}

fn apps_filtradas() -> Vec<(String, String, String)> {
    let q = BUSQUEDA.lock().unwrap().to_lowercase();
    let apps = APPS_REAL.lock().unwrap();
    if q.is_empty() {
        return apps.clone();
    }
    apps.iter().filter(|a| a.0.to_lowercase().contains(&q)).cloned().collect()
}

/// Escapa un texto para meterlo entre comillas en JSON. Los id de las apps de escritorio son rutas
/// con «\\»: sin escaparlas el backend recibía JSON roto y la app no se abría.
pub fn json_texto(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Manda una acción al backend sin parar la ventana: el menú se oculta al momento y la petición
/// (abrir una app puede tardar) sigue en otro hilo.
fn accion_async(cuerpo: String) {
    let puerto = *PUERTO_REAL.lock().unwrap();
    std::thread::spawn(move || {
        match http::Sesion::nueva(puerto) {
            Some(mut sesion) => {
                let r = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
                registro(&format!("accion {cuerpo} -> {}", r));
            }
            None => registro(&format!("accion {cuerpo} -> sin conexión")),
        }
    });
}

fn lanzar_seleccionada() {
    let id = {
        let flat = FLAT.lock().unwrap();
        let sel = *SELECCION.lock().unwrap();
        match flat.get(sel) { Some(a) if !a.1.is_empty() => a.1.clone(), _ => return }
    };
    accion_async(format!("{{\"a\":\"startapp\",\"id\":\"{}\"}}", json_texto(&id)));
}

static ICON_CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, isize>>> = std::sync::OnceLock::new();
fn icon_cache() -> &'static Mutex<std::collections::HashMap<String, isize>> {
    ICON_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub fn icono_de_pub(ruta: &str) -> isize { icono_de(ruta) }
fn icono_de(ruta: &str) -> isize {
    if ruta.is_empty() { return 0; }
    let low = ruta.to_lowercase();
    if !(low.ends_with(".exe") || low.ends_with(".ico")) { return 0; }
    // cache
    {
        let c = icon_cache().lock().unwrap();
        if let Some(&h) = c.get(ruta) { return h; }
    }
    // extract
    let mut hicon: isize = 0;
    unsafe {
        let wpath: Vec<u16> = ruta.encode_utf16().chain(std::iter::once(0)).collect();
        // 48 px de verdad: ExtractIconEx da el de 32 y a 42 px se veía borroso
        let mut id: u32 = 0;
        if PrivateExtractIconsW(wpath.as_ptr(), 0, 48, 48, &mut hicon, &mut id, 1, 0) == 0 || hicon == -1 {
            hicon = 0;
            ExtractIconExW(wpath.as_ptr(), 0, &mut hicon, std::ptr::null_mut(), 1);
        }
    }
    let mut c = icon_cache().lock().unwrap();
    c.insert(ruta.to_string(), hicon);
    hicon
}

static PNG_CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, (u32, u32, Vec<u8>)>>> = std::sync::OnceLock::new();
fn png_cache() -> &'static Mutex<std::collections::HashMap<String, (u32, u32, Vec<u8>)>> {
    PNG_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// PNG decodificado (BGRA, alfa sin premultiplicar), una vez por archivo.
fn png_decodificado(ruta: &str) -> Option<(u32, u32, Vec<u8>)> {
    {
        let c = png_cache().lock().unwrap();
        if let Some(v) = c.get(ruta) {
            return Some(v.clone());
        }
    }
    match crate::wic::decode(ruta) {
        Ok(v) => {
            let mut c = png_cache().lock().unwrap();
            c.insert(ruta.to_string(), v.clone());
            Some(v)
        }
        Err(_) => None,
    }
}

/// Reduce a `tam`×`tam` promediando todos los píxeles que caen en cada uno (no «vecino más
/// próximo», que dejaba los iconos dentados) y premultiplica el alfa, que es lo que pide AlphaBlend.
fn escalar_premultiplicado(w: u32, h: u32, px: &[u8], tam: u32) -> Vec<u8> {
    let (w, h, tam) = (w as usize, h as usize, tam as usize);
    let mut out = vec![0u8; tam * tam * 4];
    for dy in 0..tam {
        let y0 = dy * h / tam;
        let y1 = (((dy + 1) * h + tam - 1) / tam).max(y0 + 1).min(h);
        for dx in 0..tam {
            let x0 = dx * w / tam;
            let x1 = (((dx + 1) * w + tam - 1) / tam).max(x0 + 1).min(w);
            let (mut b, mut g, mut r, mut al, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = (sy * w + sx) * 4;
                    let a = px[i + 3] as u32;
                    b += px[i] as u32 * a;
                    g += px[i + 1] as u32 * a;
                    r += px[i + 2] as u32 * a;
                    al += a;
                    n += 1;
                }
            }
            let o = (dy * tam + dx) * 4;
            if n > 0 {
                out[o] = (b / 255 / n) as u8;
                out[o + 1] = (g / 255 / n) as u8;
                out[o + 2] = (r / 255 / n) as u8;
                out[o + 3] = (al / n) as u8;
            }
        }
    }
    out
}

#[link(name = "msimg32")]
extern "system" {
    fn AlphaBlend(dest: HDC, xd: i32, yd: i32, wd: i32, hd: i32, src: HDC, xs: i32, ys: i32, ws: i32, hs: i32, mezcla: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateDIBSection(hdc: HDC, bmi: *const c_void, uso: u32, bits: *mut *mut c_void, seccion: isize, desplazamiento: u32) -> HGDIOBJ;
    fn CreateCompatibleBitmap(hdc: HDC, w: i32, h: i32) -> HGDIOBJ;
}
#[link(name = "user32")]
extern "system" {
    fn PrivateExtractIconsW(archivo: *const u16, indice: i32, cx: i32, cy: i32, iconos: *mut isize, ids: *mut u32, n: u32, flags: u32) -> u32;
}

// mapa de bits ya escalado y premultiplicado, por (ruta, tamaño): pintar un icono es un AlphaBlend
static BMP_CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<(String, i32), isize>>> = std::sync::OnceLock::new();

fn bitmap_png(ruta: &str, tam: i32) -> isize {
    let cache = BMP_CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let clave = (ruta.to_string(), tam);
    if let Some(&b) = cache.lock().unwrap().get(&clave) { return b; }
    let mut bmp: isize = 0;
    if let Some((w, h, px)) = png_decodificado(ruta) {
        if w > 0 && h > 0 && px.len() >= (w * h * 4) as usize {
            let datos = escalar_premultiplicado(w, h, &px, tam as u32);
            let bih = BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                width: tam, height: -tam, planes: 1, bit_count: 32, compression: 0,
                size_image: 0, x_pels_per_meter: 0, y_pels_per_meter: 0, clr_used: 0, clr_important: 0,
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            unsafe {
                bmp = CreateDIBSection(0, &bih as *const BitmapInfoHeader as *const c_void, 0, &mut bits, 0, 0);
                if bmp != 0 && !bits.is_null() {
                    std::ptr::copy_nonoverlapping(datos.as_ptr(), bits as *mut u8, datos.len());
                }
            }
        }
    }
    cache.lock().unwrap().insert(clave, bmp);
    bmp
}

pub fn dibujar_png_pub(hdc: HDC, x: i32, y: i32, tam: i32, ruta: &str) { dibujar_png(hdc, x, y, tam, ruta) }
fn dibujar_png(hdc: HDC, x: i32, y: i32, tam: i32, ruta: &str) {
    let bmp = bitmap_png(ruta, tam);
    if bmp == 0 { return; }
    unsafe {
        let mem = CreateCompatibleDC(hdc);
        let viejo = SelectObject(mem, bmp);
        // AC_SRC_OVER, opacidad 255, AC_SRC_ALPHA: respeta la transparencia del PNG
        AlphaBlend(hdc, x, y, tam, tam, mem, 0, 0, tam, tam, 0x01FF_0000);
        SelectObject(mem, viejo);
        DeleteDC(mem);
    }
}

/// ¿Tiene esta app un icono que se pueda dibujar? Si no, se pinta la letra sobre su color.
fn tiene_icono(ruta: &str) -> bool {
    let low = ruta.to_lowercase();
    if low.ends_with(".png") { bitmap_png(ruta, 42) != 0 } else { icono_de(ruta) != 0 }
}

// ---------- aspecto ----------

#[derive(Clone, Copy)]
struct Paleta {
    fondo: COLORREF, panel: COLORREF, borde: COLORREF, campo: COLORREF, campo_borde: COLORREF,
    texto: COLORREF, texto2: COLORREF, tenue: COLORREF, hover: COLORREF, sel: COLORREF,
    linea: COLORREF, acento: COLORREF, menu: COLORREF,
}

fn hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 { return None; }
    Some((u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?))
}

fn mezcla(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> COLORREF {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Colores del menú según el tema de Nega (negro o blanco) y el acento. Antes los textos eran
/// siempre claros y con el tema blanco no se leían.
fn paleta() -> Paleta {
    let claro = *THEME.lock().unwrap() == "blanco";
    let acento = hex_rgb(&ACCENT.lock().unwrap()).unwrap_or((238, 243, 248));
    if claro {
        let panel = (248, 250, 252);
        Paleta {
            fondo: rgb(240, 242, 246), panel: rgb(panel.0, panel.1, panel.2), borde: rgb(200, 205, 212),
            campo: rgb(255, 255, 255), campo_borde: rgb(205, 210, 218), texto: rgb(20, 24, 30),
            texto2: rgb(40, 45, 54), tenue: rgb(105, 112, 124), hover: rgb(234, 237, 243),
            sel: mezcla(panel, (acento.0 / 2, acento.1 / 2, acento.2 / 2), 0.16), linea: rgb(218, 222, 230),
            acento: rgb(acento.0, acento.1, acento.2), menu: rgb(255, 255, 255),
        }
    } else {
        let panel = (16, 19, 25);
        Paleta {
            fondo: rgb(14, 17, 23), panel: rgb(panel.0, panel.1, panel.2), borde: rgb(44, 50, 60),
            campo: rgb(28, 32, 40), campo_borde: rgb(52, 58, 68), texto: rgb(238, 240, 244),
            texto2: rgb(220, 224, 230), tenue: rgb(150, 157, 168), hover: rgb(30, 35, 44),
            sel: mezcla(panel, acento, 0.18), linea: rgb(40, 45, 54),
            acento: rgb(acento.0, acento.1, acento.2), menu: rgb(28, 32, 40),
        }
    }
}

// ---------- estado de la vista ----------
static SCROLL: Mutex<i32> = Mutex::new(0);          // desplazamiento de la lista, en píxeles
static CONTENIDO_ALTO: Mutex<i32> = Mutex::new(0);  // alto total de lo que hay en la lista
static VISTA: Mutex<(i32, i32)> = Mutex::new((88, 630)); // franja visible de la lista (arriba, abajo)
static HOVER: Mutex<Option<usize>> = Mutex::new(None);
static TECLADO: Mutex<bool> = Mutex::new(false);    // la selección solo se ve tras teclear o usar flechas
static ITEM_Y: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new()); // (y en el contenido, alto) por elemento

fn reiniciar_vista() {
    *SCROLL.lock().unwrap() = 0;
    *SELECCION.lock().unwrap() = 0;
    *HOVER.lock().unwrap() = None;
}

fn limitar_scroll() {
    let (arriba, abajo) = *VISTA.lock().unwrap();
    let max = (*CONTENIDO_ALTO.lock().unwrap() - (abajo - arriba)).max(0);
    let mut sc = SCROLL.lock().unwrap();
    *sc = (*sc).clamp(0, max);
}

/// Desplaza lo justo para que el elemento seleccionado con el teclado se vea.
fn asegurar_visible(idx: usize) {
    let pos = ITEM_Y.lock().unwrap().get(idx).copied();
    if let Some((y, alto)) = pos {
        let (arriba, abajo) = *VISTA.lock().unwrap();
        let vista = abajo - arriba;
        let mut sc = SCROLL.lock().unwrap();
        if y - *sc < 0 { *sc = y; }
        if y + alto - *sc > vista { *sc = y + alto - vista; }
    }
    limitar_scroll();
}

fn icono_app(hdc: HDC, a: &(String, String, String), x: i32, y: i32, tam: i32, pal: &Paleta) {
    let low = a.2.to_lowercase();
    if low.ends_with(".png") && bitmap_png(&a.2, tam) != 0 {
        dibujar_png(hdc, x, y, tam, &a.2);
        return;
    }
    let hicon = icono_de(&a.2);
    if hicon != 0 {
        unsafe { DrawIconEx(hdc, x, y, hicon, tam, tam, 0, 0, DI_NORMAL); }
        return;
    }
    let (cr, cg, cb) = color_de(&a.0);
    caja(hdc, win::RECT { left: x, top: y, right: x + tam, bottom: y + tam }, tam / 3, rgb(cr, cg, cb), None);
    let inicial = a.0.chars().next().unwrap_or('?').to_uppercase().to_string();
    texto(hdc, &inicial, win::RECT { left: x, top: y, right: x + tam, bottom: y + tam }, tam / 2, 700, rgb(255, 255, 255), DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    let _ = pal;
}

fn tiene_resaltado(idx: usize) -> (bool, bool) {
    let sel = *TECLADO.lock().unwrap() && *SELECCION.lock().unwrap() == idx;
    let hov = *HOVER.lock().unwrap() == Some(idx);
    (sel, hov)
}

fn dibujar_item(hdc: HDC, a: &(String, String, String), x: i32, y: i32, _tam_icono: i32, _sel: bool, flat_idx: usize) {
    let pal = paleta();
    let (sel, hov) = tiene_resaltado(flat_idx);
    if sel || hov {
        caja(hdc, win::RECT { left: x + 6, top: y - 6, right: x + 94, bottom: y + 78 }, 16, if sel { pal.sel } else { pal.hover }, None);
    }
    icono_app(hdc, a, x + 29, y + 4, 42, &pal);
    texto(hdc, &a.0, win::RECT { left: x + 4, top: y + 56, right: x + 96, bottom: y + 74 }, 12, 400, pal.texto2, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
}

fn dibujar_fila(hdc: HDC, a: &(String, String, String), w: i32, y: i32, idx: usize, pal: &Paleta) {
    let (sel, hov) = tiene_resaltado(idx);
    if sel || hov {
        caja(hdc, win::RECT { left: 24, top: y, right: w - 24, bottom: y + 34 }, 12, if sel { pal.sel } else { pal.hover }, None);
    }
    icono_app(hdc, a, 34, y + 4, 26, pal);
    texto(hdc, &a.0, win::RECT { left: 70, top: y, right: w - 34, bottom: y + 34 }, 13, 400, pal.texto2, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
}

fn coincidencias(q: &str) -> Vec<(String, String, String)> {
    let q = q.to_lowercase();
    let apps = APPS_REAL.lock().unwrap();
    let mut hits: Vec<(String, String, String)> = apps.iter().filter(|a| a.0.to_lowercase().contains(&q)).cloned().collect();
    // como el menú HTML: primero las que empiezan por lo escrito
    hits.sort_by_key(|a| if a.0.to_lowercase().starts_with(&q) { 0 } else { 1 });
    hits.truncate(40);
    hits
}

fn letra_de(nombre: &str) -> String {
    let c = nombre.chars().next().unwrap_or('#').to_uppercase().next().unwrap_or('#');
    let base = match c {
        'Á' | 'À' | 'Ä' | 'Â' => 'A', 'É' | 'È' | 'Ë' | 'Ê' => 'E', 'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
        'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O', 'Ú' | 'Ù' | 'Ü' | 'Û' => 'U', otro => otro,
    };
    if base.is_ascii_alphabetic() || base == 'Ñ' { base.to_string() } else { "#".to_string() }
}

fn pintar_real(hdc: HDC, w: i32, h: i32) {
    ITEM_RECTS.lock().unwrap().clear();
    BTN_RECTS.lock().unwrap().clear();
    let pal = paleta();
    let fondo = win::RECT { left: 0, top: 0, right: w, bottom: h };
    unsafe { let br = CreateSolidBrush(pal.fondo); FillRect(hdc, &fondo, br); DeleteObject(br); }
    caja(hdc, win::RECT { left: 1, top: 1, right: w - 1, bottom: h - 1 }, 44, pal.panel, Some(pal.borde));

    // buscador, con su lupa
    caja(hdc, win::RECT { left: 28, top: 28, right: w - 28, bottom: 68 }, 40, pal.campo, Some(pal.campo_borde));
    unsafe {
        let pluma = CreatePen(PS_SOLID, 2, pal.tenue);
        let op = SelectObject(hdc, pluma);
        let hueco = SelectObject(hdc, GetStockObject(5)); // NULL_BRUSH
        Ellipse(hdc, 46, 39, 58, 51);
        MoveToEx(hdc, 56, 49, std::ptr::null_mut());
        LineTo(hdc, 61, 54);
        SelectObject(hdc, hueco);
        SelectObject(hdc, op);
        DeleteObject(pluma);
    }
    let q = BUSQUEDA.lock().unwrap().clone();
    if q.is_empty() {
        texto_en(hdc, "Busca apps, ajustes o archivos", 74, 37, 15, 400, pal.tenue, DT_LEFT);
    } else {
        texto_en(hdc, &format!("{q}▏"), 74, 37, 15, 400, pal.texto, DT_LEFT);
    }

    let all_view = *VIEW_ALL.lock().unwrap();
    let arriba = 88;
    let abajo = h - 70;
    *VISTA.lock().unwrap() = (arriba, abajo);
    let sc = *SCROLL.lock().unwrap();
    let mut flat: Vec<(String, String, String)> = Vec::new();
    let mut pos: Vec<(i32, i32)> = Vec::new();
    let mut y = 0i32; // coordenada dentro del contenido

    // todo lo de la lista se recorta a su franja: al desplazar no pisa el buscador ni el pie
    unsafe { SaveDC(hdc); IntersectClipRect(hdc, 0, arriba, w, abajo); }
    let pantalla = |yc: i32| arriba + yc - sc;
    let visible = |yc: i32, alto: i32| pantalla(yc) + alto > arriba && pantalla(yc) < abajo;

    let cabecera = |hdc: HDC, y: &mut i32, titulo: &str, boton: Option<(&str, &str)>| {
        let yy = pantalla(*y);
        texto_en(hdc, titulo, 30, yy, 15, 600, pal.texto, DT_LEFT);
        if let Some((txt, accion)) = boton {
            let r = win::RECT { left: w - 170, top: yy, right: w - 30, bottom: yy + 20 };
            texto(hdc, txt, r, 13, 400, pal.tenue, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            if yy >= arriba && yy + 20 <= abajo {
                BTN_RECTS.lock().unwrap().push((r.left, r.top, r.right, r.bottom, accion.to_string()));
            }
        }
        *y += 30;
    };

    if !q.is_empty() {
        cabecera(hdc, &mut y, "Mejor resultado", None);
        let hits = coincidencias(&q);
        if hits.is_empty() {
            let yy = pantalla(y);
            texto(hdc, &format!("No hay apps con «{q}»."), win::RECT { left: 30, top: yy + 20, right: w - 30, bottom: yy + 44 }, 13, 400, pal.tenue, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            let r = win::RECT { left: w / 2 - 150, top: yy + 56, right: w / 2 + 150, bottom: yy + 88 };
            caja(hdc, r, 16, pal.hover, Some(pal.campo_borde));
            texto(hdc, &format!("Buscar «{q}» en Windows"), r, 13, 600, pal.texto2, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
            BTN_RECTS.lock().unwrap().push((r.left, r.top, r.right, r.bottom, "websearch".to_string()));
            y += 100;
        }
        for a in hits.iter() {
            let idx = flat.len();
            if visible(y, 34) {
                dibujar_fila(hdc, a, w, pantalla(y), idx, &pal);
                ITEM_RECTS.lock().unwrap().push((24, pantalla(y), w - 24, pantalla(y) + 34, idx));
            }
            pos.push((y, 34));
            flat.push(a.clone());
            y += 36;
        }
    } else if all_view {
        cabecera(hdc, &mut y, "Todas las apps", Some(("‹ Volver", "back")));
        let mut ultima = String::new();
        let apps = APPS_REAL.lock().unwrap().clone();
        for a in apps.iter() {
            let l = letra_de(&a.0);
            if l != ultima {
                if visible(y, 20) {
                    texto(hdc, &l, win::RECT { left: 32, top: pantalla(y), right: w - 30, bottom: pantalla(y) + 18 }, 12, 700, pal.tenue, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                }
                y += 22;
                ultima = l;
            }
            let idx = flat.len();
            if visible(y, 34) {
                dibujar_fila(hdc, a, w, pantalla(y), idx, &pal);
                ITEM_RECTS.lock().unwrap().push((24, pantalla(y), w - 24, pantalla(y) + 34, idx));
            }
            pos.push((y, 34));
            flat.push(a.clone());
            y += 36;
        }
    } else {
        cabecera(hdc, &mut y, "Ancladas", Some(("Todas las apps ›", "all")));
        let pinned = PINNED_REAL.lock().unwrap().clone();
        let n = pinned.len().min(18);
        for (i, a) in pinned.iter().take(18).enumerate() {
            let (col, fila) = ((i % 6) as i32, (i / 6) as i32);
            let x = 30 + col * 100;
            let yc = y + 6 + fila * 100;
            let idx = flat.len();
            if visible(yc - 6, 84) {
                dibujar_item(hdc, a, x, pantalla(yc), 42, false, idx);
                ITEM_RECTS.lock().unwrap().push((x + 6, pantalla(yc) - 6, x + 94, pantalla(yc) + 78, idx));
            }
            pos.push((yc - 6, 84));
            flat.push(a.clone());
        }
        if n > 0 { y += ((n as i32 + 5) / 6) * 100 + 14; }
        let recent = RECENT_REAL.lock().unwrap().clone();
        if !recent.is_empty() {
            cabecera(hdc, &mut y, "Más usadas", None);
            for a in recent.iter().take(6) {
                let idx = flat.len();
                if visible(y, 34) {
                    dibujar_fila(hdc, a, w, pantalla(y), idx, &pal);
                    ITEM_RECTS.lock().unwrap().push((24, pantalla(y), w - 24, pantalla(y) + 34, idx));
                }
                pos.push((y, 34));
                flat.push(a.clone());
                y += 36;
            }
        }
    }
    unsafe { RestoreDC(hdc, -1); }
    *CONTENIDO_ALTO.lock().unwrap() = y + 8;
    *ITEM_Y.lock().unwrap() = pos;

    // barrita de desplazamiento cuando no cabe todo
    let vista = abajo - arriba;
    if y > vista {
        let alto_barra = ((vista as f32) * (vista as f32) / (y as f32)).max(28.0) as i32;
        let max_sc = (y + 8 - vista).max(1);
        let top = arriba + ((vista - alto_barra) as f32 * (sc as f32 / max_sc as f32)) as i32;
        caja(hdc, win::RECT { left: w - 14, top, right: w - 10, bottom: top + alto_barra }, 4, pal.campo_borde, None);
    }

    *FLAT.lock().unwrap() = flat;
    let flen = FLAT.lock().unwrap().len();
    if flen > 0 {
        let mut s = SELECCION.lock().unwrap();
        if *s >= flen { *s = flen - 1; }
    }

    // pie: usuario y botones
    let linea = win::RECT { left: 1, top: h - 62, right: w - 1, bottom: h - 61 };
    unsafe { let br = CreateSolidBrush(pal.linea); FillRect(hdc, &linea, br); DeleteObject(br); }
    let usuario = USUARIO_REAL.lock().unwrap().clone();
    unsafe { let br = CreateSolidBrush(rgb(120, 180, 220)); let op = SelectObject(hdc, br); let pn = SelectObject(hdc, GetStockObject(8)); Ellipse(hdc, 30, h - 45, 60, h - 15); SelectObject(hdc, pn); SelectObject(hdc, op); DeleteObject(br); }
    let inicial = usuario.chars().next().unwrap_or('U').to_uppercase().to_string();
    texto(hdc, &inicial, win::RECT { left: 30, top: h - 45, right: 60, bottom: h - 15 }, 15, 700, rgb(20, 24, 30), DT_CENTER | DT_SINGLELINE | DT_VCENTER);
    texto_en(hdc, if usuario.is_empty() { "usuario" } else { &usuario }, 72, h - 40, 14, 400, pal.texto2, DT_LEFT);
    BTN_RECTS.lock().unwrap().push((26, h - 48, 200, h - 12, "settings".to_string()));
    let botones: [(&str, &str); 4] = [("IA", "ai"), ("Ajustes", "settings"), ("Archivos", "files"), ("⏻", "power")];
    let mut bx = w - 30;
    for (label, action) in botones.iter().rev() {
        let tw = if *label == "⏻" { 32 } else { 74 };
        bx -= tw;
        let r = win::RECT { left: bx, top: h - 46, right: bx + tw, bottom: h - 14 };
        texto(hdc, label, r, 13, 400, pal.texto2, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
        BTN_RECTS.lock().unwrap().push((r.left, r.top, r.right, r.bottom, action.to_string()));
        bx -= 6;
    }
    if *POWER_MENU_OPEN.lock().unwrap() {
        let opciones: [(&str, &str); 5] = [("Bloquear", "lock"), ("Suspender", "sleep"), ("Cerrar sesión", "signout"), ("Reiniciar", "restart"), ("Apagar", "shutdown")];
        let mw = 170; let mh = opciones.len() as i32 * 32 + 10;
        let mx = w - mw - 18; let my = h - 66 - mh;
        caja(hdc, win::RECT { left: mx, top: my, right: mx + mw, bottom: my + mh }, 14, pal.menu, Some(pal.campo_borde));
        for (i, (label, action)) in opciones.iter().enumerate() {
            let iy = my + 5 + i as i32 * 32;
            texto(hdc, label, win::RECT { left: mx + 14, top: iy, right: mx + mw - 10, bottom: iy + 32 }, 13, 400, pal.texto2, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
            BTN_RECTS.lock().unwrap().insert(0, (mx, iy, mx + mw, iy + 32, format!("power:{}", action)));
        }
    }
}

unsafe extern "system" fn wndproc_real(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(h, &mut ps);
            let r = win::rect(h).unwrap_or(win::RECT { left: 0, top: 0, right: 660, bottom: 700 });
            let (ancho_v, alto_v) = (r.right - r.left, r.bottom - r.top);
            // se pinta entero en memoria y se copia de una vez: sin parpadeo al teclear o al pasar
            // de Ancladas a Todas las apps
            let mem = CreateCompatibleDC(hdc);
            let lienzo = CreateCompatibleBitmap(hdc, ancho_v, alto_v);
            let viejo = SelectObject(mem, lienzo);
            pintar_real(mem, ancho_v, alto_v);
            BitBlt(hdc, 0, 0, ancho_v, alto_v, mem, 0, 0, 0x00CC_0020);
            SelectObject(mem, viejo);
            DeleteObject(lienzo);
            DeleteDC(mem);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CHAR => {
            let ch = w as u32;
            if ch == 8 {
                let mut b = BUSQUEDA.lock().unwrap();
                b.pop();
            } else if ch >= 32 {
                if let Some(c) = char::from_u32(ch) {
                    BUSQUEDA.lock().unwrap().push(c);
                }
            } else {
                return 0;
            }
            reiniciar_vista();
            *TECLADO.lock().unwrap() = !BUSQUEDA.lock().unwrap().is_empty();
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_KEYDOWN if w == VK_ESCAPE => {
            let mut b = BUSQUEDA.lock().unwrap();
            if !b.is_empty() {
                b.clear();
                drop(b);
                reiniciar_vista();
                *TECLADO.lock().unwrap() = false;
                unsafe { InvalidateRect(h, std::ptr::null(), 0); }
                0
            } else {
                drop(b); // cerrar_menu vuelve a coger BUSQUEDA: con el candado puesto el menú se colgaba
                cerrar_menu(h); 0
            }
        }
        WM_KEYDOWN if w == VK_DOWN || w == VK_UP || w == VK_LEFT || w == VK_RIGHT => {
            let n = FLAT.lock().unwrap().len();
            if n > 0 {
                let mut teclado = TECLADO.lock().unwrap();
                let mut s = SELECCION.lock().unwrap();
                if !*teclado {
                    *teclado = true; // la primera flecha solo enseña dónde está la selección
                } else if w == VK_DOWN || w == VK_RIGHT {
                    if *s + 1 < n { *s += 1; }
                } else if *s > 0 {
                    *s -= 1;
                }
                let idx = *s;
                drop(s); drop(teclado);
                asegurar_visible(idx);
            }
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_MOUSEWHEEL_M => {
            let delta = ((w >> 16) & 0xFFFF) as u16 as i16 as i32;
            *SCROLL.lock().unwrap() -= delta * 72 / 120;
            limitar_scroll();
            *HOVER.lock().unwrap() = None;
            unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_MOUSEMOVE_M => {
            let x = (l & 0xFFFF) as i16 as i32;
            let y = ((l >> 16) & 0xFFFF) as i16 as i32;
            let encima = ITEM_RECTS.lock().unwrap().iter().find(|r| x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3).map(|r| r.4);
            let mut hov = HOVER.lock().unwrap();
            if *hov != encima {
                *hov = encima;
                drop(hov);
                unsafe { InvalidateRect(h, std::ptr::null(), 0); }
            }
            0
        }
        WM_KEYDOWN if w == VK_RETURN => {
            if FLAT.lock().unwrap().is_empty() { return 0; }
            lanzar_seleccionada(); // ya no espera al backend
            cerrar_menu(h);
            0
        }
        WM_LBUTTONUP => {
            let x = (l & 0xFFFF) as i32;
            let y = ((l >> 16) & 0xFFFF) as i32;
            // check buttons first
            let btns = BTN_RECTS.lock().unwrap().clone();
            for (x1, y1, x2, y2, action) in &btns {
                if x >= *x1 && x <= *x2 && y >= *y1 && y <= *y2 {
                    if action == "all" { *VIEW_ALL.lock().unwrap() = true; reiniciar_vista(); }
                    else if action == "back" { *VIEW_ALL.lock().unwrap() = false; reiniciar_vista(); }
                    else if action == "websearch" {
                        accion_async("{\"a\":\"key\",\"k\":\"win+s\"}".to_string());
                        cerrar_menu(h);
                        return 0;
                    }
                    else if action == "ai" && *VIVO.lock().unwrap() {
                        // el asistente lo abre Electron: se le avisa por la salida estándar
                        use std::io::Write;
                        let mut out = std::io::stdout();
                        let _ = writeln!(out, "agente");
                        let _ = out.flush();
                        cerrar_menu(h);
                        return 0;
                    }
                    else if action == "power" {
                        let mut pm = POWER_MENU_OPEN.lock().unwrap();
                        *pm = !*pm;
                        drop(pm);
                    }
                    else if action.starts_with("power:") {
                        let v = action.trim_start_matches("power:");
                        *POWER_MENU_OPEN.lock().unwrap() = false;
                        accion_async(format!("{{\"a\":\"power\",\"v\":\"{}\",\"now\":true}}", v));
                        cerrar_menu(h);
                        return 0;
                    }
                    else if action == "settings" || action == "ai" {
                        accion_async(if action == "settings" { "{\"a\":\"key\",\"k\":\"win+i\"}".to_string() } else { "{\"a\":\"openpanel\"}".to_string() });
                        cerrar_menu(h);
                        return 0;
                    }
                    else if action == "files" {
                        accion_async("{\"a\":\"key\",\"k\":\"win+e\"}".to_string());
                        cerrar_menu(h);
                        return 0;
                    }
                    unsafe { InvalidateRect(h, std::ptr::null(), 0); }
                    return 0;
                }
            }
            // un clic fuera del menú de apagado solo lo cierra (como en el menú HTML)
            if *POWER_MENU_OPEN.lock().unwrap() {
                *POWER_MENU_OPEN.lock().unwrap() = false;
                unsafe { InvalidateRect(h, std::ptr::null(), 0); }
                return 0;
            }
            // check items
            let rects = ITEM_RECTS.lock().unwrap().clone();
            for (x1, y1, x2, y2, idx) in &rects {
                if x >= *x1 && x <= *x2 && y >= *y1 && y <= *y2 {
                    *SELECCION.lock().unwrap() = *idx;
                    lanzar_seleccionada();
                    cerrar_menu(h);
                    return 0;
                }
            }
            0
        }
        WM_RBUTTONUP => {
            let x = (l & 0xFFFF) as i32;
            let y = ((l >> 16) & 0xFFFF) as i32;
            let rects = ITEM_RECTS.lock().unwrap().clone();
            for (x1, y1, x2, y2, idx) in &rects {
                if x >= *x1 && x <= *x2 && y >= *y1 && y <= *y2 {
                    // toggle pin
                    let flat = FLAT.lock().unwrap();
                    if *idx < flat.len() {
                        let id = flat[*idx].1.clone();
                        drop(flat);
                        let puerto = *PUERTO_REAL.lock().unwrap();
                        if let Some(mut sesion) = http::Sesion::nueva(puerto) {
                            let cuerpo = format!("{{\"a\":\"startpin\",\"id\":\"{}\"}}", json_texto(&id));
                            let _ = sesion.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
                        }
                        // reload
                        recargar_apps();
                        unsafe { InvalidateRect(h, std::ptr::null(), 0); }
                    }
                    return 0;
                }
            }
            0
        }
        WM_CLOSE => { cerrar_menu(h); 0 }
        WM_APP_ORDEN => { atender_ordenes(h); 0 }
        // perder el foco (Alt+Tab, tecla Windows, otra ventana) cierra el menú, como el de Electron
        WM_ACTIVATE_MENU if (w & 0xFFFF) == 0 && *VIVO.lock().unwrap()
            && MOSTRADO_EN.lock().unwrap().map(|t| t.elapsed() > Duration::from_millis(350)).unwrap_or(true) => {
            cerrar_menu(h); 0
        }
        WM_APP_REPINTAR => { InvalidateRect(h, std::ptr::null(), 0); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
unsafe extern "system" fn hook_proc(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 && w as u32 == WM_LBUTTONDOWN {
        // l points to MSLLHOOKSTRUCT; first field is POINT
        let pt_x = *(l as *const i32);
        let pt_y = *((l as *const i32).add(1));
        let h = *HWND_MENU.lock().unwrap();
        // recién abierto: es el segundo clic de un doble clic en Inicio, no un clic fuera
        let recien = MOSTRADO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(DOBLE_CLIC_MS)).unwrap_or(false);
        if h != 0 && IsWindowVisible(h) != 0 && !recien {
            let mut r: win::RECT = std::mem::zeroed();
            if unsafe { GetWindowRect(h, &mut r) } != 0 {
                if pt_x < r.left || pt_x > r.right || pt_y < r.top || pt_y > r.bottom {
                    unsafe { PostMessageW(h, WM_CLOSE, 0, 0); }
                }
            }
        }
    }
    unsafe { CallNextHookEx(0, code, w, l) }
}

// need PostMessageW
#[link(name = "user32")]
extern "system" {
    fn PostMessageW(h: HWND, m: u32, w: usize, l: isize) -> i32;
}

pub fn recargar_apps() {
    let puerto = *PUERTO_REAL.lock().unwrap();
    if let Some(mut sesion) = http::Sesion::nueva(puerto) {
        let (code, body) = sesion.get("/api/local/startapps");
        if code == 200 {
            let apps = extraer_apps(&body);
            let pinned = extraer_array_por_clave(&body, "pinned");
            let recent = extraer_array_por_clave(&body, "recent");
            let user = extraer_cadena_objeto(&body, "user");
            let theme = extraer_cadena_objeto(&body, "theme");
            let accent = extraer_cadena_objeto(&body, "accent");
            *APPS_REAL.lock().unwrap() = apps;
            *PINNED_REAL.lock().unwrap() = pinned;
            *RECENT_REAL.lock().unwrap() = recent;
            *USUARIO_REAL.lock().unwrap() = user;
            *AVATAR_REAL.lock().unwrap() = extraer_cadena_objeto(&body, "avatarPath");
            if !theme.is_empty() { *THEME.lock().unwrap() = theme; }
            if !accent.is_empty() { *ACCENT.lock().unwrap() = accent; }
        }
    }
}

pub fn real(segundos: f64, puerto: u16) -> ! {
    let puerto = if puerto == 0 { 8765 } else { puerto };
    *PUERTO_REAL.lock().unwrap() = puerto;
    *THEME.lock().unwrap() = "negro".to_string();
    *ACCENT.lock().unwrap() = "#eef3f8".to_string();
    recargar_apps();
    let clase = ancho("NegaMenuReal");
    let titulo = ancho("Nega Inicio Rust");
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        estilo: 0,
        wndproc: wndproc_real as *const () as usize,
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
    let ancho_v = 660; let alto_v = 700;
    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            clase.as_ptr(), titulo.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            120, 90, ancho_v, alto_v,
            0, 0, inst, std::ptr::null_mut(),
        )
    };
    if h == 0 { eprintln!("no pude crear la ventana"); std::process::exit(1); }
    unsafe {
        let region = CreateRoundRectRgn(0, 0, ancho_v + 1, alto_v + 1, 44, 44);
        if region != 0 { SetWindowRgn(h, region, 1); }
                ShowWindow(h, SW_SHOW);
        UpdateWindow(h);
        InvalidateRect(h, std::ptr::null(), 0);
    }
    *HWND_MENU.lock().unwrap() = h;
    let _hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, hook_proc as *const c_void, GetModuleHandleW(std::ptr::null()), 0) };

    let abierto = win::mem_mb_propia();
    println!(
        "{{\"t\":\"menu\",\"momento\":\"abierto\",\"memoria_mb\":{abierto:.1},\"apps\":{}}}",
        APPS_REAL.lock().unwrap().len()
    );
    let limite = if segundos > 0.0 { Some(Instant::now() + Duration::from_secs_f64(segundos)) } else { None };
    let mut ultimo_aviso = Instant::now();
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        while unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
            if msg.mensaje == 0x0012 { terminar(h); }
            unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        if let Some(t) = limite { if Instant::now() >= t { break; } }
        if ultimo_aviso.elapsed() >= Duration::from_secs(1) {
            ultimo_aviso = Instant::now();
            println!("{{\"t\":\"menu\",\"momento\":\"vivo\",\"memoria_mb\":{:.1}}}", win::mem_mb_propia());
        }
        crate::win::esperar_mensajes(16);
    }
    terminar(h)
}

#[cfg(test)]
mod pruebas_json {
    use super::extraer_cadena_objeto;

    #[test]
    fn decodifica_escapes_unicode() {
        let j = r#"{"name":"M\u00fasica \ud83c\udfb5","icon":"C:\\Apps\\a.png"}"#;
        assert_eq!(extraer_cadena_objeto(j, "name"), "Música 🎵");
        assert_eq!(extraer_cadena_objeto(j, "icon"), r"C:\Apps\a.png");
        assert_eq!(extraer_cadena_objeto(j, "falta"), "");
    }

    #[test]
    fn escapa_rutas_para_json() {
        let id = r#"C:\Program Files\App "x"\a.exe"#;
        let cuerpo = format!("{{\"id\":\"{}\"}}", super::json_texto(id));
        assert_eq!(extraer_cadena_objeto(&cuerpo, "id"), id);
    }
}


// ---------------------------------------------------------------------------------------------
// Menú residente (`--menu-vivo`). Electron lo arranca una vez y le manda por stdin:
//   alternar X Y ANCHO ALTO   abre el menú en ese rectángulo, o lo cierra si ya está abierto
//   mostrar X Y ANCHO ALTO    lo abre siempre
//   ocultar                   lo cierra
//   recargar                  vuelve a pedir la lista de apps
// Si stdin se cierra (Electron se fue), el proceso termina. Cerrar el menú solo lo esconde: abrirlo
// otra vez es instantáneo, sin crear ventana ni volver a cargar iconos.

const WM_APP_ORDEN: u32 = 0x8000 + 1;
const WM_APP_REPINTAR: u32 = 0x8000 + 2;
const SW_HIDE: i32 = 0;
const HWND_TOPMOST: isize = -1;
const SWP_SHOWWINDOW: u32 = 0x0040;

static VIVO: Mutex<bool> = Mutex::new(false);
static ORDENES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static OCULTO_EN: Mutex<Option<Instant>> = Mutex::new(None);
static GANCHO: Mutex<isize> = Mutex::new(0);
static MOSTRADO_EN: Mutex<Option<Instant>> = Mutex::new(None);
const WM_ACTIVATE_MENU: u32 = 0x0006;
/// Lo que dura un doble clic: el segundo clic en Inicio dentro de este tiempo no cierra el menú.
const DOBLE_CLIC_MS: u64 = 450;

#[link(name = "user32")]
extern "system" {
    fn IsWindowVisible(h: HWND) -> i32;
    fn SetWindowPos(h: HWND, despues: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn SetForegroundWindow(h: HWND) -> i32;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(h: HWND, pid: *mut u32) -> u32;
    fn AttachThreadInput(de: u32, a: u32, unir: i32) -> i32;
    fn SetFocus(h: HWND) -> HWND;
    fn BringWindowToTop(h: HWND) -> i32;
    fn GetMessageW(m: *mut Msg, h: HWND, min: u32, max: u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
}

/// Cierra el menú: en modo residente lo esconde y deja todo listo para la próxima vez; en el modo
/// de prueba (`--menu`) destruye la ventana como antes.
fn cerrar_menu(h: HWND) {
    registro("cerrar_menu");
    if !*VIVO.lock().unwrap() {
        unsafe { DestroyWindow(h); }
        return;
    }
    unsafe {
        if IsWindowVisible(h) == 0 { return; }
        ShowWindow(h, SW_HIDE);
    }
    *OCULTO_EN.lock().unwrap() = Some(Instant::now());
    BUSQUEDA.lock().unwrap().clear();
    *SELECCION.lock().unwrap() = 0;
    *VIEW_ALL.lock().unwrap() = false;
    *POWER_MENU_OPEN.lock().unwrap() = false;
    let mut g = GANCHO.lock().unwrap();
    if *g != 0 {
        unsafe { UnhookWindowsHookEx(*g); }
        *g = 0;
    }
}

fn mostrar_menu(h: HWND, x: i32, y: i32, ancho_v: i32, alto_v: i32) {
    registro("mostrar_menu");
    *MOSTRADO_EN.lock().unwrap() = Some(Instant::now());
    unsafe {
        let region = CreateRoundRectRgn(0, 0, ancho_v + 1, alto_v + 1, 44, 44);
        if region != 0 { SetWindowRgn(h, region, 0); }
        SetWindowPos(h, HWND_TOPMOST, x, y, ancho_v, alto_v, SWP_SHOWWINDOW);
        // Windows solo deja traer al frente a quien tiene la entrada: se une un momento al hilo de
        // la ventana de delante (la barra de Nega, que es donde se hizo clic) para poder escribir
        // en el buscador sin un clic más.
        let delante = GetForegroundWindow();
        let hilo_delante = GetWindowThreadProcessId(delante, std::ptr::null_mut());
        let hilo_mio = GetCurrentThreadId();
        let unido = hilo_delante != 0 && hilo_delante != hilo_mio && AttachThreadInput(hilo_mio, hilo_delante, 1) != 0;
        BringWindowToTop(h);
        SetForegroundWindow(h);
        SetFocus(h);
        if unido { AttachThreadInput(hilo_mio, hilo_delante, 0); }
        InvalidateRect(h, std::ptr::null(), 0);
    }
    let mut g = GANCHO.lock().unwrap();
    if *g == 0 {
        *g = unsafe { SetWindowsHookExW(WH_MOUSE_LL, hook_proc as *const c_void, GetModuleHandleW(std::ptr::null()), 0) };
    }
    drop(g);
    // la lista se refresca detrás, sin hacer esperar la apertura
    std::thread::spawn(move || {
        recargar_apps();
        unsafe { PostMessageW(h, WM_APP_REPINTAR, 0, 0); }
    });
}

fn numeros(partes: &[&str]) -> Option<(i32, i32, i32, i32)> {
    if partes.len() < 5 { return None; }
    let n: Vec<i32> = partes[1..5].iter().filter_map(|p| p.parse::<f64>().ok().map(|v| v.round() as i32)).collect();
    if n.len() == 4 && n[2] > 100 && n[3] > 100 { Some((n[0], n[1], n[2], n[3])) } else { None }
}

/// Con NEGA_MENU_LOG=ruta, apunta lo que pasa (para depurar sin consola).
fn registro(t: &str) {
    // o, sin variable, si ya existe %TEMP%\\nega-menu.log (se crea a mano para depurar)
    let ruta = std::env::var("NEGA_MENU_LOG").ok().or_else(|| {
        let r = std::env::temp_dir().join("nega-menu.log");
        if r.exists() { Some(r.to_string_lossy().into_owned()) } else { None }
    });
    if let Some(ruta) = ruta {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(ruta) {
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 100000).unwrap_or(0);
            let _ = writeln!(f, "{ms:>6} {t}");
        }
    }
}

fn atender_ordenes(h: HWND) {
    let ordenes: Vec<String> = std::mem::take(&mut *ORDENES.lock().unwrap());
    for orden in ordenes {
        let partes: Vec<&str> = orden.split_whitespace().collect();
        match partes.first().copied().unwrap_or("") {
            "alternar" => {
                if unsafe { IsWindowVisible(h) } != 0 {
                    // un doble clic en Inicio deja el menú abierto (antes se abría y se cerraba al momento)
                    let recien = MOSTRADO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(DOBLE_CLIC_MS)).unwrap_or(false);
                    if !recien { cerrar_menu(h); }
                } else {
                    // El clic en el botón de Inicio que acaba de cerrar el menú (por clic fuera) no
                    // debe volver a abrirlo.
                    let reciente = OCULTO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(300)).unwrap_or(false);
                    if !reciente {
                        if let Some((x, y, w, al)) = numeros(&partes) { mostrar_menu(h, x, y, w, al); }
                    }
                }
            }
            "mostrar" => {
                if let Some((x, y, w, al)) = numeros(&partes) { mostrar_menu(h, x, y, w, al); }
            }
            "ocultar" => cerrar_menu(h),
            "recargar" => {
                std::thread::spawn(move || {
                    recargar_apps();
                    unsafe { PostMessageW(h, WM_APP_REPINTAR, 0, 0); }
                });
            }
            "cerrar" => unsafe { PostQuitMessage(0); },
            _ => {}
        }
    }
}

pub fn vivo(puerto: u16) -> ! {
    let puerto = if puerto == 0 { 8765 } else { puerto };
    *PUERTO_REAL.lock().unwrap() = puerto;
    *VIVO.lock().unwrap() = true;
    *THEME.lock().unwrap() = "negro".to_string();
    *ACCENT.lock().unwrap() = "#eef3f8".to_string();
    recargar_apps();
    let clase = ancho("NegaMenuVivo");
    let titulo = ancho("Nega · Inicio");
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        estilo: 0,
        wndproc: wndproc_real as *const () as usize,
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
    // creada oculta: no se ve nada hasta el primer «alternar»
    let h = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            clase.as_ptr(), titulo.as_ptr(),
            WS_POPUP,
            0, 0, 660, 700,
            0, 0, inst, std::ptr::null_mut(),
        )
    };
    if h == 0 { eprintln!("no pude crear la ventana"); std::process::exit(1); }
    *HWND_MENU.lock().unwrap() = h;

    // Los iconos se cargan detrás nada más arrancar (ExtractIconEx de ~130 exe y ~70 PNG): si no, el
    // primer clic esperaba a que se cargaran todos antes de pintar el menú.
    std::thread::spawn(|| {
        let mut todas: Vec<(String, String, String)> = PINNED_REAL.lock().unwrap().clone();
        todas.extend(RECENT_REAL.lock().unwrap().iter().cloned());
        todas.extend(APPS_REAL.lock().unwrap().iter().cloned());
        for (_, _, icono) in todas {
            let low = icono.to_lowercase();
            if low.ends_with(".png") { let _ = bitmap_png(&icono, 42); let _ = bitmap_png(&icono, 26); } else { let _ = icono_de(&icono); }
        }
    });

    std::thread::spawn(move || {
        use std::io::BufRead;
        let entrada = std::io::stdin();
        for linea in entrada.lock().lines() {
            let Ok(l) = linea else { break };
            let l = l.trim().to_string();
            if l.is_empty() { continue; }
            registro(&format!("orden {l}"));
            ORDENES.lock().unwrap().push(l);
            unsafe { PostMessageW(h, WM_APP_ORDEN, 0, 0); }
        }
        // Electron se ha ido: el menú se va con él
        ORDENES.lock().unwrap().push("cerrar".to_string());
        unsafe { PostMessageW(h, WM_APP_ORDEN, 0, 0); }
    });
    println!(
        "{{\"t\":\"menu\",\"momento\":\"listo\",\"memoria_mb\":{:.1},\"apps\":{}}}",
        win::mem_mb_propia(),
        APPS_REAL.lock().unwrap().len()
    );
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    loop {
        let r = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
        if r <= 0 { break; }
        unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
    let g = *GANCHO.lock().unwrap();
    if g != 0 { unsafe { UnhookWindowsHookEx(g); } }
    std::process::exit(0)
}

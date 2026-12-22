//! Receptor de iconos de bandeja, en Rust.
//!
//! Windows no tiene una API pública para leer el icono que otra aplicación pone en la bandeja.
//! Las apps lo registran con `Shell_NotifyIcon`, que entrega el icono como `WM_COPYDATA` a la
//! primera ventana de clase `Shell_TrayWnd`. Este proceso crea una ventana invisible de esa clase,
//! copia el icono, el tooltip y el estado que manda cada app, y **reenvía cada mensaje intacto a
//! Explorer**, cuya respuesta devuelve a la app. Explorer sigue teniendo su bandeja completa y
//! NEGA ve los iconos reales sin abrir el desplegable de Windows (eso es lo que robaba el foco y
//! cerraba los menús de la barra).
//!
//! Es el mismo esquema que `nega/traytap.py`, en Rust y en un solo hilo de ventana.
//! Solo se activa con `nega-nucleo --bandeja`: Nega sigue usando el receptor de Python hasta que
//! el comparador diga que los dos ven lo mismo.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{BufRead, Write};
use std::ptr;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::win::RECT;
use crate::{http, png};

use crate::estado::esc;

// ---------- constantes ----------
const WM_DESTROY: u32 = 0x0002;
const WM_COPYDATA: u32 = 0x004A;
const SMTO_ABORTIFHUNG: u32 = 0x0002;
const SMTO_NOTIMEOUTIFNOTHUNG: u32 = 0x0008;

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_STATE: u32 = 0x8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x1;

const FIRMA_TRAYDATA: u32 = 0x3475_3423;
const CLASE_BARRA: &str = "Shell_TrayWnd";

// Estilo de la ventana: WS_POPUP, nunca visible. Extendido: TOPMOST | TOOLWINDOW | NOACTIVATE.
const ESTILO: u32 = 0x8000_0000;
const ESTILO_EX: u32 = 0x0800_0088;
const HWND_TOPMOST: isize = -1;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const DI_NORMAL: u32 = 0x3;
const DI_MASK: u32 = 0x1;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

// ---------- tipos de Windows ----------
#[repr(C)]
pub(crate) struct WNDCLASSW {
    pub(crate) estilo: u32,
    pub(crate) wndproc: usize,
    pub(crate) clase_extra: i32,
    pub(crate) ventana_extra: i32,
    pub(crate) instancia: isize,
    pub(crate) icono: isize,
    pub(crate) cursor: isize,
    pub(crate) fondo: isize,
    pub(crate) menu: *const u16,
    pub(crate) nombre_clase: *const u16,
}

#[repr(C)]
struct COPYDATASTRUCT {
    dw_data: usize,
    cb_data: u32,
    lp_data: *const u8,
}

/// `NOTIFYICONDATAW` tal como viaja en `WM_COPYDATA`: los handles van en 32 bits.
#[repr(C)]
#[derive(Clone, Copy)]
struct Nid32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayData {
    firma: u32,
    mensaje: u32,
    nid: Nid32,
}

#[repr(C)]
pub(crate) struct Msg {
    hwnd: isize,
    pub(crate) mensaje: u32,
    w: usize,
    l: isize,
    tiempo: u32,
    x: i32,
    y: i32,
}

#[repr(C)]
struct IconInfo {
    f_icon: i32,
    hotspot_x: u32,
    hotspot_y: u32,
    mascara: isize,
    color: isize,
}

#[repr(C)]
struct Bitmap {
    tipo: i32,
    ancho: i32,
    alto: i32,
    bytes_fila: i32,
    planos: u16,
    bits: u16,
    datos: *mut u8,
}

#[repr(C)]
struct BitmapInfoHeader {
    tam: u32,
    ancho: i32,
    alto: i32,
    planos: u16,
    bits: u16,
    compresion: u32,
    tam_imagen: u32,
    x_pm: i32,
    y_pm: i32,
    colores: u32,
    importantes: u32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(clase: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        clase: *const u16,
        titulo: *const u16,
        estilo: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        padre: isize,
        menu: isize,
        instancia: isize,
        datos: *mut c_void,
    ) -> isize;
    fn GetPropW(h: isize, nombre: *const u16) -> isize;
    fn SetPropW(h: isize, nombre: *const u16, dato: isize) -> i32;
    fn DefWindowProcW(h: isize, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: isize, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(codigo: i32);
    fn RegisterWindowMessageW(nombre: *const u16) -> u32;
    fn SendMessageTimeoutW(
        h: isize,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        timeout: u32,
        res: *mut usize,
    ) -> isize;
    fn FindWindowExW(padre: isize, despues: isize, clase: *const u16, titulo: *const u16) -> isize;
    fn IsWindow(h: isize) -> i32;
    fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
    fn CopyIcon(icono: isize) -> isize;
    fn DestroyIcon(icono: isize) -> i32;
    fn GetIconInfo(icono: isize, info: *mut IconInfo) -> i32;
    fn DrawIconEx(
        dc: isize,
        x: i32,
        y: i32,
        icono: isize,
        w: i32,
        h: i32,
        paso: u32,
        pincel: isize,
        accion: u32,
    ) -> i32;
    fn GetDC(h: isize) -> isize;
    fn ReleaseDC(h: isize, dc: isize) -> i32;
    fn SetWindowPos(
        h: isize,
        despues: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    fn FindWindowW(clase: *const u16, titulo: *const u16) -> isize;
    fn GetWindowRect(h: isize, rect: *mut RECT) -> i32;
    fn SendNotifyMessageW(h: isize, msg: u32, w: usize, l: isize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(nombre: *const u16) -> isize;
    fn GetCurrentProcessId() -> u32;
    fn OpenProcess(acceso: u32, heredar: i32, pid: u32) -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, len: *mut u32) -> i32;
    fn WaitForSingleObject(h: isize, milisegundos: u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn VirtualQuery(p: *const c_void, info: *mut Region, tam: usize) -> usize;
}

#[link(name = "shlwapi")]
extern "system" {
    fn SHLockShared(h: isize, pid: u32) -> *mut c_void;
    fn SHUnlockShared(p: *mut c_void) -> i32;
    fn SHAllocShared(datos: *const c_void, tam: u32, pid: u32) -> isize;
    fn SHFreeShared(h: isize, pid: u32) -> i32;
}

/// MEMORY_BASIC_INFORMATION de 64 bits.
#[repr(C)]
struct Region { base: usize, reserva: usize, proteccion0: u32, particion: u32, tam: usize, estado: u32, proteccion: u32, tipo: u32, _r: u32 }

const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn DeleteDC(dc: isize) -> i32;
    fn DeleteObject(obj: isize) -> i32;
    fn SelectObject(dc: isize, obj: isize) -> isize;
    fn GetObjectW(obj: isize, tam: i32, datos: *mut c_void) -> i32;
    fn CreateDIBSection(
        dc: isize,
        cabecera: *const c_void,
        uso: u32,
        bits: *mut *mut c_void,
        seccion: isize,
        offset: u32,
    ) -> isize;
}

// ---------- modelo de iconos ----------
#[derive(Clone)]
pub struct Icono {
    pub clave: String,
    pub hwnd: isize,
    pub uid: u32,
    pub guid: String,
    pub tip: String,
    pub oculto: bool,
    pub version: u32,
    pub callback: u32,
    pub irev: u32,
    pub hicon: isize,
}

/// Un botón que una app ha puesto bajo su miniatura (`ITaskbarList3`).
#[derive(Clone, Default)]
pub struct Boton { id: u32, flags: u32, tip: String, irev: u32, png: Vec<u8> }

struct Modelo {
    items: HashMap<String, Icono>,
    /// Botones de miniatura por ventana.
    botones: HashMap<isize, Vec<Boton>>,
    rev: u64,
}

impl Modelo {
    fn new() -> Modelo {
        Modelo {
            items: HashMap::new(),
            botones: HashMap::new(),
            rev: 0,
        }
    }

    fn clave(hwnd: u32, uid: u32, guid: &str, flags: u32) -> String {
        if flags & NIF_GUID != 0 && !guid.trim_matches('0').is_empty() {
            format!("g:{guid}")
        } else {
            format!("w:{hwnd}:{uid}")
        }
    }

    /// Lo mismo que `traytap.TrayModel.apply`: devuelve True si cambió algo visible.
    #[allow(clippy::too_many_arguments)]
    fn aplicar(
        &mut self,
        mensaje: u32,
        hwnd: u32,
        uid: u32,
        flags: u32,
        callback: u32,
        tip: &str,
        state: u32,
        state_mask: u32,
        version: u32,
        guid: &str,
        hicon: isize,
    ) -> bool {
        let k = Modelo::clave(hwnd, uid, guid, flags);
        if mensaje == NIM_DELETE {
            if let Some(viejo) = self.items.remove(&k) {
                if viejo.hicon != 0 {
                    unsafe { DestroyIcon(viejo.hicon) };
                }
                self.rev += 1;
                return true;
            }
            return false;
        }
        if mensaje != NIM_ADD && mensaje != NIM_MODIFY && mensaje != NIM_SETVERSION {
            return false;
        }
        if !self.items.contains_key(&k) {
            if mensaje == NIM_MODIFY && flags & (NIF_ICON | NIF_TIP) == 0 {
                return false;
            }
            self.items.insert(
                k.clone(),
                Icono {
                    clave: k.clone(),
                    hwnd: hwnd as isize,
                    uid,
                    guid: if flags & NIF_GUID != 0 { guid.to_string() } else { String::new() },
                    tip: String::new(),
                    oculto: false,
                    version: 0,
                    callback: 0,
                    irev: 0,
                    hicon: 0,
                },
            );
        }
        let mut cambio = false;
        if mensaje == NIM_SETVERSION {
            if let Some(it) = self.items.get_mut(&k) {
                it.version = version;
            }
            return false;
        }
        let it = match self.items.get_mut(&k) {
            Some(it) => it,
            None => return false,
        };
        if hwnd != 0 {
            it.hwnd = hwnd as isize;
        }
        if flags & NIF_MESSAGE != 0 {
            it.callback = callback;
        }
        if flags & NIF_TIP != 0 && it.tip != tip {
            it.tip = tip.to_string();
            cambio = true;
        }
        if flags & NIF_STATE != 0 && state_mask & NIS_HIDDEN != 0 {
            let oculto = state & NIS_HIDDEN != 0;
            if oculto != it.oculto {
                it.oculto = oculto;
                cambio = true;
            }
        }
        if flags & NIF_ICON != 0 && hicon != 0 && it.hicon != hicon {
            if it.hicon != 0 {
                unsafe { DestroyIcon(it.hicon) };
            }
            it.hicon = hicon;
            it.irev += 1;
            cambio = true;
        }
        if cambio {
            self.rev += 1;
        }
        cambio
    }

    /// Pone o cambia los botones de una ventana. Cada botón dice qué campos trae; el resto se queda.
    fn poner_botones(&mut self, hwnd: isize, nuevos: Vec<(u32, Boton)>) {
        let lista = self.botones.entry(hwnd).or_default();
        for (masc, n) in nuevos {
            let i = lista.iter().position(|b| b.id == n.id).unwrap_or_else(|| { lista.push(Boton { id: n.id, ..Default::default() }); lista.len() - 1 });
            let v = &mut lista[i];
            if masc & THB_FLAGS != 0 { v.flags = n.flags; }
            if masc & THB_TOOLTIP != 0 { v.tip = n.tip; }
            if masc & THB_ICON != 0 && v.png != n.png { v.png = n.png; v.irev += 1; }
        }
        self.rev += 1;
    }

    /// Olvida los iconos de ventanas que ya no existen. Devuelve cuántos quitó.
    fn podar(&mut self) -> usize {
        let habia = self.botones.len();
        self.botones.retain(|h, _| unsafe { IsWindow(*h) } != 0);
        if self.botones.len() != habia { self.rev += 1; }
        let muertos: Vec<String> = self
            .items
            .iter()
            .filter(|(_, it)| it.hwnd != 0 && unsafe { IsWindow(it.hwnd) } == 0)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &muertos {
            if let Some(it) = self.items.remove(k) {
                if it.hicon != 0 {
                    unsafe { DestroyIcon(it.hicon) };
                }
            }
        }
        if !muertos.is_empty() {
            self.rev += 1;
        }
        muertos.len()
    }
}

struct Compartido {
    modelo: Mutex<Modelo>,
    explorer: Mutex<isize>,
    /// Mi ventana que hace de lista de tareas y la de verdad, la de Explorer.
    lista: AtomicIsize,
    lista_real: AtomicIsize,
    wm_taskbar_created: u32,
    ventana: Mutex<isize>,
    /// Mensajes de bandeja recibidos y reenviados a Explorer. Sirve para diagnosticar.
    copy_data: AtomicU64,
    reenvios: AtomicU64,
}

/// Registro a archivo (el receptor se lanza sin consola: sin esto, un fallo es invisible).
static REGISTRO: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

fn abrir_registro(ruta: &std::path::Path) {
    let archivo = if let Some(d) = ruta.parent() {
        let _ = std::fs::create_dir_all(d);
        std::fs::OpenOptions::new().create(true).append(true).open(ruta).ok()
    } else {
        None
    };
    let _ = REGISTRO.set(Mutex::new(archivo));
    // Un fallo tiene que quedar escrito aunque el proceso se caiga.
    std::panic::set_hook(Box::new(|info| {
        registro(&format!("fallo: {info}"));
    }));
}

fn registro(msg: &str) {
    if let Some(c) = REGISTRO.get() {
        if let Ok(mut guard) = c.lock() {
            if let Some(f) = guard.as_mut() {
                let _ = writeln!(f, "{} {}", crate::win::hora_local(), msg);
                let _ = f.flush();
            }
        }
    }
}

fn compartido() -> &'static Arc<Compartido> {
    static C: OnceLock<Arc<Compartido>> = OnceLock::new();
    C.get_or_init(|| {
        Arc::new(Compartido {
            modelo: Mutex::new(Modelo::new()),
            explorer: Mutex::new(0),
            lista: AtomicIsize::new(0),
            lista_real: AtomicIsize::new(0),
            wm_taskbar_created: unsafe { RegisterWindowMessageW(crate::win::ancho("TaskbarCreated").as_ptr()) },
            ventana: Mutex::new(0),
            copy_data: AtomicU64::new(0),
            reenvios: AtomicU64::new(0),
        })
    })
}

// ---------- ayudas de proceso ----------
fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn de_utf16(buf: &[u16]) -> String {
    let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..fin])
}

fn exe_de_hwnd(hwnd: isize) -> (u32, String) {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return (0, String::new());
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return (pid, String::new());
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return (pid, String::new());
        }
        (pid, de_utf16(&buf[..len as usize]).to_ascii_lowercase())
    }
}

/// La barra de verdad: la `Shell_TrayWnd` de explorer.exe (nunca la de otro receptor).
fn barra_de_explorer(propia: u32) -> isize {
    let clase = ancho(CLASE_BARRA);
    let mut h: isize = 0;
    loop {
        h = unsafe { FindWindowExW(0, h, clase.as_ptr(), ptr::null()) };
        if h == 0 {
            return 0;
        }
        let (pid, exe) = exe_de_hwnd(h);
        if pid != propia && exe.ends_with("\\explorer.exe") {
            return h;
        }
    }
}

/// Otros receptores de bandeja vivos (la ventana `Shell_TrayWnd` de otro proceso que no es
/// Explorer). Dos receptores peleando por estar delante se quitan los mensajes el uno al otro y
/// avisan a las apps en bucle: eso deja la bandeja de NEGA sin iconos y puede colgarla.
fn otros_taps(propia: u32) -> Vec<isize> {
    let clase = ancho(CLASE_BARRA);
    let mut out = Vec::new();
    let mut h: isize = 0;
    loop {
        h = unsafe { FindWindowExW(0, h, clase.as_ptr(), ptr::null()) };
        if h == 0 {
            return out;
        }
        let (pid, exe) = exe_de_hwnd(h);
        if pid != propia && !exe.ends_with("\\explorer.exe") {
            out.push(h);
        }
    }
}

fn reenviar(msg: u32, w: usize, l: isize, propia: u32) -> isize {
    let c = compartido();
    let mut tgt = *c.explorer.lock().unwrap();
    if tgt == 0 || unsafe { IsWindow(tgt) } == 0 {
        tgt = barra_de_explorer(propia);
        *c.explorer.lock().unwrap() = tgt;
    }
    if tgt == 0 {
        return 0;
    }
    let mut res: usize = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            tgt,
            msg,
            w,
            l,
            SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG,
            600,
            &mut res,
        )
    };
    if ok == 0 {
        0
    } else {
        compartido().reenvios.fetch_add(1, Ordering::Relaxed);
        res as isize
    }
}

/// Solo lo que otras apps mandan a propósito a la barra. Nunca la gestión de esta ventana, y nunca
/// las difusiones (Explorer ya las recibe solo): duplicarlas cambia el orden de los iconos.
fn debe_reenviar(msg: u32) -> bool {
    match msg {
        0x004A | 0x0111 | 0x0112 | 0x0312 => true, // WM_COPYDATA, WM_COMMAND, WM_SYSCOMMAND, WM_HOTKEY
        0x0400..=0x7FFF => true,                   // mensajes privados de la barra
        0xC000..=0xFFFF => msg != compartido().wm_taskbar_created,
        _ => false,
    }
}

// ---------- lectura de iconos ----------
fn pixeles(hicon: isize) -> Option<(i32, i32, Vec<u8>)> {
    if hicon == 0 {
        return None;
    }
    unsafe {
        let mut ii: IconInfo = std::mem::zeroed();
        if GetIconInfo(hicon, &mut ii) == 0 {
            return None;
        }
        let mut bm: Bitmap = std::mem::zeroed();
        let objeto = if ii.color != 0 { ii.color } else { ii.mascara };
        GetObjectW(objeto, std::mem::size_of::<Bitmap>() as i32, &mut bm as *mut Bitmap as *mut c_void);
        let mut w = bm.ancho.max(1);
        let mut h = if ii.color != 0 { bm.alto.max(1) } else { (bm.alto / 2).max(1) };
        if ii.color != 0 {
            DeleteObject(ii.color);
        }
        if ii.mascara != 0 {
            DeleteObject(ii.mascara);
        }
        w = w.max(h);
        h = w;

        let dc = GetDC(0);
        let mem = CreateCompatibleDC(dc);
        let cab = BitmapInfoHeader {
            tam: std::mem::size_of::<BitmapInfoHeader>() as u32,
            ancho: w,
            alto: -h,
            planos: 1,
            bits: 32,
            compresion: 0,
            tam_imagen: 0,
            x_pm: 0,
            y_pm: 0,
            colores: 0,
            importantes: 0,
        };
        let mut bits: *mut u8 = ptr::null_mut();
        let mapa = CreateDIBSection(mem, &cab as *const BitmapInfoHeader as *const c_void, 0, &mut bits as *mut *mut u8 as *mut *mut c_void, 0, 0);
        if mapa == 0 || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(0, dc);
            return None;
        }
        let viejo = SelectObject(mem, mapa);
        let mut datos = vec![0u8; (w as usize) * (h as usize) * 4];
        DrawIconEx(mem, 0, 0, hicon, w, h, 0, 0, DI_NORMAL);
        ptr::copy_nonoverlapping(bits, datos.as_mut_ptr(), datos.len());
        // Icono antiguo sin canal alfa: la transparencia está en la máscara AND.
        if datos.chunks_exact(4).all(|p| p[3] == 0) {
            ptr::write_bytes(bits, 0, datos.len());
            DrawIconEx(mem, 0, 0, hicon, w, h, 0, 0, DI_MASK);
            let mascara = std::slice::from_raw_parts(bits, datos.len());
            for (i, p) in mascara.chunks_exact(4).enumerate() {
                let negro = p[0] < 128;
                datos[i * 4 + 3] = if negro { 255 } else { 0 };
            }
        }
        SelectObject(mem, viejo);
        DeleteObject(mapa);
        DeleteDC(mem);
        ReleaseDC(0, dc);
        Some((w, h, datos))
    }
}

fn b64(datos: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(datos.len().div_ceil(3) * 4);
    for trozo in datos.chunks(3) {
        let b = [
            trozo[0],
            *trozo.get(1).unwrap_or(&0),
            *trozo.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if trozo.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if trozo.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

// ---------- ventana ----------
unsafe extern "system" fn wndproc(h: isize, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_COPYDATA && l != 0 {
        compartido().copy_data.fetch_add(1, Ordering::Relaxed);
        observar(l);
    }
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if debe_reenviar(msg) {
        return reenviar(msg, w, l, unsafe { GetCurrentProcessId() });
    }
    DefWindowProcW(h, msg, w, l)
}

// ---------- lista de tareas: botones de miniatura ----------
//
// Las apps ponen sus botones de miniatura, su progreso y su aviso con `ITaskbarList3`, que busca en la
// primera `Shell_TrayWnd` (la de Nega) el dato «TaskbandHWND» y manda ahí mensajes privados. Esta ventana
// los recibe, apunta los botones y lo reenvía todo a la lista de Explorer, como si no estuviera en medio.
const THB_ICON: u32 = 2;
const THB_TOOLTIP: u32 = 4;
const THB_FLAGS: u32 = 8;
const LISTA_PONER: u32 = 0x44C;
const LISTA_CAMBIAR: u32 = 0x44D;

/// Lo que se reenvía y si `l` es memoria compartida, que hay que volver a compartir con Explorer. Lo
/// que no está aquí no se reenvía: sin saber qué lleva dentro, podría hacerle daño.
fn mensaje_de_lista(msg: u32) -> Option<bool> {
    match msg {
        LISTA_PONER | LISTA_CAMBIAR | 0x450 | 0x451 | 0x455 => Some(true), // botones, texto, recorte y texto del aviso
        0x432 | 0x43C | 0x440 | 0x441 | 0x443 | 0x444 | 0x447 | 0x448 | 0x44B | 0x44F => Some(false), // activa, pantalla completa, progreso, pestañas y aviso
        0xC000..=0xFFFF if msg != compartido().wm_taskbar_created => Some(false), // pestaña nueva o quitada
        _ => None,
    }
}

unsafe extern "system" fn lista_proc(h: isize, msg: u32, w: usize, l: isize) -> isize {
    let Some(comparte) = mensaje_de_lista(msg) else { return if msg >= 0x400 { 0 } else { DefWindowProcW(h, msg, w, l) } };
    if !comparte || l == 0 { return a_lista_real(msg, w, l); }
    let yo = GetCurrentProcessId();
    let p = SHLockShared(l, yo);
    if p.is_null() { return 0; }
    let mut r: Region = std::mem::zeroed();
    VirtualQuery(p, &mut r, std::mem::size_of::<Region>());
    let n = (r.base + r.tam).saturating_sub(p as usize).min(64 * 1024);
    let datos = std::slice::from_raw_parts(p as *const u8, n).to_vec();
    SHUnlockShared(p);
    if msg == LISTA_PONER || msg == LISTA_CAMBIAR {
        let v = leer_botones(&datos, |hi| icono_boton(hi));
        if !v.is_empty() { compartido().modelo.lock().unwrap().poner_botones(w as isize, v); }
    }
    let real = compartido().lista_real.load(Ordering::Relaxed);
    let mut pid = 0u32;
    if real == 0 || GetWindowThreadProcessId(real, &mut pid) == 0 || pid == 0 { return 1; }
    let copia = SHAllocShared(datos.as_ptr() as *const c_void, n as u32, pid);
    if copia == 0 { return 1; }
    let res = a_lista_real(msg, w, copia);
    SHFreeShared(copia, pid);
    if msg == LISTA_PONER { registro(&format!("botones de miniatura de la ventana {w}: Explorer contesta {res}")); }
    // para la app, los botones están puestos aunque Explorer no conteste
    if msg == LISTA_PONER || msg == LISTA_CAMBIAR { 1 } else { res }
}

fn a_lista_real(msg: u32, w: usize, l: isize) -> isize {
    let real = compartido().lista_real.load(Ordering::Relaxed);
    if real == 0 { return 0; }
    let mut res = 0usize;
    unsafe { SendMessageTimeoutW(real, msg, w, l, SMTO_ABORTIFHUNG, 600, &mut res) };
    res as isize
}

/// Cuántos (4 bytes) y, por cada botón, 540 bytes: campos, id, imagen, icono, texto de 260 y estado.
fn leer_botones(d: &[u8], icono: impl Fn(isize) -> Vec<u8>) -> Vec<(u32, Boton)> {
    let en = |i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let n = en(0).unwrap_or(0).min(7) as usize;
    (0..n).filter_map(|k| {
        let o = 4 + k * 540;
        let flags = en(o + 536)?;
        let masc = en(o)?;
        let tip: Vec<u16> = d[o + 16..o + 536].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let png = if masc & THB_ICON != 0 { icono(en(o + 12)? as i32 as isize) } else { vec![] };
        Some((masc, Boton { id: en(o + 4)?, flags, tip: de_utf16(&tip), irev: 0, png }))
    }).collect()
}

/// La app destruye su icono en cuanto termina la llamada: se copia ya convertido.
fn icono_boton(h: isize) -> Vec<u8> {
    let Some((w, al, mut px)) = pixeles(h) else { return vec![] };
    aclarar(&mut px);
    png::png_rgba(w as u32, al as u32, &png::bgra_a_rgba(&px))
}

/// Con Windows en claro, las apps mandan los iconos en gris oscuro y en la miniatura de Nega, que es
/// oscura, no se verían. Los grises pasan a claros; los colores (la raya roja) se quedan.
fn aclarar(px: &mut [u8]) {
    let gris = |p: &[u8]| p[3] > 40 && p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() < 40;
    let claro = px.chunks_exact(4).filter(|p| gris(p)).map(|p| p[..3].iter().copied().max().unwrap()).max();
    if claro.map_or(true, |c| c >= 140) { return; }
    for p in px.chunks_exact_mut(4) { if gris(p) { p[..3].fill(225); } }
}

/// Lee el `WM_COPYDATA` de una app y apunta el icono. No cambia el mensaje: se reenvía igual.
unsafe fn observar(l: isize) {
    let cds = &*(l as *const COPYDATASTRUCT);
    if cds.dw_data != 1 || cds.lp_data.is_null() || cds.cb_data < 32 {
        return;
    }
    let mut td: TrayData = std::mem::zeroed();
    let n = (cds.cb_data as usize).min(std::mem::size_of::<TrayData>());
    ptr::copy_nonoverlapping(cds.lp_data, &mut td as *mut TrayData as *mut u8, n);
    if td.firma != FIRMA_TRAYDATA {
        return;
    }
    let nid = td.nid;
    let guid = nid
        .guid
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let hicon = if (td.mensaje == NIM_ADD || td.mensaje == NIM_MODIFY)
        && nid.flags & NIF_ICON != 0
        && nid.hicon != 0
    {
        CopyIcon(nid.hicon as isize)
    } else {
        0
    };
    let tip = de_utf16(&nid.tip);
    let mut m = compartido().modelo.lock().unwrap();
    if !m.aplicar(
        td.mensaje,
        nid.hwnd,
        nid.uid,
        nid.flags,
        nid.callback,
        &tip,
        nid.state,
        nid.state_mask,
        nid.version,
        &guid,
        hicon,
    ) && hicon != 0
    {
        DestroyIcon(hicon);
    }
}

fn arrancar_ventana() {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let clase = ancho(CLASE_BARRA);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.estilo = 0;
        wc.wndproc = wndproc as *const () as usize;
        wc.instancia = hinst;
        wc.nombre_clase = clase.as_ptr();
        RegisterClassW(&wc);
        let vacio = ancho("");
        let h = CreateWindowExW(
            ESTILO_EX,
            clase.as_ptr(),
            vacio.as_ptr(),
            ESTILO, // nunca se muestra
            0,
            0,
            0,
            0,
            0,
            0,
            hinst,
            ptr::null_mut(),
        );
        // la que hace de lista de tareas, en este mismo hilo
        let clase2 = ancho("NegaListaTareas");
        let mut wc2: WNDCLASSW = std::mem::zeroed();
        wc2.wndproc = lista_proc as *const () as usize;
        wc2.instancia = hinst;
        wc2.nombre_clase = clase2.as_ptr();
        RegisterClassW(&wc2);
        compartido().lista.store(CreateWindowExW(0, clase2.as_ptr(), vacio.as_ptr(), 0x8000_0000, 0, 0, 0, 0, 0, 0, hinst, ptr::null_mut()), Ordering::Relaxed);
        *compartido().ventana.lock().unwrap() = h;
        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

// ---------- proceso ----------
fn json_iconos() -> String {
    let mut m = compartido().modelo.lock().unwrap();
    m.podar();
    let rev = m.rev;
    let mut items: Vec<&Icono> = m.items.values().collect();
    items.sort_by(|a, b| a.clave.cmp(&b.clave));
    let mut s = format!("{{\"t\":\"iconos\",\"rev\":{rev},\"items\":[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"clave\":\"{}\",\"hwnd\":{},\"uid\":{},\"guid\":\"{}\",\"tip\":\"{}\",\"oculto\":{},\"version\":{},\"callback\":{},\"irev\":{}}}",
            esc(&it.clave),
            it.hwnd,
            it.uid,
            esc(&it.guid),
            esc(&it.tip),
            it.oculto,
            it.version,
            it.callback,
            it.irev
        ));
    }
    s.push_str("]}");
    s
}

fn json_icono(clave: &str) -> String {
    let m = compartido().modelo.lock().unwrap();
    let it = match m.items.get(clave) {
        Some(it) => it.clone(),
        None => return format!("{{\"t\":\"error\",\"motivo\":\"no existe {}\"}}", esc(clave)),
    };
    drop(m);
    match pixeles(it.hicon) {
        Some((w, h, datos)) => format!(
            "{{\"t\":\"icono\",\"clave\":\"{}\",\"ancho\":{},\"alto\":{},\"irev\":{},\"bgra\":\"{}\"}}",
            esc(clave),
            w,
            h,
            it.irev,
            b64(&datos)
        ),
        None => format!("{{\"t\":\"error\",\"motivo\":\"sin icono\"}}"),
    }
}

/// Pone la ventana delante en orden Z: `FindWindow("Shell_TrayWnd")` devuelve la primera, y las
/// apps mandan sus iconos a esa. Si se queda detrás de la de Explorer, aquí no llega nada.
fn al_frente(h: isize) {
    unsafe {
        SetWindowPos(
            h,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
        )
    };
}

/// Copia el rectángulo de la barra de Explorer: hay apps que leen `GetWindowRect(FindWindow(...))`.
fn calcar_rect(h: isize, explorer: isize) {
    if h == 0 || explorer == 0 {
        return;
    }
    // Windows busca la lista de tareas en la primera `Shell_TrayWnd`, que ahora es esta. Sin este dato
    // ninguna app podía poner sus botones de miniatura, su barra de progreso ni su aviso en el icono.
    let clave = ancho("TaskbandHWND");
    let c = compartido();
    unsafe {
        let real = GetPropW(explorer, clave.as_ptr());
        c.lista_real.store(real, Ordering::Relaxed);
        let mia = match c.lista.load(Ordering::Relaxed) { 0 => real, q => q };
        if real != 0 && GetPropW(h, clave.as_ptr()) != mia {
            SetPropW(h, clave.as_ptr(), mia);
        }
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(explorer, &mut r) != 0 {
            SetWindowPos(
                h,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

/// Avisa a las apps de que vuelvan a registrar sus iconos, como hace Windows al reiniciar Explorer.
/// `SendNotifyMessage` no bloquea aunque alguna ventana del sistema esté colgada.
fn anunciar() {
    let c = compartido();
    unsafe { SendNotifyMessageW(0xFFFF, c.wm_taskbar_created, 0, 0) };
}

/// Cada 1,5 s: seguir el primero, calcar el rectángulo de la barra y olvidar iconos de apps cerradas.
fn mantener_al_frente() {
    let c = compartido();
    let h = *c.ventana.lock().unwrap();
    if h == 0 {
        return;
    }
    let propia = unsafe { GetCurrentProcessId() };
    let ex = barra_de_explorer(propia);
    if ex != 0 {
        *c.explorer.lock().unwrap() = ex;
        calcar_rect(h, ex);
    }
    let primera = unsafe { FindWindowW(ancho(CLASE_BARRA).as_ptr(), ptr::null()) };
    if primera != h {
        al_frente(h);
    }
    c.modelo.lock().unwrap().podar();
}

/// Vigila el proceso padre: si Nega muere, el receptor se cierra y Windows vuelve a usar su barra.
fn vigilar_padre(pid: u32) {
    if pid == 0 {
        return;
    }
    let _ = std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        unsafe {
            // WaitForSingleObject con 0 solo pide SYNCHRONIZE. `GetExitCodeProcess` pide además
            // consultar el proceso y aquí devolvía error, así que el receptor se tomaba por huérfano
            // y se cerraba cada comprobación (Nega lo relanzaba cada 5 s y el Dock perdía los iconos).
            let h = OpenProcess(SYNCHRONIZE, 0, pid);
            if h == 0 {
                registro(&format!("padre {pid} ya no existe: cierro"));
                std::process::exit(0);
            }
            let espera = WaitForSingleObject(h, 0);
            CloseHandle(h);
            if espera == WAIT_OBJECT_0 {
                registro(&format!("padre {pid} terminó: cierro"));
                std::process::exit(0);
            } else if espera != WAIT_TIMEOUT {
                // Sin poder saberlo, se queda: es peor dejar el Dock sin iconos que un proceso de más.
                registro(&format!("padre {pid}: espera={espera}, sigo"));
            }
        }
    });
}

// ---------- publicación a Nega ----------

/// PNG del icono, guardado por clave y revisión: no se recodifica si no cambió.
fn png_de(clave: &str, irev: u32, hicon: isize) -> Option<(u32, Vec<u8>)> {
    thread_local! {
        static C: std::cell::RefCell<HashMap<String, (u32, Vec<u8>)>> =
            std::cell::RefCell::new(HashMap::new());
    }
    C.with(|c| {
        let mut m = c.borrow_mut();
        if m.len() > 512 {
            m.clear();
        }
        if let Some((rev, datos)) = m.get(clave) {
            if *rev == irev {
                return Some((icono_lado(datos), datos.clone()));
            }
        }
        let (w, h, bgra) = pixeles(hicon)?;
        let bytes = png::png_rgba(w as u32, h as u32, &png::bgra_a_rgba(&bgra));
        m.insert(clave.to_string(), (irev, bytes.clone()));
        Some((w as u32, bytes))
    })
}

/// Lado del icono dentro del PNG (el IHDR guarda ancho y alto en big endian, byte 16).
fn icono_lado(png_bytes: &[u8]) -> u32 {
    let mut v = [0u8; 4];
    v.copy_from_slice(&png_bytes[16..20]);
    u32::from_be_bytes(v)
}

/// Arma el retrato con el mismo formato que manda `nega/traytap.py` y lo publica.
fn publicar_retrato(sesion: &mut http::Sesion, token: &str) -> u32 {
    let (rev, ventana, items, botones) = {
        let m = compartido().modelo.lock().unwrap();
        let items: Vec<Icono> = m.items.values().take(256).cloned().collect();
        (m.rev, *compartido().ventana.lock().unwrap(), items, m.botones.clone())
    };
    let mut s = format!("{{\"rev\":{rev},\"tap\":{ventana},\"items\":[");
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let (pid, exe) = exe_de_hwnd(it.hwnd);
        let (lado, png_bytes) = match png_de(&it.clave, it.irev, it.hicon) {
            Some((w, b)) => (w, png::b64_icono(&b)),
            None => (0, String::new()),
        };
        s.push_str(&format!(
            "{{\"key\":\"{}\",\"hwnd\":{},\"uid\":{},\"guid\":\"{}\",\"cb\":{},\"version\":{},\"tip\":\"{}\",\"hidden\":{},\"pid\":{},\"exe\":\"{}\",\"size\":{},\"irev\":{},\"png\":\"{}\"}}",
            esc(&it.clave),
            it.hwnd,
            it.uid,
            esc(&it.guid),
            it.callback,
            it.version,
            esc(&it.tip),
            it.oculto,
            pid,
            esc(&exe),
            lado,
            it.irev,
            png_bytes
        ));
    }
    s.push_str("],\"thumbs\":[");
    let mut coma = "";
    for (h, v) in &botones {
        for q in v {
            s.push_str(&format!("{coma}{{\"hwnd\":{h},\"id\":{},\"flags\":{},\"tip\":\"{}\",\"irev\":{},\"png\":\"{}\"}}", q.id, q.flags, esc(&q.tip), q.irev, if q.png.is_empty() { String::new() } else { png::b64_icono(&q.png) }));
            coma = ",";
        }
    }
    s.push_str("]}");
    let cabeceras = format!("Content-Type: application/json\r\nX-Nega-Tap: {token}\r\n");
    let codigo = sesion.post("/api/local/traytap", &cabeceras, s.as_bytes());
    if codigo != 200 {
        registro(&format!(
            "publicar rev={rev} iconos={} -> HTTP {codigo}",
            items.len()
        ));
    }
    codigo
}

/// Publica en cuanto cambia algo, con un latido cada 5 s aunque no cambie nada.
fn publicador(puerto: u16, token: String) {
    let mut ultimo_rev = u64::MAX;
    let mut ultima = Instant::now() - Duration::from_secs(60);
    let mut sesion = http::Sesion::nueva(puerto);
    loop {
        std::thread::sleep(Duration::from_millis(120)); // solo mira un número
        let (rev, hay) = {
            let m = compartido().modelo.lock().unwrap();
            (m.rev, !m.items.is_empty() || !m.botones.is_empty())
        };
        if !hay {
            continue;
        }
        // Latido cada 8 s: Nega da el retrato por viejo a los 20 s.
        let toca = rev != ultimo_rev || ultima.elapsed() >= Duration::from_secs(8);
        if !toca || ultima.elapsed() < Duration::from_millis(150) {
            continue;
        }
        let mut hecho = false;
        for intento in 0..2 {
            if sesion.is_none() {
                sesion = http::Sesion::nueva(puerto);
            }
            let codigo = match sesion.as_mut() {
                Some(s) => publicar_retrato(s, &token),
                None => 0,
            };
            if codigo > 0 {
                hecho = true;
                break;
            }
            if intento == 0 {
                sesion = None; // conexión muerta (Nega reiniciado): se abre otra
            }
        }
        if hecho {
            ultimo_rev = rev;
            ultima = Instant::now();
        }
    }
}

pub fn servir(
    padre: u32,
    forzar: bool,
    puerto: u16,
    token: String,
    log: Option<std::path::PathBuf>,
) -> ! {
    if let Some(ruta) = &log {
        abrir_registro(ruta);
    }
    registro(&format!(
        "inicio pid={} padre={padre} forzar={forzar} puerto={puerto} publica={}",
        unsafe { GetCurrentProcessId() },
        puerto != 0 && !token.is_empty()
    ));
    // La ventana necesita su propio hilo: ahí vive su bucle de mensajes.
    std::thread::Builder::new()
        .name("bandeja-ventana".to_string())
        .spawn(arrancar_ventana)
        .expect("no pude crear el hilo de la ventana");
    vigilar_padre(padre);
    // Esperar a que la ventana exista antes de contestar: el primer `iconos` ya tiene que valer.
    for _ in 0..200 {
        if *compartido().ventana.lock().unwrap() != 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let propia = unsafe { GetCurrentProcessId() };
    compartido().lista_real.store(unsafe { GetPropW(barra_de_explorer(propia), ancho("TaskbandHWND").as_ptr()) }, Ordering::Relaxed);
    let otros = otros_taps(propia);
    if forzar && !otros.is_empty() {
        // Sustituir al receptor de Python: se le da tiempo a que su ventana desaparezca (si no,
        // se queda él los iconos y aquí no llega nada).
        let limite = Instant::now() + Duration::from_secs(15);
        while Instant::now() < limite {
            std::thread::sleep(Duration::from_millis(250));
            let q = otros_taps(propia);
            if q.is_empty() {
                break;
            }
        }
    }
    let otros = otros_taps(propia);
    if !otros.is_empty() && !forzar {
        // Hay otro receptor (el de Nega, en Python). No se toma el sitio: se queda de mirón, para
        // poder comparar los dos sin quitarle los iconos a la barra que el usuario está usando.
        eprintln!(
            "nega-nucleo: ya hay otro receptor de bandeja ({}). Modo pasivo: no tomo el sitio.\n\
             Para sustituirlo, cierra Nega o usa --forzar.",
            otros.len()
        );
        registro(&format!("pasivo: hay {} receptores más", otros.len()));
    } else {
        let h = *compartido().ventana.lock().unwrap();
        al_frente(h);
        mantener_al_frente();
        anunciar();
        registro(&format!("tomo el sitio ventana={h}"));
        let _ = std::thread::Builder::new()
            .name("bandeja-vigia".to_string())
            .spawn(|| loop {
                std::thread::sleep(Duration::from_millis(2500));
                mantener_al_frente();
            });
        // Segunda llamada: las apps que se lo mandaron al receptor que se acaba de ir se han
        // quedado sin sitio. Con este aviso vuelven a registrarlo y llega aquí.
        let _ = std::thread::Builder::new()
            .name("bandeja-anuncio".to_string())
            .spawn(|| {
                std::thread::sleep(Duration::from_millis(2500));
                anunciar();
            });
    }
    if puerto != 0 && !token.is_empty() {
        let _ = std::thread::Builder::new()
            .name("bandeja-publica".to_string())
            .spawn(move || publicador(puerto, token));
    }
    let entrada = std::io::stdin();
    for linea in entrada.lock().lines() {
        let l = match linea {
            Ok(l) => l,
            Err(_) => break,
        };
        let mut it = l.split_whitespace();
        let respuesta = match it.next().unwrap_or("") {
            "" => continue,
            "iconos" => json_iconos(),
            "icono" => json_icono(it.next().unwrap_or("")),
            "ping" => format!(
                "{{\"t\":\"pong\",\"modo\":\"bandeja\",\"pasivo\":{},\"version\":\"{}\",\"ventana\":{},\"copydata\":{},\"reenvios\":{}}}",
                !otros.is_empty() && !forzar,
                env!("CARGO_PKG_VERSION"),
                *compartido().ventana.lock().unwrap(),
                compartido().copy_data.load(Ordering::Relaxed),
                compartido().reenvios.load(Ordering::Relaxed)
            ),
            // Volver a pedir a las apps que registren sus iconos (para pruebas y tras cerrar otro receptor).
            "anunciar" => {
                anunciar();
                "{\"t\":\"anunciado\"}".to_string()
            }
            "cerrar" => {
                registro("cerrar pedido");
                std::process::exit(0)
            }
            otro => format!("{{\"t\":\"error\",\"motivo\":\"comando desconocido: {}\"}}", esc(otro)),
        };
        println!("{respuesta}");
        if std::io::stdout().flush().is_err() {
            break;
        }
    }
    // Sin entrada estándar. Si lo lanzó Nega (--padre), se queda vivo igual: la ventana tiene que
    // seguir ahí para que Windows mande los iconos aquí. Sin --padre (a mano o en una prueba) se
    // cierra, para no dejar procesos sueltos.
    if padre != 0 {
        registro("sin entrada estándar: sigo vivo");
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }
    registro("fin");
    std::process::exit(0)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    fn boton(masc: u32, id: u32, icono: u32, tip: &str, flags: u32) -> Vec<u8> {
        let mut v = vec![];
        for q in [masc, id, 0, icono] { v.extend(q.to_le_bytes()); }
        let mut t: Vec<u8> = tip.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        t.resize(520, 0);
        v.extend(t);
        v.extend(flags.to_le_bytes());
        v
    }

    #[test]
    fn lee_los_botones_de_una_app_y_sus_cambios() {
        let mut d = 2u32.to_le_bytes().to_vec();
        d.extend(boton(0xE, 40001, 7, "Silenciar", 0));
        d.extend(boton(8, 40002, 0, "", 8));
        let v = leer_botones(&d, |h| vec![h as u8]);
        assert_eq!((v.len(), v[0].1.id, v[0].1.tip.as_str(), v[0].1.png.clone(), v[1].1.flags), (2, 40001, "Silenciar", vec![7], 8));
        let mut m = Modelo::new();
        m.poner_botones(5, v);
        // solo cambia el icono: el texto y el estado se quedan
        let mut c = 1u32.to_le_bytes().to_vec();
        c.extend(boton(2, 40001, 9, "", 0));
        m.poner_botones(5, leer_botones(&c, |h| vec![h as u8]));
        let q = &m.botones[&5];
        assert_eq!((q.len(), q[0].tip.as_str(), q[0].png[0], q[0].irev), (2, "Silenciar", 9, 2));
    }

    #[test]
    fn datos_cortados_o_raros_no_rompen_nada() {
        assert!(leer_botones(&[], |_| vec![]).is_empty());
        assert!(leer_botones(&[255; 40], |_| vec![]).is_empty());
        assert_eq!(leer_botones(&[255; 5000], |_| vec![]).len(), 7);
        assert!(mensaje_de_lista(0x44E).is_none() && mensaje_de_lista(0x10).is_none());
    }

    #[test]
    fn los_iconos_oscuros_se_aclaran_y_la_raya_roja_se_queda() {
        let mut px = [[96u8, 86, 79, 255], [71, 71, 240, 255], [0, 0, 0, 0]].concat();
        aclarar(&mut px);
        assert_eq!(px, [[225u8, 225, 225, 255], [71, 71, 240, 255], [0, 0, 0, 0]].concat());
        let mut claro = vec![190u8, 187, 185, 255];
        aclarar(&mut claro);
        assert_eq!(claro, [190, 187, 185, 255]);
    }
}

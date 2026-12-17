//! Declaraciones mínimas de la API de Windows que usa el núcleo.
//!
//! Todo es de solo lectura: aquí no se esconde la barra, no se mueve ninguna ventana y no se
//! toca ningún ajuste del sistema. Sirve para medir qué hay de verdad en la pantalla.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::ffi::c_void;
use std::ptr;

pub type HWND = isize;
pub type HDC = isize;
pub type HANDLE = isize;
pub type LPARAM = isize;
pub type BOOL = i32;

pub const SW_SHOW: i32 = 5;
pub const GW_OWNER: u32 = 4;
pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;
pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
pub const MONITORINFOF_PRIMARY: u32 = 1;
pub const DWMWA_CLOAKED: u32 = 14;
pub const ABM_GETSTATE: u32 = 0x0000_0004;
pub const ABS_AUTOHIDE: usize = 0x0000_0001;
pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct MONITORINFOEXW {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
    pub szDevice: [u16; 32],
}

impl Default for MONITORINFOEXW {
    fn default() -> Self {
        MONITORINFOEXW {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
            szDevice: [0; 32],
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct SYSTEMTIME {
    pub wYear: u16,
    pub wMonth: u16,
    pub wDayOfWeek: u16,
    pub wDay: u16,
    pub wHour: u16,
    pub wMinute: u16,
    pub wSecond: u16,
    pub wMilliseconds: u16,
}

#[repr(C)]
#[derive(Default)]
pub struct FILETIME {
    pub dwLowDateTime: u32,
    pub dwHighDateTime: u32,
}

#[repr(C)]
pub struct PROCESS_MEMORY_COUNTERS_EX {
    pub cb: u32,
    pub PageFaultCount: u32,
    pub PeakWorkingSetSize: usize,
    pub WorkingSetSize: usize,
    pub QuotaPeakPagedPoolUsage: usize,
    pub QuotaPagedPoolUsage: usize,
    pub QuotaPeakNonPagedPoolUsage: usize,
    pub QuotaNonPagedPoolUsage: usize,
    pub PagefileUsage: usize,
    pub PeakPagefileUsage: usize,
    pub PrivateUsage: usize,
}

#[repr(C)]
pub struct APPBARDATA {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uCallbackMessage: u32,
    pub uEdge: u32,
    pub rc: RECT,
    pub lParam: isize,
}

pub type MONITORENUMPROC = unsafe extern "system" fn(isize, HDC, *mut RECT, LPARAM) -> BOOL;
pub type WNDENUMPROC = unsafe extern "system" fn(HWND, LPARAM) -> BOOL;

#[link(name = "user32")]
extern "system" {
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn GetClassNameW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub fn IsWindow(hwnd: HWND) -> BOOL;
    pub fn IsIconic(hwnd: HWND) -> BOOL;
    pub fn IsZoomed(hwnd: HWND) -> BOOL;
    pub fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
    pub fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    pub fn MonitorFromWindow(hwnd: HWND, flags: u32) -> isize;
    pub fn MonitorFromPoint(pt: POINT, flags: u32) -> isize;
    pub fn EnumDisplayMonitors(
        hdc: HDC,
        clip: *const RECT,
        cb: MONITORENUMPROC,
        data: LPARAM,
    ) -> BOOL;
    pub fn GetMonitorInfoW(mon: isize, info: *mut MONITORINFOEXW) -> BOOL;
    pub fn EnumWindows(cb: WNDENUMPROC, data: LPARAM) -> BOOL;
    pub fn FindWindowW(clase: *const u16, titulo: *const u16) -> HWND;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn OpenProcess(access: u32, heredar: BOOL, pid: u32) -> HANDLE;
    pub fn CloseHandle(h: HANDLE) -> BOOL;
    pub fn QueryFullProcessImageNameW(
        h: HANDLE,
        flags: u32,
        buf: *mut u16,
        len: *mut u32,
    ) -> BOOL;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetProcessTimes(
        h: HANDLE,
        creacion: *mut FILETIME,
        salida: *mut FILETIME,
        kernel: *mut FILETIME,
        usuario: *mut FILETIME,
    ) -> BOOL;
    pub fn K32GetProcessMemoryInfo(
        h: HANDLE,
        pmc: *mut PROCESS_MEMORY_COUNTERS_EX,
        cb: u32,
    ) -> BOOL;
    pub fn GetLocalTime(st: *mut SYSTEMTIME);
    pub fn GetTickCount64() -> u64;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmGetWindowAttribute(
        hwnd: HWND,
        atributo: u32,
        valor: *mut c_void,
        tam: u32,
    ) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn SHQueryUserNotificationState(estado: *mut u32) -> i32;
    pub fn SHAppBarMessage(mensaje: u32, datos: *mut APPBARDATA) -> usize;
}

// ---------- ayudas ----------

pub fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn de_utf16(buf: &[u16]) -> String {
    let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..fin])
}

pub fn titulo(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; n as usize + 1];
        let leido = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if leido <= 0 {
            return String::new();
        }
        de_utf16(&buf)
    }
}

pub fn clase(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 {
            return String::new();
        }
        de_utf16(&buf)
    }
}

pub fn rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) != 0 {
            Some(r)
        } else {
            None
        }
    }
}

/// True si el compositor (DWM) tiene la ventana guardada: sigue siendo «visible» para Windows
/// pero el usuario no la ve. Es lo que hacía contar un vídeo ya cerrado como pantalla completa.
pub fn ocluida(hwnd: HWND) -> bool {
    unsafe {
        let mut v: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut v as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        hr == 0 && v != 0
    }
}

pub fn exe_de(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return String::new();
        }
        let ruta = de_utf16(&buf[..len as usize]);
        ruta.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    }
}

pub fn pid_de(hwnd: HWND) -> u32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

#[derive(Clone)]
pub struct Monitor {
    pub hmon: isize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primario: bool,
    pub dispositivo: String,
}

unsafe extern "system" fn cb_monitor(hmon: isize, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
    let lista = &mut *(data as *mut Vec<Monitor>);
    let mut info = MONITORINFOEXW::default();
    info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmon, &mut info) != 0 {
        lista.push(Monitor {
            hmon,
            x: info.rcMonitor.left,
            y: info.rcMonitor.top,
            w: info.rcMonitor.right - info.rcMonitor.left,
            h: info.rcMonitor.bottom - info.rcMonitor.top,
            primario: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            dispositivo: de_utf16(&info.szDevice.iter().map(|c| *c as u16).collect::<Vec<u16>>()),
        });
    }
    1
}

/// Monitores en el orden que da Windows: el primero no siempre es el principal (ver `primario`).
pub fn monitores() -> Vec<Monitor> {
    let mut lista: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            0,
            ptr::null(),
            cb_monitor,
            &mut lista as *mut Vec<Monitor> as LPARAM,
        );
    }
    lista
}

pub fn hmon_de_ventana(hwnd: HWND) -> isize {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

pub fn cpu_ms_propio() -> u64 {
    unsafe {
        let mut c = FILETIME::default();
        let mut s = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut s, &mut k, &mut u) == 0 {
            return 0;
        }
        let a = ((k.dwHighDateTime as u64) << 32) | k.dwLowDateTime as u64;
        let b = ((u.dwHighDateTime as u64) << 32) | u.dwLowDateTime as u64;
        (a + b) / 10_000
    }
}

pub fn mem_mb_propia() -> f64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ) == 0
        {
            return 0.0;
        }
        pmc.PrivateUsage as f64 / (1024.0 * 1024.0)
    }
}

/// Hora local con milisegundos, para cruzar la grabación con los registros de `datos\`.
pub fn hora_local() -> String {
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

/// Botón de Windows pulsado, pantalla completa, etc. (0 = normal).
pub fn quns() -> Option<u32> {
    unsafe {
        let mut v: u32 = 0;
        if SHQueryUserNotificationState(&mut v as *mut u32) == 0 {
            Some(v)
        } else {
            None
        }
    }
}

pub fn barra_autocultar() -> bool {
    unsafe {
        let mut datos: APPBARDATA = std::mem::zeroed();
        datos.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        let r = SHAppBarMessage(ABM_GETSTATE, &mut datos);
        r & ABS_AUTOHIDE != 0
    }
}

pub fn ventana_de_clase(clase_nombre: &str) -> HWND {
    let w = ancho(clase_nombre);
    unsafe { FindWindowW(w.as_ptr(), ptr::null()) }
}

pub fn visible(hwnd: HWND) -> bool {
    hwnd != 0 && unsafe { IsWindowVisible(hwnd) != 0 }
}

// ---------- carpetas de datos de Nega ----------
// Las mismas que usa el backend: `NEGA_DATA_DIR` si está, si no `<raíz>\datos`, donde la raíz es la
// carpeta que contiene `nega\__init__.py` subiendo desde el exe (sirve para
// `nucleo\target\release\` y para `runtime\`). Estante y Recibidos salen de `datos\config.json`
// (`shelf_dir`, `received_dir`) porque el usuario puede cambiarlos.

pub fn dir_datos() -> String {
    if let Ok(v) = std::env::var("NEGA_DATA_DIR") {
        let v = v.trim().trim_matches('"').to_string();
        if !v.is_empty() {
            return v;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for d in exe.ancestors().skip(1) {
            if d.join("nega").join("__init__.py").is_file() {
                return d.join("datos").to_string_lossy().into_owned();
            }
        }
    }
    std::env::current_dir()
        .map(|d| d.join("datos").to_string_lossy().into_owned())
        .unwrap_or_else(|_| "datos".to_string())
}

/// Valor de una clave de texto de primer nivel en `datos\config.json`, ya sin escapes JSON.
pub fn config_texto(clave: &str) -> Option<String> {
    let json = std::fs::read_to_string(format!("{}\\config.json", dir_datos())).ok()?;
    let patron = format!("\"{}\"", clave);
    let i = json.find(&patron)? + patron.len();
    let resto = json[i..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut it = resto.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = it.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('?'));
                }
                o => out.push(o),
            },
            o => out.push(o),
        }
    }
    None
}

pub fn dir_estante() -> String {
    config_texto("shelf_dir").filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{}\\Estante", dir_datos()))
}

pub fn dir_recibidos() -> String {
    config_texto("received_dir").filter(|s| !s.is_empty()).unwrap_or_else(|| format!("{}\\Recibidos", dir_datos()))
}

#[link(name = "user32")]
extern "system" {
    fn MsgWaitForMultipleObjects(n: u32, handles: *const HANDLE, todos: BOOL, ms: u32, mascara: u32) -> u32;
}

/// Espera hasta `ms` milisegundos, pero vuelve en cuanto llega un mensaje (ratón, teclado,
/// repintado). Sustituye al `sleep` fijo de los bucles de las ventanas: antes se atendía un solo
/// mensaje por vuelta y lo demás esperaba 8-16 ms en cola, de ahí el teclado y el ratón a saltos.
pub fn esperar_mensajes(ms: u32) {
    const QS_ALLINPUT: u32 = 0x04FF;
    unsafe { MsgWaitForMultipleObjects(0, std::ptr::null(), 0, ms, QS_ALLINPUT); }
}

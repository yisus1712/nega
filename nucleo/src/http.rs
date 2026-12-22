//! POST a la ruta local de Nega con WinInet, declarado a mano como el resto de Win32.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::ptr;

type HINTERNET = *mut c_void;

const INTERNET_OPEN_TYPE_PRECONFIG: u32 = 0;
const INTERNET_SERVICE_HTTP: u32 = 3;
const INTERNET_FLAG_RELOAD: u32 = 0x8000_0000;
const INTERNET_FLAG_NO_CACHE_WRITE: u32 = 0x0400_0000;
const INTERNET_FLAG_NO_UI: u32 = 0x0000_0200;

#[link(name = "wininet")]
extern "system" {
    fn InternetOpenW(
        agente: *const u16,
        acceso: u32,
        proxy: *const u16,
        excepciones: *const u16,
        flags: u32,
    ) -> HINTERNET;
    fn InternetConnectW(
        sesion: HINTERNET,
        servidor: *const u16,
        puerto: u16,
        usuario: *const u16,
        clave: *const u16,
        servicio: u32,
        flags: u32,
        contexto: usize,
    ) -> HINTERNET;
    fn HttpOpenRequestW(
        conexion: HINTERNET,
        verbo: *const u16,
        ruta: *const u16,
        version: *const u16,
        referer: *const u16,
        tipos: *const *const u16,
        flags: u32,
        contexto: usize,
    ) -> HINTERNET;
    fn HttpSendRequestW(
        peticion: HINTERNET,
        cabeceras: *const u16,
        largo_cabeceras: i32,
        cuerpo: *const c_void,
        largo_cuerpo: u32,
    ) -> i32;
    fn HttpQueryInfoW(
        peticion: HINTERNET,
        nivel: u32,
        info: *mut c_void,
        largo: *mut u32,
        indice: *mut u32,
    ) -> i32;
    fn InternetReadFile(h: HINTERNET, buf: *mut c_void, pedir: u32, leidos: *mut u32) -> i32;
    fn InternetCloseHandle(h: HINTERNET) -> i32;
    fn InternetOpenUrlW(
        sesion: HINTERNET,
        url: *const u16,
        cabeceras: *const u16,
        largo_cabeceras: u32,
        flags: u32,
        contexto: usize,
    ) -> HINTERNET;
}

const INTERNET_FLAG_SECURE: u32 = 0x0080_0000;

const HTTP_QUERY_STATUS_CODE: u32 = 19;

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Conexión abierta a la ruta local de Nega. Se abre una vez y se reutiliza: abrirla en cada
/// publicación costaba más que todo lo demás junto.
pub struct Sesion {
    sesion: HINTERNET,
    conexion: HINTERNET,
}

impl Sesion {
    pub fn nueva(puerto: u16) -> Option<Sesion> {
        unsafe {
            let agente = ancho("NegaNucleo");
            let sesion = InternetOpenW(
                agente.as_ptr(),
                INTERNET_OPEN_TYPE_PRECONFIG,
                ptr::null(),
                ptr::null(),
                0,
            );
            if sesion.is_null() {
                return None;
            }
            let servidor = ancho("127.0.0.1");
            let conexion = InternetConnectW(
                sesion,
                servidor.as_ptr(),
                puerto,
                ptr::null(),
                ptr::null(),
                INTERNET_SERVICE_HTTP,
                0,
                0,
            );
            if conexion.is_null() {
                InternetCloseHandle(sesion);
                return None;
            }
            Some(Sesion { sesion, conexion })
        }
    }
}

impl Drop for Sesion {
    fn drop(&mut self) {
        unsafe {
            InternetCloseHandle(self.conexion);
            InternetCloseHandle(self.sesion);
        }
    }
}

/// GET que devuelve el cuerpo de la respuesta como texto. Para leer JSON del backend.
impl Sesion {
    pub fn get(&mut self, ruta: &str) -> (u32, String) {
        let (c, b) = self.get_bytes(ruta);
        (c, String::from_utf8_lossy(&b).into_owned())
    }

    /// GET que devuelve el cuerpo tal cual (imágenes). El texto se convierte al final: partirlo en
    /// trozos de 4 KB rompía las letras con tilde que caían justo en el corte.
    pub fn get_bytes(&mut self, ruta: &str) -> (u32, Vec<u8>) {
        unsafe {
            let conexion = self.conexion;
            let verbo = ancho("GET");
            let ruta_w = ancho(ruta);
            let peticion = HttpOpenRequestW(
                conexion,
                verbo.as_ptr(),
                ruta_w.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI,
                0,
            );
            if peticion.is_null() {
                return (0, Vec::new());
            }
            let ok = HttpSendRequestW(peticion, ptr::null(), 0, ptr::null(), 0);
            let mut codigo: u32 = 0;
            if ok != 0 {
                let mut buf = [0u16; 32];
                let mut largo = (buf.len() * 2) as u32;
                let mut indice: u32 = 0;
                let info = HttpQueryInfoW(
                    peticion,
                    HTTP_QUERY_STATUS_CODE,
                    buf.as_mut_ptr() as *mut c_void,
                    &mut largo,
                    &mut indice,
                );
                if info != 0 {
                    let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    codigo = String::from_utf16_lossy(&buf[..fin]).trim().parse().unwrap_or(0);
                }
            }
            let mut cuerpo: Vec<u8> = Vec::new();
            if codigo > 0 {
                let mut trozo = [0u8; 4096];
                loop {
                    let mut leidos = 0u32;
                    if InternetReadFile(
                        peticion,
                        trozo.as_mut_ptr() as *mut c_void,
                        trozo.len() as u32,
                        &mut leidos,
                    ) == 0
                        || leidos == 0
                    {
                        break;
                    }
                    cuerpo.extend_from_slice(&trozo[..leidos as usize]);
                }
            }
            InternetCloseHandle(peticion);
            if ok == 0 { (0, Vec::new()) } else { (codigo, cuerpo) }
        }
    }
}

/// Responde con el código de estado HTTP (0 si no se pudo hablar con el servidor).
impl Sesion {
pub fn post(&mut self, ruta: &str, cabeceras: &str, cuerpo: &[u8]) -> u32 { self.envia("POST", ruta, cabeceras, cuerpo) }

pub fn envia(&mut self, metodo: &str, ruta: &str, cabeceras: &str, cuerpo: &[u8]) -> u32 { self.envia_leer(metodo, ruta, cabeceras, cuerpo, false).0 }

/// Como `post`, pero devuelve también lo que contesta el servidor.
pub fn post_leer(&mut self, ruta: &str, cabeceras: &str, cuerpo: &[u8]) -> (u32, String) {
    let (c, b) = self.envia_leer("POST", ruta, cabeceras, cuerpo, true);
    (c, String::from_utf8_lossy(&b).into_owned())
}

fn envia_leer(&mut self, metodo: &str, ruta: &str, cabeceras: &str, cuerpo: &[u8], leer: bool) -> (u32, Vec<u8>) {
    unsafe {
        let conexion = self.conexion;
        let verbo = ancho(metodo);
        let ruta_w = ancho(ruta);
        let peticion = HttpOpenRequestW(
            conexion,
            verbo.as_ptr(),
            ruta_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI,
            0,
        );
        if peticion.is_null() {
            return (0, Vec::new());
        }
        let cab = ancho(cabeceras);
        let ok = HttpSendRequestW(
            peticion,
            cab.as_ptr(),
            -1,
            cuerpo.as_ptr() as *const c_void,
            cuerpo.len() as u32,
        );
        let mut codigo: u32 = 0;
        let mut resp: Vec<u8> = Vec::new();
        if ok != 0 {
            let mut buf = [0u16; 32];
            let mut largo = (buf.len() * 2) as u32;
            let mut indice: u32 = 0;
            let info = HttpQueryInfoW(
                peticion,
                HTTP_QUERY_STATUS_CODE,
                buf.as_mut_ptr() as *mut c_void,
                &mut largo,
                &mut indice,
            );
            if info != 0 {
                let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                codigo = String::from_utf16_lossy(&buf[..fin]).trim().parse().unwrap_or(0);
            }
            // Vaciar la respuesta: si no, cerrar la petición puede cortar la conexión.
            let mut trozo = [0u8; 2048];
            loop {
                let mut leidos = 0u32;
                if InternetReadFile(
                    peticion,
                    trozo.as_mut_ptr() as *mut c_void,
                    trozo.len() as u32,
                    &mut leidos,
                ) == 0
                    || leidos == 0
                {
                    break;
                }
                if leer { resp.extend_from_slice(&trozo[..leidos as usize]); }
            }
        }
        InternetCloseHandle(peticion);
        if ok == 0 { (0, Vec::new()) } else { (codigo, resp) }
    }
}
}

/// GET a una URL completa (con https, para el tiempo de open-meteo). Devuelve (código, cuerpo).
/// La isla solo lo usa cuando el reposo enseña el clima; se hace cada 20 minutos.
pub fn get_url(url: &str) -> (u32, Vec<u8>) {
    unsafe {
        let agente = ancho("NegaNucleo");
        let sesion = InternetOpenW(agente.as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, ptr::null(), ptr::null(), 0);
        if sesion.is_null() { return (0, Vec::new()); }
        let url_w = ancho(url);
        let mut flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI;
        if url.starts_with("https://") { flags |= INTERNET_FLAG_SECURE; }
        let h = InternetOpenUrlW(sesion, url_w.as_ptr(), ptr::null(), 0, flags, 0);
        if h.is_null() {
            InternetCloseHandle(sesion);
            return (0, Vec::new());
        }
        let mut codigo: u32 = 0;
        let mut buf = [0u16; 32];
        let mut largo = (buf.len() * 2) as u32;
        let mut indice: u32 = 0;
        let info = HttpQueryInfoW(h, HTTP_QUERY_STATUS_CODE, buf.as_mut_ptr() as *mut c_void, &mut largo, &mut indice);
        if info != 0 {
            let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            codigo = String::from_utf16_lossy(&buf[..fin]).trim().parse().unwrap_or(0);
        }
        let mut cuerpo: Vec<u8> = Vec::new();
        if codigo > 0 {
            let mut trozo = [0u8; 4096];
            loop {
                let mut leidos = 0u32;
                if InternetReadFile(h, trozo.as_mut_ptr() as *mut c_void, trozo.len() as u32, &mut leidos) == 0 || leidos == 0 { break; }
                cuerpo.extend_from_slice(&trozo[..leidos as usize]);
            }
        }
        InternetCloseHandle(h);
        InternetCloseHandle(sesion);
        (codigo, cuerpo)
    }
}

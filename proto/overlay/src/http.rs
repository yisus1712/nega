//! Consulta al servidor local de Nega con WinInet, declarado a mano como el resto de Win32.

#![allow(non_snake_case)]

use std::ffi::c_void;

type HINTERNET = *mut c_void;

const INTERNET_OPEN_TYPE_PRECONFIG: u32 = 0;
const INTERNET_FLAG_RELOAD: u32 = 0x8000_0000;
const INTERNET_FLAG_NO_CACHE_WRITE: u32 = 0x0400_0000;

#[link(name = "wininet")]
extern "system" {
    fn InternetOpenW(
        agente: *const u16,
        acceso: u32,
        proxy: *const u16,
        excepciones: *const u16,
        flags: u32,
    ) -> HINTERNET;
    fn InternetOpenUrlW(
        h: HINTERNET,
        url: *const u16,
        cabeceras: *const u16,
        largo_cabeceras: u32,
        flags: u32,
        contexto: usize,
    ) -> HINTERNET;
    fn InternetReadFile(h: HINTERNET, buf: *mut c_void, pedir: u32, leidos: *mut u32) -> i32;
    fn InternetCloseHandle(h: HINTERNET) -> i32;
}

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// GET a una URL http y devuelve el cuerpo como texto.
pub fn get(url: &str) -> Option<String> {
    unsafe {
        let agente = ancho("NegaOverlayProto");
        let sesion = InternetOpenW(
            agente.as_ptr(),
            INTERNET_OPEN_TYPE_PRECONFIG,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if sesion.is_null() {
            return None;
        }
        let u = ancho(url);
        let peticion = InternetOpenUrlW(
            sesion,
            u.as_ptr(),
            std::ptr::null(),
            0,
            INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_RELOAD,
            0,
        );
        if peticion.is_null() {
            InternetCloseHandle(sesion);
            return None;
        }
        let mut cuerpo: Vec<u8> = Vec::new();
        let mut trozo = [0u8; 4096];
        loop {
            let mut leidos = 0u32;
            let ok = InternetReadFile(
                peticion,
                trozo.as_mut_ptr() as *mut c_void,
                trozo.len() as u32,
                &mut leidos,
            );
            if ok == 0 || leidos == 0 {
                break;
            }
            cuerpo.extend_from_slice(&trozo[..leidos as usize]);
        }
        InternetCloseHandle(peticion);
        InternetCloseHandle(sesion);
        Some(String::from_utf8_lossy(&cuerpo).into_owned())
    }
}

/// Saca dos datos del JSON sin librería: el modo y cuántos aparatos hay conectados.
pub fn datos(json: &str) -> (String, u32) {
    let modo = entre(json, "\"mode\": \"", "\"").unwrap_or_default();
    let conectados = entre(json, "\"connected\": ", ",")
        .or_else(|| entre(json, "\"connected\": ", "}"))
        .and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(0);
    (modo, conectados)
}

fn entre(s: &str, ini: &str, fin: &str) -> Option<String> {
    let i = s.find(ini)? + ini.len();
    let resto = &s[i..];
    let j = resto.find(fin)?;
    Some(resto[..j].to_string())
}

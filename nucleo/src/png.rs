//! PNG mínimo (RGBA, 8 bits) sin dependencias.
//!
//! Nega valida que el icono que manda el receptor sea un PNG de verdad (`PNG_SIG` + base64
//! estricto), así que el núcleo tiene que producir uno. Se usa deflate «sin comprimir» (bloques
//! guardados), que es válido y sobra para iconos de 16-48 px.

fn crc32(datos: &[u8]) -> u32 {
    let mut c: u32 = 0xFFFF_FFFF;
    for &b in datos {
        c ^= b as u32;
        for _ in 0..8 {
            let mascara = c & 1;
            c = (c >> 1) ^ (0xEDB8_8320u32 & mascara.wrapping_neg());
        }
    }
    !c
}

fn adler32(datos: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in datos {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn trozo(salida: &mut Vec<u8>, tipo: &[u8; 4], datos: &[u8]) {
    let mut t = Vec::with_capacity(4 + datos.len());
    t.extend_from_slice(tipo);
    t.extend_from_slice(datos);
    salida.extend_from_slice(&(datos.len() as u32).to_be_bytes());
    salida.extend_from_slice(&t);
    salida.extend_from_slice(&crc32(&t).to_be_bytes());
}

/// PNG de `w`×`h` a partir de píxeles RGBA (4 bytes por píxel, fila a fila).
pub fn png_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let esperado = (w as usize) * (h as usize) * 4;
    let pixeles = if rgba.len() >= esperado { &rgba[..esperado] } else { &rgba[..] };
    let mut crudo: Vec<u8> = Vec::with_capacity(esperado + h as usize);
    for fila in 0..h as usize {
        crudo.push(0); // filtro «ninguno»
        let ini = fila * w as usize * 4;
        let fin = (ini + w as usize * 4).min(pixeles.len());
        if ini < fin {
            crudo.extend_from_slice(&pixeles[ini..fin]);
        }
    }
    let mut z: Vec<u8> = vec![0x78, 0x01];
    if crudo.is_empty() {
        z.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    } else {
        let mut i = 0;
        while i < crudo.len() {
            let n = (crudo.len() - i).min(65535);
            let ultimo = i + n >= crudo.len();
            z.push(if ultimo { 1 } else { 0 });
            z.extend_from_slice(&(n as u16).to_le_bytes());
            z.extend_from_slice(&(!(n as u16)).to_le_bytes());
            z.extend_from_slice(&crudo[i..i + n]);
            i += n;
        }
    }
    z.extend_from_slice(&adler32(&crudo).to_be_bytes());

    let mut out = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    trozo(&mut out, b"IHDR", &ihdr);
    trozo(&mut out, b"IDAT", &z);
    trozo(&mut out, b"IEND", &[]);
    out
}

/// Base64 del PNG para el JSON del retrato.
pub fn b64_icono(datos: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(datos.len().div_ceil(3) * 4);
    for trozo in datos.chunks(3) {
        let b = [trozo[0], *trozo.get(1).unwrap_or(&0), *trozo.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if trozo.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if trozo.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

/// BGRA (lo que da GDI) a RGBA (lo que pide el PNG).
pub fn bgra_a_rgba(datos: &[u8]) -> Vec<u8> {
    let mut out = datos.to_vec();
    for p in out.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    out
}

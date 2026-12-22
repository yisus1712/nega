//! Los iconos de línea de la isla HTML (24×24, trazo redondeado), para que las dos islas se vean iguales.
//! `partes` lee el atributo `d` de un SVG; `Lienzo::icono` lo dibuja.

/// Generado a partir de `web/island/index.html`: círculos y rectángulos ya convertidos en trazos.
pub const PESTANAS: &[(&str, &str)] = &[
    ("music", "M9 18V5l11-2v13M3 18a3 3 0 1 1 6 0a3 3 0 1 1 -6 0zM14 16a3 3 0 1 1 6 0a3 3 0 1 1 -6 0z"),
    ("notifs", "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9M10.3 21a1.94 1.94 0 0 0 3.4 0"),
    ("activity", "m4 17 6-6-6-6M12 19h8"),
    ("shelf", "M3 7h6l2 2h10v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 7V5a2 2 0 0 1 2-2h4l2 2"),
    ("clip", "M8 4h8a2 2 0 0 1 2 2v13a2 2 0 0 1 -2 2h-8a2 2 0 0 1 -2 -2v-13a2 2 0 0 1 2 -2zM9 4V3h6v1M9 10h6M9 14h6M9 18h3"),
    ("widgets", "M5 3h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2zM15 3h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2zM5 13h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2zM15 13h4a2 2 0 0 1 2 2v4a2 2 0 0 1 -2 2h-4a2 2 0 0 1 -2 -2v-4a2 2 0 0 1 2 -2z"),
    ("remind", "M4 13a8 8 0 1 1 16 0a8 8 0 1 1 -16 0zM12 9v4l3 2M5 3 2 6M19 3l3 3"),
    ("controls", "M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0M14 6a2 2 0 1 1 4 0a2 2 0 1 1 -4 0zM8 12a2 2 0 1 1 4 0a2 2 0 1 1 -4 0zM16 18a2 2 0 1 1 4 0a2 2 0 1 1 -4 0z"),
    ("calls", "M3 14v-3a9 9 0 0 1 18 0v3M3 15a2 2 0 0 1 2-2h1v5H5a2 2 0 0 1-2-2zM18 13h1a2 2 0 0 1 2 2v1a2 2 0 0 1-2 2h-1z"),
    ("launcher", "M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09zM12 15l-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"),
    ("phone", "M9.5 2h5a2.5 2.5 0 0 1 2.5 2.5v15a2.5 2.5 0 0 1 -2.5 2.5h-5a2.5 2.5 0 0 1 -2.5 -2.5v-15a2.5 2.5 0 0 1 2.5 -2.5zM11 18h2"),
    ("settings", "M9 12a3 3 0 1 1 6 0a3 3 0 1 1 -6 0zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"),
    // widgets, dispositivos con batería y llamadas (de `web/island/island.js`)
    ("w-today", "M6 4h12a3 3 0 0 1 3 3v11a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3v-11a3 3 0 0 1 3 -3zM8 2v4M16 2v4M3 9h18M10.5 15a1.5 1.5 0 1 1 3 0a1.5 1.5 0 1 1 -3 0z"),
    ("w-focus", "M4 13a8 8 0 1 1 16 0a8 8 0 1 1 -16 0zM12 9v4l2.5 2M9 2h6"),
    ("w-weather", "M6 10a4 4 0 1 1 8 0a4 4 0 1 1 -8 0zM10 3v1.5M10 15.5V17M3 10h1.5M15.5 10H17M5.2 5.2l1 1M13.8 13.8l1 1M14.8 5.2l-1 1M8 18h8a3 3 0 0 0 .3-6 4 4 0 0 0-7.7-1A2.5 2.5 0 0 0 8 18z"),
    ("w-stats", "M4 18v-5M9 18V8M14 18v-7M19 18V5"),
    ("w-clock", "M3 12a9 9 0 1 1 18 0a9 9 0 1 1 -18 0zM12 7v5l3.5 2"),
    ("w-todos", "M9 11l3 3L21 5M20 12v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h9"),
    ("w-note", "M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9zM14 3v6h6M8 13h8M8 17h5"),
    ("w-calc", "M7 3h10a3 3 0 0 1 3 3v12a3 3 0 0 1 -3 3h-10a3 3 0 0 1 -3 -3v-12a3 3 0 0 1 3 -3zM8 7h8M8 12h2M14 12h2M8 16h2M14 16h2"),
    ("w-countdown", "M6 3h12M6 21h12M8 3c0 5 4 6 4 9s-4 4-4 9M16 3c0 5-4 6-4 9s4 4 4 9"),
    ("w-batteries", "M4.5 7h12a2.5 2.5 0 0 1 2.5 2.5v5a2.5 2.5 0 0 1 -2.5 2.5h-12a2.5 2.5 0 0 1 -2.5 -2.5v-5a2.5 2.5 0 0 1 2.5 -2.5zM21 10v4M11 9.5L9 12.5h3l-1.5 2.5"),
    ("w-photos", "M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1 -3 3h-12a3 3 0 0 1 -3 -3v-10a3 3 0 0 1 3 -3zM7 9.5a1.5 1.5 0 1 1 3 0a1.5 1.5 0 1 1 -3 0zM21 16l-5-5-4 4-3-3-6 5"),
    ("w-fx", "M4 8h13l-3-3M20 16H7l3 3"),
    ("w-ping", "M2 12h4l2.5-6 4 12 2.5-6H22"),
    ("w-webs", "M3 12a9 9 0 1 1 18 0a9 9 0 1 1 -18 0zM3 12h18M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"),
    ("w-aqi", "M4 10h11a2.5 2.5 0 1 0-2.5-2.5M4 14h14a2.5 2.5 0 1 1-2.5 2.5M4 18h8"),
    ("w-sunmoon", "M12 3v3M4.9 6.9l2.1 2.1M3 14h18M7 14a5 5 0 0 1 10 0M17.5 7.5a3.5 3.5 0 0 0 3 3"),
    ("w-progress", "M3 12a9 9 0 1 1 18 0a9 9 0 1 1 -18 0zM12 3a9 9 0 1 1-6.4 15.3"),
    ("w-vinyl", "M3 12a9 9 0 1 1 18 0a9 9 0 1 1 -18 0zM9 12a3 3 0 1 1 6 0a3 3 0 1 1 -6 0zM11 12a1 1 0 1 1 2 0a1 1 0 1 1 -2 0z"),
    ("w-cover", "M7 3h10a4 4 0 0 1 4 4v10a4 4 0 0 1 -4 4h-10a4 4 0 0 1 -4 -4v-10a4 4 0 0 1 4 -4zM8 12a4 4 0 1 1 8 0a4 4 0 1 1 -8 0zM11 12a1 1 0 1 1 2 0a1 1 0 1 1 -2 0z"),
    ("d-bt", "M7 7l10 10-5 5V2l5 5L7 17"),
    ("d-pc", "M6 5h12a2 2 0 0 1 2 2v6a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-6a2 2 0 0 1 2 -2zM2 18h20"),
    ("d-cascos", "M4 14v-2a8 8 0 0 1 16 0v2M4.5 13h1a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1 -1.5 1.5h-1a1.5 1.5 0 0 1 -1.5 -1.5v-4a1.5 1.5 0 0 1 1.5 -1.5zM18.5 13h1a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1 -1.5 1.5h-1a1.5 1.5 0 0 1 -1.5 -1.5v-4a1.5 1.5 0 0 1 1.5 -1.5z"),
    ("d-raton", "M12 2.5h0a6 6 0 0 1 6 6v7a6 6 0 0 1 -6 6h0a6 6 0 0 1 -6 -6v-7a6 6 0 0 1 6 -6zM12 2.5v6M12 6v2"),
    ("d-teclado", "M4.5 6h15a2.5 2.5 0 0 1 2.5 2.5v7a2.5 2.5 0 0 1 -2.5 2.5h-15a2.5 2.5 0 0 1 -2.5 -2.5v-7a2.5 2.5 0 0 1 2.5 -2.5zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"),
    ("d-mando", "M7 7h10a5 5 0 0 1 5 5v0a5 5 0 0 1 -5 5h-10a5 5 0 0 1 -5 -5v0a5 5 0 0 1 5 -5zM7 12h4M9 10v4M15.5 11h.01M17.5 13h.01"),
    ("mic", "M12 2h0a3 3 0 0 1 3 3v6a3 3 0 0 1 -3 3h0a3 3 0 0 1 -3 -3v-6a3 3 0 0 1 3 -3zM5 10a7 7 0 0 0 14 0M12 17v5"),
    ("cascos", "M3 14v-3a9 9 0 0 1 18 0v3M3 15a2 2 0 0 1 2-2h1v6H5a2 2 0 0 1-2-2zM18 13h1a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-1z"),
    ("camara", "M3 8a2 2 0 0 1 2-2h2l2-2h6l2 2h2a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM8.5 13a3.5 3.5 0 1 1 7 0a3.5 3.5 0 1 1 -7 0z"),
    ("sitio", "M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11zM9.7 10a2.3 2.3 0 1 1 4.6 0a2.3 2.3 0 1 1 -4.6 0z"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paso {
    Mueve(f32, f32),
    Linea(f32, f32),
    Curva(f32, f32, f32, f32, f32, f32),
    /// rx, ry, giro, arco grande, sentido horario, x, y
    Arco(f32, f32, f32, bool, bool, f32, f32),
    Cierra,
}

/// Órdenes M L H V C S A Z (y minúsculas) en coordenadas absolutas. Lo que no entiende, lo corta ahí.
pub fn partes(d: &str) -> Vec<Paso> {
    let b = d.as_bytes();
    let mut i = 0;
    let mut v = Vec::new();
    let (mut x, mut y, mut x0, mut y0) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut c2: Option<(f32, f32)> = None; // segundo control de la última curva, para S
    let mut op = b' ';
    fn salta(b: &[u8], i: &mut usize) { while *i < b.len() && (b[*i] == b' ' || b[*i] == b',') { *i += 1; } }
    fn num(b: &[u8], i: &mut usize) -> Option<f32> {
        salta(b, i);
        let ini = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') { *i += 1; }
        let mut punto = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !punto)) { punto |= b[*i] == b'.'; *i += 1; }
        std::str::from_utf8(&b[ini..*i]).ok()?.parse().ok()
    }
    // las banderas del arco pueden ir pegadas: «a2 2 0 012 2»
    fn bandera(b: &[u8], i: &mut usize) -> Option<bool> { salta(b, i); let r = match b.get(*i)? { b'0' => false, b'1' => true, _ => return None }; *i += 1; Some(r) }
    loop {
        salta(b, &mut i);
        if i >= b.len() { return v; }
        if b[i].is_ascii_alphabetic() { op = b[i]; i += 1; }
        let rel = op.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        macro_rules! n { () => { num(b, &mut i)? } }
        let mut control = None;
        let paso = (|| Some(match op.to_ascii_uppercase() {
            b'M' => { let p = (ox + n!(), oy + n!()); Paso::Mueve(p.0, p.1) }
            b'L' => Paso::Linea(ox + n!(), oy + n!()),
            b'H' => Paso::Linea(ox + n!(), y),
            b'V' => Paso::Linea(x, oy + n!()),
            b'C' => Paso::Curva(ox + n!(), oy + n!(), ox + n!(), oy + n!(), ox + n!(), oy + n!()),
            b'S' => { let (a, c) = c2.map_or((x, y), |c| (2.0 * x - c.0, 2.0 * y - c.1)); Paso::Curva(a, c, ox + n!(), oy + n!(), ox + n!(), oy + n!()) }
            b'A' => { let (rx, ry, g) = (n!(), n!(), n!()); let (f1, f2) = (bandera(b, &mut i)?, bandera(b, &mut i)?); Paso::Arco(rx, ry, g, f1, f2, ox + n!(), oy + n!()) }
            b'Z' => Paso::Cierra,
            _ => return None,
        }))();
        let Some(p) = paso else { return v };
        match p {
            Paso::Mueve(a, c) => { x = a; y = c; x0 = a; y0 = c; op = if rel { b'l' } else { b'L' }; }
            Paso::Linea(a, c) | Paso::Arco(.., a, c) => { x = a; y = c; }
            Paso::Curva(_, _, c, d, a, e) => { control = Some((c, d)); x = a; y = e; }
            Paso::Cierra => { x = x0; y = y0; op = b' '; }
        }
        c2 = control;
        v.push(p);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn todos_los_iconos_se_leen_enteros() {
        for (k, d) in PESTANAS {
            let p = partes(d);
            assert!(p.len() > 2, "{k}");
            assert_eq!(p.iter().filter(|x| matches!(x, Paso::Mueve(..))).count(), d.matches(|c| c == 'M' || c == 'm').count(), "{k}");
            assert_eq!(p.iter().filter(|x| **x == Paso::Cierra).count(), d.matches(|c| c == 'Z' || c == 'z').count(), "{k}");
            for q in p { if let Paso::Linea(x, y) | Paso::Arco(.., x, y) | Paso::Curva(.., x, y) = q { assert!((0.0..=24.0).contains(&x) && (0.0..=24.0).contains(&y), "{k} {x},{y}"); } }
        }
    }

    #[test]
    fn numeros_pegados_y_basura() {
        assert_eq!(partes("M1.5.5l-1-.5"), vec![Paso::Mueve(1.5, 0.5), Paso::Linea(0.5, 0.0)]);
        assert_eq!(partes("M1 1Zx9"), vec![Paso::Mueve(1.0, 1.0), Paso::Cierra]);
        assert!(partes("").is_empty() && partes("5 5").is_empty());
    }
}

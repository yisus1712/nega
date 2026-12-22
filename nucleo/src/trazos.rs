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

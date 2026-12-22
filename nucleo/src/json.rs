//! Lector de JSON pequeño y sin dependencias, para el estado que manda el servidor de Nega.
//! Solo lee (no escribe) y perdona: lo que no entiende lo deja en `Nulo`.

#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Nulo,
    Bool(bool),
    Num(f64),
    Texto(String),
    Lista(Vec<Valor>),
    Objeto(Vec<(String, Valor)>),
}

static NULO: Valor = Valor::Nulo;

impl Valor {
    /// Campo de un objeto (o `Nulo` si no existe o no es un objeto).
    pub fn get(&self, clave: &str) -> &Valor {
        if let Valor::Objeto(v) = self {
            if let Some((_, x)) = v.iter().find(|(k, _)| k == clave) { return x; }
        }
        &NULO
    }
    pub fn idx(&self, i: usize) -> &Valor {
        if let Valor::Lista(v) = self { if let Some(x) = v.get(i) { return x; } }
        &NULO
    }
    pub fn lista(&self) -> &[Valor] { if let Valor::Lista(v) = self { v } else { &[] } }
    pub fn pares(&self) -> &[(String, Valor)] { if let Valor::Objeto(v) = self { v } else { &[] } }
    pub fn texto(&self) -> &str { if let Valor::Texto(s) = self { s } else { "" } }
    pub fn num(&self) -> Option<f64> { if let Valor::Num(n) = self { Some(*n) } else { None } }
    pub fn bool_o(&self, def: bool) -> bool { if let Valor::Bool(b) = self { *b } else { def } }
    pub fn es_nulo(&self) -> bool { matches!(self, Valor::Nulo) }
    /// Verdadero «a lo JavaScript»: ni nulo, ni false, ni 0, ni texto vacío.
    pub fn verdad(&self) -> bool {
        match self {
            Valor::Nulo => false,
            Valor::Bool(b) => *b,
            Valor::Num(n) => *n != 0.0,
            Valor::Texto(s) => !s.is_empty(),
            _ => true,
        }
    }
}

pub fn leer(s: &str) -> Valor {
    let b = s.as_bytes();
    let mut i = 0;
    valor(b, &mut i, 0)
}

fn espacios(b: &[u8], i: &mut usize) { while *i < b.len() && b[*i].is_ascii_whitespace() { *i += 1; } }

fn valor(b: &[u8], i: &mut usize, hondo: u32) -> Valor {
    espacios(b, i);
    // nada de lo que manda Nega anida tanto; sin tope, un texto roto agotaría la pila
    if hondo > 64 { *i = b.len(); }
    if *i >= b.len() { return Valor::Nulo; }
    match b[*i] {
        b'{' => {
            *i += 1;
            let mut v = Vec::new();
            loop {
                espacios(b, i);
                if *i >= b.len() { break; }
                if b[*i] == b'}' { *i += 1; break; }
                if b[*i] == b',' { *i += 1; continue; }
                let Valor::Texto(k) = valor(b, i, hondo + 1) else { break };
                espacios(b, i);
                if *i < b.len() && b[*i] == b':' { *i += 1; }
                let x = valor(b, i, hondo + 1);
                v.push((k, x));
            }
            Valor::Objeto(v)
        }
        b'[' => {
            *i += 1;
            let mut v = Vec::new();
            loop {
                espacios(b, i);
                if *i >= b.len() { break; }
                if b[*i] == b']' { *i += 1; break; }
                if b[*i] == b',' { *i += 1; continue; }
                let antes = *i;
                v.push(valor(b, i, hondo + 1));
                if *i == antes { *i += 1; }
            }
            Valor::Lista(v)
        }
        b'"' => Valor::Texto(cadena(b, i)),
        b't' if b[*i..].starts_with(b"true") => { *i += 4; Valor::Bool(true) }
        b'f' if b[*i..].starts_with(b"false") => { *i += 5; Valor::Bool(false) }
        b'n' if b[*i..].starts_with(b"null") => { *i += 4; Valor::Nulo }
        _ => {
            let ini = *i;
            // las letras también: Python escribe NaN e Infinity, y quedan en nulo sin romper lo que sigue
            while *i < b.len() && (b[*i].is_ascii_alphanumeric() || matches!(b[*i], b'-' | b'+' | b'.')) { *i += 1; }
            if *i == ini { *i += 1; return Valor::Nulo; }
            std::str::from_utf8(&b[ini..*i]).ok().and_then(|t| t.parse::<f64>().ok()).filter(|n| n.is_finite()).map(Valor::Num).unwrap_or(Valor::Nulo)
        }
    }
}

fn hex4(b: &[u8], i: usize) -> Option<u32> {
    std::str::from_utf8(b.get(i..i + 4)?).ok().and_then(|t| u32::from_str_radix(t, 16).ok())
}

fn cadena(b: &[u8], i: &mut usize) -> String {
    *i += 1; // comilla
    let mut out: Vec<u8> = Vec::new();
    while *i < b.len() {
        let c = b[*i];
        if c == b'"' { *i += 1; break; }
        if c == b'\\' && *i + 1 < b.len() {
            let e = b[*i + 1];
            *i += 2;
            match e {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'b' => out.push(8),
                b'f' => out.push(12),
                b'u' => {
                    let mut cp = hex4(b, *i).unwrap_or(0xFFFD);
                    *i += 4;
                    // pares sustitutos (emojis)
                    if (0xD800..0xDC00).contains(&cp) && b.get(*i) == Some(&b'\\') && b.get(*i + 1) == Some(&b'u') {
                        if let Some(lo) = hex4(b, *i + 2) {
                            if (0xDC00..0xE000).contains(&lo) {
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                *i += 6;
                            }
                        }
                    }
                    let ch = char::from_u32(cp).unwrap_or('\u{FFFD}');
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                other => out.push(other),
            }
            continue;
        }
        out.push(c);
        *i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn aguanta_textos_rotos() {
        leer(&"[".repeat(300_000));
        leer(&"{\"a\":".repeat(100_000));
        let v = leer(r#"{"a":NaN,"b":-Infinity,"c":1e999,"d":7,"e":[NaN,2]}"#);
        assert!(v.get("a").es_nulo() && v.get("b").es_nulo() && v.get("c").es_nulo());
        assert_eq!((v.get("d").num(), v.get("e").idx(1).num()), (Some(7.0), Some(2.0)));
        for t in ["", "\"", "\"\\", "\"\\u12", "{\"a\"", "{\"a\":", "[1,", "tru", "-", "{,,}", "[]]", "{1:2}"] { leer(t); }
    }

    #[test]
    fn lee_objetos_listas_y_textos() {
        let v = leer(r#"{"a": 1.5, "b": [true, null, "x\"y"], "c": {"d": "\u00f1\ud83d\ude00"}, "e": -2e3}"#);
        assert_eq!(v.get("a").num(), Some(1.5));
        assert!(v.get("b").idx(0).bool_o(false));
        assert!(v.get("b").idx(1).es_nulo());
        assert_eq!(v.get("b").idx(2).texto(), "x\"y");
        assert_eq!(v.get("c").get("d").texto(), "ñ😀");
        assert_eq!(v.get("e").num(), Some(-2000.0));
        assert!(v.get("nada").es_nulo());
    }

    #[test]
    fn no_se_cuelga_con_basura() {
        for s in ["", "{", "[1,", "{\"a\":", "}}}", "[[[", "\"sin cerrar", "{\"a\" 1}"] { let _ = leer(s); }
    }
}

//! La letra de la canción, como en la isla HTML de la 1.3.18.
//!
//! La frase que se canta va arriba y nítida; las demás, atenuadas y desenfocadas según lo lejos que
//! están. Cada palabra se rellena en su momento (el exacto si la letra viene «word synced»), sube un
//! poco, brilla y se asienta. Los coros van debajo, más pequeños. Con la rueda se pasea por la letra y
//! con un clic la canción salta a esa frase.

use super::*;
use std::cell::RefCell;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub(super) const CAJA: R = R { x: 146.0, y: 72.0, w: 310.0, h: 201.0 };
const X: f32 = 158.0;
const ANCHO: f32 = 286.0;
const TAM: f32 = 20.0;
const RENGLON: f32 = 23.6;
const TAM_CORO: f32 = 12.4;
const RENGLON_CORO: f32 = 15.5;
const HUECO: f32 = 12.0;
const SOBRE: f32 = 16.0; // lo que queda por encima de la frase que se canta
const APAGADA: f32 = 0.34;
const PASEO: Duration = Duration::from_secs(6);

/// Una palabra con cuándo empieza y acaba de cantarse.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Canto { pub a: f64, pub b: f64, pub t: String }

/// Los tiempos de cada palabra de la frase `k`: los de la letra si los trae o, si no, repartidos según
/// lo largas que son. `prisa` < 1 hace que la última acabe antes de que cambie la frase.
pub(super) fn cantos(l: &Letras, k: usize, prisa: f64) -> Vec<Canto> {
    let Some((t0, txt)) = l.filas.get(k) else { return Vec::new() };
    if let Some(p) = l.palabras.get(k).filter(|p| !p.is_empty()) {
        let fin = l.fines.get(k).copied().filter(|x| *x > 0.0).unwrap_or(p[p.len() - 1].0 + 1.0);
        return p.iter().enumerate().filter(|(_, x)| !x.1.trim().is_empty()).map(|(j, (a, t))| {
            let sig = p.get(j + 1).map_or(fin, |x| x.0);
            Canto { a: *a, b: a + (sig - a).clamp(0.12, 1.6), t: t.trim().to_string() }
        }).collect();
    }
    let v: Vec<&str> = txt.split_whitespace().collect();
    let t1 = l.filas.get(k + 1).map_or(t0 + 4.5, |x| x.0);
    let dura = (t1 - t0).max(0.45).min((v.len() as f64 * 0.48).max(2.6)) * prisa;
    let peso = |t: &str| t.chars().count().max(2) as f64;
    let total: f64 = v.iter().map(|t| peso(t)).sum::<f64>().max(1.0);
    let mut va = 0.0;
    v.iter().map(|t| { let a = t0 + dura * va / total; va += peso(t); Canto { a, b: t0 + dura * va / total, t: t.to_string() } }).collect()
}

/// Cuánto se ha cantado de una palabra en `pos` (0..1).
pub(super) fn cantado(c: &Canto, pos: f64) -> f32 { ((pos - c.a) / (c.b - c.a).max(0.05)).clamp(0.0, 1.0) as f32 }

/// Separa los coros (lo que va entre paréntesis) de la voz principal. Si todo es coro, va como principal.
fn con_coros(v: Vec<Canto>) -> Vec<(Canto, bool)> {
    let mut dentro = false;
    let mut r: Vec<(Canto, bool)> = v.into_iter().filter_map(|mut c| {
        if c.t.contains('(') { dentro = true; }
        let (coro, cierra) = (dentro, c.t.contains(')'));
        if coro { c.t = c.t.replace(['(', ')'], ""); }
        if cierra { dentro = false; }
        (!c.t.trim().is_empty()).then_some((c, coro))
    }).collect();
    if r.iter().all(|x| x.1) { for x in &mut r { x.1 = false; } }
    r
}

/// El grosor más alto que trae cada fuente: pedir más haría que Windows la engordara a mano.
pub(super) fn peso_de(fuente: &str, p: u32) -> u32 { if matches!(fuente, "Instrument Sans" | "Quicksand" | "Comfortaa") { p.min(700) } else { p } }

/// Lo que ocupa un texto sin el margen de seguridad de `medir_con`.
fn justo(l: &Lienzo, fuente: &str, t: &str, tam: f32, peso: u32) -> f32 { (l.medir_con(fuente, t, tam, peso) - 0.75).max(0.0) }
/// El hueco entre dos palabras.
pub(super) fn espacio(l: &Lienzo, fuente: &str, tam: f32, peso: u32) -> f32 { (justo(l, fuente, "n n", tam, peso) - justo(l, fuente, "nn", tam, peso)).max(tam * 0.15) }

/// Una frase con palabras puestas en fila, con el filo suave; la usa la isla cerrada.
/// Devuelve lo que ocupa.
pub(super) fn ancho_frase(l: &Lienzo, fuente: &str, v: &[Canto], tam: f32, peso: u32) -> f32 {
    v.iter().map(|c| justo(l, fuente, &c.t, tam, peso)).sum::<f32>() + espacio(l, fuente, tam, peso) * (v.len().max(1) - 1) as f32
}
pub(super) fn pintar_frase(l: &Lienzo, fuente: &str, v: &[Canto], pos: f64, x: f32, y: f32, alto: f32, tam: f32, peso: u32, c: Color, apagada: f32) {
    let sep = espacio(l, fuente, tam, peso);
    let mut x = x;
    for p in v {
        let w = justo(l, fuente, &p.t, tam, peso);
        palabra(l, fuente, &p.t, rect(x, y, w + tam, alto), w, tam, peso, c, apagada, cantado(p, pos));
        x += w + sep;
    }
}

/// Una palabra encendida hasta `parte`, con el filo suave: en 0 no hay nada encendido y en 1 lo está entera.
fn palabra(l: &Lienzo, fuente: &str, t: &str, r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, w: f32, tam: f32, peso: u32, c: Color, apagada: f32, parte: f32) {
    if parte <= 0.0 { l.texto_con(fuente, t, r, tam, peso, c.alfa(apagada), Alinear::Izq); }
    else if parte >= 1.0 { l.texto_con(fuente, t, r, tam, peso, c, Alinear::Izq); }
    else {
        let filo = (w * 0.14).max(tam * 0.5);
        l.texto_barrido(fuente, t, r, tam, peso, c, apagada, r.left + parte * (w + filo), filo);
    }
}

/// Sale rápido, se pasa un pelín y se asienta: el saltito de la palabra que se canta.
fn asienta(t: f64) -> f32 {
    let t = (t / 0.5).clamp(0.0, 1.0) as f32 - 1.0;
    1.0 + 2.4 * t * t * t + 1.4 * t * t
}

struct Palabra { c: Canto, x: f32, y: f32, w: f32, coro: bool, brillo: RefCell<Option<ID2D1Bitmap1>> }

struct Fila {
    t0: f64, t1: f64,
    top: f32, alto: f32, // sin el hueco de debajo
    pal: Vec<Palabra>,   // vacía = pausa (tres puntos)
    borrosa: RefCell<Option<ID2D1Bitmap1>>,
    y: Muelle,
    lejos: Muelle,       // a cuántas frases está de la activa
    tacto: Muelle,       // ratón encima
    sale: Option<(Instant, f32)>, // las de detrás arrancan un poco más tarde, en cascada
}

/// Una letra tal como se está enseñando.
pub(super) struct Letrero {
    pub letras: Letras,
    pub pos: f64,
    filas: Vec<Fila>,
    act: isize,
    puesta: bool,
    paseo: Option<(isize, Instant)>,
    blanca: Muelle, // la frase elegida con la rueda, entera en blanco
    medida: (String, u32, u32),
}

impl Letrero {
    pub fn nuevo(letras: Letras) -> Letrero {
        Letrero { letras, pos: 0.0, filas: Vec::new(), act: -1, puesta: false, paseo: None, blanca: Muelle::new(0.0, 160.0, 1.0), medida: Default::default() }
    }

    fn montar(&mut self, l: &Lienzo, fuente: &str, s: f32) {
        let medida = (fuente.to_string(), s.to_bits(), l.escala.get().to_bits() ^ l.aumento.get().to_bits() ^ l.tiene_fuente(fuente) as u32);
        if medida == self.medida { return; }
        self.medida = medida;
        self.puesta = false;
        let intro = self.letras.con_intro() as usize;
        let mut top = 4.0;
        self.filas = (0..self.letras.filas.len() + intro).map(|n| {
            let (t0, t1) = if n < intro { (0.0, self.letras.filas[0].0) } else {
                let k = n - intro;
                let t0 = self.letras.filas[k].0;
                (t0, self.letras.filas.get(k + 1).map_or(t0 + 4.5, |x| x.0))
            };
            let pausa = n < intro || { let t = self.letras.filas[n - intro].1.trim(); t.is_empty() || t == "♪" };
            let (pal, alto) = if pausa { (Vec::new(), 22.0) } else { colocar(l, fuente, s, con_coros(cantos(&self.letras, n - intro, 1.0))) };
            let f = Fila { t0, t1, top, alto, pal, borrosa: RefCell::new(None), y: Muelle::new(0.0, 105.0, 1.0), lejos: Muelle::new(4.0, 150.0, 1.0), tacto: Muelle::new(0.0, 260.0, 1.0), sale: None };
            top += alto + HUECO;
            f
        }).collect();
    }

    fn fila_de(&self, pos: f64) -> isize { self.filas.iter().rposition(|f| f.t0 <= pos).map_or(-1, |x| x as isize) }

    /// Pone al día qué frase manda y mueve las demás. `raton` en coordenadas de la isla abierta.
    pub fn avanza(&mut self, l: &Lienzo, fuente: &str, s: f32, pos: f64, abierta: bool, raton: Option<(f32, f32)>) {
        self.pos = pos;
        self.montar(l, fuente, s);
        let ahora = crate::reloj::ahora();
        if self.paseo.map_or(false, |p| ahora >= p.1) || !abierta { self.paseo = None; }
        let canta = self.fila_de(pos);
        if self.paseo.map_or(false, |p| p.0 == canta) { self.paseo = None; }
        let ver = self.paseo.map_or(canta, |p| p.0);
        self.blanca.ir_a(if self.paseo.is_some() { 1.0 } else { 0.0 });
        if ver != self.act || !self.puesta || !abierta {
            let sube = ver >= self.act;
            let y = if ver < 0 { 0.0 } else { -(self.filas[ver as usize].top - SOBRE).max(0.0) };
            let salta = !self.puesta || !abierta;
            for (k, f) in self.filas.iter_mut().enumerate() {
                let detras = if sube { k as isize - ver } else { ver - k as isize };
                let lejos = (k as isize - ver).unsigned_abs().min(5) as f32;
                if salta { f.y.fijar(y); f.lejos.fijar(lejos); f.sale = None; continue; }
                f.lejos.ir_a(lejos);
                if detras > 0 { f.sale = Some((ahora + Duration::from_millis(40 * detras.min(6) as u64), y)); } else { f.sale = None; f.y.ir_a(y); }
            }
            self.act = ver;
            self.puesta = true;
        }
        let encima = raton.and_then(|(x, y)| self.en(x, y));
        for (k, f) in self.filas.iter_mut().enumerate() {
            if let Some((t, y)) = f.sale { if ahora >= t { f.sale = None; f.y.ir_a_en(y, ahora); } }
            f.tacto.ir_a(if Some(k) == encima && abierta { 1.0 } else { 0.0 });
        }
    }

    pub fn quieta(&self) -> bool {
        self.paseo.is_none() && self.blanca.quieto() && self.filas.iter().all(|f| f.sale.is_none() && f.y.quieto() && f.lejos.quieto() && f.tacto.quieto())
    }

    /// La frase que hay en ese punto.
    fn en(&self, x: f32, y: f32) -> Option<usize> {
        if !CAJA.contiene(x, y) { return None; }
        let y = y - CAJA.y;
        self.filas.iter().position(|f| { let a = f.top + f.y.valor(); y >= a - HUECO / 2.0 && y < a + f.alto + HUECO / 2.0 })
    }
    /// Clic: el segundo de la canción al que hay que ir.
    pub fn clic(&mut self, x: f32, y: f32) -> Option<f64> {
        let k = self.en(x, y)?;
        self.paseo = None;
        Some(self.filas[k].t0)
    }
    /// Rueda: pasea por la letra; a los 6 s vuelve sola a lo que se canta.
    pub fn rueda(&mut self, pasos: isize) {
        if self.filas.is_empty() { return; }
        let k = (self.act + pasos).clamp(0, self.filas.len() as isize - 1);
        self.paseo = Some((k, Instant::now() + PASEO));
    }
    /// Mientras se mueve el ratón por la letra no se vuelve sola.
    pub fn sigue_paseo(&mut self) { if let Some(p) = self.paseo.as_mut() { p.1 = Instant::now() + PASEO; } }

    pub fn pintar(&self, l: &Lienzo, e: Esc, fuente: &str, base: Color, op: f32) {
        if op <= 0.003 { return; }
        let (s, pos) = (e.s, self.pos);
        let claro = base.0 < 0.5;
        let suelto = l.suelto.replace(true);
        l.capa_desvanecida(e.r(CAJA), true, 18.0 * s, 30.0 * s, op);
        let blanca = self.blanca.valor().clamp(0.0, 1.0);
        let nitidez = 1.0 - 0.6 * blanca; // paseando, las demás se leen mejor para poder elegir
        for (k, f) in self.filas.iter().enumerate() {
            let y = CAJA.y + f.top + f.y.valor();
            if y + f.alto < CAJA.y - 6.0 || y > CAJA.y + CAJA.h + 6.0 { continue; }
            let d = f.lejos.valor().clamp(0.0, 5.0);
            let viva = (1.0 - d).clamp(0.0, 1.0);
            let tacto = f.tacto.valor().clamp(0.0, 1.0) * (1.0 - viva);
            if f.pal.is_empty() { puntos(l, e, f, y, pos, viva, base); continue; }
            let grande = 0.95 + 0.05 * viva;
            l.escalado(grande, e.x(X), e.y(y + f.alto / 2.0), || {
                let resto = 1.0 - viva;
                if resto > 0.004 {
                    let a = APAGADA * (1.0 - 0.1 * d) * resto;
                    if tacto < 0.996 {
                        let mut b = f.borrosa.borrow_mut();
                        if b.is_none() {
                            let p: Vec<_> = f.pal.iter().map(|p| { let (t, r) = letra_de(p); (p.c.t.as_str(), p.x * s, p.y * s, r * s, t * s, peso_de(fuente, if p.coro { 700 } else { 800 })) }).collect();
                            *b = l.mancha_texto(fuente, &p, base, (ANCHO + 8.0) * s, (f.alto + 4.0) * s);
                        }
                        if let Some(b) = b.as_ref() { l.pintar_mancha(b, e.x(X), e.y(y), d * 1.1 * s * (1.0 - tacto) * nitidez, a * (1.0 - tacto)); }
                    }
                    if tacto > 0.004 { for p in &f.pal { pone(l, e, fuente, p, y, base.alfa(0.7 * resto * tacto), 1.0, 1.0); } }
                }
                if viva > 0.004 {
                    let b = if k as isize == self.act { blanca } else { 0.0 };
                    if b > 0.004 { for p in &f.pal { pone(l, e, fuente, p, y, base.alfa(viva * b), 1.0, 1.0); } }
                    if b < 0.996 { for p in &f.pal { canta(l, e, fuente, p, y, pos, base.alfa(viva * (1.0 - b)), viva, claro); } }
                }
            });
        }
        l.fin_capa();
        l.suelto.set(suelto);
    }
}

fn letra_de(p: &Palabra) -> (f32, f32) { if p.coro { (TAM_CORO, RENGLON_CORO) } else { (TAM, RENGLON) } }

fn pone(l: &Lienzo, e: Esc, fuente: &str, p: &Palabra, y: f32, c: Color, parte: f32, apagada: f32) {
    let (tam, alto) = letra_de(p);
    palabra(l, fuente, &p.c.t, rect(e.x(X + p.x), e.y(y + p.y), e.l(p.w + tam), e.l(alto)), e.l(p.w), tam * e.s, peso_de(fuente, if p.coro { 700 } else { 800 }), c, apagada, parte);
}

/// Una palabra de la frase que se canta: se rellena, sube y brilla; al acabar se asienta.
fn canta(l: &Lienzo, e: Esc, fuente: &str, p: &Palabra, y: f32, pos: f64, c: Color, viva: f32, claro: bool) {
    let (tam, alto) = letra_de(p);
    let (entra, sale) = (asienta(pos - p.c.a), asienta(pos - p.c.b));
    let mezcla = |antes: f32, dura: f32, luego: f32| { let v = antes + (dura - antes) * entra; v + (luego - v) * sale };
    let dy = mezcla(0.04, -0.07, 0.0) * tam * viva;
    let k = 1.0 + (mezcla(0.97, 1.04, 1.0) - 1.0) * viva;
    l.escalado(k, e.x(X + p.x + p.w / 2.0), e.y(y + p.y + alto * 0.7), || {
        let luz = (entra.clamp(0.0, 1.0) * (1.0 - sale.clamp(0.0, 1.0)) * 0.55 + 0.12 * sale.clamp(0.0, 1.0)) * c.3;
        if !claro && luz > 0.01 {
            let mut b = p.brillo.borrow_mut();
            if b.is_none() { *b = l.mancha_texto(fuente, &[(p.c.t.as_str(), 0.0, 0.0, alto * e.s, tam * e.s, peso_de(fuente, if p.coro { 700 } else { 800 }))], c.alfa(1.0 / c.3.max(0.004)), (p.w + 3.0) * e.s, alto * e.s); }
            if let Some(b) = b.as_ref() { l.pintar_mancha(b, e.x(X + p.x), e.y(y + p.y + dy), 4.5 * e.s, luz * cantado(&p.c, pos)); }
        }
        pone(l, e, fuente, p, y + dy, c, cantado(&p.c, pos), APAGADA);
    });
}

/// Pausa sin letra: tres puntos que crecen uno tras otro y se recogen justo antes de la frase siguiente.
fn puntos(l: &Lienzo, e: Esc, f: &Fila, y: f32, pos: f64, viva: f32, base: Color) {
    let parte = ((pos - f.t0) / (f.t1 - f.t0).max(0.5)).clamp(0.0, 1.0) as f32;
    let respira = 1.0 + 0.1 * viva * (0.5 - 0.5 * ((pos / 2.6).fract() as f32 * std::f32::consts::TAU).cos());
    let recoge = 1.0 - viva * (1.0 - ((f.t1 - pos) / 0.35).clamp(0.0, 1.0) as f32);
    for j in 0..3 {
        let p = (parte * 3.0 - j as f32).clamp(0.0, 1.0);
        let r = 4.5 * (0.7 + (0.05 + 0.27 * p) * viva) * respira * recoge;
        let a = 0.22 + (0.10 + 0.68 * p) * viva;
        let (cx, cy) = (e.x(X + 2.0 + 22.5 + (j as f32 - 1.0) * 16.0 * respira - 2.0), e.y(y + 11.0 - 2.0 * p * viva));
        l.circulo(cx, cy, r * e.s, base.alfa(a * recoge));
    }
}

/// Reparte las palabras en renglones: la voz principal y, debajo, los coros en pequeño.
fn colocar(l: &Lienzo, fuente: &str, s: f32, v: Vec<(Canto, bool)>) -> (Vec<Palabra>, f32) {
    let mut r = Vec::new();
    let mut y = 0.0;
    for coro in [false, true] {
        let (tam, alto, peso) = if coro { (TAM_CORO, RENGLON_CORO, 700) } else { (TAM, RENGLON, 800) };
        let peso = peso_de(fuente, peso);
        let sep = espacio(l, fuente, tam * s, peso) / s;
        let mut x = 0.0;
        let mut hay = false;
        for (c, _) in v.iter().filter(|c| c.1 == coro) {
            for c in trocear(c, |t| justo(l, fuente, t, tam * s, peso) / s <= ANCHO) {
                let w = justo(l, fuente, &c.t, tam * s, peso) / s;
                if !hay { if coro { y += 3.0; } hay = true; } else if x + w > ANCHO { x = 0.0; y += alto; }
                r.push(Palabra { x, y, w, coro, brillo: RefCell::new(None), c });
                x += w + sep;
            }
        }
        if hay { y += alto; }
    }
    (r, y.max(RENGLON))
}

/// Una «palabra» que no cabe en el renglón (japonés, chino…) se parte, repartiendo su tiempo.
fn trocear(c: &Canto, cabe: impl Fn(&str) -> bool) -> Vec<Canto> {
    if cabe(&c.t) { return vec![c.clone()]; }
    let mut trozos = vec![String::new()];
    for q in c.t.chars() {
        let u = trozos.last_mut().unwrap();
        u.push(q);
        if u.chars().count() > 1 && !cabe(u) { u.pop(); trozos.push(q.to_string()); }
    }
    let n = c.t.chars().count().max(1) as f64;
    let mut va = 0.0;
    trozos.into_iter().map(|t| { let a = c.a + (c.b - c.a) * va / n; va += t.chars().count() as f64; Canto { a, b: c.a + (c.b - c.a) * va / n, t } }).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn letra() -> Letras {
        Letras {
            filas: vec![(1.0, "hola mundo (eh oh)".into()), (5.0, "dos".into())],
            palabras: vec![vec![], vec![(5.2, "dos".into()), (9.0, "tres".into())]], fines: vec![0.0, 9.4], ..Default::default()
        }
    }

    #[test]
    fn usa_los_tiempos_de_cada_palabra_si_los_hay() {
        let v = cantos(&letra(), 1, 1.0);
        assert_eq!((v[0].a, v[0].t.as_str()), (5.2, "dos"));
        assert!((v[0].b - 6.8).abs() < 1e-9, "una palabra larga se rellena como mucho en 1,6 s");
        assert!((v[1].b - 9.4).abs() < 1e-9);
    }

    #[test]
    fn sin_tiempos_reparte_la_frase_en_orden() {
        let v = cantos(&letra(), 0, 1.0);
        assert_eq!(v.len(), 4);
        assert!(v.windows(2).all(|p| (p[0].b - p[1].a).abs() < 1e-9) && v[0].a == 1.0 && v[3].b <= 5.0);
        assert_eq!((cantado(&v[0], 0.5), cantado(&v[3], 5.0)), (0.0, 1.0));
    }

    #[test]
    fn los_coros_van_aparte() {
        let v = con_coros(cantos(&letra(), 0, 1.0));
        assert_eq!(v.iter().map(|x| (x.0.t.as_str(), x.1)).collect::<Vec<_>>(), [("hola", false), ("mundo", false), ("eh", true), ("oh", true)]);
        let solo = con_coros(vec![Canto { a: 0.0, b: 1.0, t: "(ah)".into() }]);
        assert_eq!((solo[0].0.t.as_str(), solo[0].1), ("ah", false));
    }

    #[test]
    fn lo_que_no_cabe_se_parte_sin_perder_nada() {
        let v = trocear(&Canto { a: 0.0, b: 8.0, t: "abcdefgh".into() }, |t| t.len() <= 3);
        assert_eq!(v.iter().map(|c| c.t.as_str()).collect::<Vec<_>>(), ["abc", "def", "gh"]);
        assert_eq!((v[0].a, v[2].b), (0.0, 8.0));
    }

    #[test]
    fn el_saltito_acaba_en_su_sitio() { assert!(asienta(-1.0).abs() < 1e-5 && asienta(9.0) == 1.0); }
}

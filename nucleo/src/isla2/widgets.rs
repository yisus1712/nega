//! Pestaña de widgets: cuatro tarjetas (dos por fila), las mismas que ofrece la isla HTML.
//! Lo que viene de internet o tarda (tiempo, divisas, ping, foto…) lo trae un hilo aparte.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

const X0: f32 = 14.0;
const Y0: f32 = 42.0;
const AN: f32 = 214.0;
const AL: f32 = 102.0;
const HUECO: f32 = 8.0;

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Tarea { id: String, texto: String, hecha: bool }

/// Lo que ponen los widgets y ya viene en el estado normal.
#[derive(Clone, Default, PartialEq)]
pub(super) struct DatosW {
    pub activos: Vec<&'static str>,
    ciudades: Vec<(String, String)>,
    ciudad: String,
    detalle: bool,
    tareas: Vec<Tarea>,
    nota: String,
    fecha: String, fecha_titulo: String,
    cuenta: Option<(String, String, f64, f64)>, // id, texto, cuándo acaba, duración en segundos
    gpu: Option<f32>, baja: f64, sube: f64,
    bateria: Option<(f32, f64)>, // %, segundos que le quedan (0 = no se dice)
}

const TODOS: [&str; 19] = ["today", "focus", "weather", "stats", "clock", "todos", "note", "calc", "countdown", "batteries", "photos", "fx", "ping", "webs", "aqi", "sunmoon", "progress", "vinyl", "cover"];

pub(super) fn leer(v: &Valor) -> DatosW {
    let mut activos: Vec<&'static str> = v.get("widgetsActive").lista().iter().filter_map(|x| TODOS.iter().copied().find(|t| *t == x.texto())).take(4).collect();
    if activos.is_empty() { activos = TODOS[..4].to_vec(); }
    let st = v.get("stats");
    let t = v.get("timers").idx(0);
    let b = st.get("battery");
    DatosW {
        activos,
        ciudades: v.get("cities").lista().iter().map(|c| (c.get("name").texto().to_string(), c.get("tz").texto().to_string())).collect(),
        ciudad: v.get("weatherCity").get("name").texto().to_string(),
        detalle: v.get("weatherStyle").texto() == "detalle",
        tareas: v.get("todos").lista().iter().map(|t| Tarea { id: id_json(t.get("id")), texto: t.get("text").texto().to_string(), hecha: t.get("done").verdad() }).collect(),
        nota: v.get("note").texto().to_string(),
        fecha: v.get("countdownDate").texto().to_string(), fecha_titulo: v.get("countdownTitle").texto().to_string(),
        cuenta: t.get("at").num().map(|a| (id_json(t.get("id")), t.get("text").texto().to_string(), a, t.get("dur").num().unwrap_or(0.0))),
        gpu: st.get("gpu").num().map(|x| x as f32), baja: st.get("netDown").num().unwrap_or(0.0), sube: st.get("netUp").num().unwrap_or(0.0),
        bateria: b.get("percent").num().map(|p| (p as f32, if v.get("batteryTime").bool_o(true) && !b.get("plugged").bool_o(false) { b.get("secsLeft").num().unwrap_or(0.0).max(0.0) } else { 0.0 })),
    }
}
fn id_json(v: &Valor) -> String { match v { Valor::Num(x) => format!("{x}"), o => format!("\"{}\"", escapar_json(o.texto())) } }

#[derive(Clone, Default)]
struct Tiempo { ciudad: String, codigo: i32, temp: f32, max: f32, min: f32, dias: Vec<(String, i32, f32)> }

/// Estado de la pestaña dentro de la ventana.
#[derive(Default)]
pub(super) struct EstadoW {
    traido: Valor0,
    tiempo: Option<Tiempo>,
    pub escribe: &'static str,     // en qué tarjeta se escribe
    calc: String,
    nota_sin_guardar: Option<Instant>,
    pedido: Option<Instant>,
    pub foto: u32,
}
struct Valor0(Valor);
impl Default for Valor0 { fn default() -> Self { Valor0(Valor::Nulo) } }

// ---- lo que se trae aparte ----
pub(super) static PUERTO: AtomicU16 = AtomicU16::new(8765);
static OCUPADO: AtomicBool = AtomicBool::new(false);
static TRAIDO: Mutex<Option<(String, Option<Tiempo>, Option<Vec<u8>>)>> = Mutex::new(None);
static TIEMPO: Mutex<Option<(Tiempo, Instant)>> = Mutex::new(None);

fn pedir_tiempo(ciudad: &str, lat: f64, lon: f64) -> Option<Tiempo> {
    if let Some((t, cuando)) = TIEMPO.lock().unwrap().as_ref() { if t.ciudad == ciudad && cuando.elapsed() < Duration::from_secs(1200) { return Some(t.clone()); } }
    let (c, b) = crate::http::get_url(&format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4"));
    if c != 200 { return None; }
    let v = json::leer(&String::from_utf8_lossy(&b));
    let (cur, d) = (v.get("current"), v.get("daily"));
    let n = |k: &str, i: usize| d.get(k).idx(i).num().unwrap_or(0.0) as f32;
    let t = Tiempo {
        ciudad: ciudad.into(), codigo: cur.get("weather_code").num().unwrap_or(0.0) as i32, temp: cur.get("temperature_2m").num()? as f32,
        max: n("temperature_2m_max", 0), min: n("temperature_2m_min", 0),
        dias: (1..4).filter_map(|i| Some((dia_corto(fecha_de(d.get("time").idx(i).texto())?), n("weather_code", i) as i32, n("temperature_2m_max", i)))).collect(),
    };
    *TIEMPO.lock().unwrap() = Some((t.clone(), Instant::now()));
    Some(t)
}

/// Lo trae todo en segundo plano y avisa a la ventana («isla widgets»). `foto`: pedir otra al azar.
fn traer(foto: bool, buscar: Option<String>) {
    if OCUPADO.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(move || {
        let Some(mut s) = crate::http::Sesion::nueva(PUERTO.load(Ordering::Relaxed)) else { OCUPADO.store(false, Ordering::Relaxed); return };
        // ciudad escrita a mano: se busca dónde está, como hace la isla HTML
        if let Some(q) = buscar {
            let (c, b) = crate::http::get_url(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&language=es&name={}", codificar_url(&q)));
            let v = json::leer(&String::from_utf8_lossy(&b));
            let r = v.get("results").idx(0);
            if let (200, Some(la), Some(lo)) = (c, r.get("latitude").num(), r.get("longitude").num()) {
                accion(&format!("{{\"a\":\"set\",\"key\":\"weather_city\",\"value\":{{\"name\":\"{}\",\"lat\":{la},\"lon\":{lo}}}}}", escapar_json(r.get("name").texto())));
                std::thread::sleep(Duration::from_millis(400));
            }
        }
        let (c, e) = s.get("/api/local/state?lite=1");
        let est = json::leer(&e);
        let hay = |k: &str| c == 200 && leer(&est).activos.contains(&k);
        let tiempo = if hay("weather") { ciudad_clima(&est).and_then(|(n, la, lo)| pedir_tiempo(&n, la, lo)) } else { None };
        let bytes = if foto && hay("photos") { let (c, b) = s.get_bytes("/api/local/photo"); (c == 200 && !b.is_empty()).then(|| crate::d2d::miniatura_de(&b, 480, archivos::giro_exif)).flatten() } else { None };
        // primero el tiempo y la foto; el resto (ping, webs…) puede tardar varios segundos
        *TRAIDO.lock().unwrap() = Some((String::new(), tiempo.clone(), bytes));
        avisar("widgets");
        if ["aqi", "sunmoon", "fx", "ping", "webs", "batteries"].iter().any(|k| hay(k)) {
            let (c, v) = s.get("/api/local/widgets_data");
            if c == 200 { *TRAIDO.lock().unwrap() = Some((v, tiempo, None)); avisar("widgets"); }
        }
        OCUPADO.store(false, Ordering::Relaxed);
    });
}

// ---- cuentas ----
/// Días desde 1970 de una fecha.
fn dias_de(a: i64, m: i64, d: i64) -> i64 {
    let a2 = if m <= 2 { a - 1 } else { a };
    let era = a2.div_euclid(400);
    let yoe = a2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn fecha_de(t: &str) -> Option<i64> {
    let mut p = t.get(..10)?.split('-').map(|x| x.parse::<i64>());
    let (a, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| dias_de(a, m, d))
}
/// 0 = lunes.
fn dia_semana(dias: i64) -> usize { (dias + 3).rem_euclid(7) as usize }
const DIAS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
const MESES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
fn dia_corto(dias: i64) -> String { DIAS[dia_semana(dias)].to_string() }
/// Semana ISO (la que se usa en España).
fn semana(dias: i64, anio: i64) -> i64 {
    let jueves = dias - dia_semana(dias) as i64 + 3;
    let a = if jueves < dias_de(anio, 1, 1) { anio - 1 } else if jueves >= dias_de(anio + 1, 1, 1) { anio + 1 } else { anio };
    (jueves - dias_de(a, 1, 1)) / 7 + 1
}
fn falta(hoy: i64, dia: i64) -> String {
    match dia - hoy { 0 => "Hoy".into(), 1 => "Mañana".into(), n if n > 1 => format!("{n} días"), -1 => "Ayer".into(), n => format!("Hace {} días", -n) }
}
fn min_seg(s: f64) -> String { let s = s.max(0.0).round() as i64; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
fn velocidad(b: f64) -> String { if b >= 1048576.0 { format!("{:.1} MB/s", b / 1048576.0) } else { format!("{:.0} KB/s", b / 1024.0) } }
fn cielo(c: i32) -> (&'static str, &'static str) {
    match c { 0 => ("☀", "Despejado"), 1..=2 => ("⛅", "Poco nuboso"), 3 => ("☁", "Nublado"), 4..=48 => ("🌫", "Niebla"), 49..=57 => ("🌦", "Llovizna"), 58..=67 => ("🌧", "Lluvia"), 68..=77 => ("❄", "Nieve"), 78..=82 => ("🌧", "Chubascos"), _ => ("⛈", "Tormenta") }
}

/// Calculadora: + - * / % y paréntesis, con coma o punto. Vacío si no hay nada; «…» si está a medias.
pub(super) fn calcula(t: &str) -> String {
    struct L<'a> { b: &'a [u8], i: usize }
    impl L<'_> {
        fn ve(&mut self) -> u8 { while self.b.get(self.i) == Some(&b' ') { self.i += 1; } self.b.get(self.i).copied().unwrap_or(0) }
        fn suma(&mut self) -> Option<f64> { let mut a = self.por()?; loop { match self.ve() { b'+' => { self.i += 1; a += self.por()?; } b'-' => { self.i += 1; a -= self.por()?; } _ => return Some(a) } } }
        fn por(&mut self) -> Option<f64> { let mut a = self.uno(0)?; loop { match self.ve() { b'*' => { self.i += 1; a *= self.uno(0)?; } b'/' => { self.i += 1; a /= self.uno(0)?; } b'%' => { self.i += 1; a %= self.uno(0)?; } _ => return Some(a) } } }
        fn uno(&mut self, hondo: usize) -> Option<f64> {
            if hondo > 60 { return None; }
            match self.ve() {
                b'-' => { self.i += 1; self.uno(hondo + 1).map(|x| -x) }
                b'+' => { self.i += 1; self.uno(hondo + 1) }
                b'(' => { self.i += 1; if self.b[..self.i].iter().filter(|c| **c == b'(').count() > 60 { return None; } let v = self.suma()?; if self.ve() != b')' { return None; } self.i += 1; Some(v) }
                _ => { let ini = self.i; while self.b.get(self.i).map_or(false, |c| c.is_ascii_digit() || *c == b'.') { self.i += 1; } std::str::from_utf8(&self.b[ini..self.i]).ok()?.parse().ok() }
            }
        }
    }
    let limpio: String = t.replace(',', ".").replace(['x', 'X', '×'], "*").replace('÷', "/").chars().filter(|c| "0123456789+-*/(). %".contains(*c)).collect();
    if limpio.trim().is_empty() { return String::new(); }
    let mut l = L { b: limpio.as_bytes(), i: 0 };
    match l.suma() {
        Some(v) if l.ve() == 0 => if v.is_finite() { let r = (v * 1e6).round() / 1e6; format!("{}", if r == 0.0 { 0.0 } else { r }).replace('.', ",") } else { "Error".into() },
        _ => "…".into(),
    }
}

/// Hora en otra zona («Asia/Tokyo»), con el calendario que trae Windows. `None` si no la conoce.
fn hora_en(zona: &str) -> Option<(u16, u16)> {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type Abre = unsafe extern "C" fn(*const u16, i32, *const u8, i32, *mut i32) -> *mut std::ffi::c_void;
    type Lee = unsafe extern "C" fn(*const std::ffi::c_void, i32, *mut i32) -> i32;
    type Cierra = unsafe extern "C" fn(*mut std::ffi::c_void);
    static F: std::sync::OnceLock<Option<(Abre, Lee, Cierra)>> = std::sync::OnceLock::new();
    unsafe {
        let (abre, lee, cierra) = (*F.get_or_init(|| {
            let m = LoadLibraryW(w!("icu.dll")).ok()?;
            Some((std::mem::transmute::<_, Abre>(GetProcAddress(m, s!("ucal_open"))?), std::mem::transmute::<_, Lee>(GetProcAddress(m, s!("ucal_get"))?), std::mem::transmute::<_, Cierra>(GetProcAddress(m, s!("ucal_close"))?)))
        }))?;
        let z: Vec<u16> = zona.encode_utf16().collect();
        let mut e = 0;
        let c = abre(z.as_ptr(), z.len() as i32, c"en".as_ptr() as *const u8, 0, &mut e);
        if e > 0 || c.is_null() { return None; }
        let (h, m) = (lee(c, 11, &mut e), lee(c, 12, &mut e)); // UCAL_HOUR_OF_DAY, UCAL_MINUTE
        cierra(c);
        (e <= 0).then_some((h as u16, m as u16))
    }
}

/// Parte un texto en líneas que caben (`cabe`), respetando los saltos. Devuelve de qué a qué letra va cada una.
fn lineas(t: &[char], cabe: impl Fn(&str) -> bool) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut ini = 0;
    loop {
        let fin = t[ini..].iter().position(|c| *c == '\n').map_or(t.len(), |p| ini + p);
        let mut a = ini;
        while a < fin {
            // la línea más larga que cabe (por mitades), cortada en un espacio si se puede
            let (mut lo, mut hi) = (a + 1, fin);
            while lo < hi { let m = (lo + hi).div_ceil(2); if cabe(&t[a..m].iter().collect::<String>()) { lo = m; } else { hi = m - 1; } }
            let mut b = lo;
            if b < fin { if let Some(p) = t[a..b].iter().rposition(|c| *c == ' ') { if p > 0 { b = a + p + 1; } } }
            v.push((a, b));
            a = b;
        }
        if ini == fin { v.push((ini, ini)); }
        if fin >= t.len() { return v; }
        ini = fin + 1;
    }
}

// ---- sitios ----
pub(super) fn alto(n: usize) -> f32 { Y0 + n.div_ceil(2) as f32 * (AL + HUECO) + 4.0 }
fn celda(k: usize) -> R { R { x: X0 + (k % 2) as f32 * (AN + HUECO), y: Y0 + (k / 2) as f32 * (AL + HUECO), w: AN, h: AL } }
fn foco_boton(c: R, k: usize) -> R { R { x: c.x + 84.0 + k as f32 * 29.0, y: c.y + 60.0, w: 24.0, h: 24.0 } }
fn campo_abajo(c: R) -> R { R { x: c.x + 9.0, y: c.y + c.h - 33.0, w: c.w - 18.0, h: 25.0 } }
fn tarea_fila(c: R, k: usize) -> R { R { x: c.x + 9.0, y: c.y + 30.0 + k as f32 * 18.5, w: c.w - 18.0, h: 18.0 } }
const TAREAS_VISTAS: usize = 2;
fn boton_cab(c: R) -> R { R { x: c.x + c.w - 32.0, y: c.y + 5.0, w: 26.0, h: 22.0 } }
fn boton_cambiar(c: R) -> R { R { x: c.x + c.w - 62.0, y: c.y + 5.0, w: 56.0, h: 22.0 } }
fn boton_sitio(c: R) -> R { R { x: c.x + 9.0, y: c.y + 36.0, w: 104.0, h: 25.0 } }
/// Primero lo que queda por hacer.
fn tareas_orden(d: &DatosW) -> Vec<&Tarea> { let mut v: Vec<&Tarea> = d.tareas.iter().collect(); v.sort_by_key(|t| t.hecha); v }

fn color_de(id: &str) -> Color {
    let (r, g, b) = match id {
        "today" => (0xff, 0x6b, 0x6b), "focus" => (0xff, 0x9f, 0x43), "weather" => (0xff, 0xd1, 0x66), "stats" => (0xa8, 0x55, 0xf7), "clock" => (0x60, 0xa5, 0xfa),
        "todos" => (0x34, 0xd3, 0x99), "note" => (0xfb, 0xbf, 0x24), "calc" => (0x81, 0x8c, 0xf8), "countdown" => (0x22, 0xd3, 0xee), "batteries" => (0x4a, 0xde, 0x80),
        "photos" => (0xf4, 0x72, 0xb6), "fx" => (0xf5, 0x9e, 0x0b), "ping" => (0x10, 0xb9, 0x81), "webs" => (0x38, 0xbd, 0xf8), "aqi" => (0x2d, 0xd4, 0xbf),
        "sunmoon" => (0xfb, 0x92, 0x3c), "progress" => (0xc0, 0x84, 0xfc), _ => (0xfb, 0x71, 0x85),
    };
    Color::rgb(r, g, b)
}
fn trazo_de(id: &str) -> &'static str { crate::trazos::PESTANAS.iter().map(|x| x.0).find(|k| k.strip_prefix("w-") == Some(id)).unwrap_or("widgets") }

/// Dibujo del aparato según su nombre, como `batDevIcon` de la isla HTML.
fn aparato(nombre: &str) -> &'static str {
    let n = nombre.to_lowercase();
    let hay = |l: &[&str]| l.iter().any(|x| n.contains(x));
    if n == "pc" || hay(&["laptop", "portátil", "portatil"]) { "d-pc" }
    else if hay(&["headset", "headphone", "casco", "auric", "g435", "g455", "g535", "g733", "g935", "g533", "g635", "arctis", "kraken", "barracuda", "cloud", "airpod", "buds", "wh-", "wf-", "jabra", "sennheiser", "bose", "hyperx"]) { "d-cascos" }
    else if hay(&["mouse", "ratón", "raton", "g305", "g502", "g604", "g703", "g903", "g pro", "superlight", "mx master", "mx anywhere", "viper", "deathadder", "basilisk", "aerox", "pulsar"]) { "d-raton" }
    else if hay(&["keyboard", "teclad", "keychron", "g915", "g715", "g515", "k380", "k780", "mx keys", "huntsman", "blackwidow", "nuphy", "rk61"]) { "d-teclado" }
    else if hay(&["gamepad", "controller", "xbox", "dualsense", "dualshock", "mando", "8bitdo"]) { "d-mando" }
    else { "d-bt" }
}

/// Pincel de una tarjeta: coordenadas relativas a su esquina, ya fundidas con la entrada.
struct T<'a> { l: &'a Lienzo, d: &'a Datos, e: Esc, c: R, q: f32 }
impl T<'_> {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { self.e.r(R { x: self.c.x + x, y: self.c.y + y, w, h }) }
    fn t(&self, s: &str, x: f32, y: f32, w: f32, h: f32, tam: f32, peso: u32, c: Color, a: Alinear) { self.l.texto_con(&self.d.fuente, s, self.r(x, y, w, h), tam * self.e.s, peso, c.alfa(self.q), a); }
    fn ancho(&self, s: &str, tam: f32, peso: u32) -> f32 { self.l.medir_con(&self.d.fuente, s, tam * self.e.s, peso) / self.e.s }
    fn barra(&self, x: f32, y: f32, w: f32, h: f32, pct: f32, c: Color) {
        self.l.caja(self.r(x, y, w, h), h / 2.0 * self.e.s, self.d.texto.alfa(0.12 * self.q));
        let p = (pct / 100.0).clamp(0.0, 1.0) * w;
        if p > 0.5 { self.l.caja(self.r(x, y, p.max(h), h), h / 2.0 * self.e.s, c.alfa(self.q)); }
    }
    fn cabecera(&self, id: &str, t: &str, dcha: &str) {
        let col = color_de(id);
        self.l.caja(self.r(9.0, 7.0, 19.0, 19.0), 6.0 * self.e.s, col.alfa(0.20 * self.q));
        self.l.icono_linea(trazo_de(id), self.r(9.0, 7.0, 19.0, 19.0), 11.5 * self.e.s, col.alfa(self.q), 2.0);
        let t = t.to_uppercase();
        self.t(&t, 34.0, 7.0, 120.0, 19.0, 10.0, 700, self.d.texto, Alinear::Izq);
        if !dcha.is_empty() { let x = 34.0 + self.ancho(&t, 10.0, 700) + 8.0; self.t(dcha, x, 7.0, self.c.w - x - 10.0, 19.0, 10.0, 600, self.d.apagado, Alinear::Der); }
    }
    /// Un dato grande y debajo lo que lo explica.
    fn grande(&self, dato: &str, pie: &str) {
        self.t(dato, 11.0, 33.0, self.c.w - 22.0, 36.0, 27.0, 350, self.d.texto, Alinear::Izq);
        self.t(pie, 11.0, 74.0, self.c.w - 22.0, 16.0, 11.0, 400, self.d.apagado, Alinear::Izq);
    }
}

pub(super) fn pintar(l: &Lienzo, d: &Datos, w: &EstadoW, campo: &Campo, e: Esc, rb: Option<(f32, f32)>, entra: f32) {
    for (k, id) in d.wid.activos.iter().enumerate() {
        let q = (entra * 1.6 - k as f32 * 0.12).clamp(0.0, 1.0);
        let c = celda(k);
        let t = T { l, d, e, c: R { y: c.y + 8.0 * (1.0 - q), ..c }, q };
        l.caja(e.r(t.c), 14.0 * e.s, d.texto.alfa(0.06 * q));
        l.recortar(e.r(t.c));
        pintar_uno(&t, id, w, campo, rb.filter(|(x, y)| c.contiene(*x, *y)));
        l.fin_recorte();
    }
}

fn pintar_uno(t: &T, id: &'static str, w: &EstadoW, campo: &Campo, rb: Option<(f32, f32)>) {
    let (l, d, e, c, s) = (t.l, t.d, t.e, t.c, t.e.s);
    let (dw, texto, apagado, acento) = (&d.wid, d.texto, d.apagado, d.acento);
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    let ahora = unsafe { GetLocalTime() };
    let (anio, mes, dia) = (ahora.wYear as i64, ahora.wMonth as i64, ahora.wDay as i64);
    let hoy = dias_de(anio, mes, dia);
    let v = &w.traido.0;
    let casilla = |quien: &str, pista: &str| {
        let r = campo_abajo(c);
        let vacio = Campo::default();
        pintar_campo(l, d, e, r, if w.escribe == quien { campo } else { &vacio }, pista, sobre(r));
    };
    let fila = |k: usize, izq: &str, dcha: &str, col: Color| {
        let y = 32.0 + k as f32 * 20.0;
        let an = t.ancho(dcha, 11.0, 650) + 4.0;
        t.t(izq, 11.0, y, c.w - 26.0 - an, 18.0, 11.0, 500, texto, Alinear::Izq);
        t.t(dcha, c.w - 11.0 - an, y, an, 18.0, 11.0, 650, col, Alinear::Der);
    };
    match id {
        "today" => {
            t.t(&dia.to_string(), 11.0, 8.0, 50.0, 34.0, 30.0, 700, texto, Alinear::Izq);
            let x = 11.0 + t.ancho(&dia.to_string(), 30.0, 700) + 8.0;
            t.t(&dia_corto(hoy).to_uppercase(), x, 11.0, 60.0, 13.0, 10.0, 700, texto, Alinear::Izq);
            t.t(&MESES[(mes - 1).clamp(0, 11) as usize].to_uppercase(), x, 24.0, 60.0, 13.0, 10.0, 700, apagado, Alinear::Izq);
            t.t(&format!("Sem. {}", semana(hoy, anio)), c.w - 71.0, 11.0, 60.0, 13.0, 10.0, 400, apagado, Alinear::Der);
            let ds = dia_semana(hoy);
            let an = (c.w - 20.0) / 7.0;
            for (k, n) in ["L", "M", "X", "J", "V", "S", "D"].iter().enumerate() {
                let x = 10.0 + k as f32 * an;
                t.t(n, x, 55.0, an, 14.0, 9.5, 400, apagado, Alinear::Centro);
                if k == ds { l.caja(t.r(x + an / 2.0 - 11.0, 71.0, 22.0, 19.0), 6.5 * s, texto.alfa(0.18 * t.q)); }
                let (_, _, n) = de_dias(hoy - ds as i64 + k as i64);
                t.t(&n.to_string(), x, 71.0, an, 19.0, 10.0, 600, texto, Alinear::Centro);
            }
        }
        "clock" => {
            t.cabecera(id, "Reloj", &format!("{}, {dia} {}", dia_corto(hoy), MESES[(mes - 1).clamp(0, 11) as usize]));
            t.t(&clock_str(&d.reloj24), 11.0, 27.0, c.w - 22.0, 34.0, 27.0, 350, texto, Alinear::Izq);
            for (k, (n, z)) in dw.ciudades.iter().take(2).enumerate() {
                let Some((h, m)) = hora_en(z) else { continue };
                let y = 62.0 + k as f32 * 16.0;
                t.t(n, 11.0, y, 120.0, 15.0, 11.0, 400, apagado, Alinear::Izq);
                t.t(&hora_str(h, m, &d.reloj24), c.w - 101.0, y, 90.0, 15.0, 11.0, 600, texto, Alinear::Der);
            }
        }
        "focus" => {
            let (total, queda) = match &dw.cuenta { Some(x) => { let q = (x.2 - ahora_unix()).max(0.0); (if x.3 > 0.0 { x.3 } else { d.min_enfoque * 60.0 }, q) } None => (d.min_enfoque * 60.0, d.min_enfoque * 60.0) };
            let (cx, cy, r) = (e.x(c.x + 42.0), e.y(c.y + 51.0), e.l(29.0));
            l.anillo(cx, cy, r, 1.0, texto.alfa(0.12 * t.q), 4.0 * s);
            l.anillo(cx, cy, r, if dw.cuenta.is_some() { (queda / total.max(1.0)).clamp(0.0, 1.0) as f32 } else { 1.0 }, texto.alfa(0.93 * t.q), 4.0 * s);
            t.t(&min_seg(queda), 12.0, 41.0, 60.0, 20.0, 12.0, 650, texto, Alinear::Centro);
            t.t(dw.cuenta.as_ref().map_or("Enfoque", |x| x.1.as_str()), 84.0, 20.0, c.w - 94.0, 17.0, 12.5, 650, texto, Alinear::Izq);
            t.t(&format!("{} + {} min", d.min_enfoque, d.min_descanso), 84.0, 37.0, c.w - 94.0, 15.0, 10.5, 400, apagado, Alinear::Izq);
            for (k, g) in [if dw.cuenta.is_some() { '\u{E71A}' } else { '\u{E768}' }, '\u{E738}', '\u{E710}'].into_iter().enumerate() {
                let b = foco_boton(c, k);
                let lleno = k == 0 && dw.cuenta.is_none();
                l.caja(e.r(b), 12.0 * s, if lleno { texto.alfa(if sobre(b) { 1.0 } else { 0.92 } * t.q) } else { texto.alfa(if sobre(b) { 0.20 } else { 0.12 } * t.q) });
                l.simbolo(g, e.r(b), 9.5 * s, if lleno { d.tema.alfa(t.q) } else { texto.alfa(t.q) });
            }
        }
        "weather" if dw.ciudad.is_empty() => {
            t.cabecera(id, "Tiempo", "");
            let b = boton_sitio(c);
            l.caja(e.r(b), 9.0 * s, texto.alfa(if sobre(b) { 0.15 } else { 0.08 } * t.q));
            l.texto_con(&d.fuente, "Mi ubicación", e.r(b), 11.5 * s, 500, texto.alfa(t.q), Alinear::Centro);
            casilla("weather", "Ciudad e Intro…");
        }
        "weather" => {
            let nombre = dw.ciudad.split(',').next().unwrap_or("").trim();
            let Some(m) = w.tiempo.as_ref().filter(|m| m.ciudad == dw.ciudad) else { t.cabecera(id, nombre, ""); t.t("Cargando…", 11.0, 40.0, 150.0, 18.0, 11.5, 400, apagado, Alinear::Izq); return };
            let (ic, que) = cielo(m.codigo);
            let f = |x: f32| temp_fmt(x, &d.temp_unit);
            if dw.detalle {
                t.cabecera(id, nombre, "");
                let b = boton_cambiar(c);
                l.texto_con(&d.fuente, "cambiar", e.r(b), 10.5 * s, 500, if sobre(b) { texto } else { apagado }.alfa(t.q), Alinear::Centro);
                let an = t.ancho(&f(m.temp), 24.0, 350);
                t.t(&f(m.temp), 11.0, 30.0, 90.0, 32.0, 24.0, 350, texto, Alinear::Izq);
                t.t(ic, 11.0 + an + 7.0, 32.0, 30.0, 28.0, 17.0, 400, texto, Alinear::Izq);
                t.t(que, 11.0 + an + 36.0, 32.0, c.w - an - 57.0, 28.0, 11.0, 400, apagado, Alinear::Izq);
                let an = (c.w - 20.0) / 3.0;
                for (k, (n, cod, mx)) in m.dias.iter().take(3).enumerate() {
                    t.t(&format!("{n} {} {}", cielo(*cod).0, f(*mx)), 10.0 + k as f32 * an, 72.0, an, 18.0, 10.5, 500, texto.alfa(0.8), Alinear::Centro);
                }
            } else {
                l.icono_linea("sitio", t.r(10.0, 10.0, 13.0, 14.0), 11.5 * s, texto.alfa(0.85 * t.q), 2.0);
                t.t(nombre, 27.0, 9.0, c.w - 38.0, 16.0, 11.5, 600, texto.alfa(0.85), Alinear::Izq);
                t.t(&f(m.temp), 11.0, 29.0, 110.0, 34.0, 27.0, 600, texto, Alinear::Izq);
                t.t(ic, c.w - 51.0, 29.0, 40.0, 34.0, 21.0, 400, texto, Alinear::Der);
                let mm = format!("Máx {} Mín {}", f(m.max), f(m.min));
                let an = t.ancho(&mm, 10.5, 400) + 3.0;
                t.t(que, 11.0, 73.0, c.w - an - 28.0, 17.0, 11.0, 500, texto, Alinear::Izq);
                t.t(&mm, c.w - 11.0 - an, 73.0, an, 17.0, 10.5, 400, apagado, Alinear::Der);
            }
        }
        "stats" => {
            for (k, (n, x, col)) in [("CPU", Some(d.cpu), texto), ("GPU", dw.gpu, color_de("stats")), ("RAM", Some(d.ram), color_de("fx"))].into_iter().enumerate() {
                let y = 12.0 + k as f32 * 20.0;
                t.t(n, 11.0, y, 30.0, 15.0, 10.5, 500, apagado, Alinear::Izq);
                t.barra(45.0, y + 6.0, c.w - 98.0, 3.5, x.unwrap_or(0.0), col);
                t.t(&x.map_or("n/d".into(), |x| format!("{x:.0}%")), c.w - 49.0, y, 38.0, 15.0, 11.0, 650, texto, Alinear::Der);
            }
            t.t(&format!("↓ {}", velocidad(dw.baja)), 11.0, 76.0, 95.0, 15.0, 10.5, 400, apagado, Alinear::Izq);
            t.t(&format!("↑ {}", velocidad(dw.sube)), c.w - 106.0, 76.0, 95.0, 15.0, 10.5, 400, apagado, Alinear::Der);
        }
        "todos" => {
            t.cabecera(id, "Tareas", &format!("{} pend.", dw.tareas.iter().filter(|x| !x.hecha).count()));
            if dw.tareas.is_empty() { t.t("Sin tareas", 11.0, 34.0, 150.0, 18.0, 11.5, 400, apagado, Alinear::Izq); }
            for (k, x) in tareas_orden(dw).into_iter().take(TAREAS_VISTAS).enumerate() {
                let r = tarea_fila(c, k);
                let caja = e.r(R { x: r.x + 2.0, y: r.y + 3.0, w: 12.0, h: 12.0 });
                if x.hecha { l.caja(caja, 3.5 * s, acento.alfa(0.9 * t.q)); l.simbolo('\u{E73E}', caja, 8.0 * s, d.tema.alfa(t.q)); } else { l.borde(caja, 3.5 * s, texto.alfa(0.45 * t.q), 1.2 * s); }
                let y = r.y - c.y;
                t.t(&x.texto, 29.0, y, c.w - 60.0, 18.0, 11.5, 450, if x.hecha { texto.alfa(0.45) } else { texto }, Alinear::Izq);
                if x.hecha { let an = t.ancho(&x.texto, 11.5, 450).min(c.w - 60.0); l.caja(t.r(29.0, y + 9.0, an, 1.0), 0.0, texto.alfa(0.45 * t.q)); }
                if sobre(r) { l.simbolo('\u{E711}', t.r(c.w - 27.0, y, 18.0, 18.0), 8.0 * s, apagado.alfa(t.q)); }
            }
            casilla("todos", if dw.tareas.len() > TAREAS_VISTAS { "Otra tarea…" } else { "Nueva tarea…" });
        }
        "note" => {
            t.cabecera(id, "Nota", if w.escribe == "note" { "escribiendo" } else { "" });
            let mio = w.escribe == "note";
            let letras: Vec<char> = if mio { campo.texto.clone() } else { dw.nota.chars().collect() };
            if letras.is_empty() && !campo.activo { t.t("Escribe algo…", 11.0, 32.0, c.w - 22.0, 16.0, 11.5, 400, apagado, Alinear::Izq); }
            let ls = lineas(&letras, |x| t.ancho(x, 11.5, 400) <= c.w - 24.0);
            let vistas = 4;
            // escribiendo, la línea del cursor siempre a la vista
            let en = if mio { ls.iter().rposition(|x| x.0 <= campo.pos).unwrap_or(0) } else { 0 };
            let primera = en.saturating_sub(vistas - 1);
            for (k, (a, b)) in ls.iter().enumerate().skip(primera).take(vistas) {
                let y = 31.0 + (k - primera) as f32 * 16.0;
                t.t(&letras[*a..*b].iter().collect::<String>(), 11.0, y, c.w - 20.0, 16.0, 11.5, 400, texto, Alinear::Izq);
                if mio && campo.activo && k == en {
                    let x = t.ancho(&letras[*a..campo.pos.clamp(*a, *b)].iter().collect::<String>(), 11.5, 400);
                    l.caja(t.r(11.0 + x, y + 1.0, 1.3, 14.0), 0.6 * s, acento.alfa(t.q));
                }
            }
        }
        "calc" => {
            t.cabecera(id, "Calculadora", "");
            let mio = w.escribe == "calc";
            let ex = if mio { campo.valor() } else { w.calc.clone() };
            let r = calcula(&ex);
            t.t(if r.is_empty() { "0" } else { &r }, 11.0, 32.0, c.w - 22.0, 30.0, 21.0, 650, texto, Alinear::Der);
            if mio || w.calc.is_empty() { casilla("calc", "12*45/2"); }
            else { let r = campo_abajo(c); pintar_campo(l, d, e, r, &Campo { texto: w.calc.chars().collect(), ..Default::default() }, "", sobre(r)); }
        }
        "countdown" => {
            t.cabecera(id, "Cuenta atrás", "");
            match fecha_de(&dw.fecha) {
                Some(f) => t.grande(&falta(hoy, f), if dw.fecha_titulo.is_empty() { &dw.fecha } else { &dw.fecha_titulo }),
                None => t.grande("Sin fecha", "Ponla en Ajustes, en Widgets"),
            }
        }
        "batteries" => {
            t.cabecera(id, "Baterías", "");
            let mut fs: Vec<(String, f32, String)> = Vec::new();
            if let Some((p, seg)) = dw.bateria { let m = (seg / 60.0).round() as i64; fs.push(("PC".into(), p, if m > 0 { format!("{}h {}m", m / 60, m % 60) } else { String::new() })); }
            for x in v.get("btBatteries").lista() { fs.push((format!("{} {}", x.get("kind").texto(), x.get("name").texto()).trim().to_string(), x.get("pct").num().unwrap_or(0.0) as f32, String::new())); }
            if fs.is_empty() { t.t("Ningún aparato dice su batería", 11.0, 40.0, c.w - 22.0, 18.0, 11.0, 400, apagado, Alinear::Izq); }
            for (k, (n, p, queda)) in fs.iter().take(3).enumerate() {
                let y = 33.0 + k as f32 * 20.0;
                let dcha = if queda.is_empty() { format!("{p:.0}%") } else { format!("{p:.0}% · {queda}") };
                let an = t.ancho(&dcha, 11.0, 650) + 4.0;
                l.icono_linea(aparato(n), t.r(10.0, y, 17.0, 16.0), 14.0 * s, texto.alfa(0.9 * t.q), 1.9);
                t.barra(34.0, y + 5.5, c.w - 54.0 - an, 5.0, *p, if *p <= 20.0 { Color::rgb(0xff, 0x6b, 0x6b) } else { acento });
                t.t(&dcha, c.w - 11.0 - an, y, an, 16.0, 11.0, 650, texto, Alinear::Der);
            }
        }
        "photos" => {
            if let Some(b) = l.imagen_guardada(&format!("foto:{}", w.foto)) {
                // llena la tarjeta sin deformarse; las esquinas, con la forma de la tarjeta
                let z = unsafe { b.GetSize() };
                let k = (c.w / z.width.max(1.0)).max(c.h / z.height.max(1.0));
                let (a, h) = (z.width * k, z.height * k);
                l.imagen_en_caja(&b, e.r(c), 14.0 * s, t.r((c.w - a) / 2.0, (c.h - h) / 2.0, a, h), t.q);
                let g = boton_cab(c);
                l.caja(e.r(g), 8.0 * s, Color::rgb(0, 0, 0).alfa(if sobre(g) { 0.75 } else { 0.5 } * t.q));
                l.simbolo('\u{E72C}', e.r(g), 11.0 * s, Color::rgb(255, 255, 255).alfa(t.q));
            } else {
                t.cabecera(id, "Fotos", "");
                t.t("Elige una carpeta en Ajustes", 11.0, 40.0, c.w - 22.0, 18.0, 11.0, 400, apagado, Alinear::Izq);
            }
        }
        "fx" => {
            let f = v.get("fx");
            let base = f.get("base").texto();
            t.cabecera(id, "Divisas", base);
            let r = f.get("rates").pares();
            if r.is_empty() { t.t("Cargando tasas…", 11.0, 40.0, 150.0, 18.0, 11.0, 400, apagado, Alinear::Izq); }
            for (k, (m, x)) in r.iter().take(3).enumerate() { fila(k, &format!("1 {base}"), &format!("{} {m}", num_corto(x)), texto); }
        }
        "ping" => {
            let p = v.get("ping");
            t.cabecera(id, "Ping", p.get("host").texto());
            if p.es_nulo() { t.grande("…", "Midiendo"); }
            else if p.get("ok").bool_o(false) { t.grande(&format!("{} ms", num_corto(p.get("ms"))), "En línea"); }
            else { t.grande("Sin respuesta", "Tiempo agotado"); }
        }
        "webs" => {
            let ws = v.get("webs").lista();
            t.cabecera(id, "Webs", &if ws.is_empty() { String::new() } else { ws.len().to_string() });
            if ws.is_empty() { t.t("Añade direcciones en Ajustes", 11.0, 40.0, c.w - 22.0, 18.0, 11.0, 400, apagado, Alinear::Izq); }
            for (k, x) in ws.iter().take(3).enumerate() {
                let ok = x.get("ok").bool_o(false);
                let u = x.get("url").texto();
                fila(k, u.trim_start_matches("https://").trim_start_matches("http://"), &if ok { format!("{} ms", num_corto(x.get("ms"))) } else { "Caída".into() }, if ok { texto } else { Color::rgb(0xff, 0x7b, 0x7b) });
            }
        }
        "aqi" => {
            let a = v.get("aqi");
            t.cabecera(id, "Aire", a.get("city").texto());
            match a.get("aqi").num() {
                Some(n) => t.grande(&format!("{n:.0}  {}", a.get("level").texto()), &format!("PM2.5: {} · UV: {}", num_corto(a.get("pm25")), num_corto(a.get("uv")))),
                None => t.grande("--", if a.es_nulo() { "Cargando…" } else { "Sin datos ahora" }),
            }
        }
        "sunmoon" => {
            let m = v.get("sunmoon");
            t.cabecera(id, "Sol y luna", &m.get("illum").num().map_or(String::new(), |x| format!("{x:.0}%")));
            if m.es_nulo() { t.t("Cargando…", 11.0, 40.0, 150.0, 18.0, 11.0, 400, apagado, Alinear::Izq); return; }
            for (k, (g, n, x)) in [("☀", "Sale", m.get("sunrise").texto()), ("🌇", "Se pone", m.get("sunset").texto()), ("🌙", m.get("moon").texto(), "")].into_iter().enumerate() {
                t.t(g, 10.0, 32.0 + k as f32 * 20.0, 20.0, 18.0, 11.5, 400, texto, Alinear::Izq);
                t.t(n, 32.0, 32.0 + k as f32 * 20.0, 130.0, 18.0, 11.0, 450, apagado, Alinear::Izq);
                t.t(x, c.w - 71.0, 32.0 + k as f32 * 20.0, 60.0, 18.0, 11.5, 650, texto, Alinear::Der);
            }
        }
        "progress" => {
            t.cabecera(id, "Progreso", "");
            let min = ahora.wHour as f32 * 60.0 + ahora.wMinute as f32;
            let (a, b) = (dias_de(anio, 1, 1), dias_de(anio + 1, 1, 1));
            let (m0, m1) = (dias_de(anio, mes, 1), if mes == 12 { b } else { dias_de(anio, mes + 1, 1) });
            let fr = min / 1440.0;
            for (k, (n, p)) in [("Día", fr * 100.0), ("Mes", ((hoy - m0) as f32 + fr) / (m1 - m0) as f32 * 100.0), ("Año", ((hoy - a) as f32 + fr) / (b - a) as f32 * 100.0)].into_iter().enumerate() {
                let y = 33.0 + k as f32 * 20.0;
                t.t(n, 11.0, y, 34.0, 16.0, 11.0, 500, apagado, Alinear::Izq);
                t.barra(46.0, y + 5.5, c.w - 99.0, 5.0, p, color_de(id));
                t.t(&format!("{p:.0}%"), c.w - 49.0, y, 38.0, 16.0, 11.0, 650, texto, Alinear::Der);
            }
        }
        _ => { // vinilo y portada
            t.cabecera(id, if id == "vinyl" { "Vinilo" } else { "Portada" }, "");
            let m = d.musica.as_ref();
            let suena = m.map_or(false, |m| m.sonando);
            let (cx, cy, r) = (e.x(c.x + 37.0), e.y(c.y + 62.0), e.l(26.0));
            let arte = m.filter(|m| !m.arte.is_empty()).and_then(|m| l.imagen_guardada(&format!("arte:{}", m.arte)));
            if id == "vinyl" {
                l.circulo(cx, cy, r, Color::rgb(0x19, 0x1b, 0x20).alfa(t.q));
                // da una vuelta cada 7 s mientras suena
                let g = if suena && d.ritmo > 0.0 { (ahora_unix() % 7.0) as f32 / 7.0 * 360.0 } else { 0.0 };
                if let Some(b) = &arte { l.girado(cx, cy, g, || l.imagen_redonda(b, cx, cy, r - 3.0 * s)); }
                l.anillo(cx, cy, r - 1.5 * s, 1.0, texto.alfa(0.14 * t.q), 3.0 * s);
                l.circulo(cx, cy, e.l(8.0), Color::rgb(0x0d, 0x0d, 0x0e).alfa(t.q));
                l.anillo(cx, cy, e.l(8.0), 1.0, texto.alfa(0.25 * t.q), 2.0 * s);
            } else {
                l.caja(t.r(11.0, 36.0, 52.0, 52.0), 10.0 * s, texto.alfa(0.10 * t.q));
                match &arte { Some(b) => l.imagen_en_caja(b, t.r(11.0, 36.0, 52.0, 52.0), 10.0 * s, t.r(11.0, 36.0, 52.0, 52.0), t.q), None => l.icono_linea("music", t.r(11.0, 36.0, 52.0, 52.0), 20.0 * s, texto.alfa(0.5 * t.q), 1.6) }
            }
            t.t(m.map_or("Sin reproducción", |m| m.titulo.as_str()), 74.0, 44.0, c.w - 84.0, 18.0, 12.5, 650, texto, Alinear::Izq);
            t.t(if m.is_none() { "Toca para poner música" } else if suena { "Sonando" } else { "En pausa" }, 74.0, 62.0, c.w - 84.0, 16.0, 11.0, 400, apagado, Alinear::Izq);
        }
    }
}

fn num_corto(v: &Valor) -> String { match v { Valor::Num(x) => format!("{}", (x * 1e4).round() / 1e4), o if !o.texto().is_empty() => o.texto().to_string(), _ => "--".into() } }

/// (año, mes, día) de los días desde 1970.
fn de_dias(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

impl Isla {
    /// Al abrir la pestaña y cada 15 s mientras se ve.
    pub(super) fn refrescar_widgets(&mut self, ya: bool) {
        if !ya && self.wid.pedido.map_or(false, |t| t.elapsed() < Duration::from_secs(15)) { return; }
        self.wid.pedido = Some(Instant::now());
        traer(ya && self.lienzo.as_ref().map_or(true, |l| !l.tiene_imagen(&format!("foto:{}", self.wid.foto))), None);
    }

    pub(super) fn recoger_widgets(&mut self) {
        let Some((v, t, foto)) = TRAIDO.lock().unwrap().take() else { return };
        if !v.is_empty() { self.wid.traido = Valor0(json::leer(&v)); }
        if t.is_some() { self.wid.tiempo = t; }
        if let (Some(b), Some(l)) = (foto, &self.lienzo) {
            self.wid.foto += 1;
            l.olvidar(|k| k.starts_with("foto:"));
            let _ = l.imagen_de_bytes(&format!("foto:{}", self.wid.foto), &b);
        }
    }

    pub(super) fn vinilo_gira(&self) -> bool {
        self.abierto && self.pestana == "widgets" && self.datos.ritmo > 0.0 && self.datos.wid.activos.contains(&"vinyl") && self.datos.musica.as_ref().map_or(false, |m| m.sonando)
    }

    /// Lo escrito en la nota se guarda al parar un momento, al cambiar de sitio o al cerrar.
    pub(super) fn guardar_nota(&mut self, ya: bool) {
        if self.wid.nota_sin_guardar.map_or(false, |t| ya || t.elapsed() > Duration::from_millis(700)) {
            self.wid.nota_sin_guardar = None;
            self.datos.wid.nota = self.campo.valor();
            accion(&format!("{{\"a\":\"set\",\"key\":\"note\",\"value\":\"{}\"}}", escapar_json(&self.datos.wid.nota)));
        }
    }

    /// Deja de escribir en la tarjeta en la que se estaba (y guarda lo que haya).
    pub(super) fn dejar_widget(&mut self) {
        self.guardar_nota(true);
        if self.wid.escribe == "calc" { self.wid.calc = self.campo.valor(); }
        if !self.wid.escribe.is_empty() { self.campo = Campo { activo: self.campo.activo, ..Default::default() }; }
        self.wid.escribe = "";
    }

    fn escribir_en(&mut self, h: HWND, quien: &'static str) {
        if self.wid.escribe != quien {
            self.dejar_widget();
            self.wid.escribe = quien;
            let t = match quien { "note" => self.datos.wid.nota.clone(), "calc" => self.wid.calc.clone(), _ => String::new() };
            self.campo.multi = quien == "note";
            self.campo.texto = t.chars().collect();
            self.campo.pos = self.campo.texto.len();
        }
        self.coger_teclado(h);
    }

    pub(super) fn tecla_en_widget(&mut self) { if self.wid.escribe == "note" { self.wid.nota_sin_guardar = Some(Instant::now()); } }

    pub(super) fn intro_widget(&mut self) {
        let t = self.campo.valor().trim().to_string();
        match self.wid.escribe {
            "note" => { self.campo.mete("\n"); self.tecla_en_widget(); }
            "todos" if !t.is_empty() => {
                self.datos.wid.tareas.push(Tarea { id: format!("\"{:.0}\"", ahora_unix() * 1000.0), texto: t, hecha: false });
                self.guardar_tareas();
                self.campo.vacia();
            }
            "weather" if !t.is_empty() => { traer(false, Some(t)); self.campo.vacia(); }
            _ => {}
        }
    }

    fn guardar_tareas(&self) {
        let v: Vec<String> = self.datos.wid.tareas.iter().map(|t| format!("{{\"id\":{},\"text\":\"{}\",\"done\":{}}}", t.id, escapar_json(&t.texto), t.hecha)).collect();
        accion(&format!("{{\"a\":\"set\",\"key\":\"todos\",\"value\":[{}]}}", v.join(",")));
    }

    pub(super) fn clic_widgets(&mut self, h: HWND, x: f32, y: f32) {
        let Some((k, id)) = self.datos.wid.activos.iter().copied().enumerate().find(|(k, _)| celda(*k).contiene(x, y)) else { return self.soltar_teclado() };
        let c = celda(k);
        let abajo = campo_abajo(c).contiene(x, y);
        match id {
            "focus" => match (0..3).find(|k| foco_boton(c, *k).contiene(x, y)) {
                Some(0) => match self.datos.wid.cuenta.take() {
                    Some(q) => accion(&format!("{{\"a\":\"untimer\",\"id\":{}}}", q.0)),
                    None => accion(&format!("{{\"a\":\"timer\",\"min\":{},\"text\":\"Enfoque\"}}", self.datos.min_enfoque)),
                },
                Some(b) => {
                    self.datos.min_enfoque = (self.datos.min_enfoque + if b == 1 { -5.0 } else { 5.0 }).clamp(5.0, 120.0);
                    accion(&format!("{{\"a\":\"set\",\"key\":\"focus_min\",\"value\":{}}}", self.datos.min_enfoque));
                }
                None => {}
            },
            "weather" if self.datos.wid.ciudad.is_empty() => {
                if abajo { self.escribir_en(h, "weather"); }
                else if boton_sitio(c).contiene(x, y) { accion("{\"a\":\"geolocate\"}"); self.wid.pedido = None; }
            }
            "weather" if self.datos.wid.detalle && boton_cambiar(c).contiene(x, y) => { self.datos.wid.ciudad.clear(); accion("{\"a\":\"set\",\"key\":\"weather_city\",\"value\":null}"); }
            "todos" if abajo => self.escribir_en(h, "todos"),
            "todos" => {
                let Some(q) = (0..TAREAS_VISTAS).find(|k| tarea_fila(c, *k).contiene(x, y)).and_then(|k| tareas_orden(&self.datos.wid).get(k).map(|t| t.id.clone())) else { return };
                if x > c.x + c.w - 30.0 { self.datos.wid.tareas.retain(|t| t.id != q); }
                else if let Some(t) = self.datos.wid.tareas.iter_mut().find(|t| t.id == q) { t.hecha = !t.hecha; }
                self.guardar_tareas();
            }
            "note" => self.escribir_en(h, "note"),
            "calc" => self.escribir_en(h, "calc"),
            "photos" => traer(true, None),
            "vinyl" | "cover" => { if let Some(m) = self.datos.musica.as_mut() { m.sonando = !m.sonando; } accion("{\"a\":\"media\",\"v\":\"toggle\"}"); }
            _ => {}
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn calculadora() {
        for (e, r) in [("12*45/2", "270"), ("1+2*3", "7"), ("(1+2)*3", "9"), ("0,1+0,2", "0,3"), ("-5+2", "-3"), ("10%3", "1"), ("2x3", "6"), ("7/0", "Error"), ("5+", "…"), ("(1", "…"), ("", ""), ("abc", ""), ("1..2", "…"), ("-0", "0")] { assert_eq!(calcula(e), r, "{e}"); }
        assert_eq!(calcula(&"(".repeat(5000)), "…");
        assert_eq!(calcula(&"-".repeat(5000)), "…");
    }
    #[test]
    fn fechas() {
        assert_eq!(dias_de(1970, 1, 1), 0);
        assert_eq!(dia_corto(dias_de(2026, 12, 22)), "mar");
        for z in [0, 20000, 20809, -400, 11016] { let (a, m, d) = de_dias(z); assert_eq!(dias_de(a, m, d), z); }
        assert_eq!((semana(dias_de(2026, 12, 22), 2026), semana(dias_de(2027, 1, 1), 2027), semana(dias_de(2024, 12, 30), 2024)), (52, 53, 1));
        assert_eq!(fecha_de("2026-12-31T10:00"), Some(dias_de(2026, 12, 31)));
        assert_eq!((fecha_de(""), fecha_de("2026-13-01"), fecha_de("ñññññññ")), (None, None, None));
        assert_eq!((falta(10, 10), falta(10, 11), falta(10, 15), falta(10, 3)), ("Hoy".into(), "Mañana".into(), "5 días".into(), "Hace 7 días".into()));
    }
    #[test]
    fn otras_zonas() {
        let a = hora_en("Asia/Tokyo").expect("icu");
        let b = hora_en("America/New_York").expect("icu");
        assert!(a.0 < 24 && a.1 < 60 && a != b);
    }
    #[test]
    fn nota_en_lineas() {
        let t: Vec<char> = "hola que tal\n\nfin".chars().collect();
        let v: Vec<String> = lineas(&t, |x| x.trim_end().chars().count() <= 8).iter().map(|(a, b)| t[*a..*b].iter().collect()).collect();
        assert_eq!(v, ["hola que ", "tal", "", "fin"]);
        assert_eq!(lineas(&[], |_| true), [(0, 0)]);
        let largo: Vec<char> = "x".repeat(20).chars().collect();
        assert_eq!(lineas(&largo, |x| x.len() <= 8).len(), 3);
    }
    #[test]
    fn todas_las_tarjetas_tienen_dibujo() {
        for k in TODOS { assert_ne!(trazo_de(k), "widgets", "{k}"); }
        for n in ["pc", "G435 Wireless", "Xbox Controller", "raro"] { let a = aparato(n); assert!(crate::trazos::PESTANAS.iter().any(|x| x.0 == a), "{a}"); }
    }
}

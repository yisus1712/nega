//! Barra de tareas en Rust (fase 3 del plan 4.0). Vive dentro de `nega-nucleo --ui`.
//!
//! Una ventana por monitor, pegada al borde de abajo, con sitio encima para la lupa, las vistas
//! previas y los paneles; una región deja pasar los clics fuera de lo que se ve. Los datos y las
//! imágenes los trae un hilo por barra (`/api/local/dock`): el hilo de ventanas nunca espera a la
//! red. Mismas medidas que `web/dock/index.html`. Lo que solo sabe hacer Electron (ajustes, isla
//! abierta) se pide por stdout: «barra ajustes», «barra isla notifs», «barra salir».

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::d2d::{rect, Alinear, Color, Lienzo};
use crate::isla2::{clock_str, codificar_url, escala_en, escapar_json, fuente_de, hex, reloj};
use crate::json::{self, Valor};
use crate::muelle::Muelle;

const WM_LLEGA: u32 = WM_APP + 41;
const WM_ORDEN: u32 = WM_APP + 42;
/// Fotogramas mientras algo se mueve.
use crate::reloj::WM_FOTOGRAMA;
/// Pulso lento: borde de la pantalla, cierre de paneles, reloj.
const T_PULSO: usize = 2;
/// Pulsación larga sobre un icono para moverlo.
const T_LARGA: usize = 3;
/// Alto lógico de la ventana: barra + mezclador de volumen o vistas previas.
const VENT_H: f32 = 520.0;
const ALTO: f32 = 52.0;
const ROJO: Color = Color::rgb(0xe5, 0x48, 0x4d);
const PANEL: Color = Color::rgba(15, 15, 18, 0.98);
const BLANCO: Color = Color::rgb(245, 246, 247);

static VENTANAS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static ACTIVA: AtomicBool = AtomicBool::new(false);

/// Lo que se le pide al hilo de datos.
enum Pide { Accion(String), Botones(String), Leer(&'static str), Borde, Imagen(String, String), Ya }
/// Lo que devuelve.
enum Llega { Botones(Box<Valor>), Estado(Box<Valor>), Bandeja(Vec<Valor>, bool), Panel(&'static str, Box<Valor>), Imagen(String, Vec<u8>), Falta(String), Borde(bool) }

#[derive(Clone, PartialEq, Debug)]
struct Vent { hwnd: i64, titulo: String, activa: bool }
#[derive(Clone, PartialEq, Debug)]
struct App { clave: String, nombre: String, exe: String, rutas: Vec<String>, anclada: String, abrir: String, vents: Vec<Vent>, avisos: u32 }

#[derive(Clone, PartialEq, Debug)]
enum Z { Inicio, App(String), Musica, PlayMusica, Tempo, Activ, Obs, Mic, Flecha, Fija(String), Red, Volumen, Reloj, Campana, Escritorio }

/// Lo que hace una fila de un panel.
#[derive(Clone, PartialEq, Debug)]
enum Hace {
    Accion(String), Pide(&'static str), Enfocar(i64), CerrarVentana(i64), Boton(i64, i64),
    Bandeja(String), Deslizar(Desliza), Silenciar(String), Nada,
}
#[derive(Clone, PartialEq, Debug)]
enum Desliza { General, App(i64) }

enum Panel {
    Menu(Vec<(String, Hace, bool)>), // texto vacío = separador; bool = peligro
    Previas(String), Bandeja, Red(Box<Valor>), Volumen(Box<Valor>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct R { x: f32, y: f32, w: f32, h: f32 }
impl R {
    fn tiene(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
    fn d(&self) -> D2D_RECT_F { rect(self.x, self.y, self.w, self.h) }
    fn cx(&self) -> f32 { self.x + self.w / 2.0 }
}

struct Arrastre { clave: String, desvio: f32, movido: bool }

/// Hay versión nueva: la campanita tintinea y su halo late, como en la barra de antes. Da (grados, latido 0..1).
/// Pasados los dos primeros minutos lo hace una vez cada 13 s, para no tener la barra pintando todo el día.
fn tintineo(t: f32) -> Option<(f32, f32)> {
    const CICLO: f32 = 2.6;
    const SEGUIDO: f32 = 119.6; // 46 tintineos
    let (k, latido) = if t < SEGUIDO { (t % CICLO, t % 1.9 / 1.9) } else {
        let k = (t - SEGUIDO) % (CICLO * 5.0);
        if k >= CICLO { return None; }
        (k, k % 1.3 / 1.3)
    };
    let p = k / CICLO;
    let pasos = [(0.62, 0.0), (0.68, -14.0), (0.74, 11.0), (0.80, -7.0), (0.86, 4.0), (0.94, 0.0)];
    let g = pasos.windows(2).find(|w| p >= w[0].0 && p < w[1].0).map_or(0.0, |w| {
        let u = (p - w[0].0) / (w[1].0 - w[0].0);
        w[0].1 + (w[1].1 - w[0].1) * u * u * (3.0 - 2.0 * u)
    });
    Some((g, 0.5 - 0.5 * (latido * std::f32::consts::TAU).cos()))
}

struct Barra {
    solo_campana: bool, pintado: Instant,
    nueva_desde: Option<Instant>, // desde cuándo avisa la campanita de una versión nueva
    h: HWND, l: Lienzo, esc: f32, mon: RECT, tx: mpsc::Sender<Pide>,
    d: Valor, apps: Vec<App>, orden: Vec<String>, bandeja: Vec<Valor>,
    pedidas: HashSet<String>, reintento: HashMap<String, (u32, Option<Instant>)>,
    zonas: Vec<(R, Z)>, caja: R, filas: Vec<(R, Hace)>, panel: Option<(Panel, f32, f32)>, caja_panel: Option<R>,
    encima: Option<Z>, fila_encima: Option<usize>, raton: Option<(f32, f32)>, dentro: bool, fuera_desde: Instant,
    pesos: HashMap<String, f32>, posic: HashMap<String, Muelle>, mezcla: f32, mx: f32, ultimo: Instant,
    oculta: Muelle, fundido: Muelle, globo: Muelle, /* flechita: media vuelta al abrir y saltito al pasar */ giro: Muelle, salto: Muelle, texto_globo: (String, f32), previa_en: Option<Instant>,
    gracia: Instant, borde_pedido: Instant, visible: bool, region: Vec<[i32; 4]>,
    pulsada: Option<(Z, f32, f32)>, activa_al_pulsar: bool, cancelado: bool, arrastre: Option<Arrastre>, deslizando: Option<(Desliza, R)>, vol_enviado: Instant,
    boton_antes: bool, minuto: String, arriba_en: Instant, mini_en: Instant, /* botones que las apps ponen en su miniatura, cuándo se miraron y el recién pulsado */ botones: HashMap<i64, Vec<Boton>>, botones_en: Instant, pulsado: Option<(i64, Instant)>, lista: bool, soltar: Option<(String, Instant, bool)>,
}

thread_local! { static B: std::cell::RefCell<HashMap<isize, Barra>> = std::cell::RefCell::new(HashMap::new()); }

fn base_exe(p: &str) -> String {
    let s = p.replace('/', "\\").to_lowercase();
    let b = s.rsplit('\\').next().unwrap_or("");
    if b.ends_with(".exe") { b.to_string() } else { String::new() }
}
/// Botón que una app pone bajo su miniatura; `rev` cambia con su icono.
#[derive(Clone, PartialEq, Debug)]
struct Boton { id: i64, rev: i64, off: bool }
fn lee_botones(v: &Valor) -> Vec<Boton> {
    let n = |b: &Valor, k: &str| b.get(k).num().unwrap_or(0.0) as i64;
    v.lista().iter().map(|b| Boton { id: n(b, "id"), rev: n(b, "rev"), off: b.get("off").verdad() }).collect()
}
fn es_discord(exe: &str) -> bool {
    matches!(exe.rsplit('\\').next().unwrap_or("").to_lowercase().as_str(), "discord.exe" | "discordptb.exe" | "discordcanary.exe")
}
fn bn_de(a: &Valor) -> String {
    let bn = a.get("bn").texto();
    let s = if !bn.is_empty() { bn.to_string() } else { let b = base_exe(a.get("exe").texto()); if b.is_empty() { a.get("name").texto().to_string() } else { b } };
    s.to_lowercase()
}
fn contiene(v: &Valor, s: &str) -> bool { v.lista().iter().any(|x| x.texto().eq_ignore_ascii_case(s)) }
fn accion(pares: &str) -> String { format!("{{{pares}}}") }
fn t(s: &str) -> String { format!("\"{}\"", escapar_json(s)) }

/// De dónde sacar el icono de una ventana sin anclar: el suyo si lo tiene (Minecraft es javaw.exe) y su exe.
fn rutas_de(w: &Valor) -> Vec<String> { [w.get("icon").texto(), w.get("exe").texto()].iter().filter(|r| !r.is_empty()).map(|r| r.to_string()).collect() }

/// Junta anclados y ventanas abiertas en la lista de iconos, en el orden que el dueño eligió.
fn lista_apps(d: &Valor, orden: &[String]) -> Vec<App> {
    let wins = d.get("windows").lista();
    let mut usadas: HashSet<i64> = HashSet::new();
    let vent = |w: &Valor| Vent { hwnd: w.get("hwnd").num().unwrap_or(0.0) as i64, titulo: w.get("title").texto().into(), activa: w.get("active").bool_o(false) };
    let mut lista: Vec<(Option<String>, App)> = Vec::new();
    for p in d.get("pins").lista() {
        let (nombre, ruta) = (p.get("name").texto(), p.get("path").texto());
        let mut exe = p.get("exe").texto().to_string();
        if exe.is_empty() && nombre.to_lowercase().contains("explor") { exe = "C:\\Windows\\explorer.exe".into(); }
        let base = base_exe(&exe);
        let mut vents = vec![];
        for w in wins {
            let we = w.get("exe").texto();
            if (!exe.is_empty() && we.eq_ignore_ascii_case(&exe)) || (!base.is_empty() && base_exe(we) == base) {
                let v = vent(w);
                usadas.insert(v.hwnd);
                vents.push(v);
            }
        }
        let mut rutas = vec![exe.clone(), ruta.to_string()];
        rutas.retain(|r| !r.is_empty());
        rutas.dedup();
        let era = p.get("was").texto();
        lista.push(((!era.is_empty()).then(|| format!("P:{era}")), App { clave: format!("P:{ruta}"), nombre: nombre.into(), exe, rutas, anclada: ruta.into(), abrir: ruta.into(), vents, avisos: 0 }));
    }
    for w in wins {
        let v = vent(w);
        if usadas.contains(&v.hwnd) { continue; }
        let exe = w.get("exe").texto();
        let b = base_exe(exe);
        let clave = format!("U:{}", if b.is_empty() { format!("h{}", v.hwnd) } else { b });
        if let Some((_, a)) = lista.iter_mut().find(|(_, a)| a.clave == clave) { a.vents.push(v); continue; }
        lista.push((None, App { clave, nombre: v.titulo.clone(), exe: exe.into(), rutas: rutas_de(w), anclada: String::new(), abrir: exe.into(), vents: vec![v], avisos: 0 }));
    }
    if let Valor::Objeto(cs) = d.get("appCounts") {
        for (_, a) in lista.iter_mut() {
            let k1 = a.nombre.to_lowercase();
            let k2 = base_exe(&a.exe).replace(".root.exe", "").replace(".exe", "");
            for (n, c) in cs {
                let n = n.to_lowercase();
                if n.len() >= 2 && ((k1.len() >= 2 && (k1.contains(&n) || n.contains(&k1))) || (k2.len() >= 2 && (n.contains(&k2) || k2.contains(&n)))) { a.avisos += c.num().unwrap_or(0.0) as u32; }
            }
        }
    }
    let sitio = |c: &str| orden.iter().position(|o| o == c);
    let mut v: Vec<(usize, App)> = lista.into_iter().enumerate().map(|(i, (era, a))| (sitio(&a.clave).or_else(|| era.as_deref().and_then(sitio)).unwrap_or(1_000_000 + i), a)).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn tema(n: &str) -> (Color, Color, Color) {
    let c = |h: &str| hex(h).unwrap_or(Color::rgb(13, 13, 14));
    match n {
        "negro_puro" => (c("#000000"), c("#000000"), Color::rgba(255, 255, 255, 0.10)),
        "grafito" => (c("#1c1d20"), c("#1c1d20"), Color::rgba(255, 255, 255, 0.12)),
        "blanco" => (c("#f3f4f7"), c("#e8eaef"), Color::rgba(0, 0, 0, 0.16)),
        "medianoche" => (c("#0e1530"), c("#05070f"), Color::rgba(120, 150, 255, 0.18)),
        "cristal" => (Color::rgba(24, 26, 32, 0.86), Color::rgba(14, 15, 18, 0.82), Color::rgba(255, 255, 255, 0.18)),
        "lavanda" => (c("#2a2342"), c("#161226"), Color::rgba(190, 165, 255, 0.22)),
        "melocoton" => (c("#3b251e"), c("#1e120f"), Color::rgba(255, 180, 145, 0.22)),
        "sakura" => (c("#3a222d"), c("#1c1017"), Color::rgba(255, 170, 205, 0.22)),
        "caramelo" => (c("#3a2b1c"), c("#1b140d"), Color::rgba(255, 205, 140, 0.22)),
        _ => (c("#0d0d0e"), c("#0d0d0e"), Color::rgba(255, 255, 255, 0.10)),
    }
}

fn hora(d: &Valor) -> String {
    clock_str(match d.get("clock").texto() { "12" => "12", "24" => "24", _ => "sistema" })
}
fn fecha() -> String {
    let s = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}/{:02}/{}", s.wDay, s.wMonth, s.wYear)
}

impl Barra {
    fn ancho(&self) -> f32 { (self.mon.right - self.mon.left) as f32 / self.esc }
    fn integrada(&self) -> bool { self.d.get("dockStyle").texto() == "integrada" }
    fn s(&self) -> f32 { if self.integrada() { 1.0 } else { (self.d.get("dockSize").num().unwrap_or(100.0) / 100.0).clamp(0.5, 2.0) as f32 } }
    fn pide(&self, p: Pide) { let _ = self.tx.send(p); }
    fn acc(&self, pares: &str) { self.pide(Pide::Accion(accion(pares))); }
    /// Cómo va la campanita ahora mismo; nada si no hay versión nueva o le toca estar quieta.
    fn campana(&self) -> Option<(f32, f32)> {
        if self.d.get("reduceMotion").verdad() || self.oculta.valor() >= 0.9 { return None; }
        self.nueva_desde.and_then(|t| tintineo(t.elapsed().as_secs_f32()))
    }
    /// Si solo se mueve la campanita, con unos 70 fotogramas por segundo sobra (a 144 Hz, uno sí y uno no).
    fn salta_fotograma(&mut self) -> bool {
        if self.solo_campana && self.pintado.elapsed() < Duration::from_millis(11) { return true; }
        self.pintado = Instant::now();
        false
    }
    fn despierta(&self) { crate::reloj::pedir(self.h); }

    fn imagen(&mut self, clave: &str, ruta: impl FnOnce() -> String) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
        if let Some(b) = self.l.imagen_guardada(clave) { return Some(b); }
        // la que acaba de fallar espera su turno; `pedidas` son solo las que vienen de camino
        if self.reintento.get(clave).map(|r| r.1.is_some()).unwrap_or(false) { return None; }
        if self.pedidas.insert(clave.to_string()) { self.pide(Pide::Imagen(clave.to_string(), ruta())); }
        None
    }
    /// Icono de una app: su exe y, si no se puede, el acceso directo. Lo que falla se reintenta.
    fn icono(&mut self, rutas: &[String]) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
        for r in rutas {
            let k = format!("app:{}", r.to_lowercase());
            if let Some(b) = self.imagen(&k, || format!("/api/appicon?v=3&p={}", codificar_url(r))) { return Some(b); }
            if !self.reintento.contains_key(&k) { return None; } // aún en camino: no pedir la siguiente
        }
        None
    }

    fn quiere_oculta(&self) -> bool {
        if fija() { return false; }
        let video = self.d.get("fgFullFront").verdad() && self.d.get("fgFullVideo").verdad();
        let modo = self.d.get("dockAutohideMode").texto();
        let toca = modo == "always" || (modo != "off" && !modo.is_empty() && (self.d.get("fgBig").verdad() || video));
        toca && !self.dentro && self.panel.is_none() && self.arrastre.is_none() && !self.d.get("shellOpen").verdad() && Instant::now() > self.gracia
    }
    fn juego_delante(&self) -> bool {
        !fija() && self.d.get("fgFullFront").verdad() && !self.d.get("fgFullVideo").verdad() && !self.d.get("shellOpen").verdad() && Instant::now() > self.gracia
    }

    fn abrir_panel(&mut self, p: Panel, cx: f32) {
        self.panel = Some((p, cx, 0.0));
        self.fundido.fijar(0.0);
        self.fundido.ir_a(1.0);
        self.globo.ir_a(0.0);
        self.fila_encima = None;
        self.fuera_desde = Instant::now();
        self.despierta();
    }
    fn cerrar_panel(&mut self) { if self.panel.take().is_some() { self.filas.clear(); self.caja_panel = None; self.fila_encima = None; self.previa_en = None; self.l.olvidar(|q| q.starts_with("mini:") || q.starts_with("bot:")); self.reintento.retain(|k, _| !k.starts_with("mini:")); self.despierta(); } }

    fn menu_app(&mut self, clave: &str, cx: f32) {
        let Some(a) = self.apps.iter().find(|a| a.clave == clave).cloned() else { return };
        let mut m = vec![];
        if !a.abrir.is_empty() { m.push(("Nueva ventana".into(), Hace::Accion(accion(&format!("\"a\":\"launch\",\"path\":{}", t(&a.abrir)))), false)); }
        if !a.anclada.is_empty() {
            m.push(("Desanclar de la barra de tareas".into(), Hace::Accion(accion(&format!("\"a\":\"unpin\",\"path\":{}", t(&a.anclada)))), false));
        } else if !a.exe.is_empty() {
            let b = a.exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
            let nom: String = b.chars().next().map(|c| c.to_uppercase().collect::<String>() + &b[c.len_utf8()..]).unwrap_or(a.nombre.clone());
            m.push(("Anclar a la barra de tareas".into(), Hace::Accion(accion(&format!("\"a\":\"pin\",\"path\":{0},\"exe\":{0},\"name\":{1}", t(&a.exe), t(&nom)))), false));
        }
        if let Some(v) = a.vents.iter().find(|v| v.activa).or(a.vents.first()) {
            m.push((String::new(), Hace::Nada, false));
            m.push(("Finalizar tarea".into(), Hace::Accion(accion(&format!("\"a\":\"killwin\",\"hwnd\":{}", v.hwnd))), true));
            m.push(("Cerrar ventana".into(), Hace::CerrarVentana(v.hwnd), false));
        }
        self.abrir_panel(Panel::Menu(m), cx);
    }

    fn bandeja_vista(&self, fijas: bool) -> Vec<Valor> {
        let ocultas = self.d.get("trayHidden");
        self.bandeja.iter().filter(|a| {
            let bn = bn_de(a);
            let fija = contiene(self.d.get("trayPinned"), &bn) || (a.get("src").texto() == "tb" && !contiene(self.d.get("trayUnpinned"), &bn));
            !contiene(ocultas, &bn) && fija == fijas
        }).cloned().collect()
    }
    fn img_bandeja(&mut self, a: &Valor) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
        let vivo = a.get("hasLiveIcon").verdad();
        let rev = if vivo { format!("&r={}", a.get("iconRev").num().unwrap_or(0.0) as i64) } else { String::new() };
        let u = format!("/api/local/trayicon?v=4&id={}&p={}&bn={}&sys={}{rev}", codificar_url(a.get("id").texto()), codificar_url(a.get("exe").texto()), codificar_url(a.get("bn").texto()), codificar_url(a.get("systemTarget").texto()));
        self.imagen(&format!("tray:{u}"), || u.clone())
    }
    fn clic_bandeja(&mut self, id: &str, boton: &str, doble: bool) {
        let Some(a) = self.bandeja.iter().find(|a| a.get("id").texto() == id).cloned() else { return };
        if a.get("systemTarget").texto() == "nega" { println!("barra ajustes"); return; }
        let mut p = POINT::default();
        unsafe { let _ = GetCursorPos(&mut p); }
        let ui = if a.get("native").verdad() { a.get("uiaIndex").num().map(|n| format!(",\"uiaIndex\":{}", n as i64)).unwrap_or_default() } else { String::new() };
        self.acc(&format!("\"a\":\"tray_click\",\"id\":{},\"name\":{},\"exe\":{},\"bn\":{},\"systemTarget\":{},\"native\":{},\"button\":\"{boton}\",\"double\":{doble},\"sx\":{},\"sy\":{}{ui}",
            t(id), t(a.get("name").texto()), t(a.get("exe").texto()), t(a.get("bn").texto()), t(a.get("systemTarget").texto()), a.get("native").verdad(), p.x, p.y));
    }

    fn texto_de(&self, z: &Z) -> String {
        match z {
            Z::Inicio => "Inicio".into(),
            Z::App(c) => self.apps.iter().find(|a| a.clave == *c).map(|a| if a.vents.is_empty() { a.nombre.clone() } else { a.vents.iter().map(|v| v.titulo.as_str()).collect::<Vec<_>>().join("  ·  ") }).unwrap_or_default(),
            Z::Musica | Z::PlayMusica => { let m = self.d.get("media"); let ar = m.get("artist").texto(); format!("{}{}{}", m.get("title").texto(), if ar.is_empty() { "" } else { " · " }, ar) }
            Z::Tempo => { let x = self.d.get("timers").idx(0).get("text").texto(); if x.is_empty() { "Temporizador".into() } else { x.into() } }
            Z::Activ => { let a = self.d.get("activities").idx(0); format!("{} · {}", a.get("title").texto(), a.get("status").texto()) }
            Z::Obs => "OBS en vivo (clic para abrir)".into(),
            Z::Mic => "Micrófono silenciado (clic para activar)".into(),
            Z::Flecha => "Mostrar iconos ocultos".into(),
            Z::Fija(id) => self.bandeja.iter().find(|a| a.get("id").texto() == id).map(|a| { let x = a.get("tip").texto(); if x.is_empty() { a.get("name").texto() } else { x }.to_string() }).unwrap_or_default(),
            Z::Red => match self.d.get("net").texto() { "Ethernet" => "Conectado por cable (LAN)".into(), "Sin red" => "Sin conexión".into(), "" => "Red".into(), x => x.into() },
            Z::Volumen => { let a = self.d.get("audio"); let dn = a.get("deviceName").texto().split('(').next().unwrap_or("").trim().to_string();
                format!("{}{}", if dn.is_empty() { dn } else { dn + " · " }, if a.get("muted").verdad() { "Silenciado".into() } else { format!("{} %", a.get("volume").num().unwrap_or(0.0) as i32) }) }
            Z::Reloj => fecha_larga(),
            Z::Campana => if self.d.get("update").get("available").verdad() { "Nueva versión · pulsa para ver las novedades".into() } else { "Notificaciones".into() },
            Z::Escritorio => "Mostrar el escritorio".into(),
        }
    }

    /// Reparte los elementos en horizontal (medidas del CSS, sin escalar).
    fn maqueta(&mut self) -> (Vec<(Z, f32)>, Vec<(Z, f32)>) {
        let crece = if self.d.get("dockMagnify").bool_o(true) { ((self.d.get("dockMagnifyScale").num().unwrap_or(150.0) - 100.0) / 100.0).max(0.0) as f32 } else { 0.0 };
        let mut izq = vec![(Z::Inicio, 34.0)];
        for a in &self.apps { izq.push((Z::App(a.clave.clone()), 40.0 + 9.6 * crece * self.pesos.get(&a.clave).copied().unwrap_or(0.0))); }
        let mut der = vec![];
        let d = &self.d;
        let fu = fuente_de(d.get("font").texto());
        let m = d.get("media");
        if d.get("dockMedia").bool_o(true) && !m.get("title").texto().is_empty() {
            let tx = if d.get("dockMediaTitle").bool_o(true) { self.l.medir_con(&fu, m.get("title").texto(), 11.5, 500).min(92.0) + 8.0 } else { 0.0 };
            let eq = if d.get("dockMediaStyle").texto() == "onda" { 26.0 } else { 0.0 };
            der.push((Z::Musica, 34.0 + tx + eq));
            der.push((Z::PlayMusica, 32.0));
        }
        if let Some(tm) = d.get("timers").lista().first() { der.push((Z::Tempo, 41.0 + self.l.medir_con(&fu, &reloj(tm.get("at").num().unwrap_or(0.0) - ahora()), 11.5, 600))); }
        if let Some(a) = d.get("activities").lista().first() { der.push((Z::Activ, 33.0 + self.l.medir_con(&fu, nombre_act(a), 11.5, 600).min(150.0))); }
        let o = d.get("obs");
        if o.get("connected").verdad() && (o.get("recording").verdad() || o.get("streaming").verdad()) { der.push((Z::Obs, 33.0 + self.l.medir_con(&fu, &texto_obs(o), 11.5, 600))); }
        if d.get("audio").get("micMuted").verdad() { der.push((Z::Mic, 34.0)); }
        der.push((Z::Flecha, 34.0));
        for a in self.bandeja_vista(true) { der.push((Z::Fija(a.get("id").texto().into()), 34.0)); }
        der.push((Z::Red, 34.0));
        der.push((Z::Volumen, 34.0));
        der.push((Z::Reloj, 16.0 + self.l.medir_con(&fu, &hora(d), 13.0, 600).max(self.l.medir_con(&fu, &fecha(), 11.0, 400)).ceil()));
        der.push((Z::Campana, 34.0));
        der.push((Z::Escritorio, 12.0));
        (izq, der)
    }

    /// Avanza lupa y onda. Devuelve si sigue moviéndose.
    fn avanza(&mut self) -> bool {
        let hora = crate::reloj::ahora();
        let dt = hora.saturating_duration_since(self.ultimo).as_secs_f32().min(0.05);
        self.ultimo = hora;
        let k = |v: f32| 1.0 - (-dt * v).exp();
        let sobre_apps = self.arrastre.is_none() && matches!(self.encima, Some(Z::App(_)));
        let quiere = if sobre_apps { 1.0 } else { 0.0 };
        let mut vivo = false;
        self.mezcla += (quiere - self.mezcla) * k(13.4);
        if (quiere - self.mezcla).abs() < 0.004 { self.mezcla = quiere } else { vivo = true }
        if let (true, Some((x, _))) = (sobre_apps, self.raton) {
            if self.mx < 0.0 || self.mezcla < 0.05 { self.mx = x }
            self.mx += (x - self.mx) * k(24.9);
            if (x - self.mx).abs() > 0.4 { vivo = true }
        }
        let centros: Vec<(String, f32)> = self.zonas.iter().filter_map(|(r, z)| if let Z::App(c) = z { Some((c.clone(), r.cx())) } else { None }).collect();
        for (c, cx) in centros {
            let dist = (self.mx - cx).abs();
            let meta = if dist < 98.0 { self.mezcla * 0.5 * (1.0 + (std::f32::consts::PI * dist / 98.0).cos()) } else { 0.0 };
            let p = self.pesos.entry(c).or_insert(0.0);
            *p += (meta - *p) * k(16.4);
            if (meta - *p).abs() < 0.003 { *p = meta } else { vivo = true }
        }
        let (abierta, encima) = (matches!(self.panel, Some((Panel::Bandeja, ..))), self.encima == Some(Z::Flecha));
        self.giro.ir_a(if abierta { 1.0 } else { 0.0 });
        self.salto.ir_a(if encima && !abierta { 1.0 } else { 0.0 });
        if self.d.get("reduceMotion").verdad() { self.giro.fijar(self.giro.objetivo()); self.salto.fijar(0.0); }
        let fino = [&mut self.oculta, &mut self.fundido, &mut self.globo, &mut self.giro, &mut self.salto].into_iter().fold(false, |v, m| !llega_fino(m) || v);
        let campana = self.campana().is_some();
        let resto = vivo || fino || self.posic.values().any(|m| !m.quieto())
            || (self.oculta.valor() < 0.9 && self.d.get("media").get("playing").verdad() && self.d.get("dockMedia").bool_o(true) && self.d.get("dockMediaStyle").texto() != "portada" && !self.d.get("reduceMotion").verdad());
        self.solo_campana = campana && !resto;
        campana || resto
    }

    fn pinta(&mut self) {
        let campana = self.campana();
        let (izq, der) = self.maqueta();
        let s = self.s();
        let (w_tot, integ) = (self.ancho(), self.integrada());
        let suma = |v: &Vec<(Z, f32)>| v.iter().map(|x| x.1 + 2.0).sum::<f32>();
        let natural = 24.0 + suma(&izq) + 15.0 + suma(&der) - 2.0;
        let (w, pad) = if integ { (w_tot, 14.0) } else { (natural, 12.0) };
        let piso = if self.d.get("dockStyle").texto() == "isla" || self.d.get("dockStyle").texto().is_empty() { 6.0 } else { 0.0 };
        let baja = self.oculta.valor().clamp(0.0, 1.2) * (ALTO + 14.0) * s;
        // origen de la barra en coordenadas de ventana; dentro se dibuja sin escalar
        let ox = if integ { 0.0 } else { ((w_tot - w * s) / 2.0).round() };
        let oy = VENT_H - piso - ALTO * s + baja;
        self.caja = R { x: ox, y: oy, w: w * s, h: ALTO * s };
        let mut zonas = vec![];
        let mut x = pad;
        for (z, zw) in izq { zonas.push((R { x: ox + x * s, y: oy + 5.0 * s, w: zw * s, h: 42.0 * s }, z)); x += zw + 2.0; }
        x += 6.0;
        if integ { x = x.max(w - 14.0 - suma(&der) - 9.0); }
        let sep = ox + x * s;
        x += 1.0 + 6.0 + 2.0;
        for (z, zw) in der { zonas.push((R { x: ox + x * s, y: oy + 5.0 * s, w: zw * s, h: 42.0 * s }, z)); x += zw + 2.0; }
        self.zonas = zonas;

        // imágenes antes de pintar (pedirlas necesita &mut)
        let apps = self.apps.clone();
        let mut iconos = HashMap::new();
        for a in &apps { let b = self.icono(&a.rutas); iconos.insert(a.clave.clone(), b); }
        let fijas = self.bandeja_vista(true);
        let mut im_band = HashMap::new();
        for a in &fijas { let b = self.img_bandeja(a); im_band.insert(a.get("id").texto().to_string(), b); }
        let med = self.d.get("media").clone();
        let arte = if med.get("hasArt").verdad() {
            let k = match med.get("artKey") { Valor::Num(n) => format!("{}", *n as i64), v => v.texto().to_string() };
            self.imagen(&format!("artebarra:{k}"), || format!("/api/art?k={k}"))
        } else { None };
        // los iconos se deslizan a su sitio nuevo al reordenar, abrir o cerrar apps
        for (r, z) in &self.zonas {
            if let Z::App(c) = z {
                let rel = (r.cx() - ox) / s;
                let m = self.posic.entry(c.clone()).or_insert_with(|| Muelle::new(rel, 320.0, 0.9));
                if self.mezcla > 0.001 && self.arrastre.is_none() { m.fijar(rel) } else if (m.objetivo() - rel).abs() > 0.1 { m.ir_a(rel) }
            }
        }
        let vivas: HashSet<&String> = apps.iter().map(|a| &a.clave).collect();
        self.posic.retain(|k, _| vivas.contains(k));
        self.pesos.retain(|k, _| vivas.contains(k));

        // el panel se mide y prepara fuera del fotograma
        let panel = self.prepara_panel();
        let l = &self.l;
        let d = &self.d;
        let claro = d.get("theme").texto() == "blanco";
        let tx = if claro { Color::rgb(0x14, 0x16, 0x1a) } else { BLANCO };
        let velo = if claro { Color::rgba(0, 0, 0, 0.07) } else { Color::rgba(255, 255, 255, 0.09) };
        let suave = tx.alfa(0.62);
        let fu = fuente_de(d.get("font").texto());
        let acento = hex(d.get("accent").texto()).unwrap_or(BLANCO);
        let segundos = ahora();
        l.fotograma(|l| {
            let vis = 1.0 - self.oculta.valor().clamp(0.0, 1.0);
            if vis > 0.01 {
                l.capa(vis);
                self.fondo(l, ox, oy, w, s, integ);
                l.caja(rect(sep, oy + 13.0 * s, 1.0, 26.0 * s), 0.0, tx.alfa(0.13));
                let crece = if d.get("dockMagnify").bool_o(true) { ((d.get("dockMagnifyScale").num().unwrap_or(150.0) - 100.0) / 100.0).max(0.0) as f32 } else { 0.0 };
                let simb = |g: char, r: &R, tam: f32, c: Color| l.simbolo(g, r.d(), tam * s, c);
                for (r, z) in &self.zonas {
                    let enc = self.encima.as_ref() == Some(z) && self.panel_no_tapa();
                    if enc && !matches!(z, Z::App(_) | Z::Musica | Z::PlayMusica | Z::Tempo | Z::Activ | Z::Obs) { l.caja(r.d(), 11.0 * s, velo); }
                    match z {
                        Z::Inicio => {
                            let (c, q) = ((r.cx(), r.y + r.h / 2.0), 7.0 * s);
                            for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 0.0)] {
                                let g = 0.5 * s;
                                l.caja(rect(c.0 + dx * (q + g) + if dx == 0.0 { g } else { 0.0 }, c.1 + dy * (q + g) + if dy == 0.0 { g } else { 0.0 }, q, q), 1.2 * s, tx);
                            }
                        }
                        Z::App(c) => {
                            let Some(a) = apps.iter().find(|a| a.clave == *c) else { continue };
                            let arr = self.arrastre.as_ref().filter(|x| x.clave == *c);
                            let mut cx = ox + self.posic.get(c).map(|m| m.valor()).unwrap_or(0.0) * s;
                            if let (Some(x), Some((rx, _))) = (arr, self.raton) { cx = rx + x.desvio; }
                            let p = self.pesos.get(c).copied().unwrap_or(0.0) * crece;
                            let activa = a.vents.iter().any(|v| v.activa);
                            if activa { l.caja(rect(cx - 20.0 * s, r.y, 40.0 * s, r.h), 11.0 * s, velo); }
                            let puls = matches!(&self.pulsada, Some((Z::App(k), ..)) if k == c) && arr.is_none();
                            let tam = 26.0 * s * (1.0 + p) * if arr.is_some() { 1.08 } else if puls { 0.94 } else { 1.0 };
                            let base = r.y + 34.0 * s - 7.5 * p * s - if arr.is_some() { 6.0 * s } else { 0.0 };
                            let ri = rect(cx - tam / 2.0, base - tam, tam, tam);
                            match iconos.get(c).cloned().flatten() {
                                Some(b) => l.imagen(&b, ri, if arr.is_some() { 0.92 } else { 1.0 }),
                                None => { l.caja(ri, 8.0 * s, Color::rgb(0x2a, 0x2d, 0x33)); l.texto_con(&fu, &inicial(&a.nombre), ri, 13.0 * s, 700, BLANCO, Alinear::Centro); }
                            }
                            if !a.vents.is_empty() { let wi = if activa { 16.0 } else { 6.0 } * s; l.caja(rect(cx - wi / 2.0, r.y + r.h - 5.0 * s, wi, 3.0 * s), 1.5 * s, tx.alfa(if activa { 1.0 } else { 0.55 })); }
                            if a.avisos > 0 && d.get("dockBadges").bool_o(true) {
                                let n = if a.avisos > 99 { "99+".to_string() } else { a.avisos.to_string() };
                                let bw = (l.medir_con(&fu, &n, 9.5 * s, 700) + 8.0 * s).max(15.0 * s);
                                let rb = rect(cx + 17.0 * s - bw, r.y + r.h - 22.0 * s, bw, 15.0 * s);
                                l.caja(rect(rb.left - 2.0 * s, rb.top - 2.0 * s, bw + 4.0 * s, 19.0 * s), 9.5 * s, tema(d.get("theme").texto()).0);
                                l.caja(rb, 7.5 * s, ROJO);
                                l.texto_con(&fu, &n, rb, 9.5 * s, 700, Color::rgb(255, 255, 255), Alinear::Centro);
                            }
                        }
                        Z::Musica => {
                            let sig = self.zonas.iter().find(|q| q.1 == Z::PlayMusica).map(|q| q.0).unwrap_or(*r);
                            let cy = r.y + r.h / 2.0;
                            let est = d.get("dockMediaStyle").texto();
                            let son = med.get("playing").verdad();
                            l.caja(rect(r.x, cy - 16.0 * s, sig.x + sig.w - 4.0 * s - r.x, 32.0 * s), if est == "portada" { 10.0 } else { 16.0 } * s, tx.alfa(0.08));
                            let (ax, rad) = (r.x + 17.0 * s, 13.0 * s);
                            if est == "portada" || est == "onda" {
                                let ra = rect(ax - rad, cy - rad, rad * 2.0, rad * 2.0);
                                match &arte { Some(b) => if let Some(g) = l.forma(ra.left + 6.0 * s, ra.top, |q| redondo(q, ra, 6.0 * s)) { l.capa_forma(&g, 1.0); l.imagen(b, ra, 1.0); l.fin_capa(); }, None => { l.caja(ra, 6.0 * s, tx.alfa(0.1)); l.texto_con(&fu, "♪", ra, 11.0 * s, 400, tx, Alinear::Centro); } }
                            } else {
                                l.circulo(ax, cy, rad, Color::rgb(0x0d, 0x0d, 0x0f));
                                for i in 1..5 { l.borde(rect(ax - rad + i as f32 * 1.4 * s, cy - rad + i as f32 * 1.4 * s, 2.0 * (rad - i as f32 * 1.4 * s), 2.0 * (rad - i as f32 * 1.4 * s)), rad, Color::rgb(0x26, 0x26, 0x2b), 0.7); }
                                let ang = if son { (segundos % 4.5) as f32 / 4.5 * std::f32::consts::TAU } else { 0.6 };
                                for k in [0.0, std::f32::consts::PI] { let a = ang + k; l.linea(ax + a.cos() * 7.0 * s, cy + a.sin() * 7.0 * s, ax + a.cos() * 12.0 * s, cy + a.sin() * 12.0 * s, Color::rgba(255, 255, 255, 0.22), 2.0 * s); }
                                match &arte { Some(b) => l.imagen_redonda(b, ax, cy, 6.0 * s), None => l.circulo(ax, cy, 4.0 * s, Color::rgba(255, 255, 255, 0.35)) }
                            }
                            let mut ini = r.x + 34.0 * s;
                            if est == "onda" {
                                for i in 0..4 { let f = [1.0, 1.25, 0.87, 1.11][i]; let hh = if son { 0.25 + 0.75 * (0.5 - 0.5 * ((segundos as f64 * f + i as f64 * 0.35) * std::f64::consts::TAU).cos()) as f32 } else { 0.3 } * 14.0 * s; l.caja(rect(ini + 4.0 * s + i as f32 * 4.5 * s, cy + 7.0 * s - hh, 2.5 * s, hh), 1.2 * s, acento); }
                                ini += 26.0 * s;
                            }
                            if d.get("dockMediaTitle").bool_o(true) { l.texto_con(&fu, med.get("title").texto(), rect(ini + 2.0 * s, r.y, (r.x + r.w - ini - 4.0 * s).max(1.0), r.h), 11.5 * s, 500, tx, Alinear::Izq); }
                        }
                        Z::PlayMusica => {
                            let c = (r.x + 14.0 * s, r.y + r.h / 2.0);
                            if enc { l.circulo(c.0, c.1, 12.0 * s, tx.alfa(0.15)); }
                            if med.get("playing").verdad() { for dx in [-3.6, 1.2] { l.caja(rect(c.0 + dx * s, c.1 - 4.5 * s, 2.6 * s, 9.0 * s), 0.8 * s, tx); } }
                            else { l.triangulo(&[(c.0 - 3.0 * s, c.1 - 5.0 * s), (c.0 - 3.0 * s, c.1 + 5.0 * s), (c.0 + 5.0 * s, c.1)], tx); }
                        }
                        Z::Tempo | Z::Activ | Z::Obs => {
                            let rp = rect(r.x, r.y + 7.0 * s, r.w - 4.0 * s, 28.0 * s);
                            let (c, txt) = match z {
                                Z::Tempo => (Color::rgb(0xff, 0xc8, 0x57), reloj(d.get("timers").idx(0).get("at").num().unwrap_or(0.0) - segundos)),
                                Z::Obs => (Color::rgb(0xff, 0x94, 0x94), texto_obs(d.get("obs"))),
                                _ => { let n = nombre_act(d.get("activities").idx(0)); (color_act(n), n.to_string()) }
                            };
                            l.caja(rp, 14.0 * s, c.alfa(if enc { 0.24 } else { 0.15 }));
                            let mut xi = r.x + 9.0 * s;
                            if *z == Z::Tempo { l.simbolo('\u{E916}', rect(xi, rp.top, 13.0 * s, 28.0 * s), 13.0 * s, c); xi += 18.0 * s; } else { l.circulo(xi + 3.0 * s, rp.top + 14.0 * s, 3.0 * s, c); xi += 11.0 * s; }
                            l.texto_con(&fu, &txt, rect(xi, rp.top, rp.right - xi - 5.0 * s, 28.0 * s), 11.5 * s, 600, c, Alinear::Izq);
                        }
                        Z::Mic => simb('\u{F781}', r, 17.0, Color::rgb(0xff, 0x6b, 0x6b)),
                        Z::Flecha => { let mut c = r.d(); let dy = -2.5 * s * self.salto.valor(); c.top += dy; c.bottom += dy; l.simbolo_girado('\u{E70E}', c, 13.0 * s, tx.alfa(0.88), 180.0 * self.giro.valor()); }
                        Z::Fija(id) => {
                            let ri = rect((r.cx() - 8.0 * s).round(), (r.y + r.h / 2.0 - 8.0 * s).round(), 16.0 * s, 16.0 * s);
                            let a = fijas.iter().find(|a| a.get("id").texto() == id);
                            dibuja_bandeja(l, &fu, ri, a, im_band.get(id).cloned().flatten(), s);
                        }
                        Z::Red => simb(match d.get("net").texto() { "Ethernet" => '\u{E839}', "Sin red" => '\u{F384}', _ => '\u{E701}' }, r, 16.0, tx.alfa(0.88)),
                        Z::Volumen => { let a = d.get("audio"); let v = a.get("volume").num().unwrap_or(50.0); simb(if a.get("muted").verdad() { '\u{E74F}' } else if v < 1.0 { '\u{E992}' } else if v < 34.0 { '\u{E993}' } else if v < 67.0 { '\u{E994}' } else { '\u{E995}' }, r, 16.0, tx.alfa(0.88)); }
                        Z::Reloj => {
                            l.texto_con(&fu, &hora(d), rect(r.x, r.y + 4.0 * s, r.w, 18.0 * s), 13.0 * s, 600, tx, Alinear::Centro);
                            l.texto_con(&fu, &fecha(), rect(r.x, r.y + 21.0 * s, r.w, 15.0 * s), 11.0 * s, 400, suave, Alinear::Centro);
                        }
                        Z::Campana => {
                            let nueva = d.get("update").get("available").verdad();
                            let (grados, latido) = campana.unwrap_or((0.0, 0.0));
                            let cy = r.y + r.h / 2.0;
                            if nueva { l.halo(r.cx(), cy, 18.0 * s * (0.80 + 0.35 * latido), Color::rgba(110, 155, 255, 0.60 * (0.45 + 0.50 * latido))); }
                            // cuelga de arriba, como una de verdad
                            l.girado(r.cx(), cy - 6.0 * s, grados, || simb('\u{EA8F}', r, 17.0, tx.alfa(if nueva { 1.0 } else { 0.88 })));
                            let n = d.get("notifs").num().unwrap_or(0.0) as i32;
                            if n > 0 || nueva {
                                let q = if n > 0 { n.to_string() } else { "↑".into() };
                                let bw = (l.medir_con(&fu, &q, 10.0 * s, 700) + 8.0 * s).max(16.0 * s);
                                let rb = rect(r.x + r.w - 3.0 * s - bw, r.y + 3.0 * s, bw, 16.0 * s);
                                l.caja(rb, 8.0 * s, if nueva { Color::rgb(79, 134, 255) } else { ROJO });
                                l.texto_con(&fu, &q, rb, 10.0 * s, 700, Color::rgb(255, 255, 255), Alinear::Centro);
                            }
                        }
                        Z::Escritorio => l.caja(rect(r.x + 4.0 * s, r.y + 6.0 * s, 1.0, 30.0 * s), 0.0, tx.alfa(0.18)),
                    }
                }
                l.fin_capa();
            }
            if let Some(f) = panel { let a = self.fundido.valor().clamp(0.0, 1.0); l.capa(a); f(l, 6.0 * (1.0 - a)); l.fin_capa(); }
            let g = self.globo.valor().clamp(0.0, 1.0);
            if g > 0.01 && !self.texto_globo.0.is_empty() {
                let r = self.caja_globo(l, &fu);
                let r = R { y: r.y + 4.0 * (1.0 - g), ..r };
                l.capa(g);
                l.caja(r.d(), 14.0, Color::rgba(16, 16, 18, 0.97));
                l.borde(r.d(), 14.0, Color::rgba(255, 255, 255, 0.12), 1.0);
                l.texto_con(&fu, &self.texto_globo.0, rect(r.x + 13.0, r.y, r.w - 26.0, r.h), 12.0, 500, BLANCO, Alinear::Centro);
                l.fin_capa();
            }
        });
        self.ajusta_region();
    }

    fn panel_no_tapa(&self) -> bool { self.arrastre.is_none() }
    fn caja_globo(&self, l: &Lienzo, fu: &str) -> R {
        let w = (l.medir_con(fu, &self.texto_globo.0, 12.0, 500) + 27.0).min(340.0);
        R { x: (self.texto_globo.1 - w / 2.0).clamp(8.0, (self.ancho() - w - 8.0).max(8.0)), y: self.caja.y - 36.0 - self.alza(), w, h: 28.0 }
    }
    /// Lo que sobresale la lupa por encima de la barra.
    fn alza(&self) -> f32 { if self.d.get("dockMagnify").bool_o(true) { (self.pesos.values().cloned().fold(0.0, f32::max) * 14.0 * self.s()).max(0.0) } else { 0.0 } }

    /// Fondo de la barra: isla, muesca o integrada, con la onda que sigue al ratón.
    fn fondo(&self, l: &Lienzo, ox: f32, oy: f32, w: f32, s: f32, integ: bool) {
        let d = &self.d;
        let (c0, c1, borde) = tema(d.get("theme").texto());
        let lg = d.get("liquidGlass").bool_o(true);
        let op = (d.get("dockOpacity").num().unwrap_or(if lg { d.get("glassOpacity").num().unwrap_or(88.0) } else { 100.0 }) / 100.0).clamp(0.2, 1.0) as f32;
        let alto_onda = d.get("dockWaveHeight").num().unwrap_or(16.0).clamp(0.0, 36.0) as f32 * self.mezcla;
        let radio_onda = d.get("dockWaveRadius").num().unwrap_or(110.0).clamp(40.0, 260.0) as f32;
        let cxl = if self.mx >= 0.0 { self.mx } else { ox + w * s / 2.0 };
        let onda = |px: f32| { let dx = (px - cxl).abs() / s; if dx < radio_onda && alto_onda > 0.05 { alto_onda * s * 0.5 * (1.0 + (std::f32::consts::PI * dx / radio_onda).cos()) } else { 0.0 } };
        let (x0, x1, y0, y1) = (ox + 0.5, ox + w * s - 0.5, oy + 0.5, oy + ALTO * s - 0.5);
        let r = if integ { 0.0 } else { 18.0 * s };
        let muesca = d.get("dockStyle").texto() == "muesca";
        let e = 15.0 * s;
        let arriba = |q: &crate::d2d::Trazo| {
            for i in 0..=12 { let a = i as f32 / 12.0 * std::f32::consts::FRAC_PI_2; let px = x0 + r * (1.0 - a.cos()); q.linea(px, y0 + r * (1.0 - a.sin()) - onda(px)); }
            let n = ((x1 - x0 - 2.0 * r) / 4.0).max(8.0) as i32;
            for i in 0..=n { let px = x0 + r + (x1 - x0 - 2.0 * r) * i as f32 / n as f32; q.linea(px, y0 - onda(px)); }
            for i in 0..=12 { let a = i as f32 / 12.0 * std::f32::consts::FRAC_PI_2; let px = x1 - r + r * a.sin(); q.linea(px, y0 + r * (1.0 - a.cos()) - onda(px)); }
        };
        let g = if muesca {
            l.forma(x0 - e, y1, |q| { q.curva((x0 - e * 0.35, y1), (x0, y1 - e * 0.35), (x0, y1 - e)); arriba(q); q.linea(x1, y1 - e); q.curva((x1, y1 - e * 0.35), (x1 + e * 0.35, y1), (x1 + e, y1)); })
        } else {
            l.forma(x0, y1 - r, |q| { arriba(q); q.linea(x1, y1 - r); if r > 0.0 { q.arco(x1 - r, y1, r, true); q.linea(x0 + r, y1); q.arco(x0, y1 - r, r, true); } else { q.linea(x0, y1); } })
        };
        let Some(g) = g else { return };
        l.rellenar_lineal(&g, x0, y0, x1, y1, &[(0.0, c0.alfa(op)), (1.0, c1.alfa((op - 0.04).max(0.18)))]);
        if lg && d.get("glassMouseGlow").bool_o(true) {
            let gc = hex(d.get("glassColor").texto()).unwrap_or(Color::rgb(255, 255, 255));
            let it = (d.get("glassIntensity").num().unwrap_or(22.0) / 100.0).clamp(0.0, 1.0) as f32;
            let k = 0.25 + 0.75 * self.mezcla;
            l.contorno_radial(&g, cxl, oy + ALTO * s / 2.0, 150.0 * s, &[(0.0, gc.alfa((0.24 + it * 0.65) * k + 0.08 * (1.0 - k))), (0.55, gc.alfa((0.10 + it * 0.25) * k + 0.07 * (1.0 - k))), (1.0, gc.alfa(0.07 + it * 0.14))], 1.15);
        } else { l.contorno(&g, borde, 1.0); }
    }

    /// Mide el panel abierto, apunta sus zonas y devuelve cómo pintarlo.
    #[allow(clippy::type_complexity)]
    fn prepara_panel(&mut self) -> Option<Box<dyn FnOnce(&Lienzo, f32)>> {
        let (p, cx, _) = self.panel.take()?;
        let fu = fuente_de(self.d.get("font").texto());
        let enc = self.fila_encima;
        let techo = self.caja.y.min(VENT_H - ALTO * self.s()) - 10.0;
        let an = self.ancho();
        let coloca = |w: f32, h: f32| R { x: (cx - w / 2.0).clamp(8.0, (an - w - 8.0).max(8.0)), y: (techo - h).max(4.0), w, h };
        let marco = |l: &Lienzo, r: R, rad: f32| { l.caja(r.d(), rad, PANEL); l.borde(r.d(), rad, Color::rgba(255, 255, 255, 0.12), 1.0); };
        let mut filas: Vec<(R, Hace)> = vec![];
        let gris = BLANCO.alfa(0.6);
        let (caja, f): (R, Box<dyn FnOnce(&Lienzo, f32)>) = match &p {
            Panel::Menu(m) => {
                let w = m.iter().map(|x| self.l.medir_con(&fu, &x.0, 12.5, 400) + 36.0).fold(224.0, f32::max);
                let h = m.iter().map(|x| if x.0.is_empty() { 11.0 } else { 35.0 }).sum::<f32>() + 10.0;
                let r = coloca(w, h);
                let mut y = r.y + 6.0;
                let mut lista = vec![];
                for (tx, ha, mal) in m {
                    if tx.is_empty() { lista.push((R { x: r.x + 12.0, y: y + 4.0, w: w - 24.0, h: 1.0 }, String::new(), false, false)); y += 11.0; continue; }
                    let rf = R { x: r.x + 6.0, y, w: w - 12.0, h: 33.0 };
                    lista.push((rf, tx.clone(), *mal, enc == Some(filas.len())));
                    filas.push((rf, ha.clone()));
                    y += 35.0;
                }
                (r, Box::new(move |l, dy| {
                    l.desplazar(0.0, dy);
                    marco(l, r, 15.0);
                    for (rf, tx, mal, e) in lista {
                        if tx.is_empty() { l.caja(rf.d(), 0.0, BLANCO.alfa(0.08)); continue; }
                        if e { l.caja(rf.d(), 9.0, if mal { Color::rgba(255, 95, 95, 0.18) } else { BLANCO.alfa(0.09) }); }
                        l.texto_con(&fu, &tx, rect(rf.x + 11.0, rf.y, rf.w - 16.0, rf.h), 12.5, 400, if mal && e { Color::rgb(0xff, 0x8a, 0x8a) } else { BLANCO }, Alinear::Izq);
                    }
                    l.desplazar(0.0, 0.0);
                }))
            }
            Panel::Previas(c) => {
                let a = self.apps.iter().find(|a| a.clave == *c).cloned().filter(|a| !a.vents.is_empty())?;
                let n = a.vents.len().min(4);
                let hs: Vec<i64> = a.vents.iter().take(4).map(|v| v.hwnd).collect();
                let hay = hs.iter().any(|h| self.botones.get(h).map_or(false, |b| !b.is_empty()));
                // con botones a la vista se mira a menudo: el micro tachado tiene que salir en cuanto cambia
                if self.botones_en.elapsed() > Duration::from_millis(if hay { 150 } else { 700 }) {
                    self.botones_en = Instant::now();
                    self.pide(Pide::Botones(hs.iter().map(|h| h.to_string()).collect::<Vec<_>>().join(",")));
                }
                let mas = if hay { 38.0 } else { 0.0 };
                let pulsado = self.pulsado.filter(|q| q.1.elapsed() < Duration::from_millis(220)).map(|q| q.0);
                let r = coloca(n as f32 * 222.0, 163.0 + mas);
                let ico = self.icono(&a.rutas);
                let turno = (ahora() / 1.5) as i64;
                let mut lista = vec![];
                for (i, v) in a.vents.iter().take(4).enumerate() {
                    let rc = R { x: r.x + 4.0 + i as f32 * 222.0, y: r.y + 2.0, w: 214.0, h: 157.0 + mas };
                    let k = format!("mini:{}:{turno}", v.hwnd);
                    let ya = self.imagen(&k, || format!("/api/local/winthumb?hwnd={}&t={turno}", v.hwnd));
                    let mini = ya.or_else(|| (1..5).find_map(|q| self.l.imagen_guardada(&format!("mini:{}:{}", v.hwnd, turno - q))));
                    let rx = R { x: rc.x + 186.0, y: rc.y + 7.0, w: 20.0, h: 20.0 };
                    let ex = enc == Some(filas.len());
                    filas.push((rx, Hace::CerrarVentana(v.hwnd)));
                    let mut bots = vec![];
                    if mas > 0.0 {
                        let bs = self.botones.get(&v.hwnd).cloned().unwrap_or_default();
                        let nb = bs.len().min(7) as f32;
                        let bw = ((198.0 - 4.0 * (nb - 1.0)) / nb.max(1.0)).min(39.0);
                        let bx = rc.x + (rc.w - nb * bw - (nb - 1.0) * 4.0) / 2.0;
                        for (q, b) in bs.iter().take(7).enumerate() {
                            let rb = R { x: bx + q as f32 * (bw + 4.0), y: rc.y + 153.0, w: bw, h: 30.0 };
                            let im = self.imagen(&format!("bot:{}:{}:{}", v.hwnd, b.id, b.rev), || format!("/api/local/thumbbtns?h={}&id={}&r={}", v.hwnd, b.id, b.rev))
                                .or_else(|| (1..4).find_map(|k| self.l.imagen_guardada(&format!("bot:{}:{}:{}", v.hwnd, b.id, b.rev - k))));
                            let colgar = es_discord(&a.exe) && b.id == 40004;
                            bots.push((rb, !b.off && enc == Some(filas.len()), pulsado == Some(b.id), im, colgar, b.off));
                            filas.push((rb, if b.off { Hace::Nada } else { Hace::Boton(v.hwnd, b.id) }));
                        }
                        // el hueco entre botones no abre la ventana sin querer
                        filas.push((R { x: rc.x, y: rc.y + 149.0, w: rc.w, h: rc.h - 149.0 }, Hace::Nada));
                    }
                    let ec = enc == Some(filas.len());
                    filas.push((rc, Hace::Enfocar(v.hwnd)));
                    lista.push((rc, rx, ex, ec, v.titulo.clone(), mini, bots));
                }
                (r, Box::new(move |l, dy| {
                    l.desplazar(0.0, dy);
                    for (rc, rx, ex, ec, tit, mini, bots) in lista {
                        l.caja(rc.d(), 14.0, if ec || ex { Color::rgba(26, 26, 30, 0.98) } else { Color::rgba(14, 14, 16, 0.97) });
                        l.borde(rc.d(), 14.0, Color::rgba(255, 255, 255, 0.12), 1.0);
                        if let Some(b) = &ico { l.imagen(b, rect(rc.x + 9.0, rc.y + 10.0, 15.0, 15.0), 1.0); }
                        l.texto_con(&fu, &tit, rect(rc.x + 31.0, rc.y + 7.0, 150.0, 20.0), 11.5, 600, BLANCO, Alinear::Izq);
                        if ex { l.caja(rx.d(), 6.0, Color::rgba(255, 95, 95, 0.25)); }
                        l.simbolo('\u{E711}', rx.d(), 10.0, if ex { Color::rgb(0xff, 0x80, 0x80) } else { gris });
                        let ri = rect(rc.x + 8.0, rc.y + 35.0, 198.0, 112.0);
                        l.caja(ri, 9.0, Color::rgb(0x18, 0x18, 0x1b));
                        let hay_mini = mini.is_some();
                        if let Some(b) = mini {
                            let z = unsafe { b.GetSize() };
                            let k = (198.0 / z.width.max(1.0)).min(112.0 / z.height.max(1.0));
                            let (w, h) = (z.width * k, z.height * k);
                            let q = rect(ri.left + (198.0 - w) / 2.0, ri.top + (112.0 - h) / 2.0, w, h);
                            if let Some(g) = l.forma(q.left + 7.0, q.top, |s| redondo(s, q, 7.0)) { l.capa_forma(&g, 1.0); l.imagen(&b, q, 1.0); l.fin_capa(); }
                        }
                        for (rb, e, p, im, colgar, off) in &bots {
                            l.caja(rb.d(), 9.0, match (*colgar, *e || *p) {
                                (true, si) => ROJO.alfa(if si { 1.0 } else { 0.28 }),
                                (false, _) if *p => BLANCO.alfa(0.32),
                                (false, si) => BLANCO.alfa(if si { 0.18 } else { 0.09 }),
                            });
                            if let Some(b) = im { l.imagen(b, rect(rb.x + rb.w / 2.0 - 10.0, rb.y + 5.0, 20.0, 20.0), if *off { 0.35 } else { 1.0 }); }
                        }
                        if hay_mini {} else if let Some(b) = &ico { l.imagen(b, rect(ri.left + 79.0, ri.top + 36.0, 40.0, 40.0), 0.85); }
                    }
                    l.desplazar(0.0, 0.0);
                }))
            }
            Panel::Bandeja => {
                let v = self.bandeja_vista(false);
                let col = v.len().clamp(1, 5);
                let col = if v.is_empty() { 5 } else { col };
                let fil = v.len().div_ceil(col).clamp(1, 8);
                let r = coloca(col as f32 * 40.0 + 12.0, fil as f32 * 40.0 + 12.0);
                let mut lista = vec![];
                for (i, a) in v.iter().take(40).enumerate() {
                    let rc = R { x: r.x + 8.0 + (i % col) as f32 * 40.0, y: r.y + 8.0 + (i / col) as f32 * 40.0, w: 36.0, h: 36.0 };
                    let im = self.img_bandeja(a);
                    lista.push((rc, a.clone(), im, enc == Some(filas.len())));
                    filas.push((rc, Hace::Bandeja(a.get("id").texto().into())));
                }
                (r, Box::new(move |l, dy| {
                    l.desplazar(0.0, dy);
                    marco(l, r, 12.0);
                    if lista.is_empty() { l.texto_con(&fu, "No hay iconos ocultos", r.d(), 11.5, 400, gris, Alinear::Centro); }
                    for (rc, a, im, e) in lista { if e { l.caja(rc.d(), 8.0, BLANCO.alfa(0.09)); } dibuja_bandeja(l, &fu, rect(rc.x + 10.0, rc.y + 10.0, 16.0, 16.0), Some(&a), im, 1.0); }
                    l.desplazar(0.0, 0.0);
                }))
            }
            Panel::Red(v) => {
                let sin = matches!(v.get("online"), Valor::Bool(false));
                let mut t2: Vec<(String, String, bool)> = vec![];
                if sin { t2.push(("Sin conexión a Internet".into(), "Conectado al router, pero sin salida".into(), false)); }
                for a in v.get("adapters").lista().iter().take(3) {
                    let ss = v.get("wifiSsid").texto();
                    let n = match a.get("kind").texto() { "wifi" if !ss.is_empty() => format!("Wi-Fi · {ss}"), "wifi" => "Wi-Fi".into(), "ethernet" => "Ethernet".into(), _ => a.get("name").texto().to_string() };
                    let up = a.get("up").verdad();
                    let ip = a.get("ip").texto();
                    t2.push((n, if !up { "Sin conexión".into() } else if sin { "Conectado, sin Internet".into() } else if ip.is_empty() { "Conectado".into() } else { ip.into() }, up && !sin));
                }
                if t2.is_empty() { t2.push(("Sin adaptadores".into(), "No hay red activa".into(), false)); }
                let r = coloca(270.0, 20.0 + 18.0 + t2.len() as f32 * 54.0 + 72.0);
                let y = r.y + 28.0 + t2.len() as f32 * 54.0;
                let bots = [(R { x: r.x + 12.0, y, w: 120.0, h: 28.0 }, "Wi-Fi", "\"a\":\"open_settings\",\"what\":\"network-wifi\""), (R { x: r.x + 138.0, y, w: 120.0, h: 28.0 }, "Red e Internet", "\"a\":\"open_settings\",\"what\":\"network-status\""), (R { x: r.x + 12.0, y: y + 36.0, w: 246.0, h: 28.0 }, "Abrir panel de Windows", "\"a\":\"win_panel\",\"what\":\"network\"")];
                for b in &bots { filas.push((b.0, Hace::Accion(accion(b.2)))); }
                (r, Box::new(move |l, dy| {
                    l.desplazar(0.0, dy);
                    marco(l, r, 15.0);
                    l.texto_con(&fu, "CONEXIÓN", rect(r.x + 14.0, r.y + 8.0, 200.0, 16.0), 10.5, 600, gris, Alinear::Izq);
                    for (i, (n, q, ok)) in t2.iter().enumerate() {
                        let y = r.y + 28.0 + i as f32 * 54.0;
                        l.caja(rect(r.x + 12.0, y, 246.0, 46.0), 10.0, BLANCO.alfa(0.05));
                        l.circulo(r.x + 26.0, y + 23.0, 4.0, if *ok { acento_o(&n.clone(), Color::rgb(0x3d, 0xdc, 0x97)) } else { BLANCO.alfa(0.25) });
                        l.texto_con(&fu, n, rect(r.x + 40.0, y + 5.0, 212.0, 18.0), 12.0, 700, BLANCO, Alinear::Izq);
                        l.texto_con(&fu, q, rect(r.x + 40.0, y + 23.0, 212.0, 16.0), 11.0, 400, gris, Alinear::Izq);
                    }
                    for (i, b) in bots.iter().enumerate() { l.caja(b.0.d(), 8.0, BLANCO.alfa(if enc == Some(i) { 0.17 } else { 0.09 })); l.texto_con(&fu, b.1, b.0.d(), 11.0, 400, BLANCO, Alinear::Centro); }
                    l.desplazar(0.0, 0.0);
                }))
            }
            Panel::Volumen(v) => {
                let devs: Vec<Valor> = v.get("devices").lista().iter().take(4).cloned().collect();
                let aps: Vec<Valor> = v.get("apps").lista().iter().take(5).cloned().collect();
                let h = 66.0 + if devs.is_empty() { 0.0 } else { 20.0 + devs.len() as f32 * 31.0 } + if aps.is_empty() { 0.0 } else { 20.0 + aps.len() as f32 * 34.0 } + 40.0;
                let r = coloca(310.0, h);
                let ac = hex(self.d.get("accent").texto()).unwrap_or(BLANCO);
                let mut y = r.y + 10.0;
                let mut rot = vec![(y, "VOLUMEN PRINCIPAL")];
                y += 20.0;
                // (botón, deslizador, valor, silenciado, nombre, icono)
                let mut des = vec![];
                let (rb, rs) = (R { x: r.x + 12.0, y, w: 26.0, h: 26.0 }, R { x: r.x + 48.0, y, w: 210.0, h: 26.0 });
                filas.push((rb, Hace::Silenciar(accion("\"a\":\"mute\""))));
                filas.push((rs, Hace::Deslizar(Desliza::General)));
                des.push((rb, rs, v.get("volume").num().unwrap_or(0.0) as f32, v.get("muted").verdad(), String::new(), None));
                y += 36.0;
                let mut lis = vec![];
                if !devs.is_empty() {
                    rot.push((y, "DISPOSITIVO DE SALIDA"));
                    y += 20.0;
                    for q in &devs { let rf = R { x: r.x + 12.0, y, w: 286.0, h: 28.0 }; lis.push((rf, q.get("name").texto().to_string(), q.get("default").verdad(), enc == Some(filas.len()))); filas.push((rf, Hace::Silenciar(accion(&format!("\"a\":\"audio_device\",\"id\":{}", t(q.get("id").texto())))))); y += 31.0; }
                }
                if !aps.is_empty() {
                    rot.push((y, "MEZCLADOR POR APLICACIÓN"));
                    y += 20.0;
                    for q in &aps {
                        let pid = q.get("pid").num().unwrap_or(0.0) as i64;
                        let mu = q.get("muted").verdad();
                        let (rs, rb) = (R { x: r.x + 118.0, y, w: 140.0, h: 26.0 }, R { x: r.x + 272.0, y, w: 26.0, h: 26.0 });
                        filas.push((rb, Hace::Silenciar(accion(&format!("\"a\":\"app_mute\",\"pid\":{pid},\"muted\":{}", !mu)))));
                        filas.push((rs, Hace::Deslizar(Desliza::App(pid))));
                        let exe = q.get("exe").texto();
                        let rutas = self.d.get("windows").lista().iter().find(|w| w.get("exe").texto().eq_ignore_ascii_case(exe)).map_or_else(|| vec![exe.to_string()], rutas_de);
                        let ico = self.icono(&rutas);
                        des.push((rb, rs, q.get("volume").num().unwrap_or(0.0) as f32, mu, q.get("name").texto().to_string(), ico));
                        y += 34.0;
                    }
                }
                let rw = R { x: r.x + 12.0, y: r.y + h - 38.0, w: 286.0, h: 28.0 };
                let ew = enc == Some(filas.len());
                filas.push((rw, Hace::Accion(accion("\"a\":\"win_panel\",\"what\":\"volume\""))));
                (r, Box::new(move |l, dy| {
                    l.desplazar(0.0, dy);
                    marco(l, r, 15.0);
                    for (y, q) in rot { l.texto_con(&fu, q, rect(r.x + 13.0, y, 280.0, 16.0), 10.5, 600, gris, Alinear::Izq); }
                    for (rf, n, on, e) in lis { l.caja(rf.d(), 8.0, if on { Color::rgba(61, 220, 151, 0.16) } else { BLANCO.alfa(if e { 0.1 } else { 0.04 }) }); l.circulo(rf.x + 12.0, rf.y + 14.0, 3.0, if on { ac } else { BLANCO.alfa(0.22) }); l.texto_con(&fu, &n, rect(rf.x + 22.0, rf.y, rf.w - 28.0, rf.h), 11.5, if on { 600 } else { 400 }, BLANCO, Alinear::Izq); }
                    for (rb, rs, val, mu, n, ico) in des {
                        l.caja(rb.d(), 7.0, if mu { Color::rgba(255, 95, 95, 0.16) } else { BLANCO.alfa(0.06) });
                        l.simbolo(if mu { '\u{E74F}' } else { '\u{E767}' }, rb.d(), 13.0, if mu { Color::rgb(0xff, 0x6b, 0x6b) } else { BLANCO });
                        let cy = rs.y + 13.0;
                        let x = rs.x + rs.w * (val / 100.0).clamp(0.0, 1.0);
                        l.caja(rect(rs.x, cy - 2.0, rs.w, 4.0), 2.0, BLANCO.alfa(0.16));
                        l.caja(rect(rs.x, cy - 2.0, x - rs.x, 4.0), 2.0, ac);
                        l.circulo(x, cy, 6.0, Color::rgb(255, 255, 255));
                        if n.is_empty() { l.texto_con(&fu, &format!("{}%", val as i32), rect(rs.x + rs.w, rs.y, 40.0, 26.0), 11.0, 600, gris, Alinear::Der); }
                        else { if let Some(b) = ico { l.imagen(&b, rect(r.x + 12.0, rs.y + 5.0, 16.0, 16.0), 1.0); } l.texto_con(&fu, &n, rect(r.x + 34.0, rs.y, 78.0, 26.0), 11.5, 400, BLANCO, Alinear::Izq); }
                    }
                    l.caja(rw.d(), 8.0, BLANCO.alfa(if ew { 0.18 } else { 0.1 }));
                    l.texto_con(&fu, "Abrir panel de Windows", rw.d(), 11.0, 400, BLANCO, Alinear::Centro);
                    l.desplazar(0.0, 0.0);
                }))
            }
        };
        self.filas = filas;
        self.caja_panel = Some(caja);
        self.panel = Some((p, cx, 0.0));
        Some(f)
    }

    /// La ventana solo recibe el ratón (y solo se ve) donde hay algo pintado.
    fn ajusta_region(&mut self) {
        let e = self.esc;
        let mut v = vec![];
        let q = |r: R| [(r.x * e).floor() as i32, (r.y * e).floor() as i32, ((r.x + r.w) * e).ceil() as i32, ((r.y + r.h) * e).ceil() as i32];
        if self.oculta.valor() < 0.99 {
            let sube = if self.mezcla > 0.001 || self.arrastre.is_some() { 52.0 * self.s() } else { 1.0 };
            v.push(q(R { x: self.caja.x - 17.0 * self.s(), y: self.caja.y - sube, w: self.caja.w + 34.0 * self.s(), h: self.caja.h + sube + 8.0 }));
        }
        if let Some(r) = self.caja_panel { v.push(q(R { x: r.x - 2.0, y: r.y - 2.0, w: r.w + 4.0, h: VENT_H - r.y })); }
        if self.globo.valor() > 0.01 { let fu = fuente_de(self.d.get("font").texto()); let r = self.caja_globo(&self.l, &fu); v.push(q(R { h: r.h + 8.0, ..r })); }
        if v == self.region { return; }
        self.region = v.clone();
        unsafe {
            let rg = CreateRectRgn(0, 0, 0, 0);
            for r in v { let r2 = CreateRectRgn(r[0], r[1], r[2], r[3]); let _ = CombineRgn(Some(rg), Some(rg), Some(r2), RGN_OR); let _ = DeleteObject(r2.into()); }
            let _ = SetWindowRgn(self.h, Some(rg), false);
        }
    }

    fn zona_en(&self, x: f32, y: f32) -> Option<Z> {
        if y < self.caja.y - 4.0 || self.oculta.valor() > 0.6 { return None; }
        self.zonas.iter().find(|(r, _)| x >= r.x - 1.0 && x < r.x + r.w + 1.0).map(|q| q.1.clone())
    }

    fn mueve(&mut self, x: f32, y: f32) {
        self.raton = Some((x, y));
        self.dentro = true;
        if let Some((q, r)) = self.deslizando.clone() { self.desliza(q, r, x, false); return; }
        if self.arrastre.is_some() { self.arrastra(x); self.despierta(); return; }
        if let Some((_, px, py)) = &self.pulsada {
            // si el ratón se aparta antes de la pulsación larga no hay ni arrastre ni clic
            if (x - px).powi(2) + (y - py).powi(2) > 64.0 && !self.cancelado { self.cancelado = true; unsafe { let _ = KillTimer(Some(self.h), T_LARGA); } }
        }
        let en_panel = self.caja_panel.map(|r| r.tiene(x, y)).unwrap_or(false);
        let fila = if en_panel { self.filas.iter().position(|(r, _)| r.tiene(x, y)) } else { None };
        let z = if en_panel { None } else { self.zona_en(x, y) };
        if fila != self.fila_encima { self.fila_encima = fila; }
        if z != self.encima {
            self.encima = z.clone();
            self.previa_en = None;
            let menu = matches!(self.panel, Some((Panel::Menu(_) | Panel::Bandeja | Panel::Red(_) | Panel::Volumen(_), ..)));
            match &z {
                Some(Z::App(c)) if !menu && self.d.get("dockPreviews").bool_o(true) && self.apps.iter().any(|a| a.clave == *c && !a.vents.is_empty()) => {
                    self.globo.ir_a(0.0);
                    let espera = if matches!(self.panel, Some((Panel::Previas(_), ..))) { 60 } else { 180 };
                    self.previa_en = Some(Instant::now() + Duration::from_millis(espera));
                }
                Some(q) if !menu => {
                    if matches!(self.panel, Some((Panel::Previas(_), ..))) { self.cerrar_panel(); }
                    let cx = self.zonas.iter().find(|r| r.1 == *q).map(|r| r.0.cx()).unwrap_or(x);
                    self.texto_globo = (self.texto_de(q), cx);
                    self.globo.ir_a(1.0);
                    if *q == Z::Flecha { self.pide(Pide::Leer("trayapps")); }
                }
                _ => self.globo.ir_a(0.0),
            }
        }
        self.despierta();
    }

    fn arrastra(&mut self, x: f32) {
        let Some(a) = &self.arrastre else { return };
        let (clave, quiero) = (a.clave.clone(), x + a.desvio);
        let paso = 42.0 * self.s();
        let Some(ini) = self.zonas.iter().find_map(|(r, z)| matches!(z, Z::App(_)).then_some(r.x)) else { return };
        let Some(i) = self.apps.iter().position(|a| a.clave == clave) else { return };
        let j = (((quiero - ini) / paso).floor().max(0.0) as usize).min(self.apps.len() - 1);
        if i != j { let a = self.apps.remove(i); self.apps.insert(j, a); if let Some(a) = self.arrastre.as_mut() { a.movido = true; } }
    }
    fn suelta(&mut self) {
        let Some(a) = self.arrastre.take() else { return };
        if a.movido {
            let mut o: Vec<String> = self.apps.iter().map(|a| a.clave.clone()).collect();
            for k in &self.orden { if !o.contains(k) { o.push(k.clone()); } }
            o.truncate(200);
            let js = |v: Vec<String>| format!("[{}]", v.iter().map(|k| t(k)).collect::<Vec<_>>().join(","));
            self.acc(&format!("\"a\":\"dock_order\",\"order\":{}", js(o.clone())));
            self.acc(&format!("\"a\":\"pins_order\",\"order\":{}", js(self.apps.iter().filter(|a| !a.anclada.is_empty()).map(|a| a.anclada.clone()).collect())));
            self.orden = o;
        }
        self.despierta();
    }

    fn desliza(&mut self, q: Desliza, r: R, x: f32, fin: bool) {
        let v = (((x - r.x) / r.w).clamp(0.0, 1.0) * 100.0).round();
        if let Some((Panel::Volumen(m), ..)) = self.panel.as_mut() {
            if let Valor::Objeto(o) = m.as_mut() {
                match &q {
                    Desliza::General => if let Some(p) = o.iter_mut().find(|p| p.0 == "volume") { p.1 = Valor::Num(v as f64); },
                    Desliza::App(pid) => if let Some((_, Valor::Lista(l))) = o.iter_mut().find(|p| p.0 == "apps") {
                        for a in l { if a.get("pid").num() == Some(*pid as f64) { if let Valor::Objeto(c) = a { if let Some(p) = c.iter_mut().find(|p| p.0 == "volume") { p.1 = Valor::Num(v as f64); } } } }
                    },
                }
            }
        }
        if fin || self.vol_enviado.elapsed() > Duration::from_millis(45) {
            self.vol_enviado = Instant::now();
            match q { Desliza::General => self.acc(&format!("\"a\":\"volume\",\"v\":{v}")), Desliza::App(p) => self.acc(&format!("\"a\":\"app_vol\",\"pid\":{p},\"v\":{v}")) }
        }
        self.despierta();
    }

    fn hace(&mut self, h: Hace) {
        match h {
            Hace::Accion(a) => { self.cerrar_panel(); self.pide(Pide::Accion(a)); }
            Hace::Pide(p) => { self.cerrar_panel(); println!("barra {p}"); }
            Hace::Enfocar(w) => { self.cerrar_panel(); self.acc(&format!("\"a\":\"focuswin\",\"hwnd\":{w}")); }
            // la miniatura sigue abierta: así se puede silenciar y volver a hablar sin salir de ahí
            Hace::Boton(w, id) => {
                self.pulsado = Some((id, Instant::now()));
                self.acc(&format!("\"a\":\"thumbbtn\",\"hwnd\":{w},\"id\":{id}"));
                self.despierta();
            }
            Hace::CerrarVentana(w) => { self.cerrar_panel(); self.acc(&format!("\"a\":\"closewin\",\"hwnd\":{w}")); }
            Hace::Bandeja(id) => { self.cerrar_panel(); self.clic_bandeja(&id, "left", false); }
            Hace::Silenciar(a) => { self.pide(Pide::Accion(a)); self.pide(Pide::Leer("audio_mixer")); }
            Hace::Deslizar(_) | Hace::Nada => {}
        }
    }

    fn clic(&mut self, z: Z, doble: bool) {
        let cx = self.zonas.iter().find(|q| q.1 == z).map(|q| q.0.cx()).unwrap_or(0.0);
        let bandeja = matches!(self.panel, Some((Panel::Bandeja, ..)));
        let red = matches!(self.panel, Some((Panel::Red(_), ..)));
        self.cerrar_panel();
        self.globo.ir_a(0.0);
        match z {
            Z::Inicio => if self.d.get("startMenu").texto() == "windows" { self.acc("\"a\":\"key\",\"k\":\"win\"") } else { println!("barra inicio") },
            Z::App(c) => {
                let Some(a) = self.apps.iter().find(|a| a.clave == c).cloned() else { return };
                if a.vents.is_empty() { self.acc(&format!("\"a\":\"launch\",\"path\":{}", t(&a.abrir))); return; }
                let act = a.vents.iter().position(|v| v.activa);
                let (w, mini) = match act { Some(i) if a.vents.len() > 1 => (a.vents[(i + 1) % a.vents.len()].hwnd, false), Some(i) => (a.vents[i].hwnd, true), None => (a.vents[0].hwnd, a.vents.len() == 1 && self.activa_al_pulsar) };
                self.acc(&format!("\"a\":\"focuswin\",\"hwnd\":{w}{}", if a.vents.len() == 1 { format!(",\"minimize\":{}", mini || self.activa_al_pulsar) } else { String::new() }));
            }
            Z::Musica => println!("barra isla music"),
            Z::PlayMusica => self.acc("\"a\":\"media\",\"v\":\"toggle\""),
            Z::Tempo => println!("barra isla remind"),
            Z::Activ | Z::Obs => println!("barra isla activity"),
            Z::Mic => self.acc("\"a\":\"mic\""),
            Z::Flecha => if !bandeja { self.pide(Pide::Leer("trayapps")); self.abrir_panel(Panel::Bandeja, cx); },
            Z::Fija(id) => self.clic_bandeja(&id, "left", doble),
            Z::Red => if !red { self.pide(Pide::Leer("net")); },
            Z::Volumen => self.acc("\"a\":\"win_panel\",\"what\":\"volume\""),
            Z::Reloj => self.acc("\"a\":\"win_panel\",\"what\":\"calendar\""),
            Z::Campana => println!("barra {}", if self.d.get("update").get("available").verdad() { "ajustes update" } else { "isla notifs" }),
            Z::Escritorio => self.acc("\"a\":\"key\",\"k\":\"win+d\""),
        }
    }

    fn derecho(&mut self, x: f32, y: f32) {
        self.globo.ir_a(0.0);
        if let (Some(r), Some((Panel::Bandeja, ..))) = (self.caja_panel, &self.panel) {
            if r.tiene(x, y) { if let Some((_, Hace::Bandeja(id))) = self.filas.iter().find(|f| f.0.tiene(x, y)).cloned() { self.menu_bandeja(&id, x); } return; }
        }
        let z = self.zona_en(x, y);
        self.cerrar_panel();
        let ac = |s: String| Hace::Accion(accion(&s));
        match z {
            Some(Z::App(c)) => { let cx = self.zonas.iter().find(|q| q.1 == Z::App(c.clone())).map(|q| q.0.cx()).unwrap_or(x); self.menu_app(&c, cx) }
            Some(Z::Volumen) => self.pide(Pide::Leer("audio_mixer")),
            Some(Z::Reloj) => {
                let hoy = match self.d.get("clock").texto() { "" => "sistema", q => q }.to_string();
                let m = [("sistema", "Hora del sistema"), ("12", "Formato 12 horas (AM/PM)"), ("24", "Formato 24 horas")].iter()
                    .map(|(v, n)| (format!("{}{n}", if *v == hoy { "✓ " } else { "" }), ac(format!("\"a\":\"set\",\"key\":\"clock\",\"value\":\"{v}\"")), false)).collect();
                self.abrir_panel(Panel::Menu(m), x);
            }
            Some(Z::Flecha) => self.abrir_panel(Panel::Menu(vec![("Bandeja nativa de Windows".into(), ac("\"a\":\"win_tray\"".into()), false), ("Configuración de bandeja…".into(), Hace::Pide("ajustes"), false)]), x),
            Some(Z::Fija(id)) => self.menu_bandeja(&id, x),
            _ => self.abrir_panel(Panel::Menu(vec![("Administrador de tareas".into(), ac("\"a\":\"launch\",\"path\":\"taskmgr.exe\"".into()), false), ("Configuración de la barra de tareas…".into(), Hace::Pide("ajustes"), false), ("Salir de Nega".into(), Hace::Pide("salir"), true)]), x),
        }
    }
    /// Los iconos con menú propio lo abren ellos; el resto, el de Nega (con mayúsculas, siempre el de Nega).
    fn menu_bandeja(&mut self, id: &str, x: f32) {
        let Some(a) = self.bandeja.iter().find(|a| a.get("id").texto() == id).cloned() else { return };
        let may = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let st = a.get("systemTarget").texto();
        if !may && a.get("native").verdad() && st != "nega" && st != "bluetooth" { self.cerrar_panel(); self.clic_bandeja(id, "right", false); return; }
        let bn = bn_de(&a);
        let fija = self.bandeja_vista(true).iter().any(|q| q.get("id").texto() == id);
        let ac = |s: String| Hace::Accion(accion(&s));
        let mut m = vec![(format!("Abrir {}", a.get("name").texto()), Hace::Bandeja(id.into()), false),
            (if fija { "Quitar de la barra" } else { "Poner en la barra" }.into(), ac(format!("\"a\":\"tray_pin\",\"bn\":{},\"pin\":{}", t(&bn), !fija)), false)];
        if bn.ends_with(".exe") && bn != "nega.exe" { m.push(("Cerrar aplicación".into(), ac(format!("\"a\":\"tray_close\",\"bn\":{},\"force\":true", t(&bn))), true)); }
        m.push(("Ocultar de aquí".into(), ac(format!("\"a\":\"tray_hide\",\"bn\":{}", t(&bn))), false));
        m.push((String::new(), Hace::Nada, false));
        m.push(("Configurar bandeja…".into(), Hace::Pide("ajustes"), false));
        self.abrir_panel(Panel::Menu(m), x);
    }

    fn llega(&mut self, q: Llega) {
        match q {
            Llega::Estado(v) => {
                let o: Vec<String> = v.get("dockOrder").lista().iter().map(|x| x.texto().to_string()).collect();
                if self.arrastre.is_none() { self.orden = o; self.apps = lista_apps(&v, &self.orden); }
                let bajo = self.d.get("dockBelow").verdad();
                self.d = *v;
                if !self.d.get("update").get("available").verdad() { self.nueva_desde = None; } else if self.nueva_desde.is_none() { self.nueva_desde = Some(Instant::now()); }
                if !bajo && self.d.get("dockBelow").verdad() { unsafe { let _ = SetWindowPos(self.h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
                if !self.lista { self.lista = true; self.acc("\"a\":\"diag\",\"msg\":\"barra Rust lista\""); println!("barra lista"); }
                self.pulso();
            }
            Llega::Botones(v) => if let Valor::Objeto(l) = *v {
                for (h, b) in &l { if let Ok(h) = h.parse() { self.botones.insert(h, lee_botones(b)); } }
            },
            Llega::Bandeja(v, entera) => { if entera || !matches!(self.panel, Some((Panel::Bandeja, ..))) { self.bandeja = v; } }
            Llega::Panel("net", v) => { let cx = self.cx_de(&Z::Red); self.abrir_panel(Panel::Red(v), cx); }
            Llega::Panel(_, v) => {
                if let Some((Panel::Volumen(q), ..)) = self.panel.as_mut() { *q = v; } else { let cx = self.cx_de(&Z::Volumen); self.abrir_panel(Panel::Volumen(v), cx); }
            }
            Llega::Imagen(k, b) => {
                self.pedidas.remove(&k);
                if self.l.imagen_de_bytes(&k, &b).is_some() { self.reintento.remove(&k); } else { self.l.olvidar(|q| q == k); self.fallo(k); return; }
                // de cada carátula, miniatura o icono vivo solo hace falta el último
                let familia = if k.starts_with("artebarra:") { "artebarra:".to_string() } else if k.starts_with("mini:") { k[..=k.rfind(':').unwrap_or(4)].to_string() } else { k.split("&r=").next().filter(|p| p.len() < k.len()).map(|p| format!("{p}&r=")).unwrap_or_default() };
                if !familia.is_empty() { self.l.olvidar(|q| q.starts_with(&familia) && q != k); }
            }
            Llega::Falta(k) => { self.pedidas.remove(&k); self.fallo(k); }
            Llega::Borde(tapado) => if !tapado { self.gracia = Instant::now() + Duration::from_millis(1500); self.pulso(); },
        }
        self.despierta();
    }
    fn fallo(&mut self, k: String) {
        let n = self.reintento.get(&k).map(|x| x.0).unwrap_or(0) + 1;
        self.reintento.insert(k, (n, Some(Instant::now() + if n < 7 { Duration::from_secs(1 << n) } else { Duration::from_secs(600) })));
        if self.reintento.len() > 200 { self.reintento.clear(); }
    }
    fn cx_de(&self, z: &Z) -> f32 { self.zonas.iter().find(|q| q.1 == *z).map(|q| q.0.cx()).unwrap_or(self.ancho() / 2.0) }

    /// Lo que se mira cada 50 ms: borde de la pantalla, clics fuera, ocultarse, reloj.
    fn pulso(&mut self) {
        let ya = Instant::now();
        if self.visible && self.campana().is_some() { self.despierta(); }
        let mut p = POINT::default();
        unsafe { let _ = GetCursorPos(&mut p); }
        let m = self.mon;
        let en_mon = p.x >= m.left && p.x < m.right && p.y >= m.top && p.y < m.bottom;
        let (lx, ly) = ((p.x - m.left) as f32 / self.esc, VENT_H - (m.bottom - p.y) as f32 / self.esc);
        let en_barra = en_mon && self.visible && self.oculta.objetivo() < 0.5 && ly >= self.caja.y - 6.0 && lx >= self.caja.x - 8.0 && lx <= self.caja.x + self.caja.w + 8.0;
        let en_panel = en_mon && self.caja_panel.map(|r| lx >= r.x - 6.0 && lx <= r.x + r.w + 6.0 && ly >= r.y - 6.0).unwrap_or(false);
        self.dentro = en_barra || en_panel || fija();
        if self.dentro { self.fuera_desde = ya; } else if self.encima.is_some() && self.arrastre.is_none() { self.encima = None; self.raton = None; self.previa_en = None; self.globo.ir_a(0.0); self.despierta(); }
        // paneles: se cierran al pulsar fuera, o solos al apartar el ratón
        let boton = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 };
        if boton && !self.boton_antes && !self.dentro { self.cerrar_panel(); }
        self.boton_antes = boton;
        // archivo arrastrado encima de un icono: a los 300 ms trae su ventana delante para soltarlo allí.
        // Windows crea la ventana «SysDragImage» solo mientras se arrastra algo entre programas.
        let archivo = boton && self.pulsada.is_none() && unsafe { FindWindowW(w!("SysDragImage"), None) }.is_ok();
        let sobre = if archivo && en_barra { match self.zona_en(lx, ly) { Some(Z::App(c)) => Some(c), _ => None } } else { None };
        if archivo { self.arriba_en = ya; } // no taparle la miniatura del archivo
        if self.soltar.as_ref().map(|q| &q.0) != sobre.as_ref() { self.soltar = sobre.map(|c| (c, ya, false)); }
        if let Some((c, desde, false)) = self.soltar.clone() {
            if desde.elapsed() > Duration::from_millis(300) {
                self.soltar = Some((c.clone(), desde, true));
                if let Some(v) = self.apps.iter().find(|a| a.clave == c).and_then(|a| a.vents.iter().find(|v| v.activa).or(a.vents.first())).cloned() {
                    self.cerrar_panel();
                    self.acc(&format!("\"a\":\"focuswin\",\"hwnd\":{},\"notoggle\":true", v.hwnd));
                    self.acc("\"a\":\"raisedrag\"");
                }
            }
        }
        let paciencia = match self.panel { Some((Panel::Previas(_), ..)) => 200, Some((Panel::Menu(_), ..)) => 1500, Some(_) => 6000, None => u128::MAX };
        if self.fuera_desde.elapsed().as_millis() > paciencia && self.deslizando.is_none() { self.cerrar_panel(); }
        if self.previa_en.map(|q| ya >= q).unwrap_or(false) {
            self.previa_en = None;
            if let Some(Z::App(c)) = self.encima.clone() {
                let cx = self.cx_de(&Z::App(c.clone()));
                if let Some((Panel::Previas(q), x, _)) = self.panel.as_mut() { *q = c; *x = cx; self.despierta(); } else { self.abrir_panel(Panel::Previas(c), cx); }
            }
        }
        if matches!(self.panel, Some((Panel::Previas(_), ..))) && self.mini_en.elapsed() > Duration::from_millis(150) { self.mini_en = ya; self.despierta(); }
        if self.pulsado.map_or(false, |q| q.1.elapsed() >= Duration::from_millis(220)) { self.pulsado = None; self.despierta(); }
        // imágenes que fallaron: otra oportunidad cada vez más espaciada
        let mut otra = false;
        for r in self.reintento.values_mut() { if r.1.map(|q| ya >= q).unwrap_or(false) { r.1 = None; otra = true; } }
        if otra { self.despierta(); }
        // ocultarse y salir por el borde
        let juego = self.juego_delante();
        if juego == self.visible && self.lista { self.visible = !juego; unsafe { let _ = ShowWindow(self.h, if juego { SW_HIDE } else { SW_SHOWNOACTIVATE }); } self.region.clear(); self.despierta(); }
        let meta = if self.quiere_oculta() { 1.0 } else { 0.0 };
        if meta != self.oculta.objetivo() { self.oculta.ir_a(meta); self.despierta(); }
        if en_mon && p.y >= m.bottom - 8 && (meta > 0.5 || juego) && self.borde_pedido.elapsed() > Duration::from_millis(250) { self.borde_pedido = ya; self.pide(Pide::Borde); }
        if !self.d.get("dockBelow").verdad() && self.arriba_en.elapsed() > Duration::from_secs(3) && self.visible {
            self.arriba_en = ya;
            unsafe { let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        }
        let tm = self.d.get("timers").lista().first().map(|q| reloj(q.get("at").num().unwrap_or(0.0) - ahora())).unwrap_or_default();
        let min = format!("{}{}{tm}", hora(&self.d), fecha());
        if min != self.minuto { self.minuto = min; self.despierta(); }
    }
}

/// Solo para pruebas (NEGA_BARRA_FIJA=1): no se esconde y acepta un ratón simulado por mensajes.
fn fija() -> bool { static F: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *F.get_or_init(|| std::env::var("NEGA_BARRA_FIJA").is_ok()) }
/// Para valores de 0 a 1: `Muelle::quieto` mide en píxeles y los daría por acabados a medio fundir.
fn llega_fino(m: &mut Muelle) -> bool {
    let o = m.objetivo();
    if (m.valor() - o).abs() > 0.004 || !m.quieto() { return false; }
    m.fijar(o);
    true
}
fn ahora() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }
fn inicial(s: &str) -> String { s.chars().next().unwrap_or('?').to_uppercase().collect() }
fn acento_o(_: &str, c: Color) -> Color { c }
fn nombre_act(a: &Valor) -> &str { let x = a.get("app").texto(); if x.is_empty() { a.get("title").texto() } else { x } }
fn texto_obs(o: &Valor) -> String { if o.get("recording").verdad() { format!("REC {}", o.get("recTime").texto()).trim().to_string() } else { "LIVE".into() } }
fn color_act(n: &str) -> Color {
    let n = n.to_lowercase();
    let es = |v: &[&str]| v.iter().any(|x| n.contains(x));
    if es(&["claude", "anthropic"]) { Color::rgb(0xf0, 0x91, 0x5f) } else if es(&["chatgpt", "openai"]) { Color::rgb(0x19, 0xc3, 0x7d) } else if es(&["antigravity", "gemini"]) { Color::rgb(0x6e, 0xa8, 0xff) }
    else if es(&["visual studio code", "vscode"]) { Color::rgb(0x3f, 0xa7, 0xf5) } else if n.contains("obs") { Color::rgb(0xff, 0x5d, 0x5d) } else { Color::rgb(0x3d, 0xdc, 0x97) }
}
fn fecha_larga() -> String {
    let s = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let d = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];
    let m = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    format!("{}, {} de {} de {}", d[s.wDayOfWeek as usize % 7], s.wDay, m[(s.wMonth as usize + 11) % 12], s.wYear)
}
fn redondo(q: &crate::d2d::Trazo, r: D2D_RECT_F, k: f32) {
    q.linea(r.right - k, r.top); q.arco(r.right, r.top + k, k, true);
    q.linea(r.right, r.bottom - k); q.arco(r.right - k, r.bottom, k, true);
    q.linea(r.left + k, r.bottom); q.arco(r.left, r.bottom - k, k, true);
    q.linea(r.left, r.top + k); q.arco(r.left + k, r.top, k, true);
}
fn dibuja_bandeja(l: &Lienzo, fu: &str, r: D2D_RECT_F, a: Option<&Valor>, im: Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>, s: f32) {
    let Some(a) = a else { return };
    match im {
        Some(b) => l.imagen(&b, r, 1.0),
        None => { l.caja(r, 4.0 * s, Color::rgb(0x2a, 0x2d, 0x33)); l.texto_con(fu, &inicial(a.get("name").texto()), r, 10.0 * s, 700, BLANCO, Alinear::Centro); }
    }
    if a.get("badge").verdad() && !a.get("hasLiveIcon").verdad() { l.circulo(r.right + 2.0 * s, r.top - 1.0 * s, 3.0 * s, Color::rgb(0xff, 0x45, 0x3a)); }
}

unsafe extern "system" fn proc_ventana(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let _turno = (m == WM_FOTOGRAMA).then(|| crate::reloj::Turno::nuevo(h));
    let hecho = B.with(|c| {
        // ShowWindow y SetWindowRgn mandan mensajes que vuelven a entrar aquí: van a DefWindowProc
        let Ok(mut mapa) = c.try_borrow_mut() else { return None };
        let b = mapa.get_mut(&(h.0 as isize))?;
        let (x, y) = (((l.0 & 0xffff) as i16) as f32 / b.esc, (((l.0 >> 16) & 0xffff) as i16) as f32 / b.esc);
        match m {
            WM_FOTOGRAMA => { let vivo = b.avanza(); if b.visible && !b.salta_fotograma() { b.pinta(); } if !(vivo && b.visible) { crate::reloj::parar(h); } }
            WM_TIMER if w.0 == T_PULSO => b.pulso(),
            WM_TIMER if w.0 == T_LARGA => {
                let _ = KillTimer(Some(h), T_LARGA);
                if let (Some((Z::App(k), px, _)), false) = (b.pulsada.clone(), b.cancelado) {
                    let cx = b.cx_de(&Z::App(k.clone()));
                    b.cerrar_panel();
                    b.previa_en = None;
                    b.arrastre = Some(Arrastre { clave: k, desvio: cx - px, movido: false });
                    b.despierta();
                }
            }
            WM_LLEGA => { let q = Box::from_raw(l.0 as *mut Llega); b.llega(*q); }
            WM_ORDEN => { b.pide(Pide::Ya); }
            WM_MOUSEMOVE => b.mueve(x, y),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(h);
                b.cancelado = false;
                if b.caja_panel.map(|r| r.tiene(x, y)).unwrap_or(false) {
                    if let Some((r, Hace::Deslizar(q))) = b.filas.iter().find(|f| f.0.tiene(x, y)).cloned() { b.deslizando = Some((q.clone(), r)); b.desliza(q, r, x, false); }
                } else if let Some(z) = b.zona_en(x, y) {
                    if let Z::App(k) = &z { b.activa_al_pulsar = b.apps.iter().any(|a| a.clave == *k && a.vents.len() == 1 && a.vents[0].activa); SetTimer(Some(h), T_LARGA, 200, None); }
                    b.pulsada = Some((z, x, y));
                    b.despierta();
                }
            }
            WM_LBUTTONUP => {
                let _ = KillTimer(Some(h), T_LARGA);
                let _ = ReleaseCapture();
                let puls = b.pulsada.take();
                if let Some((q, r)) = b.deslizando.take() { b.desliza(q, r, x, true); }
                else if b.arrastre.is_some() { b.suelta(); }
                else if b.caja_panel.map(|r| r.tiene(x, y)).unwrap_or(false) { if let Some((_, a)) = b.filas.iter().find(|f| f.0.tiene(x, y)).cloned() { b.hace(a); } }
                else if let (Some((z, ..)), false) = (puls, b.cancelado) { if b.zona_en(x, y).as_ref() == Some(&z) { b.clic(z, false); } }
                b.despierta();
            }
            WM_CAPTURECHANGED => { if b.arrastre.is_some() { b.suelta(); } b.deslizando = None; b.pulsada = None; }
            WM_RBUTTONUP => b.derecho(x, y),
            WM_MBUTTONUP => match b.zona_en(x, y) {
                Some(Z::App(k)) => if let Some(a) = b.apps.iter().find(|a| a.clave == k).cloned() { b.cerrar_panel(); b.acc(&format!("\"a\":\"launch\",\"path\":{}", t(&a.abrir))); },
                Some(Z::Volumen) => b.acc("\"a\":\"mute\""),
                _ => {}
            },
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: ((l.0 >> 16) & 0xffff) as i16 as i32 };
                let _ = ScreenToClient(h, &mut p);
                if b.zona_en(p.x as f32 / b.esc, p.y as f32 / b.esc) == Some(Z::Volumen) {
                    let v = b.d.get("audio").get("volume").num().unwrap_or(0.0) + if ((w.0 >> 16) as i16) > 0 { 4.0 } else { -4.0 };
                    let v = v.clamp(0.0, 100.0).round();
                    if let Valor::Objeto(o) = &mut b.d { if let Some((_, Valor::Objeto(a))) = o.iter_mut().find(|p| p.0 == "audio") { if let Some(p) = a.iter_mut().find(|p| p.0 == "volume") { p.1 = Valor::Num(v); } } }
                    b.acc(&format!("\"a\":\"volume\",\"v\":{v}"));
                    b.texto_globo.0 = b.texto_de(&Z::Volumen);
                    b.despierta();
                }
            }
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            _ => return None,
        }
        Some(LRESULT(0))
    });
    hecho.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}

/// Hilo de datos de una barra: sondea, manda acciones y baja imágenes.
fn datos(puerto: u16, hh: isize, rx: mpsc::Receiver<Pide>, mx: i32, my: i32) {
    let puerto = if puerto == 0 { 8765 } else { puerto };
    let manda = |q: Llega| unsafe {
        let p = Box::into_raw(Box::new(q));
        if PostMessageW(Some(HWND(hh as *mut _)), WM_LLEGA, WPARAM(0), LPARAM(p as isize)).is_err() { drop(Box::from_raw(p)); return false; }
        true
    };
    let mut ses = None;
    let (mut antes, mut bandeja_antes) = (String::new(), String::new());
    let mut toca = Instant::now();
    let mut toca_bandeja = Instant::now();
    loop {
        let espera = toca.saturating_duration_since(Instant::now());
        match rx.recv_timeout(espera) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(_) => {}
            Ok(q) => {
                if ses.is_none() { ses = crate::http::Sesion::nueva(puerto); }
                let Some(s) = ses.as_mut() else { continue };
                match q {
                    Pide::Accion(a) => { s.post("/api/local/action", "Content-Type: application/json\r\n", a.as_bytes()); toca = toca.min(Instant::now() + Duration::from_millis(150)); toca_bandeja = toca; }
                    Pide::Leer("trayapps") => { let (c, t) = s.get("/api/local/trayapps"); if c == 200 { manda(Llega::Bandeja(json::leer(&t).lista().to_vec(), true)); } }
                    Pide::Leer(que) => { let (c, t) = s.get(&format!("/api/local/{que}")); if c == 200 { manda(Llega::Panel(que, Box::new(json::leer(&t)))); } }
                    Pide::Botones(h) => { let (c, t) = s.get(&format!("/api/local/thumbbtns?h={h}")); if c == 200 { manda(Llega::Botones(Box::new(json::leer(&t)))); } }
                    Pide::Borde => { let (c, t) = s.get("/api/local/dock_edge"); manda(Llega::Borde(c == 200 && json::leer(&t).get("block").verdad())); }
                    Pide::Imagen(k, u) => { let (c, b) = s.get_bytes(&u); manda(if c == 200 && !b.is_empty() { Llega::Imagen(k, b) } else { Llega::Falta(k) }); }
                    Pide::Ya => toca = Instant::now(),
                }
                continue;
            }
        }
        if ses.is_none() { ses = crate::http::Sesion::nueva(puerto); }
        if let Some(s) = ses.as_mut() {
            let (c, tx) = s.get(&format!("/api/local/dock?mx={mx}&my={my}"));
            if c == 200 { if tx != antes { antes = tx; let v = json::leer(&antes); crate::tecla::poner(v.get("startMenu").texto()); if !manda(Llega::Estado(Box::new(v))) { return; } } }
            else { ses = None; }
        }
        if Instant::now() >= toca_bandeja {
            toca_bandeja = Instant::now() + Duration::from_secs(4);
            if let Some(s) = ses.as_mut() { let (c, tx) = s.get("/api/local/trayapps?light=1"); if c == 200 && tx != bandeja_antes { bandeja_antes = tx; manda(Llega::Bandeja(json::leer(&bandeja_antes).lista().to_vec(), false)); } }
        }
        toca = Instant::now() + Duration::from_millis(1500);
    }
}

#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(min: u32, max: u32, modulo: isize, f: unsafe extern "system" fn(isize, u32, isize, i32, i32, u32, u32), pid: u32, tid: u32, banderas: u32) -> isize;
}
/// Cambió la ventana de delante: las barras se enteran al momento, sin esperar al sondeo.
unsafe extern "system" fn otra_delante(_: isize, _: u32, _: isize, _: i32, _: i32, _: u32, _: u32) { avisa(); }
fn avisa() { for h in VENTANAS.lock().unwrap().iter() { unsafe { let _ = PostMessageW(Some(HWND(*h as *mut _)), WM_ORDEN, WPARAM(0), LPARAM(0)); } } }

/// «crear [todas]», «quitar», «ya».
static ORDENES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MAESTRA: Mutex<isize> = Mutex::new(0);
pub fn orden(q: &str) {
    ORDENES.lock().unwrap().push(q.to_string());
    let h = *MAESTRA.lock().unwrap();
    if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as *mut _)), WM_ORDEN, WPARAM(0), LPARAM(0)); } }
}

unsafe extern "system" fn proc_maestra(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ORDEN => {
            for q in std::mem::take(&mut *ORDENES.lock().unwrap()) {
                match q.split_whitespace().next().unwrap_or("") {
                    "crear" => { TODAS.store(!q.contains("una"), Ordering::Relaxed); rehacer(true); }
                    "quitar" => rehacer(false),
                    _ => avisa(),
                }
            }
            LRESULT(0)
        }
        // monitor nuevo, otra resolución u otra escala: se espera a que Windows termine
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => { if ACTIVA.load(Ordering::Relaxed) { SetTimer(Some(h), 9, 700, None); } LRESULT(0) }
        WM_TIMER => {
            let _ = KillTimer(Some(h), 9);
            let f = firma();
            if ACTIVA.load(Ordering::Relaxed) && *FIRMA.lock().unwrap() != f { rehacer(true); }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}
static TODAS: AtomicBool = AtomicBool::new(true);
static PUERTO: Mutex<u16> = Mutex::new(0);
static FIRMA: Mutex<String> = Mutex::new(String::new());
fn firma() -> String { crate::win::monitores().iter().map(|m| format!("{},{},{},{},{};", m.x, m.y, m.w, m.h, escala_en(m.x + 1, m.y + 1))).collect() }

/// Prepara la barra en el hilo de ventanas; no se ve hasta la orden «crear».
pub fn crear(puerto: u16) {
    *PUERTO.lock().unwrap() = puerto;
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_ventana), hInstance: inst, lpszClassName: w!("NegaBarra"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_maestra), hInstance: inst, lpszClassName: w!("NegaBarraMaestra"), ..Default::default() });
        if let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("NegaBarraMaestra"), w!("Nega · barra (control)"), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst), None) { *MAESTRA.lock().unwrap() = h.0 as isize; }
        SetWinEventHook(3, 3, 0, otra_delante, 0, 0, 2 /* sin mi propio proceso */);
    }
    orden("ya");
}

fn rehacer(poner: bool) {
    ACTIVA.store(poner, Ordering::Relaxed);
    let viejas: Vec<isize> = std::mem::take(&mut *VENTANAS.lock().unwrap());
    for h in viejas { let b = B.with(|c| c.borrow_mut().remove(&h)); drop(b); unsafe { let _ = DestroyWindow(HWND(h as *mut _)); } }
    if !poner { return; }
    *FIRMA.lock().unwrap() = firma();
    let puerto = *PUERTO.lock().unwrap();
    for m in crate::win::monitores() {
        if !m.primario && !TODAS.load(Ordering::Relaxed) { continue; }
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            let esc = escala_en(m.x + 1, m.y + 1);
            let sube: i32 = std::env::var("NEGA_BARRA_SUBE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            let alto = (VENT_H * esc).round() as i32;
            let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, w!("NegaBarra"), w!("Nega · barra"), WS_POPUP, m.x, m.y + m.h - alto - sube, m.w, alto, None, None, Some(inst), None) else { println!("barra fallo"); return };
            let l = match Lienzo::nuevo(h, m.w as u32, alto as u32) { Ok(l) => l, Err(e) => { eprintln!("barra: sin Direct2D ({e})"); let _ = DestroyWindow(h); println!("barra fallo"); return; } };
            l.escala.set(esc);
            crate::ui::proteger_ventana(h);
            let (tx, rx) = mpsc::channel();
            let ya = Instant::now();
            let hh = h.0 as isize;
            let b = Barra { h, l, esc, mon: RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h - sube }, tx, d: Valor::Nulo, apps: vec![], orden: vec![], bandeja: vec![], pedidas: HashSet::new(), reintento: HashMap::new(),
                zonas: vec![], caja: R { x: 0.0, y: VENT_H, w: 0.0, h: 0.0 }, filas: vec![], panel: None, caja_panel: None, encima: None, fila_encima: None, raton: None, dentro: false, fuera_desde: ya,
                nueva_desde: None, solo_campana: false, pintado: ya,
                pesos: HashMap::new(), posic: HashMap::new(), mezcla: 0.0, mx: -1.0, ultimo: ya, oculta: Muelle::new(1.0, 300.0, 1.0), fundido: Muelle::new(0.0, 420.0, 1.0), globo: Muelle::new(0.0, 420.0, 1.0), giro: Muelle::new(0.0, 230.0, 0.62), salto: Muelle::new(0.0, 420.0, 0.5), texto_globo: (String::new(), 0.0), previa_en: None,
                gracia: ya, borde_pedido: ya, visible: false, region: vec![], pulsada: None, activa_al_pulsar: false, cancelado: false, arrastre: None, deslizando: None, vol_enviado: ya, boton_antes: false, minuto: String::new(), arriba_en: ya, mini_en: ya, botones: HashMap::new(), botones_en: ya - Duration::from_secs(9), pulsado: None, lista: false, soltar: None };
            B.with(|c| c.borrow_mut().insert(hh, b));
            VENTANAS.lock().unwrap().push(hh);
            let _ = SetWindowRgn(h, Some(CreateRectRgn(0, 0, 0, 0)), false);
            SetTimer(Some(h), T_PULSO, 50, None);
            let (cx, cy) = (m.x + m.w / 2, m.y + m.h / 2);
            std::thread::spawn(move || datos(puerto, hh, rx, cx, cy));
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    const D: &str = r#"{"pins":[{"name":"Discord","path":"C:\\d\\Discord.lnk","exe":"C:\\d\\app-2\\Discord.exe","was":"C:\\d\\app-1\\Discord.exe"},{"name":"Brave","path":"C:\\b.lnk","exe":"C:\\b\\brave.exe"}],
      "windows":[{"hwnd":1,"title":"Alex - Discord","exe":"C:\\d\\app-3\\Discord.exe","active":true},{"hwnd":2,"title":"Uno","exe":"C:\\n\\notas.exe"},{"hwnd":3,"title":"Dos","exe":"C:\\n\\notas.exe"}],"appCounts":{"Discord":3}}"#;
    #[test]
    fn la_campanita_tintinea_y_luego_descansa() {
        assert_eq!(tintineo(0.5).unwrap().0, 0.0);
        assert!((tintineo(2.6 * 0.68).unwrap().0 + 14.0).abs() < 0.1 && (tintineo(2.6 * 0.74).unwrap().0 - 11.0).abs() < 0.1);
        assert!(tintineo(119.6 + 2.6 * 0.68).unwrap().0 < -13.0 && tintineo(119.6 + 5.0).is_none() && tintineo(119.6 + 13.1).is_some());
        // sin saltos de un fotograma al siguiente, tampoco al cambiar de ritmo
        let v: Vec<(f32, f32)> = (0..18000).filter_map(|k| tintineo(k as f32 / 144.0)).collect();
        assert!(v.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 3.0 && (w[0].1 - w[1].1).abs() < 0.15));
    }

    #[test]
    fn junta_ventanas_con_su_anclado() {
        let a = lista_apps(&json::leer(D), &[]);
        assert_eq!(a.len(), 3);
        assert_eq!((a[0].vents.len(), a[0].avisos), (1, 3)); // aunque la versión de la carpeta no coincida
        assert_eq!((a[2].clave.as_str(), a[2].vents.len()), ("U:notas.exe", 2));
    }
    #[test]
    fn solo_discord_lleva_botones_de_llamada() {
        assert!(es_discord("C:\\d\\app-3\\Discord.exe") && es_discord("C:\\d\\DiscordPTB.exe"));
        assert!(!es_discord("C:\\x\\2S2H Discord Presence.exe") && !es_discord(""));
    }
    #[test]
    fn un_fundido_acaba_del_todo() {
        let mut m = Muelle::new(0.0, 420.0, 1.0);
        m.ir_a(1.0);
        assert!(!llega_fino(&mut m));
        std::thread::sleep(Duration::from_millis(500));
        assert!(llega_fino(&mut m) && m.valor() == 1.0);
    }
    #[test]
    fn respeta_el_orden_guardado() {
        let o = ["U:notas.exe", "P:C:\\b.lnk", "P:C:\\d\\app-1\\Discord.exe"].map(String::from);
        let a = lista_apps(&json::leer(D), &o);
        assert_eq!(a.iter().map(|x| x.nombre.as_str()).collect::<Vec<_>>(), ["Uno", "Brave", "Discord"]);
    }
}

//! Menú de Inicio de Nega, pintado con Direct2D sobre el cristal de Windows 11.
//!
//! Mismo protocolo que `menu::vivo` (órdenes por stdin: alternar/mostrar/ocultar/recargar/cerrar,
//! «agente» por stdout), así que Electron lo usa sin cambios. Lo nuevo es el aspecto: acrílico y
//! esquinas del sistema, texto y bordes suaves, iconos escalados con buena calidad y animaciones
//! (aparece subiendo y fundiéndose, el resaltado entra y sale suave, la lista se desplaza suave).

use std::cell::RefCell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::d2d::{rect, Alinear, Color, Lienzo};
use crate::menu::{self, ACCENT, AVATAR_REAL, APPS_REAL, PINNED_REAL, PUERTO_REAL, RECENT_REAL, THEME, USUARIO_REAL};

type App = (String, String, String); // (nombre, id, icono)

const ANCHO: f32 = 660.0;
const ALTO: f32 = 700.0;
const ARRIBA_LISTA: f32 = 92.0;
const ALTO_PIE: f32 = 68.0;
const FILA: f32 = 40.0;
const DOBLE_CLIC_MS: u64 = 450;
const WM_APP_ORDEN: u32 = WM_APP + 1;
const WM_APP_REPINTAR: u32 = WM_APP + 2;
use crate::reloj::WM_FOTOGRAMA;

#[derive(Clone, Copy, PartialEq)]
enum Vista { Inicio, Todas }

#[derive(Clone, PartialEq)]
enum Zona { App(usize), Boton(&'static str) }

struct Estado {
    lienzo: Option<Lienzo>,
    vista: Vista,
    busqueda: String,
    sel: usize,
    teclado: bool,
    scroll: f32,
    scroll_obj: f32,
    contenido: f32,
    planas: Vec<App>,
    zonas: Vec<(D2D_RECT_F, Zona)>,
    raton: Option<(f32, f32)>,
    brillo: Vec<(Zona, f32)>, // resaltados que se encienden/apagan suaves
    apagado_abierto: bool,
    foco_busca: bool, // se ha pulsado el buscador: borde de color y cursor, para que no parezca colgado
    // animación de apertura/cierre
    abierto_en: Option<Instant>,
    avance: Option<Instant>,
    cerrando_desde: Option<Instant>,
    y_final: i32,
    x_final: i32,
    visible: bool,
}

thread_local! {
    static E: RefCell<Estado> = RefCell::new(Estado {
        lienzo: None, vista: Vista::Inicio, busqueda: String::new(), sel: 0, teclado: false,
        scroll: 0.0, scroll_obj: 0.0, contenido: 0.0, planas: vec![], zonas: vec![], raton: None,
        brillo: vec![], apagado_abierto: false, foco_busca: false, abierto_en: None, avance: None, cerrando_desde: None,
        y_final: 0, x_final: 0, visible: false,
    });
}
static ORDENES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static OCULTO_EN: Mutex<Option<Instant>> = Mutex::new(None);
static MOSTRADO_EN: Mutex<Option<Instant>> = Mutex::new(None);
static HWND_MENU: Mutex<isize> = Mutex::new(0);
static GANCHO: Mutex<isize> = Mutex::new(0);
/// Escala del monitor donde está abierto el menú (bits de un f32), para pasar el ratón a píxeles lógicos.
static ESCALA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);
fn escala() -> f32 { f32::from_bits(ESCALA.load(std::sync::atomic::Ordering::Relaxed)) }

/// Escala del monitor que contiene el punto (en píxeles reales): 1.0, 1.25, 1.5…
fn escala_en(x: i32, y: i32) -> f32 {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 48 { dx as f32 / 96.0 } else { 1.0 }
    }
}

// ---------- aspecto ----------

struct Paleta { tinte: Color, borde: Color, campo: Color, campo_borde: Color, texto: Color, texto2: Color, tenue: Color, hover: Color, sel: Color, linea: Color, menu: Color, acento: Color }

fn hex(h: &str) -> Option<(u8, u8, u8)> {
    let h = h.trim().trim_start_matches('#');
    if h.len() != 6 { return None; }
    Some((u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?))
}

fn tinte_oscuro() -> f32 { std::env::var("NEGA_MENU_TINTE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0) }

fn paleta() -> Paleta {
    let claro = *THEME.lock().unwrap() == "blanco";
    let (ar, ag, ab) = hex(&ACCENT.lock().unwrap()).unwrap_or((96, 165, 250));
    let acento = Color::rgb(ar, ag, ab);
    if claro {
        Paleta {
            tinte: Color::rgba(243, 245, 249, 0.0), borde: Color::rgba(0, 0, 0, 0.10), campo: Color::rgba(255, 255, 255, 0.85),
            campo_borde: Color::rgba(0, 0, 0, 0.08), texto: Color::rgb(20, 22, 28), texto2: Color::rgb(36, 40, 48),
            tenue: Color::rgb(96, 102, 114), hover: Color::rgba(0, 0, 0, 0.05), sel: acento.alfa(0.20),
            linea: Color::rgba(0, 0, 0, 0.08), menu: Color::rgba(250, 251, 253, 0.98), acento,
        }
    } else {
        Paleta {
            tinte: Color::rgba(22, 24, 30, tinte_oscuro()), borde: Color::rgba(255, 255, 255, 0.09), campo: Color::rgba(255, 255, 255, 0.06),
            campo_borde: Color::rgba(255, 255, 255, 0.08), texto: Color::rgb(242, 244, 248), texto2: Color::rgb(222, 226, 233),
            tenue: Color::rgb(150, 157, 170), hover: Color::rgba(255, 255, 255, 0.07), sel: acento.alfa(0.22),
            linea: Color::rgba(255, 255, 255, 0.07), menu: Color::rgba(36, 39, 47, 0.98), acento,
        }
    }
}

fn color_letra(nombre: &str) -> Color { let (r, g, b) = menu::color_de_pub(nombre); Color::rgb(r, g, b) }

// ---------- animación ----------

fn sale(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) } // ease-out cúbica
/// Milisegundos desde un momento hasta el fotograma que se pinta.
trait Desde { fn desde_fotograma(&self) -> f32; }
impl Desde for Instant { fn desde_fotograma(&self) -> f32 { crate::reloj::ahora().saturating_duration_since(*self).as_secs_f32() * 1000.0 } }

const ABRIR_MS: f32 = 220.0;
const CERRAR_MS: f32 = 120.0;
/// La ventana se quita aquí, con el contenido casi fundido: el cristal lo pinta Windows y no se funde,
/// así que esperar hasta el final dejaba a la vista un panel vacío.
const QUITAR_MS: f32 = 60.0;

/// Progreso de la animación de apertura (0..1) teniendo en cuenta el cierre.
fn presencia(e: &Estado) -> f32 {
    if let Some(c) = e.cerrando_desde { return 1.0 - sale(c.desde_fotograma() / CERRAR_MS); }
    match e.abierto_en { 
        // no empieza en cero: el cristal sale entero desde el primer fotograma y se vería vacío
        Some(a) => 0.45 + 0.55 * sale(a.desde_fotograma() / ABRIR_MS), None => 1.0 }
}

fn animando(e: &Estado) -> bool {
    let abre = e.abierto_en.map(|a| a.desde_fotograma() < ABRIR_MS).unwrap_or(false);
    let cierra = e.cerrando_desde.is_some();
    let desliza = (e.scroll - e.scroll_obj).abs() > 0.5;
    let brillos = e.brillo.iter().any(|(z, v)| { let obj = if objetivo_brillo(e, z) { 1.0 } else { 0.0 }; (v - obj).abs() > 0.01 })
        || e.zonas.iter().any(|(_, z)| objetivo_brillo(e, z) && brillo_de(e, z) < 0.99);
    abre || cierra || desliza || brillos
}

fn objetivo_brillo(e: &Estado, z: &Zona) -> bool {
    if let Some((x, y)) = e.raton {
        if e.zonas.iter().any(|(r, zz)| zz == z && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) { return true; }
    }
    if let Zona::App(i) = z { return e.teclado && e.sel == *i; }
    false
}

fn brillo_de(e: &Estado, z: &Zona) -> f32 { e.brillo.iter().find(|(zz, _)| zz == z).map(|(_, v)| *v).unwrap_or(0.0) }

/// Avanza los resaltados y el desplazamiento un fotograma (~16 ms).
fn avanzar(e: &mut Estado) {
    // por tiempo y no por fotograma: igual de rápido a 60 que a 144 Hz (los valores eran por cada 15,6 ms)
    let hora = crate::reloj::ahora();
    let pasos = e.avance.map_or(1.0, |u| hora.saturating_duration_since(u).as_secs_f32() / 0.0156).clamp(0.0, 3.0);
    e.avance = Some(hora);
    let k = |v: f32| 1.0 - (1.0 - v).powf(pasos);
    e.scroll += (e.scroll_obj - e.scroll) * k(0.28);
    if (e.scroll - e.scroll_obj).abs() < 0.5 { e.scroll = e.scroll_obj; }
    let objetivos: Vec<(Zona, bool)> = e.zonas.iter().map(|(_, z)| (z.clone(), objetivo_brillo(e, z))).collect();
    for (z, on) in objetivos {
        if !e.brillo.iter().any(|(zz, _)| *zz == z) && on { e.brillo.push((z.clone(), 0.0)); }
        if let Some(b) = e.brillo.iter_mut().find(|(zz, _)| *zz == z) {
            let obj = if on { 1.0 } else { 0.0 };
            b.1 += (obj - b.1) * k(if on { 0.45 } else { 0.25 });
            if (b.1 - obj).abs() < 0.02 { b.1 = obj; }
        }
    }
    e.brillo.retain(|(_, v)| *v > 0.0);
}

// ---------- contenido ----------

fn letra_de(nombre: &str) -> String {
    let c = nombre.chars().next().unwrap_or('#').to_uppercase().next().unwrap_or('#');
    let base = match c { 'Á' | 'À' | 'Ä' | 'Â' => 'A', 'É' | 'È' | 'Ë' | 'Ê' => 'E', 'Í' | 'Ì' | 'Ï' | 'Î' => 'I', 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O', 'Ú' | 'Ù' | 'Ü' | 'Û' => 'U', o => o };
    if base.is_ascii_alphabetic() || base == 'Ñ' { base.to_string() } else { "#".to_string() }
}

fn coincidencias(q: &str) -> Vec<App> {
    let q = q.to_lowercase();
    let mut v: Vec<App> = APPS_REAL.lock().unwrap().iter().filter(|a| a.0.to_lowercase().contains(&q)).cloned().collect();
    v.sort_by_key(|a| if a.0.to_lowercase().starts_with(&q) { 0 } else { 1 });
    v.truncate(40);
    v
}

fn icono(l: &Lienzo, a: &App, x: f32, y: f32, tam: f32, op: f32) {
    let ruta = a.2.clone();
    if let Some(b) = l.icono(&a.2, || menu::icono_de_pub(&ruta)) {
        l.imagen(&b, rect(x, y, tam, tam), op);
    } else {
        l.caja(rect(x, y, tam, tam), tam * 0.28, color_letra(&a.0).alfa(op));
        let ini = a.0.chars().next().unwrap_or('?').to_uppercase().to_string();
        l.texto(&ini, rect(x, y, tam, tam), tam * 0.46, 600, Color::rgb(255, 255, 255).alfa(op), Alinear::Centro);
    }
}

fn pintar(e: &mut Estado) {
    let Some(l) = e.lienzo.take() else { return };
    let p = paleta();
    let pres = presencia(e);
    e.zonas.clear();
    let mut planas: Vec<App> = vec![];
    let mut contenido = 0.0f32;
    let q = e.busqueda.clone();
    l.fotograma(|l| {
        // velo sobre el acrílico: da el tono del tema y la legibilidad
        // (se funde con el contenido: si no, al cerrar quedaba a la vista un marco vacío)
        l.caja(rect(0.0, 0.0, ANCHO, ALTO), 0.0, p.tinte.alfa(pres));
        l.borde(rect(0.0, 0.0, ANCHO, ALTO), 8.0, p.borde.alfa(pres), 1.0);

        // el contenido entra subiendo 14 px y fundiéndose
        l.capa(pres);
        l.desplazar(0.0, (1.0 - pres) * 14.0);

        // buscador
        let caja_b = rect(28.0, 26.0, ANCHO - 56.0, 42.0);
        l.caja(caja_b, 21.0, p.campo);
        let foco = !q.is_empty() || e.foco_busca;
        if foco { l.caja(caja_b, 21.0, p.hover.alfa(0.5)); }
        l.borde(caja_b, 21.0, if foco { p.acento.alfa(0.7) } else { p.campo_borde }, if foco { 1.5 } else { 1.0 });
        l.simbolo('\u{E721}', rect(44.0, 26.0, 22.0, 42.0), 15.0, p.tenue);
        if q.is_empty() {
            l.texto("Busca apps, ajustes o archivos", rect(76.0, 26.0, 480.0, 42.0), 14.0, 400, p.tenue, Alinear::Izq);
            if e.foco_busca { l.linea(75.0, 37.0, 75.0, 57.0, p.acento, 1.5); }
        } else {
            l.texto(&q, rect(76.0, 26.0, 520.0, 42.0), 14.0, 400, p.texto, Alinear::Izq);
            let cx = 76.0 + l.medir(&q, 14.0, 400) + 1.5;
            l.linea(cx, 37.0, cx, 57.0, p.acento, 1.5);
        }


        // lista
        let arriba = ARRIBA_LISTA;
        let abajo = ALTO - ALTO_PIE;
        l.recortar(rect(0.0, arriba - 4.0, ANCHO, abajo - arriba + 4.0));
        let sc = e.scroll;
        let mut y = 0.0f32;
        let pant = |yc: f32| arriba + yc - sc;
        let visible = |yc: f32, h: f32| pant(yc) + h > arriba - 4.0 && pant(yc) < abajo;

        let cabecera = |l: &Lienzo, zonas: &mut Vec<(D2D_RECT_F, Zona)>, y: &mut f32, titulo: &str, boton: Option<(&str, &'static str)>, brillo: &dyn Fn(&Zona) -> f32| {
            let yy = pant(*y);
            l.texto(titulo, rect(32.0, yy, 300.0, 24.0), 14.0, 600, p.texto, Alinear::Izq);
            if let Some((t, accion)) = boton {
                let r = rect(ANCHO - 172.0, yy - 1.0, 142.0, 26.0);
                let z = Zona::Boton(accion);
                l.caja(r, 13.0, p.hover.alfa(0.6 + 0.4 * brillo(&z)).alfa(if brillo(&z) > 0.0 { 1.0 } else { 0.7 }));
                l.texto(t, r, 12.0, 500, p.texto2, Alinear::Centro);
                zonas.push((r, z));
            }
            *y += 34.0;
        };
        let br = |z: &Zona| brillo_de(e, z);
        let mut zonas: Vec<(D2D_RECT_F, Zona)> = vec![(caja_b, Zona::Boton("buscar"))];

        let fila = |l: &Lienzo, zonas: &mut Vec<(D2D_RECT_F, Zona)>, a: &App, yc: f32, idx: usize, sub: Option<String>| {
            let yy = pant(yc);
            let r = rect(22.0, yy, ANCHO - 44.0, FILA - 4.0);
            let z = Zona::App(idx);
            let b = br(&z);
            let es_sel = e.teclado && e.sel == idx;
            if b > 0.0 { l.caja(r, 8.0, (if es_sel { p.sel } else { p.hover }).alfa(b)); }
            icono(l, a, 34.0, yy + 5.0, 26.0, 1.0);
            match sub {
                Some(s) => {
                    l.texto(&a.0, rect(72.0, yy + 1.0, ANCHO - 120.0, 20.0), 13.0, 400, p.texto2, Alinear::Izq);
                    l.texto(&s, rect(72.0, yy + 17.0, ANCHO - 120.0, 16.0), 11.0, 400, p.tenue, Alinear::Izq);
                }
                None => l.texto(&a.0, rect(72.0, yy, ANCHO - 120.0, FILA - 4.0), 13.0, 400, p.texto2, Alinear::Izq),
            }
            zonas.push((r, z));
        };

        if !q.is_empty() {
            cabecera(l, &mut zonas, &mut y, "Mejor resultado", None, &br);
            let hits = coincidencias(&q);
            if hits.is_empty() {
                let yy = pant(y);
                l.texto(&format!("No hay apps con «{q}»"), rect(30.0, yy + 24.0, ANCHO - 60.0, 24.0), 13.0, 400, p.tenue, Alinear::Centro);
                let r = rect(ANCHO / 2.0 - 150.0, yy + 62.0, 300.0, 36.0);
                let z = Zona::Boton("websearch");
                l.caja(r, 18.0, p.hover.mezcla(p.acento.alfa(0.25), br(&z)));
                l.borde(r, 18.0, p.campo_borde, 1.0);
                l.texto(&format!("Buscar «{q}» en Windows"), r, 13.0, 600, p.texto2, Alinear::Centro);
                zonas.push((r, z));
                y += 110.0;
            }
            for (i, a) in hits.iter().enumerate() {
                let sub = if i == 0 { Some("App".to_string()) } else { None };
                if visible(y, FILA) { fila(l, &mut zonas, a, y, planas.len(), sub); }
                planas.push(a.clone());
                y += FILA;
            }
        } else if e.vista == Vista::Todas {
            cabecera(l, &mut zonas, &mut y, "Todas las apps", Some(("‹  Volver", "back")), &br);
            let apps = APPS_REAL.lock().unwrap().clone();
            let mut ultima = String::new();
            for a in apps.iter() {
                let le = letra_de(&a.0);
                if le != ultima {
                    if visible(y, 26.0) { l.texto(&le, rect(36.0, pant(y), 60.0, 26.0), 12.0, 700, p.acento, Alinear::Izq); }
                    y += 28.0;
                    ultima = le;
                }
                if visible(y, FILA) { fila(l, &mut zonas, a, y, planas.len(), None); }
                planas.push(a.clone());
                y += FILA;
            }
        } else {
            cabecera(l, &mut zonas, &mut y, "Ancladas", Some(("Todas las apps  ›", "all")), &br);
            let ancladas = PINNED_REAL.lock().unwrap().clone();
            let n = ancladas.len().min(18);
            for (i, a) in ancladas.iter().take(18).enumerate() {
                let col = (i % 6) as f32;
                let fil = (i / 6) as f32;
                let x = 26.0 + col * 101.0;
                let yc = y + fil * 96.0;
                let idx = planas.len();
                if visible(yc, 90.0) {
                    let yy = pant(yc);
                    let r = rect(x, yy, 96.0, 88.0);
                    let z = Zona::App(idx);
                    let b = br(&z);
                    let es_sel = e.teclado && e.sel == idx;
                    if b > 0.0 { l.caja(r, 10.0, (if es_sel { p.sel } else { p.hover }).alfa(b)); }
                    // el icono sube un pelo al pasar por encima
                    icono(l, a, x + 28.0, yy + 12.0 - 2.0 * b, 40.0, 1.0);
                    l.texto(&a.0, rect(x + 4.0, yy + 58.0, 88.0, 22.0), 11.5, 400, p.texto2, Alinear::Centro);
                    zonas.push((r, z));
                }
                planas.push(a.clone());
            }
            if n > 0 { y += ((n + 5) / 6) as f32 * 96.0 + 12.0; }
            let recientes = RECENT_REAL.lock().unwrap().clone();
            if !recientes.is_empty() {
                cabecera(l, &mut zonas, &mut y, "Más usadas", None, &br);
                // dos columnas, como el menú HTML
                let ancho_c = (ANCHO - 44.0) / 2.0;
                for (i, a) in recientes.iter().take(6).enumerate() {
                    let col = (i % 2) as f32;
                    let yc = y + (i / 2) as f32 * 52.0;
                    let idx = planas.len();
                    if visible(yc, 48.0) {
                        let yy = pant(yc);
                        let x = 22.0 + col * ancho_c;
                        let r = rect(x, yy, ancho_c - 6.0, 46.0);
                        let z = Zona::App(idx);
                        let b = br(&z);
                        let es_sel = e.teclado && e.sel == idx;
                        if b > 0.0 { l.caja(r, 8.0, (if es_sel { p.sel } else { p.hover }).alfa(b)); }
                        icono(l, a, x + 10.0, yy + 9.0, 28.0, 1.0);
                        l.texto(&a.0, rect(x + 48.0, yy, ancho_c - 64.0, 46.0), 13.0, 400, p.texto2, Alinear::Izq);
                        zonas.push((r, z));
                    }
                    planas.push(a.clone());
                }
                y += ((recientes.len().min(6) + 1) / 2) as f32 * 52.0;
            }
        }
        l.fin_recorte();
        contenido = y + 8.0;

        // barrita de desplazamiento
        let vista = abajo - arriba;
        if contenido > vista {
            let alto_b = (vista * vista / contenido).max(32.0);
            let max_sc = (contenido - vista).max(1.0);
            let top = arriba + (vista - alto_b) * (sc / max_sc).clamp(0.0, 1.0);
            l.caja(rect(ANCHO - 9.0, top, 3.0, alto_b), 1.5, p.tenue.alfa(0.45));
        }

        // pie
        let yp = ALTO - ALTO_PIE;
        l.caja(rect(0.0, yp, ANCHO, ALTO_PIE), 0.0, p.linea.alfa(0.6));
        l.linea(0.0, yp + 0.5, ANCHO, yp + 0.5, p.linea, 1.0);
        let usuario = USUARIO_REAL.lock().unwrap().clone();
        let r_user = rect(20.0, yp + 14.0, 200.0, 40.0);
        let z_user = Zona::Boton("settings");
        let bu = br(&z_user);
        if bu > 0.0 { l.caja(r_user, 8.0, p.hover.alfa(bu)); }
        let foto = AVATAR_REAL.lock().unwrap().clone();
        let bmp = if foto.is_empty() { None } else { l.icono(&foto, || 0) };
        if let Some(b) = bmp {
            l.imagen_redonda(&b, 48.0, yp + 34.0, 15.0);
        } else {
            l.circulo(48.0, yp + 34.0, 15.0, p.acento);
            let ini = usuario.chars().next().unwrap_or('U').to_uppercase().to_string();
            l.texto(&ini, rect(33.0, yp + 19.0, 30.0, 30.0), 13.0, 700, Color::rgb(16, 18, 24), Alinear::Centro);
        }
        l.texto(if usuario.is_empty() { "usuario" } else { &usuario }, rect(72.0, yp + 14.0, 140.0, 40.0), 13.0, 500, p.texto2, Alinear::Izq);
        zonas.push((r_user, z_user));

        let botones: [(char, &str, &'static str); 4] = [('\u{E945}', "", "ai"), ('\u{E713}', "", "settings"), ('\u{EC50}', "", "files"), ('\u{E7E8}', "", "power")];
        let mut bx = ANCHO - 22.0;
        for (glifo, etiqueta, accion) in botones.iter().rev() {
            let anchob = if etiqueta.is_empty() { 40.0 } else { 62.0 };
            bx -= anchob;
            let r = rect(bx, yp + 14.0, anchob, 40.0);
            let z = Zona::Boton(accion);
            let b = br(&z);
            let activo = *accion == "power" && e.apagado_abierto;
            if b > 0.0 || activo { l.caja(r, 8.0, p.hover.alfa(if activo { 1.0 } else { b })); }
            if *accion == "ai" {
                estrellas(l, bx + 11.5, yp + 25.5, 17.0, p.texto2);
            } else if etiqueta.is_empty() {
                l.simbolo(*glifo, r, 15.0, p.texto2);
            } else {
                l.simbolo(*glifo, rect(bx + 6.0, yp + 14.0, 24.0, 40.0), 14.0, p.acento);
                l.texto(etiqueta, rect(bx + 30.0, yp + 14.0, 28.0, 40.0), 12.5, 600, p.texto2, Alinear::Izq);
            }
            zonas.push((r, z));
            bx -= 4.0;
        }

        // menú de apagado
        if e.apagado_abierto {
            let opciones: [(char, &str, &'static str); 5] = [
                ('\u{E72E}', "Bloquear", "power:lock"), ('\u{E708}', "Suspender", "power:sleep"), ('\u{F3B1}', "Cerrar sesión", "power:signout"),
                ('\u{E777}', "Reiniciar", "power:restart"), ('\u{E7E8}', "Apagar", "power:shutdown"),
            ];
            let mw = 190.0; let mh = opciones.len() as f32 * 38.0 + 12.0;
            let mx = ANCHO - mw - 20.0; let my = yp - mh - 6.0;
            l.caja(rect(mx + 2.0, my + 4.0, mw, mh), 10.0, Color::rgba(0, 0, 0, 0.25)); // sombra suave
            l.caja(rect(mx, my, mw, mh), 10.0, p.menu);
            l.borde(rect(mx, my, mw, mh), 10.0, p.borde, 1.0);
            let mut sub: Vec<(D2D_RECT_F, Zona)> = vec![];
            for (i, (g, t, accion)) in opciones.iter().enumerate() {
                let r = rect(mx + 6.0, my + 6.0 + i as f32 * 38.0, mw - 12.0, 36.0);
                let z = Zona::Boton(accion);
                let b = br(&z);
                if b > 0.0 { l.caja(r, 6.0, p.hover.alfa(b)); }
                l.simbolo(*g, rect(r.left + 6.0, r.top, 26.0, 36.0), 14.0, p.texto2);
                l.texto(t, rect(r.left + 40.0, r.top, 130.0, 36.0), 13.0, 400, p.texto2, Alinear::Izq);
                sub.push((r, z));
            }
            // el menú de apagado va encima: sus zonas primero
            sub.extend(zonas.drain(..));
            zonas = sub;
        }

        l.fin_capa();
        e.zonas = zonas;
    });
    e.planas = planas;
    e.contenido = contenido;
    if e.sel >= e.planas.len() && !e.planas.is_empty() { e.sel = e.planas.len() - 1; }
    e.lienzo = Some(l);
}

fn limitar_scroll(e: &mut Estado) {
    let max = (e.contenido - (ALTO - ALTO_PIE - ARRIBA_LISTA)).max(0.0);
    e.scroll_obj = e.scroll_obj.clamp(0.0, max);
}

fn asegurar_visible(e: &mut Estado) {
    // posición aproximada: se busca la zona pintada del elemento; si no está, se estima
    let vista = ALTO - ALTO_PIE - ARRIBA_LISTA;
    let pos = e.zonas.iter().find(|(_, z)| *z == Zona::App(e.sel)).map(|(r, _)| (r.top - ARRIBA_LISTA + e.scroll, r.bottom - r.top));
    let (y, h) = pos.unwrap_or((34.0 + e.sel as f32 * FILA, FILA));
    if y < e.scroll_obj { e.scroll_obj = y - 34.0; }
    if y + h > e.scroll_obj + vista { e.scroll_obj = y + h - vista + 8.0; }
    limitar_scroll(e);
}

// ---------- acciones ----------

fn accion(cuerpo: String) {
    let puerto = *PUERTO_REAL.lock().unwrap();
    std::thread::spawn(move || {
        if let Some(mut s) = crate::http::Sesion::nueva(puerto) {
            let _ = s.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
        }
    });
}

fn lanzar(e: &Estado, idx: usize) {
    if let Some(a) = e.planas.get(idx) {
        if !a.1.is_empty() { accion(format!("{{\"a\":\"startapp\",\"id\":\"{}\"}}", menu::json_texto(&a.1))); }
    }
}

fn anclar(e: &Estado, idx: usize) {
    if let Some(a) = e.planas.get(idx) {
        let cuerpo = format!("{{\"a\":\"startpin\",\"id\":\"{}\"}}", menu::json_texto(&a.1));
        let puerto = *PUERTO_REAL.lock().unwrap();
        let h = *HWND_MENU.lock().unwrap();
        std::thread::spawn(move || {
            if let Some(mut s) = crate::http::Sesion::nueva(puerto) {
                let _ = s.post("/api/local/action", "Content-Type: application/json\r\n", cuerpo.as_bytes());
            }
            menu::recargar_apps();
            unsafe { let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_REPINTAR, WPARAM(0), LPARAM(0)); }
        });
    }
}

fn boton(h: HWND, e: &mut Estado, b: &str) {
    match b {
        "all" => { e.vista = Vista::Todas; e.scroll = 0.0; e.scroll_obj = 0.0; e.sel = 0; }
        "back" => { e.vista = Vista::Inicio; e.scroll = 0.0; e.scroll_obj = 0.0; e.sel = 0; }
        "power" => e.apagado_abierto = !e.apagado_abierto,
        "buscar" => { e.foco_busca = true; e.apagado_abierto = false; }
        "websearch" => { accion("{\"a\":\"key\",\"k\":\"win+s\"}".into()); empezar_cierre(h, e); }
        "settings" => { accion("{\"a\":\"key\",\"k\":\"win+i\"}".into()); empezar_cierre(h, e); }
        "files" => { accion("{\"a\":\"key\",\"k\":\"win+e\"}".into()); empezar_cierre(h, e); }
        "ai" => {
            use std::io::Write;
            let mut out = std::io::stdout();
            let _ = writeln!(out, "agente");
            let _ = out.flush();
            empezar_cierre(h, e);
        }
        p if p.starts_with("power:") => {
            e.apagado_abierto = false;
            accion(format!("{{\"a\":\"power\",\"v\":\"{}\",\"now\":true}}", &p[6..]));
            empezar_cierre(h, e);
        }
        _ => {}
    }
}

// ---------- mostrar / ocultar ----------

/// Color del velo del acrílico (0xAABBGGRR), que solo está puesto mientras el menú se ve.
static VELO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const T_DELANTE: usize = 31;
/// Pone el menú delante con el teclado. Un juego a pantalla completa se minimiza al perder el foco y
/// Windows se lo da entonces a otra ventana: por eso se repite durante el primer medio segundo.
fn traer_delante(h: HWND) {
    unsafe {
        let delante = GetForegroundWindow();
        let hilo_delante = GetWindowThreadProcessId(delante, None);
        let hilo_mio = GetCurrentThreadId();
        let unido = hilo_delante != 0 && hilo_delante != hilo_mio && AttachThreadInput(hilo_mio, hilo_delante, true).as_bool();
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        // abierto con la tecla Windows no hay clic que dé permiso para ponerse delante: una pulsación
        // propia, aunque sea de una tecla que no existe, sí lo da
        if GetForegroundWindow() != h {
            crate::tecla::mandar_nadie();
            let _ = SetForegroundWindow(h);
        }
        let _ = SetFocus(Some(h));
        if unido { let _ = AttachThreadInput(hilo_mio, hilo_delante, false); }
    }
}

fn mostrar(h: HWND, e: &mut Estado, x: i32, y: i32) {
    *MOSTRADO_EN.lock().unwrap() = Some(Instant::now());
    e.vista = Vista::Inicio; e.busqueda.clear(); e.sel = 0; e.teclado = false; e.scroll = 0.0; e.scroll_obj = 0.0;
    e.apagado_abierto = false; e.foco_busca = false; e.brillo.clear(); e.raton = None;
    e.abierto_en = Some(Instant::now());
    e.cerrando_desde = None;
    e.x_final = x; e.y_final = y;
    e.visible = true;
    // el menú se pinta a la escala del monitor donde se abre (nítido también al 125 % o 150 %)
    let s = escala_en(x, y);
    ESCALA.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
    if let Some(l) = e.lienzo.as_mut() {
        if (l.escala.get() - s).abs() > 0.01 {
            let _ = l.redimensionar((ANCHO * s).round() as u32, (ALTO * s).round() as u32);
            l.escala.set(s);
        }
    }
    pintar(e); // primer fotograma ya listo antes de enseñar la ventana
    crate::d2d::acento_acrilico(h, Some(VELO.load(std::sync::atomic::Ordering::Relaxed)));
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, (ANCHO * s).round() as i32, (ALTO * s).round() as i32, SWP_SHOWWINDOW);
        if !modo_prueba() {
            traer_delante(h);
            SetTimer(Some(h), T_DELANTE, 90, None);
        }
        crate::reloj::pedir(h);
    }
    let mut g = GANCHO.lock().unwrap();
    if *g == 0 && !modo_prueba() {
        if let Ok(hk) = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(gancho), Some(GetModuleHandleW(None).unwrap_or_default().into()), 0) } {
            *g = hk.0 as isize;
        }
    }
    drop(g);
    std::thread::spawn(move || {
        menu::recargar_apps();
        let hh = *HWND_MENU.lock().unwrap();
        unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_REPINTAR, WPARAM(0), LPARAM(0)); }
    });
}

fn empezar_cierre(h: HWND, e: &mut Estado) {
    if !e.visible || e.cerrando_desde.is_some() { return; }
    e.cerrando_desde = Some(Instant::now());
    *OCULTO_EN.lock().unwrap() = Some(Instant::now());
    quitar_gancho();
    crate::reloj::pedir(h);
}

fn ocultar_ya(h: HWND, e: &mut Estado) {
    e.visible = false;
    e.cerrando_desde = None;
    unsafe {
        // primero se saca de la pantalla y luego se oculta: Windows puede dejar dibujado el marco de una
        // ventana oculta en el sitio donde estaba. Se vacía al final, cuando ya no se ve.
        let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = ShowWindow(h, SW_HIDE);
        crate::d2d::acento_acrilico(h, None);
        if let Some(l) = e.lienzo.as_ref() { l.fotograma(|_| {}); }
        crate::reloj::parar(h);
    }
    *OCULTO_EN.lock().unwrap() = Some(Instant::now());
    quitar_gancho();
}

fn quitar_gancho() {
    let mut g = GANCHO.lock().unwrap();
    if *g != 0 { unsafe { let _ = UnhookWindowsHookEx(HHOOK(*g as *mut _)); } *g = 0; }
}

/// NEGA_MENU_PRUEBA=1: ni los clics fuera ni perder el foco cierran el menú (para capturas
/// automáticas mientras alguien usa el PC).
fn modo_prueba() -> bool { std::env::var("NEGA_MENU_PRUEBA").map(|v| v == "1").unwrap_or(false) }

fn recien_abierto() -> bool { MOSTRADO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(DOBLE_CLIC_MS)).unwrap_or(false) }

unsafe extern "system" fn gancho(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_LBUTTONDOWN && !recien_abierto() && !modo_prueba() {
        let ms = &*(l.0 as *const MSLLHOOKSTRUCT);
        let h = HWND(*HWND_MENU.lock().unwrap() as *mut _);
        let mut r = RECT::default();
        if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
            if ms.pt.x < r.left || ms.pt.x > r.right || ms.pt.y < r.top || ms.pt.y > r.bottom {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

fn numeros(partes: &[&str]) -> Option<(i32, i32)> {
    if partes.len() < 3 { return None; }
    let x = partes[1].parse::<f64>().ok()?.round() as i32;
    let y = partes[2].parse::<f64>().ok()?.round() as i32;
    Some((x, y))
}

fn atender(h: HWND, e: &mut Estado) {
    let ordenes: Vec<String> = std::mem::take(&mut *ORDENES.lock().unwrap());
    for o in ordenes {
        let partes: Vec<&str> = o.split_whitespace().collect();
        match partes.first().copied().unwrap_or("") {
            "alternar" => {
                if e.visible && e.cerrando_desde.is_none() {
                    if !recien_abierto() { empezar_cierre(h, e); }
                } else {
                    let reciente = OCULTO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(300)).unwrap_or(false);
                    if !reciente { if let Some((x, y)) = numeros(&partes) { mostrar(h, e, x, y); } }
                }
            }
            "mostrar" => if let Some((x, y)) = numeros(&partes) { mostrar(h, e, x, y); },
            "ocultar" => empezar_cierre(h, e),
            "recargar" => {
                std::thread::spawn(move || {
                    menu::recargar_apps();
                    let hh = *HWND_MENU.lock().unwrap();
                    unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_REPINTAR, WPARAM(0), LPARAM(0)); }
                });
            }
            "cerrar" => unsafe { PostQuitMessage(0) },
            _ => {}
        }
    }
}

// ---------- ventana ----------

fn zona_en(e: &Estado, x: f32, y: f32) -> Option<Zona> {
    e.zonas.iter().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, z)| z.clone())
}

fn xy(l: LPARAM) -> (f32, f32) {
    let s = escala();
    ((l.0 & 0xFFFF) as i16 as f32 / s, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / s)
}

unsafe extern "system" fn proc_ventana(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let _turno = (m == WM_FOTOGRAMA).then(|| crate::reloj::Turno::nuevo(h));
    let r = E.with(|c| {
        let Ok(mut e) = c.try_borrow_mut() else { return None };
        let e = &mut *e;
        match m {
            WM_FOTOGRAMA => {
                if let Some(c) = e.cerrando_desde {
                    if c.desde_fotograma() >= QUITAR_MS { ocultar_ya(h, e); return Some(LRESULT(0)); }
                }
                avanzar(e);
                pintar(e);
                if !animando(e) { crate::reloj::parar(h); }
                Some(LRESULT(0))
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                pintar(e);
                let _ = EndPaint(h, &ps);
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_TIMER if w.0 == T_DELANTE => {
                let pronto = MOSTRADO_EN.lock().unwrap().map_or(false, |t| t.elapsed() < Duration::from_millis(550));
                if !pronto || !e.visible || e.cerrando_desde.is_some() { let _ = KillTimer(Some(h), T_DELANTE); }
                else if GetForegroundWindow() != h { traer_delante(h); }
                Some(LRESULT(0))
            }
            WM_CHAR => {
                let ch = w.0 as u32;
                if ch == 8 { e.busqueda.pop(); }
                else if ch >= 32 { if let Some(c) = char::from_u32(ch) { e.busqueda.push(c); } }
                else { return Some(LRESULT(0)); }
                e.sel = 0; e.scroll = 0.0; e.scroll_obj = 0.0; e.teclado = !e.busqueda.is_empty(); e.apagado_abierto = false;
                pintar(e);
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                let vk = VIRTUAL_KEY(w.0 as u16);
                match vk {
                    VK_ESCAPE => {
                        if e.apagado_abierto { e.apagado_abierto = false; pintar(e); }
                        else if !e.busqueda.is_empty() { e.busqueda.clear(); e.teclado = false; e.sel = 0; e.scroll_obj = 0.0; pintar(e); }
                        else if e.vista == Vista::Todas { e.vista = Vista::Inicio; e.scroll = 0.0; e.scroll_obj = 0.0; pintar(e); }
                        else { empezar_cierre(h, e); }
                    }
                    VK_RETURN => {
                        if !e.planas.is_empty() { let s = e.sel; lanzar(e, s); empezar_cierre(h, e); }
                    }
                    VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT => {
                        let n = e.planas.len();
                        if n > 0 {
                            if !e.teclado { e.teclado = true; }
                            else {
                                // en la cuadrícula de ancladas, arriba/abajo saltan una fila
                                let en_rejilla = e.busqueda.is_empty() && e.vista == Vista::Inicio && e.sel < PINNED_REAL.lock().unwrap().len().min(18);
                                let paso = if en_rejilla && (vk == VK_DOWN || vk == VK_UP) { 6 } else { 1 };
                                if vk == VK_DOWN || vk == VK_RIGHT { e.sel = (e.sel + paso).min(n - 1); }
                                else { e.sel = e.sel.saturating_sub(paso); }
                            }
                            pintar(e);
                            asegurar_visible(e);
                            crate::reloj::pedir(h);
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                e.scroll_obj -= delta / 120.0 * 96.0;
                limitar_scroll(e);
                crate::reloj::pedir(h);
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                e.raton = Some(xy(l));
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                if animando(e) { crate::reloj::pedir(h); }
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => { e.raton = None; crate::reloj::pedir(h); Some(LRESULT(0)) }
            WM_LBUTTONUP => {
                let (x, y) = xy(l);
                match zona_en(e, x, y) {
                    Some(Zona::Boton(b)) => { boton(h, e, b); if e.cerrando_desde.is_none() { pintar(e); } }
                    Some(Zona::App(i)) if !e.apagado_abierto => { lanzar(e, i); empezar_cierre(h, e); }
                    _ => if e.apagado_abierto { e.apagado_abierto = false; pintar(e); },
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let (x, y) = xy(l);
                if let Some(Zona::App(i)) = zona_en(e, x, y) { anclar(e, i); }
                Some(LRESULT(0))
            }
            WM_CLOSE => { empezar_cierre(h, e); Some(LRESULT(0)) }
            WM_ACTIVATE => {
                let desactiva = (w.0 & 0xFFFF) == 0;
                let pronto = MOSTRADO_EN.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(550)).unwrap_or(true);
                if desactiva && !pronto && !modo_prueba() { empezar_cierre(h, e); }
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                let en_busca = e.raton.map(|(x, y)| matches!(zona_en(e, x, y), Some(Zona::Boton("buscar")))).unwrap_or(false);
                let _ = SetCursor(LoadCursorW(None, if en_busca { IDC_IBEAM } else { IDC_ARROW }).ok());
                Some(LRESULT(1))
            }
            WM_APP_ORDEN => { atender(h, e); Some(LRESULT(0)) }
            WM_APP_REPINTAR => { if e.visible { pintar(e); } Some(LRESULT(0)) }
            WM_DESTROY => { PostQuitMessage(0); Some(LRESULT(0)) }
            _ => None,
        }
    });
    match r { Some(v) => v, None => DefWindowProcW(h, m, w, l) }
}

/// Deja una orden para el menú (alternar/mostrar/ocultar/recargar/cerrar) y lo despierta.
pub fn orden(t: &str) {
    ORDENES.lock().unwrap().push(t.to_string());
    let hh = *HWND_MENU.lock().unwrap();
    unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_ORDEN, WPARAM(0), LPARAM(0)); }
}

/// Menú suelto (`--menu-vivo`): sus órdenes llegan por stdin, una por línea.
pub fn vivo(puerto: u16) -> ! {
    crear(puerto);
    std::thread::spawn(|| {
        use std::io::BufRead;
        for linea in std::io::stdin().lock().lines() {
            let Ok(t) = linea else { break };
            let t = t.trim();
            if !t.is_empty() { orden(t); }
        }
        orden("cerrar");
    });
    bucle()
}

/// Corre los mensajes del hilo de ventanas hasta «cerrar».
pub fn bucle() -> ! {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    quitar_gancho();
    std::process::exit(0)
}

/// Crea la ventana del menú (oculta) en este hilo y carga apps e iconos.
pub fn crear(puerto: u16) {
    *PUERTO_REAL.lock().unwrap() = if puerto == 0 { 8765 } else { puerto };
    *THEME.lock().unwrap() = "negro".to_string();
    menu::recargar_apps();
    unsafe {
        // coordenadas en píxeles reales en todos los monitores: sin esto Windows estira el menú
        // (borroso) en las pantallas que no están al 100 %
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_ventana), hInstance: inst, lpszClassName: w!("NegaMenuVivo"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
            w!("NegaMenuVivo"), w!("Nega · Inicio"), WS_POPUP,
            // fuera de la pantalla hasta el primer clic: aunque esté oculta, Windows le dibujaba el
            // borde y el cristal en la esquina nada más arrancar
            -32000, -32000, ANCHO as i32, ALTO as i32, None, None, Some(inst), None,
        ).unwrap_or_else(|_| { eprintln!("no pude crear la ventana"); std::process::exit(1) });
        *HWND_MENU.lock().unwrap() = h.0 as isize;
        let claro = *THEME.lock().unwrap() == "blanco";
        // velo del acrílico en 0xAABBGGRR: oscuro azulado o claro, casi opaco para que se lea bien
        let velo = std::env::var("NEGA_MENU_VELO").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
            .unwrap_or(if claro { 0xB8F7F5F3 } else { 0xA0201C18 });
        crate::d2d::cristal(h, !claro);
        VELO.store(velo, std::sync::atomic::Ordering::Relaxed);
        match Lienzo::nuevo(h, ANCHO as u32, ALTO as u32) {
            Ok(l) => E.with(|c| c.borrow_mut().lienzo = Some(l)),
            Err(err) => {
                // sin Direct2D (controlador muy viejo, sesión rara): el menú sencillo de siempre
                eprintln!("Direct2D no disponible ({err}): uso el menú GDI");
                let _ = DestroyWindow(h);
                let _ = UnregisterClassW(w!("NegaMenuVivo"), Some(inst));
                menu::vivo(puerto);
            }
        }
        // los iconos se cargan antes del primer clic, con la ventana aún oculta
        E.with(|c| {
            let e = c.borrow();
            if let Some(l) = &e.lienzo {
                let mut todas: Vec<App> = PINNED_REAL.lock().unwrap().clone();
                todas.extend(RECENT_REAL.lock().unwrap().iter().cloned());
                for a in todas { let r = a.2.clone(); let _ = l.icono(&a.2, || menu::icono_de_pub(&r)); }
            }
        });
        println!("{{\"t\":\"menu\",\"momento\":\"listo\",\"memoria_mb\":{:.1},\"apps\":{}}}", crate::win::mem_mb_propia(), APPS_REAL.lock().unwrap().len());
    }
}

#[allow(dead_code)]
fn _sin_usar(_: PCWSTR, _: HBRUSH) {}

/// Las estrellitas de la IA (las mismas del menú HTML), dibujadas en un cuadro de `tam` px.
fn estrellas(l: &Lienzo, x: f32, y: f32, tam: f32, color: Color) {
    let k = tam / 24.0;
    let pt = |a: f32, b: f32| (x + a * k, y + b * k);
    let grande = [pt(12.0, 3.0), pt(13.9, 7.6), pt(18.5, 9.5), pt(13.9, 11.4), pt(12.0, 16.0), pt(10.1, 11.4), pt(5.5, 9.5), pt(10.1, 7.6)];
    let chica = [pt(5.0, 17.0), pt(5.9, 19.1), pt(8.0, 20.0), pt(5.9, 20.9), pt(5.0, 23.0), pt(4.1, 20.9), pt(2.0, 20.0), pt(4.1, 19.1)];
    l.poligono(&grande, color, 1.15);
    l.poligono(&chica, color, 1.15);
}

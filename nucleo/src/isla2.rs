//! Isla compacta en Rust (fase 2 del plan 4.0). Vive dentro de `nega-nucleo --ui`.
//!
//! Lo que se ve siempre: la muesca arriba en el centro con la hora, la canción que suena (carátula,
//! título y ecualizador) o el aviso que acaba de llegar. La isla abierta (pestañas) sigue en
//! Electron: al hacer clic se pide por stdout («isla abrir») y Electron la enseña.
//!
//! El tamaño se anima con muelles (`muelle.rs`): si cambia el objetivo a mitad de camino, sigue
//! desde donde está y con su velocidad, sin el «segundo zoom» de la isla HTML.
//! Los datos los lee un hilo aparte de `/api/local/state` (el mismo que usa la isla HTML) y se
//! pasan a la ventana con un mensaje; la ventana nunca espera a la red.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::d2d::{rect, Alinear, Color, Lienzo};
use crate::json::{self, Valor};
use crate::muelle::Muelle;
use crate::reloj::WM_FOTOGRAMA;

#[path = "isla2/cancion.rs"]
mod cancion;
mod letra;
use cancion::{sin_letra, Escena};
use letra::{ancho_frase, cantado, cantos, pintar_frase, Canto, Letrero};
#[path = "isla2/archivos.rs"]
mod archivos;
use archivos::{Archivo, EstadoArchivos, Movil};
#[path = "isla2/widgets.rs"]
mod widgets;
use widgets::EstadoW;
#[path = "isla2/llamadas.rs"]
mod llamadas;
use llamadas::EstadoL;

const WM_APP_DATOS: u32 = WM_APP + 21;
const WM_APP_ORDEN_ISLA: u32 = WM_APP + 22;
const TEMPORIZADOR: usize = 7;
/// Tamaño de la ventana (lógico): cabe la isla más grande sin redimensionar la ventana.
// caben el panel más grande y su rebote al 160 % (lo que sobra es transparente y no recibe el ratón)
const VENT_W: f32 = 800.0;
const VENT_H: f32 = 620.0;
/// Radio de las «orejas» que unen la muesca con el borde de la pantalla.
const OREJA: f32 = 10.0;

static HWND_ISLA: Mutex<isize> = Mutex::new(0);
static DATOS: Mutex<Option<Datos>> = Mutex::new(None);
static ORDENES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Apps cuyo icono instalado hace falta (avisos de prueba o eventos sin icono propio).
static PEDIR_ICONOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Órdenes para el servidor que no nacen de un clic normal (p. ej. silenciar la alarma):
/// las manda el hilo de sondeo, que ya tiene la conexión abierta.
static ACCIONES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Avisa al hilo de sondeo para que despierte antes (las acciones se mandan al momento).
static DESPIERTA: (Mutex<bool>, std::sync::Condvar) = (Mutex::new(false), std::sync::Condvar::new());

/// Encola una acción completa (cuerpo JSON) para el servidor y despierta el sondeo.
/// Cómo empieza el aviso del servidor cuando hay versión nueva, y su color: el de la campanita.
const NUEVA_VERSION: &str = "Hay una nueva versión de Nega";
const AZUL_VERSION: Color = Color(110.0 / 255.0, 155.0 / 255.0, 1.0, 1.0);

fn accion(cuerpo: &str) {
    let mut cola = ACCIONES.lock().unwrap();
    // arrastrando una barra solo cuenta el último valor
    if let Some(p) = ["{\"a\":\"mediavol\"", "{\"a\":\"volume\"", "{\"a\":\"brightness\""].into_iter().find(|p| cuerpo.starts_with(p)) { cola.retain(|x| !x.starts_with(p)); }
    cola.push(cuerpo.to_string());
    drop(cola);
    *DESPIERTA.0.lock().unwrap() = true;
    DESPIERTA.1.notify_all();
}

/// Una orden para la ventana desde cualquier hilo.
fn avisar(orden: &str) {
    ORDENES.lock().unwrap().push(orden.into());
    let h = *HWND_ISLA.lock().unwrap();
    unsafe { let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_ORDEN_ISLA, WPARAM(0), LPARAM(0)); }
}

/// Clave del icono de la app que suena: una por app, o la insignia se quedaba con el de la primera.
fn clave_media_app(exe: &str) -> String { format!("mediaapp:{}", exe.to_lowercase()) }

/// Clave del icono de la app instalada para un aviso que no trae icono.
fn clave_app(app: &str) -> String { format!("app:{}", app.trim().to_lowercase()) }

/// Busca la app en la lista del menú inicio como `realAppIcon` de la isla HTML:
/// por AUMID, por paquete, por nombre exacto y por nombre que empieza igual.
fn icono_instalado<'a>(apps: &'a [(String, String, String)], app: &str, aumid: &str) -> Option<&'a str> {
    let nm = app.trim().to_lowercase();
    let am = aumid.trim().to_lowercase();
    let mut a = None;
    if !am.is_empty() {
        a = apps.iter().find(|x| x.1 == am);
        if a.is_none() { let pfn = am.split('!').next().unwrap_or(""); a = apps.iter().find(|x| x.1.split('!').next().unwrap_or("") == pfn); }
    }
    if a.is_none() && !nm.is_empty() && nm != "nega" && nm != "aviso" {
        a = apps.iter().find(|x| x.0 == nm).or_else(|| apps.iter().find(|x| x.0.len() > 2 && (x.0.starts_with(&format!("{nm} ")) || nm.starts_with(&format!("{} ", x.0)))));
    }
    a.map(|x| x.2.as_str()).filter(|x| !x.is_empty())
}

fn clave_icono_actividad(ruta: &str) -> String { format!("act:{}", ruta.to_lowercase()) }

pub(crate) fn codificar_url(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Estados «en vivo» que la isla compacta enseña por encima de la música (renderCompact de la HTML).
#[derive(Clone, Default)]
struct EnVivo {
    luz: String,                                   // nightlightWarnActive
    obs: Option<(bool, bool, String, String)>,     // grabando, en pausa, escena, tiempo
    agente: Option<(String, String)>,              // app, estado (un agente esperando)
    mic: Option<f64>,                              // micrófono silenciado desde
    actividad: Option<(String, String, f64, String)>, // título, estado, desde, icono
    alarma: bool,                                  // ringing
    temporizador: Option<(String, f64)>,           // texto, fin
    crono_llamada: bool,                           // callTimer
}

/// Una línea de la isla compacta: punto de color, texto (con parte en negrita) e insignia a la derecha.
#[derive(Clone, PartialEq)]
struct Linea { punto: Option<Color>, negrita: String, texto: String, insignia: String, color_ins: Color, icono: String, ancha: bool }

fn ahora_unix() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

/// Igual que `fmt` de la isla HTML: m:ss o h:mm:ss.
pub(crate) fn reloj(seg: f64) -> String {
    let s = seg.max(0.0).round() as u64;
    let (h, m, x) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{x:02}") } else { format!("{m}:{x:02}") }
}

const ROJO: Color = Color::rgb(0xff, 0x5f, 0x5f);
const AMBAR: Color = Color::rgb(0xff, 0xc8, 0x57);
const APAGADO: Color = Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.55);

fn linea_viva(v: &EnVivo, acento: Color) -> Option<Linea> {
    let base = Linea { punto: None, negrita: String::new(), texto: String::new(), insignia: String::new(), color_ins: APAGADO, icono: String::new(), ancha: true };
    let t = ahora_unix();
    if !v.luz.is_empty() {
        return Some(Linea { punto: Some(ROJO), texto: format!("⚠ Luz nocturna en {}", v.luz), insignia: "COLOR".into(), color_ins: AMBAR, ..base });
    }
    if let Some((rec, pausa, escena, tiempo)) = &v.obs {
        let esc = if escena.is_empty() { "OBS" } else { escena };
        let texto = if *rec { format!("REC{} · {esc}", if *pausa { " (pausa)" } else { "" }) } else { format!("EN VIVO · {esc}") };
        return Some(Linea { punto: Some(ROJO), texto, insignia: tiempo.clone(), color_ins: ROJO, ..base });
    }
    if let Some((app, estado)) = &v.agente {
        return Some(Linea { punto: Some(acento), negrita: app.clone(), texto: estado.clone(), insignia: "ESPERA".into(), color_ins: AMBAR, ancha: false, ..base });
    }
    if let Some(desde) = v.mic {
        return Some(Linea { punto: Some(ROJO), texto: "Micrófono silenciado".into(), insignia: if v.crono_llamada { reloj(t - desde) } else { String::new() }, color_ins: ROJO, ..base });
    }
    if let Some((titulo, estado, desde, icono)) = &v.actividad {
        return Some(Linea { negrita: titulo.clone(), texto: estado.clone(), insignia: reloj(t - desde), icono: icono.clone(), ancha: false, ..base });
    }
    if v.alarma {
        return Some(Linea { punto: Some(ROJO), texto: "⏰ ¡Tiempo! · clic para silenciar".into(), insignia: "FIN".into(), color_ins: AMBAR, ..base });
    }
    if let Some((texto, fin)) = &v.temporizador {
        return Some(Linea { texto: format!("⏰ {texto}"), insignia: reloj(fin - t), color_ins: AMBAR, ..base });
    }
    None
}

/// Lo que la isla necesita del estado del servidor, ya leído.
#[derive(Clone, Default)]
struct Datos {
    vivo: EnVivo,
    escala: f32,         // islandScale / 100
    esquina: f32,        // cornerScale / 100
    fuente: String,
    acento: Color,
    titulo_cerrada: bool,
    musica_viva: bool,
    regla: String,       // appRules de la app que está delante (slim | hud | hide)
    oculta: bool,        // pantalla completa, isla apagada…
    retraso_abrir: u32,     // openDelay (ms)
    forma_reposo: String,   // shapeIdle: escritorio sin ventana delante
    forma_ventana: String,  // shapeWindowed
    forma_max: String,      // shapeMax: ventana maximizada («slim» = rayita)
    fg_grande: bool,
    guardada: (i64, bool), // cuántas veces se ha pulsado el corazón y si la última llegó a la app
    juego: bool,         // «letra encima de los juegos»: solo la canción, y los clics la atraviesan
    fg_ventana: bool,
    hueco: f32,             // topGap
    ancho_fino: f32,        // slimWidth
    cristal: bool,
    opacidad: f32,
    intensidad: f32,
    color_cristal: Color,
    tema: Color,
    texto: Color,
    suave: Color,
    apagado: Color,
    borde: Color,
    idle: String,            // idleShow: qué enseña en reposo
    hud_cpu: bool,
    cpu: f32,
    ram: f32,
    reloj24: String,         // clock24: "12", "24" o "sistema"
    temp_unit: String,       // "C" o "F"
    clima: Option<Clima>,
    letras: Option<Letras>,
    monitor: Option<MonitorDestino>,
    server_time: f64,
    musica: Option<Musica>,
    avisos: Vec<Aviso>,
    mudo: bool, mic_mudo: bool, salida: String,
    temporizador_id: String, min_enfoque: f64, rueda_al_reves: bool,
    accesos: Vec<Acceso>,
    recordatorios: Vec<(String, String, f64)>, // id (ya en JSON), texto, cuándo
    min_descanso: f64,
    clips_lista: bool,
    fragmentos: Vec<(String, String)>,
    archivos: Vec<Archivo>,
    wid: widgets::DatosW,
    movil: Movil,
    carpeta_movil: String, carpeta_estante: String,
    clips: Option<Vec<Clip>>, // solo con la pestaña del portapapeles abierta
    tareas: Vec<Tarea>,
    fichas: Vec<(String, String, String, String)>, // id, título, valor, estado (ok, warn, err)
    obs: Option<ObsBarra>,
    controles: Option<Controles>, // solo cuando se acaban de pedir
    no_molestar: bool,
    avisos_isla: bool,   // notifIsland: los avisos saltan en la isla
    aviso_seg: f64,      // notifDuration
    ritmo: f32,          // animSpeed y reduceMotion: cuánto se multiplica la rapidez (0 = al instante)
    esconder: bool,      // hideUntilHover: no se ve hasta llevar el ratón arriba
    texto_grande: f32,   // textSize
    reposo_izq: bool,    // idleAlign
    franja: Vec<(&'static str, String, Option<f32>)>, // hudStripOn o regla «hud» de la app; vacía = apagada
    franja_fondo: String, // hudBgStyle: ninguno | oscuro | cristal | acento
    franja_letra: f32,   // hudFontSize
    pixeles: bool,       // visualizer: ecualizador de cuadraditos
    al_abrir: String,    // openTabMode: last | music | activity | widgets
    mic_avisa: bool,     // micHud
    bateria: Option<(bool, i32)>, // enchufada y %; None = sin batería o aviso apagado (hudBattery)
    gota: bool,          // notifStyle: una sola línea que crece al pasar el ratón
    callados: Vec<(String, f64)>, // notifMuted: app y hasta cuándo
    hora_exacta: bool,
    avisos_ok: bool,
    eventos_top: f64,
    evento_texto: String,
    escala_abierta: f32,    // islandOpenScale / 100
    forma_abierta: String,  // shapeOpen
    tabs_ocultas: Vec<String>,
    lyrics_on: bool,
    music_tint_on: bool,
    volumen: f32,           // 0..100
    vol_app: f32,           // 0..100, el de la app que suena (la barra de la pestaña de música)
    progress_dots: bool,    // estilo «pixeles»
    arte: Option<(String, Vec<u8>)>,
    fondo: Option<Vec<u8>>, // la misma carátula, preparada para llenar la isla
    iconos: Vec<(String, Vec<u8>)>,
    colores_icono: Vec<(String, (Color, Option<Color>))>,
    fuente_datos: Option<Vec<u8>>,
}

#[derive(Clone, Default, PartialEq)]
struct Musica {
    titulo: String, artista: String, sonando: bool, arte: String, app: String, exe: String,
    pos: f64, dur: f64, pos_at: f64,
    /// Línea de la letra que se está cantando (vacía si no hay letra sincronizada).
    letra: String, letra_t0: f64, letra_fin: f64,
    letra_pal: std::sync::Arc<Vec<Canto>>, // sus palabras, con cuándo se canta cada una
}

#[derive(Clone, Default, PartialEq)]
struct Aviso { id: String, app: String, aumid: String, titulo: String, cuerpo: String, icono: String, hora: f64 }

/// Tiempo actual del sitio del usuario (open-meteo), para el reposo «hora y clima».
#[derive(Clone, PartialEq)]
struct Clima { icono: String, temp: f32 }

/// Letra sincronizada de la canción que suena, tal como la manda el servidor en `lyricsData`.
#[derive(Clone, Default, PartialEq)]
struct Letras { clave: String, filas: Vec<(f64, String)>, plano: Vec<String>, sin_letra: bool,
    /// Letra «word synced»: (cuándo empieza, palabra) de cada frase, y cuándo acaba la frase. Vacías si no lo trae.
    palabras: Vec<Vec<(f64, String)>>, fines: Vec<f64> }

impl Letras {
    /// Última frase que ha empezado en `pos` (-1 si aún no ha empezado ninguna).
    /// La canción empieza con un rato sin letra: se enseñan tres puntos antes de la primera frase.
    fn con_intro(&self) -> bool { self.filas.first().map_or(false, |(t, _)| *t > 3.0) }

    fn indice(&self, pos: f64) -> isize {
        let mut i: isize = -1;
        for (k, (t, _)) in self.filas.iter().enumerate() {
            if *t <= pos { i = k as isize; } else { break; }
        }
        i
    }
}

/// Lee `lyricsData` (o la respuesta de `/api/lyrics`) si es de la canción que suena.
fn leer_letras(lv: &Valor, clave_media: &str) -> Option<Letras> {
    if lv.es_nulo() || lv.get("off").verdad() || lv.get("loading").bool_o(false) { return None; }
    let clave = lv.get("key").texto().to_string();
    if !clave_media.is_empty() && clave != clave_media { return None; }
    let (mut filas, mut palabras, mut fines) = (Vec::new(), Vec::new(), Vec::new());
    for (k, r) in lv.get("synced").lista().iter().enumerate() {
        let Some(t) = r.idx(0).num() else { continue };
        filas.push((t, r.idx(1).texto().trim().to_string()));
        palabras.push(lv.get("words").idx(k).lista().iter().filter_map(|p| Some((p.idx(0).num()?, p.idx(1).texto().to_string()))).collect::<Vec<_>>());
        fines.push(lv.get("ends").idx(k).num().unwrap_or(0.0));
    }
    let plano: Vec<String> = lv.get("plain").texto().lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let sin_letra = lv.get("none").bool_o(false) || (filas.is_empty() && plano.is_empty());
    Some(Letras { clave, filas, plano, sin_letra, palabras, fines })
}

/// La letra ya terminó (solo queda música hasta el final), como `lyricsOver` de la isla HTML.
fn letras_terminadas(l: &Letras, pos: f64) -> bool {
    let mut k = l.filas.len();
    while k > 0 {
        let txt = l.filas[k - 1].1.trim();
        if txt.is_empty() || txt == "♪" { k -= 1; } else { break; }
    }
    if k == 0 { return false; }
    let (t0, txt) = &l.filas[k - 1];
    let palabras = txt.split_whitespace().count().max(1) as f64;
    let fin = l.fines.get(k - 1).copied().filter(|x| *x > 0.0).unwrap_or(t0 + (palabras * 0.55).clamp(3.0, 7.0)) + 1.5;
    pos > fin
}

/// Frase que empieza en `pos` (aunque esté vacía: así se sabe cuándo empieza la siguiente).
fn letra_en(l: &Letras, pos: f64) -> Option<(String, f64, f64)> {
    let i = l.indice(pos);
    if i < 0 { return None; }
    let (t0, txt) = &l.filas[i as usize];
    let t1 = l.filas.get(i as usize + 1).map(|(t, _)| *t).unwrap_or(t0 + 4.5);
    Some((txt.trim().to_string(), *t0, t1))
}

/// La frase que se canta en `pos`, con sus palabras, para la isla cerrada.
fn poner_frase(m: &mut Musica, l: &Letras, pos: f64) {
    let Some((txt, t0, t1)) = letra_en(l, pos) else { return };
    if !txt.is_empty() { m.letra_pal = std::sync::Arc::new(cantos(l, l.indice(pos) as usize, 0.9)); }
    m.letra = txt; m.letra_t0 = t0; m.letra_fin = t1;
}

impl Default for Color { fn default() -> Self { Color::rgb(238, 243, 248) } }

/// Colores de un tema, los mismos que `THEMES` y `island.css` de la isla HTML.
#[derive(Clone, Copy)]
struct Tema { fondo: Color, texto: Color, suave: Color, apagado: Color, borde: Color }

fn tema_de(nombre: &str) -> Tema {
    let claro = Color::rgb(245, 246, 247);
    if nombre == "blanco" {
        return Tema {
            fondo: Color::rgb(0xf3, 0xf4, 0xf7),
            texto: Color::rgb(0x11, 0x13, 0x18),
            suave: Color(17.0 / 255.0, 19.0 / 255.0, 24.0 / 255.0, 0.68),
            apagado: Color(17.0 / 255.0, 19.0 / 255.0, 24.0 / 255.0, 0.58),
            borde: Color(0.0, 0.0, 0.0, 0.14),
        };
    }
    let fondo = match nombre {
        "negro_puro" => Color::rgb(0, 0, 0),
        "grafito" => Color::rgb(0x1c, 0x1d, 0x20),
        "medianoche" => Color::rgb(0x0e, 0x15, 0x30),
        "cristal" => Color::rgb(0x28, 0x2c, 0x34),
        "lavanda" => Color::rgb(0x2a, 0x23, 0x42),
        "melocoton" => Color::rgb(0x3b, 0x25, 0x1e),
        "sakura" => Color::rgb(0x3a, 0x22, 0x2d),
        "caramelo" => Color::rgb(0x3a, 0x2b, 0x1c),
        _ => Color::rgb(0x0d, 0x0d, 0x0e),
    };
    let borde = match nombre {
        "medianoche" => Color(120.0 / 255.0, 150.0 / 255.0, 255.0 / 255.0, 0.18),
        "cristal" => Color(1.0, 1.0, 1.0, 0.18),
        "lavanda" => Color(190.0 / 255.0, 165.0 / 255.0, 255.0 / 255.0, 0.22),
        "melocoton" => Color(1.0, 180.0 / 255.0, 145.0 / 255.0, 0.22),
        "sakura" => Color(1.0, 170.0 / 255.0, 205.0 / 255.0, 0.22),
        "caramelo" => Color(1.0, 205.0 / 255.0, 140.0 / 255.0, 0.22),
        _ => Color(1.0, 1.0, 1.0, 0.09),
    };
    Tema {
        fondo,
        texto: claro,
        suave: Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.84),
        apagado: Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.55),
        borde,
    }
}

/// Monitor donde va la isla y cuándo cambió (para no recolocar en cada sondeo).
#[derive(Clone, Default, PartialEq)]
struct MonitorDestino { clave: String, x: i32, y: i32, w: i32, h: i32, /* centro de la isla, de 0 a 1 */ sitio: f32 }

/// El monitor elegido por `island_monitor` dentro de la lista `displays` del estado.
/// «all» deja la isla compacta de Rust en el principal (las demás pantallas siguen en HTML).
fn monitor_de(v: &Valor) -> Option<MonitorDestino> {
    let mon = v.get("islandMonitor").texto();
    let disps = v.get("displays").lista();
    if disps.is_empty() { return None; }
    let elegido = if let Some(rest) = mon.strip_prefix("disp:") {
        rest.parse::<usize>().ok().and_then(|i| disps.get(i))
    } else {
        disps.iter().find(|d| d.get("primary").bool_o(false))
    };
    let d = elegido.or_else(|| disps.first())?;
    let x = d.get("x").num().unwrap_or(0.0).clamp(-1e5, 1e5) as i32;
    let y = d.get("y").num().unwrap_or(0.0).clamp(-1e5, 1e5) as i32;
    let w = d.get("width").num().unwrap_or(0.0).clamp(-1e5, 1e5) as i32;
    let h = d.get("height").num().unwrap_or(0.0).clamp(-1e5, 1e5) as i32;
    // islandPos: a la izquierda, a la derecha y en los bordes la dibuja la isla de Electron
    let sitio = match v.get("islandPos").texto() { "centro-izq" => 0.25, "centro-der" => 0.75, _ => 0.5 };
    Some(MonitorDestino { clave: format!("{mon}:{x}:{y}:{w}:{h}:{sitio}"), x, y, w, h, sitio })
}

fn ciudad_clima(v: &Valor) -> Option<(String, f64, f64)> {
    let c = v.get("weatherCity");
    if c.es_nulo() { return None; }
    let lat = c.get("lat").num()?;
    let lon = c.get("lon").num()?;
    Some((c.get("name").texto().to_string(), lat, lon))
}

/// Pide el tiempo actual a open-meteo (el mismo servicio que usa la isla HTML).
fn pedir_clima(lat: f64, lon: f64) -> Option<Clima> {
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code&timezone=auto&forecast_days=1");
    let (c, b) = crate::http::get_url(&url);
    if c != 200 { return None; }
    let txt = String::from_utf8_lossy(&b);
    let v = json::leer(&txt);
    let cur = v.get("current");
    let temp = cur.get("temperature_2m").num()? as f32;
    let code = cur.get("weather_code").num().unwrap_or(0.0) as i32;
    let icono = match code { 0 => "☀", 1..=2 => "⛅", 3 => "☁", 4..=48 => "🌫", 49..=57 => "🌦", 58..=67 => "🌧", 68..=77 => "❄", 78..=82 => "🌧", _ => "⛈" };
    Some(Clima { icono: icono.to_string(), temp })
}

pub(crate) fn hex(h: &str) -> Option<Color> {
    let h = h.trim().trim_start_matches('#');
    if h.len() != 6 { return None; }
    Some(Color::rgb(u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?))
}

/// Colores de marca de las apps conocidas (BRAND_CATALOG de la isla HTML): (palabras, color, segundo color).
const MARCAS: &[(&[&str], &str, &str)] = &[
    (&["claude", "anthropic"], "#e07a4f", "#3b82f6"),
    (&["chatgpt", "openai"], "#10a37f", "#7dd3fc"),
    (&["antigravity", "gemini"], "#4f8cff", "#a855f7"),
    (&["visual studio code", "vscode", "code.exe"], "#2f9bf0", "#1e40af"),
    (&["notion"], "#e5e7eb", "#64748b"),
    (&["whatsapp"], "#25d366", ""), (&["discord"], "#5865f2", ""), (&["telegram"], "#29b6f6", ""),
    (&["instagram"], "#e4405f", ""), (&["spotify"], "#1db954", ""), (&["youtube"], "#ff0033", ""),
    (&["twitch"], "#9146ff", ""), (&["gmail", "google mail"], "#ea4335", ""),
    (&["outlook", "thunderbird", "correo", "mail"], "#0a84ff", ""), (&["teams", "slack"], "#7c6ff6", ""),
    (&["steam"], "#66c0f4", ""), (&["xbox"], "#22c55e", ""), (&["brave"], "#fb542b", ""),
    (&["chrome", "edge", "firefox", "opera", "vivaldi"], "#4285f4", ""), (&["messenger", "facebook"], "#0084ff", ""),
    (&["code", "orca", "terminal", "powershell", "nega", "notch"], "#3ddc97", ""),
];

fn marca(app: &str) -> Option<(Color, Color)> {
    let a = app.to_lowercase();
    MARCAS.iter().find(|(p, _, _)| p.iter().any(|x| a.contains(x))).and_then(|(_, c, c2)| {
        let c = hex(c)?;
        Some((c, hex(c2).unwrap_or(c)))
    })
}

pub(crate) fn fuente_de(clave: &str) -> String {
    match clave {
        "instrument" => "Instrument Sans",
        "nunito" => "Nunito",
        "quicksand" => "Quicksand",
        "comfortaa" => "Comfortaa",
        _ => "Segoe UI Variable Text",
    }.to_string()
}

/// Regla por app «ocultar»: manda la primera que coincide con la ventana activa, como en la isla HTML.
fn regla_de(v: &Valor) -> String {
    let exe = v.get("fgExe").texto().to_lowercase();
    v.get("appRules").lista().iter()
        .find(|r| { let e = r.get("exe").texto().to_lowercase(); !e.is_empty() && exe.contains(&e) })
        .map_or(String::new(), |r| r.get("mode").texto().to_string())
}

/// Apps en las que el corazón sabe guardar la canción (las que solo reproducen, como YouTube, no lo enseñan).
fn con_favoritos(exe: &str) -> bool { exe.rsplit(['\\', '/']).next().map_or(false, |x| x.eq_ignore_ascii_case("spotify.exe")) }

/// ¿Toca enseñar la canción encima de un juego? Con un vídeo a pantalla completa no: taparía lo que se está viendo.
fn canta_en_juego(v: &Valor) -> bool {
    const VIDEO: [&str; 14] = ["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "iexplore", "vlc", "mpc-hc", "mpc-hc64", "mpv", "wmplayer", "spotify", "microsoft.media.player"];
    let exe = v.get("fgExe").texto().to_lowercase();
    let m = v.get("media");
    v.get("gameLyrics").bool_o(false) && v.get("fgFull").bool_o(false) && regla_de(v).is_empty()
        && m.get("playing").bool_o(false) && !m.get("title").texto().is_empty()
        && !VIDEO.contains(&exe.trim_end_matches(".exe"))
}

/// Las medidas elegidas en Ajustes para la franja de rendimiento.
fn franja_de(v: &Valor) -> Vec<(&'static str, String, Option<f32>)> {
    let st = v.get("stats");
    let barras = v.get("hudBars").bool_o(false);
    let n = |k: &str| st.get(k).num().filter(|x| x.is_finite());
    let mut r = Vec::new();
    for (clave, dato, rotulo) in [("hudCpu", "cpu", "CPU"), ("hudGpu", "gpu", "GPU"), ("hudRam", "ram", "RAM")] {
        if !v.get(clave).bool_o(true) { continue; }
        if let Some(p) = n(dato) { r.push((rotulo, format!("{} %", p.round()), Some(p as f32).filter(|_| barras))); }
    }
    let red = |b: f64| if v.get("netUnit").texto() == "Mbps" { format!("{:.1} Mb", b * 8.0 / 1e6) } else { format!("{:.1} MB", b / 1_048_576.0) }.replace('.', ",");
    if v.get("hudNet").bool_o(false) { r.push(("↓", red(n("netDown").unwrap_or(0.0)), None)); }
    if v.get("hudUp").bool_o(false) { r.push(("↑", red(n("netUp").unwrap_or(0.0)), None)); }
    if v.get("hudClock").bool_o(false) { r.push(("", clock_str(v.get("clock").texto()), None)); }
    if r.is_empty() { r.push(("CPU", format!("{} %", n("cpu").unwrap_or(0.0).round()), None)); }
    r
}

/// Texto de un aviso, vacío si solo repite el nombre de la app o el título.
fn cuerpo_util(cuerpo: &str, app: &str, titulo: &str) -> String {
    let b = cuerpo.trim();
    let k = b.to_lowercase();
    if k == app.trim().to_lowercase() || k == titulo.trim().to_lowercase() { String::new() } else { b.to_string() }
}

fn leer_datos(v: &Valor) -> Datos {
    let m = v.get("media");
    let musica = if m.get("title").texto().is_empty() { None } else {
        Some(Musica {
            titulo: m.get("title").texto().to_string(),
            artista: m.get("artist").texto().to_string(),
            sonando: m.get("playing").bool_o(false),
            // artKey puede venir como número (80741991) o como texto
            arte: if m.get("hasArt").verdad() {
                let k = m.get("artKey");
                if !k.texto().is_empty() { k.texto().to_string() } else { k.num().map(|n| format!("{n}")).unwrap_or_default() }
            } else { String::new() },
            app: m.get("app").texto().to_string(),
            exe: m.get("exe").texto().to_string(),
            pos: m.get("position").num().unwrap_or(0.0),
            dur: m.get("duration").num().unwrap_or(0.0),
            pos_at: m.get("posAt").num().unwrap_or(0.0),
            letra: String::new(), letra_t0: 0.0, letra_fin: 0.0, letra_pal: Default::default(),
        })
    };
    // letra de la canción que suena (sincronizada o texto plano), solo si está encendida
    let clave_media = musica.as_ref().map(|m| format!("{}|{}", m.titulo, m.artista)).unwrap_or_default();
    let letras = if v.get("lyrics").verdad() { leer_letras(v.get("lyricsData"), &clave_media) } else { None };
    let audio = v.get("audio");
    let forma_abierta = { let x = v.get("shapeOpen").texto(); if x.is_empty() { "muesca".to_string() } else { x.to_string() } };
    let stats = v.get("stats");
    let tema = tema_de(v.get("theme").texto());
    let avisos = v.get("notifs").lista().iter().take(60).map(|n| Aviso {
        id: format!("{}-{}", match n.get("id") { Valor::Num(x) => format!("{x}"), o => o.texto().to_string() }, n.get("time").num().unwrap_or(0.0)),
        app: n.get("app").texto().to_string(),
        aumid: n.get("aumid").texto().to_string(),
        titulo: n.get("title").texto().to_string(),
        cuerpo: cuerpo_util(n.get("body").texto(), n.get("app").texto(), n.get("title").texto()),
        icono: n.get("icon").texto().to_string(),
        hora: n.get("time").num().unwrap_or(0.0),
    }).collect();
    let ev = v.get("events").idx(0);
    let vivo = {
        let o = v.get("obs");
        let acts: Vec<&Valor> = v.get("activities").lista().iter().filter(|x| !x.get("done").bool_o(false)).collect();
        let agente = v.get("activities").lista().iter().find(|x| x.get("kind").texto() == "agent" && x.get("waiting").bool_o(false));
        let a = v.get("audio");
        let tm = v.get("timers").idx(0);
        EnVivo {
            luz: v.get("nightlightWarnActive").texto().to_string(),
            obs: if o.get("connected").bool_o(false) && (o.get("recording").bool_o(false) || o.get("streaming").bool_o(false)) {
                let rec = o.get("recording").bool_o(false);
                Some((rec, o.get("paused").bool_o(false), o.get("scene").texto().to_string(), o.get(if rec { "recTime" } else { "streamTime" }).texto().to_string()))
            } else { None },
            agente: agente.map(|x| (x.get("app").texto().to_string(), x.get("status").texto().to_string())),
            mic: if a.get("micMuted").bool_o(false) { Some(a.get("micSince").num().unwrap_or_else(ahora_unix)) } else { None },
            actividad: acts.first().map(|x| (x.get("title").texto().to_string(), x.get("status").texto().to_string(), x.get("since").num().unwrap_or_else(ahora_unix), x.get("icon").texto().to_string())),
            alarma: v.get("ringing").bool_o(false),
            temporizador: if tm.es_nulo() { None } else { Some((tm.get("text").texto().to_string(), tm.get("at").num().unwrap_or(0.0))) },
            crono_llamada: v.get("callTimer").bool_o(true),
        }
    };
    Datos {
        vivo,
        escala: (v.get("islandScale").num().unwrap_or(100.0) as f32 / 100.0).clamp(0.6, 1.6),
        esquina: (v.get("cornerScale").num().unwrap_or(100.0) as f32 / 100.0).clamp(0.3, 2.0),
        fuente: fuente_de(v.get("font").texto()),
        fuente_datos: None,
        colores_icono: Vec::new(),
        acento: hex(v.get("accent").texto()).unwrap_or_default(),
        titulo_cerrada: v.get("closedTitle").bool_o(true),
        musica_viva: v.get("liveMusic").bool_o(true),
        regla: regla_de(v),
        oculta: !v.get("island").bool_o(true) || (v.get("hideInFullscreen").bool_o(true) && v.get("fgFull").bool_o(false) && regla_de(v) != "hud" && !canta_en_juego(v)) || regla_de(v) == "hide",
        retraso_abrir: v.get("openDelay").num().map(|x| x.clamp(0.0, 600.0) as u32).unwrap_or(140),
        forma_reposo: { let b = v.get("mode").texto(); let x = v.get("shapeIdle").texto(); (if x.is_empty() { if b.is_empty() { "flotante" } else { b } } else { x }).to_string() },
        forma_ventana: { let b = v.get("mode").texto(); let x = v.get("shapeWindowed").texto(); (if x.is_empty() { if b.is_empty() { "flotante" } else { b } } else { x }).to_string() },
        forma_max: { let x = v.get("shapeMax").texto(); if !x.is_empty() { x.to_string() } else if v.get("slimWhenMax").bool_o(true) { "slim".into() } else { v.get("mode").texto().to_string() } },
        fg_grande: v.get("fgBig").bool_o(false),
        juego: canta_en_juego(v),
        guardada: (v.get("like").get("n").num().unwrap_or(0.0) as i64, v.get("like").get("ok").bool_o(false)),
        fg_ventana: !v.get("fgExe").texto().is_empty(),
        hueco: v.get("topGap").num().unwrap_or(6.0) as f32,
        ancho_fino: v.get("slimWidth").num().unwrap_or(142.0) as f32,
        cristal: v.get("liquidGlass").bool_o(true),
        opacidad: (v.get("glassOpacity").num().unwrap_or(88.0) as f32 / 100.0).clamp(0.2, 1.0),
        intensidad: (v.get("glassIntensity").num().unwrap_or(22.0) as f32 / 100.0).clamp(0.0, 1.0),
        color_cristal: hex(v.get("glassColor").texto()).unwrap_or(Color::rgb(255, 255, 255)),
        tema: tema.fondo,
        texto: tema.texto,
        suave: if v.get("highContrast").bool_o(false) { tema.suave.mezcla(tema.texto, 0.55) } else { tema.suave },
        apagado: if v.get("highContrast").bool_o(false) { tema.apagado.mezcla(tema.texto, 0.45) } else { tema.apagado },
        borde: if v.get("highContrast").bool_o(false) { tema.borde.mezcla(tema.texto, 0.35) } else { tema.borde },
        idle: { let s = v.get("idleShow").texto(); if s.is_empty() { "time_only".into() } else { s.to_string() } },
        hud_cpu: v.get("hudCpu").bool_o(false),
        cpu: stats.get("cpu").num().unwrap_or(0.0) as f32,
        ram: stats.get("ram").num().unwrap_or(0.0) as f32,
        reloj24: v.get("clock24").texto().to_string(),
        temp_unit: v.get("tempUnit").texto().to_string(),
        clima: None,
        letras,
        monitor: monitor_de(v),
        server_time: v.get("serverTime").num().unwrap_or(0.0),
        musica,
        avisos,
        mudo: audio.get("muted").bool_o(false),
        mic_mudo: audio.get("micMuted").bool_o(false),
        // «Altavoces (Realtek…)» → «Altavoces»
        salida: { let t = audio.get("deviceName").texto(); t.split(" (").next().unwrap_or("").trim().to_string() },
        temporizador_id: match v.get("timers").idx(0).get("id") { Valor::Num(x) => format!("{x}"), Valor::Nulo => String::new(), o => format!("\"{}\"", escapar_json(o.texto())) },
        min_enfoque: v.get("focusMin").num().unwrap_or(25.0),
        rueda_al_reves: v.get("invertScroll").bool_o(false),
        recordatorios: v.get("timers").lista().iter().map(|t| (match t.get("id") { Valor::Num(x) => format!("{x}"), o => format!("\"{}\"", escapar_json(o.texto())) }, t.get("text").texto().to_string(), t.get("at").num().unwrap_or(0.0))).collect(),
        min_descanso: v.get("breakMin").num().unwrap_or(5.0),
        clips_lista: v.get("clipLayout").texto() == "lista",
        archivos: archivos::leer_archivos(v),
        wid: widgets::leer(v),
        movil: archivos::leer_movil(v),
        carpeta_movil: v.get("received").texto().to_string(), carpeta_estante: v.get("shelf").texto().to_string(),
        fragmentos: v.get("clipSnippets").lista().iter().map(|x| (x.get("title").texto().to_string(), x.get("text").texto().to_string())).collect(),
        clips: None,
        accesos: (0..6).map(|k| leer_acceso(v.get("launcherSlots").idx(k), k)).collect(),
        tareas: v.get("activities").lista().iter().take(40).map(|a| Tarea {
            titulo: a.get("title").texto().into(), app: a.get("app").texto().into(), estado: a.get("status").texto().into(),
            icono: a.get("icon").texto().into(), desde: a.get("since").num().unwrap_or(0.0), hecha: a.get("done").bool_o(false), espera: a.get("waiting").bool_o(false),
        }).collect(),
        fichas: v.get("tiles").lista().iter().map(|t| {
            let x = |k: &str| match t.get(k) { Valor::Num(n) => format!("{n}"), o => o.texto().to_string() };
            (x("id"), x("title"), x("value"), x("state"))
        }).collect(),
        obs: { let o = v.get("obs"); o.get("connected").bool_o(false).then(|| ObsBarra { escena: o.get("scene").texto().into(), graba: o.get("recording").bool_o(false), directo: o.get("streaming").bool_o(false), tiempo: o.get("recTime").texto().into() }) },
        controles: None,
        no_molestar: v.get("notifDnd").bool_o(false),
        avisos_isla: v.get("notifIsland").bool_o(true),
        ritmo: if v.get("reduceMotion").bool_o(false) { 0.0 } else { match v.get("animSpeed").texto() { "relaxed" => 0.55, "fast" => 1.9, _ => 1.0 } },
        esconder: v.get("hideUntilHover").bool_o(false),
        texto_grande: match v.get("textSize").texto() { "large" => 1.08, "xlarge" => 1.13, _ => 1.0 },
        reposo_izq: v.get("idleAlign").texto() == "izquierda",
        franja: if v.get("hudStripOn").bool_o(false) || regla_de(v) == "hud" { franja_de(v) } else { Vec::new() },
        franja_fondo: v.get("hudBgStyle").texto().to_string(),
        franja_letra: match v.get("hudFontSize").texto() { "pequena" => 10.5, "mediana" => 13.5, _ => 12.0 },
        pixeles: v.get("visualizer").texto() == "pixeles",
        al_abrir: v.get("openTabMode").texto().to_string(),
        mic_avisa: v.get("micHud").bool_o(true),
        bateria: stats.get("battery").get("percent").num().filter(|_| v.get("hudBattery").bool_o(true)).map(|p| (stats.get("battery").get("plugged").verdad(), p as i32)),
        gota: v.get("notifStyle").texto() == "gota",
        callados: v.get("notifMuted").pares().iter().filter_map(|(k, t)| Some((k.to_string(), t.num()?))).collect(),
        aviso_seg: v.get("notifDuration").num().unwrap_or(6.0).clamp(2.0, 15.0),
        hora_exacta: v.get("notifExactTime").bool_o(false),
        avisos_ok: v.get("notifOk").bool_o(true),
        eventos_top: ev.get("time").num().unwrap_or(0.0),
        evento_texto: ev.get("text").texto().to_string(),
        escala_abierta: (v.get("islandOpenScale").num().unwrap_or(100.0) as f32 / 100.0).clamp(0.6, 1.6),
        forma_abierta,
        tabs_ocultas: v.get("tabsHidden").lista().iter().map(|x| x.texto().to_string()).filter(|x| !x.is_empty()).collect(),
        lyrics_on: v.get("lyrics").verdad(),
        music_tint_on: if v.get("musicTint").es_nulo() { true } else { v.get("musicTint").verdad() },
        volumen: audio.get("volume").num().map(|x| x.clamp(0.0, 100.0) as f32).unwrap_or(100.0),
        vol_app: audio.get("appAudio").get("volume").num().or_else(|| audio.get("volume").num()).map(|x| x.clamp(0.0, 100.0) as f32).unwrap_or(100.0),
        progress_dots: { let ps = v.get("progressStyle").texto(); ps.is_empty() || ps == "pixeles" },
        arte: None,
        fondo: None,
        iconos: Vec::new(),
    }
}

/// Estado de la pestaña de música abierta (altura y disposición).
#[derive(Clone, Copy, Default, PartialEq)]
struct InfoAbierta { has: bool, sinc: bool, panel: bool }

/// Lo que se está arrastrando con el ratón en la isla abierta.
#[derive(Clone, Copy, PartialEq)]
enum Arrastre { Seek, Vol, Nivel(usize) }

/// Caja en coordenadas lógicas de la isla abierta (464 px de ancho, origen arriba a la izquierda).
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct R { x: f32, y: f32, w: f32, h: f32 }
impl R {
    fn contiene(&self, x: f32, y: f32) -> bool { x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h }
    fn centro(&self) -> (f32, f32) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
}

/// Pasa de coordenadas lógicas de la isla abierta a píxeles de la ventana (DIPs).
#[derive(Clone, Copy)]
struct Esc { ox: f32, oy: f32, s: f32 }
impl Esc {
    fn x(&self, x: f32) -> f32 { self.ox + x * self.s }
    fn y(&self, y: f32) -> f32 { self.oy + y * self.s }
    fn l(&self, v: f32) -> f32 { v * self.s }
    fn r(&self, b: R) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { rect(self.x(b.x), self.y(b.y), self.w(b.w), self.h(b.h)) }
    fn w(&self, v: f32) -> f32 { v * self.s }
    fn h(&self, v: f32) -> f32 { v * self.s }
}

const W_ABIERTO: f32 = 464.0;
/// Orden de las pestañas; sus iconos están en `trazos.rs`.
const TABS: [&str; 11] = ["music", "notifs", "activity", "shelf", "clip", "widgets", "remind", "controls", "calls", "launcher", "phone"];
const TINTE_DEFECTO: Color = Color::rgb(0x3d, 0xdc, 0x97);

/// Todo lo que ocupa la isla abierta en la pestaña de música, en coordenadas lógicas.
struct LayoutAbierto {
    h: f32,
    tabs: Vec<(&'static str, R)>,
    settings: R,
    aa: R, tinte: R,
    prev: R, play: R, next: R,
    seek: R, vol_area: R, vol: R, cora: R,
    art: R, badge: R,
    lyr: R,
    seek_y: f32, bottom_y: f32,
    info: InfoAbierta,
}

/// Primeras líneas de la letra sin tiempos (hasta 3).
fn sueltas(letras: Option<&Letras>) -> Vec<String> { letras.map_or(Vec::new(), |l| l.plano.iter().take(3).cloned().collect()) }

fn layout_abierto(d: &Datos, info: InfoAbierta, letras: Option<&Letras>) -> LayoutAbierto {
    let info = if !info.has || !d.lyrics_on { InfoAbierta { has: info.has, ..Default::default() } } else { info };
    let h = if !info.has { 244.0 } else if !info.panel { 204.0 } else if info.sinc { 336.0 } else { 268.0 };
    // pestañas visibles + ajustes, centradas en el ancho interior (padding 0 32px)
    let vis: Vec<&'static str> = TABS.iter().copied().filter(|k| !d.tabs_ocultas.iter().any(|x| x == k)).collect();
    let n = vis.len() + 1;
    let total = n as f32 * 22.0 + (n as f32 - 1.0) * 2.0 + 8.0;
    let mut x = 14.0 + 32.0 + ((372.0 - total) / 2.0).max(0.0);
    let mut tabs = Vec::new();
    for k in vis {
        tabs.push((k, R { x, y: 8.0, w: 22.0, h: 22.0 }));
        x += 24.0;
    }
    x += 8.0;
    let settings = R { x, y: 8.0, w: 22.0, h: 22.0 };
    let aa = R { x: 403.0, y: 40.0, w: 21.0, h: 21.0 };
    let tinte = R { x: 429.0, y: 40.0, w: 21.0, h: 21.0 };
    let mut art = R::default();
    let mut badge = R::default();
    let mut prev = R::default();
    let mut play = R::default();
    let mut next = R::default();
    let mut lyr = R::default();
    let mut fin_musica = 40.0;
    if info.has && info.sinc {
        art = R { x: 14.0, y: 42.0, w: 124.0, h: 124.0 };
        badge = R { x: 119.0, y: 147.0, w: 24.0, h: 24.0 };
        prev = R { x: 14.0, y: 221.5, w: 28.0, h: 28.0 };
        play = R { x: 60.0, y: 219.5, w: 32.0, h: 32.0 };
        next = R { x: 110.0, y: 221.5, w: 28.0, h: 28.0 };
        lyr = R { x: 146.0, y: 72.0, w: 310.0, h: 201.0 };
        fin_musica = 273.0;
    } else if info.has && info.panel {
        art = R { x: 30.0, y: 42.0, w: 80.0, h: 80.0 };
        badge = R { x: 91.0, y: 103.0, w: 24.0, h: 24.0 };
        prev = R { x: 22.0, y: 128.0, w: 28.0, h: 28.0 };
        play = R { x: 54.0, y: 126.0, w: 32.0, h: 32.0 };
        next = R { x: 90.0, y: 128.0, w: 28.0, h: 28.0 };
        lyr = R { x: 140.0, y: 126.0, w: 310.0, h: 96.0 };
        let nl = sueltas(letras).len();
        let alto_lyr = if nl > 0 { 2.0 + 17.0 + (nl as f32 - 1.0) * 18.0 } else { 2.0 + 18.0 };
        fin_musica = 126.0 + alto_lyr.max(34.0);
    } else if info.has {
        art = R { x: 14.0, y: 42.0, w: 82.0, h: 82.0 };
        badge = R { x: 77.0, y: 105.0, w: 24.0, h: 24.0 };
        prev = R { x: 324.0, y: 65.0, w: 36.0, h: 36.0 };
        play = R { x: 366.0, y: 62.0, w: 42.0, h: 42.0 };
        next = R { x: 414.0, y: 65.0, w: 36.0, h: 36.0 };
        fin_musica = 42.0 + 82.0;
    }
    let seek_y = if info.has { fin_musica + 12.0 } else { 0.0 };
    let seek = R { x: 14.0, y: seek_y, w: 436.0, h: 16.0 };
    let bottom_y = if info.has { seek_y + 16.0 + 8.0 } else { 0.0 };
    let vol = R { x: 187.5, y: bottom_y + 6.0, w: 112.0, h: 3.0 };
    let cora = R { x: 314.0, y: bottom_y - 4.0, w: 26.0, h: 23.0 };
    let vol_area = R { x: 160.0, y: bottom_y - 3.0, w: 144.0, h: 22.0 };
    LayoutAbierto { h, tabs, settings, aa, tinte, prev, play, next, seek, vol_area, vol, cora, art, badge, lyr, seek_y, bottom_y, info }
}

// ---- pestaña de avisos ----
const AV_Y: f32 = 78.0;      // dónde empieza la lista
const AV_PASO: f32 = 58.0;   // alto de cada fila con su hueco
const AV_VISTAS: usize = 4;  // filas a la vista; el resto, con la rueda
const AV_NOMOLESTAR: R = R { x: 401.0, y: 42.0, w: 24.0, h: 24.0 };
const AV_VACIAR: R = R { x: 428.0, y: 42.0, w: 24.0, h: 24.0 };

const AV_MENSAJE: f32 = 24.0; // alto de cada mensaje de un grupo abierto

/// Avisos del mismo chat (o de la misma app con el mismo título), juntos como en el móvil.
/// `y` y `alto` son de la tarjeta dentro de la lista; `ab` = 0 plegado, 1 abierto.
struct Grupo { clave: String, cuales: Vec<usize>, y: f32, alto: f32, ab: f32 }
fn clave_grupo(a: &Aviso) -> String { format!("{}|{}|{}", a.app, a.aumid, if a.titulo.is_empty() { a.id.as_str() } else { a.titulo.trim() }) }

/// Los grupos en orden: primero el del aviso más reciente.
fn grupos_de(avisos: &[Aviso], abierto: impl Fn(&str) -> f32) -> Vec<Grupo> {
    let mut v: Vec<Grupo> = Vec::new();
    let mut donde: HashMap<String, usize> = HashMap::new();
    for (k, a) in avisos.iter().enumerate() {
        let c = clave_grupo(a);
        let n = *donde.entry(c.clone()).or_insert_with(|| { v.push(Grupo { clave: c, cuales: Vec::new(), y: 0.0, alto: 0.0, ab: 0.0 }); v.len() - 1 });
        v[n].cuales.push(k);
    }
    let mut y = 0.0;
    for g in &mut v {
        g.y = y;
        g.ab = if g.cuales.len() > 1 { abierto(&g.clave).clamp(0.0, 1.0) } else { 0.0 };
        // abierto, los mensajes empiezan donde estaba el último
        g.alto = AV_PASO - 6.0 + g.ab * ((g.cuales.len() - 1) as f32 * AV_MENSAJE + 4.0);
        y += g.alto + 6.0;
    }
    v
}
fn largo_avisos(g: &[Grupo]) -> f32 { g.last().map_or(0.0, |x| x.y + x.alto + 6.0) }
fn alto_avisos(largo: f32) -> f32 { if largo <= 0.0 { 244.0 } else { AV_Y + largo.min(AV_VISTAS as f32 * AV_PASO) + 8.0 } }
fn tope_avisos(largo: f32) -> f32 { (largo - AV_VISTAS as f32 * AV_PASO).max(0.0) }

/// Lo que hay bajo el ratón con la lista desplazada `desp`: el grupo y, si está abierto, cuál de sus mensajes.
fn aviso_en(x: f32, y: f32, desp: f32, g: &[Grupo]) -> Option<(usize, Option<usize>)> {
    if !(14.0..=450.0).contains(&x) || y < AV_Y || y >= AV_Y + AV_VISTAS as f32 * AV_PASO { return None; }
    let q = y - AV_Y + desp;
    let n = g.iter().position(|a| q >= a.y && q <= a.y + a.alto)?;
    let dentro = q - g[n].y - 25.0;
    let k = (g[n].ab > 0.5 && dentro >= 0.0).then(|| ((dentro / AV_MENSAJE) as usize).min(g[n].cuales.len() - 1));
    Some((n, k))
}
/// «ahora», «5 min», «3 h», «2 d», o la hora exacta si así está en Ajustes.
fn hace(hora: f64, exacta: bool, reloj24: &str) -> String {
    let seg = (ahora_unix() - hora).max(0.0);
    if exacta {
        let t = unsafe { GetLocalTime() };
        let hoy = t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
        let q = (hoy - seg as i64).rem_euclid(86400);
        return hora_str((q / 3600) as u16, (q % 3600 / 60) as u16, reloj24);
    }
    if seg < 60.0 { "ahora".into() } else if seg < 3600.0 { format!("{} min", (seg / 60.0) as i64) }
    else if seg < 86400.0 { format!("{} h", (seg / 3600.0) as i64) } else { format!("{} d", (seg / 86400.0) as i64) }
}

/// Dibuja la lista de avisos de la isla abierta. `entra` (0 a 1) es el fundido al cambiar de pestaña.
fn pintar_avisos(l: &Lienzo, d: &Datos, tonos: &HashMap<String, (Color, Option<Color>)>, grupos: &HashMap<String, Muelle>, e: Esc, rb: Option<(f32, f32)>, desp: f32, entra: f32) {
    let (fuente, s, texto, apagado) = (d.fuente.as_str(), e.s, d.texto, d.apagado);
    let n = d.avisos.len();
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    let sub = if sobre(AV_NOMOLESTAR) { if d.no_molestar { "Pulsa para volver a recibir avisos en la isla".to_string() } else { "No molestar: se guardan aquí, pero no saltan".to_string() } }
        else if sobre(AV_VACIAR) && n > 0 { "Vaciar la lista".into() }
        else if d.no_molestar { "No molestar activado".into() }
        else if n > 0 { format!("{n}") } else { String::new() };
    l.texto_con(fuente, "Avisos", rect(e.x(18.0), e.y(43.0), e.l(60.0), e.l(22.0)), 14.0 * s, 700, texto, Alinear::Izq);
    l.texto_con(fuente, &sub, rect(e.x(74.0), e.y(44.0), e.l(320.0), e.l(22.0)), 11.5 * s, 400, apagado, Alinear::Izq);
    for (r, g, on, hay) in [(AV_NOMOLESTAR, '\u{E708}', d.no_molestar, true), (AV_VACIAR, '\u{E74D}', false, n > 0)] {
        if !hay { continue; }
        if on || sobre(r) { l.caja(e.r(r), 8.0 * s, if on { d.acento.alfa(0.22) } else { texto.alfa(0.08) }); }
        l.simbolo(g, e.r(r), 12.5 * s, if on { d.acento } else if sobre(r) { texto } else { texto.alfa(0.6) });
    }
    if n == 0 {
        let (t, b) = if d.avisos_ok { ("Sin avisos", "Cuando te llegue un WhatsApp, un correo o un mensaje de Discord, saldrá aquí.") }
            else { ("Windows no deja leer los avisos", "Actívalo en Configuración → Privacidad → Notificaciones.") };
        l.icono_linea("notifs", rect(e.x(W_ABIERTO / 2.0 - 13.0), e.y(104.0), e.l(26.0), e.l(26.0)), 24.0 * s, texto.alfa(0.6), 1.6);
        l.texto_con(fuente, t, rect(e.x(14.0), e.y(138.0), e.l(436.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, b, rect(e.x(14.0), e.y(159.0), e.l(436.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    }
    let ahora = crate::reloj::ahora();
    let gs = grupos_de(&d.avisos, |c| grupos.get(c).map_or(0.0, |m| m.valor_en(ahora)));
    let largo = largo_avisos(&gs);
    let alto = largo.min(AV_VISTAS as f32 * AV_PASO);
    let bajo = rb.and_then(|(x, y)| aviso_en(x, y, desp, &gs));
    l.recortar(rect(e.x(10.0), e.y(AV_Y), e.l(444.0), e.l(alto)));
    for (orden, (n, g)) in gs.iter().enumerate().skip_while(|(_, g)| g.y + g.alto < desp).take_while(|(_, g)| g.y < desp + alto).enumerate() {
        let a = &d.avisos[g.cuales[0]];
        let varios = g.cuales.len() > 1;
        // cada tarjeta entra un poco después que la de encima
        let q = (entra * 1.6 - orden as f32 * 0.15).clamp(0.0, 1.0);
        let y = AV_Y + g.y - desp + 8.0 * (1.0 - q);
        let c = marca(&a.app).map(|c| c.0).or_else(|| tonos.get(&a.icono).map(|c| c.0)).unwrap_or(d.acento);
        let encima = matches!(bajo, Some((b, None)) if b == n);
        l.caja(e.r(R { x: 14.0, y, w: 436.0, h: g.alto }), 14.0 * s, texto.alfa(if encima { 0.10 } else { 0.05 } * q));
        let caja = e.r(R { x: 24.0, y: y + 10.0, w: 32.0, h: 32.0 });
        if let Some(b) = l.imagen_guardada(&format!("icono:{}", a.icono)) { l.imagen(&b, caja, q); }
        else {
            l.caja(caja, 9.0 * s, c.alfa(0.22 * q));
            let ini: String = a.app.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
            l.texto_con(fuente, &ini, caja, 12.0 * s, 800, c.alfa(q), Alinear::Centro);
        }
        let t = hace(a.hora, d.hora_exacta, &d.reloj24);
        let dcha = if a.app.is_empty() || a.app == a.titulo { t } else { format!("{} · {t}", a.app) };
        // cuántos hay y la flecha que se da la vuelta al abrir
        let hueco = if varios {
            let cuantos = g.cuales.len().to_string();
            let an = (l.medir_con(fuente, &cuantos, 11.0 * s, 700) / s + 12.0).max(18.0);
            let p = R { x: 422.0 - an, y: y + 8.5, w: an, h: 18.0 };
            l.caja(e.r(p), 9.0 * s, c.alfa(0.24 * q));
            l.texto_con(fuente, &cuantos, e.r(p), 11.0 * s, 700, texto.alfa(q), Alinear::Centro);
            let (fx, fy, m) = (433.0, y + 17.5, 2.2 * (1.0 - 2.0 * g.ab));
            for lado in [-1.0, 1.0] { l.linea(e.x(fx + 4.0 * lado), e.y(fy - m), e.x(fx), e.y(fy + m), texto.alfa(0.6 * q), 1.5 * s); }
            an + 24.0
        } else { 0.0 };
        let an = (l.medir_con(fuente, &dcha, 11.0 * s, 400) / s + 2.0).min(170.0);
        l.texto_con(fuente, &dcha, rect(e.x(440.0 - hueco - an), e.y(y + 9.0), e.l(an), e.l(17.0)), 11.0 * s, 400, apagado.alfa(q), Alinear::Der);
        let titulo = if a.titulo.is_empty() { &a.app } else { &a.titulo };
        l.texto_con(fuente, titulo, rect(e.x(68.0), e.y(y + 8.0), e.l(362.0 - hueco - an), e.l(18.0)), 13.5 * s, 650, texto.alfa(q), Alinear::Izq);
        let una = |k: usize| d.avisos[k].cuerpo.split_whitespace().collect::<Vec<_>>().join(" ");
        if g.ab > 0.0 { l.recortar(e.r(R { x: 14.0, y, w: 436.0, h: g.alto })); }
        for (m, k) in g.cuales.iter().enumerate() {
            // plegado solo se ve el último; al abrir los demás bajan desde él
            let op = if m == 0 { 1.0 } else { ((g.ab - 0.25) / 0.75).clamp(0.0, 1.0) };
            if op <= 0.0 { break; }
            let my = y + 26.0 + m as f32 * AV_MENSAJE * g.ab + if g.ab > 0.0 { 2.0 * g.ab } else { 0.0 };
            if my > AV_Y + alto || my + AV_MENSAJE < AV_Y { continue; }
            if bajo == Some((n, Some(m))) { l.caja(e.r(R { x: 62.0, y: my - 3.0, w: 382.0, h: AV_MENSAJE - 1.0 }), 8.0 * s, texto.alfa(0.09 * op * q)); }
            let cuando = hace(d.avisos[*k].hora, d.hora_exacta, &d.reloj24);
            let ah = if g.ab > 0.0 { l.medir_con(fuente, &cuando, 10.5 * s, 400) / s + 8.0 } else { 0.0 };
            if g.ab > 0.0 { l.texto_con(fuente, &cuando, rect(e.x(438.0 - ah), e.y(my), e.l(ah), e.l(17.0)), 10.5 * s, 400, apagado.alfa(0.8 * g.ab * op * q), Alinear::Der); }
            l.texto_con(fuente, &una(*k), rect(e.x(68.0), e.y(my), e.l(372.0 - ah * g.ab), e.l(17.0)), 12.5 * s, 400, texto.alfa(0.72 * op * q), Alinear::Izq);
        }
        if g.ab > 0.0 { l.fin_recorte(); }
    }
    l.fin_recorte();
    pulgar(l, e, texto, AV_Y, alto, tope_avisos(largo), desp);
}

// ---- pestaña del lanzador ----
#[derive(Clone, Default, PartialEq, Debug)]
struct Acceso { nombre: String, ruta: String, icono: String }
fn leer_acceso(v: &Valor, k: usize) -> Acceso {
    let ruta = v.get("path").texto().trim().to_string();
    let baja = ruta.to_lowercase();
    let web = baja.starts_with("http://") || baja.starts_with("https://");
    // sin nombre puesto: el de la web o el del archivo
    let auto = if web {
        let sitio = baja.split("://").nth(1).unwrap_or("").split(['/', '?', ':']).next().unwrap_or("");
        let n = sitio.strip_prefix("www.").unwrap_or(sitio).split('.').next().unwrap_or("");
        n.chars().next().map(|c| c.to_uppercase().collect::<String>() + &n[c.len_utf8()..]).unwrap_or_default()
    } else {
        let n = ruta.rsplit(['/', '\\']).next().unwrap_or("");
        match n.rsplit_once('.') { Some((a, e)) if ["exe", "lnk", "url"].contains(&e.to_lowercase().as_str()) => a.to_string(), _ => n.to_string() }
    };
    let puesto = v.get("label").texto().trim();
    let nombre = if !puesto.is_empty() { puesto.to_string() } else if !auto.is_empty() { auto } else { format!("Espacio {}", k + 1) };
    let icono = if ruta.is_empty() { String::new() } else if web { format!("/api/favicon?slot={k}&v={}", codificar_url(&ruta)) } else { format!("/api/appicon?p={}", codificar_url(&ruta)) };
    Acceso { nombre, ruta, icono }
}
const LA_ALTO: f32 = 220.0;
fn la_hueco(k: usize) -> R { R { x: 14.0 + (k % 3) as f32 * 147.33, y: 44.0 + (k / 3) as f32 * 83.0, w: 141.33, h: 77.0 } }

fn pintar_lanzador(l: &Lienzo, d: &Datos, e: Esc, rb: Option<(f32, f32)>, entra: f32) {
    let (fuente, s, texto, apagado) = (d.fuente.as_str(), e.s, d.texto, d.apagado);
    for (k, a) in d.accesos.iter().enumerate().take(6) {
        let b = la_hueco(k);
        let q = (entra * 1.6 - (k % 3 + k / 3) as f32 * 0.15).clamp(0.0, 1.0);
        let y = b.y + 8.0 * (1.0 - q);
        let caja = e.r(R { y, ..b });
        let encima = rb.map_or(false, |(x, y)| b.contiene(x, y));
        let cx = b.x + b.w / 2.0;
        if a.ruta.is_empty() {
            l.borde(caja, 14.0 * s, texto.alfa(if encima { 0.22 } else { 0.11 } * q), 1.0 * s);
            l.simbolo('\u{E710}', rect(e.x(cx - 12.0), e.y(y + 18.0), e.l(24.0), e.l(20.0)), 13.0 * s, apagado.alfa(q * if encima { 1.0 } else { 0.6 }));
            l.texto_con(fuente, if encima { "Añadir en Ajustes" } else { "Vacío" }, rect(e.x(b.x + 6.0), e.y(y + 44.0), e.l(b.w - 12.0), e.l(16.0)), 11.0 * s, 400, apagado.alfa(q * if encima { 1.0 } else { 0.6 }), Alinear::Centro);
            continue;
        }
        l.caja(caja, 14.0 * s, texto.alfa(if encima { 0.13 } else { 0.06 } * q));
        let lado = if encima { 32.0 } else { 30.0 };
        let ic = e.r(R { x: cx - lado / 2.0, y: y + 27.0 - lado / 2.0, w: lado, h: lado });
        if let Some(b) = l.imagen_guardada(&format!("icono:{}", a.icono)) { l.imagen(&b, ic, q); }
        else {
            l.caja(ic, 9.0 * s, texto.alfa(0.12 * q));
            l.texto_con(fuente, &a.nombre.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default(), ic, 14.0 * s, 700, texto.alfa(q), Alinear::Centro);
        }
        l.texto_con(fuente, &a.nombre, rect(e.x(b.x + 8.0), e.y(y + 51.0), e.l(b.w - 16.0), e.l(17.0)), 11.5 * s, 600, texto.alfa(q), Alinear::Centro);
    }
}

// ---- pestaña de actividad ----
#[derive(Clone, Default, PartialEq)]
struct Tarea { titulo: String, app: String, estado: String, icono: String, desde: f64, hecha: bool, espera: bool }
#[derive(Clone, Default, PartialEq)]
struct ObsBarra { escena: String, graba: bool, directo: bool, tiempo: String }
const AC_AGENTE: R = R { x: 340.0, y: 42.0, w: 110.0, h: 24.0 };
const AC_GRABAR: R = R { x: 250.0, y: 83.0, w: 104.0, h: 26.0 };
const AC_DIRECTO: R = R { x: 360.0, y: 83.0, w: 84.0, h: 26.0 };
/// Dónde empieza la lista y cuántas filas se ven, según haya barra de OBS y fichas.
fn ac_lista(d: &Datos) -> (f32, usize) {
    let y = AV_Y + if d.obs.is_some() { 42.0 } else { 0.0 } + if d.fichas.is_empty() { 0.0 } else { 34.0 };
    (y, if y > AV_Y { 3 } else { AV_VISTAS })
}
fn alto_actividad(d: &Datos) -> f32 {
    let (y, vis) = ac_lista(d);
    if d.tareas.is_empty() { y + 166.0 } else { y + d.tareas.len().min(vis) as f32 * AV_PASO + 8.0 }
}
fn ac_ficha(d: &Datos, k: usize) -> R {
    let n = d.fichas.len().clamp(1, 4) as f32;
    let w = (436.0 - (n - 1.0) * 6.0) / n;
    R { x: 14.0 + k as f32 * (w + 6.0), y: ac_lista(d).0 - 34.0, w, h: 28.0 }
}
/// Tiempo corto como el de la isla HTML: «0:42», «12:05», «1:02:03».
fn dura(seg: f64) -> String {
    let t = seg.max(0.0) as i64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

fn pintar_actividad(l: &Lienzo, d: &Datos, e: Esc, rb: Option<(f32, f32)>, desp: f32, entra: f32) {
    let (fuente, s, texto, apagado, acento) = (d.fuente.as_str(), e.s, d.texto, d.apagado, d.acento);
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    let ambar = Color::rgb(0xff, 0xc8, 0x57);
    let rojo = Color::rgb(0xff, 0x6b, 0x6b);
    let pastilla = |r: R, t: &str, c: Color| {
        l.caja(e.r(r), 9.0 * s, texto.alfa(if sobre(r) { 0.16 } else { 0.08 }));
        l.texto_con(fuente, t, e.r(r), 11.5 * s, 600, c, Alinear::Centro);
    };
    l.texto_con(fuente, "Actividad", rect(e.x(18.0), e.y(43.0), e.l(80.0), e.l(22.0)), 14.0 * s, 700, texto, Alinear::Izq);
    let n = d.tareas.len();
    if n > 0 { l.texto_con(fuente, &n.to_string(), rect(e.x(90.0), e.y(44.0), e.l(60.0), e.l(22.0)), 11.5 * s, 400, apagado, Alinear::Izq); }
    pastilla(AC_AGENTE, "Abrir asistente", texto);
    if let Some(o) = &d.obs {
        l.caja(e.r(R { x: 14.0, y: AV_Y, w: 436.0, h: 36.0 }), 12.0 * s, texto.alfa(0.05));
        l.circulo(e.x(30.0), e.y(AV_Y + 18.0), 4.5 * s, rojo.alfa(if o.graba || o.directo { 1.0 } else { 0.35 }));
        l.texto_con(fuente, "OBS", rect(e.x(42.0), e.y(AV_Y + 8.0), e.l(34.0), e.l(20.0)), 12.5 * s, 700, texto, Alinear::Izq);
        l.texto_con(fuente, &o.escena, rect(e.x(76.0), e.y(AV_Y + 8.0), e.l(168.0), e.l(20.0)), 12.0 * s, 400, apagado, Alinear::Izq);
        let g = if o.graba { format!("Detener {}", o.tiempo.split('.').next().unwrap_or("")) } else { "Grabar".into() };
        pastilla(AC_GRABAR, g.trim(), if o.graba { rojo } else { texto });
        pastilla(AC_DIRECTO, if o.directo { "Fin directo" } else { "Directo" }, if o.directo { rojo } else { texto });
    }
    for (k, (_, t, v, est)) in d.fichas.iter().enumerate().take(4) {
        let b = ac_ficha(d, k);
        let c = match est.as_str() { "warn" => ambar, "err" => rojo, _ => texto };
        l.caja(e.r(b), 9.0 * s, c.alfa(if sobre(b) { 0.14 } else { 0.07 }));
        // al pasar el ratón se ve que un clic la quita
        let t = if sobre(b) { "Quitar".to_string() } else { format!("{t}  {v}") };
        l.texto_con(fuente, &t, e.r(R { x: b.x + 8.0, w: b.w - 16.0, ..b }), 11.5 * s, 500, c, Alinear::Centro);
    }
    let (y0, vis) = ac_lista(d);
    if n == 0 {
        l.icono_linea("activity", rect(e.x(W_ABIERTO / 2.0 - 13.0), e.y(y0 + 26.0), e.l(26.0), e.l(26.0)), 24.0 * s, texto.alfa(0.6), 1.6);
        l.texto_con(fuente, "Nada trabajando ahora", rect(e.x(14.0), e.y(y0 + 60.0), e.l(436.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, "Los agentes de IA y las descargas en marcha saldrán aquí.", rect(e.x(14.0), e.y(y0 + 81.0), e.l(436.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    }
    let alto = n.min(vis) as f32 * AV_PASO;
    l.recortar(rect(e.x(10.0), e.y(y0), e.l(444.0), e.l(alto)));
    let primera = (desp / AV_PASO).max(0.0) as usize;
    let ahora = ahora_unix();
    for (k, a) in d.tareas.iter().enumerate().skip(primera).take(vis + 1) {
        let q = (entra * 1.6 - (k - primera) as f32 * 0.15).clamp(0.0, 1.0);
        let y = y0 + k as f32 * AV_PASO - desp + 8.0 * (1.0 - q);
        let caja = e.r(R { x: 14.0, y, w: 436.0, h: AV_PASO - 6.0 });
        l.caja(caja, 14.0 * s, if a.espera { ambar.alfa(0.12 * q) } else { texto.alfa(0.05 * q) });
        let ic = e.r(R { x: 24.0, y: y + 10.0, w: 32.0, h: 32.0 });
        if let Some(b) = l.imagen_guardada(&format!("icono:{}", clave_icono_actividad(&a.icono))) { l.imagen(&b, ic, q); }
        else {
            l.caja(ic, 9.0 * s, acento.alfa(0.22 * q));
            let ini: String = a.app.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
            l.texto_con(fuente, &ini, ic, 12.0 * s, 800, acento.alfa(q), Alinear::Centro);
        }
        l.texto_con(fuente, &dura(ahora - a.desde), rect(e.x(370.0), e.y(y + 9.0), e.l(70.0), e.l(17.0)), 11.5 * s, 500, apagado.alfa(q), Alinear::Der);
        l.texto_con(fuente, &format!("{} · {}", a.titulo, a.app), rect(e.x(68.0), e.y(y + 8.0), e.l(296.0), e.l(18.0)), 13.5 * s, 650, texto.alfa(q), Alinear::Izq);
        let ce = if a.espera { ambar } else if a.hecha { apagado } else { acento };
        l.texto_con(fuente, &a.estado, rect(e.x(68.0), e.y(y + 26.0), e.l(372.0), e.l(17.0)), 12.5 * s, 400, ce.alfa(q), Alinear::Izq);
    }
    l.fin_recorte();
    pulgar(l, e, texto, y0, alto, n.saturating_sub(vis) as f32 * AV_PASO, desp);
}
/// Marca de por dónde va una lista larga.
fn pulgar(l: &Lienzo, e: Esc, texto: Color, y0: f32, alto: f32, tope: f32, desp: f32) {
    if tope <= 0.0 { return; }
    let hb = (alto * alto / (alto + tope)).max(24.0);
    l.caja(e.r(R { x: 455.0, y: y0 + (alto - 6.0 - hb) * (desp / tope).clamp(0.0, 1.0), w: 3.0, h: hb }), 1.5 * e.s, texto.alfa(0.28));
}

// ---- escribir dentro de la isla ----
/// Casilla de texto de una línea. Solo hay una a la vez (la de la pestaña abierta).
#[derive(Default)]
struct Campo { texto: Vec<char>, pos: usize, activo: bool, alto: Option<u16>, multi: bool }
impl Campo {
    fn valor(&self) -> String { self.texto.iter().collect() }
    fn mete(&mut self, t: &str) {
        for c in t.replace("\r\n", "\n").chars().map(|c| if (c == '\n' && !self.multi) || c == '\t' { ' ' } else { c }).filter(|c| !c.is_control() || *c == '\n') {
            if self.texto.len() >= if self.multi { 20000 } else { 300 } { break; }
            self.texto.insert(self.pos, c);
            self.pos += 1;
        }
    }
    /// Una unidad UTF-16 de WM_CHAR; los emojis llegan en dos mitades.
    fn letra(&mut self, u: u16) {
        if (0xD800..0xDC00).contains(&u) { self.alto = Some(u); return; }
        let par: Vec<u16> = self.alto.take().into_iter().chain([u]).collect();
        self.mete(&String::from_utf16_lossy(&par));
    }
    /// Principio de la palabra que hay a la izquierda del cursor.
    fn palabra(&self) -> usize {
        let mut p = self.pos;
        while p > 0 && self.texto[p - 1] == ' ' { p -= 1; }
        while p > 0 && self.texto[p - 1] != ' ' { p -= 1; }
        p
    }
    fn tecla(&mut self, vk: u16, ctrl: bool) {
        match vk {
            0x08 => { let p = if ctrl { self.palabra() } else { self.pos.saturating_sub(1) }; self.texto.drain(p..self.pos); self.pos = p; }
            0x2E => if self.pos < self.texto.len() { self.texto.remove(self.pos); },
            0x25 => self.pos = if ctrl { self.palabra() } else { self.pos.saturating_sub(1) },
            0x27 => self.pos = (self.pos + 1).min(self.texto.len()),
            0x24 => self.pos = 0,
            0x23 => self.pos = self.texto.len(),
            _ => {}
        }
    }
    fn vacia(&mut self) { self.texto.clear(); self.pos = 0; }
}
fn pintar_campo(l: &Lienzo, d: &Datos, e: Esc, r: R, c: &Campo, pista: &str, encima: bool) {
    let (fuente, s) = (d.fuente.as_str(), e.s);
    l.caja(e.r(r), 10.0 * s, d.texto.alfa(if c.activo { 0.12 } else if encima { 0.10 } else { 0.07 }));
    if c.activo { l.borde(e.r(r), 10.0 * s, d.acento.alfa(0.7), 1.2 * s); }
    let (x, ancho, tam) = (e.x(r.x + 11.0), e.l(r.w - 22.0), 12.5 * s);
    if c.texto.is_empty() { l.texto_con(fuente, pista, rect(x, e.y(r.y), ancho, e.h(r.h)), tam, 400, d.apagado, Alinear::Izq); }
    // si no cabe, se desplaza para que el cursor quede siempre a la vista
    let hasta: String = c.texto[..c.pos].iter().collect();
    let cur = l.medir_con(fuente, &hasta, tam, 400);
    let corre = (cur - ancho).max(0.0);
    l.recortar(rect(x - 1.0, e.y(r.y), ancho + 3.0, e.h(r.h)));
    let t = c.valor();
    l.texto_con(fuente, &t, rect(x - corre, e.y(r.y), l.medir_con(fuente, &t, tam, 400) + 20.0, e.h(r.h)), tam, 400, d.texto, Alinear::Izq);
    if c.activo { l.caja(rect(x - corre + cur, e.y(r.y + r.h / 2.0 - 8.0), 1.4 * s, 16.0 * s), 0.7 * s, d.acento); }
    l.fin_recorte();
}

// ---- pestaña de recordatorios ----
const RE_ALTO: f32 = 206.0;
const RE_CAMPO: R = R { x: 14.0, y: 44.0, w: 214.0, h: 32.0 };
const RE_RAPIDOS: [(&str, f64); 5] = [("5 min", 5.0), ("10 min", 10.0), ("15 min", 15.0), ("30 min", 30.0), ("1 h", 60.0)];
fn re_rapido(k: usize) -> R { R { x: 14.0 + (k % 3) as f32 * 72.67, y: 84.0 + (k / 3) as f32 * 32.0, w: 68.67, h: 27.0 } }
const RE_MENOS: R = R { x: 14.0, y: 154.0, w: 30.0, h: 34.0 };
const RE_MAS: R = R { x: 98.0, y: 154.0, w: 30.0, h: 34.0 };
const RE_MINUTOS: R = R { x: 14.0, y: 154.0, w: 114.0, h: 34.0 };
const RE_EMPEZAR: R = R { x: 134.0, y: 154.0, w: 94.0, h: 34.0 };
const RE_PASO: f32 = 48.0;
const RE_VISTAS: usize = 3;
fn re_fila(k: usize, desp: f32) -> R { R { x: 240.0, y: 44.0 + k as f32 * RE_PASO - desp, w: 210.0, h: 42.0 } }
fn re_quitar(k: usize, desp: f32) -> R { let f = re_fila(k, desp); R { x: f.x + f.w - 30.0, y: f.y + 9.0, w: 24.0, h: 24.0 } }

fn pintar_recordatorios(l: &Lienzo, d: &Datos, campo: &Campo, minutos: f64, e: Esc, rb: Option<(f32, f32)>, desp: f32, entra: f32) {
    let (fuente, s, texto, apagado, acento) = (d.fuente.as_str(), e.s, d.texto, d.apagado, d.acento);
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    pintar_campo(l, d, e, RE_CAMPO, campo, "¿Qué te recuerdo? (opcional)", sobre(RE_CAMPO));
    let enfoque = format!("Enfoque {}", d.min_enfoque);
    for k in 0..6 {
        let b = re_rapido(k);
        let t = RE_RAPIDOS.get(k).map(|x| x.0).unwrap_or(&enfoque);
        l.caja(e.r(b), 9.0 * s, if k == 5 { acento.alfa(if sobre(b) { 0.30 } else { 0.18 }) } else { texto.alfa(if sobre(b) { 0.14 } else { 0.07 }) });
        l.texto_con(fuente, t, e.r(b), 11.0 * s, 500, if k == 5 { acento } else { texto }, Alinear::Centro);
    }
    l.caja(e.r(RE_MINUTOS), 11.0 * s, texto.alfa(0.07));
    for (b, g) in [(RE_MENOS, '\u{E738}'), (RE_MAS, '\u{E710}')] {
        if sobre(b) { l.caja(e.r(b), 11.0 * s, texto.alfa(0.10)); }
        l.simbolo(g, e.r(b), 10.5 * s, texto.alfa(if sobre(b) { 1.0 } else { 0.7 }));
    }
    l.texto_con(fuente, &format!("{minutos} min"), e.r(RE_MINUTOS), 12.5 * s, 600, texto, Alinear::Centro);
    l.caja(e.r(RE_EMPEZAR), 11.0 * s, acento.alfa(if sobre(RE_EMPEZAR) { 1.0 } else { 0.88 }));
    l.texto_con(fuente, "Empezar", e.r(RE_EMPEZAR), 12.5 * s, 700, Color::rgb(0x06, 0x24, 0x17), Alinear::Centro);
    let n = d.recordatorios.len();
    if n == 0 {
        l.icono_linea("remind", rect(e.x(332.0), e.y(74.0), e.l(26.0), e.l(26.0)), 23.0 * s, texto.alfa(0.6), 1.6);
        l.texto_con(fuente, "Sin recordatorios", rect(e.x(240.0), e.y(106.0), e.l(210.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, "Te aviso aquí y en el móvil.", rect(e.x(240.0), e.y(126.0), e.l(210.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    }
    let alto = RE_VISTAS as f32 * RE_PASO;
    l.recortar(rect(e.x(236.0), e.y(44.0), e.l(218.0), e.l(alto)));
    let ahora = ahora_unix();
    for (k, (_, t, at)) in d.recordatorios.iter().enumerate() {
        let b = re_fila(k, desp);
        if b.y > 44.0 + alto || b.y + b.h < 44.0 { continue; }
        let q = (entra * 1.6 - k as f32 * 0.15).clamp(0.0, 1.0);
        l.caja(e.r(b), 13.0 * s, texto.alfa(0.05 * q));
        l.texto_con(fuente, &dura(at - ahora), rect(e.x(b.x + 11.0), e.y(b.y), e.l(62.0), e.h(b.h)), 14.0 * s, 700, acento.alfa(q), Alinear::Izq);
        l.texto_con(fuente, t, rect(e.x(b.x + 74.0), e.y(b.y), e.l(b.w - 108.0), e.h(b.h)), 12.0 * s, 400, texto.alfa(q), Alinear::Izq);
        let x = re_quitar(k, desp);
        if sobre(x) { l.caja(e.r(x), 8.0 * s, texto.alfa(0.12)); }
        l.simbolo('\u{E711}', e.r(x), 9.5 * s, texto.alfa(if sobre(x) { 1.0 } else { 0.5 } * q));
    }
    l.fin_recorte();
    pulgar(l, e, texto, 44.0, alto, n.saturating_sub(RE_VISTAS) as f32 * RE_PASO, desp);
}

// ---- pestaña del portapapeles ----
#[derive(Clone, Default, PartialEq, Debug)]
struct Clip { id: i64, tipo: &'static str, texto: String, rutas: Vec<String>, hora: f64, fijado: bool }
/// La ventana lo tiene levantado mientras la pestaña del portapapeles está abierta.
static CLIPS_ABIERTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn leer_clips(v: &Valor) -> Vec<Clip> {
    v.lista().iter().map(|c| {
        let val = c.get("value");
        let (tipo, texto) = match c.get("type").texto() {
            "files" => ("files", val.lista().iter().map(|f| f.get("name").texto()).collect::<Vec<_>>().join(", ")),
            "image" => { let n = |k: &str| val.get(k).num().map(|x| format!("{x}")).unwrap_or("?".into()); ("image", format!("Imagen · {}×{} px", n("w"), n("h"))) }
            _ => { let t = val.texto().to_string(); let b = t.trim().to_lowercase(); (if (b.starts_with("http://") || b.starts_with("https://")) && !b.contains(char::is_whitespace) { "link" } else { "text" }, t) }
        };
        Clip { id: c.get("id").num().unwrap_or(0.0) as i64, tipo, texto, rutas: c.get("paths").lista().iter().map(|p| p.texto().to_string()).collect(), hora: c.get("time").num().unwrap_or(0.0), fijado: c.get("pinned").bool_o(false) }
    }).collect()
}
const CL_FILTROS: [(&str, &str, f32); 7] = [("all", "Todo", 44.0), ("text", "Texto", 48.0), ("link", "Enlaces", 58.0), ("image", "Imágenes", 66.0), ("files", "Archivos", 62.0), ("pin", "Fijados", 58.0), ("snippets", "Fragmentos", 76.0)];
fn cl_filtro(k: usize) -> R { R { x: 14.0 + CL_FILTROS[..k].iter().map(|f| f.2 + 4.0).sum::<f32>(), y: 77.0, w: CL_FILTROS[k].2, h: 24.0 } }
const CL_CAMPO: R = R { x: 14.0, y: 41.0, w: 318.0, h: 30.0 };
const CL_FORMA: R = R { x: 338.0, y: 41.0, w: 30.0, h: 30.0 };
const CL_LIMPIAR: R = R { x: 374.0, y: 41.0, w: 76.0, h: 30.0 };
const CL_Y: f32 = 109.0;
const CL_ALTO: f32 = 202.0; // lo que se ve de la lista
fn cl_paso(lista: bool) -> f32 { if lista { 40.5 } else { 67.33 } }
/// Lo que se enseña con el filtro y la búsqueda puestos: (título, texto, clip).
fn cl_visibles<'a>(clips: &'a [Clip], fragmentos: &'a [(String, String)], filtro: &str, busca: &str) -> Vec<(&'a str, &'a str, Option<&'a Clip>)> {
    let q = busca.trim().to_lowercase();
    if filtro == "snippets" {
        return fragmentos.iter().filter(|f| q.is_empty() || format!("{} {}", f.0, f.1).to_lowercase().contains(&q)).map(|f| (f.0.as_str(), f.1.as_str(), None)).collect();
    }
    clips.iter().filter(|c| match filtro { "all" => true, "pin" => c.fijado, f => c.tipo == f })
        .filter(|c| q.is_empty() || c.texto.to_lowercase().contains(&q)).map(|c| ("", c.texto.as_str(), Some(c))).collect()
}
fn cl_fijar(y: f32, h: f32) -> R { R { x: 420.0, y: y + h / 2.0 - 12.0, w: 24.0, h: 24.0 } }

fn pintar_clips(l: &Lienzo, d: &Datos, clips: &[Clip], campo: &Campo, filtro: &str, copiado: Option<usize>, e: Esc, rb: Option<(f32, f32)>, desp: f32, entra: f32) {
    let (fuente, s, texto, apagado, acento) = (d.fuente.as_str(), e.s, d.texto, d.apagado, d.acento);
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    pintar_campo(l, d, e, CL_CAMPO, campo, "Buscar…", sobre(CL_CAMPO));
    for (b, on) in [(CL_FORMA, false), (CL_LIMPIAR, false)] { l.caja(e.r(b), 10.0 * s, texto.alfa(if on || sobre(b) { 0.14 } else { 0.07 })); }
    l.simbolo(if d.clips_lista { '\u{E8A9}' } else { '\u{E8FD}' }, e.r(CL_FORMA), 12.0 * s, texto.alfa(0.85));
    l.texto_con(fuente, "Limpiar", e.r(CL_LIMPIAR), 11.5 * s, 500, texto, Alinear::Centro);
    for (k, (id, t, _)) in CL_FILTROS.iter().enumerate() {
        let b = cl_filtro(k);
        let on = *id == filtro;
        if on || sobre(b) { l.caja(e.r(b), 8.0 * s, texto.alfa(if on { 0.93 } else { 0.08 })); }
        l.texto_con(fuente, t, e.r(b), 11.0 * s, if on { 600 } else { 400 }, if on { d.tema } else { apagado }, Alinear::Centro);
    }
    let busca = campo.valor();
    let vis = cl_visibles(clips, &d.fragmentos, filtro, &busca);
    if vis.is_empty() {
        let (t, b) = if !busca.trim().is_empty() { ("No hay nada con ese texto", "Prueba con otra palabra o cambia de filtro.") }
            else if filtro == "snippets" { ("Sin fragmentos", "Añade fragmentos rápidos en Ajustes → Pestañas.") }
            else { ("Nada por aquí", "Copia texto, enlaces, archivos o imágenes con Ctrl+C.") };
        l.icono_linea("clip", rect(e.x(W_ABIERTO / 2.0 - 13.0), e.y(CL_Y + 44.0), e.l(26.0), e.l(26.0)), 23.0 * s, texto.alfa(0.6), 1.6);
        l.texto_con(fuente, t, rect(e.x(14.0), e.y(CL_Y + 78.0), e.l(436.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, b, rect(e.x(14.0), e.y(CL_Y + 99.0), e.l(436.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    }
    let paso = cl_paso(d.clips_lista);
    let h = paso - 6.0;
    l.recortar(rect(e.x(10.0), e.y(CL_Y), e.l(444.0), e.l(CL_ALTO - 4.0)));
    let primera = (desp / paso).max(0.0) as usize;
    for (k, (titulo, t, c)) in vis.iter().enumerate().skip(primera).take((CL_ALTO / paso) as usize + 2) {
        let q = (entra * 1.6 - (k - primera) as f32 * 0.12).clamp(0.0, 1.0);
        let y = CL_Y + k as f32 * paso - desp + 8.0 * (1.0 - q);
        let b = R { x: 14.0, y, w: 436.0, h };
        let encima = sobre(b) && rb.map_or(false, |p| p.1 >= CL_Y);
        let es = copiado == Some(k);
        l.caja(e.r(b), 12.0 * s, if es { acento.alfa(0.18 * q) } else { texto.alfa(if encima { 0.10 } else { 0.05 } * q) });
        let lado = if d.clips_lista { 24.0 } else { 40.0 };
        let ic = e.r(R { x: 22.0, y: y + (h - lado) / 2.0, w: lado, h: lado });
        let tipo = c.map(|c| c.tipo).unwrap_or("text");
        let foto = c.filter(|c| c.tipo == "image").and_then(|c| l.imagen_guardada(&format!("icono:clip:{}", c.id)));
        if let Some(f) = foto {
            // la miniatura entera, sin deformar, dentro de su hueco
            let t = unsafe { f.GetSize() };
            let k = (lado / t.width.max(1.0)).min(lado / t.height.max(1.0));
            let (w2, h2) = (t.width * k, t.height * k);
            l.imagen(&f, e.r(R { x: 22.0 + (lado - w2) / 2.0, y: y + (h - h2) / 2.0, w: w2, h: h2 }), q);
        } else {
            l.caja(ic, 8.0 * s, texto.alfa(0.08 * q));
            l.simbolo(match tipo { "link" => '\u{E71B}', "image" => '\u{E8B9}', "files" => '\u{E8A5}', _ => '\u{E8E9}' }, ic, (lado * 0.38 + 2.0) * s, texto.alfa(0.75 * q));
        }
        let x = 22.0 + lado + 11.0;
        let dcha = if es { if tipo == "files" { "En el Estante".into() } else { "Copiado".to_string() } } else { c.map(|c| hace(c.hora, false, "")).unwrap_or_default() };
        let an = 344.0 - x;
        let limpio = t.split_whitespace().take(60).collect::<Vec<_>>().join(" ");
        let mut filas = if d.clips_lista { vec![limpio] } else { parte_cuerpo(&limpio, |t| l.medir_con(fuente, t, 12.5 * s, 400) <= e.l(an)) };
        if !titulo.is_empty() { filas = vec![titulo.to_string(), filas.join(" ")]; if d.clips_lista { filas.truncate(1); } }
        let alto = filas.len() as f32 * 17.0;
        for (j, f) in filas.iter().enumerate() {
            let fuerte = !titulo.is_empty() && j == 0;
            l.texto_con(fuente, f, rect(e.x(x), e.y(y + (h - alto) / 2.0 + j as f32 * 17.0), e.l(an), e.l(17.0)), 12.5 * s, if fuerte { 650 } else { 400 }, if tipo == "link" { acento.alfa(q) } else { texto.alfa(q * if fuerte { 1.0 } else { 0.86 }) }, Alinear::Izq);
        }
        l.texto_con(fuente, &dcha, rect(e.x(346.0), e.y(y), e.l(70.0), e.l(h)), 11.0 * s, 400, if es { acento.alfa(q) } else { apagado.alfa(q) }, Alinear::Der);
        if let Some(c) = c {
            let p = cl_fijar(y, h);
            if sobre(p) { l.caja(e.r(p), 8.0 * s, texto.alfa(0.12)); }
            if c.fijado || encima { l.simbolo(if c.fijado { '\u{E841}' } else { '\u{E718}' }, e.r(p), 11.5 * s, if c.fijado { acento.alfa(q) } else { texto.alfa(0.7 * q) }); }
        }
    }
    l.fin_recorte();
    pulgar(l, e, texto, CL_Y, CL_ALTO, (vis.len() as f32 * paso - CL_ALTO).max(0.0), desp);
}

// ---- pestaña de controles ----
#[derive(Clone, Default, PartialEq)]
struct Controles { brillo: Option<f32>, noche: bool, energia: String }
/// Lo levanta la ventana cuando quiere brillo, luz nocturna y energía frescos; lo atiende el sondeo.
static PEDIR_CONTROLES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn pedir_controles() {
    PEDIR_CONTROLES.store(true, std::sync::atomic::Ordering::Relaxed);
    *DESPIERTA.0.lock().unwrap() = true;
    DESPIERTA.1.notify_all();
}
const CO_ALTO: f32 = 240.0;
/// Barras verticales: 0 = brillo, 1 = volumen.
fn co_barra(k: usize) -> R { R { x: 14.0 + k as f32 * 58.0, y: 42.0, w: 50.0, h: 184.0 } }
fn co_boton(k: usize) -> R { R { x: 130.0 + (k % 3) as f32 * 108.67, y: 42.0 + (k / 3) as f32 * 75.0, w: 102.66, h: 69.0 } }
fn co_energia(k: usize) -> R { R { x: 133.0 + k as f32 * 105.33, y: 195.0, w: 103.33, h: 28.0 } }
const CO_ENERGIA: [(&str, &str); 3] = [("battery", "Batería"), ("balanced", "Equilibrado"), ("performance", "Rendimiento")];
/// Valor (0 a 100) según la altura del ratón en la barra. El brillo no baja de 10: la pantalla se quedaría a oscuras.
fn co_valor(k: usize, y: f32) -> f32 {
    let b = co_barra(k);
    let min = if k == 0 { 10.0 } else { 0.0 };
    (min + (100.0 - min) * ((b.y + b.h - y) / b.h).clamp(0.0, 1.0)).round()
}

fn pintar_controles(l: &Lienzo, d: &Datos, ctl: &Controles, niveles: [f32; 2], e: Esc, rb: Option<(f32, f32)>, entra: f32) {
    let (fuente, s, texto, apagado) = (d.fuente.as_str(), e.s, d.texto, d.apagado);
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    let q = |n: f32| (entra * 1.5 - n * 0.1).clamp(0.0, 1.0);
    for k in 0..2 {
        let b = co_barra(k);
        let hay = k == 1 || ctl.brillo.is_some();
        let (a, v) = (q(k as f32) * if hay { 1.0 } else { 0.45 }, niveles[k].clamp(0.0, 100.0));
        l.caja(e.r(b), 16.0 * s, texto.alfa(if sobre(b) && hay { 0.12 } else { 0.08 } * a));
        let lleno = b.h * v / 100.0;
        if hay && lleno > 0.5 {
            // el relleno es la misma caja redondeada, recortada a la altura del nivel
            l.recortar(rect(e.x(b.x), e.y(b.y + b.h - lleno), e.l(b.w), e.l(lleno)));
            l.caja(e.r(b), 16.0 * s, texto.alfa(0.93 * a));
            l.fin_recorte();
        }
        let t = if !hay { "--".to_string() } else if k == 1 && d.mudo { "Mudo".into() } else { format!("{}%", v.round() as i32) };
        l.texto_con(fuente, &t, rect(e.x(b.x), e.y(b.y + 7.0), e.l(b.w), e.l(16.0)), 11.0 * s, 700, if hay && v > 86.0 { d.tema.alfa(a) } else { apagado.alfa(a) }, Alinear::Centro);
        let g = if k == 0 { '\u{E706}' } else if d.mudo { '\u{E74F}' } else { '\u{E767}' };
        l.simbolo(g, rect(e.x(b.x), e.y(b.y + b.h - 28.0), e.l(b.w), e.l(20.0)), 15.0 * s, if hay && v > 14.0 { d.tema.alfa(a) } else { texto.alfa(a) });
    }
    let enfoque = !d.temporizador_id.is_empty();
    let salida = if d.salida.is_empty() { "Salida" } else { &d.salida };
    let botones: [(char, &str, &str, u32, bool); 6] = [
        ('\u{E702}', "Bluetooth", "Ajustes", 0x3b82f6, false),
        ('\u{E708}', "Luz nocturna", if ctl.noche { "Activada" } else { "Desactivada" }, 0xf59e0b, ctl.noche),
        ('\u{E916}', "Enfoque", if enfoque { "Activado" } else { "Desactivado" }, 0xa855f7, enfoque),
        ('\u{E74F}', "Silenciar", if d.mudo { "Silenciado" } else { "Con sonido" }, 0xef4444, d.mudo),
        ('\u{E7F6}', "Sonido", salida, 0x64748b, true),
        ('\u{E720}', "Micro", if d.mic_mudo { "Silenciado" } else { "Activado" }, 0x22c55e, !d.mic_mudo),
    ];
    for (k, (g, t, sub, col, on)) in botones.iter().enumerate() {
        let b = co_boton(k);
        let a = q(2.0 + (k % 3) as f32);
        let y = b.y + 6.0 * (1.0 - a);
        let c = Color::rgb((col >> 16) as u8, (col >> 8) as u8, *col as u8);
        let caja = e.r(R { y, ..b });
        l.caja(caja, 14.0 * s, texto.alfa(if sobre(b) { 0.11 } else { 0.06 } * a));
        if *on { l.caja(caja, 14.0 * s, c.alfa(0.18 * a)); }
        let (cx, cy) = (e.x(b.x + 20.0), e.y(y + 19.0));
        l.circulo(cx, cy, 11.5 * s, if *on { c.alfa(a) } else { texto.alfa(0.12 * a) });
        l.simbolo(*g, rect(cx - 11.5 * s, cy - 11.5 * s, 23.0 * s, 23.0 * s), 12.0 * s, if *on { Color::rgb(255, 255, 255).alfa(a) } else { texto.alfa(a) });
        l.texto_con(fuente, t, rect(e.x(b.x + 9.0), e.y(y + 34.0), e.l(b.w - 14.0), e.l(16.0)), 11.5 * s, 600, texto.alfa(a), Alinear::Izq);
        l.texto_con(fuente, sub, rect(e.x(b.x + 9.0), e.y(y + 49.0), e.l(b.w - 14.0), e.l(14.0)), 10.0 * s, 400, apagado.alfa(a), Alinear::Izq);
    }
    let a = q(4.0);
    l.caja(e.r(R { x: 130.0, y: 192.0, w: 320.0, h: 34.0 }), 12.0 * s, texto.alfa(0.06 * a));
    for (k, (id, t)) in CO_ENERGIA.iter().enumerate() {
        let b = co_energia(k);
        let on = ctl.energia == *id;
        if on { l.caja(e.r(b), 9.0 * s, texto.alfa(0.93 * a)); } else if sobre(b) { l.caja(e.r(b), 9.0 * s, texto.alfa(0.07 * a)); }
        l.texto_con(fuente, t, e.r(b), 11.5 * s, if on { 600 } else { 400 }, if on { d.tema.alfa(a) } else { apagado.alfa(a) }, Alinear::Centro);
    }
}

/// Pasa el ratón (DIPs de la ventana) a coordenadas lógicas de la isla abierta.
fn raton_a_base(x: f32, y: f32, ox: f32, oy: f32, s: f32) -> (f32, f32) { ((x - ox) / s, (y - oy) / s) }

pub(crate) fn escapar_json(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"), c if (c as u32) < 32 => o.push_str(&format!("\\u{:04x}", c as u32)), c => o.push(c) }
    }
    o
}

// ---------- estado de la ventana ----------

#[derive(Clone, PartialEq)]
enum Modo {
    Reposo(String),
    Musica(Musica),
    Aviso { titulo: String, cuerpo: String, icono: String, app: String },
    Linea(Linea),
    /// Franja de rendimiento: (rótulo, valor, % para la barrita)
    Franja(Vec<(&'static str, String, Option<f32>)>),
}

/// Reloj local de la canción, copia de `compactPos` de la isla HTML: entre estado y estado el
/// tiempo corre por su cuenta y solo se corrige poco a poco, sin dar saltitos hacia atrás.
#[derive(Clone, Default)]
struct RelojCancion { iniciado: bool, base: f64, falta: f64, manda_hasta: Option<Instant>, en: Option<Instant>, ultimo: Option<f64>, prev_sonando: bool, prev_titulo: String, prev_artista: String }

impl RelojCancion {
    /// Dónde va la canción en ese momento.
    fn en_marcha(&self, t: Instant, sonando: bool) -> f64 {
        if !sonando { return self.base; }
        let dt = self.en.map_or(0.0, |e| t.saturating_duration_since(e).as_secs_f64());
        let ritmo = (self.falta.abs() * 0.5).clamp(0.03, 0.2);
        self.base + dt + self.falta.signum() * (ritmo * dt).min(self.falta.abs())
    }
    /// Salta a `pos` ya, sin esperar a que el reproductor lo confirme.
    fn saltar(&mut self, pos: f64) {
        let t = crate::reloj::ahora();
        self.base = pos; self.falta = 0.0; self.en = Some(t); self.ultimo = None; self.iniciado = true;
        self.manda_hasta = Some(t + Duration::from_millis(1800));
    }
}

/// Canción de prueba por stdin («isla canto Título|Artista|Frase 1|Frase 2») para ver la letra
/// en la compacta sin depender de la música del usuario.
struct PruebaCancion { titulo: String, artista: String, filas: Vec<(f64, String)>, inicio: Instant, total: f64 }

struct Isla {
    lienzo: Option<Lienzo>,
    escala_pantalla: f32,
    datos: Datos,
    modo: Modo,
    ancho: Muelle,
    alto: Muelle,
    radio: Muelle,
    fundido: Muelle,
    cerrada: (f32, f32), // tamaño de la isla cerrada: su contenido se coloca con él mientras se abre o se cierra
    esc: Escena,      // cambio de canción, disposición y botón de la letra
    frase_vieja: (std::sync::Arc<Vec<Canto>>, f32), // la que se acaba de cantar, mientras se va por arriba
    arriba: Muelle,   // hueco con el borde de arriba (flotante)
    orejas: Muelle,   // 1 = muesca con orejas, 0 = píldora
    forma: Forma,
    forzar_forma: Option<Forma>,
    cedida: bool,
    vivo_prueba: Option<EnVivo>,
    cm: RelojCancion,
    letra_fade: Muelle, // fundido de cada frase nueva de la letra
    letra_y: Muelle,    // entrada de la frase desde abajo, como el karaoke
    desliz: Muelle,     // desplazamiento de la frase larga siguiendo lo que se canta
    monitor: MonitorDestino,
    prueba_cancion: Option<PruebaCancion>,
    giro: i32,              // rueda acumulada: los paneles táctiles mandan trocitos
    abierto: bool,
    pestana: &'static str, // «music», «notifs» o «controls»: las que dibuja Rust
    ctl: Controles,
    campo: Campo,
    foco_antes: isize,      // ventana a la que se devuelve el teclado al cerrar
    minutos: f64,           // los del recordatorio a medida
    clips: Vec<Clip>,
    filtro_clip: &'static str,
    copiado: Option<(usize, Instant)>,
    arch: EstadoArchivos,
    wid: EstadoW,
    lla: EstadoL,
    niveles: [Muelle; 2],   // brillo y volumen de la pestaña de controles
    nivel_mio: Instant,     // hasta cuándo manda lo que acaba de mover el usuario
    nivel_envio: Instant,
    pintado: Instant,
    vol_mio: Instant,       // lo mismo para el volumen de la app que suena
    play_mio: Option<(bool, Instant)>, // sonando o en pausa, recién pulsado y sin confirmar
    pest_fade: Muelle,
    forma_cerrada: Forma,
    viaje: f32, // de qué lado entra la pestaña nueva: 1 = derecha, -1 = izquierda, 0 = recién abierta
    grupos: HashMap<String, Muelle>, // grupos de avisos abiertos (1) o cerrándose
    desp: Muelle,           // desplazamiento de la lista de avisos
    apertura: Muelle,     // 0 = compacta, 1 = isla abierta (pestaña de música)
    arrastre: Option<Arrastre>,
    seek_vista: Option<f32>, // 0..1 mientras se arrastra la barra o hasta que llega el estado
    vol_vista: Option<f32>,  // 0..100 mientras se arrastra el volumen
    tinte: Option<Color>,    // color dominante de la carátula
    tinte_clave: String,
    tonos: HashMap<String, (Color, Option<Color>)>,
    raton_en: Option<(f32, f32)>,
    brillo: Muelle, solido: Muelle,   // reflejo que sigue al ratón (0 fuera, 1 encima)
    aviso: Option<(Modo, Instant)>,
    aviso_de: Option<Aviso>, // el aviso de una app que se enseña: con él salen los botones al pasar el ratón
    silenciadas: HashMap<String, Instant>, // recién silenciadas, hasta que el servidor lo devuelva en `callados`
    ultimos: HashMap<String, Vec<Instant>>, // cuándo llegaron los últimos avisos de cada app
    rafaga: usize, // avisos seguidos de la app que se enseña (0 = lo normal)
    en_gota: bool,
    velo: Muelle, // 0 = escondida (hideUntilHover)
    bot_fade: Muelle,
    vistos: HashSet<String>,
    mic_antes: Option<bool>, bat_antes: Option<(bool, bool)>,
    evento_visto: Option<f64>,
    primera: bool,
    region: (i32, i32),
    inicio: Instant,
    raton: bool,
}

thread_local! {
    static I: std::cell::RefCell<Option<Isla>> = const { std::cell::RefCell::new(None) };
}

fn fecha_corta() -> String {
    let t = unsafe { GetLocalTime() };
    const DIAS: [&str; 7] = ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"];
    format!("{} {}", DIAS[(t.wDayOfWeek % 7) as usize], t.wDay)
}

/// ¿Windows está en formato de 24 horas? (LOCALE_ITIME: 1 = 24 h, 0 = 12 h)
fn sistema_24h() -> bool {
    #[link(name = "kernel32")]
    extern "system" { fn GetLocaleInfoEx(locale: *const u16, tipo: u32, buf: *mut u16, largo: i32) -> i32; }
    unsafe {
        let mut buf = [0u16; 4];
        let n = GetLocaleInfoEx(std::ptr::null(), 0x23, buf.as_mut_ptr(), 4);
        !(n > 0 && buf[0] == b'0' as u16)
    }
}

/// La hora como `clockStr` de la isla HTML: "20:05" o "08:05 p. m.".
pub(crate) fn clock_str(reloj24: &str) -> String {
    let t = unsafe { GetLocalTime() };
    hora_str(t.wHour, t.wMinute, reloj24)
}
fn hora_str(hora: u16, minuto: u16, reloj24: &str) -> String {
    let es24 = match reloj24 { "24" => true, "12" => false, _ => sistema_24h() };
    if es24 { format!("{:02}:{:02}", hora, minuto) }
    else {
        let h12 = if hora % 12 == 0 { 12 } else { hora % 12 };
        format!("{:02}:{:02} {}", h12, minuto, if hora < 12 { "a. m." } else { "p. m." })
    }
}

fn hora_y_fecha() -> String { format!("{} · {}", clock_str("sistema"), fecha_corta()) }

/// Temperatura como `fmtTemp` de la isla HTML: "14°" o "57°F".
fn temp_fmt(c: f32, unidad: &str) -> String {
    if unidad == "F" { format!("{}°F", (c * 9.0 / 5.0 + 32.0).round() as i32) } else { format!("{}°", c.round() as i32) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Forma { Muesca, Flotante, Fina }

/// Ancho de una medida de la franja y de su valor. El hueco del valor es fijo («100 %»): así no baila.
fn ancho_medida(l: &Lienzo, d: &Datos, (rotulo, valor, barra): &(&'static str, String, Option<f32>), s: f32) -> (f32, f32) {
    let t = d.franja_letra * s;
    let modelo = if rotulo.len() == 3 && rotulo.is_ascii() { "100 %".to_string() } else { valor.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() };
    let v = l.medir_con(&d.fuente, &modelo, t, 700) + s;
    let r = if rotulo.is_empty() { 0.0 } else { l.medir_con(&d.fuente, rotulo, t, 500) + 5.0 * s };
    (r + v + if barra.is_some() { 29.0 * s } else { 0.0 }, v)
}

/// La forma según lo que hay delante, como `resolveIslandShape` de la isla HTML.
fn forma_de(d: &Datos, aviso: bool) -> Forma {
    let f = |x: &str| if x == "muesca" { Forma::Muesca } else { Forma::Flotante };
    if d.juego { return f(&d.forma_reposo); }
    if d.regla == "slim" { return if aviso { Forma::Flotante } else { Forma::Fina }; }
    if d.fg_grande && d.regla != "hud" {
        if aviso { return if d.forma_max == "muesca" { Forma::Muesca } else { Forma::Flotante }; }
        if d.forma_max == "slim" { return Forma::Fina; }
        return f(&d.forma_max);
    }
    if d.fg_ventana { return f(&d.forma_ventana); }
    f(&d.forma_reposo)
}

/// (ancho, alto, radio) de cada modo y forma, en píxeles lógicos antes de la escala de la isla.
/// Son los tamaños de island.css («tamaños reales», medidos a 1920×1080).
/// Alto que añaden los botones de un aviso al pasar el ratón.
const AV_BOTONES: f32 = 38.0;
/// Avisos de una app en `RAFAGA_SEG` segundos a partir de los que se ofrece silenciarla.
const RAFAGA: usize = 3;
const RAFAGA_SEG: u64 = 30;
#[derive(Clone, Copy, PartialEq, Debug)]
enum BotonAviso { Abrir, Callar(u32), Manana }
/// Botones de un aviso, medidos desde su esquina de arriba a la izquierda cuando ya ha crecido.
/// Con muchos seguidos de la misma app se ofrece silenciarla y durante cuánto tiempo.
fn botones_aviso(w: f32, h: f32, s: f32, rafaga: bool) -> Vec<(R, &'static str, BotonAviso)> {
    let (x, y, alto, hueco) = (70.0 * s, h - (AV_BOTONES + 3.0) * s, 29.0 * s, 8.0 * s);
    let fin = w - 18.0 * s;
    if rafaga {
        let x = x + 64.0 * s; // a la izquierda va escrito «Silenciar»
        let u = (fin - x - 2.0 * hueco) / 4.0;
        return vec![(R { x, y, w: u, h: alto }, "15 min", BotonAviso::Callar(15)),
            (R { x: x + u + hueco, y, w: u, h: alto }, "1 h", BotonAviso::Callar(60)),
            (R { x: x + 2.0 * (u + hueco), y, w: 2.0 * u, h: alto }, "Hasta mañana", BotonAviso::Manana)];
    }
    let an = (fin - x - hueco) / 2.0;
    vec![(R { x, y, w: an, h: alto }, "Abrir", BotonAviso::Abrir), (R { x: x + an + hueco, y, w: an, h: alto }, "Silenciar 1 h", BotonAviso::Callar(60))]
}
/// Minutos que faltan para las 8 de la mañana siguiente.
fn min_hasta_manana(hora: u32, min: u32) -> u32 {
    let ya = hora * 60 + min;
    if ya < 8 * 60 { 8 * 60 - ya } else { 32 * 60 - ya }
}
/// Los avisos de la propia Nega no tienen app que abrir.
fn abrible(a: &Aviso) -> bool { !a.aumid.is_empty() || !(a.app.is_empty() || a.app.eq_ignore_ascii_case("nega")) }
fn abrir_aviso(a: &Aviso) {
    accion(&format!("{{\"a\":\"open_notif\",\"app\":\"{}\",\"aumid\":\"{}\",\"title\":\"{}\",\"body\":\"{}\"}}",
        escapar_json(&a.app), escapar_json(&a.aumid), escapar_json(&a.titulo), escapar_json(&a.cuerpo)));
}

/// Texto de un aviso en una o dos líneas: la primera se corta por palabras y el resto va entero a la
/// segunda (si no cabe, el dibujo le pone «…»). `cabe` dice si un texto entra en el ancho.
fn parte_cuerpo(t: &str, cabe: impl Fn(&str) -> bool) -> Vec<String> {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { return vec![]; }
    if cabe(&t) { return vec![t]; }
    let mut corte = 0;
    for (p, _) in t.match_indices(' ') {
        if !cabe(&t[..p]) { break; }
        corte = p;
    }
    if corte == 0 { return vec![t]; }
    vec![t[..corte].to_string(), t[corte + 1..].to_string()]
}

fn medidas(m: &Modo, d: &Datos, f: Forma) -> (f32, f32, f32) {
    let c = d.esquina;
    match (f, m) {
        (_, Modo::Aviso { .. }) => if f == Forma::Muesca { (400.0, 68.0, 24.0 * c) } else { (410.0, 68.0, 26.0 * c) },
        (Forma::Fina, _) => (d.ancho_fino, 6.0, 3.0),
        // en reposo el ancho depende de lo que se enseña (targetBox de la isla HTML)
        (Forma::Flotante, Modo::Reposo(_)) => match d.idle.as_str() {
            "time_only" => (146.0, 42.0, 21.0),
            "none" if !d.hud_cpu => (146.0, 42.0, 21.0),
            "cpu" => (206.0, 42.0, 21.0),
            _ => (174.0, 42.0, 21.0),
        },
        (Forma::Flotante, Modo::Musica(_)) => (if d.titulo_cerrada { 296.0 } else { 246.0 }, 44.0, 22.0),
        (Forma::Muesca, Modo::Reposo(_)) => match d.idle.as_str() {
            "time_only" => (126.0, 30.0, 14.0 * c),
            "none" if !d.hud_cpu => (126.0, 30.0, 14.0 * c),
            "cpu" => (192.0, 30.0, 14.0 * c),
            _ => (162.0, 30.0, 14.0 * c),
        },
        (Forma::Flotante, Modo::Franja(_)) => (280.0, 36.0, 18.0),
        (Forma::Muesca, Modo::Franja(_)) => (280.0, 30.0, 14.0 * c),
        (Forma::Flotante, Modo::Linea(l)) => (if l.ancha { 330.0 } else { 300.0 }, 44.0, 22.0),
        (Forma::Muesca, Modo::Linea(l)) => (if l.ancha { 330.0 } else { 300.0 }, 30.0, 14.0 * c),
        (Forma::Muesca, Modo::Musica(_)) => (if d.titulo_cerrada { 250.0 } else { 144.0 }, 30.0, 14.0 * c),
    }
}

impl Isla {
    /// Copia de `compactPos`: al llegar un estado nuevo ajusta el reloj local de la canción.
    fn sincronizar_cancion(&mut self) {
        let Some(m) = self.datos.musica.as_ref().map(|x| (x.sonando, x.pos, x.pos_at, x.dur, x.titulo.clone(), x.artista.clone())) else {
            self.cm = RelojCancion::default();
            return;
        };
        let (sonando, pos, pos_at, _dur, titulo, artista) = m;
        let now = crate::reloj::ahora();
        let age = if sonando && pos_at > 0.0 && self.datos.server_time > 0.0 { (self.datos.server_time - pos_at).clamp(0.0, 1.0) } else { 0.0 };
        let fresh = pos + age;
        let pred = if self.cm.iniciado { self.cm.en_marcha(now, self.cm.prev_sonando) } else { fresh };
        let misma = self.cm.iniciado && self.cm.prev_titulo == titulo && self.cm.prev_artista == artista;
        let cerca = (fresh - pred).abs() < 0.8;
        if misma && !cerca && self.cm.manda_hasta.map_or(false, |t| now < t) {
            // se acaba de saltar a otra frase y el reproductor aún cuenta la posición de antes
            self.cm.base = pred; self.cm.falta = 0.0;
        } else if misma && cerca && sonando && self.cm.prev_sonando {
            // el error se recupera yendo un poco más rápido o más despacio, sin saltos ni parones
            self.cm.base = pred; self.cm.falta = fresh - pred;
        } else { self.cm.base = fresh; self.cm.falta = 0.0; self.cm.ultimo = None; }
        self.cm.en = Some(now);
        self.cm.iniciado = true;
        self.cm.prev_sonando = sonando;
        self.cm.prev_titulo = titulo;
        self.cm.prev_artista = artista;
    }

    /// Posición actual de la canción, sin saltitos hacia atrás (como `compactPos`).
    fn pos_cancion(&mut self) -> f64 {
        let Some((sonando, base_en, dur)) = self.datos.musica.as_ref().map(|m| (m.sonando, m.pos, m.dur)) else { return 0.0 };
        let _ = base_en;
        let mut p = self.cm.en_marcha(crate::reloj::ahora(), sonando);
        if sonando {
            if let Some(u) = self.cm.ultimo { if p < u && u - p < 0.8 { p = u; } }
        }
        self.cm.ultimo = Some(p);
        p.min(if dur > 0.0 { dur } else { 99999.0 })
    }

    /// Estado de la pestaña de música abierta: si hay canción, si la letra va sincronizada y si
    /// se enseña el panel de letra (o el reproductor sin letra).
    fn info_abierta(&mut self) -> InfoAbierta {
        if self.pestana != "music" { return InfoAbierta::default(); }
        if let Some(pc) = &self.prueba_cancion {
            let pos = pc.inicio.elapsed().as_secs_f64() % pc.total.max(1.0);
            let l = Letras { filas: pc.filas.clone(), ..Default::default() };
            let over = letras_terminadas(&l, pos);
            let on = self.datos.lyrics_on && !pc.filas.is_empty();
            return InfoAbierta { has: true, sinc: on && !over, panel: on && !over };
        }
        if !self.datos.musica_viva { return InfoAbierta::default(); }
        let Some(m) = self.datos.musica.clone() else { return InfoAbierta::default() };
        let clave = format!("{}|{}", m.titulo, m.artista);
        let l = self.datos.letras.as_ref().filter(|l| l.clave == clave).cloned();
        if !self.datos.lyrics_on { return InfoAbierta { has: true, sinc: false, panel: false }; }
        let Some(l) = l else {
            // buscando la letra de la canción nueva: se queda como estaba para no encoger y volver a crecer
            return if self.esc.espera_letra(&m) && self.esc.info.has { self.esc.info } else { InfoAbierta { has: true, sinc: false, panel: false } };
        };
        let sinc = !sin_letra(&l) && !l.filas.is_empty() && !letras_terminadas(&l, self.pos_cancion());
        let info = InfoAbierta { has: true, sinc, panel: sinc || (l.filas.is_empty() && !sin_letra(&l)) };
        self.esc.info = info;
        info
    }

    /// Canción y letra que enseña la isla abierta (la de prueba por stdin o la de verdad).
    fn cancion_abierta(&self, pos_musica: f64) -> (Option<Musica>, Option<Letras>, f64) {
        if let Some(pc) = &self.prueba_cancion {
            let pos = pc.inicio.elapsed().as_secs_f64() % pc.total.max(1.0);
            let m = Musica { titulo: pc.titulo.clone(), artista: pc.artista.clone(), sonando: true, dur: pc.total, ..Default::default() };
            let l = Letras { clave: format!("{}|{}", m.titulo, m.artista), filas: pc.filas.clone(), sin_letra: pc.filas.is_empty(), ..Default::default() };
            return (Some(m), Some(l), pos);
        }
        if !self.datos.musica_viva { return (None, None, 0.0); }
        let Some(m) = self.datos.musica.clone() else { return (None, None, 0.0); };
        let clave = format!("{}|{}", m.titulo, m.artista);
        let l = self.datos.letras.as_ref().filter(|l| l.clave == clave).cloned();
        (Some(m), l, pos_musica)
    }

    fn pasear_letra(&mut self, pasos: isize) {
        if let Some(x) = self.esc.letra.as_mut() { return x.rueda(pasos); }
        let n = self.cancion_abierta(0.0).1.map_or(0, |x| x.plano.len());
        self.esc.plano_desde = (self.esc.plano_desde as isize + pasos).clamp(0, n.saturating_sub(3) as isize) as usize;
    }

    /// Lleva la canción a ese segundo (clic en una frase o en la barra de progreso).
    fn ir_a_segundo(&mut self, pos: f64) {
        if let Some(pc) = self.prueba_cancion.as_mut() { pc.inicio = Instant::now() - Duration::from_secs_f64(pos.max(0.0)); return; }
        self.cm.saltar(pos);
        accion(&format!("{{\"a\":\"media\",\"v\":\"seek\",\"pos\":{pos:.3}}}"));
    }

    fn duracion_abierta(&self) -> f64 {
        if let Some(pc) = &self.prueba_cancion { return pc.total.max(1.0); }
        self.datos.musica.as_ref().map(|m| m.dur).unwrap_or(0.0)
    }

    /// Al pasar el ratón o hacer clic: la pestaña que dice «Cuando se abre la isla» en Ajustes.
    fn abrir_segun_ajuste(&mut self, h: HWND) {
        if self.abierto { return; }
        let en_aviso = matches!(self.modo, Modo::Aviso { .. });
        let t = match self.datos.al_abrir.as_str() {
            "music" => "music",
            "widgets" => "widgets",
            "activity" => if self.datos.vivo.actividad.is_some() { "activity" } else if self.datos.musica.is_some() { "music" } else { "widgets" },
            _ => self.pestana,
        };
        if t == "widgets" && !en_aviso { pedir_abrir_tab("widgets"); return; } // esa pestaña la dibuja la otra isla
        self.abrir(h);
        if !en_aviso && self.pestana != t { self.poner_pestana(t); self.actualizar(h); }
    }

    /// Abre la isla en la pestaña de música (la dibuja Rust).
    fn abrir(&mut self, h: HWND) {
        if self.abierto { return; }
        unsafe { let _ = KillTimer(Some(h), TEMPORIZADOR + 2); let _ = KillTimer(Some(h), TEMPORIZADOR + 3); }
        self.abierto = true;
        self.arrastre = None;
        // quien pasa el ratón por un aviso quiere ver los avisos
        self.poner_pestana(if matches!(self.modo, Modo::Aviso { .. }) && !self.datos.avisos.is_empty() { "notifs" } else { "music" });
        self.apertura.ir_a(1.0);
        self.actualizar(h);
    }

    fn poner_pestana(&mut self, t: &'static str) {
        let puesto = |x: &str| TABS.iter().position(|k| *k == x).unwrap_or(0) as f32;
        self.viaje = if self.abierto && self.apertura.valor() > 0.5 { (puesto(t) - puesto(self.pestana)).signum() } else { 0.0 };
        self.dejar_widget();
        self.pestana = t;
        self.desp.fijar(0.0);
        self.pest_fade.fijar(0.0);
        if t == "controls" { pedir_controles(); }
        self.campo = Campo::default();
        self.filtro_clip = "all";
        self.copiado = None;
        self.arch.limpiar();
        if t == "phone" { archivos::pedir_qr(); }
        if t == "calls" { self.abrir_llamadas(); } else { llamadas::cerrar(); }
        if t == "widgets" { self.refrescar_widgets(true); }
        CLIPS_ABIERTO.store(t == "clip", std::sync::atomic::Ordering::Relaxed);
        if t == "clip" { *DESPIERTA.0.lock().unwrap() = true; DESPIERTA.1.notify_all(); }
        self.pest_fade.ir_a(1.0);
    }

    /// Mueve el brillo (0) o el volumen (1). Mientras se arrastra se manda como mucho cada 70 ms.
    fn poner_nivel(&mut self, k: usize, v: f32, ya: bool) {
        let ahora = Instant::now();
        self.niveles[k].ir_a(v);
        if k == 0 { self.ctl.brillo = Some(v); } else { self.datos.volumen = v; }
        self.nivel_mio = ahora + Duration::from_millis(1500);
        if ya || ahora.duration_since(self.nivel_envio) > Duration::from_millis(70) {
            self.nivel_envio = ahora;
            accion(&format!("{{\"a\":\"{}\",\"v\":{v}}}", if k == 0 { "brightness" } else { "volume" }));
        }
    }

    fn sobre_volumen(&mut self) -> bool {
        let Some((x, y)) = self.raton_en.filter(|_| self.raton) else { return false };
        let info = self.info_abierta();
        let g = geometria_abierta(self);
        let lay = layout_abierto(&self.datos, info, self.datos.letras.as_ref());
        let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
        lay.info.has && R { x: lay.vol.x - 6.0, y: lay.vol_area.y, w: lay.vol.w + 12.0, h: lay.vol_area.h }.contiene(bx, by)
    }

    /// Volumen de la app que suena (el de la pestaña de música). Se oye mientras se arrastra.
    fn poner_vol_app(&mut self, v: f32, ya: bool) {
        let ahora = Instant::now();
        let v = v.clamp(0.0, 100.0);
        self.datos.vol_app = v;
        self.vol_mio = ahora + Duration::from_millis(1500);
        if ya || ahora.duration_since(self.nivel_envio) > Duration::from_millis(70) {
            self.nivel_envio = ahora;
            let (app, exe) = self.datos.musica.as_ref().map(|m| (m.app.clone(), m.exe.clone())).unwrap_or_default();
            accion(&format!("{{\"a\":\"mediavol\",\"v\":{v:.1},\"app\":\"{}\",\"exe\":\"{}\"}}", escapar_json(&app), escapar_json(&exe)));
        }
    }

    /// Play o pausa: se ve al momento y se pide el estado exacto, no «lo contrario de lo que haya».
    fn play_pausa(&mut self) {
        let pos = self.pos_cancion();
        let Some(m) = self.datos.musica.as_mut() else { return };
        m.sonando = !m.sonando;
        let (suena, app) = (m.sonando, m.app.clone());
        // el tiempo se queda donde está: sin esto daba un saltito al pausar y al seguir
        self.cm.base = pos; self.cm.falta = 0.0; self.cm.en = Some(crate::reloj::ahora()); self.cm.prev_sonando = suena;
        self.play_mio = Some((suena, Instant::now() + Duration::from_millis(1800)));
        accion(&format!("{{\"a\":\"media\",\"v\":\"{}\",\"app\":\"{}\"}}", if suena { "play" } else { "pause" }, escapar_json(&app)));
    }

    /// Un estado que salió antes de que el reproductor obedeciera no le da la vuelta al botón recién pulsado.
    fn respetar_play(&mut self, d: &mut Datos) {
        let Some((suena, hasta)) = self.play_mio else { return };
        let misma = matches!((&d.musica, &self.datos.musica), (Some(a), Some(b)) if a.titulo == b.titulo && a.app == b.app);
        match d.musica.as_mut() {
            Some(m) if misma && m.sonando != suena && Instant::now() < hasta => m.sonando = suena,
            _ => self.play_mio = None,
        }
    }

    /// Clic en la pestaña de controles (lo que no son las barras).
    fn clic_controles(&mut self, x: f32, y: f32) {
        if let Some(k) = (0..6).find(|k| co_boton(*k).contiene(x, y)) {
            match k {
                0 => accion("{\"a\":\"open_settings\",\"what\":\"bluetooth\"}"),
                1 => { self.ctl.noche = !self.ctl.noche; accion("{\"a\":\"nightlight_toggle\"}"); }
                2 => if self.datos.temporizador_id.is_empty() {
                    accion(&format!("{{\"a\":\"timer\",\"min\":{},\"text\":\"Enfoque\"}}", self.datos.min_enfoque));
                } else {
                    accion(&format!("{{\"a\":\"untimer\",\"id\":{}}}", self.datos.temporizador_id));
                },
                3 => { self.datos.mudo = !self.datos.mudo; accion("{\"a\":\"mute\"}"); }
                4 => accion("{\"a\":\"audio_cycle\"}"),
                _ => { self.datos.mic_mudo = !self.datos.mic_mudo; accion("{\"a\":\"mic\"}"); }
            }
        } else if let Some(k) = (0..3).find(|k| co_energia(*k).contiene(x, y)) {
            self.ctl.energia = CO_ENERGIA[k].0.into();
            accion(&format!("{{\"a\":\"power_mode\",\"v\":\"{}\"}}", CO_ENERGIA[k].0));
            pedir_controles();
        }
    }

    /// La isla no roba el teclado nunca, salvo al pulsar en una casilla de texto.
    fn coger_teclado(&mut self, h: HWND) {
        // la ventana de pruebas no le quita el teclado a nadie
        if std::env::var_os("NEGA_ISLA_Y").is_some() { self.campo.activo = true; return; }
        unsafe {
            let f = GetForegroundWindow();
            if f != h { self.foco_antes = f.0 as isize; }
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(h));
        }
        self.campo.activo = true;
    }
    fn soltar_teclado(&mut self) {
        if !self.campo.activo { return; }
        self.campo.activo = false;
        let f = std::mem::take(&mut self.foco_antes);
        if f != 0 { unsafe { let _ = SetForegroundWindow(HWND(f as *mut _)); } }
    }

    fn poner_recordatorio(&mut self, min: f64, enfoque: bool) {
        let t = self.campo.valor();
        let t = if !t.trim().is_empty() { t.trim().to_string() } else if enfoque { format!("Fin del enfoque: descansa {} min", self.datos.min_descanso) } else { "Recordatorio".into() };
        accion(&format!("{{\"a\":\"timer\",\"min\":{min},\"text\":\"{}\"}}", escapar_json(&t)));
        self.campo.vacia();
    }
    fn clic_recordatorios(&mut self, h: HWND, x: f32, y: f32) {
        if RE_CAMPO.contiene(x, y) { self.coger_teclado(h); }
        else if let Some(k) = (0..6).find(|k| re_rapido(*k).contiene(x, y)) {
            match RE_RAPIDOS.get(k) { Some(q) => self.poner_recordatorio(q.1, false), None => self.poner_recordatorio(self.datos.min_enfoque, true) }
        }
        else if RE_MENOS.contiene(x, y) { self.mover_minutos(-5.0); }
        else if RE_MAS.contiene(x, y) { self.mover_minutos(5.0); }
        else if RE_EMPEZAR.contiene(x, y) { self.poner_recordatorio(self.minutos, false); }
        else if y >= 44.0 && y < 44.0 + RE_VISTAS as f32 * RE_PASO {
            let desp = self.desp.valor();
            if let Some(k) = (0..self.datos.recordatorios.len()).find(|k| re_quitar(*k, desp).contiene(x, y)) {
                let q = self.datos.recordatorios.remove(k);
                accion(&format!("{{\"a\":\"untimer\",\"id\":{}}}", q.0));
            }
        }
    }
    fn mover_minutos(&mut self, d: f64) { self.minutos = if d > 0.0 && self.minutos < 5.0 && d >= 5.0 { 5.0 } else { (self.minutos + d).clamp(1.0, 1440.0) }; }

    fn clic_clips(&mut self, h: HWND, x: f32, y: f32) {
        if CL_CAMPO.contiene(x, y) { return self.coger_teclado(h); }
        if CL_FORMA.contiene(x, y) {
            self.datos.clips_lista = !self.datos.clips_lista;
            self.desp.fijar(0.0);
            accion(&format!("{{\"a\":\"set\",\"key\":\"clip_layout\",\"value\":\"{}\"}}", if self.datos.clips_lista { "lista" } else { "tarjetas" }));
            return;
        }
        if CL_LIMPIAR.contiene(x, y) {
            self.clips.retain(|c| c.fijado);
            self.desp.fijar(0.0);
            return accion("POST /api/clip {\"clear\":true}");
        }
        if let Some(k) = (0..CL_FILTROS.len()).find(|k| cl_filtro(*k).contiene(x, y)) { self.filtro_clip = CL_FILTROS[k].0; self.desp.fijar(0.0); return; }
        if !(14.0..=450.0).contains(&x) || y < CL_Y || y > CL_Y + CL_ALTO { return; }
        let paso = cl_paso(self.datos.clips_lista);
        let desp = self.desp.valor();
        let k = ((y - CL_Y + desp) / paso) as usize;
        let elegido = cl_visibles(&self.clips, &self.datos.fragmentos, self.filtro_clip, &self.campo.valor()).get(k).map(|v| (v.1.to_string(), v.2.cloned()));
        let Some((texto, clip)) = elegido else { return };
        if let Some(c) = &clip {
            if cl_fijar(CL_Y + k as f32 * paso - desp, paso - 6.0).contiene(x, y) {
                if let Some(m) = self.clips.iter_mut().find(|m| m.id == c.id) { m.fijado = !c.fijado; }
                return accion(&format!("POST /api/clip {{\"pin\":{},\"value\":{}}}", c.id, !c.fijado));
            }
        }
        match &clip {
            Some(c) if c.tipo == "files" => accion(&format!("{{\"a\":\"shelfadd\",\"paths\":[{}]}}", c.rutas.iter().map(|r| format!("\"{}\"", escapar_json(r))).collect::<Vec<_>>().join(","))),
            Some(c) if c.tipo == "image" => accion(&format!("{{\"a\":\"clip_copy_img\",\"id\":{}}}", c.id)),
            _ => accion(&format!("POST /api/clip {{\"text\":\"{}\"}}", escapar_json(&texto))),
        }
        self.copiado = Some((k, Instant::now()));
    }

    /// Lo que va a ocupar la lista de avisos con los grupos que están abiertos.
    fn largo_avisos(&self) -> f32 { largo_avisos(&grupos_de(&self.datos.avisos, |c| self.grupos.get(c).map_or(0.0, |m| m.objetivo()))) }

    /// Abre o pliega un grupo de avisos.
    fn plegar_grupo(&mut self, clave: &str) {
        let k = self.datos.ritmo;
        self.grupos.retain(|_, m| !(m.quieto() && m.objetivo() == 0.0));
        let m = self.grupos.entry(clave.to_string()).or_insert_with(|| Muelle::new(0.0, 230.0, 1.0));
        if k <= 0.0 { m.ritmo(9000.0, 1.0); } else { m.ritmo(230.0 * k, 1.0); }
        m.ir_a(if m.objetivo() > 0.5 { 0.0 } else { 1.0 });
        let tope = self.tope();
        if self.desp.objetivo() > tope { self.desp.ir_a(tope); }
    }

    /// Cuánto se puede desplazar la lista de la pestaña abierta.
    fn tope(&self) -> f32 {
        match self.pestana {
            "notifs" => tope_avisos(self.largo_avisos()),
            "activity" => self.datos.tareas.len().saturating_sub(ac_lista(&self.datos).1) as f32 * AV_PASO,
            "remind" => self.datos.recordatorios.len().saturating_sub(RE_VISTAS) as f32 * RE_PASO,
            "shelf" => archivos::tope(self.datos.archivos.len()),
            "phone" => if archivos::enseña_codigo(&self.datos, &self.arch) { 0.0 } else { archivos::tope(self.datos.archivos.iter().filter(|f| f.movil).count()) },
            "clip" => (cl_visibles(&self.clips, &self.datos.fragmentos, self.filtro_clip, &self.campo.valor()).len() as f32 * cl_paso(self.datos.clips_lista) - CL_ALTO).max(0.0),
            _ => 0.0,
        }
    }

    /// Clic en la pestaña de actividad.
    fn clic_actividad(&mut self, x: f32, y: f32) {
        if AC_AGENTE.contiene(x, y) {
            use std::io::Write;
            let mut o = std::io::stdout();
            let _ = writeln!(o, "agente");
            let _ = o.flush();
        } else if self.datos.obs.is_some() && AC_GRABAR.contiene(x, y) { accion("{\"a\":\"obs\",\"cmd\":\"rec_toggle\"}"); }
        else if self.datos.obs.is_some() && AC_DIRECTO.contiene(x, y) { accion("{\"a\":\"obs\",\"cmd\":\"stream_toggle\"}"); }
        else if let Some(k) = (0..self.datos.fichas.len().min(4)).find(|k| ac_ficha(&self.datos, *k).contiene(x, y)) {
            let f = self.datos.fichas.remove(k);
            accion(&format!("{{\"a\":\"tile_clear\",\"id\":\"{}\"}}", escapar_json(&f.0)));
        }
    }

    /// Vuelve a la isla compacta.
    fn cerrar(&mut self, h: HWND) {
        if !self.abierto { return; }
        unsafe { let _ = KillTimer(Some(h), TEMPORIZADOR + 3); }
        self.dejar_widget();
        llamadas::cerrar();
        self.soltar_teclado();
        CLIPS_ABIERTO.store(false, std::sync::atomic::Ordering::Relaxed);
        self.abierto = false;
        self.arrastre = None;
        self.apertura.ir_a(0.0);
        self.actualizar(h);
    }

    /// Texto del reposo según `idleShow`: hora, fecha, CPU/RAM, hora y clima o nada.
    fn texto_reposo(&self) -> String {
        let d = &self.datos;
        let hora = clock_str(&d.reloj24);
        let fecha = fecha_corta();
        match d.idle.as_str() {
            "none" => if d.hud_cpu { format!("CPU {}%", d.cpu.round() as i32) } else { String::new() },
            "time_only" => hora,
            "date" => fecha,
            "cpu" => format!("CPU {}% · RAM {}%", d.cpu.round() as i32, d.ram.round() as i32),
            "time_weather" => {
                let w = match &d.clima { Some(c) => format!("{} {}", c.icono, temp_fmt(c.temp, &d.temp_unit)), None => "·".to_string() };
                format!("{hora}  {w}")
            }
            _ => format!("{hora} · {fecha}"),
        }
    }

    fn con_botones(&self) -> bool { (self.raton || self.rafaga > 0) && !self.abierto && self.aviso_de.is_some() }

    /// Apunta un aviso de la app y dice cuántos lleva seguidos (0 si no llegan a ser muchos).
    fn contar_aviso(&mut self, app: &str) -> usize {
        let v = self.ultimos.entry(app.to_string()).or_default();
        v.retain(|t| t.elapsed() < Duration::from_secs(RAFAGA_SEG));
        v.push(Instant::now());
        if v.len() >= RAFAGA { v.len() } else { 0 }
    }

    fn callada(&self, app: &str) -> bool {
        self.silenciadas.contains_key(app) || self.datos.callados.iter().any(|(a, t)| a == app && *t > ahora_unix())
    }

    fn silenciar(&mut self, app: String, minutos: u32) {
        accion(&format!("{{\"a\":\"mute_app\",\"app\":\"{}\",\"min\":{minutos}}}", escapar_json(&app)));
        self.ultimos.remove(&app);
        self.silenciadas.insert(app, Instant::now() + Duration::from_secs(8));
    }

    fn modo_deseado(&mut self) -> Modo {
        if let (true, Some(mut m)) = (self.datos.juego, self.datos.musica.clone()) {
            // jugando, solo la canción: ni avisos ni temporizadores encima de la partida
            self.aviso = None;
            self.aviso_de = None;
            self.rafaga = 0;
            let pos = self.pos_cancion();
            if let Some(l) = self.datos.letras.as_ref().filter(|l| l.clave == format!("{}|{}", m.titulo, m.artista)) { poner_frase(&mut m, l, pos); }
            return Modo::Musica(m);
        }
        if let Some((m, hasta)) = &self.aviso {
            // con el ratón encima no se va (hasta 20 s más, por si el ratón se quedó ahí olvidado)
            let tope = *hasta + if self.con_botones() && self.raton { Duration::from_secs(20) } else { Duration::ZERO };
            if Instant::now() < tope { return m.clone(); }
        }
        self.aviso = None;
        self.aviso_de = None;
        self.rafaga = 0;
        if let Some(l) = linea_viva(self.vivo_prueba.as_ref().unwrap_or(&self.datos.vivo), self.datos.acento) { return Modo::Linea(l); }
        // canción de prueba por stdin: da la vuelta a sus frases sin parar
        if let Some(pc) = &self.prueba_cancion {
            let pos = pc.inicio.elapsed().as_secs_f64() % pc.total.max(1.0);
            let mut m = Musica { titulo: pc.titulo.clone(), artista: pc.artista.clone(), sonando: true, ..Default::default() };
            let l = Letras { clave: format!("{}|{}", m.titulo, m.artista), filas: pc.filas.clone(), ..Default::default() };
            poner_frase(&mut m, &l, pos);
            return Modo::Musica(m);
        }
        if self.datos.musica_viva {
            if let Some(mu) = self.datos.musica.clone() {
                let mut m = mu;
                if m.sonando {
                    let pos = self.pos_cancion();
                    if self.datos.titulo_cerrada {
                        if let Some(l) = &self.datos.letras {
                            if l.clave == format!("{}|{}", m.titulo, m.artista) {
                                poner_frase(&mut m, l, pos);
                            }
                        }
                    }
                }
                return Modo::Musica(m);
            }
        }
        if !self.datos.franja.is_empty() { return Modo::Franja(self.datos.franja.clone()); }
        Modo::Reposo(self.texto_reposo())
    }

    /// Avisos nuevos desde la última lectura (la primera vez solo se apuntan, no se enseñan).
    fn mirar_avisos(&mut self) {
        let mut nuevo: Option<Modo> = None;
        let mut de = None;
        self.silenciadas.retain(|_, hasta| Instant::now() < *hasta);
        let callar = self.datos.no_molestar || !self.datos.avisos_isla;
        let mut rafaga = 0;
        self.ultimos.retain(|_, v| v.last().map_or(false, |t| t.elapsed() < Duration::from_secs(RAFAGA_SEG)));
        for a in &self.datos.avisos.clone() {
            // los que esperaban (al acabar un juego o desbloquear el PC) van a la lista sin saltar
            let viejo = a.hora > 0.0 && ahora_unix() - a.hora > 90.0;
            if !self.vistos.insert(a.id.clone()) || self.primera || callar || viejo || self.callada(&a.app) { continue; }
            let n = if abrible(a) { self.contar_aviso(&a.app) } else { 0 };
            if de.as_ref().map_or(false, |d: &Aviso| d.app == a.app) { rafaga = n; }
            if nuevo.is_none() {
                rafaga = n;
                if abrible(a) { de = Some(a.clone()); }
                nuevo = Some(Modo::Aviso { titulo: if a.titulo.is_empty() { a.app.clone() } else { a.titulo.clone() }, cuerpo: a.cuerpo.clone(), icono: a.icono.clone(), app: a.app.clone() });
            }
        }
        let top = self.datos.eventos_top;
        match self.evento_visto {
            // la versión nueva se busca al encender, antes de que la isla esté lista: ese aviso no se pierde
            None if !(self.datos.evento_texto.starts_with(NUEVA_VERSION) && self.datos.server_time - top < 60.0) => self.evento_visto = Some(top),
            v if v.map_or(true, |v| top > v) => {
                self.evento_visto = Some(top);
                let t = self.datos.evento_texto.clone();
                if nuevo.is_none() && t.starts_with(NUEVA_VERSION) {
                    let cual = t.split_once(": ").map(|x| format!("{} · ", x.1)).unwrap_or_default();
                    nuevo = Some(Modo::Aviso { app: "Nega".into(), icono: "version".into(), titulo: "Hay una versión nueva".into(), cuerpo: format!("{cual}las novedades, en Ajustes") });
                } else if nuevo.is_none() && !t.starts_with("Conectado") {
                    let (a, b) = t.split_once(" · ").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or(("Nega".into(), t));
                    PEDIR_ICONOS.lock().unwrap().push(a.clone());
                    nuevo = Some(Modo::Aviso { app: a.clone(), icono: clave_app(&a), titulo: a, cuerpo: b });
                }
            }
            _ => {}
        }
        if self.primera { pedir_controles(); } // que la primera vez salgan ya con su estado
        self.primera = false;
        // micrófono y batería: una línea breve, sin quitar un aviso que ya se esté viendo
        let mut breve = None;
        let punto = |c: Color, a: &str, b: String| Linea { punto: Some(c), negrita: a.into(), texto: b, insignia: String::new(), color_ins: APAGADO, icono: String::new(), ancha: false };
        let mudo = self.datos.mic_mudo;
        if self.mic_antes.replace(mudo).map_or(false, |x| x != mudo) && self.datos.mic_avisa {
            breve = Some(punto(if mudo { Color::rgb(0xff, 0x6b, 0x6b) } else { Color::rgb(0x3d, 0xdc, 0x97) }, "Micrófono", if mudo { "silenciado".into() } else { "activo".into() }));
        }
        if let Some((enchufada, p)) = self.datos.bateria {
            let ahora = (enchufada, p <= 20);
            if self.bat_antes.replace(ahora).map_or(false, |x| x != ahora) {
                let (c, t) = if enchufada { (Color::rgb(0x3d, 0xdc, 0x97), "Cargando") } else if p <= 20 { (Color::rgb(0xff, 0x6b, 0x6b), "Batería baja") } else { (Color::rgb(0xff, 0xc8, 0x57), "Con batería") };
                breve = Some(punto(c, t, format!("{p} %")));
            }
        }
        if let (Some(b), None, None, false) = (breve, &nuevo, &self.aviso, self.abierto) {
            self.aviso = Some((Modo::Linea(b), Instant::now() + Duration::from_millis(2400)));
        }
        if let Some(m) = nuevo {
            let dur = Duration::from_secs_f64(if de.is_some() { self.datos.aviso_seg.max(2.0) } else { 4.5 });
            let dur = if rafaga > 0 { dur.max(Duration::from_secs(8)) } else { dur };
            self.aviso_de = de;
            self.rafaga = rafaga;
            self.aviso = Some((m, Instant::now() + dur));
        }
    }

    fn actualizar(&mut self, h: HWND) {
        let m = self.modo_deseado();
        let forma_compacta = self.forzar_forma.filter(|f| *f != Forma::Fina || !matches!(m, Modo::Aviso { .. }))
            .unwrap_or_else(|| forma_de(&self.datos, matches!(m, Modo::Aviso { .. })));
        let gota = matches!(m, Modo::Aviso { .. }) && self.datos.gota && !self.raton && !self.abierto && self.rafaga == 0;
        let info = self.info_abierta();
        let forma_abierta = if self.datos.forma_abierta == "muesca" { Forma::Muesca } else { Forma::Flotante };
        let forma = if self.abierto { forma_abierta } else { forma_compacta };
        let (w, hh, r) = if self.abierto {
            let alto = if self.pestana == "notifs" { alto_avisos(self.largo_avisos()) } else if self.pestana == "controls" { CO_ALTO } else if self.pestana == "launcher" { LA_ALTO } else if self.pestana == "activity" { alto_actividad(&self.datos) } else if self.pestana == "remind" { RE_ALTO } else if self.pestana == "clip" { CL_Y + CL_ALTO + 8.0 } else if self.pestana == "shelf" || self.pestana == "phone" { archivos::ALTO } else if self.pestana == "calls" { llamadas::ALTO } else if self.pestana == "widgets" { widgets::alto(self.datos.wid.activos.len()) } else if !info.has { 244.0 } else if !info.panel { 204.0 } else if info.sinc { 336.0 } else { 268.0 };
            (W_ABIERTO, alto, 28.0 * self.datos.esquina)
        } else {
            let mut md = medidas(&m, &self.datos, forma_compacta);
            if let (Modo::Franja(p), Some(l), true) = (&m, self.lienzo.as_ref(), forma_compacta != Forma::Fina) {
                md.0 = (p.iter().map(|x| ancho_medida(l, &self.datos, x, 1.0).0 + 14.0).sum::<f32>() + 18.0).clamp(90.0, 540.0);
            }
            if let (Modo::Aviso { titulo, cuerpo, app, .. }, Some(l)) = (&m, self.lienzo.as_ref()) {
                let filas = parte_cuerpo(cuerpo, |t| l.medir_con(&self.datos.fuente, t, 13.0, 400) <= md.0 - 88.0).len();
                let cab = if (app != titulo || self.rafaga > 0) && !app.is_empty() { 16.0 } else { 0.0 };
                md.1 = (cab + 20.0 + 18.0 * filas as f32 + 26.0f32).max(68.0);
                if self.con_botones() { md.1 += AV_BOTONES; }
                if gota {
                    let t = l.medir_con(&self.datos.fuente, titulo, 13.0, 700) + if cuerpo.is_empty() { 0.0 } else { 7.0 + l.medir_con(&self.datos.fuente, cuerpo, 13.0, 400) };
                    md = ((48.0 + t + 18.0).clamp(150.0, 300.0), 44.0, 22.0);
                }
            }
            md
        };
        let s = if self.abierto { self.datos.escala_abierta } else { self.datos.escala };
        self.forma = forma;
        self.forma_cerrada = forma_compacta;
        self.poner_ritmo(self.abierto || w * s >= self.ancho.valor());
        if !self.abierto { self.cerrada = (w * s, hh * s); }
        if let Some(l) = &self.lienzo { l.aumento.set(self.datos.texto_grande); }
        self.velo.ir_a(if self.datos.esconder && !self.datos.juego && !self.raton && !self.abierto && self.aviso.is_none() { 0.0 } else { 1.0 });
        self.apertura.ir_a(if self.abierto { 1.0 } else { 0.0 });
        self.arriba.ir_a(if forma == Forma::Flotante { self.datos.hueco } else { 0.0 });
        self.orejas.ir_a(if forma == Forma::Muesca { 1.0 } else { 0.0 });
        let cambia_tipo = std::mem::discriminant(&m) != std::mem::discriminant(&self.modo)
            || matches!((&m, &self.modo), (Modo::Aviso { titulo: a, .. }, Modo::Aviso { titulo: b, .. }) if a != b)
            || matches!((&m, &self.modo), (Modo::Linea(a), Modo::Linea(b)) if a.texto != b.texto || a.negrita != b.negrita);
        let cambia_tipo = cambia_tipo || (gota != self.en_gota && matches!(m, Modo::Aviso { .. }) && matches!(self.modo, Modo::Aviso { .. }));
        self.en_gota = gota;
        if cambia_tipo {
            self.fundido.fijar(0.0);
            self.fundido.ir_a(1.0);
        }
        // cada frase nueva de la letra entra desde abajo con su fundido, sin tocar el resto
        let letra_nueva = match &m { Modo::Musica(x) => x.letra.clone(), _ => String::new() };
        let letra_vieja = match &self.modo { Modo::Musica(x) => x.letra.clone(), _ => String::new() };
        if letra_nueva != letra_vieja && !letra_nueva.is_empty() {
            self.letra_fade.fijar(0.0);
            self.letra_fade.ir_a(1.0);
            self.letra_y.fijar(9.0);
            self.letra_y.ir_a(0.0);
            self.frase_vieja = match &self.modo { Modo::Musica(x) if !x.letra.is_empty() => (x.letra_pal.clone(), self.desliz.valor()), _ => Default::default() };
            self.desliz.fijar(0.0);
        }
        self.solido.ir_a(if if self.abierto { self.pestana != "music" } else { matches!(m, Modo::Aviso { .. }) } { 1.0 } else { 0.0 });
        self.bot_fade.ir_a(if self.con_botones() { 1.0 } else { 0.0 });
        self.modo = m;
        self.ancho.ir_a(w * s);
        self.alto.ir_a(hh * s);
        self.radio.ir_a(r * s);
        self.mostrar_u_ocultar(h);
        despertar(h);
    }

    /// Velocidad de animación y «reducir movimiento» de Ajustes, para todos los muelles.
    /// Al crecer, un rebote mínimo; al encoger, directo y sin pasarse. La esquina va por delante de la
    /// caja: si no, a mitad de camino se veía un rectángulo de esquinas casi rectas.
    fn poner_ritmo(&mut self, crece: bool) {
        let k = self.datos.ritmo;
        let (rr, ra) = if crece { (230.0, 0.84) } else { (300.0, 1.0) };
        let base: [(&mut Muelle, f32, f32); 12] = [(&mut self.ancho, rr, ra), (&mut self.alto, rr, ra), (&mut self.radio, if crece { 700.0 } else { 160.0 }, 1.0), (&mut self.arriba, rr, ra),
            (&mut self.orejas, 220.0, 1.0), (&mut self.apertura, 260.0, 1.0), (&mut self.pest_fade, 240.0, 1.0), (&mut self.fundido, 260.0, 1.0), (&mut self.velo, 260.0, 1.0),
            (&mut self.letra_y, 260.0, 1.0), (&mut self.letra_fade, 220.0, 1.0), (&mut self.bot_fade, 160.0, 1.0)];
        for (m, r, a) in base { if k <= 0.0 { m.ritmo(9000.0, 1.0); } else { m.ritmo(r * k, a); } }
    }

    fn mostrar_u_ocultar(&self, h: HWND) {
        unsafe {
            let visible = IsWindowVisible(h).as_bool();
            let oculta = self.datos.oculta || self.cedida;
            // encima de un juego el ratón la atraviesa: ni le quita clics ni se abre al pasar por arriba
            const ATRAVIESA: isize = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
            let antes = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let toca = if self.datos.juego { antes | ATRAVIESA } else { antes & !ATRAVIESA };
            if toca != antes { SetWindowLongPtrW(h, GWL_EXSTYLE, toca); }
            // algunos juegos se ponen por encima de todo al coger el foco
            if self.datos.juego && !oculta { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            if oculta && visible { let _ = ShowWindow(h, SW_HIDE); }
            if !oculta && !visible { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        }
    }

    fn animando(&self) -> bool {
        let ahora = crate::reloj::ahora();
        !(self.ancho.quieto_en(ahora) && self.alto.quieto_en(ahora) && self.radio.quieto_en(ahora) && self.fundido.quieto_en(ahora)
            && self.arriba.quieto_en(ahora) && self.orejas.quieto_en(ahora) && self.brillo.quieto_en(ahora) && self.solido.quieto_en(ahora) && self.velo.quieto_en(ahora)
            && self.grupos.values().all(|m| m.quieto_en(ahora)) && self.apertura.quieto_en(ahora) && self.pest_fade.quieto_en(ahora) && self.desp.quieto_en(ahora)
            && !self.arch.destella() && !self.vinilo_gira()
            && self.copiado.map_or(true, |c| c.1.elapsed() > Duration::from_millis(1100))
            && self.niveles.iter().all(|m| m.quieto_en(ahora))
            && self.letra_fade.quieto_en(ahora) && self.letra_y.quieto_en(ahora) && self.desliz.quieto_en(ahora) && self.esc.quieta())
            || matches!(&self.modo, Modo::Musica(m) if m.sonando)
            || self.aviso.is_some()
    }
}

/// Pestañas que dibuja Rust; las demás las abre Electron. La misma lista está en isla/main.js y web/island/island.js.
const TABS_RUST: [&str; 11] = ["music", "notifs", "controls", "launcher", "activity", "remind", "clip", "shelf", "phone", "widgets", "calls"];

/// Pide a Electron la isla abierta en una pestaña (la lee de nuestra salida).
/// Sin pestaña abre «música» (la dibuja la propia isla HTML si la pide ella).
fn pedir_abrir_tab(tab: &str) {
    use std::io::Write;
    static ULTIMA: Mutex<Option<Instant>> = Mutex::new(None);
    let mut u = ULTIMA.lock().unwrap();
    if u.map_or(false, |t| t.elapsed() < Duration::from_millis(250)) { return; }
    *u = Some(Instant::now());
    let mut o = std::io::stdout();
    if tab.is_empty() { let _ = writeln!(o, "isla abrir"); } else { let _ = writeln!(o, "isla abrir {tab}"); }
    let _ = o.flush();
}

fn despertar(h: HWND) { crate::reloj::pedir(h); }

/// Silueta de la isla: cuerpo de `w`×`h` centrado en `cx` y bajado `y0`. Con `orejas` = 1 es la
/// muesca (esquinas de abajo de radio `r` y dos orejas cóncavas que la funden con el borde de la
/// pantalla, la misma curva que la isla HTML); con 0 es una píldora con las cuatro esquinas
/// redondeadas. Los valores intermedios mezclan las dos, para pasar de una a otra con el muelle.
fn silueta(l: &Lienzo, cx: f32, y0: f32, w: f32, h: f32, r: f32, orejas: f32) -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
    let r = r.min(h / 2.0).min(w / 2.0).max(0.5);
    let izq = cx - w / 2.0;
    let der = cx + w / 2.0;
    let fin = y0 + h;
    let o = orejas.clamp(0.0, 1.0);
    let e = (14.0 * o).min((h - r - 1.0).max(0.0));
    let rt = r * (1.0 - o); // radio de arriba: 0 en la muesca, r en la píldora
    if e > 0.3 {
        l.forma(izq - e, y0, |t| {
            t.curva((izq - e * 0.42, y0), (izq, y0 + e * 0.42), (izq, y0 + e));
            t.linea(izq, fin - r);
            t.arco(izq + r, fin, r, false);
            t.linea(der - r, fin);
            t.arco(der, fin - r, r, false);
            t.linea(der, y0 + e);
            t.curva((der, y0 + e * 0.42), (der + e * 0.42, y0), (der + e, y0));
        })
    } else {
        l.forma(izq + rt, y0, |t| {
            t.linea(der - rt, y0);
            if rt > 0.3 { t.arco(der, y0 + rt, rt, true); }
            t.linea(der, fin - r);
            t.arco(der - r, fin, r, true);
            t.linea(izq + r, fin);
            t.arco(izq, fin - r, r, true);
            t.linea(izq, y0 + rt);
            if rt > 0.3 { t.arco(izq + rt, y0, rt, true); }
        })
    }
}

fn dibujar_insignia(l: &Lienzo, e: Esc, r: R, icono: Option<&windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>) {
    let rr = e.r(r);
    l.caja(rr, 8.0 * e.s, Color::rgb(0x14, 0x15, 0x18));
    l.borde(rr, 8.0 * e.s, Color::rgb(0x0b, 0x0b, 0x0c), 2.0 * e.s);
    if let Some(b) = icono {
        let m = 5.0 * e.s;
        l.imagen(b, rect(rr.left + m, rr.top + m, (rr.right - rr.left) - 2.0 * m, (rr.bottom - rr.top) - 2.0 * m), 1.0);
    } else {
        l.simbolo('\u{E8D6}', rr, 12.0 * e.s, Color::rgb(0x1d, 0xb9, 0x54));
    }
}

fn dibujar_boton_media(l: &Lienzo, e: Esc, r: R, tipo: &str, tam_svg: f32, color: Color, encima: bool, sonando: bool) {
    let (cx, cy) = r.centro();
    if encima {
        l.circulo(e.x(cx), e.y(cy), (r.w / 2.0) * e.s, Color(1.0, 1.0, 1.0, 0.10));
    }
    let f = (tam_svg / 24.0) * e.s;
    let map = |vx: f32, vy: f32| (e.x(cx + (vx - 12.0) * f), e.y(cy + (vy - 12.0) * f));
    match tipo {
        "toggle" => {
            if sonando {
                for x0 in [6.0f32, 14.0] {
                    let a = map(x0, 5.0);
                    let b = map(x0 + 4.0, 19.0);
                    l.caja(rect(a.0, a.1, b.0 - a.0, b.1 - a.1), 1.3 * e.s, color);
                }
            } else {
                l.triangulo(&[map(8.0, 5.0), map(8.0, 19.0), map(19.0, 12.0)], color);
            }
        }
        "prev" => {
            l.triangulo(&[map(11.0, 18.0), map(3.0, 12.0), map(11.0, 6.0)], color);
            l.triangulo(&[map(21.0, 18.0), map(13.0, 12.0), map(21.0, 6.0)], color);
        }
        _ => {
            l.triangulo(&[map(13.0, 18.0), map(21.0, 12.0), map(13.0, 6.0)], color);
            l.triangulo(&[map(3.0, 18.0), map(11.0, 12.0), map(3.0, 6.0)], color);
        }
    }
}

/// Dibuja la isla abierta en la pestaña de música (coordenadas ya desplazadas a `y0`).
fn pintar_abierta(
    l: &Lienzo, d: &Datos, tinte_opt: Option<Color>, info: InfoAbierta,
    can: Option<&Musica>, letras: Option<&Letras>, pos: f64,
    seek_vista: Option<f32>, vol_vista: Option<f32>,
    ox: f32, y0: f32, s: f32, raton: Option<(f32, f32)>,
    pestana: &str, viaje: f32, desp: f32, entra: f32, ctl: &Controles, niveles: [f32; 2], extra: (&Campo, f64, &[Clip], &str, Option<usize>, &EstadoArchivos, &EstadoW, &EstadoL), tonos: &HashMap<String, (Color, Option<Color>)>, grupos: &HashMap<String, Muelle>, esc: &Escena,
) {
    let fuente = d.fuente.as_str();
    let texto = d.texto;
    let apagado = d.apagado;
    let acento = d.acento;
    let mut lay = layout_abierto(d, info, letras);
    let e = Esc { ox, oy: 0.0, s };
    let rb = raton.map(|(x, y)| raton_a_base(x, y, ox, y0, s));
    let tinte = tinte_opt.unwrap_or(TINTE_DEFECTO);
    let claro = d.tema.0 > 0.55;
    let base_lyr = if claro { Color::rgb(0x11, 0x13, 0x18) } else { Color::rgb(255, 255, 255) };
    let base_btn = base_lyr;
    let sobre = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));

    // ---- barra de pestañas ----
    for (k, r) in &lay.tabs {
        let activo = *k == pestana;
        let c = if activo { texto } else if sobre(*r) { texto.alfa(0.9) } else { texto.alfa(0.5) };
        l.icono_linea(k, e.r(*r), 14.0 * s, c, 1.9);
        if activo {
            l.caja(e.r(R { x: r.x + r.w / 2.0 - 1.5, y: r.y + r.h + 1.0, w: 3.0, h: 3.0 }), 1.5 * s, texto);
        }
    }
    l.linea(e.x(lay.settings.x - 7.0), e.y(14.0), e.x(lay.settings.x - 7.0), e.y(24.0), texto.alfa(0.15), 1.0 * s);
    let cs = if sobre(lay.settings) { texto.alfa(0.9) } else { texto.alfa(0.5) };
    l.icono_linea("settings", e.r(lay.settings), 14.0 * s, cs, 1.9);
    if !lay.info.has {
        l.texto_con(fuente, &clock_str(&d.reloj24), rect(e.x(320.0), e.y(8.0), e.l(130.0), e.l(22.0)), 11.0 * s, 500, apagado, Alinear::Der);
    }

    // al cambiar de pestaña el contenido entra desde el lado hacia el que se va, con un fundido corto
    let e = Esc { ox: ox + viaje * (1.0 - entra) * 16.0 * s, ..e };
    l.capa((entra * 1.7).min(1.0));
    (|| {
    if pestana == "remind" { return pintar_recordatorios(l, d, extra.0, extra.1, e, rb, desp, entra); }
    if pestana == "clip" { return pintar_clips(l, d, extra.2, extra.0, extra.3, extra.4, e, rb, desp, entra); }
    if pestana == "shelf" || pestana == "phone" { return archivos::pintar(l, d, extra.5, pestana == "phone", e, rb, desp, entra); }
    if pestana == "widgets" { return widgets::pintar(l, d, extra.6, extra.0, e, rb, entra); }
    if pestana == "calls" { return llamadas::pintar(l, d, extra.7, e, rb); }
    if pestana == "launcher" { return pintar_lanzador(l, d, e, rb, entra); }
    if pestana == "activity" { return pintar_actividad(l, d, e, rb, desp, entra); }
    if pestana == "controls" { return pintar_controles(l, d, ctl, niveles, e, rb, entra); }
    if pestana == "notifs" { return pintar_avisos(l, d, tonos, grupos, e, rb, desp, entra); }

    let Some(m) = can.filter(|_| lay.info.has) else {
        // ---- estado vacío ----
        let sup = 40.0;
        let cy = sup + (lay.h - sup - 12.0) / 2.0;
        l.icono_linea("music", rect(e.x(W_ABIERTO / 2.0 - 13.0), e.y(cy - 38.0), e.l(26.0), e.l(26.0)), 24.0 * s, texto.alfa(0.6), 1.6);
        l.texto_con(fuente, "No suena nada", rect(e.x(14.0), e.y(cy - 4.0), e.l(436.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, "Pon música o un vídeo en cualquier app y aparecerá aquí.", rect(e.x(14.0), e.y(cy + 17.0), e.l(436.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    };

    // cada pieza, en su sitio o de camino a él
    let pz = esc.piezas();
    let baja = pz.seek_y - lay.seek_y;
    (lay.art, lay.badge, lay.prev, lay.play, lay.next, lay.seek_y) = (pz.art, pz.badge, pz.prev, pz.play, pz.next, pz.seek_y);
    lay.bottom_y += baja; lay.vol.y += baja; lay.vol_area.y += baja; lay.cora.y += baja;

    // ---- carátula e insignia ----
    esc.pintar_arte(l, e.r(lay.art), pz.radio * s, 1.0, Some(texto));
    let icono_app = l.imagen_guardada(&format!("icono:{}", clave_media_app(&m.exe)));
    dibujar_insignia(l, e, lay.badge, icono_app.as_ref());

    // ---- título y artista ----
    for (r, tam, peso, a, tarde, artista) in [(pz.tit, pz.t_tit, 700, 1.0, 0.0, false), (pz.artista, pz.t_art, 400, 0.78, 0.12, true)] {
        esc.pintar_texto(l, tarde, 30.0, |m| if artista { m.artista.clone() } else { m.titulo.clone() }, |t, dx, op| {
            let hueco = (r.w * s - l.medir_con(fuente, t, tam * s, peso)).max(0.0) / 2.0 * pz.centro;
            l.texto_con(fuente, t, rect(e.x(r.x + dx) + hueco, e.y(r.y), e.l(r.w) - hueco, e.l(r.h)), tam * s, peso, texto.alfa(a * op), Alinear::Izq);
        });
    }

    // ---- botones prev / play / next ----
    let movido = |r: R, dir: f32| R { x: r.x + esc.empujon(dir), ..r };
    let c_chico = base_btn.alfa(if sobre(lay.prev) || sobre(lay.next) { 1.0 } else { 0.88 });
    dibujar_boton_media(l, e, movido(lay.prev, -1.0), "prev", pz.chico, c_chico, sobre(lay.prev), m.sonando);
    dibujar_boton_media(l, e, lay.play, "toggle", pz.grande, base_btn.alfa(if sobre(lay.play) { 1.0 } else { 0.98 }), sobre(lay.play), m.sonando);
    dibujar_boton_media(l, e, movido(lay.next, 1.0), "next", pz.chico, c_chico, sobre(lay.next), m.sonando);

    // ---- letra ----
    if let Some(v) = &esc.letra_sale { v.pintar(l, e, fuente, base_lyr, esc.letra_se_va()); }
    if let Some(v) = &esc.letra { v.pintar(l, e, fuente, base_lyr, esc.letra_entra()); }
    if lay.info.sinc && esc.letra.is_none() {
        // buscando la letra de la canción nueva: tres puntos que laten en su sitio
        let t = esc.latido();
        for j in 0..3 {
            let p = 0.5 + 0.5 * (t * 5.0 - j as f32 * 0.8).sin();
            l.circulo(e.x(164.5 + j as f32 * 16.0), e.y(100.0), (3.4 + 0.8 * p) * s, base_lyr.alfa((0.16 + 0.34 * p) * (1.0 - esc.letra_se_va())));
        }
    }
    if !lay.info.sinc && lay.info.panel {
        let lineas: Vec<String> = letras.map_or(Vec::new(), |x| x.plano.iter().skip(esc.plano_desde).take(3).cloned().collect());
        let foco = if esc.plano_desde > 0 && lineas.len() > 2 { 1 } else { 0 };
        let x0 = 148.0;
        let w0 = 294.0;
        let mut y = 130.0f32;
        for (idx, ln) in lineas.iter().enumerate() {
            let (alto, tam, peso, c) = if idx == foco { (17.0, 13.0, 700, base_lyr) } else { (14.0, 11.0, 400, base_lyr.alfa(0.40)) };
            l.texto_con(fuente, ln, rect(e.x(x0), e.y(y), e.l(w0), e.l(alto)), tam * s, peso, c, Alinear::Centro);
            y += alto + 4.0;
        }
    }

    // ---- herramientas (Aa y color de la carátula) ----
    // «Aa» se enciende y se apaga poco a poco; sin letra está apagado y al pulsarlo se sacude
    let (on, dx) = esc.boton_aa();
    let (c0, f0) = if sobre(lay.aa) { (texto.alfa(0.15), texto) } else { (Color(1.0, 1.0, 1.0, 0.07), Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.72)) };
    let boton = R { x: lay.aa.x + dx, ..lay.aa };
    let (ax, ay) = boton.centro();
    l.circulo(e.x(ax), e.y(ay), 10.5 * s, c0.mezcla(acento, on));
    l.borde(e.r(boton), 10.5 * s, Color(1.0, 1.0, 1.0, 0.12).mezcla(acento, on), 1.0 * s);
    l.texto_con(fuente, "Aa", e.r(boton), 9.0 * s, 800, f0.mezcla(Color::rgb(0x09, 0x0b, 0x0e), on), Alinear::Centro);
    let (c_ti, fg_ti) = if d.music_tint_on {
        (tinte, Color::rgb(0x09, 0x0b, 0x0e))
    } else if sobre(lay.tinte) {
        (texto.alfa(0.15), texto)
    } else {
        (Color(1.0, 1.0, 1.0, 0.07), Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.72))
    };
    let (tx, ty) = lay.tinte.centro();
    l.circulo(e.x(tx), e.y(ty), 10.5 * s, c_ti);
    l.borde(e.r(lay.tinte), 10.5 * s, if d.music_tint_on { tinte } else { Color(1.0, 1.0, 1.0, 0.12) }, 1.0 * s);
    l.simbolo('\u{E790}', e.r(lay.tinte), 11.0 * s, fg_ti);

    // ---- barra de progreso ----
    let dur = m.dur.max(0.0);
    let frac = seek_vista.map(|x| x.clamp(0.0, 1.0)).unwrap_or_else(|| esc.progreso());
    let sx = lay.seek.x;
    let sw = lay.seek.w;
    let cy = lay.seek_y + 8.0;
    let resto = if claro { base_lyr.alfa(0.22) } else { Color(1.0, 1.0, 1.0, 0.22) };
    if d.progress_dots {
        let paso = 6.0f32;
        let mut x = sx;
        while x + 2.5 <= sx + sw + 0.01 {
            let lleno = x + 1.25 <= sx + frac * sw + 0.01;
            l.caja(e.r(R { x, y: cy - 1.5, w: 2.5, h: 3.0 }), 1.25 * s, if lleno { tinte } else { resto });
            x += paso;
        }
    } else {
        l.caja(e.r(R { x: sx, y: cy - 1.5, w: sw, h: 3.0 }), 1.5 * s, resto);
        if frac > 0.0 { l.caja(e.r(R { x: sx, y: cy - 1.5, w: sw * frac, h: 3.0 }), 1.5 * s, tinte); }
    }
    let kx = sx + frac * sw;
    l.caja(e.r(R { x: kx - 1.5, y: cy - 5.0, w: 3.0, h: 10.0 }), 1.5 * s, if claro { base_lyr } else { Color::rgb(255, 255, 255) });

    // ---- tiempos y volumen ----
    let pelo = if claro { Color(17.0 / 255.0, 19.0 / 255.0, 24.0 / 255.0, 0.68) } else { Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.72) };
    let pos_ui = if let Some(sv) = seek_vista { sv.clamp(0.0, 1.0) as f64 * dur } else { pos.max(0.0) };
    l.texto_con("Consolas", &reloj(pos_ui), rect(e.x(14.0), e.y(lay.bottom_y - 1.0), e.l(44.0), e.l(16.0)), 11.0 * s, 600, pelo, Alinear::Izq);
    let queda = (dur - pos_ui).max(0.0);
    l.texto_con("Consolas", &format!("-{}", reloj(queda)), rect(e.x(406.0), e.y(lay.bottom_y - 1.0), e.l(44.0), e.l(16.0)), 11.0 * s, 600, pelo, Alinear::Der);
    l.simbolo('\u{E767}', rect(e.x(164.5), e.y(lay.bottom_y), e.l(15.0), e.l(15.0)), 11.0 * s, if claro { base_lyr.alfa(0.7) } else { Color(235.0 / 255.0, 238.0 / 255.0, 242.0 / 255.0, 0.7) });
    let vf = (vol_vista.unwrap_or(d.vol_app) / 100.0).clamp(0.0, 1.0);
    let vy = lay.vol.y + lay.vol.h / 2.0;
    l.caja(e.r(R { x: lay.vol.x, y: vy - 1.5, w: lay.vol.w, h: 3.0 }), 1.5 * s, if claro { base_lyr.alfa(0.18) } else { Color(1.0, 1.0, 1.0, 0.18) });
    if vf > 0.0 {
        l.caja(e.r(R { x: lay.vol.x, y: vy - 1.5, w: lay.vol.w * vf, h: 3.0 }), 1.5 * s, if claro { base_lyr } else { Color::rgb(0xf2, 0xf3, 0xf5) });
    }
    if con_favoritos(&m.exe) {
        // al guardar se llena de verde con un latido; después vuelve a su sitio, porque Spotify no dice si ya lo estaba
        let (lleno, late, dx) = esc.corazon();
        let sitio = e.r(R { x: lay.cora.x + dx, ..lay.cora });
        let encima = sobre(lay.cora);
        if encima { l.caja(e.r(lay.cora), 8.0 * s, base_lyr.alfa(0.10)); }
        if lleno < 1.0 { l.simbolo('\u{EB51}', sitio, 13.0 * s, base_lyr.alfa((1.0 - lleno) * if encima { 1.0 } else { 0.7 })); }
        if lleno > 0.0 { l.simbolo('\u{EB52}', sitio, 13.0 * s * late, Color::rgb(0x1e, 0xd7, 0x60).alfa(lleno)); }
    }
    if sobre(lay.vol_area) {
        l.circulo(e.x(lay.vol.x + lay.vol.w * vf), e.y(vy), 4.0 * s, if claro { base_lyr } else { Color::rgb(255, 255, 255) });
    }
    })();
    l.fin_capa();
}

/// Grosor de la letra en la isla cerrada: Windows la pinta algo más llena que el navegador.
const PESO_FRASE: u32 = 600;

fn pintar(i: &mut Isla) {
    let pos_musica = i.pos_cancion();
    let info_ab = i.info_abierta();
    let (can_ab, let_ab, pos_ab) = i.cancion_abierta(pos_musica);
    let mut desliz_m = i.desliz;
    let g_ab = geometria_abierta(i);
    let raton_ab = i.raton_en.filter(|_| i.raton).map(|(x, y)| raton_a_base(x, y, g_ab.ox, g_ab.oy, g_ab.s));
    let Some(l) = i.lienzo.as_ref() else { return };
    let ahora = crate::reloj::ahora();
    let (w, h, r) = (i.ancho.valor_en(ahora), i.alto.valor_en(ahora), i.radio.valor_en(ahora));
    let op = i.fundido.valor_en(ahora).clamp(0.0, 1.0);
    let cx = VENT_W / 2.0;
    let s = i.datos.escala;
    let fuente = i.datos.fuente.clone();
    let acento = i.datos.acento;
    let texto = i.datos.texto;
    let suave = i.datos.suave;
    let apagado = i.datos.apagado;
    let borde = i.datos.borde;
    let letra_fade = i.letra_fade.valor_en(ahora).clamp(0.0, 1.0);
    let letra_dy = i.letra_y.valor_en(ahora);
    let t = i.inicio.elapsed().as_secs_f32();
    let modo = i.modo.clone();
    // el contenido se coloca ya con el tamaño final y la forma lo va descubriendo al crecer
    // (como la isla HTML): así el texto no se recorta con «…» a mitad de animación
    let (wf, hf) = (i.ancho.objetivo(), i.alto.objetivo());
    let y0 = i.arriba.valor_en(ahora);
    let orejas = i.orejas.valor_en(ahora);
    let d = &i.datos;
    let (cristal, opac, inten, ccol, tema) = (d.cristal, d.opacidad, d.intensidad, d.color_cristal, d.tema);
    let brillo = i.brillo.valor_en(ahora).clamp(0.0, 1.0);
    // mientras hay un aviso el fondo se vuelve casi opaco, para que se lea sobre cualquier ventana
    let opac = opac + (1.0 - opac) * i.solido.valor_en(ahora).clamp(0.0, 1.0);
    let raton = i.raton_en;
    let (botones, bot) = (i.con_botones(), i.bot_fade.valor_en(ahora).clamp(0.0, 1.0));
    let (gota, rafaga) = (i.en_gota, i.rafaga);
    let velo = i.velo.valor_en(ahora).clamp(0.0, 1.0);
    let en_franja = matches!(i.modo, Modo::Franja(_)) && i.apertura.valor_en(ahora) < 0.02;
    let fondo_franja = i.datos.franja_fondo.clone();
    let franja_clara = fondo_franja == "acento" && { let c = i.datos.acento; c.0 * 0.3 + c.1 * 0.59 + c.2 * 0.11 > 0.6 };
    let ap = i.apertura.valor_en(ahora).clamp(0.0, 1.0);
    let tinte = i.tinte.map(|c| i.esc.tinte(c));
    let extra = (&i.campo, i.minutos, i.clips.as_slice(), i.filtro_clip, i.copiado.filter(|c| c.1.elapsed() < Duration::from_millis(1000)).map(|c| c.0), &i.arch, &i.wid, &i.lla);
    let (ctl, niveles) = (&i.ctl, [i.niveles[0].valor_en(ahora), i.niveles[1].valor_en(ahora)]);
    let viaje = i.viaje;
    let (pestana, desp, entra) = (i.pestana, i.desp.valor_en(ahora), i.pest_fade.valor_en(ahora).clamp(0.0, 1.0));
    let seek_vista = i.seek_vista;
    let vol_vista = i.vol_vista;
    let tonos = &i.tonos;
    let grupos = &i.grupos;
    // la rayita fina no lleva contenido: aparece y se va según el sitio que haya
    let op = if ap > 0.001 && i.forma_cerrada == Forma::Fina { 0.0 } else { op * ((h / s - 12.0) / 12.0).clamp(0.0, 1.0) };
    let cerrada = i.cerrada;
    let moviendo = !(i.ancho.quieto_en(ahora) && i.alto.quieto_en(ahora) && i.apertura.quieto_en(ahora));
    i.esc.avanza(l, d, can_ab.as_ref(), let_ab.as_ref(), pos_ab, g_ab.s, raton_ab, info_ab, seek_vista, ap > 0.05 && i.pestana == "music");
    if let Modo::Musica(m) = &i.modo {
        let t = if !m.letra.is_empty() { m.letra.clone() } else if m.artista.is_empty() { m.titulo.clone() } else { format!("{} · {}", m.titulo, m.artista) };
        i.esc.pon_linea(t, !m.letra.is_empty());
    }
    // el fondo del álbum: con la pestaña de música abierta o la burbuja cerrada; en la rayita y en los avisos, no
    let con_musica = if i.abierto { i.pestana == "music" && info_ab.has } else { matches!(i.modo, Modo::Musica(_)) && i.forma != Forma::Fina };
    i.esc.pon_fondo(l, d.music_tint_on && con_musica && tema.0 < 0.55);
    let esc = &i.esc;
    l.fotograma(|l| {
        l.suelto.set(moviendo);
        if velo < 0.01 { return; } // escondida: la ventana sigue ahí para notar el ratón
        // las orejas salen según se pega al borde: antes, la píldora se quedaba con la frente recta en el aire
        let orejas = orejas * (1.0 - y0 / d.hueco.max(1.0)).clamp(0.0, 1.0);
        let Some(g) = silueta(l, cx, y0, w, h, r, orejas) else { return };
        if velo < 0.999 { l.capa(velo); }
        let (izq0, der0) = (cx - w / 2.0, cx + w / 2.0);
        // cuerpo: cristal líquido (el color del tema con la opacidad de Ajustes, un poco más
        // transparente abajo a la derecha) o el color del tema sin más
        // con la pestaña de música abierta y el tinte activo, el fondo se mezcla con el color de la carátula
        let tinte_fondo = if d.music_tint_on && info_ab.has && ap > 0.001 { tinte.unwrap_or(TINTE_DEFECTO) } else { tema };
        let base0 = tema.mezcla(tinte_fondo, 0.42 * ap);
        let base1 = tema.mezcla(tinte_fondo, 0.22 * ap);
        if en_franja && fondo_franja == "ninguno" {
            l.rellenar(&g, Color::rgb(0, 0, 0).alfa(0.004)); // solo los números
        } else if en_franja && fondo_franja == "acento" {
            l.rellenar(&g, acento.alfa(0.92));
        } else if en_franja && fondo_franja == "cristal" {
            l.rellenar(&g, base0.alfa(0.34));
        } else if cristal {
            l.rellenar_lineal(&g, izq0, y0, der0, y0 + h, &[(0.0, base0.alfa(opac)), (1.0, base1.alfa((opac - 0.04).max(0.18)))]);
        } else {
            l.rellenar(&g, base0);
        }
        esc.pintar_fondo(l, &g, rect(izq0 - 14.0 * orejas, y0, w + 28.0 * orejas, h));
        // borde de cristal y reflejo que sigue al ratón (los valores de syncLightGradient)
        let sin_borde = en_franja && fondo_franja == "ninguno";
        let k = brillo;
        let a0 = (0.22 + inten * 0.65) * k + 0.08 * (1.0 - k);
        let a1 = (0.09 + inten * 0.28) * k + 0.07 * (1.0 - k);
        let a2 = 0.07 + inten * 0.14;
        if sin_borde {
        } else if cristal {
            let (mx, my) = raton.unwrap_or((-999.0, -999.0));
            l.contorno_radial(&g, mx, my, 145.0, &[(0.0, ccol.alfa(a0)), (0.55, ccol.alfa(a1)), (1.0, ccol.alfa(a2))], 1.15);
        } else {
            l.contorno(&g, borde, 1.0);
        }
        let (w, h) = (wf, hf);
        l.capa_forma(&g, 1.0);
        l.desplazar(0.0, y0);
        let flotante = orejas < 0.5;
        if ap < 0.999 {
        // lo de la isla cerrada se va en el primer tramo y sin bajar con el panel: se cruzaba con él
        l.capa((1.0 - ap * 3.0).clamp(0.0, 1.0));
        // y colocado como cuando está cerrada: así no se estira ni resbala con los bordes
        let (w, h) = if ap > 0.001 && cerrada.0 > 0.0 { (w.min(cerrada.0), h.min(cerrada.1)) } else { (w, h) };
        let izq = cx - w / 2.0;
        // al crecer (un aviso que entra), lo de dentro crece con la caja en vez de asomar cortado
        let zoom = if w > 1.0 { ((der0 - izq0) / w).clamp(0.5, 1.0) } else { 1.0 };
        l.agrandar(zoom, cx, y0);
        l.desplazar(0.0, y0);
        match &modo {
            Modo::Reposo(txt) => {
                let cuerpo_txt = 12.0 * s;
                if d.reposo_izq { l.texto_con(&fuente, txt, rect(izq + 16.0 * s, 0.0, w - 32.0 * s, h), cuerpo_txt, 600, texto.alfa(op * 0.95), Alinear::Izq); }
                else { l.texto_con(&fuente, txt, rect(izq, 0.0, w, h), cuerpo_txt, 600, texto.alfa(op * 0.95), Alinear::Centro); }
            }
            Modo::Franja(p) => {
                let t = d.franja_letra * s;
                let anchos: Vec<(f32, f32)> = p.iter().map(|x| ancho_medida(l, d, x, s)).collect();
                let total: f32 = anchos.iter().map(|a| a.0).sum::<f32>() + 14.0 * s * (p.len() as f32 - 1.0).max(0.0);
                let mut x = cx - total / 2.0;
                let (tx, ap) = if franja_clara { (Color::rgb(0x11, 0x13, 0x18), 0.72) } else { (texto, 0.72) };
                // sin fondo o con cristal, una sombra fina para leerse sobre cualquier cosa
                let sombra = !franja_clara && (fondo_franja == "ninguno" || fondo_franja == "cristal");
                for ((rotulo, valor, barra), (total, av)) in p.iter().zip(&anchos) {
                    let fin = x + total;
                    if sombra {
                        for (dx, dy) in [(0.0, 1.0), (1.0, 0.0), (-1.0, 0.0), (0.0, -1.0)] {
                            let n = Color::rgb(0, 0, 0).alfa(op * 0.45);
                            l.texto_con(&fuente, rotulo, rect(x + dx, dy, total - av, h), t, 500, n, Alinear::Izq);
                            l.texto_con(&fuente, valor, rect(fin - av + dx, dy, *av, h), t, 700, n, Alinear::Der);
                        }
                    }
                    if !rotulo.is_empty() { l.texto_con(&fuente, rotulo, rect(x, 0.0, total - av, h), t, 500, tx.alfa(op * ap), Alinear::Izq); }
                    l.texto_con(&fuente, valor, rect(fin - av, 0.0, *av, h), t, 700, tx.alfa(op), Alinear::Der);
                    if let Some(q) = barra {
                        let (bx, bw, bh) = (fin - av - 29.0 * s, 24.0 * s, 5.0 * s);
                        let c = if *q >= 90.0 { Color::rgb(0xff, 0x6b, 0x6b) } else if *q >= 70.0 { Color::rgb(0xff, 0xc8, 0x57) } else { Color::rgb(0x3d, 0xdc, 0x97) };
                        l.caja(rect(bx, (h - bh) / 2.0, bw, bh), bh / 2.0, tx.alfa(op * 0.18));
                        l.caja(rect(bx, (h - bh) / 2.0, (bw * q / 100.0).clamp(bh, bw), bh), bh / 2.0, c.alfa(op));
                    }
                    x = fin + 14.0 * s;
                }
            }
            Modo::Linea(li) => {
                let pad = 14.0 * s;
                let mut x = izq + pad;
                if let Some(c) = li.punto {
                    let d = 8.0 * s;
                    l.caja(rect(x, (h - d) / 2.0, d, d), d / 2.0, c.alfa(op));
                    x += d + 10.0 * s;
                }
                if !li.icono.is_empty() {
                    if let Some(b) = l.imagen_guardada(&format!("icono:{}", clave_icono_actividad(&li.icono))) {
                        let d = 20.0 * s;
                        l.capa(op);
                        l.imagen(&b, rect(x, (h - d) / 2.0, d, d), 1.0);
                        l.fin_capa();
                        x += d + 8.0 * s;
                    }
                }
                let ancho_ins = if li.insignia.is_empty() { 0.0 } else { l.medir_con(&fuente, &li.insignia, 12.0 * s, 600) + 10.0 * s };
                let fin_txt = izq + w - pad - ancho_ins;
                if !li.negrita.is_empty() {
                    let wb = l.medir_con(&fuente, &li.negrita, 12.5 * s, 700).min((fin_txt - x) * 0.6);
                    l.texto_con(&fuente, &li.negrita, rect(x, 0.0, wb, h), 12.5 * s, 700, texto.alfa(op), Alinear::Izq);
                    x += wb + 8.0 * s;
                    l.texto_con(&fuente, &li.texto, rect(x, 0.0, (fin_txt - x).max(0.0), h), 12.5 * s, 400, apagado.alfa(op), Alinear::Izq);
                } else {
                    l.texto_con(&fuente, &li.texto, rect(x, 0.0, (fin_txt - x).max(0.0), h), 12.0 * s, 500, texto.alfa(op * 0.95), Alinear::Izq);
                }
                if !li.insignia.is_empty() {
                    let c_ins = if li.color_ins == APAGADO { apagado.alfa(op) } else { li.color_ins.alfa(op) };
                    l.texto_con(&fuente, &li.insignia, rect(fin_txt, 0.0, ancho_ins, h), 12.0 * s, 600, c_ins, Alinear::Der);
                }
            }
            Modo::Musica(m) => {
                // la carátula deja el mismo aire que en la isla de siempre
                let pad = if flotante { 16.0 } else { 12.0 } * s;
                let mut x = izq + pad;
                if !esc.arte.is_empty() {
                    let lado = if flotante { 26.0 } else { 18.0 } * s;
                    esc.pintar_arte(l, rect(x, (h - lado) / 2.0, lado, lado), 5.0 * s, op, None);
                    x += lado + 8.0 * s;
                }
                // ecualizador a la derecha: cuatro barras que bailan si suena
                let bw = 3.0 * s; let gap = 3.0 * s; let alto_eq = 15.0 * s;
                let eq_x = izq + w - pad - (4.0 * bw + 3.0 * gap);
                for k in 0..4 {
                    let fase = [0.0, 0.3, 0.6, 0.15][k] * std::f32::consts::TAU;
                    let v = if m.sonando { 0.35 + 0.65 * (0.5 + 0.5 * (t * std::f32::consts::TAU + fase).sin()) } else { 0.4 };
                    let bh = (alto_eq * v).max(2.0 * s);
                    let bx = eq_x + k as f32 * (bw + gap);
                    let col = acento.mezcla(tinte.unwrap_or(acento).mezcla(Color::rgb(255, 255, 255), 0.45), esc.fondo()).alfa(op * if m.sonando { 1.0 } else { 0.4 });
                    if d.pixeles {
                        // «Píxeles»: la misma barra partida en cuadraditos, de abajo arriba
                        let (alto, paso) = (2.2 * s, 3.4 * s);
                        for n in 0..((bh / paso).round() as i32).max(1) { l.caja(rect(bx, (h + alto_eq) / 2.0 - alto - n as f32 * paso, bw, alto), 0.7 * s, col); }
                    } else { l.caja(rect(bx, (h + alto_eq) / 2.0 - bh, bw, bh), bw / 2.0, col); }
                }
                if i.datos.titulo_cerrada {
                    let ancho = (eq_x - 8.0 * s - x).max(0.0);
                    if !m.letra.is_empty() {
                        // letra sincronizada: la frase que se canta; la parte ya cantada sale encendida
                        // y, si la frase no cabe, se desliza siguiendo lo que se canta (con muelle)
                        let (tam, peso) = (12.0 * s, PESO_FRASE);
                        let v = m.letra_pal.as_slice();
                        let tw = ancho_frase(l, &fuente, v, tam, peso);
                        let sigue = tw > ancho + 0.5 && ancho > 1.0;
                        // cuánto se lleva cantado, contando lo larga que es cada palabra
                        let (mut hecho, mut total) = (0.0f32, 0.0f32);
                        for p in v { let n = p.t.chars().count().max(2) as f32; total += n; hecho += n * cantado(p, pos_ab); }
                        let frac = (hecho / total.max(1.0) * 1.1).min(1.0);
                        let mut off = 0.0;
                        if sigue {
                            let end = tw - ancho + 22.0 * s;
                            let lead = ancho * 0.5;
                            let rev = (frac / 0.82).min(1.0);
                            let want = (((rev * tw - lead) / (tw - lead).max(1.0)) * end).clamp(0.0, end);
                            desliz_m.ir_a(want);
                            off = desliz_m.valor_en(ahora);
                        } else {
                            desliz_m.ir_a(0.0);
                        }
                        let (vieja, entra) = esc.linea_vieja(22.0 * s);
                        // los bordes se difuminan: una frase que se desplaza no se ve cortada en seco
                        let borde = (off / (8.0 * s)).clamp(0.0, 1.0) * 22.0 * s;
                        l.capa_desvanecida(rect(x, 0.0, ancho, h), false, borde, if sigue { 20.0 } else { 9.0 } * s, 1.0);
                        l.suelto.set(true);
                        if let Some((t, dx, a, letra)) = vieja { l.texto_con(&fuente, t, rect(x + dx, 0.0, ancho, h), tam, if letra { peso } else { 400 }, texto.alfa(op * 0.92 * a), Alinear::Izq); }
                        else if letra_fade < 0.6 {
                            // la frase anterior sube y se va mientras entra la nueva desde abajo
                            let q = letra_fade / 0.6;
                            pintar_frase(l, &fuente, &i.frase_vieja.0, f64::MAX, x - i.frase_vieja.1, -9.0 * q, h, tam, peso, texto.alfa(op * (1.0 - q)), 0.42);
                        }
                        let llega = ((letra_fade - 0.15) / 0.85).clamp(0.0, 1.0);
                        pintar_frase(l, &fuente, v, pos_ab, x - off, letra_dy, h, tam, peso, texto.alfa(op * llega * entra), 0.42);
                        l.suelto.set(moviendo);
                        l.fin_capa();
                    } else {
                        l.recortar(rect(x - 2.0 * s, 0.0, ancho + 4.0 * s, h));
                        esc.pintar_linea(l, 22.0 * s, |t, dx, a, letra| {
                            l.texto_con(&fuente, t, rect(x + dx, 0.0, ancho, h), 12.0 * s, if letra { PESO_FRASE } else { 400 }, texto.alfa(op * 0.92 * a), Alinear::Izq);
                        });
                        l.fin_recorte();
                    }
                }
            }
            Modo::Aviso { titulo, cuerpo, icono, app } if gota => {
                // «gota»: icono y una sola línea; al pasar el ratón crece al aviso completo
                let c1 = (icono == "version").then_some(AZUL_VERSION).or_else(|| marca(app).map(|c| c.0)).or_else(|| tonos.get(icono).map(|c| c.0)).unwrap_or(acento);
                let lado = 26.0 * s * (0.6 + 0.4 * op);
                let (icx, icy) = (izq + 25.0 * s, h / 2.0);
                l.agrandar(1.0, 0.0, 0.0);
                l.desplazar(0.0, 0.0);
                l.rellenar_radial(&g, icx, y0 + icy, 70.0 * s, 70.0 * s, &[(0.0, c1.alfa(0.22 * op)), (1.0, c1.alfa(0.0))]);
                l.agrandar(zoom, cx, y0);
                l.desplazar(0.0, y0);
                let caja = rect(icx - lado / 2.0, icy - lado / 2.0, lado, lado);
                if let Some(b) = l.imagen_guardada(&format!("icono:{icono}")) {
                    l.capa(op);
                    l.imagen(&b, caja, 1.0);
                    l.fin_capa();
                } else {
                    l.caja(caja, 8.0 * s, c1.alfa(0.22 * op));
                    let ini: String = app.chars().filter(|c| c.is_alphanumeric()).take(1).collect::<String>().to_uppercase();
                    if icono == "version" { l.simbolo('\u{E74A}', caja, 13.0 * s, c1.alfa(op)); }
                    else { l.texto_con(&fuente, &ini, caja, 13.0 * s, 800, c1.alfa(op), Alinear::Centro); }
                }
                let x = izq + 48.0 * s;
                let fin = izq + w - 18.0 * s;
                let tw = (l.medir_con(&fuente, titulo, 13.0 * s, 700) + 1.0).min(fin - x);
                l.texto_con(&fuente, titulo, rect(x, 0.0, tw, h), 13.0 * s, 700, texto.alfa(op), Alinear::Izq);
                let x2 = x + tw + 7.0 * s;
                if !cuerpo.is_empty() && fin - x2 > 12.0 * s {
                    let una = cuerpo.split_whitespace().collect::<Vec<_>>().join(" ");
                    l.texto_con(&fuente, &una, rect(x2, 0.0, fin - x2, h), 13.0 * s, 400, texto.alfa(0.75 * op), Alinear::Izq);
                }
            }
            Modo::Aviso { titulo, cuerpo, icono, app } => {
                // color de la app (catálogo de marcas o el propio icono): solo asoma detrás del icono
                let c1 = (icono == "version").then_some(AZUL_VERSION).or_else(|| marca(app).map(|c| c.0)).or_else(|| tonos.get(icono).map(|c| c.0)).unwrap_or(acento);
                let lado = 42.0 * s;
                // con los botones a la vista el contenido se queda en su sitio y la isla crece por abajo
                let alto_total = h;
                let h = if botones { h - AV_BOTONES * s } else { h };
                let (icx, icy) = (izq + 15.0 * s + lado / 2.0, h / 2.0);
                // la silueta `g` ya lleva el hueco de arriba: se pinta sin desplazar
                l.agrandar(1.0, 0.0, 0.0);
                l.desplazar(0.0, 0.0);
                l.rellenar_radial(&g, icx, y0 + icy, 105.0 * s, 105.0 * s, &[(0.0, c1.alfa(0.26 * op)), (0.55, c1.alfa(0.08 * op)), (1.0, c1.alfa(0.0))]);
                l.agrandar(zoom, cx, y0);
                l.desplazar(0.0, y0);
                // el icono entra creciendo y el texto sube un poco después
                let la = lado * (0.6 + 0.4 * op);
                let caja = rect(icx - la / 2.0, icy - la / 2.0, la, la);
                if let Some(b) = l.imagen_guardada(&format!("icono:{icono}")) {
                    l.capa(op);
                    l.imagen(&b, caja, 1.0);
                    l.fin_capa();
                } else {
                    // sin icono: insignia con el color de la app y sus iniciales
                    l.caja(caja, 12.0 * s, c1.alfa(0.22 * op));
                    let ini: String = app.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
                    if icono == "version" { l.simbolo('\u{E74A}', caja, 19.0 * s, c1.alfa(op)); }
                    else { l.texto_con(&fuente, &ini, caja, 15.0 * s, 800, c1.alfa(op), Alinear::Centro); }
                }
                let ot = ((op - 0.25) / 0.75).clamp(0.0, 1.0);
                let x = izq + (15.0 + 42.0 + 13.0) * s;
                let ancho_txt = (izq + w - 18.0 * s - x).max(0.0);
                let filas = parte_cuerpo(cuerpo, |t| l.medir_con(&fuente, t, 13.0 * s, 400) <= ancho_txt);
                if botones && bot > 0.01 {
                    if rafaga > 0 {
                        l.texto_con(&fuente, "Silenciar", rect(x, h - 3.0 * s + 6.0 * s * (1.0 - bot), 60.0 * s, 29.0 * s), 12.0 * s, 600, suave.alfa(bot), Alinear::Izq);
                    }
                    for (b, rotulo, que) in botones_aviso(w, alto_total, s, rafaga > 0) {
                        let k = if que == BotonAviso::Abrir { 0 } else { 1 };
                        let enc = raton.map_or(false, |(mx, my)| b.contiene(mx - izq, my - y0));
                        let rb = rect(izq + b.x, b.y + 6.0 * s * (1.0 - bot), b.w, b.h);
                        l.caja(rb, 10.0 * s, if k == 0 { acento.alfa(if enc { 1.0 } else { 0.88 } * bot) } else { texto.alfa(if enc { 0.18 } else { 0.10 } * bot) });
                        l.texto_con(&fuente, rotulo, rb, 12.0 * s, 600, if k == 0 { Color::rgb(0x06, 0x24, 0x17).alfa(bot) } else { texto.alfa(bot) }, Alinear::Centro);
                    }
                }
                let cab = (app != titulo || rafaga > 0) && !app.is_empty();
                let alto_txt = if cab { 16.0 } else { 0.0 } + 20.0 + 18.0 * filas.len() as f32;
                let mut y = h / 2.0 - alto_txt * s / 2.0 + 8.0 * s * (1.0 - ot);
                if cab {
                    let quien = if rafaga > 0 { format!("{app} · {rafaga} avisos seguidos") } else { app.clone() };
                    l.texto_con(&fuente, &quien, rect(x, y, (ancho_txt - 50.0 * s).max(0.0), 16.0 * s), 11.5 * s, 500, suave.alfa(ot), Alinear::Izq);
                    let an = l.medir_con(&fuente, "ahora", 11.5 * s, 400) + 1.0;
                    l.texto_con(&fuente, "ahora", rect(x + ancho_txt - an, y, an, 16.0 * s), 11.5 * s, 400, suave.alfa(0.8 * ot), Alinear::Izq);
                    y += 16.0 * s;
                }
                l.texto_con(&fuente, titulo, rect(x, y, ancho_txt, 20.0 * s), 15.0 * s, 700, texto.alfa(ot), Alinear::Izq);
                y += 20.0 * s;
                for fila in &filas {
                    l.texto_con(&fuente, fila, rect(x, y, ancho_txt, 18.0 * s), 13.0 * s, 400, texto.alfa(0.8 * ot), Alinear::Izq);
                    y += 18.0 * s;
                }
            }
        }
        l.fin_capa();
        l.agrandar(1.0, 0.0, 0.0);
        }
        if ap > 0.001 {
            l.capa(((ap - 0.3) / 0.7).clamp(0.0, 1.0));
            let s_ab = i.datos.escala_abierta;
            let ox_ab = cx - W_ABIERTO * s_ab / 2.0;
            // el contenido crece y encoge con la caja, agarrado arriba: nada sale cortado por los lados
            l.agrandar(((der0 - izq0) / (W_ABIERTO * s_ab)).clamp(0.5, 1.0), cx, y0);
            l.desplazar(0.0, y0);
            pintar_abierta(l, d, tinte, info_ab, can_ab.as_ref(), let_ab.as_ref(), pos_ab, seek_vista, vol_vista, ox_ab, y0, s_ab, raton, pestana, viaje, desp, entra, ctl, niveles, extra, tonos, grupos, esc);
            l.fin_capa();
            l.agrandar(1.0, 0.0, 0.0);
        }
        l.desplazar(0.0, 0.0);
        l.fin_capa();
        if velo < 0.999 { l.fin_capa(); }
    });
    i.desliz = desliz_m;
}

pub(crate) fn escala_en(x: i32, y: i32) -> f32 {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 48 { dx as f32 / 96.0 } else { 1.0 }
    }
}

/// Coloca la ventana en el monitor elegido (`island_monitor`). Si la escala de ese monitor es
/// distinta, se rehace la cadena de intercambio del lienzo al tamaño nuevo.
/// Dónde va la ventana en ese monitor: escala, esquina y tamaño, en píxeles.
fn sitio_ventana(md: &MonitorDestino) -> (f32, i32, i32, i32, i32) {
    let sp = escala_en(md.x + 1, md.y + 1);
    let (vw, vh) = ((VENT_W * sp).round() as i32, (VENT_H * sp).round() as i32);
    let dy: i32 = std::env::var("NEGA_ISLA_Y").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    (sp, md.x + (md.w as f32 * md.sitio - vw as f32 / 2.0).round() as i32, md.y + dy, vw, vh)
}

/// Al apagar o desconectar un monitor Windows mueve las ventanas y al volver no las devuelve.
fn fuera_de_sitio(h: HWND, md: &MonitorDestino) -> bool {
    let (_, x, y, vw, vh) = sitio_ventana(md);
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).is_ok() && (r.left, r.top, r.right - r.left, r.bottom - r.top) != (x, y, vw, vh) }
}

fn colocar_ventana(h: HWND, i: &mut Isla, md: &MonitorDestino) {
    let (sp, x, y, vw, vh) = sitio_ventana(md);
    unsafe { let _ = SetWindowPos(h, None, x, y, vw, vh, SWP_NOZORDER | SWP_NOACTIVATE); }
    if (sp - i.escala_pantalla).abs() > 0.001 {
        if let Some(l) = i.lienzo.as_mut() {
            let _ = l.redimensionar(vw.max(1) as u32, vh.max(1) as u32);
            l.escala.set(sp);
        }
        i.escala_pantalla = sp;
    }
    i.region = (0, 0);
    despertar(h);
}

/// Recorta la zona que recibe el ratón a la isla (fuera de ella los clics pasan a lo de debajo).
fn ajustar_region(h: HWND, i: &mut Isla) {
    let sp = i.escala_pantalla;
    // margen de 15 px lógicos: las orejas de la muesca (14) quedan dentro de la región
    // Mientras se mueve, la región ya mide lo que va a ocupar (con sitio para el rebote): cambiarla
    // en cada fotograma no va acompasado con el dibujo y cortaba el borde al abrir. Al parar se ajusta.
    let quieta = i.ancho.quieto() && i.alto.quieto() && i.arriba.quieto();
    let hasta = |m: &Muelle, minimo: i32| {
        if quieta { m.valor() } else { m.valor().max(m.objetivo() * 1.06 + 4.0).max(minimo as f32 / sp) }
    };
    let (ya_w, ya_h) = if quieta { (0, 0) } else { ((i.region.0 as f32 - 2.0 * OREJA.max(15.0) * sp) as i32, (i.region.1 as f32 - (i.arriba.valor() + 2.0) * sp) as i32) };
    let w = ((hasta(&i.ancho, ya_w) + 2.0 * OREJA.max(15.0)) * sp).round() as i32;
    // la región incluye el hueco de arriba (flotante): sin él se cortaba el borde de abajo
    let hh = ((hasta(&i.alto, ya_h) + i.arriba.valor() + 2.0) * sp).round() as i32;
    if (w - i.region.0).abs() <= 1 && (hh - i.region.1).abs() <= 1 { return; }
    i.region = (w, hh);
    let x0 = ((VENT_W * sp).round() as i32 - w) / 2;
    unsafe {
        let rg = CreateRectRgn(x0, 0, x0 + w, hh.max(1));
        let _ = SetWindowRgn(h, Some(rg), false);
    }
}

/// Una frase en los renglones que haga falta, sin cortar palabras (salvo que una sola no quepa).
fn parte_renglones(t: &str, cabe: impl Fn(&str) -> bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in t.split_whitespace() {
        match v.last_mut() {
            Some(u) if cabe(&format!("{u} {p}")) => { u.push(' '); u.push_str(p); }
            _ => v.push(p.to_string()),
        }
    }
    v
}

/// Origen y escala de la isla abierta (para pasar el ratón a sus coordenadas lógicas).
fn geometria_abierta(i: &Isla) -> Esc {
    let s = i.datos.escala_abierta;
    let ox = VENT_W / 2.0 - W_ABIERTO * s / 2.0;
    let oy = i.arriba.valor_en(Instant::now());
    Esc { ox, oy, s }
}

unsafe extern "system" fn proc_ventana(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let _turno = (m == WM_FOTOGRAMA).then(|| crate::reloj::Turno::nuevo(h));
    // arrastrar fuera no vuelve hasta que se suelta: fuera del préstamo, para que la isla siga viva
    if m == crate::soltar::WM_APP_SACAR { crate::soltar::sacar(h); return LRESULT(0); }
    let r = I.with(|c| {
        // ShowWindow o SetWindowRgn mandan mensajes que vuelven a entrar aquí: esos van a DefWindowProc
        let Ok(mut b) = c.try_borrow_mut() else { return None };
        let i = b.as_mut()?;
        match m {
            WM_TIMER if w.0 == TEMPORIZADOR + 2 => {
                // el ratón se ha quedado encima: abrir la isla grande, como al pasar por la HTML
                let _ = KillTimer(Some(h), TEMPORIZADOR + 2);
                if i.raton && !i.abierto && !i.con_botones() { i.abrir_segun_ajuste(h); }
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == TEMPORIZADOR + 3 => {
                // el ratón salió de la isla abierta: se cierra al poco, como la HTML (380 ms)
                let _ = KillTimer(Some(h), TEMPORIZADOR + 3);
                if !i.raton && i.abierto && i.arrastre.is_none() && !i.campo.activo && !i.arch.encima { i.cerrar(h); }
                Some(LRESULT(0))
            }
            WM_TIMER | WM_FOTOGRAMA => {
                // jugando, con unos 70 fotogramas por segundo sobra: la gráfica es para el juego
                if i.datos.juego && m == WM_FOTOGRAMA && i.pintado.elapsed() < Duration::from_millis(11) { return Some(LRESULT(0)); }
                i.pintado = Instant::now();
                pintar(i);
                ajustar_region(h, i);
                // con música sonando, la frase de la letra cambia en su momento exacto sin esperar al sondeo
                let (hay_letra, fin_letra) = match &i.modo { Modo::Musica(m) => (m.sonando && m.letra_fin > 0.0, m.letra_fin), _ => (false, 0.0) };
                if hay_letra && i.pos_cancion() >= fin_letra && i.aviso.is_none() {
                    i.actualizar(h);
                }
                i.guardar_nota(false);
                if i.aviso.as_ref().map(|(_, hasta)| Instant::now() >= *hasta).unwrap_or(false) { i.actualizar(h); }
                if !i.animando() {
                    crate::reloj::parar(h);
                    // la hora cambia cada minuto: se repinta cada segundo, sin gastar
                    SetTimer(Some(h), TEMPORIZADOR + 1, 1000, None);
                }
                if w.0 == TEMPORIZADOR + 1 {
                    // hora, cuentas atrás y cronómetros: se repinta si cambió lo que hay que enseñar
                    if i.aviso.is_none() { let m = i.modo_deseado(); if m != i.modo { i.actualizar(h); } }
                }
                Some(LRESULT(0))
            }
            WM_APP_DATOS => {
                if let Some(d) = DATOS.lock().unwrap().take() {
                    // color dominante de la carátula nueva (para el tinte del fondo y la barra)
                    let tinte_nuevo = d.arte.as_ref().and_then(|(k, b)| {
                        if *k != i.tinte_clave { Some((k.clone(), crate::d2d::tinte_arte(b))) } else { None }
                    });
                    if let Some(l) = &i.lienzo {
                        if let Some((k, b)) = &d.arte { let clave = format!("arte:{k}"); let (a, b2) = (format!("arte:{}", i.esc.arte), format!("arte:{}", i.esc.arte_sale)); let vale = |q: &str| [&clave, &a, &b2].iter().any(|v| v[5..] == *q);
                            l.olvidar(|q| q.strip_prefix("arte:").or(q.strip_prefix("fondo:")).map_or(false, |x| !vale(x))); let _ = l.imagen_de_bytes(&clave, b);
                            if let Some(px) = &d.fondo { l.imagen_de_pixeles(&format!("fondo:{k}"), crate::d2d::LADO_FONDO, px); } }
                        for (k, b) in &d.iconos { let _ = l.imagen_de_bytes(&format!("icono:{k}"), b); }
                        if let Some(f) = &d.fuente_datos { let _ = l.cargar_fuente(&d.fuente, f); }
                    }
                    if let Some((k, c)) = tinte_nuevo { i.esc.tinte_nuevo(i.tinte.unwrap_or(TINTE_DEFECTO)); i.tinte_clave = k; i.tinte = c; }
                    for (k, c) in &d.colores_icono { i.tonos.insert(k.clone(), *c); }
                    // la isla va en el monitor elegido (island_monitor); solo se mueve cuando cambia
                    if let Some(md) = &d.monitor {
                        if md.clave != i.monitor.clave || fuera_de_sitio(h, md) { colocar_ventana(h, i, md); i.monitor = md.clone(); }
                    }
                    let mut d = d;
                    if let Some(c) = d.clips.take() {
                        // las miniaturas de lo que ya no está en el historial se sueltan
                        if let Some(l) = &i.lienzo { l.olvidar(|q| q.strip_prefix("icono:clip:").map_or(false, |id| !c.iter().any(|x| x.id.to_string() == id))); }
                        i.clips = c;
                    }
                    i.respetar_play(&mut d);
                    if i.arrastre == Some(Arrastre::Vol) || Instant::now() < i.vol_mio { d.vol_app = i.datos.vol_app; }
                    let mio = Instant::now() < i.nivel_mio;
                    if let Some(c) = &d.controles {
                        let brillo = if mio { i.ctl.brillo } else { c.brillo };
                        i.ctl = Controles { brillo, ..c.clone() };
                        if let Some(b) = brillo { i.niveles[0].ir_a(b); }
                    }
                    if d.guardada.0 > i.datos.guardada.0 && i.datos.guardada.0 >= 0 { i.esc.guardado = Some((crate::reloj::ahora(), d.guardada.1)); }
                    let vol = if mio { i.datos.volumen } else { d.volumen };
                    i.niveles[1].ir_a(vol);
                    i.datos = Datos { controles: None, volumen: vol, arte: None, fondo: None, iconos: Vec::new(), colores_icono: Vec::new(), fuente_datos: None, monitor: None, ..d };
                    if i.arrastre.is_none() { i.seek_vista = None; i.vol_vista = None; }
                    if i.datos.juego { i.raton = false; i.raton_en = None; if i.abierto { i.cerrar(h); } }
                    let n = i.datos.movil.nombres.len();
                    i.arch.mirar_moviles(n);
                    if i.abierto && i.pestana == "widgets" { i.refrescar_widgets(false); }
                    if i.abierto && i.pestana == "phone" && archivos::enseña_codigo(&i.datos, &i.arch)
                        && i.datos.movil.lan && !i.lienzo.as_ref().map_or(true, |l| l.tiene_imagen(&format!("icono:qr:{}", i.datos.movil.url))) { archivos::QUIERE_QR.store(true, std::sync::atomic::Ordering::Relaxed); }
                    i.sincronizar_cancion();
                    // se encendió la letra y resulta que esta canción no tiene
                    if i.esc.aa_pedido.map_or(false, |t| t.elapsed() < Duration::from_secs(10)) && i.cancion_abierta(0.0).1.map_or(false, |x| sin_letra(&x)) { i.esc.sacudir(); }
                    i.mirar_avisos();
                    let tope = i.tope();
                    if i.desp.objetivo() > tope { i.desp.ir_a(tope); }
                    i.actualizar(h);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let sp = i.escala_pantalla;
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / sp, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sp);
                if i.abierto {
                    // un toque sin ratón encima (táctil) no la deja abierta para siempre
                    if i.raton { let _ = KillTimer(Some(h), TEMPORIZADOR + 3); } else { SetTimer(Some(h), TEMPORIZADOR + 3, 6000, None); }
                    let info = i.info_abierta();
                    let g = geometria_abierta(i);
                    let lay = layout_abierto(&i.datos, info, i.datos.letras.as_ref());
                    let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                    let vol_hit = R { x: lay.vol.x - 6.0, y: lay.vol_area.y, w: lay.vol.w + 12.0, h: lay.vol_area.h };
                    if i.pestana == "shelf" || i.pestana == "phone" { i.pulsar_archivos(bx, by); }
                    if i.pestana == "controls" {
                        if let Some(k) = (0..2).find(|k| co_barra(*k).contiene(bx, by) && (*k == 1 || i.ctl.brillo.is_some())) {
                            i.arrastre = Some(Arrastre::Nivel(k));
                            SetCapture(h);
                            i.poner_nivel(k, co_valor(k, by), true);
                        }
                    } else if lay.info.has && lay.seek.contiene(bx, by) {
                        i.arrastre = Some(Arrastre::Seek);
                        i.seek_vista = Some(((bx - lay.seek.x) / lay.seek.w).clamp(0.0, 1.0));
                    } else if lay.info.has && vol_hit.contiene(bx, by) {
                        i.arrastre = Some(Arrastre::Vol);
                        let v = ((bx - lay.vol.x) / lay.vol.w).clamp(0.0, 1.0) * 100.0;
                        i.vol_vista = Some(v);
                        i.poner_vol_app(v, true);
                    }
                    despertar(h);
                }
                Some(LRESULT(0))
            }
            WM_CHAR if i.abierto && i.campo.activo => {
                let u = w.0 as u16;
                match u {
                    22 => { let t = crate::panel::leer_portapapeles(); i.campo.mete(&t); } // Ctrl+V
                    13 => if i.pestana == "remind" { i.poner_recordatorio(i.minutos, false); } else if i.pestana == "widgets" { i.intro_widget(); },
                    27 => { if i.pestana == "widgets" { i.dejar_widget(); } i.campo.vacia(); i.soltar_teclado(); if !i.raton { i.cerrar(h); } }
                    u if u >= 32 && u != 127 => i.campo.letra(u),
                    _ => {}
                }
                if u != 27 { i.tecla_en_widget(); }
                i.desp.fijar(i.desp.valor().min(i.tope()));
                despertar(h);
                Some(LRESULT(0))
            }
            WM_KEYDOWN if i.abierto && i.campo.activo => {
                let ctrl = GetKeyState(0x11) < 0;
                i.campo.tecla(w.0 as u16, ctrl);
                if matches!(w.0, 0x08 | 0x2E) { i.tecla_en_widget(); }
                i.desp.fijar(i.desp.valor().min(i.tope()));
                despertar(h);
                Some(LRESULT(0))
            }
            WM_KILLFOCUS => {
                // el usuario se ha ido a otra ventana: no hay que devolverle el teclado a nadie
                i.campo.activo = false;
                i.dejar_widget();
                i.foco_antes = 0;
                if i.abierto && !i.raton { SetTimer(Some(h), TEMPORIZADOR + 3, 380, None); }
                despertar(h);
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                if i.abierto && i.pestana == "controls" {
                    // la rueda sobre una barra la mueve de 4 en 4
                    let g = geometria_abierta(i);
                    let (bx, by) = i.raton_en.map(|(x, y)| raton_a_base(x, y, g.ox, g.oy, g.s)).unwrap_or((-1.0, -1.0));
                    if let Some(k) = (0..2).find(|k| co_barra(*k).contiene(bx, by) && (*k == 1 || i.ctl.brillo.is_some())) {
                        let sube = (((w.0 >> 16) as i16) > 0) != i.datos.rueda_al_reves;
                        let v = (i.niveles[k].objetivo() + if sube { 4.0 } else { -4.0 }).clamp(if k == 0 { 10.0 } else { 0.0 }, 100.0);
                        i.poner_nivel(k, v, true);
                        despertar(h);
                    }
                } else if i.abierto && i.pestana == "remind" && i.raton_en.map_or(false, |(x, y)| { let g = geometria_abierta(i); let p = raton_a_base(x, y, g.ox, g.oy, g.s); RE_MINUTOS.contiene(p.0, p.1) }) {
                    i.mover_minutos(if ((w.0 >> 16) as i16) > 0 { 1.0 } else { -1.0 });
                    despertar(h);
                } else if i.abierto && i.pestana == "music" && i.sobre_volumen() {
                    let paso = ((w.0 >> 16) as i16) as f32 / 120.0 * if i.datos.rueda_al_reves { -4.0 } else { 4.0 };
                    i.poner_vol_app(i.datos.vol_app + paso, true);
                    despertar(h);
                } else if i.abierto && i.pestana == "music" {
                    // la rueda pasea por la letra, en cualquier punto de la isla menos el volumen
                    i.giro += ((w.0 >> 16) as i16) as i32;
                    let pasos = i.giro / 120;
                    i.giro -= pasos * 120;
                    let pasos = if i.datos.rueda_al_reves { pasos } else { -pasos } as isize;
                    if pasos != 0 { i.pasear_letra(pasos); despertar(h); }
                } else if i.abierto && i.tope() > 0.0 {
                    let paso = ((w.0 >> 16) as i16) as f32 / 120.0 * AV_PASO * 1.5;
                    i.desp.ir_a((i.desp.objetivo() - paso).clamp(0.0, i.tope()));
                    despertar(h);
                }
                Some(LRESULT(0))
            }
            // a medio cerrar, la zona sensible aún mide como la isla abierta: ahí ya no hay nada
            WM_MOUSEMOVE if !i.raton && !i.abierto && !i.ancho.quieto() && {
                let sp = i.escala_pantalla;
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / sp, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sp);
                (x - VENT_W / 2.0).abs() > i.cerrada.0 / 2.0 + 15.0 || y > i.arriba.objetivo() + i.cerrada.1 + 2.0
            } => Some(LRESULT(0)),
            WM_MOUSEMOVE => {
                // el reflejo del borde sigue al ratón, como en la isla HTML
                let sp = i.escala_pantalla;
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / sp, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sp);
                if !i.raton {
                    i.raton = true;
                    // sobre el aviso de una app salen los botones; la isla solo se abre con un clic
                    if i.en_gota || i.con_botones() { i.actualizar(h); }
                    if !i.con_botones() {
                        let espera = if matches!(i.modo, Modo::Aviso { .. }) { i.datos.retraso_abrir.max(950) } else { i.datos.retraso_abrir };
                        SetTimer(Some(h), TEMPORIZADOR + 2, espera.max(10), None);
                    }
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    // en la ventana de pruebas el ratón es simulado y Windows diría al instante que se ha ido
                    if std::env::var_os("NEGA_ISLA_Y").is_none() { let _ = TrackMouseEvent(&mut t); }
                }
                if i.abierto {
                    let _ = KillTimer(Some(h), TEMPORIZADOR + 3);
                }
                i.raton_en = Some((x, y));
                if let Some(x) = i.esc.letra.as_mut() { x.sigue_paseo(); }
                i.brillo.ir_a(1.0);
                if i.abierto && w.0 & 1 != 0 {
                    let g = geometria_abierta(i);
                    let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                    i.mover_archivos(h, bx, by);
                }
                if let Some(drag) = i.arrastre {
                    // arrastrando la barra de progreso o el volumen: se enseña el valor y se manda al soltar
                    let info = i.info_abierta();
                    let g = geometria_abierta(i);
                    let lay = layout_abierto(&i.datos, info, i.datos.letras.as_ref());
                    let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                    match drag {
                        Arrastre::Nivel(k) => i.poner_nivel(k, co_valor(k, by), false),
                        Arrastre::Seek => { if lay.info.has { i.seek_vista = Some(((bx - lay.seek.x) / lay.seek.w).clamp(0.0, 1.0)); } }
                        Arrastre::Vol => { let v = ((bx - lay.vol.x) / lay.vol.w).clamp(0.0, 1.0) * 100.0; i.vol_vista = Some(v); i.poner_vol_app(v, false); }
                    }
                }
                despertar(h);
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                let tenia = i.con_botones() || (i.datos.gota && !i.abierto && matches!(i.modo, Modo::Aviso { .. }));
                i.raton = false;
                if tenia {
                    // al apartar el ratón, el aviso aún se queda un momento
                    if let Some(a) = i.aviso.as_mut() { a.1 = a.1.max(Instant::now() + Duration::from_millis(1200)); }
                    i.actualizar(h);
                }
                let _ = KillTimer(Some(h), TEMPORIZADOR + 2);
                i.brillo.ir_a(0.0);
                // la isla abierta se cierra a los 380 ms, como la HTML (salvo arrastrando)
                if i.abierto && i.arrastre.is_none() { SetTimer(Some(h), TEMPORIZADOR + 3, 380, None); }
                despertar(h);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let sp = i.escala_pantalla;
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / sp, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sp);
                if i.abierto {
                    // un toque sin ratón encima (táctil) no la deja abierta para siempre
                    if i.raton { let _ = KillTimer(Some(h), TEMPORIZADOR + 3); } else { SetTimer(Some(h), TEMPORIZADOR + 3, 6000, None); }
                    if let Some(drag) = i.arrastre.take() {
                        let info = i.info_abierta();
                        let g = geometria_abierta(i);
                        let lay = layout_abierto(&i.datos, info, i.datos.letras.as_ref());
                        let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                        match drag {
                            Arrastre::Nivel(k) => { let _ = ReleaseCapture(); i.poner_nivel(k, co_valor(k, by), true); }
                            Arrastre::Seek => {
                                let frac = i.seek_vista.unwrap_or_else(|| ((bx - lay.seek.x) / lay.seek.w).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                                i.seek_vista = Some(frac);
                                let pos = frac as f64 * i.duracion_abierta();
                                i.ir_a_segundo(pos);
                            }
                            Arrastre::Vol => {
                                let v = i.vol_vista.take().unwrap_or(i.datos.vol_app);
                                i.poner_vol_app(v, true);
                            }
                        }
                        despertar(h);
                        return Some(LRESULT(0));
                    }
                    // clic en pestañas, herramientas y botones de la isla abierta
                    let info = i.info_abierta();
                    let g = geometria_abierta(i);
                    let lay = layout_abierto(&i.datos, info, i.datos.letras.as_ref());
                    let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                    let mut tab_clic: Option<&'static str> = None;
                    for (k, r) in &lay.tabs { if r.contiene(bx, by) { tab_clic = Some(*k); } }
                    if lay.settings.contiene(bx, by) { tab_clic = Some("settings"); }
                    if let Some(t) = tab_clic {
                        if TABS_RUST.contains(&t) {
                            if t != i.pestana { i.poner_pestana(t); i.actualizar(h); }
                        } else {
                            // las demás pestañas las sigue abriendo Electron (isla HTML)
                            pedir_abrir_tab(t);
                            if t == "settings" { i.cerrar(h); }
                        }
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "remind" || i.pestana == "clip" {
                        if i.pestana == "remind" { i.clic_recordatorios(h, bx, by); } else { i.clic_clips(h, bx, by); }
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "shelf" || i.pestana == "phone" {
                        i.clic_archivos(h, bx, by);
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "widgets" {
                        i.clic_widgets(h, bx, by);
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "calls" {
                        i.clic_llamadas(h, bx, by);
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "launcher" {
                        if let Some(k) = (0..6).find(|k| la_hueco(*k).contiene(bx, by)) {
                            if i.datos.accesos.get(k).map_or(true, |a| a.ruta.is_empty()) { pedir_abrir_tab("settings"); }
                            else { accion(&format!("{{\"a\":\"launcher_run\",\"slot\":{k}}}")); }
                            i.cerrar(h);
                        }
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "activity" {
                        i.clic_actividad(bx, by);
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "controls" {
                        i.clic_controles(bx, by);
                        despertar(h);
                        return Some(LRESULT(0));
                    }
                    if i.pestana == "notifs" {
                        let n = i.datos.avisos.len();
                        if AV_NOMOLESTAR.contiene(bx, by) {
                            i.datos.no_molestar = !i.datos.no_molestar;
                            accion(&format!("{{\"a\":\"set\",\"key\":\"notif_dnd\",\"value\":{}}}", i.datos.no_molestar));
                            despertar(h);
                        } else if n > 0 && AV_VACIAR.contiene(bx, by) {
                            i.datos.avisos.clear();
                            i.desp.fijar(0.0);
                            accion("DELETE /api/notifs");
                            i.actualizar(h);
                        } else {
                            let gs = grupos_de(&i.datos.avisos, |c| i.grupos.get(c).map_or(0.0, |m| m.valor()));
                            let Some((g, cual)) = aviso_en(bx, by, i.desp.valor(), &gs) else { return Some(LRESULT(0)) };
                            // varios del mismo chat: la cabecera los abre y los pliega, y cada mensaje lleva al chat
                            if gs[g].cuales.len() > 1 && cual.is_none() {
                                let clave = gs[g].clave.clone();
                                i.plegar_grupo(&clave);
                                i.actualizar(h);
                                return Some(LRESULT(0));
                            }
                            let a = i.datos.avisos[gs[g].cuales[cual.unwrap_or(0)]].clone();
                            // los de la propia Nega no tienen app que abrir
                            if abrible(&a) {
                                abrir_aviso(&a);
                                i.cerrar(h);
                            }
                        }
                        return Some(LRESULT(0));
                    }
                    if lay.info.has {
                        if lay.aa.contiene(bx, by) {
                            // encendida pero esta canción no tiene: se queda como está y lo dice con una sacudida
                            let pos = i.pos_cancion();
                            if i.datos.lyrics_on && i.cancion_abierta(pos).1.map_or(false, |x| sin_letra(&x)) {
                                i.esc.sacudir();
                                despertar(h);
                                return Some(LRESULT(0));
                            }
                            let on = !i.datos.lyrics_on;
                            i.datos.lyrics_on = on;
                            i.esc.aa_pedido = on.then(Instant::now);
                            accion(&format!("{{\"a\":\"lyrics\",\"on\":{on}}}"));
                            i.actualizar(h);
                            return Some(LRESULT(0));
                        }
                        if lay.tinte.contiene(bx, by) {
                            let on = !i.datos.music_tint_on;
                            i.datos.music_tint_on = on;
                            accion(&format!("{{\"a\":\"set\",\"key\":\"music_tint\",\"value\":{on}}}"));
                            despertar(h);
                            return Some(LRESULT(0));
                        }
                        if lay.prev.contiene(bx, by) {
                            accion("{\"a\":\"media\",\"v\":\"prev\"}");
                            i.esc.pulsa(-1.0);
                            despertar(h);
                            return Some(LRESULT(0));
                        }
                        if lay.play.contiene(bx, by) {
                            i.play_pausa();
                            despertar(h);
                            return Some(LRESULT(0));
                        }
                        if lay.cora.contiene(bx, by) && i.datos.musica.as_ref().map_or(false, |m| con_favoritos(&m.exe)) {
                            accion("{\"a\":\"like\"}");
                            return Some(LRESULT(0));
                        }
                        if lay.next.contiene(bx, by) {
                            accion("{\"a\":\"media\",\"v\":\"next\"}");
                            i.esc.pulsa(1.0);
                            despertar(h);
                            return Some(LRESULT(0));
                        }
                        if lay.info.sinc {
                            // clic en una frase: la canción sigue desde ahí
                            if let Some(t) = i.esc.letra.as_mut().and_then(|x| x.clic(bx, by)) { i.ir_a_segundo(t); i.actualizar(h); }
                        }
                    }
                    return Some(LRESULT(0));
                }
                if i.con_botones() {
                    let (w, alto, s) = (i.ancho.objetivo(), i.alto.objetivo(), i.datos.escala);
                    let (bx, by) = (x - (VENT_W / 2.0 - w / 2.0), y - i.arriba.objetivo());
                    if let Some(k) = botones_aviso(w, alto, s, i.rafaga > 0).iter().find(|b| b.0.contiene(bx, by)).map(|b| b.2) {
                        if let Some(a) = i.aviso_de.take() {
                            match k {
                                BotonAviso::Abrir => abrir_aviso(&a),
                                BotonAviso::Callar(m) => i.silenciar(a.app, m),
                                BotonAviso::Manana => { let t = GetLocalTime(); i.silenciar(a.app, min_hasta_manana(t.wHour as u32, t.wMinute as u32)); }
                            }
                        }
                        i.rafaga = 0;
                        i.aviso = None;
                        i.actualizar(h);
                        return Some(LRESULT(0));
                    }
                }
                // isla compacta: la alarma que suena se silencia con el clic (timer_ack) y se abre música
                let alarma = i.vivo_prueba.as_ref().unwrap_or(&i.datos.vivo).alarma;
                if alarma { accion("{\"a\":\"timer_ack\"}"); }
                i.abrir_segun_ajuste(h);
                Some(LRESULT(0))
            }
            WM_RBUTTONUP if i.abierto && (i.pestana == "shelf" || i.pestana == "phone") => {
                let g = geometria_abierta(i);
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / i.escala_pantalla, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / i.escala_pantalla);
                let (bx, by) = raton_a_base(x, y, g.ox, g.oy, g.s);
                i.clic_derecho_archivos(bx, by);
                despertar(h);
                Some(LRESULT(0))
            }
            crate::soltar::WM_APP_ARCHIVOS => { i.archivos_encima(h, w.0); Some(LRESULT(0)) }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_APP_ORDEN_ISLA => {
                let ordenes: Vec<String> = std::mem::take(&mut *ORDENES.lock().unwrap());
                for o in ordenes {
                    match o.as_str() {
                        // la isla abierta (Electron) toma el relevo y luego lo devuelve
                        "ocultar" => { i.cedida = true; i.abierto = false; i.arrastre = None; i.apertura.fijar(0.0); i.mostrar_u_ocultar(h); }
                        "mostrar" => { i.cedida = false; i.abierto = false; i.arrastre = None; i.mostrar_u_ocultar(h); i.actualizar(h); }
                        "abrir" => { i.cedida = false; i.mostrar_u_ocultar(h); i.abrir(h); }
                        // viene de la isla de Electron, abierta en el mismo sitio: esta aparece ya desplegada
                        o if o.strip_prefix("relevo ").map_or(false, |t| TABS_RUST.contains(&t)) => {
                            let t = TABS_RUST.iter().copied().find(|t| o.ends_with(t)).unwrap_or("music");
                            i.cedida = false;
                            i.abrir(h);
                            i.poner_pestana(t);
                            i.actualizar(h);
                            i.apertura.fijar(1.0);
                            for m in [&mut i.ancho, &mut i.alto, &mut i.radio, &mut i.arriba, &mut i.orejas, &mut i.solido, &mut i.pest_fade] { m.fijar(m.objetivo()); }
                            despertar(h);
                            if !i.raton { SetTimer(Some(h), TEMPORIZADOR + 3, 1500, None); }
                        }
                        o if o.strip_prefix("abrir ").map_or(false, |t| TABS_RUST.contains(&t)) => {
                            i.cedida = false;
                            i.mostrar_u_ocultar(h);
                            i.abrir(h);
                            let t = TABS_RUST.iter().copied().find(|t| o.ends_with(t)).unwrap_or("music");
                            if i.pestana != t { i.poner_pestana(t); i.actualizar(h); }
                            // abierta desde otro sitio (la campana de la barra): si el ratón no llega, se cierra sola
                            if !i.raton { SetTimer(Some(h), TEMPORIZADOR + 3, 6000, None); }
                        }
                        "cerrar" => { i.cerrar(h); }
                        "llamadas" | "llamadas mal" => { i.recoger_llamadas(o.ends_with("mal")); despertar(h); }
                        "widgets" => { i.recoger_widgets(); despertar(h); }
                        "archivo si" | "archivo no" => { i.respuesta_archivo(o.ends_with("si")); despertar(h); }
                        o if o.starts_with("probar ") => {
                            // aviso de prueba sin pasar por el servidor: «isla probar Título|Cuerpo»
                            let (a, b) = o[7..].split_once('|').unwrap_or((&o[7..], ""));
                            let app = a.split(" · ").next().unwrap_or("").to_string();
                            let (b, ic) = b.split_once('|').unwrap_or((b, ""));
                            let ic = if ic.is_empty() { PEDIR_ICONOS.lock().unwrap().push(app.clone()); clave_app(&app) } else { ic.to_string() };
                            let a = a.split_once(" · ").map_or(a, |x| x.1); // «App · Nombre»
                            let falso = Aviso { id: String::new(), app: app.clone(), aumid: String::new(), titulo: a.into(), cuerpo: b.into(), icono: ic.clone(), hora: 0.0 };
                            i.rafaga = i.contar_aviso(&app);
                            i.aviso_de = Some(falso).filter(abrible);
                            i.aviso = Some((Modo::Aviso { titulo: a.into(), cuerpo: b.into(), icono: ic, app }, Instant::now() + Duration::from_millis(5500)));
                            i.actualizar(h);
                        }
                        o if o.starts_with("vivo ") => {
                            // pruebas sin tocar el estado real: «isla vivo temp|mic|obs|act|agente|nada»
                            let t = ahora_unix();
                            let mut v = EnVivo { crono_llamada: true, ..Default::default() };
                            match &o[5..] {
                                "temp" => v.temporizador = Some(("Pasta".into(), t + 487.0)),
                                "mic" => v.mic = Some(t - 75.0),
                                "obs" => v.obs = Some((true, false, "Juego".into(), "00:12:31".into())),
                                "act" => v.actividad = Some(("Descarga".into(), "nega-4.0.zip · 62 %".into(), t - 14.0, String::new())),
                                "agente" => v.agente = Some(("Claude".into(), "Espera tu respuesta".into())),
                                _ => {}
                            }
                            i.vivo_prueba = if &o[5..] == "nada" { None } else { Some(v) };
                            i.actualizar(h);
                        }
                        o if o.starts_with("forma ") => {
                            // pruebas: «isla forma slim|flotante|muesca|auto»
                            i.forzar_forma = match &o[6..] { "slim" => Some(Forma::Fina), "flotante" => Some(Forma::Flotante), "muesca" => Some(Forma::Muesca), _ => None };
                            i.actualizar(h);
                        }
                        "silenciar" => {
                            // prueba: lo mismo que hace el clic en la alarma, sin abrir la isla grande
                            accion("{\"a\":\"timer_ack\"}");
                        }
                        // pruebas: lo mismo que pulsar «Aa» sin letra y que «siguiente» o «anterior», sin tocar la música
                        "sacude" => { i.esc.sacudir(); despertar(h); }
                        "pasa siguiente" => { i.esc.pulsa(1.0); despertar(h); }
                        "pasa anterior" => { i.esc.pulsa(-1.0); despertar(h); }
                        o if o.starts_with("rueda ") => { i.pasear_letra(o[6..].trim().parse().unwrap_or(1)); despertar(h); }
                        o if o.starts_with("frase ") => {
                            // pruebas: clic en ese punto de la letra («isla frase x y»)
                            let v: Vec<f32> = o[6..].split_whitespace().filter_map(|x| x.parse().ok()).collect();
                            if let [x, y] = v[..] { if let Some(t) = i.esc.letra.as_mut().and_then(|q| q.clic(x, y)) { println!("frase {t:.2}"); i.ir_a_segundo(t); i.actualizar(h); } }
                        }
                        "gpu" => { crate::d2d::GRAFICA_PERDIDA.store(true, std::sync::atomic::Ordering::Relaxed); despertar(h); }
                        o if o.starts_with("canto ") => {
                            // pruebas: «isla canto Título|Artista|Frase 1|Frase 2» («-» = sin letra) o «isla canto off»
                            let t = o[6..].trim();
                            if t.is_empty() || t == "off" {
                                i.prueba_cancion = None;
                            } else {
                                let mut p = t.splitn(3, '|');
                                let titulo = p.next().unwrap_or("Canción").to_string();
                                let artista = p.next().unwrap_or("").to_string();
                                let frases = p.next().unwrap_or("");
                                let filas: Vec<(f64, String)> = frases.split('|').filter(|x| x.trim() != "-").enumerate().map(|(k, x)| (k as f64 * 4.0, x.trim().to_string())).collect();
                                let total = (filas.len().max(1) as f64) * 4.0 + 3.0;
                                i.prueba_cancion = if frases.trim().is_empty() { None } else { Some(PruebaCancion { titulo, artista, filas, inicio: Instant::now(), total }) };
                            }
                            i.actualizar(h);
                        }
                        _ => {}
                    }
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    });
    match r { Some(v) => v, None => DefWindowProcW(h, m, w, l) }
}

/// Orden para la isla («isla ocultar», «isla mostrar»).
pub fn orden(t: &str) {
    ORDENES.lock().unwrap().push(t.to_string());
    let hh = *HWND_ISLA.lock().unwrap();
    if hh != 0 { unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_ORDEN_ISLA, WPARAM(0), LPARAM(0)); } }
}

/// Crea la isla en el hilo de ventanas (oculta hasta que llegan los primeros datos).
pub fn crear(puerto: u16) {
    widgets::PUERTO.store(puerto, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_ventana), hInstance: inst, lpszClassName: w!("NegaIsla"), hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // monitor principal, arriba en el centro (NEGA_ISLA_Y la baja, para pruebas)
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let mr = mi.rcMonitor;
        let sp = escala_en(mr.left + 1, mr.top + 1);
        let (vw, vh) = ((VENT_W * sp).round() as i32, (VENT_H * sp).round() as i32);
        let dy: i32 = std::env::var("NEGA_ISLA_Y").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let x = mr.left + (mr.right - mr.left - vw) / 2;
        let h = match CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            w!("NegaIsla"), w!("Nega · isla"), WS_POPUP,
            x, mr.top + dy, vw, vh, None, None, Some(inst), None,
        ) { Ok(h) => h, Err(_) => { eprintln!("isla: no pude crear la ventana"); return; } };
        *HWND_ISLA.lock().unwrap() = h.0 as isize;
        crate::soltar::aceptar(h);
        let lienzo = match Lienzo::nuevo(h, vw as u32, vh as u32) {
            Ok(l) => { l.escala.set(sp); Some(l) }
            Err(e) => { eprintln!("isla: sin Direct2D ({e})"); None }
        };
        let datos = Datos { escala: 0.9, escala_abierta: 1.0, esquina: 1.0, fuente: "Segoe UI Variable Text".into(), acento: Color::default(), titulo_cerrada: true, musica_viva: true, forma_abierta: "muesca".into(), oculta: true, music_tint_on: true, progress_dots: true, volumen: 100.0, ..Default::default() };
        let modo = Modo::Reposo(hora_y_fecha());
        let (w0, h0, r0) = medidas(&modo, &datos, Forma::Fina);
        I.with(|c| *c.borrow_mut() = Some(Isla {
            lienzo, escala_pantalla: sp, datos, modo,
            ancho: Muelle::suave(w0 * 0.9), alto: Muelle::suave(h0 * 0.9), radio: Muelle::suave(r0 * 0.9), fundido: Muelle::new(1.0, 260.0, 1.0),
            arriba: Muelle::suave(0.0), orejas: Muelle::new(0.0, 220.0, 1.0), forma: Forma::Flotante, forzar_forma: None, cedida: false, vivo_prueba: None,
            cerrada: (0.0, 0.0), esc: Escena::default(), frase_vieja: Default::default(),
            cm: RelojCancion::default(), letra_fade: Muelle::new(1.0, 220.0, 1.0), letra_y: Muelle::new(0.0, 260.0, 1.0), desliz: Muelle::new(0.0, 160.0, 1.0), monitor: MonitorDestino::default(), prueba_cancion: None,
            giro: 0, abierto: false, apertura: Muelle::new(0.0, 260.0, 1.0), arrastre: None, seek_vista: None, vol_vista: None, tinte: None, tinte_clave: String::new(),
            tonos: HashMap::new(), grupos: HashMap::new(), arch: EstadoArchivos::default(), wid: EstadoW::default(), lla: EstadoL::default(), raton_en: None, brillo: Muelle::new(0.0, 120.0, 1.0), pestana: "music", ctl: Controles::default(), campo: Campo::default(), foco_antes: 0, minutos: 20.0, clips: Vec::new(), filtro_clip: "all", copiado: None, niveles: [Muelle::new(0.0, 420.0, 1.0), Muelle::new(0.0, 420.0, 1.0)], nivel_mio: Instant::now(), nivel_envio: Instant::now(), pintado: Instant::now(), vol_mio: Instant::now(), play_mio: None, pest_fade: Muelle::new(1.0, 120.0, 1.0), viaje: 0.0, forma_cerrada: Forma::Flotante, desp: Muelle::new(0.0, 260.0, 1.0), solido: Muelle::new(0.0, 120.0, 1.0),
            aviso: None, aviso_de: None, silenciadas: HashMap::new(), ultimos: HashMap::new(), rafaga: 0, en_gota: false, velo: Muelle::new(1.0, 260.0, 1.0), bot_fade: Muelle::new(0.0, 160.0, 1.0), vistos: HashSet::new(), mic_antes: None, bat_antes: None, evento_visto: None, primera: true, region: (0, 0), inicio: Instant::now(), raton: false,
        }));
        let hh = h.0 as isize;
        let (mx, my) = ((mr.left + mr.right) / 2, mr.top + 10);
        std::thread::spawn(move || sondear(puerto, hh, mx, my));
    }
}

/// Hilo que lee el estado cada poco y descarga carátulas e iconos nuevos.
fn sondear(puerto: u16, hh: isize, mut mx: i32, mut my: i32) {
    let mut ses: Option<crate::http::Sesion> = None;
    let mut arte_visto = String::new();
    // de cada app que suena, si su icono ya está bajado o cuándo se intentó por última vez
    let mut media_iconos: HashMap<String, Option<Instant>> = HashMap::new();
    let mut letras_intento = String::new();
    let mut iconos_vistos: HashSet<String> = HashSet::new();
    let mut fuente_pedida = String::new();
    // apps del menú inicio (nombre, id, icono), en minúsculas; se renuevan cada 10 min
    let mut apps: Vec<(String, String, String)> = Vec::new();
    let mut apps_en: Option<Instant> = None;
    // tiempo actual (open-meteo), solo cuando el reposo lo pide; se renueva cada 20 min
    let mut clima: Option<(String, Clima, Instant)> = None;
    let traza = std::env::var_os("NEGA_TRAZA").is_some();
    loop {
        if ses.is_none() { ses = crate::http::Sesion::nueva(if puerto == 0 { 8765 } else { puerto }); }
        // órdenes pendientes para el servidor (silenciar la alarma…)
        let acciones: Vec<String> = std::mem::take(&mut *ACCIONES.lock().unwrap());
        let mut tras_accion = false;
        for a in acciones {
            if let Some(s) = ses.as_mut() {
                let _ = match a.strip_prefix("DELETE ") {
                    Some(ruta) => s.envia("DELETE", ruta, "", b""),
                    None if a.starts_with("POST ") => {
                        // «POST /ruta {json}»: lo que no pasa por la acción local
                        let (ruta, cuerpo) = a[5..].split_once(' ').unwrap_or((&a[5..], "{}"));
                        s.post(ruta, "Content-Type: application/json\r\n", cuerpo.as_bytes())
                    }
                    None if a.starts_with("{\"a\":\"fileaction\"") => {
                        let (c, cuerpo) = s.post_leer("/api/local/action", "Content-Type: application/json\r\n", a.as_bytes());
                        let bien = c == 200 && json::leer(&cuerpo).get("ok").bool_o(false);
                        avisar(if bien { "archivo si" } else { "archivo no" });
                        c
                    }
                    None => s.post("/api/local/action", "Content-Type: application/json\r\n", a.as_bytes()),
                };
                tras_accion = true;
            }
        }
        let mut espera = if tras_accion { 150 } else { 1500 };
        if let Some(s) = ses.as_mut() {
            let t0 = Instant::now();
            let (c, cuerpo) = s.get(&format!("/api/local/state?lite=1&mx={mx}&my={my}"));
            if traza { println!("traza estado {c} {} bytes en {} ms", cuerpo.len(), t0.elapsed().as_millis()); }
            if c == 200 {
                let v = json::leer(&cuerpo);
                let mut d = leer_datos(&v);
                crate::tecla::poner(v.get("startMenu").texto());
                // centro del monitor elegido: el servidor da el estado de la ventana de ESE monitor
                if let Some(md) = monitor_de(&v) {
                    mx = md.x.saturating_add(md.w / 2);
                    my = md.y.saturating_add(md.h / 2);
                }
                // el clima solo se pide si el reposo lo enseña, y se cachea 20 minutos
                if d.idle == "time_weather" {
                    if let Some((nombre, lat, lon)) = ciudad_clima(&v) {
                        let toca = clima.as_ref().map_or(true, |(n, _, t)| *n != nombre || t.elapsed() >= Duration::from_secs(1200));
                        if toca {
                            if let Some(c) = pedir_clima(lat, lon) { clima = Some((nombre.clone(), c, Instant::now())); }
                        }
                        if let Some((n, c, _)) = &clima { if *n == nombre { d.clima = Some(c.clone()); } }
                    }
                }
                if let Some(m) = &d.musica {
                    if m.sonando { espera = espera.min(700); }
                    if !m.arte.is_empty() && m.arte != arte_visto {
                        let (c2, b) = s.get_bytes(&format!("/api/art?k={}", m.arte));
                        if c2 == 200 { arte_visto = m.arte.clone(); d.fondo = crate::d2d::fondo_arte(&b); d.arte = Some((m.arte.clone(), b)); }
                    }
                    // icono de la app que suena para la insignia de la carátula
                    if !m.exe.is_empty() && media_iconos.get(&m.exe).map_or(true, |t| t.map_or(false, |t| t.elapsed() > Duration::from_secs(20))) {
                        let (c2, b) = s.get_bytes(&format!("/api/appicon?p={}", codificar_url(&m.exe)));
                        media_iconos.insert(m.exe.clone(), (c2 != 200).then(Instant::now));
                        if c2 == 200 { d.iconos.push((clave_media_app(&m.exe), b)); }
                    }
                    // la letra se pide al servidor igual que hace la isla HTML (solo con música sonando)
                    if d.lyrics_on {
                        let clave = format!("{}|{}", m.titulo, m.artista);
                        let falta = d.letras.as_ref().map_or(true, |l| l.clave != clave);
                        if falta && letras_intento != clave {
                            let (c2, b) = s.get("/api/lyrics");
                            if c2 == 200 {
                                let lv = json::leer(&b);
                                if let Some(l) = leer_letras(&lv, &clave) {
                                    letras_intento = clave.clone();
                                    d.letras = Some(l);
                                } else if lv.get("off").verdad() {
                                    letras_intento = clave;
                                }
                            }
                        }
                    } else {
                        letras_intento.clear();
                    }
                }
                // cuentas atrás y cronómetros: se refrescan antes para que el número no se atrase
                if d.vivo.alarma || d.vivo.temporizador.is_some() { espera = espera.min(1000); }
                if apps_en.map_or(true, |t| t.elapsed() > Duration::from_secs(600)) {
                    let (c2, cu) = s.get("/api/local/startapps");
                    if c2 == 200 {
                        apps_en = Some(Instant::now());
                        apps = json::leer(&cu).get("apps").lista().iter().map(|x| (x.get("name").texto().to_lowercase(), x.get("id").texto().to_lowercase(), x.get("icon").texto().to_string())).collect();
                    }
                }
                // sin icono propio, el de la app instalada (como la isla HTML); si no hay, insignia con iniciales
                let mut pedir: Vec<(String, String)> = PEDIR_ICONOS.lock().unwrap().drain(..).map(|a| (a, String::new())).collect();
                for a in d.avisos.iter_mut() {
                    // el icono instalado va antes que el del aviso, que a veces trae mucho margen y sale diminuto
                    let am = a.aumid.to_lowercase();
                    if a.icono.is_empty() || (!am.is_empty() && apps.iter().any(|x| x.1 == am && !x.2.is_empty())) { a.icono = clave_app(&a.app); pedir.push((a.app.clone(), a.aumid.clone())); }
                }
                for (app, aumid) in pedir {
                    let k = clave_app(&app);
                    if !iconos_vistos.insert(k.clone()) { continue; }
                    if let Some(ruta) = icono_instalado(&apps, &app, &aumid) {
                        let (c2, b) = s.get_bytes(&format!("/api/appicon?p={}", codificar_url(ruta)));
                        if c2 == 200 {
                            if let Some(c) = crate::d2d::colores_icono(&b) { d.colores_icono.push((k.clone(), c)); }
                            d.iconos.push((k, b));
                        }
                    }
                }
                // iconos de los accesos del lanzador y de las tareas en marcha, una sola vez cada uno
                let mut faltan: Vec<(String, String)> = d.accesos.iter().filter(|a| !a.icono.is_empty()).map(|a| (a.icono.clone(), a.icono.clone())).collect();
                faltan.extend(d.tareas.iter().filter(|t| !t.icono.is_empty()).map(|t| (clave_icono_actividad(&t.icono), format!("/api/appicon?p={}", codificar_url(&t.icono)))));
                for (k, ruta) in faltan {
                    if !iconos_vistos.insert(k.clone()) { continue; }
                    let (c2, b) = s.get_bytes(&ruta);
                    if c2 == 200 { d.iconos.push((k, b)); }
                }
                // miniaturas de las fotos del Estante y del móvil, de pocas en pocas para no retrasar lo demás
                let mut hechas = 0;
                for f in d.archivos.iter().filter(|f| archivos::es_foto(&f.nombre)) {
                    let k = archivos::clave_mini(f);
                    if hechas >= 4 || iconos_vistos.contains(&k) { continue; }
                    iconos_vistos.insert(k.clone());
                    hechas += 1;
                    let ruta = format!("{}\\{}", if f.movil { &d.carpeta_movil } else { &d.carpeta_estante }, f.nombre);
                    if let Some(b) = crate::d2d::miniatura(&ruta, 220, archivos::giro_exif) { d.iconos.push((k, b)); }
                }
                if archivos::QUIERE_QR.load(std::sync::atomic::Ordering::Relaxed) {
                    archivos::QUIERE_QR.store(false, std::sync::atomic::Ordering::Relaxed);
                    let (c2, cu) = s.get("/api/local/state");
                    if c2 == 200 {
                        let e = json::leer(&cu);
                        let k = format!("qr:{}", e.get("url").texto());
                        let b = archivos::datos_de_uri(e.get("qrPng").texto());
                        if !b.is_empty() && iconos_vistos.insert(k.clone()) { d.iconos.push((k, b)); }
                    }
                }
                if let Some((_, _, _, ruta)) = &d.vivo.actividad {
                    let k = clave_icono_actividad(ruta);
                    if !ruta.is_empty() && iconos_vistos.insert(k.clone()) {
                        let (c2, b) = s.get_bytes(&format!("/api/appicon?p={}", codificar_url(ruta)));
                        if c2 == 200 { d.iconos.push((k, b)); }
                    }
                }
                for a in &d.avisos {
                    if !a.icono.is_empty() && !a.icono.starts_with("app:") && iconos_vistos.insert(a.icono.clone()) {
                        let (c2, b) = s.get_bytes(&format!("/api/notif-icon/{}", a.icono));
                        if c2 == 200 {
                            if let Some(c) = crate::d2d::colores_icono(&b) { d.colores_icono.push((a.icono.clone(), c)); }
                            d.iconos.push((a.icono.clone(), b));
                        }
                    }
                }
                // fuentes que la isla HTML trae en la web y Windows no tiene (Nunito, Quicksand…)
                if !d.fuente.starts_with("Segoe") && d.fuente != fuente_pedida {
                    fuente_pedida = d.fuente.clone();
                    let (c2, b) = s.get_bytes(&format!("/static/fonts/{}.woff2", d.fuente.to_lowercase().replace(' ', "-")));
                    if c2 == 200 { d.fuente_datos = Some(b); }
                }
                if PEDIR_CONTROLES.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    let (c2, cu) = s.get("/api/local/controls");
                    if c2 == 200 {
                        let c = json::leer(&cu);
                        d.controles = Some(Controles { brillo: c.get("brightness").num().map(|x| x as f32), noche: c.get("nightlight").bool_o(false), energia: { let x = c.get("powerMode").texto(); if x.is_empty() { "balanced".into() } else { x.to_string() } } });
                    }
                }
                if CLIPS_ABIERTO.load(std::sync::atomic::Ordering::Relaxed) {
                    let (c2, cu) = s.get("/api/clip");
                    if c2 == 200 {
                        let cl = leer_clips(&json::leer(&cu));
                        // miniaturas de las imágenes copiadas (con tope, para no llenar la memoria)
                        for c in cl.iter().filter(|c| c.tipo == "image").take(30) {
                            let k = format!("clip:{}", c.id);
                            if !iconos_vistos.insert(k.clone()) { continue; }
                            let (c3, b) = s.get_bytes(&format!("/api/local/clip_img/{}", c.id));
                            if c3 == 200 { d.iconos.push((k, b)); }
                        }
                        d.clips = Some(cl);
                    }
                }
                // si la ventana aún no ha recogido el envío anterior, no se le pierden sus controles
                let mut hueco = DATOS.lock().unwrap();
                if let Some(x) = hueco.as_mut() {
                    // ni sus imágenes: ya constan como pedidas y no volverían a bajarse (icono en blanco para siempre)
                    if d.controles.is_none() { d.controles = x.controles.take(); }
                    if d.arte.is_none() { d.arte = x.arte.take(); d.fondo = x.fondo.take(); }
                    if d.fuente_datos.is_none() { d.fuente_datos = x.fuente_datos.take(); }
                    if d.clips.is_none() { d.clips = x.clips.take(); }
                    if d.letras.is_none() { d.letras = x.letras.take(); }
                    let mut ic = std::mem::take(&mut x.iconos); ic.append(&mut d.iconos); d.iconos = ic;
                    let mut co = std::mem::take(&mut x.colores_icono); co.append(&mut d.colores_icono); d.colores_icono = co;
                }
                if traza { println!("traza envío oculta={} isla={:?} hf={:?} full={:?} regla={} a los {} ms", d.oculta, v.get("island"), v.get("hideInFullscreen"), v.get("fgFull"), regla_de(&v), t0.elapsed().as_millis()); }
                *hueco = Some(d);
                drop(hueco);
                unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_DATOS, WPARAM(0), LPARAM(0)); }
            } else if c == 0 {
                ses = None; // el servidor se ha reiniciado: conexión nueva
                espera = 3000;
            }
        }
        // duerme hasta el siguiente sondeo o hasta que una acción pida ir al momento
        let (cerrojo, aviso) = &DESPIERTA;
        let mut pendiente = cerrojo.lock().unwrap();
        if *pendiente {
            *pendiente = false;
        } else {
            let _ = aviso.wait_timeout(pendiente, Duration::from_millis(espera));
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn elige_la_frase_de_la_letra_por_tiempo() {
        let l = Letras {
            clave: "Tema|Artista".into(),
            filas: vec![(1.0, "Primera".into()), (4.5, "Segunda".into()), (9.0, "  ".into()), (12.0, "Última".into())],
            ..Default::default()
        };
        assert_eq!(letra_en(&l, 0.5), None);
        assert_eq!(letra_en(&l, 1.0), Some(("Primera".into(), 1.0, 4.5)));
        assert_eq!(letra_en(&l, 5.0), Some(("Segunda".into(), 4.5, 9.0)));
        assert_eq!(letra_en(&l, 10.0), Some((String::new(), 9.0, 12.0)));
        assert_eq!(letra_en(&l, 99.0), Some(("Última".into(), 12.0, 16.5)));
    }

    #[test]
    fn casilla_de_texto() {
        let mut c = Campo::default();
        for u in "hola ñu 😀".encode_utf16() { c.letra(u); }
        assert_eq!(c.valor(), "hola ñu 😀");
        c.tecla(0x08, false);
        c.tecla(0x08, true); // Ctrl+retroceso borra la palabra
        assert_eq!(c.valor(), "hola ");
        c.tecla(0x24, false);
        c.mete("a\nb");
        assert_eq!((c.valor(), c.pos), ("a bhola ".to_string(), 3));
        c.tecla(0x2E, false);
        assert_eq!(c.valor(), "a bola ");
        c.tecla(0x25, false); c.tecla(0x25, false); c.tecla(0x25, false); c.tecla(0x25, false); c.tecla(0x08, false);
        assert_eq!(c.pos, 0);
    }
    #[test]
    fn portapapeles_filtros_y_busqueda() {
        let v = json::leer(r#"[{"id":1,"type":"text","value":"Hola mundo","time":5,"pinned":true},{"id":2,"type":"text","value":" https://a.es/x "},
            {"id":3,"type":"files","value":[{"name":"a.txt"},{"name":"b.png"}],"paths":["C:\\a.txt","C:\\b.png"]},{"id":4,"type":"image","value":{"w":10,"h":20}}]"#);
        let c = leer_clips(&v);
        assert_eq!(c.iter().map(|x| x.tipo).collect::<Vec<_>>(), ["text", "link", "files", "image"]);
        assert_eq!((c[2].texto.as_str(), c[2].rutas.len(), c[3].texto.as_str()), ("a.txt, b.png", 2, "Imagen · 10×20 px"));
        let fr = vec![("Correo".to_string(), "hola".to_string())];
        let ids = |f: &str, q: &str| cl_visibles(&c, &fr, f, q).iter().map(|x| x.2.map_or(0, |c| c.id)).collect::<Vec<_>>();
        assert_eq!(ids("all", ""), [1, 2, 3, 4]);
        assert_eq!(ids("pin", ""), [1]);
        assert_eq!(ids("link", ""), [2]);
        assert_eq!(ids("all", "HOLA"), [1]);
        assert_eq!(ids("snippets", "corr"), [0]);
        assert!(cl_filtro(6).x + cl_filtro(6).w <= 450.1);
    }

    #[test]
    fn accesos_del_lanzador() {
        let a = |t: &str| leer_acceso(&json::leer(t), 2);
        assert_eq!(a(r#"{"label":"","path":"https://www.youtube.com/?hl=es"}"#).nombre, "Youtube");
        assert_eq!(a(r#"{"label":"Mi web","path":"https://a.es"}"#).nombre, "Mi web");
        assert_eq!(a(r#"{"label":"","path":"C:\\Juegos\\Prism Launcher.exe"}"#).nombre, "Prism Launcher");
        assert_eq!(a(r#"{"label":"","path":""}"#), Acceso { nombre: "Espacio 3".into(), ..Default::default() });
        assert_eq!(leer_acceso(&json::leer("null"), 0).nombre, "Espacio 1");
        assert!(la_hueco(5).x + la_hueco(5).w <= 450.1 && la_hueco(5).y + la_hueco(5).h < LA_ALTO);
        assert_eq!((dura(42.0), dura(3723.0)), ("0:42".to_string(), "1:02:03".to_string()));
    }

    #[test]
    fn barras_de_controles() {
        let (b, v) = (co_barra(0), co_barra(1));
        assert_eq!(co_valor(1, v.y - 50.0), 100.0);
        assert_eq!(co_valor(1, v.y + v.h + 50.0), 0.0);
        assert_eq!(co_valor(0, b.y + b.h + 50.0), 10.0); // el brillo nunca se apaga del todo
        assert_eq!(co_valor(1, v.y + v.h / 2.0), 50.0);
        // nada se pisa ni se sale de la isla
        assert!(co_boton(2).x + co_boton(2).w <= 450.1 && co_boton(5).y + co_boton(5).h <= 192.0);
        assert!(co_energia(2).x + co_energia(2).w <= 450.1);
    }

    #[test]
    fn lista_de_avisos_filas_y_tiempos() {
        assert_eq!(alto_avisos(0.0), 244.0);
        let av = |id: &str, t: &str| Aviso { id: id.into(), app: "WhatsApp".into(), aumid: "w".into(), titulo: t.into(), cuerpo: id.into(), icono: String::new(), hora: 0.0 };
        // tres chats mezclados: cada uno en su tarjeta, por orden del último mensaje
        let v = [av("1", "Fluidos"), av("2", "Noe"), av("3", "Noe"), av("4", "Fluidos"), av("5", "Noe"), av("6", "Marta")];
        let g = grupos_de(&v, |_| 0.0);
        assert_eq!(g.iter().map(|x| x.cuales.clone()).collect::<Vec<_>>(), vec![vec![0, 3], vec![1, 2, 4], vec![5]]);
        assert_eq!(largo_avisos(&g), 3.0 * AV_PASO);
        assert_eq!(tope_avisos(largo_avisos(&g)), 0.0);
        assert_eq!(aviso_en(100.0, AV_Y + 1.0, 0.0, &g), Some((0, None)));
        assert_eq!(aviso_en(100.0, AV_Y + 40.0, AV_PASO, &g), Some((1, None))); // plegado: toda la tarjeta es la cabecera
        assert_eq!(aviso_en(100.0, AV_Y + AV_PASO - 2.0, 0.0, &g), None); // el hueco entre tarjetas
        // «Noe» abierto: la cabecera pliega, los mensajes van uno a uno y «Marta» baja
        let c = g[1].clave.clone();
        let g = grupos_de(&v, |x| if x == c { 1.0 } else { 0.0 });
        assert_eq!(aviso_en(100.0, AV_Y + AV_PASO + 10.0, 0.0, &g), Some((1, None)));
        for m in 0..3 { assert_eq!(aviso_en(100.0, AV_Y + AV_PASO + 28.0 + 8.0 + m as f32 * AV_MENSAJE, 0.0, &g), Some((1, Some(m)))); }
        assert!(g[2].y > 2.0 * AV_PASO + 2.0 * AV_MENSAJE);
        // sin título no se juntan, y dos apps con el mismo título tampoco
        let mut otro = av("9", "Noe"); otro.app = "Discord".into();
        assert_eq!(grupos_de(&[av("7", ""), av("8", ""), av("3", "Noe"), otro], |_| 0.0).len(), 4);
        let t = ahora_unix();
        assert_eq!(hace(t - 5.0, false, "24"), "ahora");
        assert_eq!(hace(t - 310.0, false, "24"), "5 min");
        assert_eq!(hace(t - 7300.0, false, "24"), "2 h");
        assert_eq!(hora_str(0, 5, "12"), "12:05 a. m.");
    }

    #[test]
    fn botones_del_aviso_caben() {
        for s in [0.8, 1.0, 1.3] {
            for rafaga in [false, true] {
                let v = botones_aviso(410.0 * s, 106.0 * s, s, rafaga);
                assert!(v.windows(2).all(|p| p[0].0.x + p[0].0.w < p[1].0.x));
                let u = v.last().unwrap().0;
                assert!(u.x + u.w <= 410.0 * s && u.y + u.h < 106.0 * s && u.y >= 64.0 * s); // no pisan el texto
            }
        }
        assert_eq!((min_hasta_manana(4, 30), min_hasta_manana(8, 0), min_hasta_manana(23, 0)), (210, 1440, 540));
        assert_eq!(cuerpo_util("WhatsApp", "WhatsApp", "You may have new messages"), "");
        assert_eq!(cuerpo_util(" hola ", "WhatsApp", "Laura"), "hola");
        let av = |app: &str, id: &str| Aviso { id: String::new(), app: app.into(), aumid: id.into(), titulo: String::new(), cuerpo: String::new(), icono: String::new(), hora: 0.0 };
        assert!(abrible(&av("WhatsApp", "")) && abrible(&av("", "x")) && !abrible(&av("Nega", "")) && !abrible(&av("", "")));
    }
    #[test]
    fn aviso_en_una_o_dos_lineas() {
        let cabe = |t: &str| t.chars().count() <= 10;
        assert!(parte_cuerpo("  ", cabe).is_empty());
        assert_eq!(parte_cuerpo("hola\nqué tal", cabe), vec!["hola qué", "tal"]);
        assert_eq!(parte_cuerpo("corto", cabe), vec!["corto"]);
        assert_eq!(parte_cuerpo("sinespaciosmuylargo", cabe).len(), 1);
    }

    #[test]
    fn temas_claro_y_oscuro() {
        let b = tema_de("blanco");
        assert!(b.texto.0 < 0.2 && b.fondo.0 > 0.9);
        assert!(b.borde.0 < 0.01 && b.borde.3 > 0.1);
        let n = tema_de("negro");
        assert!(n.texto.0 > 0.9 && n.fondo.0 < 0.1);
        assert!(n.borde.0 > 0.99);
        let c = tema_de("cristal");
        assert!(c.fondo.0 > 0.1 && c.fondo.0 < 0.3);
    }

    #[test]
    fn temperatura_y_monitor() {
        assert_eq!(temp_fmt(14.4, "C"), "14°");
        assert_eq!(temp_fmt(20.0, "F"), "68°F");
        let v = json::leer(r#"{"islandMonitor":"disp:1","displays":[{"x":0,"y":0,"width":1920,"height":1080,"primary":true},{"x":1920,"y":0,"width":2560,"height":1440,"primary":false}]}"#);
        let m = monitor_de(&v).unwrap();
        assert_eq!((m.x, m.y, m.w, m.h), (1920, 0, 2560, 1440));
        let v2 = json::leer(r#"{"islandMonitor":"primary","displays":[{"x":0,"y":0,"width":1920,"height":1080,"primary":false},{"x":1920,"y":0,"width":2560,"height":1440,"primary":true}]}"#);
        let m2 = monitor_de(&v2).unwrap();
        assert_eq!((m2.x, m2.w), (1920, 2560));
    }

    #[test]
    fn datos_del_estado_para_letra_clima_y_tema() {
        let v = json::leer(r#"{"theme":"blanco","idleShow":"cpu","clock24":"12","tempUnit":"F","lyrics":true,"hudCpu":false,
            "stats":{"cpu":24.6,"ram":52.4},"serverTime":100.0,
            "lyricsData":{"key":"Tema|Artista","synced":[[0,"Hola"],[3,"Mundo"]]},
            "media":{"title":"Tema","artist":"Artista","playing":true,"position":2.0,"duration":200,"posAt":99.5,"hasArt":false}}"#);
        let d = leer_datos(&v);
        assert_eq!(d.idle, "cpu");
        assert_eq!(d.texto.0 < 0.2, true);
        assert_eq!(d.cpu.round() as i32, 25);
        assert_eq!(d.ram.round() as i32, 52);
        let l = d.letras.as_ref().unwrap();
        assert_eq!(l.clave, "Tema|Artista");
        assert_eq!(letra_en(l, 2.5), Some(("Hola".into(), 0.0, 3.0)));
        let m = d.musica.as_ref().unwrap();
        assert_eq!((m.pos, m.dur, m.pos_at), (2.0, 200.0, 99.5));
        let vacio = leer_datos(&json::leer(r#"{"lyrics":true,"lyricsData":null}"#));
        assert!(vacio.letras.is_none());
        // artKey numérico (el que manda Spotify) y exe de la app para la insignia
        let con_arte = leer_datos(&json::leer(r#"{"media":{"title":"T","artist":"A","playing":false,"duration":100,"hasArt":true,"artKey":80741991,"app":"Spotify","exe":"C:\\Spotify\\Spotify.exe"}}"#));
        let ma = con_arte.musica.as_ref().unwrap();
        assert_eq!(ma.arte, "80741991");
        assert_eq!(ma.app, "Spotify");
        assert!(ma.exe.ends_with("Spotify.exe"));
    }

    #[test]
    fn isla_abierta_alturas_y_pestanas() {
        let mut d = Datos { escala_abierta: 0.95, lyrics_on: true, music_tint_on: true, progress_dots: true, ..Default::default() };
        let sinc = Letras { clave: "A|B".into(), filas: vec![(0.0, "Hola".into()), (3.0, "Mundo".into())], ..Default::default() };
        let plano = Letras { clave: "A|B".into(), plano: vec!["uno".into(), "dos".into()], ..Default::default() };
        assert_eq!(layout_abierto(&d, InfoAbierta::default(), None).h, 244.0);
        let repro = InfoAbierta { has: true, sinc: false, panel: false };
        assert_eq!(layout_abierto(&d, repro, None).h, 204.0);
        let panel = InfoAbierta { has: true, sinc: false, panel: true };
        assert_eq!(layout_abierto(&d, panel, Some(&plano)).h, 268.0);
        let con_sinc = InfoAbierta { has: true, sinc: true, panel: true };
        let ls = layout_abierto(&d, con_sinc, Some(&sinc));
        assert_eq!(ls.h, 336.0);
        assert_eq!(ls.art.w, 124.0);
        assert!(ls.seek.y + 16.0 <= ls.bottom_y && ls.bottom_y < ls.h);
        // la barra de progreso queda dentro del cuerpo en todas las alturas
        let lp = layout_abierto(&d, panel, Some(&plano));
        assert!(lp.seek.y + 16.0 <= lp.bottom_y && lp.bottom_y < lp.h);
        // con las letras apagadas vuelve el reproductor sin letra
        d.lyrics_on = false;
        assert_eq!(layout_abierto(&d, panel, Some(&sinc)).h, 204.0);
        // pestañas ocultas: no se dibujan ni se pueden pulsar
        d.tabs_ocultas = vec!["phone".into(), "calls".into()];
        let l2 = layout_abierto(&d, repro, None);
        assert!(l2.tabs.iter().all(|(k, _)| *k != "phone" && *k != "calls"));
        assert_eq!(l2.tabs.len(), 9);
        // botones de pestaña dentro de la barra, sin solaparse
        for w in l2.tabs.windows(2) { assert!(w[0].1.x + w[0].1.w <= w[1].1.x); }
        assert!(l2.tabs.last().unwrap().1.x + 22.0 <= l2.settings.x);
    }

    #[test]
    fn letras_planas_mensajes_y_fin() {
        let lv = json::leer(r#"{"key":"T|A","synced":[],"plain":"uno\ndos\n\n tres "}"#);
        let l = leer_letras(&lv, "T|A").unwrap();
        assert_eq!(l.plano, vec!["uno", "dos", "tres"]);
        assert!(!l.sin_letra);
        assert_eq!(sueltas(Some(&l)).len(), 3);
        let no = leer_letras(&json::leer(r#"{"key":"T|A","synced":[],"plain":"","none":true}"#), "T|A").unwrap();
        assert!(no.sin_letra);
        assert!(sueltas(Some(&no)).is_empty() && sueltas(None).is_empty());
        // de otra canción no vale
        assert!(leer_letras(&lv, "Otra|Cancion").is_none());
        let l2 = Letras { clave: "T|A".into(), filas: vec![(1.0, "Hola mundo".into()), (4.0, "♪".into())], ..Default::default() };
        assert!(!letras_terminadas(&l2, 5.0));
        assert!(letras_terminadas(&l2, 6.0));
        assert_eq!(escapar_json("a\"b\\c"), "a\\\"b\\\\c");
    }

    #[test]
    fn obedece_los_ajustes_de_avisos() {
        let d = leer_datos(&json::leer(r#"{"notifDnd":true,"notifIsland":false,"notifDuration":12,"fgExe":"Juego.exe","appRules":[{"exe":"juego","mode":"hide"}]}"#));
        assert!(d.no_molestar && !d.avisos_isla && d.aviso_seg == 12.0 && d.oculta);
        let d = leer_datos(&json::leer(r#"{"fgExe":"otra.exe","appRules":[{"exe":"juego","mode":"hide"}]}"#));
        assert!(!d.no_molestar && d.avisos_isla && d.aviso_seg == 6.0 && !d.oculta);
    }

    #[test]
    fn la_letra_encima_de_los_juegos() {
        let con = |exe: &str, suena: bool, on: bool, extra: &str| leer_datos(&json::leer(&format!(
            r#"{{"gameLyrics":{on},"fgFull":true,"fgBig":true,"shapeMax":"slim","fgExe":"{exe}","media":{{"title":"T","artist":"A","playing":{suena}}}{extra}}}"#)));
        let d = con("FC26.exe", true, true, "");
        assert!(d.juego && !d.oculta && forma_de(&d, false) != Forma::Fina);
        // apagada, en pausa, con un vídeo o con «ocultar» para ese juego: escondida como siempre
        for d in [con("FC26.exe", true, false, ""), con("FC26.exe", false, true, ""), con("chrome.exe", true, true, ""), con("FC26.exe", true, true, r#","appRules":[{"exe":"fc26","mode":"hide"}]"#)] { assert!(!d.juego && d.oculta); }
        // fuera del juego no cambia nada
        assert!(!leer_datos(&json::leer(r#"{"gameLyrics":true,"media":{"title":"T","playing":true}}"#)).juego);
    }

    #[test]
    fn el_panel_mas_grande_cabe_en_la_ventana() {
        let alto = [alto_avisos(9999.0), CO_ALTO, LA_ALTO, RE_ALTO, CL_Y + CL_ALTO + 8.0, 336.0].into_iter().fold(0.0, f32::max);
        assert!(W_ABIERTO * 1.6 + 2.0 * 15.0 <= VENT_W && alto * 1.6 + 60.0 <= VENT_H, "{alto}");
    }

    #[test]
    fn estado_abierto_y_acciones() {
        let v = json::leer(r#"{"lyrics":false,"musicTint":false,"islandOpenScale":90,"shapeOpen":"flotante","tabsHidden":["phone"],
            "progressStyle":"onda","audio":{"volume":42},"shapeIdle":"flotante"}"#);
        let d = leer_datos(&v);
        assert_eq!(d.escala_abierta, 0.9);
        assert_eq!(d.forma_abierta, "flotante");
        assert_eq!(d.tabs_ocultas, vec!["phone"]);
        assert!(!d.lyrics_on);
        assert!(!d.music_tint_on);
        assert_eq!((d.volumen, d.vol_app), (42.0, 42.0));
        let app = leer_datos(&json::leer(r#"{"audio":{"volume":100,"appAudio":{"name":"Spotify","volume":78}}}"#));
        assert_eq!((app.volumen, app.vol_app), (100.0, 78.0));
        assert!(!d.progress_dots);
        let vacio = leer_datos(&json::leer(r#"{}"#));
        assert!(vacio.music_tint_on && vacio.progress_dots && vacio.lyrics_on == false);
        assert_eq!(vacio.forma_abierta, "muesca");
        // el estado abierto sin música es el vacío; con letra solo si está encendida
        let mut isla_d = Datos { lyrics_on: true, ..Default::default() };
        let sinc = Letras { clave: "T|A".into(), filas: vec![(0.0, "uno".into())], ..Default::default() };
        isla_d.letras = Some(sinc);
        assert_eq!(layout_abierto(&isla_d, InfoAbierta { has: true, sinc: true, panel: true }, isla_d.letras.as_ref()).h, 336.0);
    }
}

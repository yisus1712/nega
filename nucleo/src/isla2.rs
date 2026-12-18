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
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::d2d::{rect, Alinear, Color, Lienzo};
use crate::json::{self, Valor};
use crate::muelle::Muelle;

const WM_APP_DATOS: u32 = WM_APP + 21;
const WM_APP_ORDEN_ISLA: u32 = WM_APP + 22;
const TEMPORIZADOR: usize = 7;
/// Tamaño de la ventana (lógico): cabe la isla más grande sin redimensionar la ventana.
const VENT_W: f32 = 560.0;
const VENT_H: f32 = 190.0;
/// Radio de las «orejas» que unen la muesca con el borde de la pantalla.
const OREJA: f32 = 10.0;

static HWND_ISLA: Mutex<isize> = Mutex::new(0);
static DATOS: Mutex<Option<Datos>> = Mutex::new(None);
static ORDENES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Apps cuyo icono instalado hace falta (avisos de prueba o eventos sin icono propio).
static PEDIR_ICONOS: Mutex<Vec<String>> = Mutex::new(Vec::new());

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

fn codificar_url(t: &str) -> String {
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
fn reloj(seg: f64) -> String {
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
    oculta: bool,        // pantalla completa, isla apagada…
    retraso_abrir: u32,     // openDelay (ms)
    forma_reposo: String,   // shapeIdle: escritorio sin ventana delante
    forma_ventana: String,  // shapeWindowed
    forma_max: String,      // shapeMax: ventana maximizada («slim» = rayita)
    fg_grande: bool,
    fg_ventana: bool,
    hueco: f32,             // topGap
    ancho_fino: f32,        // slimWidth
    cristal: bool,
    opacidad: f32,
    intensidad: f32,
    color_cristal: Color,
    tema: Color,
    musica: Option<Musica>,
    avisos: Vec<Aviso>,
    eventos_top: f64,
    evento_texto: String,
    arte: Option<(String, Vec<u8>)>,
    iconos: Vec<(String, Vec<u8>)>,
    colores_icono: Vec<(String, (Color, Option<Color>))>,
    fuente_datos: Option<Vec<u8>>,
}

#[derive(Clone, Default, PartialEq)]
struct Musica { titulo: String, artista: String, sonando: bool, arte: String }

#[derive(Clone, Default, PartialEq)]
struct Aviso { id: String, app: String, aumid: String, titulo: String, cuerpo: String, icono: String }

impl Default for Color { fn default() -> Self { Color::rgb(238, 243, 248) } }

fn hex(h: &str) -> Option<Color> {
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

fn fuente_de(clave: &str) -> String {
    match clave {
        "nunito" => "Nunito",
        "quicksand" => "Quicksand",
        "comfortaa" => "Comfortaa",
        _ => "Segoe UI Variable Text",
    }.to_string()
}

fn leer_datos(v: &Valor) -> Datos {
    let m = v.get("media");
    let musica = if m.get("title").texto().is_empty() { None } else {
        Some(Musica {
            titulo: m.get("title").texto().to_string(),
            artista: m.get("artist").texto().to_string(),
            sonando: m.get("playing").bool_o(false),
            arte: if m.get("hasArt").verdad() { m.get("artKey").texto().to_string() } else { String::new() },
        })
    };
    let avisos = v.get("notifs").lista().iter().take(5).map(|n| Aviso {
        id: format!("{}-{}", match n.get("id") { Valor::Num(x) => format!("{x}"), o => o.texto().to_string() }, n.get("time").num().unwrap_or(0.0)),
        app: n.get("app").texto().to_string(),
        aumid: n.get("aumid").texto().to_string(),
        titulo: n.get("title").texto().to_string(),
        cuerpo: { let b = n.get("body").texto(); if b.is_empty() { n.get("app").texto().to_string() } else { b.to_string() } },
        icono: n.get("icon").texto().to_string(),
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
        oculta: !v.get("island").bool_o(true) || (v.get("hideInFullscreen").bool_o(true) && v.get("fgFull").bool_o(false)),
        retraso_abrir: v.get("openDelay").num().map(|x| x.clamp(0.0, 600.0) as u32).unwrap_or(140),
        forma_reposo: { let b = v.get("mode").texto(); let x = v.get("shapeIdle").texto(); (if x.is_empty() { if b.is_empty() { "flotante" } else { b } } else { x }).to_string() },
        forma_ventana: { let b = v.get("mode").texto(); let x = v.get("shapeWindowed").texto(); (if x.is_empty() { if b.is_empty() { "flotante" } else { b } } else { x }).to_string() },
        forma_max: { let x = v.get("shapeMax").texto(); if !x.is_empty() { x.to_string() } else if v.get("slimWhenMax").bool_o(true) { "slim".into() } else { v.get("mode").texto().to_string() } },
        fg_grande: v.get("fgBig").bool_o(false),
        fg_ventana: !v.get("fgExe").texto().is_empty(),
        hueco: v.get("topGap").num().unwrap_or(6.0) as f32,
        ancho_fino: v.get("slimWidth").num().unwrap_or(142.0) as f32,
        cristal: v.get("liquidGlass").bool_o(true),
        opacidad: (v.get("glassOpacity").num().unwrap_or(88.0) as f32 / 100.0).clamp(0.2, 1.0),
        intensidad: (v.get("glassIntensity").num().unwrap_or(22.0) as f32 / 100.0).clamp(0.0, 1.0),
        color_cristal: hex(v.get("glassColor").texto()).unwrap_or(Color::rgb(255, 255, 255)),
        tema: match v.get("theme").texto() { "negro_puro" => Color::rgb(0, 0, 0), "grafito" => Color::rgb(28, 29, 32), _ => Color::rgb(13, 13, 14) },
        musica,
        avisos,
        eventos_top: ev.get("time").num().unwrap_or(0.0),
        evento_texto: ev.get("text").texto().to_string(),
        arte: None,
        iconos: Vec::new(),
    }
}

// ---------- estado de la ventana ----------

#[derive(Clone, PartialEq)]
enum Modo {
    Reposo(String),
    Musica(Musica),
    Aviso { titulo: String, cuerpo: String, icono: String, app: String },
    Linea(Linea),
}

struct Isla {
    lienzo: Option<Lienzo>,
    escala_pantalla: f32,
    datos: Datos,
    modo: Modo,
    ancho: Muelle,
    alto: Muelle,
    radio: Muelle,
    fundido: Muelle,
    arriba: Muelle,   // hueco con el borde de arriba (flotante)
    orejas: Muelle,   // 1 = muesca con orejas, 0 = píldora
    forma: Forma,
    forzar_forma: Option<Forma>,
    cedida: bool,
    vivo_prueba: Option<EnVivo>,
    tonos: HashMap<String, (Color, Option<Color>)>,
    raton_en: Option<(f32, f32)>,
    brillo: Muelle,   // reflejo que sigue al ratón (0 fuera, 1 encima)
    aviso: Option<(Modo, Instant)>,
    vistos: HashSet<String>,
    evento_visto: Option<f64>,
    primera: bool,
    region: (i32, i32),
    inicio: Instant,
    raton: bool,
}

thread_local! {
    static I: std::cell::RefCell<Option<Isla>> = const { std::cell::RefCell::new(None) };
}

fn hora_y_fecha() -> String {
    let t = unsafe { GetLocalTime() };
    const DIAS: [&str; 7] = ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"];
    format!("{:02}:{:02} · {} {}", t.wHour, t.wMinute, DIAS[(t.wDayOfWeek % 7) as usize], t.wDay)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Forma { Muesca, Flotante, Fina }

/// La forma según lo que hay delante, como `resolveIslandShape` de la isla HTML.
fn forma_de(d: &Datos, aviso: bool) -> Forma {
    let f = |x: &str| if x == "muesca" { Forma::Muesca } else { Forma::Flotante };
    if d.fg_grande {
        if aviso { return if d.forma_max == "muesca" { Forma::Muesca } else { Forma::Flotante }; }
        if d.forma_max == "slim" { return Forma::Fina; }
        return f(&d.forma_max);
    }
    if d.fg_ventana { return f(&d.forma_ventana); }
    f(&d.forma_reposo)
}

/// (ancho, alto, radio) de cada modo y forma, en píxeles lógicos antes de la escala de la isla.
/// Son los tamaños de island.css («tamaños reales», medidos a 1920×1080).
fn medidas(m: &Modo, d: &Datos, f: Forma) -> (f32, f32, f32) {
    let c = d.esquina;
    match (f, m) {
        (_, Modo::Aviso { .. }) => if f == Forma::Muesca { (444.0, 68.0, 24.0 * c) } else { (456.0, 68.0, 26.0 * c) },
        (Forma::Fina, _) => (d.ancho_fino, 6.0, 3.0),
        (Forma::Flotante, Modo::Reposo(_)) => (146.0, 42.0, 21.0),
        (Forma::Flotante, Modo::Musica(_)) => (if d.titulo_cerrada { 296.0 } else { 246.0 }, 44.0, 22.0),
        (Forma::Muesca, Modo::Reposo(_)) => (162.0, 30.0, 14.0 * c),
        (Forma::Flotante, Modo::Linea(l)) => (if l.ancha { 330.0 } else { 300.0 }, 44.0, 22.0),
        (Forma::Muesca, Modo::Linea(l)) => (if l.ancha { 330.0 } else { 300.0 }, 30.0, 14.0 * c),
        (Forma::Muesca, Modo::Musica(_)) => (if d.titulo_cerrada { 250.0 } else { 144.0 }, 30.0, 14.0 * c),
    }
}

impl Isla {
    fn modo_deseado(&mut self) -> Modo {
        if let Some((m, hasta)) = &self.aviso {
            if Instant::now() < *hasta { return m.clone(); }
        }
        self.aviso = None;
        if let Some(l) = linea_viva(self.vivo_prueba.as_ref().unwrap_or(&self.datos.vivo), self.datos.acento) { return Modo::Linea(l); }
        if let Some(mu) = &self.datos.musica {
            if self.datos.musica_viva { return Modo::Musica(mu.clone()); }
        }
        Modo::Reposo(hora_y_fecha())
    }

    /// Avisos nuevos desde la última lectura (la primera vez solo se apuntan, no se enseñan).
    fn mirar_avisos(&mut self) {
        let mut nuevo: Option<Modo> = None;
        for a in &self.datos.avisos {
            if self.vistos.insert(a.id.clone()) && !self.primera && nuevo.is_none() {
                nuevo = Some(Modo::Aviso { titulo: if a.titulo.is_empty() { a.app.clone() } else { a.titulo.clone() }, cuerpo: a.cuerpo.clone(), icono: a.icono.clone(), app: a.app.clone() });
            }
        }
        let top = self.datos.eventos_top;
        match self.evento_visto {
            None => self.evento_visto = Some(top),
            Some(v) if top > v => {
                self.evento_visto = Some(top);
                let t = self.datos.evento_texto.clone();
                if nuevo.is_none() && !t.starts_with("Conectado") {
                    let (a, b) = t.split_once(" · ").map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or(("Nega".into(), t));
                    PEDIR_ICONOS.lock().unwrap().push(a.clone());
                    nuevo = Some(Modo::Aviso { app: a.clone(), icono: clave_app(&a), titulo: a, cuerpo: b });
                }
            }
            _ => {}
        }
        self.primera = false;
        if let Some(m) = nuevo {
            let dur = Duration::from_millis(5500);
            self.aviso = Some((m, Instant::now() + dur));
        }
    }

    fn actualizar(&mut self, h: HWND) {
        let m = self.modo_deseado();
        let forma = self.forzar_forma.filter(|f| *f != Forma::Fina || !matches!(m, Modo::Aviso { .. }))
            .unwrap_or_else(|| forma_de(&self.datos, matches!(m, Modo::Aviso { .. })));
        let (w, hh, r) = medidas(&m, &self.datos, forma);
        let s = self.datos.escala;
        self.forma = forma;
        self.arriba.ir_a(if forma == Forma::Flotante { self.datos.hueco } else { 0.0 });
        self.orejas.ir_a(if forma == Forma::Muesca { 1.0 } else { 0.0 });
        let cambia_tipo = std::mem::discriminant(&m) != std::mem::discriminant(&self.modo)
            || matches!((&m, &self.modo), (Modo::Aviso { titulo: a, .. }, Modo::Aviso { titulo: b, .. }) if a != b)
            || matches!((&m, &self.modo), (Modo::Musica(a), Modo::Musica(b)) if a.titulo != b.titulo)
            || matches!((&m, &self.modo), (Modo::Linea(a), Modo::Linea(b)) if a.texto != b.texto || a.negrita != b.negrita);
        if cambia_tipo {
            self.fundido.fijar(0.0);
            self.fundido.ir_a(1.0);
        }
        self.modo = m;
        self.ancho.ir_a(w * s);
        self.alto.ir_a(hh * s);
        self.radio.ir_a(r * s);
        self.mostrar_u_ocultar(h);
        despertar(h);
    }

    fn mostrar_u_ocultar(&self, h: HWND) {
        unsafe {
            let visible = IsWindowVisible(h).as_bool();
            let oculta = self.datos.oculta || self.cedida;
            if oculta && visible { let _ = ShowWindow(h, SW_HIDE); }
            if !oculta && !visible { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        }
    }

    fn animando(&self) -> bool {
        let ahora = Instant::now();
        !(self.ancho.quieto_en(ahora) && self.alto.quieto_en(ahora) && self.radio.quieto_en(ahora) && self.fundido.quieto_en(ahora)
            && self.arriba.quieto_en(ahora) && self.orejas.quieto_en(ahora) && self.brillo.quieto_en(ahora))
            || matches!(&self.modo, Modo::Musica(m) if m.sonando)
            || self.aviso.is_some()
    }
}

/// Pide a Electron la isla abierta (la lee de nuestra salida). Una vez por cada medio segundo.
fn pedir_abrir() {
    use std::io::Write;
    static ULTIMA: Mutex<Option<Instant>> = Mutex::new(None);
    let mut u = ULTIMA.lock().unwrap();
    if u.map_or(false, |t| t.elapsed() < Duration::from_millis(500)) { return; }
    *u = Some(Instant::now());
    let mut o = std::io::stdout();
    let _ = writeln!(o, "isla abrir");
    let _ = o.flush();
}

fn despertar(h: HWND) { unsafe { SetTimer(Some(h), TEMPORIZADOR, 8, None); } }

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

fn pintar(i: &mut Isla) {
    let Some(l) = i.lienzo.as_ref() else { return };
    let ahora = Instant::now();
    let (w, h, r) = (i.ancho.valor_en(ahora), i.alto.valor_en(ahora), i.radio.valor_en(ahora));
    let op = i.fundido.valor_en(ahora).clamp(0.0, 1.0);
    let cx = VENT_W / 2.0;
    let s = i.datos.escala;
    let fuente = i.datos.fuente.clone();
    let acento = i.datos.acento;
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
    let raton = i.raton_en;
    let tonos = &i.tonos;
    // la rayita fina no lleva contenido
    let op = if i.forma == Forma::Fina { 0.0 } else { op };
    l.fotograma(|l| {
        let Some(g) = silueta(l, cx, y0, w, h, r, orejas) else { return };
        let (izq0, der0) = (cx - w / 2.0, cx + w / 2.0);
        // cuerpo: cristal líquido (el color del tema con la opacidad de Ajustes, un poco más
        // transparente abajo a la derecha) o el color del tema sin más
        if cristal {
            l.rellenar_lineal(&g, izq0, y0, der0, y0 + h, &[(0.0, tema.alfa(opac)), (1.0, tema.alfa((opac - 0.04).max(0.18)))]);
        } else {
            l.rellenar(&g, tema);
        }
        // borde de cristal y reflejo que sigue al ratón (los valores de syncLightGradient)
        let k = brillo;
        let a0 = (0.22 + inten * 0.65) * k + 0.08 * (1.0 - k);
        let a1 = (0.09 + inten * 0.28) * k + 0.07 * (1.0 - k);
        let a2 = 0.07 + inten * 0.14;
        if cristal {
            let (mx, my) = raton.unwrap_or((-999.0, -999.0));
            l.contorno_radial(&g, mx, my, 145.0, &[(0.0, ccol.alfa(a0)), (0.55, ccol.alfa(a1)), (1.0, ccol.alfa(a2))], 1.15);
        } else {
            l.contorno(&g, Color::rgba(255, 255, 255, 0.09), 1.0);
        }
        let (w, h) = (wf, hf);
        let izq = cx - w / 2.0;
        l.capa_forma(&g, 1.0);
        l.desplazar(0.0, y0);
        let flotante = orejas < 0.5;
        match &modo {
            Modo::Reposo(txt) => {
                l.texto_con(&fuente, txt, rect(izq, 0.0, w, h), 12.0 * s, 600, Color::rgb(245, 246, 247).alfa(op * 0.95), Alinear::Centro);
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
                    l.texto_con(&fuente, &li.negrita, rect(x, 0.0, wb, h), 12.5 * s, 700, Color::rgb(245, 246, 247).alfa(op), Alinear::Izq);
                    x += wb + 8.0 * s;
                    l.texto_con(&fuente, &li.texto, rect(x, 0.0, (fin_txt - x).max(0.0), h), 12.5 * s, 400, APAGADO.alfa(op), Alinear::Izq);
                } else {
                    l.texto_con(&fuente, &li.texto, rect(x, 0.0, (fin_txt - x).max(0.0), h), 12.0 * s, 500, Color::rgb(245, 246, 247).alfa(op * 0.95), Alinear::Izq);
                }
                if !li.insignia.is_empty() {
                    l.texto_con(&fuente, &li.insignia, rect(fin_txt, 0.0, ancho_ins, h), 12.0 * s, 600, li.color_ins.alfa(op), Alinear::Der);
                }
            }
            Modo::Musica(m) => {
                let pad = 10.0 * s;
                let mut x = izq + pad;
                let arte = l.imagen_guardada(&format!("arte:{}", m.arte));
                if let Some(b) = arte {
                    let lado = if flotante { 26.0 } else { 18.0 } * s;
                    l.capa(op);
                    l.imagen(&b, rect(x, (h - lado) / 2.0, lado, lado), 1.0);
                    l.fin_capa();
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
                    l.caja(rect(bx, (h + alto_eq) / 2.0 - bh, bw, bh), bw / 2.0, acento.alfa(op * if m.sonando { 1.0 } else { 0.4 }));
                }
                if i.datos.titulo_cerrada {
                    let txt = if m.artista.is_empty() { m.titulo.clone() } else { format!("{} · {}", m.titulo, m.artista) };
                    l.texto_con(&fuente, &txt, rect(x, 0.0, (eq_x - 8.0 * s - x).max(0.0), h), 12.0 * s, 400, Color::rgb(245, 246, 247).alfa(op * 0.92), Alinear::Izq);
                }
            }
            Modo::Aviso { titulo, cuerpo, icono, app } => {
                // colores de la app: los del catálogo de marcas o, si no, los del propio icono;
                // dos resplandores como la isla HTML (uno arriba a la izquierda y otro abajo a la derecha)
                let (c1, c2) = marca(app).or_else(|| tonos.get(icono).map(|(a, b)| (*a, b.unwrap_or(Color::rgb(0x3b, 0x6f, 0xd8)))))
                    .unwrap_or((acento, acento));
                // la silueta `g` ya lleva el hueco de arriba: se pinta sin desplazar (si no, se
                // quedaba una franja oscura arriba sin teñir)
                l.desplazar(0.0, 0.0);
                l.rellenar_radial(&g, izq + 30.0 * s, y0 + h * 0.42, (w * 0.62).max(190.0 * s), (w * 0.62).max(190.0 * s),
                    &[(0.0, c1.alfa(0.42 * op)), (0.52, c1.alfa(0.14 * op)), (1.0, c1.alfa(0.0))]);
                l.rellenar_radial(&g, izq + w - 40.0 * s, y0 + h * 0.95, (w * 0.6).max(200.0 * s), (w * 0.6).max(200.0 * s),
                    &[(0.0, c2.alfa(0.34 * op)), (0.55, c2.alfa(0.10 * op)), (1.0, c2.alfa(0.0))]);
                l.desplazar(0.0, y0);
                let lado = 46.0 * s;
                let x0 = izq + 14.0 * s;
                let mut x = x0;
                let caja = rect(x, (h - lado) / 2.0, lado, lado);
                if let Some(b) = l.imagen_guardada(&format!("icono:{icono}")) {
                    l.capa(op);
                    l.imagen(&b, caja, 1.0);
                    l.fin_capa();
                } else {
                    // sin icono: insignia con el color de la app y sus iniciales
                    l.caja(caja, 13.0 * s, c1.alfa(0.22 * op));
                    let ini: String = app.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
                    l.texto_con(&fuente, &ini, caja, 16.0 * s, 800, c1.alfa(op), Alinear::Centro);
                }
                x += lado + 12.0 * s;
                let ancho_txt = (izq + w - 16.0 * s - x).max(0.0);
                l.texto_con(&fuente, titulo, rect(x, h / 2.0 - 19.0 * s, ancho_txt, 20.0 * s), 14.5 * s, 700, Color::rgb(245, 246, 247).alfa(op), Alinear::Izq);
                l.texto_con(&fuente, cuerpo, rect(x, h / 2.0 + 1.0 * s, ancho_txt, 18.0 * s), 12.8 * s, 400, Color::rgba(235, 238, 242, 0.84 * op), Alinear::Izq);
            }
        }
        l.desplazar(0.0, 0.0);
        l.fin_capa();
    });
}

fn escala_en(x: i32, y: i32) -> f32 {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 48 { dx as f32 / 96.0 } else { 1.0 }
    }
}

/// Recorta la zona que recibe el ratón a la isla (fuera de ella los clics pasan a lo de debajo).
fn ajustar_region(h: HWND, i: &mut Isla) {
    let sp = i.escala_pantalla;
    let w = ((i.ancho.valor() + 2.0 * OREJA) * sp).round() as i32;
    // la región incluye el hueco de arriba (flotante): sin él se cortaba el borde de abajo
    let hh = ((i.alto.valor() + i.arriba.valor() + 2.0) * sp).round() as i32;
    if (w - i.region.0).abs() <= 1 && (hh - i.region.1).abs() <= 1 { return; }
    i.region = (w, hh);
    let x0 = ((VENT_W * sp).round() as i32 - w) / 2;
    unsafe {
        let rg = CreateRectRgn(x0, 0, x0 + w, hh.max(1));
        let _ = SetWindowRgn(h, Some(rg), true);
    }
}

unsafe extern "system" fn proc_ventana(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let r = I.with(|c| {
        // ShowWindow o SetWindowRgn mandan mensajes que vuelven a entrar aquí: esos van a DefWindowProc
        let Ok(mut b) = c.try_borrow_mut() else { return None };
        let i = b.as_mut()?;
        match m {
            WM_TIMER if w.0 == TEMPORIZADOR + 2 => {
                // el ratón se ha quedado encima: abrir la isla grande, como al pasar por la HTML
                let _ = KillTimer(Some(h), TEMPORIZADOR + 2);
                if i.raton { pedir_abrir(); }
                Some(LRESULT(0))
            }
            WM_TIMER => {
                pintar(i);
                ajustar_region(h, i);
                if i.aviso.as_ref().map(|(_, hasta)| Instant::now() >= *hasta).unwrap_or(false) { i.actualizar(h); }
                if !i.animando() {
                    let _ = KillTimer(Some(h), TEMPORIZADOR);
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
                    if let Some(l) = &i.lienzo {
                        if let Some((k, b)) = &d.arte { let _ = l.imagen_de_bytes(&format!("arte:{k}"), b); }
                        for (k, b) in &d.iconos { let _ = l.imagen_de_bytes(&format!("icono:{k}"), b); }
                        if let Some(f) = &d.fuente_datos { let _ = l.cargar_fuente(&d.fuente, f); }
                    }
                    for (k, c) in &d.colores_icono { i.tonos.insert(k.clone(), *c); }
                    i.datos = Datos { arte: None, iconos: Vec::new(), colores_icono: Vec::new(), fuente_datos: None, ..d };
                    i.mirar_avisos();
                    i.actualizar(h);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                // el reflejo del borde sigue al ratón, como en la isla HTML
                let sp = i.escala_pantalla;
                let (x, y) = ((l.0 & 0xFFFF) as i16 as f32 / sp, ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sp);
                if !i.raton {
                    i.raton = true;
                    let espera = if matches!(i.modo, Modo::Aviso { .. }) { i.datos.retraso_abrir.max(950) } else { i.datos.retraso_abrir };
                    SetTimer(Some(h), TEMPORIZADOR + 2, espera.max(10), None);
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                i.raton_en = Some((x, y));
                i.brillo.ir_a(1.0);
                despertar(h);
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                i.raton = false;
                let _ = KillTimer(Some(h), TEMPORIZADOR + 2);
                i.brillo.ir_a(0.0);
                despertar(h);
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                pedir_abrir();
                Some(LRESULT(0))
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_APP_ORDEN_ISLA => {
                let ordenes: Vec<String> = std::mem::take(&mut *ORDENES.lock().unwrap());
                for o in ordenes {
                    match o.as_str() {
                        // la isla abierta (Electron) toma el relevo y luego lo devuelve
                        "ocultar" => { i.cedida = true; i.mostrar_u_ocultar(h); }
                        "mostrar" => { i.cedida = false; i.mostrar_u_ocultar(h); }
                        o if o.starts_with("probar ") => {
                            // aviso de prueba sin pasar por el servidor: «isla probar Título|Cuerpo»
                            let (a, b) = o[7..].split_once('|').unwrap_or((&o[7..], ""));
                            let app = a.split(" · ").next().unwrap_or("").to_string();
                            let (b, ic) = b.split_once('|').unwrap_or((b, ""));
                            let ic = if ic.is_empty() { PEDIR_ICONOS.lock().unwrap().push(app.clone()); clave_app(&app) } else { ic.to_string() };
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
        let lienzo = match Lienzo::nuevo(h, vw as u32, vh as u32) {
            Ok(l) => { l.escala.set(sp); Some(l) }
            Err(e) => { eprintln!("isla: sin Direct2D ({e})"); None }
        };
        let datos = Datos { escala: 0.9, esquina: 1.0, fuente: "Segoe UI Variable Text".into(), acento: Color::default(), titulo_cerrada: true, musica_viva: true, oculta: true, ..Default::default() };
        let modo = Modo::Reposo(hora_y_fecha());
        let (w0, h0, r0) = medidas(&modo, &datos, Forma::Fina);
        I.with(|c| *c.borrow_mut() = Some(Isla {
            lienzo, escala_pantalla: sp, datos, modo,
            ancho: Muelle::suave(w0 * 0.9), alto: Muelle::suave(h0 * 0.9), radio: Muelle::suave(r0 * 0.9), fundido: Muelle::new(1.0, 260.0, 1.0),
            arriba: Muelle::suave(0.0), orejas: Muelle::new(0.0, 220.0, 1.0), forma: Forma::Flotante, forzar_forma: None, cedida: false, vivo_prueba: None, tonos: HashMap::new(), raton_en: None, brillo: Muelle::new(0.0, 120.0, 1.0),
            aviso: None, vistos: HashSet::new(), evento_visto: None, primera: true, region: (0, 0), inicio: Instant::now(), raton: false,
        }));
        let hh = h.0 as isize;
        let (mx, my) = ((mr.left + mr.right) / 2, mr.top + 10);
        std::thread::spawn(move || sondear(puerto, hh, mx, my));
    }
}

/// Hilo que lee el estado cada poco y descarga carátulas e iconos nuevos.
fn sondear(puerto: u16, hh: isize, mx: i32, my: i32) {
    let mut ses: Option<crate::http::Sesion> = None;
    let mut arte_visto = String::new();
    let mut iconos_vistos: HashSet<String> = HashSet::new();
    let mut fuente_pedida = String::new();
    // apps del menú inicio (nombre, id, icono), en minúsculas; se renuevan cada 10 min
    let mut apps: Vec<(String, String, String)> = Vec::new();
    let mut apps_en: Option<Instant> = None;
    loop {
        if ses.is_none() { ses = crate::http::Sesion::nueva(if puerto == 0 { 8765 } else { puerto }); }
        let mut espera = 1500;
        if let Some(s) = ses.as_mut() {
            let (c, cuerpo) = s.get(&format!("/api/local/state?lite=1&mx={mx}&my={my}"));
            if c == 200 {
                let v = json::leer(&cuerpo);
                let mut d = leer_datos(&v);
                if let Some(m) = &d.musica {
                    if m.sonando { espera = 700; }
                    if !m.arte.is_empty() && m.arte != arte_visto {
                        let (c2, b) = s.get_bytes(&format!("/api/art?k={}", m.arte));
                        if c2 == 200 { arte_visto = m.arte.clone(); d.arte = Some((m.arte.clone(), b)); }
                    }
                }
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
                    if a.icono.is_empty() { a.icono = clave_app(&a.app); pedir.push((a.app.clone(), a.aumid.clone())); }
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
                    let (c2, b) = s.get_bytes(&format!("/static/fonts/{}.woff2", d.fuente.to_lowercase()));
                    if c2 == 200 { d.fuente_datos = Some(b); }
                }
                *DATOS.lock().unwrap() = Some(d);
                unsafe { let _ = PostMessageW(Some(HWND(hh as *mut _)), WM_APP_DATOS, WPARAM(0), LPARAM(0)); }
            } else if c == 0 {
                ses = None; // el servidor se ha reiniciado: conexión nueva
                espera = 3000;
            }
        }
        std::thread::sleep(Duration::from_millis(espera));
    }
}

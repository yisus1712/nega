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

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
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

/// Lo que la isla necesita del estado del servidor, ya leído.
#[derive(Clone, Default)]
struct Datos {
    escala: f32,         // islandScale / 100
    esquina: f32,        // cornerScale / 100
    fuente: String,
    acento: Color,
    titulo_cerrada: bool,
    musica_viva: bool,
    oculta: bool,        // pantalla completa, isla apagada…
    musica: Option<Musica>,
    avisos: Vec<Aviso>,
    eventos_top: f64,
    evento_texto: String,
    arte: Option<(String, Vec<u8>)>,
    iconos: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Default, PartialEq)]
struct Musica { titulo: String, artista: String, sonando: bool, arte: String }

#[derive(Clone, Default, PartialEq)]
struct Aviso { id: String, app: String, titulo: String, cuerpo: String, icono: String }

impl Default for Color { fn default() -> Self { Color::rgb(238, 243, 248) } }

fn hex(h: &str) -> Option<Color> {
    let h = h.trim().trim_start_matches('#');
    if h.len() != 6 { return None; }
    Some(Color::rgb(u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?))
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
        titulo: n.get("title").texto().to_string(),
        cuerpo: { let b = n.get("body").texto(); if b.is_empty() { n.get("app").texto().to_string() } else { b.to_string() } },
        icono: n.get("icon").texto().to_string(),
    }).collect();
    let ev = v.get("events").idx(0);
    Datos {
        escala: (v.get("islandScale").num().unwrap_or(100.0) as f32 / 100.0).clamp(0.6, 1.6),
        esquina: (v.get("cornerScale").num().unwrap_or(100.0) as f32 / 100.0).clamp(0.3, 2.0),
        fuente: fuente_de(v.get("font").texto()),
        acento: hex(v.get("accent").texto()).unwrap_or_default(),
        titulo_cerrada: v.get("closedTitle").bool_o(true),
        musica_viva: v.get("liveMusic").bool_o(true),
        oculta: !v.get("island").bool_o(true) || (v.get("hideInFullscreen").bool_o(true) && v.get("fgFull").bool_o(false)),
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
    Aviso { titulo: String, cuerpo: String, icono: String },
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

/// Tamaño (ancho, alto, radio de abajo) de cada modo, en píxeles lógicos antes de la escala de la isla.
fn medidas(m: &Modo, d: &Datos) -> (f32, f32, f32) {
    match m {
        Modo::Reposo(_) => (162.0, 34.0, 14.0),
        Modo::Musica(_) => if d.titulo_cerrada { (250.0, 34.0, 14.0) } else { (144.0, 34.0, 14.0) },
        Modo::Aviso { .. } => (444.0, 68.0, 24.0),
    }
}

impl Isla {
    fn modo_deseado(&mut self) -> Modo {
        if let Some((m, hasta)) = &self.aviso {
            if Instant::now() < *hasta { return m.clone(); }
        }
        self.aviso = None;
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
                nuevo = Some(Modo::Aviso { titulo: if a.titulo.is_empty() { a.app.clone() } else { a.titulo.clone() }, cuerpo: a.cuerpo.clone(), icono: a.icono.clone() });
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
                    nuevo = Some(Modo::Aviso { titulo: a, cuerpo: b, icono: String::new() });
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
        let (w, hh, r) = medidas(&m, &self.datos);
        let s = self.datos.escala;
        let cambia_tipo = std::mem::discriminant(&m) != std::mem::discriminant(&self.modo)
            || matches!((&m, &self.modo), (Modo::Aviso { titulo: a, .. }, Modo::Aviso { titulo: b, .. }) if a != b)
            || matches!((&m, &self.modo), (Modo::Musica(a), Modo::Musica(b)) if a.titulo != b.titulo);
        if cambia_tipo {
            self.fundido.fijar(0.0);
            self.fundido.ir_a(1.0);
        }
        self.modo = m;
        self.ancho.ir_a(w * s);
        self.alto.ir_a(hh * s);
        self.radio.ir_a(r * s * self.datos.esquina);
        self.mostrar_u_ocultar(h);
        despertar(h);
    }

    fn mostrar_u_ocultar(&self, h: HWND) {
        unsafe {
            let visible = IsWindowVisible(h).as_bool();
            if self.datos.oculta && visible { let _ = ShowWindow(h, SW_HIDE); }
            if !self.datos.oculta && !visible { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        }
    }

    fn animando(&self) -> bool {
        let ahora = Instant::now();
        !(self.ancho.quieto_en(ahora) && self.alto.quieto_en(ahora) && self.radio.quieto_en(ahora) && self.fundido.quieto_en(ahora))
            || matches!(&self.modo, Modo::Musica(m) if m.sonando)
            || self.aviso.is_some()
    }
}

fn despertar(h: HWND) { unsafe { SetTimer(Some(h), TEMPORIZADOR, 8, None); } }

/// Forma de la muesca: cuerpo de `w`×`h` centrado en `cx`, esquinas de abajo de radio `r` y dos
/// orejas cóncavas arriba que la funden con el borde de la pantalla.
fn muesca(l: &Lienzo, cx: f32, w: f32, h: f32, r: f32) -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
    let e = OREJA.min(h * 0.5);
    let r = r.min(h - e).min(w * 0.5).max(0.0);
    let izq = cx - w / 2.0;
    let der = cx + w / 2.0;
    let k = 0.552; // curva de Bézier que imita un cuarto de círculo
    l.forma(izq - e, 0.0, |t| {
        t.curva((izq - e + e * k, 0.0), (izq, e - e * k), (izq, e));
        t.linea(izq, h - r);
        if r > 0.1 { t.arco(izq + r, h, r, false); }
        t.linea(der - r, h);
        if r > 0.1 { t.arco(der, h - r, r, false); }
        t.linea(der, e);
        t.curva((der, e - e * k), (der + e - e * k, 0.0), (der + e, 0.0));
    })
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
    l.fotograma(|l| {
        let Some(g) = muesca(l, cx, w, h, r) else { return };
        // fondo: negro con un leve brillo arriba, como la isla «negro»
        l.rellenar_lineal(&g, 0.0, 0.0, 0.0, h, &[(0.0, Color::rgb(14, 14, 16)), (1.0, Color::rgb(0, 0, 0))]);
        let (w, h) = (wf, hf);
        let izq = cx - w / 2.0;
        l.capa_forma(&g, 1.0);
        match &modo {
            Modo::Reposo(txt) => {
                l.texto_con(&fuente, txt, rect(izq, 0.0, w, h), 12.0 * s, 600, Color::rgb(245, 246, 247).alfa(op * 0.95), Alinear::Centro);
            }
            Modo::Musica(m) => {
                let pad = 10.0 * s;
                let mut x = izq + pad;
                let arte = l.imagen_guardada(&format!("arte:{}", m.arte));
                if let Some(b) = arte {
                    let lado = 18.0 * s;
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
            Modo::Aviso { titulo, cuerpo, icono } => {
                // resplandor del color del acento a la izquierda, como el «wash» de la isla HTML
                l.rellenar_radial(&g, izq + 49.0 * s, 40.0 * s, 185.0 * s, 185.0 * s, &[(0.0, acento.alfa(0.16 * op)), (0.52, acento.alfa(0.05 * op)), (1.0, acento.alfa(0.0))]);
                let lado = 46.0 * s;
                let x0 = izq + 14.0 * s;
                let mut x = x0;
                if let Some(b) = l.imagen_guardada(&format!("icono:{icono}")) {
                    l.capa(op);
                    l.imagen(&b, rect(x, (h - lado) / 2.0, lado, lado), 1.0);
                    l.fin_capa();
                    x += lado + 12.0 * s;
                } else {
                    x += 6.0 * s;
                }
                let ancho_txt = (izq + w - 16.0 * s - x).max(0.0);
                l.texto_con(&fuente, titulo, rect(x, h / 2.0 - 19.0 * s, ancho_txt, 20.0 * s), 14.5 * s, 700, Color::rgb(245, 246, 247).alfa(op), Alinear::Izq);
                l.texto_con(&fuente, cuerpo, rect(x, h / 2.0 + 1.0 * s, ancho_txt, 18.0 * s), 13.0 * s, 400, Color::rgba(235, 238, 242, 0.62 * op), Alinear::Izq);
            }
        }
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
    let hh = (i.alto.valor() * sp).round() as i32;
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
                    if let Modo::Reposo(t) = &i.modo { if *t != hora_y_fecha() { i.actualizar(h); } }
                }
                Some(LRESULT(0))
            }
            WM_APP_DATOS => {
                if let Some(d) = DATOS.lock().unwrap().take() {
                    if let Some(l) = &i.lienzo {
                        if let Some((k, b)) = &d.arte { let _ = l.imagen_de_bytes(&format!("arte:{k}"), b); }
                        for (k, b) in &d.iconos { let _ = l.imagen_de_bytes(&format!("icono:{k}"), b); }
                    }
                    i.datos = Datos { arte: None, iconos: Vec::new(), ..d };
                    i.mirar_avisos();
                    i.actualizar(h);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                println!("isla abrir");
                Some(LRESULT(0))
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_APP_ORDEN_ISLA => {
                let ordenes: Vec<String> = std::mem::take(&mut *ORDENES.lock().unwrap());
                for o in ordenes {
                    match o.as_str() {
                        "ocultar" => { let _ = ShowWindow(h, SW_HIDE); }
                        "mostrar" => { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
                        o if o.starts_with("probar ") => {
                            // aviso de prueba sin pasar por el servidor: «isla probar Título|Cuerpo»
                            let (a, b) = o[7..].split_once('|').unwrap_or((&o[7..], ""));
                            i.aviso = Some((Modo::Aviso { titulo: a.into(), cuerpo: b.into(), icono: String::new() }, Instant::now() + Duration::from_millis(5500)));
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
        let (w0, h0, r0) = medidas(&modo, &datos);
        I.with(|c| *c.borrow_mut() = Some(Isla {
            lienzo, escala_pantalla: sp, datos, modo,
            ancho: Muelle::suave(w0 * 0.9), alto: Muelle::suave(h0 * 0.9), radio: Muelle::suave(r0 * 0.9), fundido: Muelle::new(1.0, 260.0, 1.0),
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
                for a in &d.avisos {
                    if !a.icono.is_empty() && iconos_vistos.insert(a.icono.clone()) {
                        let (c2, b) = s.get_bytes(&format!("/api/notif-icon/{}", a.icono));
                        if c2 == 200 { d.iconos.push((a.icono.clone(), b)); }
                    }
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

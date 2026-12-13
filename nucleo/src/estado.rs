//! Estado de la pantalla: monitores, ventana de delante, pantalla completa, barra de Windows y
//! ventanas de Nega. Es la medida que hoy se hace a mano con grabadoras de Python.
//!
//! `Medidor` guarda lo que no cambia de una muestra a otra (nombre del exe de cada proceso,
//! lista de monitores): sin eso, cada muestra abre un proceso por ventana y cuesta 6 veces más.

use crate::win::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const WS_CAPTION: i32 = 0x00C0_0000;
const WS_THICKFRAME: i32 = 0x0004_0000;
const WS_EX_TRANSPARENT: i32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: i32 = 0x0000_0080;
const WS_EX_APPWINDOW: i32 = 0x0004_0000;
const WS_EX_NOACTIVATE: i32 = 0x0800_0000;

/// Las mismas listas que `nega/taskbar.py`: si cambian allí, cambian aquí.
const SKIP_CLASES: [&str; 5] = [
    "Windows.UI.Core.CoreWindow",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
];
const IGNORAR_EXES: [&str; 10] = [
    "textinputhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "lockapp.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
    "wallpaperui.exe",
    "lively.exe",
    "rainmeter.exe",
];
const MONITORES_TTL: Duration = Duration::from_secs(2);
const EXE_CACHE_MAX: usize = 512;

pub struct Ventana {
    pub hwnd: isize,
    pub pid: u32,
    pub exe: String,
    pub clase: String,
    pub titulo: String,
    pub rect: Option<RECT>,
    pub monitor: Option<usize>,
    pub visible: bool,
    pub minimizada: bool,
    pub maximizada: bool,
    pub ocluida: bool,
    pub pantalla_completa: bool,
}

pub struct Medidor {
    exe_por_pid: HashMap<u32, String>,
    monitores: Vec<Monitor>,
    monitores_t: Option<Instant>,
    /// Última ventana que estuvo a pantalla completa de verdad. Mientras el foco pasa un momento
    /// por algo de paso (la barra, el buscador, ninguna ventana) sigue contando: si no, la isla
    /// sale un instante encima del juego y vuelve a esconderse, que es el parpadeo de la 1.3.x.
    ultimo_completo: isize,
}

impl Medidor {
    pub fn new() -> Medidor {
        Medidor {
            exe_por_pid: HashMap::new(),
            monitores: Vec::new(),
            monitores_t: None,
            ultimo_completo: 0,
        }
    }

    fn exe(&mut self, pid: u32) -> &str {
        if !self.exe_por_pid.contains_key(&pid) {
            if self.exe_por_pid.len() > EXE_CACHE_MAX {
                self.exe_por_pid.clear();
            }
            let nombre = exe_de(pid);
            self.exe_por_pid.insert(pid, nombre);
        }
        self.exe_por_pid.get(&pid).map(|s| s.as_str()).unwrap_or("")
    }

    /// Los monitores cambian al conectar una pantalla: se releen cada 2 s, no en cada muestra.
    fn refrescar_monitores(&mut self) {
        let toca = match self.monitores_t {
            None => true,
            Some(t) => t.elapsed() >= MONITORES_TTL,
        };
        if toca {
            self.monitores = monitores();
            self.monitores_t = Some(Instant::now());
        }
    }

    fn ventana(&mut self, hwnd: isize) -> Ventana {
        let pid = pid_de(hwnd);
        let exe = self.exe(pid).to_string();
        let r = rect(hwnd);
        let hmon = hmon_de_ventana(hwnd);
        let idx = indice_monitor(&self.monitores, hmon);
        let visible = unsafe { IsWindowVisible(hwnd) != 0 };
        let minimizada = unsafe { IsIconic(hwnd) != 0 };
        let maximizada = unsafe { IsZoomed(hwnd) != 0 };
        let ocluida = ocluida(hwnd);
        let titulo = titulo(hwnd);
        let duena = unsafe { GetWindow(hwnd, GW_OWNER) } != 0;
        let completa = !duena
            && visible
            && !minimizada
            && !ocluida
            && !titulo.is_empty()
            && es_pantalla_completa(hwnd, r, idx.map(|i| &self.monitores[i]));
        Ventana {
            hwnd,
            pid,
            exe,
            clase: clase(hwnd),
            titulo,
            rect: r,
            monitor: idx,
            visible,
            minimizada,
            maximizada,
            ocluida,
            pantalla_completa: completa,
        }
    }

    /// Monitor de una ventana, leído de la lista ya refrescada.
    fn monitor_de(&mut self, hwnd: isize) -> Option<Monitor> {
        self.refrescar_monitores();
        let hmon = hmon_de_ventana(hwnd);
        indice_monitor(&self.monitores, hmon).map(|i| self.monitores[i].clone())
    }

    fn es_nega(&mut self, hwnd: isize) -> bool {
        let pid = pid_de(hwnd);
        let exe = self.exe(pid).to_string();
        exe.eq_ignore_ascii_case("nega.exe")
    }

    /// Mismo juicio que `taskbar._inspect_window_candidate`, regla por regla.
    fn inspeccionar(&mut self, hwnd: isize) -> Juicio {
        let cl = clase(hwnd);
        let vis = unsafe { IsWindowVisible(hwnd) != 0 };
        if cl == "Progman" && vis {
            return Juicio::Parar;
        }
        if !vis
            || unsafe { IsIconic(hwnd) } != 0
            || unsafe { GetWindow(hwnd, GW_OWNER) } != 0
        {
            return Juicio::Saltar;
        }
        if SKIP_CLASES.contains(&cl.as_str()) {
            return Juicio::Saltar;
        }
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
        if ex & WS_EX_TRANSPARENT != 0 {
            return Juicio::Saltar;
        }
        if (ex & WS_EX_TOOLWINDOW != 0 || ex & WS_EX_NOACTIVATE != 0) && ex & WS_EX_APPWINDOW == 0 {
            return Juicio::Saltar;
        }
        if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
            return Juicio::Saltar;
        }
        if ocluida(hwnd) {
            return Juicio::Saltar;
        }
        let t = titulo(hwnd);
        if t.starts_with("Nega") {
            return Juicio::Saltar;
        }
        let pid = pid_de(hwnd);
        let exe = self.exe(pid).to_ascii_lowercase();
        if IGNORAR_EXES.contains(&exe.as_str()) {
            return Juicio::Saltar;
        }
        let r = match rect(hwnd) {
            Some(r) => r,
            None => return Juicio::Saltar,
        };
        if (r.right - r.left) < 120 || (r.bottom - r.top) < 80 {
            return Juicio::Saltar;
        }
        let mon = match self.monitor_de(hwnd) {
            Some(m) => m,
            None => return Juicio::Saltar,
        };
        let estilo = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
        let completa = cubre(r, &mon)
            && unsafe { IsZoomed(hwnd) } == 0
            && estilo & WS_CAPTION == 0
            && estilo & WS_THICKFRAME == 0;
        Juicio::Ok { completa }
    }

    /// Lo mismo que `taskbar._still_fullscreen`: la ventana completa de hace un momento sigue
    /// siéndolo mientras el foco esté en algo de paso. Si ya no vale, se olvida.
    fn pegajoso(&mut self) -> bool {
        let h = self.ultimo_completo;
        if h == 0 {
            return false;
        }
        let mut ok = unsafe { IsWindow(h) != 0 }
            && unsafe { IsWindowVisible(h) != 0 }
            && unsafe { IsIconic(h) } == 0
            && !ocluida(h);
        if ok {
            let estilo = unsafe { GetWindowLongW(h, GWL_STYLE) };
            ok = match (rect(h), self.monitor_de(h)) {
                (Some(r), Some(mon)) => {
                    cubre(r, &mon)
                        && unsafe { IsZoomed(h) } == 0
                        && estilo & WS_CAPTION == 0
                        && estilo & WS_THICKFRAME == 0
                }
                _ => false,
            };
        }
        if !ok {
            self.ultimo_completo = 0;
        }
        ok
    }

    /// Juicio sobre una ventana concreta (para comparar con `taskbar.is_fullscreen_window`).
    pub fn juicio_de(&mut self, hwnd: isize) -> Juicio {
        if unsafe { IsWindow(hwnd) } == 0 {
            return Juicio::Saltar;
        }
        self.refrescar_monitores();
        self.inspeccionar(hwnd)
    }

    /// Equivale a `taskbar.foreground_fullscreen()`, con su misma memoria.
    pub fn pantalla_completa(&mut self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg == 0 {
            return self.pegajoso();
        }
        if self.es_nega(fg) {
            return false;
        }
        match self.inspeccionar(fg) {
            Juicio::Ok { completa } => {
                self.ultimo_completo = if completa { fg } else { 0 };
                completa
            }
            _ => self.pegajoso(),
        }
    }

    pub fn tomar(&mut self) -> Estado {
        self.refrescar_monitores();

        let mut barrido = Barrido {
            principal: 0,
            candados: Vec::new(),
            secundarias: 0,
            secundarias_visibles: 0,
            total: 0,
        };
        unsafe { EnumWindows(cb_ventana, &mut barrido as *mut Barrido as LPARAM) };

        let fg = unsafe { GetForegroundWindow() };
        let primero = if fg != 0 { Some(self.ventana(fg)) } else { None };

        let barra = if barrido.principal != 0 {
            barrido.principal
        } else {
            ventana_de_clase("Shell_TrayWnd")
        };
        let mut nega: Vec<Ventana> = barrido
            .candados
            .iter()
            .map(|h| self.ventana(*h))
            // Las ventanas internas de Chromium (título vacío y ocultas) solo hacen ruido.
            .filter(|v| v.visible || !v.titulo.is_empty())
            .take(16)
            .collect();
        // Las barras primero: son las que el usuario mira.
        nega.sort_by_key(|v| !v.titulo.contains("barra"));

        Estado {
            ts: hora_local(),
            ms: unsafe { GetTickCount64() },
            monitores: self.monitores.clone(),
            primero,
            barra_visible: visible(barra),
            barra_autocultar: barra_autocultar(),
            barras_visibles: (if visible_de_explorer(barra) { 1 } else { 0 })
                + barrido.secundarias_visibles,
            barras_secundarias: barrido.secundarias,
            barras_secundarias_visibles: barrido.secundarias_visibles,
            nega,
            ventanas: barrido.total,
            quns: quns(),
            cpu_ms: cpu_ms_propio(),
            mem_mb: mem_mb_propia(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Juicio {
    /// Ventana visible de escritorio: no hay nada más que mirar.
    Parar,
    /// Ventana de paso (la barra, el buscador, una ventana sin título): no cuenta.
    Saltar,
    Ok { completa: bool },
}

impl Juicio {
    pub fn nombre(&self) -> &'static str {
        match self {
            Juicio::Parar => "parar",
            Juicio::Saltar => "saltar",
            Juicio::Ok { .. } => "ok",
        }
    }

    pub fn completa(&self) -> Option<bool> {
        match self {
            Juicio::Ok { completa } => Some(*completa),
            _ => None,
        }
    }
}

/// Visible solo cuenta si es una barra de verdad (la de Explorer), no la ventana del receptor
/// de bandeja de Nega, que también se llama Shell_TrayWnd y está siempre oculta.
fn visible_de_explorer(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsWindowVisible(hwnd) != 0 }
}

fn cubre(r: RECT, mon: &Monitor) -> bool {
    r.left <= mon.x + 2
        && r.top <= mon.y + 2
        && r.right >= mon.x + mon.w - 2
        && r.bottom >= mon.y + mon.h - 2
}

struct Barrido {
    principal: isize,
    candados: Vec<isize>,
    secundarias: usize,
    secundarias_visibles: usize,
    total: usize,
}

/// Una pasada por todas las ventanas, barata: cuenta ventanas y apunta las de Nega.
/// El nombre del exe sale de la caché por pid, así no se abre un proceso por ventana.
unsafe extern "system" fn cb_ventana(hwnd: isize, data: LPARAM) -> BOOL {
    let b = &mut *(data as *mut Barrido);
    b.total += 1;
    // Preguntar la clase a una ventana de otro proceso obliga a saltar a su hilo: es lo más caro
    // del barrido. Solo se pregunta a las de Explorer (barras de otros monitores). Las de Nega se
    // reconocen por el nombre del exe, que sale de la caché.
    match dueno(pid_de(hwnd)) {
        1 => b.candados.push(hwnd),
        2 => {
            let cl = clase(hwnd);
            if cl == "Shell_SecondaryTrayWnd" {
                b.secundarias += 1;
                if IsWindowVisible(hwnd) != 0 {
                    b.secundarias_visibles += 1;
                }
            } else if cl == "Shell_TrayWnd" && b.principal == 0 {
                // FindWindow devuelve la primera en orden Z: con el receptor de bandeja de Nega
                // delante, esa es su ventana invisible, no la de Explorer.
                b.principal = hwnd;
            }
        }
        _ => {}
    }
    1
}

/// 1 = Nega.exe, 2 = explorer.exe, 0 = otros. Una consulta por proceso y muestra.
fn dueno(pid: u32) -> u8 {
    thread_local! {
        static C: std::cell::RefCell<HashMap<u32, u8>> = std::cell::RefCell::new(HashMap::new());
    }
    C.with(|c| {
        let mut m = c.borrow_mut();
        if m.len() > 4096 {
            m.clear();
        }
        *m.entry(pid).or_insert_with(|| {
            let e = exe_de(pid);
            if e.eq_ignore_ascii_case("nega.exe") {
                1
            } else if e.eq_ignore_ascii_case("explorer.exe") {
                2
            } else {
                0
            }
        })
    })
}

/// Criterio de pantalla completa, el mismo que usa `taskbar.py`: cubre su monitor entero, no está
/// maximizada, no tiene barra de título ni marco redimensionable, se ve y no está ocluida.
fn es_pantalla_completa(hwnd: isize, r: Option<RECT>, mon: Option<&Monitor>) -> bool {
    let (r, mon) = match (r, mon) {
        (Some(r), Some(m)) => (r, m),
        _ => return false,
    };
    if unsafe { IsZoomed(hwnd) } != 0 {
        return false;
    }
    let estilo = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    if estilo & WS_CAPTION != 0 || estilo & WS_THICKFRAME != 0 {
        return false;
    }
    r.left <= mon.x + 2
        && r.top <= mon.y + 2
        && r.right >= mon.x + mon.w - 2
        && r.bottom >= mon.y + mon.h - 2
}

fn indice_monitor(mons: &[Monitor], hmon: isize) -> Option<usize> {
    mons.iter().position(|m| m.hmon == hmon)
}

pub struct Estado {
    pub ts: String,
    pub ms: u64,
    pub monitores: Vec<Monitor>,
    pub primero: Option<Ventana>,
    pub barra_visible: bool,
    pub barra_autocultar: bool,
    /// Barras de Windows visibles en total (la principal y las de los otros monitores).
    pub barras_visibles: usize,
    pub barras_secundarias: usize,
    pub barras_secundarias_visibles: usize,
    pub nega: Vec<Ventana>,
    pub ventanas: usize,
    pub quns: Option<u32>,
    pub cpu_ms: u64,
    pub mem_mb: f64,
}

impl Estado {
    pub fn json(&self, tipo: &str) -> String {
        let mut s = String::with_capacity(1024);
        s.push_str(&format!(
            "{{\"t\":\"{}\",\"v\":1,\"ts\":\"{}\",\"ms\":{}",
            esc(tipo),
            esc(&self.ts),
            self.ms
        ));
        s.push_str(",\"monitores\":[");
        for (i, m) in self.monitores.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"i\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"primario\":{},\"dispositivo\":\"{}\"}}",
                i,
                m.x,
                m.y,
                m.w,
                m.h,
                m.primario,
                esc(&m.dispositivo)
            ));
        }
        s.push(']');
        s.push_str(",\"primero\":");
        match &self.primero {
            Some(v) => json_ventana(&mut s, v),
            None => s.push_str("null"),
        }
        s.push_str(&format!(
            ",\"barra\":{{\"visible\":{},\"autocultar\":{},\"visibles\":{},\"secundarias\":{},\"secundarias_visibles\":{}}}",
            self.barra_visible,
            self.barra_autocultar,
            self.barras_visibles,
            self.barras_secundarias,
            self.barras_secundarias_visibles
        ));
        s.push_str(",\"nega\":[");
        for (i, v) in self.nega.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            json_ventana(&mut s, v);
        }
        s.push_str(&format!(
            "],\"ventanas\":{},\"quns\":{},\"proceso\":{{\"cpu_ms\":{},\"mem_mb\":{:.1}}}}}",
            self.ventanas,
            match self.quns {
                Some(q) => q.to_string(),
                None => "null".to_string(),
            },
            self.cpu_ms,
            self.mem_mb
        ));
        s
    }
}

fn json_ventana(s: &mut String, v: &Ventana) {
    s.push_str(&format!(
        "{{\"hwnd\":{},\"pid\":{},\"exe\":\"{}\",\"clase\":\"{}\",\"titulo\":\"{}\",\"rect\":",
        v.hwnd,
        v.pid,
        esc(&v.exe),
        esc(&v.clase),
        esc(&v.titulo)
    ));
    match v.rect {
        Some(r) => s.push_str(&format!("[{},{},{},{}]", r.left, r.top, r.right, r.bottom)),
        None => s.push_str("null"),
    }
    s.push_str(&format!(
        ",\"monitor\":{},\"visible\":{},\"minimizada\":{},\"maximizada\":{},\"ocluida\":{},\"pantalla_completa\":{}}}",
        match v.monitor {
            Some(m) => m.to_string(),
            None => "null".to_string(),
        },
        v.visible,
        v.minimizada,
        v.maximizada,
        v.ocluida,
        v.pantalla_completa
    ));
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

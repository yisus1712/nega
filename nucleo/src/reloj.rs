//! Reloj de fotogramas: el compás de la pantalla para la isla, la barra y el menú.
//!
//! Los temporizadores de Windows (`SetTimer`) no bajan de ~15,6 ms: en un monitor de 144 Hz daban
//! unos 64 fotogramas por segundo y mal repartidos. Aquí un hilo espera a que Windows componga la
//! pantalla y avisa a cada ventana que se está animando con `WM_FOTOGRAMA`: un aviso por refresco
//! y nunca dos en cola. Sin nada que animar, el hilo duerme.
//!
//! `ahora()` es la hora del refresco, no la del momento en que le toca pintar a cada uno: así el
//! movimiento avanza siempre lo mismo de un fotograma al siguiente aunque el hilo se retrase.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use windows::core::{s, w};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_FOTOGRAMA: u32 = WM_APP + 60;

struct Activa { h: isize, avisada: bool }
struct Compas { activas: Vec<Activa>, hora: Option<Instant> }

static COMPAS: Mutex<Compas> = Mutex::new(Compas { activas: Vec::new(), hora: None });
static HAY: Condvar = Condvar::new();
static HILO: Once = Once::new();

thread_local! { static HORA: Cell<Option<Instant>> = const { Cell::new(None) }; }

/// La hora del fotograma que se está pintando; fuera de un fotograma, la de verdad.
pub fn ahora() -> Instant { HORA.with(|c| c.get()).unwrap_or_else(Instant::now) }

/// La ventana quiere un `WM_FOTOGRAMA` en cada refresco, hasta `parar`.
pub fn pedir(h: HWND) {
    HILO.call_once(|| { std::thread::spawn(hilo); });
    let mut c = COMPAS.lock().unwrap();
    let h = h.0 as isize;
    if c.activas.iter().any(|a| a.h == h) { return; }
    c.activas.push(Activa { h, avisada: false });
    HAY.notify_one();
}

pub fn parar(h: HWND) { COMPAS.lock().unwrap().activas.retain(|a| a.h != h.0 as isize); }

/// Un fotograma en marcha: mientras vive, `ahora()` da la hora del refresco.
pub struct Turno { h: isize, empieza: Instant, hora: Instant }

impl Turno {
    pub fn nuevo(h: HWND) -> Turno {
        let empieza = Instant::now();
        let hora = COMPAS.lock().unwrap().hora.unwrap_or(empieza);
        HORA.with(|c| c.set(Some(hora)));
        Turno { h: h.0 as isize, empieza, hora }
    }
}

impl Drop for Turno {
    fn drop(&mut self) {
        HORA.with(|c| c.set(None));
        if let Some(a) = COMPAS.lock().unwrap().activas.iter_mut().find(|a| a.h == self.h) { a.avisada = false; }
        if MIDIENDO.load(Relaxed) { MEDIDAS.lock().unwrap().push(Medida { h: self.h, hora: self.hora, trabajo: self.empieza.elapsed() }); }
    }
}

/// Espera al siguiente refresco del compositor (el del monitor más rápido).
fn esperar_refresco() {
    // Windows 11; en Windows 10 no existe y se usa DwmFlush
    type Espera = unsafe extern "system" fn(u32, *const isize, u32) -> u32;
    static F: std::sync::OnceLock<Option<Espera>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| unsafe {
        let m = GetModuleHandleW(w!("dcomp.dll")).ok()?;
        GetProcAddress(m, s!("DCompositionWaitForCompositorClock")).map(|p| std::mem::transmute::<_, Espera>(p))
    });
    let t = Instant::now();
    let bien = unsafe { match f { Some(f) => f(0, std::ptr::null(), 100) == 0, None => DwmFlush().is_ok() } };
    // con la pantalla apagada o bloqueada vuelve al instante: no dar vueltas en vacío
    if !bien || t.elapsed() < Duration::from_micros(300) { std::thread::sleep(Duration::from_millis(4)); }
}

/// Hora del refresco sin el temblor de cuándo despierta el hilo: sigue al reloj real poco a poco y
/// solo salta si se perdió de verdad un refresco o venía de estar parado.
fn alisar(antes: Option<Instant>, real: Instant, periodo: &mut f64) -> Instant {
    let Some(a) = antes else { return real };
    let dt = real.saturating_duration_since(a).as_secs_f64();
    if dt > 0.1 { return real; }
    let n = (dt / *periodo).round().max(1.0);
    let error = dt - n * *periodo;
    if error.abs() > *periodo * 0.45 { *periodo = (dt / n).clamp(0.002, 0.034); return real; }
    *periodo = (*periodo + error / n * 0.02).clamp(0.002, 0.034);
    a + Duration::from_secs_f64((n * *periodo + error * 0.1).max(0.0))
}

fn hilo() {
    unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST); }
    let mut periodo = 1.0 / 60.0;
    let mut antes: Option<Instant> = None;
    loop {
        {
            let mut c = COMPAS.lock().unwrap();
            while c.activas.is_empty() { antes = None; c.hora = None; c = HAY.wait(c).unwrap(); }
        }
        esperar_refresco();
        let hora = alisar(antes, Instant::now(), &mut periodo);
        antes = Some(hora);
        let mut c = COMPAS.lock().unwrap();
        c.hora = Some(hora);
        c.activas.retain_mut(|a| {
            if a.avisada { return true; }
            a.avisada = true;
            unsafe { PostMessageW(Some(HWND(a.h as *mut _)), WM_FOTOGRAMA, WPARAM(0), LPARAM(0)).is_ok() }
        });
    }
}

// ---------- medición (orden «medir»): la usa el banco de fluidez ----------

struct Medida { h: isize, hora: Instant, trabajo: Duration }
static MIDIENDO: AtomicBool = AtomicBool::new(false);
static MEDIDAS: Mutex<Vec<Medida>> = Mutex::new(Vec::new());

/// `medir empezar` apunta cada fotograma; `medir acabar` escribe una línea JSON por ventana.
pub fn orden(t: &str) {
    let mut m = MEDIDAS.lock().unwrap();
    if t == "empezar" { m.clear(); MIDIENDO.store(true, Relaxed); return; }
    MIDIENDO.store(false, Relaxed);
    let mut hs: Vec<isize> = m.iter().map(|x| x.h).collect();
    hs.sort(); hs.dedup();
    for h in &hs {
        let f: Vec<&Medida> = m.iter().filter(|x| x.h == *h).collect();
        let pasos: Vec<String> = f.windows(2).map(|p| format!("{:.2}", p[1].hora.saturating_duration_since(p[0].hora).as_secs_f64() * 1000.0)).collect();
        let trab: Vec<String> = f.iter().map(|x| format!("{:.2}", x.trabajo.as_secs_f64() * 1000.0)).collect();
        println!("{{\"t\":\"medida\",\"hwnd\":{h},\"pasos\":[{}],\"trabajo\":[{}]}}", pasos.join(","), trab.join(","));
    }
    println!("{{\"t\":\"medida-fin\",\"ventanas\":{}}}", hs.len());
    m.clear();
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn alisar_quita_el_temblor() {
        let t0 = Instant::now();
        let (mut p, mut antes) = (1.0 / 144.0, Some(t0));
        let mut pasos = vec![];
        for k in 1..200u32 {
            let tiembla = if k % 2 == 0 { 0.0006 } else { 0.0 };
            let h = alisar(antes, t0 + Duration::from_secs_f64(k as f64 / 144.0 + tiembla), &mut p);
            pasos.push(h.duration_since(antes.unwrap()).as_secs_f64());
            antes = Some(h);
        }
        let (min, max) = pasos[20..].iter().fold((1.0f64, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
        assert!(max - min < 0.0003, "{min} {max}");
        // y no se aleja de la hora real
        assert!(antes.unwrap().duration_since(t0).as_secs_f64() - 199.0 / 144.0 < 0.002);
    }

    #[test]
    fn alisar_aprende_otra_frecuencia() {
        let t0 = Instant::now();
        let (mut p, mut antes) = (1.0 / 60.0, Some(t0));
        for k in 1..100u32 { antes = Some(alisar(antes, t0 + Duration::from_secs_f64(k as f64 / 144.0), &mut p)); }
        assert!((p - 1.0 / 144.0).abs() < 0.0004, "{p}");
    }
}

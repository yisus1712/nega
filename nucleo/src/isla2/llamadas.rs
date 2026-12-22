//! Pestaña de llamadas: silenciar el micro, elegir altavoz y micrófono, probarlos y ver sus niveles.
//! La cámara la sigue enseñando la isla HTML (el navegador ya sabe hablar con ella).

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const ALTO: f32 = 214.0;
const MICRO: R = R { x: 34.0, y: 64.0, w: 68.0, h: 68.0 };
const FILA_SAL: R = R { x: 138.0, y: 88.0, w: 312.0, h: 32.0 };
const FILA_MIC: R = R { x: 138.0, y: 126.0, w: 312.0, h: 32.0 };
const CAMARA: R = R { x: 138.0, y: 168.0, w: 126.0, h: 28.0 };
fn probar(f: R) -> R { R { x: f.x + f.w - 62.0, y: f.y + 4.0, w: 58.0, h: f.h - 8.0 } }
const L_FILA: f32 = 25.0;
const L_VISTAS: usize = 5;

#[derive(Clone, Default, PartialEq, Debug)]
struct Aparato { id: String, nombre: String, puesto: bool }

#[derive(Default)]
pub(super) struct EstadoL {
    salidas: Vec<Aparato>, entradas: Vec<Aparato>,
    leido: bool,
    lista: Option<bool>,          // desplegable abierto: false = altavoz, true = micrófono
    nivel: [f32; 2],              // micro y sonido, de 0 a 1
    habla: Option<Instant>,
    aviso: Option<(&'static str, Instant)>,
}

static VIVA: AtomicBool = AtomicBool::new(false);     // la pestaña se ve
static EN_MARCHA: AtomicBool = AtomicBool::new(false); // el hilo de niveles existe
static ESCUCHA: AtomicBool = AtomicBool::new(false);  // «Probar» el micrófono
static RELEER: AtomicBool = AtomicBool::new(false);
static MEDIDA: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));
static MEZCLA: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn cerrar() { VIVA.store(false, Ordering::Relaxed); ESCUCHA.store(false, Ordering::Relaxed); }

/// Un solo hilo mientras se ve la pestaña: los aparatos al abrir y los niveles unas ocho veces por segundo.
fn arrancar() {
    VIVA.store(true, Ordering::Relaxed);
    RELEER.store(true, Ordering::Relaxed);
    if EN_MARCHA.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        if let Some(mut s) = crate::http::Sesion::nueva(widgets::PUERTO.load(Ordering::Relaxed)) {
            while VIVA.load(Ordering::Relaxed) {
                if RELEER.swap(false, Ordering::Relaxed) {
                    let (c, t) = s.get("/api/local/audio_mixer");
                    if c == 200 { *MEZCLA.lock().unwrap() = Some(t); }
                }
                let (c, t) = s.get("/api/local/levels");
                let v = json::leer(&t);
                let n = |k: &str| v.get(k).num().unwrap_or(0.0) as f32;
                if c == 200 { *MEDIDA.lock().unwrap() = ((n("mic") * 1.6).min(1.0), (n("out") * 1.2).min(1.0)); }
                avisar("llamadas");
                std::thread::sleep(Duration::from_millis(if c == 200 { 110 } else { 1500 }));
            }
        }
        EN_MARCHA.store(false, Ordering::Relaxed);
        // si se ha vuelto a abrir justo al terminar, otro hilo toma el relevo
        if VIVA.load(Ordering::Relaxed) { arrancar(); }
    });
}

/// Escucha el micrófono puesto durante 8 s: con él abierto, Windows da su nivel (el sonido no se guarda ni se mira).
fn escuchar() {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    #[repr(C)]
    struct Formato { tipo: u16, canales: u16, hz: u32, bps: u32, bloque: u16, bits: u16, extra: u16 }
    #[repr(C)]
    struct Cab { datos: *mut u8, largo: u32, grabado: u32, user: usize, flags: u32, bucles: u32, sig: *mut Cab, res: usize }
    type H = *mut std::ffi::c_void;
    if ESCUCHA.swap(true, Ordering::Relaxed) { ESCUCHA.store(false, Ordering::Relaxed); return; }
    std::thread::spawn(|| unsafe {
        let bien = (|| {
            let m = LoadLibraryW(w!("winmm.dll")).ok()?;
            let abre: unsafe extern "system" fn(*mut H, u32, *const Formato, usize, usize, u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("waveInOpen"))?);
            let prep: unsafe extern "system" fn(H, *mut Cab, u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("waveInPrepareHeader"))?);
            let suelta: unsafe extern "system" fn(H, *mut Cab, u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("waveInUnprepareHeader"))?);
            let mete: unsafe extern "system" fn(H, *mut Cab, u32) -> u32 = std::mem::transmute(GetProcAddress(m, s!("waveInAddBuffer"))?);
            let simple = |n| -> Option<unsafe extern "system" fn(H) -> u32> { Some(std::mem::transmute(GetProcAddress(m, n)?)) };
            let (empieza, reinicia, cierra) = (simple(s!("waveInStart"))?, simple(s!("waveInReset"))?, simple(s!("waveInClose"))?);
            let f = Formato { tipo: 1, canales: 1, hz: 16000, bps: 32000, bloque: 2, bits: 16, extra: 0 };
            let mut h: H = std::ptr::null_mut();
            if abre(&mut h, u32::MAX, &f, 0, 0, 0) != 0 { return None; }
            let mut datos = vec![0u8; 32000];
            let mut c = Cab { datos: datos.as_mut_ptr(), largo: 32000, grabado: 0, user: 0, flags: 0, bucles: 0, sig: std::ptr::null_mut(), res: 0 };
            let t = std::mem::size_of::<Cab>() as u32;
            let ok = prep(h, &mut c, t) == 0 && mete(h, &mut c, t) == 0 && empieza(h) == 0;
            let hasta = Instant::now() + Duration::from_secs(8);
            while ok && ESCUCHA.load(Ordering::Relaxed) && Instant::now() < hasta {
                std::thread::sleep(Duration::from_millis(100));
                if std::ptr::read_volatile(&c.flags) & 1 != 0 { c.flags &= !1; let _ = mete(h, &mut c, t); } // lleno: se vuelve a usar
            }
            reinicia(h);
            suelta(h, &mut c, t);
            cierra(h);
            ok.then_some(())
        })().is_some();
        ESCUCHA.store(false, Ordering::Relaxed);
        avisar(if bien { "llamadas" } else { "llamadas mal" });
    });
}

fn aparatos(v: &Valor) -> Vec<Aparato> { v.lista().iter().map(|d| Aparato { id: d.get("id").texto().into(), nombre: d.get("name").texto().into(), puesto: d.get("default").bool_o(false) }).collect() }

fn caja_lista(mic: bool, n: usize) -> R {
    let f = if mic { FILA_MIC } else { FILA_SAL };
    let h = n.clamp(1, L_VISTAS) as f32 * L_FILA + 8.0;
    // debajo si cabe; si no, por encima
    let y = if f.y + f.h + 4.0 + h <= ALTO - 4.0 { f.y + f.h + 4.0 } else { (f.y - h - 4.0).max(6.0) };
    R { x: f.x, y, w: f.w, h }
}

pub(super) fn pintar(l: &Lienzo, d: &Datos, w: &EstadoL, e: Esc, rb: Option<(f32, f32)>) {
    let (fuente, s, texto, apagado) = (d.fuente.as_str(), e.s, d.texto, d.apagado);
    let verde = Color::rgb(0x3d, 0xdc, 0x97);
    let rojo = Color::rgb(0xef, 0x44, 0x44);
    let encima = |r: R| rb.map_or(false, |(x, y)| r.contiene(x, y));
    let sobre = |r: R| w.lista.is_none() && encima(r);
    let habla = !d.mic_mudo && w.habla.map_or(false, |t| t.elapsed() < Duration::from_millis(600));
    let (cx, cy) = (e.x(MICRO.x + 34.0), e.y(MICRO.y + 34.0));
    // halo que crece con la voz
    if !d.mic_mudo && w.nivel[0] > 0.02 { l.circulo(cx, cy, e.l(34.0 + 12.0 * w.nivel[0]), verde.alfa(0.10 + 0.22 * w.nivel[0])); }
    l.circulo(cx, cy, e.l(34.0), if d.mic_mudo { if sobre(MICRO) { rojo.mezcla(Color::rgb(255, 255, 255), 0.12) } else { rojo } } else { d.tema.mezcla(texto, if sobre(MICRO) { 0.22 } else { 0.14 }) });
    let c = if d.mic_mudo { Color::rgb(255, 255, 255) } else if habla { verde } else { texto };
    l.icono_linea("mic", e.r(MICRO), 25.0 * s, c, 1.8);
    if d.mic_mudo { l.linea(cx - 10.0 * s, cy - 11.0 * s, cx + 10.0 * s, cy + 11.0 * s, c, 1.9 * s); }
    let centro = |t: &str, y: f32, tam: f32, peso: u32, c: Color| l.texto_con(fuente, t, rect(e.x(8.0), e.y(y), e.l(120.0), e.l(17.0)), tam * s, peso, c, Alinear::Centro);
    centro(if d.mic_mudo { "Micro silenciado" } else if habla { "Te escucho" } else { "Micro activo" }, 142.0, 12.0, 700, if habla { verde } else { texto });
    centro(if d.mic_mudo { "Pulsa para activarlo" } else { "Pulsa para silenciarlo" }, 158.0, 10.5, 400, apagado);

    l.texto_con(fuente, "Antes de entrar en una llamada", rect(e.x(138.0), e.y(44.0), e.l(310.0), e.l(20.0)), 14.0 * s, 700, texto, Alinear::Izq);
    let aviso = w.aviso.filter(|a| a.1.elapsed() < Duration::from_secs(4)).map(|a| a.0);
    l.texto_con(fuente, aviso.unwrap_or("Prueba el altavoz y el micrófono"), rect(e.x(138.0), e.y(63.0), e.l(310.0), e.l(17.0)), 11.0 * s, 400, if aviso.is_some() { Color::rgb(0xff, 0x9f, 0x43) } else { apagado }, Alinear::Izq);
    for (f, ic, lista, mic) in [(FILA_SAL, "cascos", &w.salidas, false), (FILA_MIC, "mic", &w.entradas, true)] {
        let b = probar(f);
        l.caja(e.r(f), 10.0 * s, texto.alfa(if w.lista == Some(mic) || (sobre(f) && !sobre(b)) { 0.10 } else { 0.06 }));
        let n = if mic { if d.mic_mudo { 0.0 } else { w.nivel[0] } } else { w.nivel[1] };
        if n > 0.01 { l.caja(e.r(R { x: f.x + 8.0, y: f.y + f.h - 3.0, w: (f.w - 16.0) * n, h: 2.0 }), 1.0 * s, if mic { verde } else { Color::rgb(0x4f, 0x8c, 0xff) }); }
        l.icono_linea(ic, e.r(R { x: f.x + 8.0, y: f.y, w: 16.0, h: f.h }), 14.0 * s, apagado, 1.8);
        let nombre = lista.iter().find(|a| a.puesto).or(lista.first()).map_or(if w.leido { "Ninguno conectado" } else { "Buscando…" }, |a| a.nombre.as_str());
        l.texto_con(fuente, nombre, rect(e.x(f.x + 32.0), e.y(f.y), e.l(f.w - 118.0), e.h(f.h)), 12.0 * s, 550, texto, Alinear::Izq);
        if lista.len() > 1 { l.simbolo(if w.lista == Some(mic) { '\u{E70E}' } else { '\u{E70D}' }, e.r(R { x: f.x + f.w - 84.0, y: f.y, w: 16.0, h: f.h }), 8.0 * s, apagado); }
        l.caja(e.r(b), 8.0 * s, texto.alfa(if sobre(b) { 0.17 } else { 0.09 }));
        l.texto_con(fuente, if mic && ESCUCHA.load(Ordering::Relaxed) { "Parar" } else { "Probar" }, e.r(b), 11.5 * s, 500, texto, Alinear::Centro);
    }
    l.caja(e.r(CAMARA), 9.0 * s, texto.alfa(if sobre(CAMARA) { 0.15 } else { 0.08 }));
    l.icono_linea("camara", e.r(R { x: CAMARA.x + 9.0, y: CAMARA.y, w: 15.0, h: CAMARA.h }), 13.5 * s, texto, 1.8);
    l.texto_con(fuente, "Revisar cámara", rect(e.x(CAMARA.x + 30.0), e.y(CAMARA.y), e.l(CAMARA.w - 34.0), e.h(CAMARA.h)), 11.5 * s, 500, texto, Alinear::Izq);

    if let Some(mic) = w.lista {
        let lista = if mic { &w.entradas } else { &w.salidas };
        let m = caja_lista(mic, lista.len());
        l.caja(e.r(R { x: m.x - 1.0, y: m.y + 2.0, w: m.w + 2.0, h: m.h + 2.0 }), 12.0 * s, Color::rgb(0, 0, 0).alfa(0.35));
        l.caja(e.r(m), 11.0 * s, d.tema.mezcla(texto, 0.12).alfa(1.0));
        l.borde(e.r(m), 11.0 * s, texto.alfa(0.12), 1.0);
        for (k, a) in lista.iter().take(L_VISTAS).enumerate() {
            let f = R { x: m.x + 4.0, y: m.y + 4.0 + k as f32 * L_FILA, w: m.w - 8.0, h: L_FILA };
            if encima(f) { l.caja(e.r(f), 7.0 * s, texto.alfa(0.10)); }
            if a.puesto { l.simbolo('\u{E73E}', e.r(R { x: f.x + 6.0, w: 14.0, ..f }), 9.5 * s, d.acento); }
            l.texto_con(fuente, &a.nombre, rect(e.x(f.x + 27.0), e.y(f.y), e.l(f.w - 33.0), e.h(f.h)), 12.0 * s, if a.puesto { 600 } else { 400 }, texto, Alinear::Izq);
        }
    }
}

impl Isla {
    pub(super) fn abrir_llamadas(&mut self) { self.lla.lista = None; self.lla.aviso = None; arrancar(); }

    /// Lo que manda el hilo: aparatos (si se han pedido) y niveles.
    pub(super) fn recoger_llamadas(&mut self, mal: bool) {
        if let Some(t) = MEZCLA.lock().unwrap().take() {
            let v = json::leer(&t);
            self.lla.salidas = aparatos(v.get("devices"));
            self.lla.entradas = aparatos(v.get("inputs"));
            self.lla.leido = true;
        }
        let (m, o) = *MEDIDA.lock().unwrap();
        // sube al momento y baja poco a poco, como un vúmetro
        for (n, x) in self.lla.nivel.iter_mut().zip([m, o]) { *n = if x > *n { x } else { *n * 0.72 }; if *n < 0.004 { *n = 0.0; } }
        if self.lla.nivel[0] > 0.06 { self.lla.habla = Some(Instant::now()); }
        if mal { self.lla.aviso = Some(("Windows no deja usar el micrófono", Instant::now())); }
    }

    pub(super) fn clic_llamadas(&mut self, h: HWND, x: f32, y: f32) {
        if let Some(mic) = self.lla.lista.take() {
            let lista = if mic { &mut self.lla.entradas } else { &mut self.lla.salidas };
            let m = caja_lista(mic, lista.len());
            if !m.contiene(x, y) { return; }
            let k = ((y - m.y - 4.0) / L_FILA).max(0.0) as usize;
            if k < lista.len().min(L_VISTAS) {
                for (j, a) in lista.iter_mut().enumerate() { a.puesto = j == k; }
                accion(&format!("{{\"a\":\"audio_device\",\"id\":\"{}\"}}", escapar_json(&lista[k].id)));
            }
            return;
        }
        if MICRO.contiene(x, y) { self.datos.mic_mudo = !self.datos.mic_mudo; return accion("{\"a\":\"mic\"}"); }
        if CAMARA.contiene(x, y) { self.cerrar(h); return pedir_abrir_tab("calls camara"); }
        if probar(FILA_SAL).contiene(x, y) { return accion("{\"a\":\"test_beep\"}"); }
        if probar(FILA_MIC).contiene(x, y) {
            if self.datos.mic_mudo { self.lla.aviso = Some(("Está silenciado: actívalo para probarlo", Instant::now())); } else { escuchar(); }
            return;
        }
        for (f, mic) in [(FILA_SAL, false), (FILA_MIC, true)] {
            if f.contiene(x, y) && (if mic { &self.lla.entradas } else { &self.lla.salidas }).len() > 1 { self.lla.lista = Some(mic); }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn la_lista_cabe_siempre() {
        for n in 0..12 { for mic in [false, true] {
            let m = caja_lista(mic, n);
            assert!(m.y >= 0.0 && m.y + m.h <= ALTO, "{n} {mic} {m:?}");
        } }
    }
    #[test]
    fn se_leen_los_aparatos() {
        let v = json::leer(r#"{"devices":[{"id":"a","name":"Altavoces","default":true},{"id":"b","name":"Tele"}]}"#);
        let a = aparatos(v.get("devices"));
        assert!(a.len() == 2 && a[0].puesto && !a[1].puesto && a[1].nombre == "Tele");
    }
}

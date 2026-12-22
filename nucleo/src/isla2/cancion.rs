//! Cambio de canción y estado de la letra: lo que hace que nada salte de golpe.
//!
//! Al pasar de canción la carátula y el título viejos salen hacia el lado del botón pulsado y los
//! nuevos entran por el otro, los colores se funden y la barra de progreso viaja a su sitio. Si la
//! canción nueva tiene (o no) letra, las piezas se mueven de una disposición a la otra. Sin letra, el
//! botón «Aa» se apaga, y si se pulsa intenta encenderse y dice que no con una sacudida.

use super::*;

const SACUDIDA: f32 = 0.46;
/// Segundos que el corazón se queda lleno tras guardar.
const CORAZON: f32 = 1.9;
/// Mientras se busca la letra de la canción nueva se deja la disposición que había, hasta este tiempo.
const ESPERA_LETRA: Duration = Duration::from_millis(2500);

/// Dónde va cada pieza de la pestaña de música; se mezcla con la anterior al cambiar de disposición.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Piezas {
    pub art: R, pub badge: R, pub prev: R, pub play: R, pub next: R, pub tit: R, pub artista: R,
    pub radio: f32, pub t_tit: f32, pub t_art: f32, pub grande: f32, pub chico: f32,
    pub centro: f32, // 1 = título centrado
    pub seek_y: f32,
}

impl Piezas {
    fn de(lay: &LayoutAbierto) -> Piezas {
        let (sinc, panel) = (lay.info.sinc, lay.info.panel);
        let (tit, artista, t_tit, t_art) = if sinc { (R { x: 14.0, y: 176.0, w: 124.0, h: 18.0 }, R { x: 14.0, y: 196.0, w: 124.0, h: 15.0 }, 13.5, 11.5) }
            else if panel { (R { x: 190.0, y: 64.5, w: 210.0, h: 18.0 }, R { x: 190.0, y: 84.0, w: 210.0, h: 15.0 }, 14.5, 11.5) }
            else { (R { x: 110.0, y: 64.0, w: 200.0, h: 20.0 }, R { x: 110.0, y: 85.0, w: 200.0, h: 17.0 }, 16.5, 13.0) };
        Piezas {
            art: lay.art, badge: lay.badge, prev: lay.prev, play: lay.play, next: lay.next, tit, artista,
            radio: if panel && !sinc { 15.0 } else { 16.0 }, t_tit, t_art,
            grande: if sinc || panel { 19.0 } else { 28.0 }, chico: if sinc || panel { 15.0 } else { 20.0 },
            centro: if panel && !sinc { 1.0 } else { 0.0 }, seek_y: lay.seek_y,
        }
    }

    fn mezcla(&self, o: &Piezas, p: f32) -> Piezas {
        let f = |a: f32, b: f32| a + (b - a) * p;
        let r = |a: R, b: R| R { x: f(a.x, b.x), y: f(a.y, b.y), w: f(a.w, b.w), h: f(a.h, b.h) };
        Piezas {
            art: r(self.art, o.art), badge: r(self.badge, o.badge), prev: r(self.prev, o.prev), play: r(self.play, o.play), next: r(self.next, o.next),
            tit: r(self.tit, o.tit), artista: r(self.artista, o.artista), radio: f(self.radio, o.radio), t_tit: f(self.t_tit, o.t_tit), t_art: f(self.t_art, o.t_art),
            grande: f(self.grande, o.grande), chico: f(self.chico, o.chico), centro: f(self.centro, o.centro), seek_y: f(self.seek_y, o.seek_y),
        }
    }
}

pub(super) struct Escena {
    m: Option<Musica>,
    sale: Option<Musica>,
    linea: (String, bool),     // lo que se leía en la isla cerrada, y si era letra
    linea_sale: (String, bool),
    dir: f32,                  // 1 = siguiente (entra por la derecha), -1 = anterior
    dir_en: Option<Instant>,
    cambio: Muelle,
    cambio_en: Option<Instant>,
    pub arte: String,
    pub arte_sale: String,
    arte_m: Muelle,
    clave_lay: Option<(bool, bool, i32)>,
    lay_a: Option<Piezas>,
    lay_de: Option<Piezas>,
    lay_m: Muelle,
    pub letra: Option<Letrero>,
    pub letra_sale: Option<Letrero>,
    letra_in: Muelle,
    letra_out: Muelle,
    frac: f32,
    salto: Muelle,
    arrastre_en: Option<Instant>,
    tinte_de: Color,
    tinte_m: Muelle,
    fondo_m: Muelle,           // 1 = la carátula desenfocada llena la isla
    aa: Muelle,
    sacude: Option<Instant>,
    pub aa_pedido: Option<Instant>,
    /// Cuándo contestó la app al corazón y si se pudo guardar.
    pub guardado: Option<(Instant, bool)>,
    pub plano_desde: usize,    // primera línea a la vista de una letra sin tiempos (rueda)
    empuje: Muelle,            // empujoncito del botón pulsado
    pub info: InfoAbierta,     // última disposición con la letra ya resuelta
}

impl Default for Escena {
    fn default() -> Escena {
        let uno = |k: f32| Muelle::new(1.0, k, 1.0);
        Escena {
            m: None, sale: None, linea: Default::default(), linea_sale: Default::default(), dir: 1.0, dir_en: None, cambio: uno(95.0), cambio_en: None, arte: String::new(), arte_sale: String::new(),
            arte_m: Muelle::new(1.0, 95.0, 0.86), clave_lay: None, lay_a: None, lay_de: None, lay_m: Muelle::new(1.0, 230.0, 0.9), letra: None, letra_sale: None,
            letra_in: uno(60.0), letra_out: Muelle::new(0.0, 200.0, 1.0), frac: 0.0, salto: Muelle::new(0.0, 60.0, 1.0), arrastre_en: None,
            tinte_de: TINTE_DEFECTO, tinte_m: uno(28.0), fondo_m: Muelle::new(0.0, 90.0, 1.0), aa: Muelle::new(0.0, 220.0, 1.0), sacude: None, aa_pedido: None, guardado: None, plano_desde: 0,
            empuje: Muelle::new(0.0, 320.0, 0.5), info: InfoAbierta::default(),
        }
    }
}

fn tramo(p: f32, a: f32, b: f32) -> f32 { ((p - a) / (b - a)).clamp(0.0, 1.0) }
fn misma(a: &Musica, b: &Musica) -> bool { a.titulo == b.titulo && a.artista == b.artista }

impl Escena {
    /// Se ha pulsado «siguiente» (1) o «anterior» (-1): el cambio irá hacia ese lado.
    pub fn pulsa(&mut self, dir: f32) {
        self.dir = dir;
        self.dir_en = Some(Instant::now());
        self.empuje.fijar(0.6 * dir);
        self.empuje.ir_a(0.0);
    }

    /// «No hay letra»: el botón intenta encenderse y se sacude.
    pub fn sacudir(&mut self) { self.sacude = Some(crate::reloj::ahora()); self.aa_pedido = None; }

    /// El corazón tras pulsarlo: (cuánto está lleno, escala del latido, sacudida si no se pudo).
    pub fn corazon(&self) -> (f32, f32, f32) {
        let Some((en, ok)) = self.guardado else { return (0.0, 1.0, 0.0) };
        let t = crate::reloj::ahora().saturating_duration_since(en).as_secs_f32();
        if !ok { return (0.0, 1.0, if t < SACUDIDA { (t * 42.0).sin() * 3.0 * (1.0 - t / SACUDIDA) } else { 0.0 }); }
        let lleno = (t / 0.12).min(1.0) * ((CORAZON - t) / 0.35).clamp(0.0, 1.0);
        (lleno, 1.0 + 0.38 * (-6.0 * t).exp() * (t * 11.0).sin().max(0.0), 0.0)
    }

    /// Mientras se busca la letra: seguir como estaba en vez de encoger y volver a crecer.
    /// `m` acaba de llegar y aún no se ha pintado: también cuenta como espera.
    pub fn espera_letra(&self, m: &Musica) -> bool { self.esperando() || self.m.as_ref().map_or(false, |v| !misma(v, m)) }
    pub fn esperando(&self) -> bool { self.cambio_en.map_or(false, |t| t.elapsed() < ESPERA_LETRA) }

    /// La carátula nueva tiñe el fondo poco a poco. `antes` es el color que había.
    pub fn tinte_nuevo(&mut self, antes: Color) {
        self.tinte_de = self.tinte(antes);
        self.tinte_m.fijar(0.0);
        self.tinte_m.ir_a(1.0);
    }
    pub fn tinte(&self, hacia: Color) -> Color { self.tinte_de.mezcla(hacia, self.tinte_m.valor().clamp(0.0, 1.0)) }

    pub fn quieta(&self) -> bool {
        [&self.cambio, &self.arte_m, &self.lay_m, &self.letra_in, &self.letra_out, &self.salto, &self.tinte_m, &self.fondo_m, &self.aa, &self.empuje].iter().all(|m| m.quieto())
            && self.sacude.map_or(true, |t| t.elapsed().as_secs_f32() > SACUDIDA)
            && self.guardado.map_or(true, |(t, _)| t.elapsed().as_secs_f32() > CORAZON)
            && !(self.falta_arte() && self.esperando())
            && self.letra.as_ref().map_or(true, |x| x.quieta())
    }
    fn falta_arte(&self) -> bool { self.m.as_ref().map_or(false, |m| m.arte != self.arte) }

    /// Pone al día qué entra y qué sale. Se llama una vez por fotograma, antes de pintar.
    pub fn avanza(&mut self, l: &Lienzo, d: &Datos, can: Option<&Musica>, letras: Option<&Letras>, pos: f64, s: f32, raton: Option<(f32, f32)>, info: InfoAbierta, seek: Option<f32>, abierta: bool) {
        // canción
        match (can, self.m.as_ref()) {
            (Some(n), Some(v)) if !misma(n, v) => {
                // el título y el artista a veces llegan en dos veces: no se empieza otra vez
                if self.cambio.valor() > 0.5 || self.cambio.objetivo() < 0.5 { self.sale = self.m.take(); self.linea_sale = self.linea.clone(); self.cambio.fijar(0.0); self.cambio.ir_a(1.0); }
                self.cambio_en = Some(Instant::now());
                self.plano_desde = 0;
                if self.dir_en.take().map_or(true, |t| t.elapsed() > Duration::from_secs(4)) { self.dir = 1.0; }
            }
            _ => {}
        }
        self.m = can.cloned();
        if self.cambio.quieto() { self.sale = None; }

        // carátula: la vieja se queda hasta que llega la nueva (o hasta que está claro que no viene)
        if let Some(m) = can {
            if m.arte != self.arte {
                let lista = !m.arte.is_empty() && l.tiene_imagen(&format!("arte:{}", m.arte));
                if lista || self.cambio_en.map_or(true, |t| t.elapsed() > Duration::from_millis(1500)) {
                    self.arte_sale = std::mem::replace(&mut self.arte, m.arte.clone());
                    if self.cambio_en.is_some() { self.arte_m.fijar(0.0); self.arte_m.ir_a(1.0); }
                }
            }
        }

        // disposición
        let lay = layout_abierto(d, info, letras);
        let a = Piezas::de(&lay);
        let clave = info.has.then_some((lay.info.sinc, lay.info.panel, lay.seek_y as i32));
        if clave != self.clave_lay {
            if abierta && clave.is_some() && self.clave_lay.is_some() {
                self.lay_de = self.lay_a.map(|v| self.lay_de.map_or(v, |x| x.mezcla(&v, self.lay_m.valor())));
                self.lay_m.fijar(0.0);
                self.lay_m.ir_a(1.0);
            } else { self.lay_de = None; self.lay_m.fijar(1.0); }
            self.clave_lay = clave;
        }
        self.lay_a = Some(a);

        // letra sincronizada: la que se va se apaga y la que llega se enciende
        let nueva = letras.filter(|x| lay.info.sinc && !x.filas.is_empty());
        let cambia = match (&self.letra, nueva) { (Some(v), Some(n)) => v.letras.clave != n.clave || v.letras.filas != n.filas, (None, None) => false, _ => true };
        if cambia {
            if let Some(v) = self.letra.take() { self.letra_sale = Some(v); self.letra_out.fijar(1.0); self.letra_out.ir_a(0.0); }
            if let Some(n) = nueva {
                self.letra = Some(Letrero::nuevo(n.clone()));
                if abierta { self.letra_in.fijar(0.0); self.letra_in.ir_a(1.0); } else { self.letra_in.fijar(1.0); }
            }
        }
        if let Some(v) = self.letra.as_mut() { v.avanza(l, &d.fuente, s, pos, abierta, raton); }
        if self.letra_out.quieto() { self.letra_sale = None; }

        // barra de progreso: si la posición da un salto, el tirador viaja hasta allí
        let dur = can.map_or(0.0, |m| m.dur);
        let base = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
        if seek.is_some() { self.arrastre_en = Some(Instant::now()); self.salto.fijar(0.0); }
        else if (base - self.frac).abs() > 0.02 && self.arrastre_en.map_or(true, |t| t.elapsed() > Duration::from_millis(1200)) {
            let falta = self.salto.valor() + self.frac - base;
            self.salto.fijar(if abierta { falta } else { 0.0 });
            self.salto.ir_a(0.0);
        }
        self.frac = base;

        let hay = letras.map_or(true, |x| !sin_letra(x));
        self.aa.ir_a(if d.lyrics_on && hay { 1.0 } else { 0.0 });
    }

    pub fn piezas(&self) -> Piezas {
        let a = self.lay_a.unwrap_or_else(|| Piezas::de(&layout_abierto(&Datos::default(), InfoAbierta::default(), None)));
        self.lay_de.map_or(a, |v| v.mezcla(&a, self.lay_m.valor()))
    }
    /// Segundos desde el cambio de canción, para los puntos que laten.
    pub fn latido(&self) -> f32 { self.cambio_en.map_or(0.0, |t| crate::reloj::ahora().saturating_duration_since(t).as_secs_f32()) }
    pub fn progreso(&self) -> f32 { (self.frac + self.salto.valor()).clamp(0.0, 1.0) }
    pub fn letra_entra(&self) -> f32 { tramo(self.letra_in.valor(), 0.15, 1.0) }
    pub fn letra_se_va(&self) -> f32 { self.letra_out.valor().clamp(0.0, 1.0) }
    /// Empujoncito de los botones de anterior y siguiente, en píxeles lógicos.
    pub fn empujon(&self, dir: f32) -> f32 { let v = self.empuje.valor(); if v * dir > 0.0 || self.dir == dir { v * 7.0 } else { 0.0 } }

    /// Botón «Aa»: cuánto está encendido y cuánto se aparta por la sacudida.
    pub fn boton_aa(&self) -> (f32, f32) {
        let on = self.aa.valor().clamp(0.0, 1.0);
        let Some(t) = self.sacude.map(|t| crate::reloj::ahora().saturating_duration_since(t).as_secs_f32() / SACUDIDA).filter(|t| *t < 1.0) else { return (on, 0.0) };
        // se enciende a medias y se apaga mientras se mueve de lado a lado, cada vez menos
        (on.max((t * std::f32::consts::PI).sin() * 0.55), (t * std::f32::consts::TAU * 3.5).sin() * 4.0 * (1.0 - t) * (1.0 - t))
    }

    /// Con la paleta puesta y música a la vista, la isla se llena con la carátula desenfocada.
    pub fn pon_fondo(&mut self, l: &Lienzo, on: bool) {
        self.fondo_m.ir_a(if on && l.imagen_guardada(&format!("fondo:{}", self.arte)).is_some() { 1.0 } else { 0.0 });
    }
    pub fn fondo(&self) -> f32 { self.fondo_m.valor().clamp(0.0, 1.0) }
    pub fn pintar_fondo(&self, l: &Lienzo, g: &windows::Win32::Graphics::Direct2D::ID2D1PathGeometry, r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) {
        let (f, p) = (self.fondo(), self.arte_m.valor().clamp(0.0, 1.0));
        if f <= 0.003 { return; }
        let de = |k: &str| l.imagen_guardada(&format!("fondo:{k}"));
        let nueva = de(&self.arte);
        // al cambiar de canción, la nueva aparece encima de la vieja: por debajo nunca asoma el negro
        if p < 0.997 || nueva.is_none() { if let Some(b) = de(&self.arte_sale) { l.rellenar_imagen(g, &b, r, f); } }
        if let Some(b) = nueva { l.rellenar_imagen(g, &b, r, f * p); }
    }

    /// La carátula, con la que sale y la que entra. `hueco` pinta una nota si la canción no trae.
    pub fn pintar_arte(&self, l: &Lienzo, r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, radio: f32, op: f32, hueco: Option<Color>) {
        let una = |clave: &str, dx: f32, k: f32, a: f32| {
            if a <= 0.003 { return; }
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let q = rect(r.left + dx * w + w * (1.0 - k) / 2.0, r.top + h * (1.0 - k) / 2.0, w * k, h * k);
            if let Some(b) = l.imagen_guardada(&format!("arte:{clave}")).filter(|_| !clave.is_empty()) { l.imagen_en_caja(&b, q, radio * k, q, a); }
            else if let Some(c) = hueco {
                l.caja(q, radio * k, Color(1.0, 1.0, 1.0, 0.08 * a));
                let lado = w * 0.28 * k;
                l.icono_linea("music", q, lado, c.alfa(0.5 * a), 1.6);
            }
            if hueco.is_some() { l.borde(q, radio * k, Color(1.0, 1.0, 1.0, 0.10 * a), 1.0); }
        };
        let p = self.arte_m.valor();
        if p < 0.999 { una(&self.arte_sale, -self.dir * 0.5 * p, 1.0 - 0.22 * p, op * (1.0 - tramo(p, 0.0, 0.6))); }
        una(&self.arte, self.dir * 0.5 * (1.0 - p), 0.78 + 0.22 * p, op * tramo(p, 0.2, 0.85));
    }

    /// Lo que enseña la isla cerrada en este fotograma (`letra`: es una frase de la letra).
    pub fn pon_linea(&mut self, texto: String, letra: bool) { self.linea = (texto, letra); }
    /// Título de la isla cerrada; al cambiar de canción se va lo que se estuviera leyendo, título o letra.
    pub fn pintar_linea(&self, l: &Lienzo, recorrido: f32, dibuja: impl FnMut(&str, f32, f32, bool)) {
        self.cruza(l, self.cambio.valor(), recorrido, self.sale.is_some().then_some(&self.linea_sale), &self.linea, dibuja);
    }
    /// La frase de la canción anterior mientras se va (texto, desvío, opacidad, si era letra) y cuánto ha entrado la nueva.
    pub fn linea_vieja(&self, recorrido: f32) -> (Option<(&str, f32, f32, bool)>, f32) {
        let p = self.cambio.valor();
        if self.sale.is_none() || p >= 0.999 { return (None, 1.0); }
        (Some((self.linea_sale.0.as_str(), -self.dir * recorrido * p, 1.0 - tramo(p, 0.0, 0.5), self.linea_sale.1)), tramo(p, 0.3, 0.95))
    }
    fn cruza(&self, l: &Lienzo, p: f32, recorrido: f32, viejo: Option<&(String, bool)>, nuevo: &(String, bool), mut dibuja: impl FnMut(&str, f32, f32, bool)) {
        let Some(v) = viejo.filter(|v| *v != nuevo && p < 0.999) else { dibuja(&nuevo.0, 0.0, 1.0, nuevo.1); return };
        let suelto = l.suelto.replace(true);
        let fuera = 1.0 - tramo(p, 0.0, 0.5);
        if fuera > 0.0 { dibuja(&v.0, -self.dir * recorrido * p, fuera, v.1); }
        let dentro = tramo(p, 0.3, 0.95);
        if dentro > 0.0 { dibuja(&nuevo.0, self.dir * recorrido * (1.0 - p), dentro, nuevo.1); }
        l.suelto.set(suelto);
    }

    /// Un texto de la canción (título o artista): el viejo sale y el nuevo entra, `tarde` retrasa este.
    pub fn pintar_texto(&self, l: &Lienzo, tarde: f32, recorrido: f32, que: impl Fn(&Musica) -> String, mut dibuja: impl FnMut(&str, f32, f32)) {
        let p = tramo(self.cambio.valor(), tarde, 1.0);
        let Some(m) = &self.m else { return };
        let viejo = self.sale.as_ref().map(|v| (que(v), false));
        self.cruza(l, p, recorrido, viejo.as_ref(), &(que(m), false), |t, dx, a, _| dibuja(t, dx, a));
    }
}

/// La búsqueda ha terminado y no hay nada que enseñar (tampoco en las instrumentales).
pub(super) fn sin_letra(l: &Letras) -> bool { l.sin_letra || (l.filas.iter().all(|f| f.1.is_empty() || f.1 == "♪") && l.plano.is_empty()) }

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_sacudida_empieza_y_acaba_en_su_sitio() {
        let mut e = Escena::default();
        assert_eq!(e.boton_aa(), (0.0, 0.0));
        e.sacudir();
        std::thread::sleep(Duration::from_millis(60));
        let (on, dx) = e.boton_aa();
        assert!(on > 0.05 && dx.abs() > 0.2 && !e.quieta(), "{on} {dx}");
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(e.boton_aa(), (0.0, 0.0));
        assert!(e.quieta());
    }

    #[test]
    fn sin_letra_solo_si_no_hay_nada() {
        assert!(sin_letra(&Letras::default()));
        assert!(sin_letra(&Letras { filas: vec![(0.0, "♪".into())], ..Default::default() }));
        assert!(!sin_letra(&Letras { plano: vec!["hola".into()], ..Default::default() }));
        assert!(!sin_letra(&Letras { filas: vec![(0.0, "hola".into())], ..Default::default() }));
    }
}

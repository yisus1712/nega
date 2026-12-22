//! Muelle (spring) para las animaciones de las ventanas de Nega.
//!
//! En vez de curvas fijas (ease-out de X ms), cada valor animado es una masa unida a su objetivo
//! por un muelle amortiguado. Se calcula con la solución exacta en función del tiempo, no paso a
//! paso: da igual a cuántos Hz pinte el monitor o si se pierde un fotograma, la posición es la
//! misma. Cambiar el objetivo a mitad de camino conserva la velocidad, así que no hay saltos
//! (lo que en la isla HTML se veía como un «segundo zoom»).

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct Muelle {
    /// Rigidez (k): más alto, más rápido.
    pub rigidez: f32,
    /// Amortiguación relativa (ζ): 1.0 llega sin pasarse; menos de 1.0 rebota un poco.
    pub amortiguacion: f32,
    origen: f32,
    vel0: f32,
    objetivo: f32,
    desde: Instant,
}

impl Muelle {
    pub fn new(valor: f32, rigidez: f32, amortiguacion: f32) -> Muelle {
        Muelle { rigidez, amortiguacion, origen: valor, vel0: 0.0, objetivo: valor, desde: Instant::now() }
    }

    /// Muelle suave con un pequeño rebote, el de la isla y los menús.
    pub fn suave(valor: f32) -> Muelle { Muelle::new(valor, 170.0, 0.78) }

    pub fn objetivo(&self) -> f32 { self.objetivo }

    /// Posición y velocidad `t` segundos después del último cambio de objetivo.
    fn estado_en(&self, t: f32) -> (f32, f32) {
        let w0 = self.rigidez.max(1e-3).sqrt();
        let z = self.amortiguacion.max(0.0);
        let x0 = self.origen - self.objetivo; // desplazamiento inicial respecto al objetivo
        let v0 = self.vel0;
        let (x, v) = if z < 1.0 {
            let wd = w0 * (1.0 - z * z).sqrt();
            let a = x0;
            let b = (v0 + z * w0 * x0) / wd;
            let e = (-z * w0 * t).exp();
            let (s, c) = (wd * t).sin_cos();
            let x = e * (a * c + b * s);
            let v = e * ((-z * w0) * (a * c + b * s) + (-a * wd * s + b * wd * c));
            (x, v)
        } else {
            // amortiguación crítica (o más): sin rebote
            let e = (-w0 * t).exp();
            let b = v0 + w0 * x0;
            let x = (x0 + b * t) * e;
            let v = (b - w0 * (x0 + b * t)) * e;
            (x, v)
        };
        (self.objetivo + x, v)
    }

    pub fn valor_en(&self, ahora: Instant) -> f32 {
        self.estado_en(ahora.saturating_duration_since(self.desde).as_secs_f32()).0
    }

    pub fn valor(&self) -> f32 { self.valor_en(crate::reloj::ahora()) }

    /// Cambia el objetivo sin saltos: sale desde donde está y con la velocidad que lleva.
    pub fn ir_a(&mut self, objetivo: f32) { self.ir_a_en(objetivo, crate::reloj::ahora()) }

    pub fn ir_a_en(&mut self, objetivo: f32, ahora: Instant) {
        if (objetivo - self.objetivo).abs() < f32::EPSILON { return; }
        let (x, v) = self.estado_en(ahora.saturating_duration_since(self.desde).as_secs_f32());
        self.origen = x;
        self.vel0 = v;
        self.objetivo = objetivo;
        self.desde = ahora;
    }

    /// Cambia la rapidez y el rebote sin que se note un salto en lo que ya se está moviendo.
    pub fn ritmo(&mut self, rigidez: f32, amortiguacion: f32) {
        if self.rigidez == rigidez && self.amortiguacion == amortiguacion { return; }
        let ahora = crate::reloj::ahora();
        let (x, v) = self.estado_en(ahora.saturating_duration_since(self.desde).as_secs_f32());
        self.origen = x;
        self.vel0 = v;
        self.desde = ahora;
        self.rigidez = rigidez;
        self.amortiguacion = amortiguacion;
    }

    /// Salta al valor sin animar.
    pub fn fijar(&mut self, valor: f32) {
        self.origen = valor;
        self.vel0 = 0.0;
        self.objetivo = valor;
        self.desde = crate::reloj::ahora();
    }

    /// Ya está quieto en el objetivo: a menos de una décima de píxel, o de tres milésimas en los que van
    /// de 0 a 1 (con el margen de los píxeles, los fundidos se paraban al 85 % y daban un salto después).
    pub fn quieto_en(&self, ahora: Instant) -> bool {
        let (x, v) = self.estado_en(ahora.saturating_duration_since(self.desde).as_secs_f32());
        let (dx, dv) = if self.origen.abs() <= 1.5 && self.objetivo.abs() <= 1.0 { (0.003, 0.04) } else { (0.1, 1.0) };
        (x - self.objetivo).abs() < dx && v.abs() < dv
    }

    pub fn quieto(&self) -> bool { self.quieto_en(crate::reloj::ahora()) }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;

    #[test]
    fn llega_al_objetivo() {
        let mut m = Muelle::suave(0.0);
        let t0 = Instant::now();
        m.ir_a_en(100.0, t0);
        let fin = m.valor_en(t0 + Duration::from_millis(1500));
        assert!((fin - 100.0).abs() < 0.5, "{fin}");
        assert!(m.quieto_en(t0 + Duration::from_millis(1500)));
    }

    #[test]
    fn cambiar_el_ritmo_no_da_saltos() {
        let mut m = Muelle::suave(0.0);
        m.ir_a(100.0);
        std::thread::sleep(Duration::from_millis(40));
        let antes = m.valor();
        m.ritmo(6000.0, 1.0);
        assert!((m.valor() - antes).abs() < 12.0);
        assert_eq!(m.objetivo(), 100.0);
        std::thread::sleep(Duration::from_millis(150));
        assert!(m.quieto());
    }

    #[test]
    fn rebota_un_poco_sin_pasarse_mucho() {
        let mut m = Muelle::suave(0.0);
        let t0 = Instant::now();
        m.ir_a_en(100.0, t0);
        let max = (0..120).map(|i| m.valor_en(t0 + Duration::from_millis(i * 8))).fold(0.0f32, f32::max);
        assert!(max > 100.5 && max < 115.0, "{max}");
    }

    #[test]
    fn critico_no_se_pasa() {
        let mut m = Muelle::new(0.0, 200.0, 1.0);
        let t0 = Instant::now();
        m.ir_a_en(50.0, t0);
        let max = (0..200).map(|i| m.valor_en(t0 + Duration::from_millis(i * 8))).fold(0.0f32, f32::max);
        assert!(max <= 50.01, "{max}");
    }

    #[test]
    fn cambiar_objetivo_no_salta() {
        let mut m = Muelle::suave(0.0);
        let t0 = Instant::now();
        m.ir_a_en(100.0, t0);
        let t1 = t0 + Duration::from_millis(120);
        let antes = m.valor_en(t1);
        m.ir_a_en(20.0, t1);
        let despues = m.valor_en(t1);
        assert!((antes - despues).abs() < 1e-3, "{antes} {despues}");
        // y sigue suave el fotograma siguiente
        let siguiente = m.valor_en(t1 + Duration::from_millis(8));
        assert!((siguiente - despues).abs() < 15.0);
    }
}

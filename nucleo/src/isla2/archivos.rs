//! Pestañas Estante y Móvil de la isla abierta: lo que sueltas en la isla y lo que llega del
//! teléfono, en cuadrícula. Se arrastra fuera, se abre con doble clic y tiene menú con clic derecho.

use super::*;

/// Un archivo del Estante (`movil` = false) o recibido del teléfono.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Archivo { pub nombre: String, pub tam: f64, pub fecha: f64, pub info: String, pub movil: bool }

/// Lo que hace falta para enseñar el código de vincular.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Movil { pub nombres: Vec<String>, pub conectados: usize, pub lan: bool, pub codigo: String, pub url: String }

pub(super) const AR_Y: f32 = 76.0;
pub(super) const AR_ALTO: f32 = 235.0;
const COLS: usize = 5;
const LADO: f32 = 82.4;
const CASILLA: f32 = 86.0;
const AR_PASO: f32 = 92.0;
const B_CAPTURA: R = R { x: 262.0, y: 41.0, w: 68.0, h: 26.0 };
const B_MOVIL: R = R { x: 336.0, y: 41.0, w: 114.0, h: 26.0 };
const B_OTRO: R = R { x: 322.0, y: 41.0, w: 128.0, h: 26.0 };
const M_ANCHO: f32 = 178.0;
const M_FILA: f32 = 26.0;

pub(super) const ALTO: f32 = AR_Y + AR_ALTO + 8.0;

pub(super) fn leer_archivos(v: &Valor) -> Vec<Archivo> {
    let leer = |clave: &str, movil: bool| -> Vec<Archivo> {
        v.get(clave).lista().iter().map(|f| Archivo {
            nombre: f.get("name").texto().to_string(), tam: f.get("size").num().unwrap_or(0.0), fecha: f.get("mtime").num().unwrap_or(0.0),
            info: f.get("mediaInfo").texto().to_string(), movil,
        }).filter(|f| !f.nombre.is_empty()).collect()
    };
    let mut del_movil = leer("receivedFiles", true);
    del_movil.sort_by(|a, b| b.fecha.total_cmp(&a.fecha));
    del_movil.truncate(20);
    del_movil.extend(leer("shelfFiles", false));
    del_movil
}

pub(super) fn leer_movil(v: &Valor) -> Movil {
    Movil {
        nombres: v.get("devices").lista().iter().map(|d| d.get("name").texto().to_string()).collect(),
        conectados: v.get("connected").num().unwrap_or(0.0) as usize,
        lan: v.get("lanEnabled").bool_o(false),
        codigo: v.get("code").texto().to_string(),
        url: v.get("url").texto().to_string(),
    }
}

fn extension(nombre: &str) -> String { nombre.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default() }
pub(super) fn es_foto(nombre: &str) -> bool { ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&extension(nombre).as_str()) }

/// Los mismos colores por tipo que la isla HTML.
fn color_ext(ext: &str) -> Color {
    let (r, g, b) = match ext {
        "pdf" => (0xff, 0x7a, 0x7a), "doc" | "docx" => (0x7a, 0xa7, 0xff), "xls" | "xlsx" => (0x4f, 0xd1, 0x8b), "ppt" | "pptx" => (0xff, 0xaa, 0x5c),
        "zip" | "rar" => (0xc9, 0xa2, 0xff), "mp3" | "wav" => (0xff, 0x8a, 0xd8), "mp4" | "mov" => (0xff, 0xd2, 0x5c), "txt" => (0xd7, 0xdb, 0xe0),
        "exe" => (0x9a, 0xa3, 0xab), _ => (0x3d, 0xdc, 0x97),
    };
    Color::rgb(r, g, b)
}

pub(super) fn tam_str(b: f64) -> String {
    if b < 1024.0 { format!("{b:.0} B") } else if b < 1048576.0 { format!("{:.0} KB", b / 1024.0) }
    else if b < 1073741824.0 { format!("{:.1} MB", b / 1048576.0) } else { format!("{:.1} GB", b / 1073741824.0) }
}

pub(super) fn clave_mini(f: &Archivo) -> String { format!("mini:{}:{}:{}", if f.movil { "r" } else { "s" }, f.nombre, f.fecha as i64) }

fn casilla(k: usize, desp: f32) -> R {
    R { x: 14.0 + (k % COLS) as f32 * (LADO + 6.0), y: AR_Y + (k / COLS) as f32 * AR_PASO - desp, w: LADO, h: CASILLA }
}
fn aspa(r: R) -> R { R { x: r.x + r.w - 23.0, y: r.y + 4.0, w: 19.0, h: 19.0 } }
fn en_lista(y: f32) -> bool { (AR_Y..=AR_Y + AR_ALTO).contains(&y) }
pub(super) fn tope(n: usize) -> f32 { (n.div_ceil(COLS) as f32 * AR_PASO - 6.0 - AR_ALTO).max(0.0) }

/// Menú del clic derecho: (orden para el servidor, rótulo).
fn opciones(f: &Archivo) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("open", "Abrir")];
    if es_foto(&f.nombre) { v.push(("copyimage", "Copiar imagen")); }
    v.extend([("copyfile", "Copiar archivo"), ("copypath", "Copiar ruta"), ("reveal", "Mostrar en la carpeta")]);
    if f.movil { v.push(("toshelf", "Guardar en el Estante")); }
    v.push(("delete", if f.movil { "Borrar" } else { "Quitar del Estante" }));
    v
}

/// Dónde cae el menú para que quepa entero en el panel.
fn caja_menu(x: f32, y: f32, n: usize) -> R {
    let h = n as f32 * M_FILA + 10.0;
    R { x: x.min(W_ABIERTO - M_ANCHO - 8.0).max(8.0), y: y.min(ALTO - h - 6.0).max(6.0), w: M_ANCHO, h }
}

/// Estado de estas dos pestañas dentro de la ventana.
#[derive(Default)]
pub(super) struct EstadoArchivos {
    pub encima: bool,                         // hay archivos arrastrándose sobre la isla
    menu: Option<(Archivo, f32, f32)>,
    agarre: Option<(Archivo, f32, f32)>,      // botón pulsado sobre un archivo: si se mueve, se arrastra
    ultimo: Option<(String, Instant)>,        // para el doble clic
    destello: Option<(Archivo, &'static str, Instant)>,
    pendiente: Option<(Archivo, &'static str)>,
    pub vincular: bool,                       // «Vincular otro móvil»
    moviles: Option<usize>,
}

impl EstadoArchivos {
    pub fn destella(&self) -> bool { self.destello.as_ref().map_or(false, |d| d.2.elapsed() < Duration::from_millis(1500)) }
    pub fn limpiar(&mut self) { self.menu = None; self.agarre = None; self.ultimo = None; self.destello = None; self.vincular = false; }
    /// Al vincularse un teléfono nuevo se quita el código y se ve lo que mande.
    pub fn mirar_moviles(&mut self, n: usize) {
        if self.moviles.map_or(false, |a| n > a) { self.vincular = false; }
        self.moviles = Some(n);
    }
}

fn boton(l: &Lienzo, d: &Datos, e: Esc, r: R, t: &str, encima: bool) {
    l.caja(e.r(r), 9.0 * e.s, d.texto.alfa(if encima { 0.15 } else { 0.08 }));
    l.texto_con(&d.fuente, t, e.r(r), 11.5 * e.s, 500, d.texto, Alinear::Centro);
}

/// ¿La pestaña del móvil enseña el código en vez de los archivos?
pub(super) fn enseña_codigo(d: &Datos, ea: &EstadoArchivos) -> bool { d.movil.nombres.is_empty() || ea.vincular }

fn visibles<'a>(d: &'a Datos, solo_movil: bool) -> Vec<&'a Archivo> { d.archivos.iter().filter(|f| f.movil || !solo_movil).collect() }

pub(super) fn pintar(l: &Lienzo, d: &Datos, ea: &EstadoArchivos, movil: bool, e: Esc, rb: Option<(f32, f32)>, desp: f32, entra: f32) {
    let (fuente, s, texto, apagado, acento) = (d.fuente.as_str(), e.s, d.texto, d.apagado, d.acento);
    let sobre = |r: R| ea.menu.is_none() && rb.map_or(false, |(x, y)| r.contiene(x, y));
    if movil && enseña_codigo(d, ea) { return pintar_codigo(l, d, ea, e, rb); }
    let titulo = if movil { "Del móvil" } else { "Estante" };
    l.texto_con(fuente, titulo, rect(e.x(18.0), e.y(43.0), e.l(90.0), e.l(22.0)), 14.0 * s, 700, texto, Alinear::Izq);
    let x0 = 18.0 + l.medir_con(fuente, titulo, 14.0 * s, 700) / s + 10.0;
    let sub = if movil { format!("{}{}", d.movil.nombres.join(", "), if d.movil.conectados > 0 { " · conectado" } else { "" }) } else { "Arrástralo fuera para usarlo".to_string() };
    let fin = if movil { B_OTRO.x } else { B_CAPTURA.x } - 8.0;
    l.texto_con(fuente, &sub, rect(e.x(x0), e.y(44.0), e.l(fin - x0), e.l(22.0)), 11.0 * s, 400, apagado, Alinear::Izq);
    if movil { boton(l, d, e, B_OTRO, "Vincular otro móvil", sobre(B_OTRO)); }
    else { boton(l, d, e, B_CAPTURA, "Captura", sobre(B_CAPTURA)); boton(l, d, e, B_MOVIL, "Enviar al móvil", sobre(B_MOVIL)); }

    let vis = visibles(d, movil);
    let zona = R { x: 14.0, y: AR_Y, w: 436.0, h: AR_ALTO };
    if vis.is_empty() || (ea.encima && !movil) {
        let c = if ea.encima { acento } else { texto.alfa(0.20) };
        if ea.encima { l.caja(e.r(zona), 18.0 * s, acento.alfa(0.10)); }
        l.borde(e.r(zona), 18.0 * s, c, 1.5 * s);
        let (t, b) = if ea.encima { ("Suéltalo aquí", "Se guarda una copia en el Estante") }
            else if movil { ("Aún no has enviado nada", "En el móvil: pestaña Archivos → Enviar al PC") }
            else { ("Suelta archivos aquí", "Lo que mandes desde el móvil también aparece aquí") };
        l.simbolo('\u{E896}', rect(e.x(W_ABIERTO / 2.0 - 15.0), e.y(AR_Y + 68.0), e.l(30.0), e.l(30.0)), 24.0 * s, if ea.encima { acento } else { texto.alfa(0.6) });
        l.texto_con(fuente, t, rect(e.x(14.0), e.y(AR_Y + 106.0), e.l(436.0), e.l(20.0)), 13.0 * s, 700, texto, Alinear::Centro);
        l.texto_con(fuente, b, rect(e.x(14.0), e.y(AR_Y + 127.0), e.l(436.0), e.l(18.0)), 11.0 * s, 400, apagado, Alinear::Centro);
        return;
    }
    l.recortar(rect(e.x(10.0), e.y(AR_Y), e.l(444.0), e.l(AR_ALTO)));
    let primera = (desp / AR_PASO).max(0.0) as usize * COLS;
    for (k, f) in vis.iter().enumerate().skip(primera).take(COLS * 4) {
        let q = (entra * 1.6 - (k - primera) as f32 * 0.05).clamp(0.0, 1.0);
        let r0 = casilla(k, desp);
        let r = R { y: r0.y + 8.0 * (1.0 - q), ..r0 };
        let encima = sobre(r0) && rb.map_or(false, |p| en_lista(p.1));
        let elegido = ea.menu.as_ref().map_or(false, |m| m.0 == **f);
        l.caja(e.r(r), 12.0 * s, texto.alfa(if encima || elegido { 0.13 } else { 0.06 } * q));
        let ext = extension(&f.nombre);
        let pie = if f.movil && !movil { "Del móvil".to_string() } else { f.info.clone() };
        let con_pie = !pie.is_empty();
        // las fotos enteras y sin deformar; lo demás, una hoja con su extensión
        let hueco = R { x: r.x + 8.0, y: r.y + 7.0, w: r.w - 16.0, h: if con_pie { 33.0 } else { 38.0 } };
        if let Some(b) = es_foto(&f.nombre).then(|| l.imagen_guardada(&format!("icono:{}", clave_mini(f)))).flatten() {
            let t = unsafe { b.GetSize() };
            let kk = (hueco.w / t.width.max(1.0)).min(hueco.h / t.height.max(1.0));
            let (w, h) = (t.width * kk, t.height * kk);
            l.imagen(&b, e.r(R { x: hueco.x + (hueco.w - w) / 2.0, y: hueco.y + (hueco.h - h) / 2.0, w, h }), q);
        } else {
            let hoja = R { x: r.x + r.w / 2.0 - 15.0, y: hueco.y + 1.0, w: 30.0, h: hueco.h - 2.0 };
            l.caja(e.r(hoja), 6.0 * s, color_ext(&ext).alfa(q));
            if ext.is_empty() { l.simbolo('\u{E7C3}', e.r(hoja), 14.0 * s, Color::rgb(0x06, 0x24, 0x17).alfa(q)); }
            l.texto_con(fuente, &ext.chars().take(4).collect::<String>().to_uppercase(), e.r(hoja), 9.0 * s, 700, Color::rgb(0x06, 0x24, 0x17).alfa(q), Alinear::Centro);
        }
        l.texto_con(fuente, &f.nombre, rect(e.x(r.x + 6.0), e.y(r.y + if con_pie { 42.0 } else { 48.0 }), e.l(r.w - 12.0), e.l(14.0)), 11.0 * s, 500, texto.alfa(q), Alinear::Centro);
        l.texto_con(fuente, &tam_str(f.tam), rect(e.x(r.x + 6.0), e.y(r.y + if con_pie { 57.0 } else { 65.0 }), e.l(r.w - 12.0), e.l(12.0)), 9.5 * s, 400, apagado.alfa(q), Alinear::Centro);
        if !pie.is_empty() { l.texto_con(fuente, &pie, rect(e.x(r.x + 6.0), e.y(r.y + 70.0), e.l(r.w - 12.0), e.l(11.0)), 9.0 * s, 500, acento.alfa(q), Alinear::Centro); }
        if encima {
            let a = aspa(r);
            l.caja(e.r(a), 9.5 * s, Color::rgb(0, 0, 0).alfa(0.68));
            l.simbolo('\u{E711}', e.r(a), 8.5 * s, Color::rgb(255, 255, 255));
        }
        if let Some((_, t, _)) = ea.destello.as_ref().filter(|x| x.0 == **f && ea.destella()) {
            l.caja(e.r(r), 12.0 * s, d.tema.mezcla(acento, 0.14).alfa(0.97));
            l.texto_con(fuente, t, e.r(r), 10.5 * s, 650, acento, Alinear::Centro);
        }
    }
    l.fin_recorte();
    pulgar(l, e, texto, AR_Y, AR_ALTO, tope(vis.len()), desp);

    if let Some((f, x, y)) = &ea.menu {
        let ops = opciones(f);
        let m = caja_menu(*x, *y, ops.len());
        l.caja(e.r(R { x: m.x - 1.0, y: m.y + 2.0, w: m.w + 2.0, h: m.h + 2.0 }), 13.0 * s, Color::rgb(0, 0, 0).alfa(0.35));
        l.caja(e.r(m), 12.0 * s, d.tema.mezcla(texto, 0.12).alfa(1.0));
        l.borde(e.r(m), 12.0 * s, texto.alfa(0.12), 1.0);
        for (k, (que, t)) in ops.iter().enumerate() {
            let fila = R { x: m.x + 5.0, y: m.y + 5.0 + k as f32 * M_FILA, w: m.w - 10.0, h: M_FILA };
            if rb.map_or(false, |(x, y)| fila.contiene(x, y)) { l.caja(e.r(fila), 8.0 * s, texto.alfa(0.10)); }
            let c = if *que == "delete" { Color::rgb(0xff, 0x7b, 0x7b) } else { texto };
            l.texto_con(fuente, t, rect(e.x(fila.x + 10.0), e.y(fila.y), e.l(fila.w - 16.0), e.l(M_FILA)), 12.5 * s, 400, c, Alinear::Izq);
        }
    }
}

/// Vincular: el código QR a la izquierda y el de seis cifras a la derecha.
fn pintar_codigo(l: &Lienzo, d: &Datos, ea: &EstadoArchivos, e: Esc, rb: Option<(f32, f32)>) {
    let (fuente, s, texto, apagado) = (d.fuente.as_str(), e.s, d.texto, d.apagado);
    let m = &d.movil;
    let qr = R { x: 22.0, y: 72.0, w: 172.0, h: 172.0 };
    l.caja(e.r(qr), 14.0 * s, Color::rgb(255, 255, 255).alfa(if m.lan { 1.0 } else { 0.08 }));
    if m.lan {
        match l.imagen_guardada(&format!("icono:qr:{}", m.url)) {
            Some(b) => l.imagen(&b, e.r(R { x: qr.x + 6.0, y: qr.y + 6.0, w: qr.w - 12.0, h: qr.h - 12.0 }), 1.0),
            None => l.texto_con(fuente, "Preparando el código…", e.r(qr), 11.0 * s, 400, Color::rgb(0x55, 0x55, 0x55), Alinear::Centro),
        }
    } else { l.simbolo('\u{E701}', e.r(qr), 34.0 * s, texto.alfa(0.35)); }
    let (x, an) = (212.0, 238.0);
    let fila = |t: &str, y: f32, tam: f32, peso: u32, c: Color| l.texto_con(fuente, t, rect(e.x(x), e.y(y), e.l(an), e.l(tam * 1.5)), tam * s, peso, c, Alinear::Izq);
    fila("Controla este PC", 74.0, 14.0, 700, texto);
    fila("desde el móvil", 92.0, 14.0, 700, texto);
    if m.lan {
        fila("Con la misma Wi-Fi, escanea el código", 118.0, 11.0, 400, apagado);
        fila("o abre la dirección y escribe:", 133.0, 11.0, 400, apagado);
        let c = &m.codigo;
        let c = if c.len() == 6 && c.is_ascii() { format!("{} {}", &c[..3], &c[3..]) } else { c.clone() };
        fila(&c, 154.0, 26.0, 700, texto);
        fila(m.url.split('#').next().unwrap_or(""), 198.0, 11.0, 400, apagado);
    } else {
        fila("El acceso por Wi-Fi está desactivado.", 118.0, 11.0, 400, apagado);
        fila("Actívalo en Ajustes, en Móvil.", 133.0, 11.0, 400, apagado);
        boton(l, d, e, B_AJUSTES, "Abrir Ajustes", rb.map_or(false, |(x, y)| B_AJUSTES.contiene(x, y)));
    }
    let quien = if m.nombres.is_empty() { "Ningún móvil vinculado todavía".to_string() } else { format!("Vinculados: {}", m.nombres.join(", ")) };
    fila(&quien, 222.0, 11.0, 500, texto.alfa(0.8));
    if ea.vincular && !m.nombres.is_empty() { boton(l, d, e, B_VOLVER, "Volver a los archivos", rb.map_or(false, |(x, y)| B_VOLVER.contiene(x, y))); }
}
const B_AJUSTES: R = R { x: 212.0, y: 160.0, w: 110.0, h: 28.0 };
const B_VOLVER: R = R { x: 22.0, y: 260.0, w: 150.0, h: 28.0 };

impl Isla {
    fn archivo_en(&self, x: f32, y: f32) -> Option<(Archivo, R)> {
        if !en_lista(y) { return None; }
        let desp = self.desp.valor();
        visibles(&self.datos, self.pestana == "phone").into_iter().enumerate()
            .map(|(k, f)| (f, casilla(k, desp))).find(|(_, r)| r.contiene(x, y)).map(|(f, r)| (f.clone(), r))
    }

    fn ruta_de(&self, f: &Archivo) -> String { format!("{}\\{}", if f.movil { &self.datos.carpeta_movil } else { &self.datos.carpeta_estante }, f.nombre) }

    fn en_codigo(&self) -> bool { self.pestana == "phone" && enseña_codigo(&self.datos, &self.arch) }

    fn quitar_archivo(&mut self, f: &Archivo) {
        accion(&format!("DELETE /api/files/{}/{}", if f.movil { "received" } else { "shelf" }, codificar_url(&f.nombre)));
        self.datos.archivos.retain(|x| x != f);
        let t = self.tope();
        if self.desp.objetivo() > t { self.desp.ir_a(t); }
    }

    pub(super) fn abrir_archivo(&self, f: &Archivo) {
        accion(&format!("{{\"a\":\"openfile\",\"area\":\"{}\",\"name\":\"{}\"}}", if f.movil { "received" } else { "shelf" }, escapar_json(&f.nombre)));
    }

    pub(super) fn pulsar_archivos(&mut self, x: f32, y: f32) {
        if self.arch.menu.is_some() || self.en_codigo() { return; }
        self.arch.agarre = self.archivo_en(x, y).filter(|(_, r)| !aspa(*r).contiene(x, y)).map(|(f, _)| (f, x, y));
    }

    /// Con el botón pulsado y moviéndose, el archivo sale de la isla.
    pub(super) fn mover_archivos(&mut self, h: HWND, x: f32, y: f32) {
        if let Some((f, x0, y0)) = &self.arch.agarre {
            if (x - x0).hypot(y - y0) > 5.0 {
                let ruta = self.ruta_de(f);
                self.arch.agarre = None;
                self.arch.ultimo = None;
                crate::soltar::pedir_sacar(h, ruta);
            }
        }
    }

    pub(super) fn clic_archivos(&mut self, h: HWND, x: f32, y: f32) {
        self.arch.agarre = None;
        if let Some((f, mx, my)) = self.arch.menu.take() {
            let ops = opciones(&f);
            let m = caja_menu(mx, my, ops.len());
            if !m.contiene(x, y) { return; }
            let k = ((y - m.y - 5.0) / M_FILA).max(0.0) as usize;
            let Some((que, _)) = ops.get(k.min(ops.len() - 1)) else { return };
            match *que {
                "open" => self.abrir_archivo(&f),
                "delete" => self.quitar_archivo(&f),
                q => {
                    let hecho = match q { "copyimage" => "Imagen copiada", "copyfile" => "Archivo copiado", "copypath" => "Ruta copiada", "toshelf" => "En el Estante", _ => "" };
                    accion(&format!("{{\"a\":\"fileaction\",\"area\":\"{}\",\"name\":\"{}\",\"how\":\"{q}\"}}", if f.movil { "received" } else { "shelf" }, escapar_json(&f.nombre)));
                    self.arch.pendiente = Some((f, hecho));
                }
            }
            return;
        }
        if self.en_codigo() {
            if !self.datos.movil.lan && B_AJUSTES.contiene(x, y) { pedir_abrir_tab("settings"); self.cerrar(h); }
            else if !self.datos.movil.nombres.is_empty() && B_VOLVER.contiene(x, y) { self.arch.vincular = false; }
            return;
        }
        if self.pestana == "phone" { if B_OTRO.contiene(x, y) { self.arch.vincular = true; pedir_qr(); return; } }
        else if B_CAPTURA.contiene(x, y) { return accion("{\"a\":\"screenshot_shelf\"}"); }
        else if B_MOVIL.contiene(x, y) { return self.poner_pestana("phone"); }
        let Some((f, r)) = self.archivo_en(x, y) else { return };
        if aspa(r).contiene(x, y) { return self.quitar_archivo(&f); }
        let clave = clave_mini(&f);
        if self.arch.ultimo.take().map_or(false, |(c, t)| c == clave && t.elapsed() < Duration::from_millis(500)) { self.abrir_archivo(&f); }
        else { self.arch.ultimo = Some((clave, Instant::now())); }
    }

    pub(super) fn clic_derecho_archivos(&mut self, x: f32, y: f32) {
        self.arch.menu = if self.en_codigo() { None } else { self.archivo_en(x, y).map(|(f, _)| (f, x, y)) };
    }

    /// El servidor contesta a lo pedido en el menú: se dice en el propio archivo.
    pub(super) fn respuesta_archivo(&mut self, bien: bool) {
        if let Some((f, t)) = self.arch.pendiente.take() {
            let t = if bien { t } else { "No se pudo" };
            if !t.is_empty() { self.arch.destello = Some((f, t, Instant::now())); }
        }
    }

    /// Archivos sobre la isla (1), se han ido (0) o se han soltado (2).
    pub(super) fn archivos_encima(&mut self, h: HWND, que: usize) {
        self.arch.encima = que == 1;
        if que == 1 {
            self.arch.menu = None;
            if !self.abierto { self.abrir(h); }
            unsafe { let _ = KillTimer(Some(h), TEMPORIZADOR + 3); }
            if self.pestana != "shelf" { self.poner_pestana("shelf"); }
        } else {
            let rutas = crate::soltar::recoger();
            if que == 2 && !rutas.is_empty() {
                accion(&format!("{{\"a\":\"shelfadd\",\"paths\":[{}]}}", rutas.iter().map(|r| format!("\"{}\"", escapar_json(r))).collect::<Vec<_>>().join(",")));
            }
            if !self.raton { unsafe { SetTimer(Some(h), TEMPORIZADOR + 3, if que == 2 { 2500 } else { 500 }, None); } }
        }
        self.actualizar(h);
    }
}

/// Se levanta cuando hay que enseñar el código QR (solo entonces se pide entero el estado).
pub(super) static QUIERE_QR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(super) fn pedir_qr() {
    QUIERE_QR.store(true, std::sync::atomic::Ordering::Relaxed);
    *DESPIERTA.0.lock().unwrap() = true;
    DESPIERTA.1.notify_all();
}

/// La imagen de un `data:image/png;base64,…`.
pub(super) fn datos_de_uri(t: &str) -> Vec<u8> {
    let (mut acum, mut bits, mut v) = (0u32, 0, Vec::new());
    for c in t.split_once(',').map_or(t, |x| x.1).bytes() {
        let n = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => continue };
        acum = acum << 6 | n as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; v.push((acum >> bits) as u8); }
    }
    v
}

/// Giro que apunta el móvil en la foto (EXIF, etiqueta 0x0112): de 1 a 8; 1 = tal cual.
pub(super) fn giro_exif(b: &[u8]) -> u16 {
    fn lee(b: &[u8]) -> Option<u16> {
        if b.get(..2)? != [0xFF, 0xD8] { return None; }
        let mut p = 2;
        loop {
            if *b.get(p)? != 0xFF { return None; }
            let marca = *b.get(p + 1)?;
            if marca == 0xDA { return None; }
            let largo = u16::from_be_bytes([*b.get(p + 2)?, *b.get(p + 3)?]) as usize;
            if marca == 0xE1 && b.get(p + 4..p + 10)? == b"Exif\0\0" {
                let t = b.get(p + 10..)?;
                let le = t.get(..2)? == b"II";
                let u2 = |o: usize| Some(if le { u16::from_le_bytes([*t.get(o)?, *t.get(o + 1)?]) } else { u16::from_be_bytes([*t.get(o)?, *t.get(o + 1)?]) });
                let ini = if le { u2(4)? as usize | (u2(6)? as usize) << 16 } else { (u2(4)? as usize) << 16 | u2(6)? as usize };
                for k in 0..u2(ini)? as usize {
                    let o = ini + 2 + k * 12;
                    if u2(o)? == 0x0112 { return u2(o + 8); }
                }
                return None;
            }
            p += 2 + largo;
        }
    }
    lee(b).filter(|g| (1..=8).contains(g)).unwrap_or(1)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    #[test]
    fn cuadricula_y_menu() {
        assert_eq!(tope(10), 0.0);
        assert!(tope(16) > 0.0);
        assert!(casilla(4, 0.0).x + LADO <= 450.1);
        assert_eq!(casilla(5, 0.0).y, AR_Y + AR_PASO);
        // el menú más largo cabe siempre, se abra donde se abra
        let f = Archivo { nombre: "a.JPG".into(), movil: true, ..Default::default() };
        let n = opciones(&f).len();
        assert_eq!(n, 7);
        for (x, y) in [(0.0, 0.0), (460.0, 310.0), (230.0, 200.0)] {
            let m = caja_menu(x, y, n);
            assert!(m.x >= 0.0 && m.x + m.w <= W_ABIERTO && m.y >= 0.0 && m.y + m.h <= ALTO);
        }
    }
    #[test]
    fn lo_del_movil_va_primero_y_lo_nuevo_antes() {
        let v = json::leer(r#"{"receivedFiles":[{"name":"a.jpg","size":10,"mtime":1},{"name":"b.jpg","size":2048,"mtime":9}],"shelfFiles":[{"name":"c.pdf","size":3145728,"mtime":5,"mediaInfo":"3 págs."}]}"#);
        let f = leer_archivos(&v);
        assert_eq!(f.iter().map(|x| x.nombre.as_str()).collect::<Vec<_>>(), ["b.jpg", "a.jpg", "c.pdf"]);
        assert_eq!((tam_str(f[0].tam), tam_str(f[2].tam)), ("2 KB".into(), "3.0 MB".into()));
    }
    #[test]
    fn exif_y_base64() {
        assert_eq!(datos_de_uri("data:image/png;base64,TmVnYQ=="), b"Nega");
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 34];
        j.extend(b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
        assert_eq!(giro_exif(&j), 6);
        assert_eq!(giro_exif(&j[..20]), 1);
        assert_eq!(giro_exif(b"\x89PNG"), 1);
    }
}

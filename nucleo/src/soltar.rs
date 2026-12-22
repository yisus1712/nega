//! Arrastrar y soltar archivos con Windows (OLE): lo que se suelta sobre la isla va al Estante y lo
//! que hay en el Estante se puede arrastrar fuera, a cualquier app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::core::{implement, Ref, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Aviso a la ventana: `wparam` 1 = archivos encima, 0 = se han ido, 2 = soltados (ver `recoger`).
pub const WM_APP_ARCHIVOS: u32 = WM_APP + 23;
/// Petición de la propia ventana para empezar a arrastrar fuera `SACAR`.
pub const WM_APP_SACAR: u32 = WM_APP + 24;

static SOLTADOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SACAR: Mutex<String> = Mutex::new(String::new());
/// Mientras se arrastra algo nuestro: si cae otra vez en la isla no se duplica.
static PROPIO: AtomicBool = AtomicBool::new(false);

pub fn recoger() -> Vec<String> { std::mem::take(&mut *SOLTADOS.lock().unwrap()) }

fn formato() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn rutas(datos: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut medio) = datos.GetData(&formato()) else { return Vec::new() };
        let caida = HDROP(medio.u.hGlobal.0);
        let n = DragQueryFileW(caida, u32::MAX, None);
        let mut v = Vec::new();
        for k in 0..n.min(100) {
            let mut buf = vec![0u16; DragQueryFileW(caida, k, None) as usize + 1];
            let largo = DragQueryFileW(caida, k, Some(&mut buf)) as usize;
            if largo > 0 { v.push(String::from_utf16_lossy(&buf[..largo])); }
        }
        ReleaseStgMedium(&mut medio);
        v
    }
}

#[implement(IDropTarget)]
struct Destino { ventana: isize, vale: AtomicBool }

impl Destino_Impl {
    fn avisa(&self, que: usize) {
        unsafe { let _ = PostMessageW(Some(HWND(self.ventana as *mut _)), WM_APP_ARCHIVOS, WPARAM(que), LPARAM(0)); }
    }
    fn efecto(&self, e: *mut DROPEFFECT) {
        if !e.is_null() { unsafe { *e = if self.vale.load(Ordering::Relaxed) { DROPEFFECT_COPY } else { DROPEFFECT_NONE }; } }
    }
}

impl IDropTarget_Impl for Destino_Impl {
    fn DragEnter(&self, datos: Ref<'_, IDataObject>, _t: MODIFIERKEYS_FLAGS, _p: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        let hay = datos.as_ref().map_or(false, |d| unsafe { d.QueryGetData(&formato()) } == S_OK);
        self.vale.store(hay && !PROPIO.load(Ordering::Relaxed), Ordering::Relaxed);
        self.efecto(e);
        if self.vale.load(Ordering::Relaxed) { self.avisa(1); }
        Ok(())
    }
    fn DragOver(&self, _t: MODIFIERKEYS_FLAGS, _p: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> { self.efecto(e); Ok(()) }
    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.vale.swap(false, Ordering::Relaxed) { self.avisa(0); }
        Ok(())
    }
    fn Drop(&self, datos: Ref<'_, IDataObject>, _t: MODIFIERKEYS_FLAGS, _p: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.efecto(e);
        if self.vale.swap(false, Ordering::Relaxed) {
            if let Some(d) = datos.as_ref() { SOLTADOS.lock().unwrap().extend(rutas(d)); }
            self.avisa(2);
        }
        Ok(())
    }
}

/// La ventana acepta archivos. Se llama una vez, en su hilo.
pub fn aceptar(h: HWND) {
    unsafe {
        let _ = OleInitialize(None);
        let d: IDropTarget = Destino { ventana: h.0 as isize, vale: AtomicBool::new(false) }.into();
        if let Err(e) = RegisterDragDrop(h, &d) { eprintln!("isla: no acepta archivos ({e})"); }
    }
}

/// Deja anotado qué archivo sacar; la ventana lo arrastra al recibir `WM_APP_SACAR`, ya sin nada prestado.
pub fn pedir_sacar(h: HWND, ruta: String) {
    *SACAR.lock().unwrap() = ruta;
    unsafe { let _ = PostMessageW(Some(h), WM_APP_SACAR, WPARAM(0), LPARAM(0)); }
}

/// Arrastra el archivo pedido. Vuelve cuando se suelta. Solo copia: el original no se mueve nunca.
pub fn sacar(h: HWND) {
    let ruta = std::mem::take(&mut *SACAR.lock().unwrap());
    if ruta.is_empty() { return; }
    if let Some(datos) = datos_de(&ruta) {
        PROPIO.store(true, Ordering::Relaxed);
        unsafe { let _ = SHDoDragDrop(Some(h), &datos, None, DROPEFFECT_COPY); }
        PROPIO.store(false, Ordering::Relaxed);
    }
}

/// El archivo tal y como lo entrega el Explorador al arrastrarlo.
fn datos_de(ruta: &str) -> Option<IDataObject> {
    unsafe {
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(ruta), None, &mut id, 0, None).is_err() { return None; }
        let ids = [id as *const _];
        let d = SHCreateShellItemArrayFromIDLists(&ids).and_then(|l| l.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)).ok();
        CoTaskMemFree(Some(id as *const _));
        d
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// Lo que sale de `datos_de` (lo mismo que da el Explorador) entra por el destino de la isla con su ruta entera.
    #[test]
    fn soltar_un_archivo_de_verdad() {
        unsafe { let _ = OleInitialize(None); }
        let ruta = std::env::temp_dir().join("nega soltar ñ.txt");
        std::fs::write(&ruta, "x").unwrap();
        let datos = datos_de(ruta.to_str().unwrap()).expect("datos del archivo");
        let d: IDropTarget = Destino { ventana: 0, vale: AtomicBool::new(false) }.into();
        let mut e = DROPEFFECT_NONE;
        unsafe {
            d.DragEnter(&datos, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut e).unwrap();
            assert_eq!(e, DROPEFFECT_COPY);
            d.Drop(&datos, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut e).unwrap();
        }
        let v = recoger();
        assert_eq!(v.len(), 1);
        assert!(v[0].ends_with("nega soltar ñ.txt"), "{v:?}");
        // lo que se arrastra desde la propia isla no vuelve a entrar
        PROPIO.store(true, Ordering::Relaxed);
        unsafe { d.DragEnter(&datos, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut e).unwrap(); }
        PROPIO.store(false, Ordering::Relaxed);
        assert_eq!(e, DROPEFFECT_NONE);
        let _ = std::fs::remove_file(&ruta);
    }
}

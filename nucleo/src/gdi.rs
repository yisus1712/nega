//! Dibujo de texto compartido por las ventanas nativas (panel, ajustes, dock).
//!
//! Antes cada archivo tenía su propia copia de `texto()` y creaba y destruía una fuente GDI en
//! cada llamada, o sea decenas de fuentes por repintado. Aquí las fuentes se crean una vez por
//! (alto, peso) y se reutilizan mientras vive el proceso.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::win;

pub type HDC = isize;
pub type HGDIOBJ = isize;
pub type COLORREF = u32;

const TRANSPARENT: i32 = 1;
const DEFAULT_CHARSET: u32 = 1;
const FF_DONTCARE: u32 = 0;
const CLEARTYPE_QUALITY: u32 = 5;

#[link(name = "gdi32")]
extern "system" {
    fn CreateFontW(alto: i32, ancho: i32, escap: i32, orient: i32, peso: i32, cursiva: u32,
        subrayado: u32, tachado: u32, charset: u32, precision: u32, clip: u32, calidad: u32,
        familia: u32, nombre: *const u16) -> HGDIOBJ;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn SetBkMode(hdc: HDC, modo: i32) -> i32;
    fn SetTextColor(hdc: HDC, c: COLORREF) -> COLORREF;
}
#[link(name = "user32")]
extern "system" {
    fn DrawTextW(hdc: HDC, texto: *const u16, largo: i32, r: *mut win::RECT, flags: u32) -> i32;
}

thread_local! {
    static FUENTES: RefCell<HashMap<(i32, i32), HGDIOBJ>> = RefCell::new(HashMap::new());
}

fn fuente(alto: i32, peso: i32) -> HGDIOBJ {
    FUENTES.with(|f| {
        *f.borrow_mut().entry((alto, peso)).or_insert_with(|| unsafe {
            CreateFontW(alto, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY,
                FF_DONTCARE, win::ancho("Segoe UI").as_ptr())
        })
    })
}

pub fn texto(hdc: HDC, s: &str, r: win::RECT, alto: i32, peso: i32, color: COLORREF, flags: u32) {
    unsafe {
        let t = win::ancho(s);
        let vieja = SelectObject(hdc, fuente(alto, peso));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut rr = r;
        DrawTextW(hdc, t.as_ptr(), -1, &mut rr, flags);
        SelectObject(hdc, vieja);
    }
}

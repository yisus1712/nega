//! La tecla Windows (y Ctrl+Esc) abre el menú de Nega en vez del de Windows.
//!
//! No se bloquea la tecla: justo antes de que suba se manda una tecla que no existe, y con eso Windows
//! entiende que era una combinación y no abre su menú (lo que se manda desde el enganche llega antes
//! que la tecla que se está atendiendo; mandarla al bajar no servía). Así siguen intactos Win+L, Win+E,
//! Win+Mayús+S…, y si Nega se cierra o se cae el enganche se va con ella y vuelve el menú original.
//! Con una ventana de administrador delante Windows no deja ver el teclado: ahí sale el suyo.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const NADIE: u16 = 0xE8;          // código sin asignar: ninguna app hace nada con él
const MIA: usize = 0x4E45_4741;   // «NEGA»: marca de las teclas que manda este módulo

static HILO: AtomicU32 = AtomicU32::new(0);
static PUESTA: AtomicBool = AtomicBool::new(false);
static TECLAS: std::sync::Mutex<Teclas> = std::sync::Mutex::new(Teclas { abajo: 0, sola: false, esc: false });

/// Qué hacer con una pulsación.
#[derive(PartialEq, Debug, Clone, Copy)]
enum Que { Nada, Abrir, Comer, ComerYAbrir }

struct Teclas { abajo: u32, sola: bool, esc: bool }
impl Teclas {
    /// `fisica` = la tecla ya estaba pulsada antes de este aviso (distingue la repetición de una
    /// pulsación nueva: tras Win+L la subida se la queda la pantalla de bloqueo y aquí no llega).
    fn mira(&mut self, vk: u32, baja: bool, fisica: bool, ctrl: bool, otros: bool) -> Que {
        const ESC: u32 = VK_ESCAPE.0 as u32;
        if vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32 {
            if baja {
                if self.abajo == vk && fisica { return Que::Nada; }
                // con Ctrl, Alt o Mayús ya pulsadas es un atajo, y las dos teclas Windows a la vez también
                self.sola = !ctrl && !otros && (self.abajo == 0 || self.abajo == vk);
                self.abajo = vk;
                return Que::Nada;
            }
            let abre = self.abajo == vk && self.sola;
            self.abajo = 0;
            self.sola = false;
            return if abre { Que::Abrir } else { Que::Nada };
        }
        if vk == ESC {
            if !baja { return if std::mem::take(&mut self.esc) { Que::Comer } else { Que::Nada }; }
            if self.esc { return Que::Comer; }
            if ctrl && !otros && self.abajo == 0 { self.esc = true; return Que::ComerYAbrir; }
        }
        if baja { self.sola = false; }
        Que::Nada
    }
}

fn pulsada(k: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0 } }

pub fn mandar_nadie() {
    let una = |f: KEYBD_EVENT_FLAGS| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(NADIE), wScan: 0, dwFlags: f, time: 0, dwExtraInfo: MIA } } };
    unsafe { SendInput(&[una(KEYBD_EVENT_FLAGS(0)), una(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32); }
}

/// Electron sabe dónde va el menú y tiene el de reserva. Desde otro hilo: aquí no se puede esperar.
fn abrir() {
    std::thread::spawn(|| {
        use std::io::Write;
        let mut o = std::io::stdout();
        let _ = writeln!(o, "barra inicio");
        let _ = o.flush();
    });
}

unsafe extern "system" fn gancho(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != MIA {
            let baja = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let fisica = pulsada(VIRTUAL_KEY(k.vkCode as u16));
            let que = match TECLAS.try_lock() {
                Ok(mut t) => {
                    // una subida perdida no puede dejar Ctrl+Esc fuera de juego
                    if t.abajo != 0 && k.vkCode != t.abajo && !pulsada(VIRTUAL_KEY(t.abajo as u16)) { t.abajo = 0; t.sola = false; }
                    t.mira(k.vkCode, baja, fisica, pulsada(VK_CONTROL), pulsada(VK_MENU) || pulsada(VK_SHIFT))
                }
                Err(_) => Que::Nada,
            };
            match que {
                Que::Nada => {}
                Que::Abrir => { mandar_nadie(); abrir(); }
                Que::Comer => return LRESULT(1),
                Que::ComerYAbrir => { abrir(); return LRESULT(1); }
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

/// Enciende o apaga el enganche según «Botón de inicio y tecla Windows» de Ajustes.
pub fn poner(menu: &str) {
    // en los bancos de prueba no se toca el teclado de verdad salvo que se pida
    if std::env::var("NEGA_MENU_PRUEBA").map_or(false, |v| v == "1") && std::env::var_os("NEGA_TECLA").is_none() { return; }
    let si = menu != "windows";
    if PUESTA.swap(si, Relaxed) == si { return; }
    if !si {
        let h = HILO.swap(0, Relaxed);
        if h != 0 { unsafe { let _ = PostThreadMessageW(h, WM_QUIT, WPARAM(0), LPARAM(0)); } }
        return;
    }
    std::thread::spawn(|| unsafe {
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, WM_USER, WM_USER, PM_NOREMOVE); // crea la cola antes de dar el id
        HILO.store(GetCurrentThreadId(), Relaxed);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let enganchar = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), Some(GetModuleHandleW(None).unwrap_or_default().into()), 0);
        let Ok(mut hk) = enganchar() else { PUESTA.store(false, Relaxed); HILO.store(0, Relaxed); return };
        // Windows quita sin avisar los enganches que un día tardaron (PC atascado, suspensión): se renueva
        SetTimer(None, 0, 60_000, None);
        while PUESTA.load(Relaxed) && GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_TIMER && !pulsada(VK_LWIN) && !pulsada(VK_RWIN) {
                if let Ok(nuevo) = enganchar() { let _ = UnhookWindowsHookEx(hk); hk = nuevo; }
            }
        }
        let _ = UnhookWindowsHookEx(hk);
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;
    const W: u32 = 0x5B; const WD: u32 = 0x5C; const E: u32 = 0x45; const ESC: u32 = 0x1B;
    fn t() -> Teclas { Teclas { abajo: 0, sola: false, esc: false } }

    #[test]
    fn sola_abre_y_con_otra_no() {
        let mut k = t();
        assert_eq!(k.mira(W, true, false, false, false), Que::Nada);
        for _ in 0..5 { assert_eq!(k.mira(W, true, true, false, false), Que::Nada); } // mantenida
        assert_eq!(k.mira(W, false, true, false, false), Que::Abrir);
        // Win+E
        k.mira(W, true, false, false, false);
        assert_eq!(k.mira(E, true, false, false, false), Que::Nada);
        k.mira(E, false, true, false, false);
        assert_eq!(k.mira(W, false, true, false, false), Que::Nada);
        // la derecha también
        assert_eq!(k.mira(WD, true, false, false, false), Que::Nada);
        assert_eq!(k.mira(WD, false, true, false, false), Que::Abrir);
        // con Ctrl o Alt ya pulsadas es un atajo
        assert_eq!(k.mira(W, true, false, true, false), Que::Nada);
        assert_eq!(k.mira(W, false, true, true, false), Que::Nada);
    }

    #[test]
    fn tras_bloquear_la_siguiente_vale() {
        let mut k = t();
        k.mira(W, true, false, false, false);
        k.mira(0x4C, true, false, false, false); // L: la subida de Win no llega
        assert_eq!(k.mira(W, true, false, false, false), Que::Nada);
        assert_eq!(k.mira(W, false, true, false, false), Que::Abrir);
    }

    #[test]
    fn ctrl_esc() {
        let mut k = t();
        assert_eq!(k.mira(ESC, true, false, true, false), Que::ComerYAbrir);
        assert_eq!(k.mira(ESC, true, false, true, false), Que::Comer);
        assert_eq!(k.mira(ESC, false, false, false, false), Que::Comer);
        assert_eq!(k.mira(ESC, true, false, false, false), Que::Nada);      // Esc a secas
        assert_eq!(k.mira(ESC, false, true, false, false), Que::Nada);
        assert_eq!(k.mira(ESC, true, false, true, true), Que::Nada);        // Ctrl+Mayús+Esc: administrador de tareas
    }
}

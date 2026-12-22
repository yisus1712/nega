//! Proceso único para lo visual de Nega (fase 1 del plan 4.0):
//!   nega-nucleo.exe --ui [--port N]
//!
//! Un solo hilo de ventanas con un único motor Direct2D/DirectComposition (`Motor::del_hilo`):
//! cada pieza (menú de Inicio ahora; isla y barra después) solo añade su ventana y su cadena de
//! intercambio. Así se paga el motor una vez y no un proceso por pieza.
//!
//! Órdenes por stdin, una por línea, con la pieza delante:
//!   menu alternar X Y [W H]   menu mostrar X Y   menu ocultar   menu recargar
//!   isla ocultar   isla mostrar
//!   isla probar Título|Cuerpo|icono   isla forma slim|flotante|muesca|auto
//!   isla vivo temp|mic|obs|act|agente|nada
//!   isla canto Título|Artista|Frase 1|Frase 2   isla canto off   (letra de prueba en la compacta)
//!   isla silenciar              (prueba: lo mismo que el clic en la alarma, manda timer_ack)
//!   proteger 1|0   (que las ventanas no salgan en capturas ni grabaciones)
//!   barra crear [una]   barra quitar   (la barra de tareas, en todos los monitores o en el principal)
//!   medir empezar   medir acabar   (apunta los fotogramas de cada ventana; ver reloj.rs)
//!   cerrar                      (termina todo)
//! Una orden sin pieza conocida va al menú, para seguir entendiendo el protocolo de `--menu-vivo`.
//! Lo que una pieza pide a Electron sale por stdout, también una línea por petición.

use crate::{dock2, isla2, menu2};

/// Reparte una línea a su pieza.
pub fn repartir(linea: &str) {
    let linea = linea.trim();
    if linea.is_empty() { return; }
    let (pieza, resto) = match linea.split_once(char::is_whitespace) {
        Some((a, b)) => (a, b.trim()),
        None => (linea, ""),
    };
    match pieza {
        "menu" => menu2::orden(resto),
        "isla" => isla2::orden(resto),
        "barra" => dock2::orden(resto),
        "medir" => crate::reloj::orden(resto),
        "proteger" => proteger(resto == "1"),
        "cerrar" => menu2::orden("cerrar"),
        _ => menu2::orden(linea),
    }
}

pub fn correr(puerto: u16) -> ! {
    menu2::crear(puerto);
    // isla compacta en Rust: de momento solo si se pide (NEGA_ISLA_RUST=1), mientras se iguala a la HTML
    if std::env::var("NEGA_ISLA_RUST").map(|v| v == "1").unwrap_or(false) { isla2::crear(puerto); }
    dock2::crear(puerto);
    std::thread::spawn(|| {
        use std::io::BufRead;
        // por bytes: una línea con UTF-8 roto no puede apagar la interfaz entera
        for linea in std::io::stdin().lock().split(b'\n') {
            let Ok(t) = linea else { break };
            repartir(String::from_utf8_lossy(&t).trim_end_matches('\r'));
        }
        // Electron se ha ido: no se queda nada huérfano
        menu2::orden("cerrar");
    });
    menu2::bucle()
}

static PROTEGIDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Aplica a una ventana lo elegido en «ocultar en capturas».
pub fn proteger_ventana(h: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let como = if PROTEGIDO.load(std::sync::atomic::Ordering::Relaxed) { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    unsafe { let _ = SetWindowDisplayAffinity(h, como); }
}
fn proteger(si: bool) {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn una(h: HWND, _: LPARAM) -> BOOL {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == std::process::id() { proteger_ventana(h); }
        true.into()
    }
    PROTEGIDO.store(si, std::sync::atomic::Ordering::Relaxed);
    unsafe { let _ = EnumWindows(Some(una), LPARAM(0)); }
}

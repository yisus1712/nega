//! nega-nucleo: estado de la pantalla de Nega, medido desde Rust.
//!
//! Solo lectura. Uso:
//!   nega-nucleo.exe --snapshot                  una medida en JSON y sale
//!   nega-nucleo.exe --watch --hz 20             una línea JSON por muestra hasta Ctrl+C
//!   nega-nucleo.exe --grabar ruta.jsonl --hz 30 --segundos 20
//!
//! Cada muestra apunta: ventana de delante (exe, clase, título, rectángulo), si está a pantalla
//! completa, la barra de Windows (visible, autocultar, barras de otros monitores), las ventanas de
//! Nega y lo que gasta el propio proceso. Sirve para cruzar la grabación con `datos\*.log` por la
//! hora, como pide el método de trabajo.

mod ajustes;
mod bandeja;
mod panel;
mod dock;
mod dock2;
mod estado;
mod gdi;
mod isla;
mod http;
mod menu;
mod menu2;
mod ui;
mod muelle;
mod trazos;
mod json;
mod isla2;
mod soltar;
mod tecla;
mod reloj;
mod d2d;
mod png;
mod win;
mod wic;

use estado::Medidor;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(PartialEq)]
enum Modo {
    Instantanea,
    Vigilar,
    Grabar,
    Servir,
    Bandeja,
    Prototipo,
    Menu,
    MenuVivo,
    MenuVivo2,
    Ui,
    Dock,
    Isla,
    Ajustes,
    Panel,
}

/// Modo proceso vivo. Comandos por stdin, una respuesta JSON por línea a stdout:
/// `estado`, `juicio`, `ping`, `cerrar`. Así el cliente no arranca un exe por cada consulta.
fn servir() -> ! {
    use std::io::BufRead;
    let mut medidor = Medidor::new();
    let entrada = std::io::stdin();
    for linea in entrada.lock().lines() {
        let l = match linea {
            Ok(l) => l,
            Err(_) => break,
        };
        let mut it = l.split_whitespace();
        let respuesta = match it.next().unwrap_or("") {
            "" => continue,
            "estado" => medidor.tomar().json("estado"),
            "juicio" => format!(
                "{{\"t\":\"juicio\",\"pantalla_completa\":{}}}",
                medidor.pantalla_completa()
            ),
            "ping" => format!(
                "{{\"t\":\"pong\",\"version\":\"{}\"}}",
                env!("CARGO_PKG_VERSION")
            ),
            "juicio-hwnd" => {
                let hwnd: isize = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let j = medidor.juicio_de(hwnd);
                format!(
                    "{{\"t\":\"juicio-hwnd\",\"hwnd\":{},\"estado\":\"{}\",\"completa\":{}}}",
                    hwnd,
                    j.nombre(),
                    j.completa().unwrap_or(false)
                )
            }
            "cerrar" => std::process::exit(0),
            otro => format!(
                "{{\"t\":\"error\",\"motivo\":\"comando desconocido: {}\"}}",
                estado::esc(otro)
            ),
        };
        println!("{respuesta}");
        if std::io::stdout().flush().is_err() {
            break;
        }
    }
    std::process::exit(0)
}

/// Valor de una opción que lleva un número. Si el siguiente argumento es otra opción, es un error
/// (antes `--padre --forzar` se comía la opción y el receptor se quedaba sin padre).
fn valor_numerico(args: &[String], i: usize, opcion: &str) -> f64 {
    match args.get(i) {
        Some(v) if !v.starts_with("--") => match v.parse() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("{opcion} necesita un número, no {v}");
                std::process::exit(2);
            }
        },
        _ => {
            eprintln!("{opcion} necesita un número");
            std::process::exit(2);
        }
    }
}

fn ayuda() {
    println!(
        "nega-nucleo {}\n\
         \n\
         Uso:\n  \
         nega-nucleo --snapshot                        una medida y sale (JSON)\n  \
         nega-nucleo --watch [--hz N] [--segundos S]   una línea JSON por muestra\n  \
         nega-nucleo --grabar RUTA [--hz N] [--segundos S]   graba a un .jsonl\n  \
         nega-nucleo --prototipo [--segundos S]        menú de Inicio en Rust (mide RAM)\n  \
         nega-nucleo --menu [--port P] [--segundos S]   menú de Inicio real (apps del backend)\n\
         \n\
         --hz        muestras por segundo (1-60, por defecto 25)\n\
         --segundos  cuánto dura (por defecto 20 al grabar; 0 = hasta Ctrl+C al vigilar)\n\
         --version   versión\n\
         \n\
         Solo lectura: no oculta la barra, no mueve ventanas y no cambia ajustes.",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut modo = Modo::Instantanea;
    let mut hz: u32 = 25;
    let mut segundos: f64 = 20.0;
    let mut segundos_dicho = false;
    let mut ruta: Option<PathBuf> = None;
    let mut padre: u32 = 0;
    let mut forzar = false;
    let mut log: Option<PathBuf> = None;
    let mut puerto: u16 = 0;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--snapshot" | "--instantanea" => modo = Modo::Instantanea,
            // Proceso que se queda vivo: el cliente pide por stdin y recibe una línea por comando.
            "--servir" => modo = Modo::Servir,
            // Receptor de iconos de bandeja (fase 1 de la 4.0.0).
            "--bandeja" => modo = Modo::Bandeja,
            // Prototipo del menú de Inicio en Rust, para medir memoria sin Chromium.
            "--prototipo" => modo = Modo::Prototipo,
            "--menu" => modo = Modo::Menu,
            // Menú de Inicio residente: lo abre y lo cierra Electron por stdin (alternar/ocultar).
            // Pintado con Direct2D sobre el cristal de Windows (si no se puede, cae al de GDI).
            "--menu-vivo" => modo = Modo::MenuVivo2,
            "--ui" => modo = Modo::Ui,
            // El de GDI a secas, por si hiciera falta compararlos.
            "--menu-vivo-gdi" => modo = Modo::MenuVivo,
            "--dock" => modo = Modo::Dock,
            "--isla" => modo = Modo::Isla,
            "--ajustes" => modo = Modo::Ajustes,
            "--panel" => modo = Modo::Panel,
            "--forzar" => forzar = true,
            "--port" => {
                i += 1;
                puerto = valor_numerico(&args, i, "--port") as u16;
            }
            "--log" => {
                i += 1;
                log = args.get(i).map(PathBuf::from);
            }
            "--padre" => {
                i += 1;
                padre = valor_numerico(&args, i, "--padre") as u32;
            }
            "--watch" | "--vigilar" => modo = Modo::Vigilar,
            "--grabar" => {
                modo = Modo::Grabar;
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    ruta = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                } else {
                    eprintln!("--grabar necesita una ruta");
                    std::process::exit(2);
                }
            }
            "--hz" => {
                i += 1;
                hz = valor_numerico(&args, i, "--hz") as u32;
            }
            "--segundos" => {
                i += 1;
                segundos = valor_numerico(&args, i, "--segundos");
                segundos_dicho = true;
            }
            "--version" => {
                println!("nega-nucleo {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--ayuda" | "-h" | "--help" => {
                ayuda();
                return;
            }
            otro => {
                eprintln!("opción desconocida: {otro}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let hz = hz.clamp(1, 60);
    if modo == Modo::Servir {
        servir();
    }
    if modo == Modo::Prototipo {
        menu::prototipo(if segundos_dicho { segundos } else { 6.0 });
    }
    if modo == Modo::Menu {
        menu::real(if segundos_dicho { segundos } else { 0.0 }, puerto);
    }
    if modo == Modo::MenuVivo {
        menu::vivo(puerto);
    }
    if modo == Modo::MenuVivo2 {
        menu2::vivo(puerto);
    }
    if modo == Modo::Ui {
        ui::correr(puerto);
    }
    if modo == Modo::Dock {
        dock::prototipo(if segundos_dicho { segundos } else { 6.0 }, puerto);
    }
    if modo == Modo::Isla {
        isla::prototipo(if segundos_dicho { segundos } else { 6.0 });
    }
    if modo == Modo::Ajustes {
        ajustes::prototipo(if segundos_dicho { segundos } else { 6.0 }, puerto);
    }
    if modo == Modo::Panel {
        panel::prototipo(if segundos_dicho { segundos } else { 6.0 }, puerto);
    }
    if modo == Modo::Bandeja {
        // El secreto llega por entorno, como al receptor de Python: no se ve en la lista de procesos.
        let token = std::env::var("NEGA_TAP_TOKEN").unwrap_or_default();
        bandeja::servir(padre, forzar, puerto, token, log);
    }

    let mut medidor = Medidor::new();
    if modo == Modo::Instantanea {
        println!("{}", medidor.tomar().json("instantanea"));
        return;
    }
    if modo == Modo::Vigilar && !segundos_dicho {
        segundos = 0.0;
    }

    let total: u64 = if segundos > 0.0 {
        (segundos * hz as f64).round() as u64
    } else {
        u64::MAX
    };
    let intervalo = Duration::from_secs_f64(1.0 / hz as f64);

    let mut salida: Option<BufWriter<File>> = None;
    if modo == Modo::Grabar {
        if let Some(p) = &ruta {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            match File::create(p) {
                Ok(f) => salida = Some(BufWriter::new(f)),
                Err(e) => {
                    eprintln!("no pude crear {}: {e}", p.display());
                    std::process::exit(1);
                }
            }
        }
    }

    let t0 = Instant::now();
    let mut n: u64 = 0;
    while n < total {
        let linea = medidor.tomar().json("muestra");
        match &mut salida {
            Some(f) => {
                let _ = writeln!(f, "{linea}");
            }
            None => {
                println!("{linea}");
            }
        }
        n += 1;
        if n >= total {
            break;
        }
        // Ritmo fijo: si una muestra tarda, la siguiente no se acumula.
        let objetivo = t0 + intervalo * (n as u32);
        let ahora = Instant::now();
        if objetivo > ahora {
            std::thread::sleep(objetivo - ahora);
        }
    }
    if let Some(mut f) = salida {
        let _ = f.flush();
    }
    if modo == Modo::Grabar {
        let dur = t0.elapsed().as_secs_f64();
        println!(
            "{{\"t\":\"fin\",\"muestras\":{n},\"segundos\":{dur:.1},\"hz\":{hz},\"ruta\":\"{}\"}}",
            estado::esc(&ruta.map(|p| p.display().to_string()).unwrap_or_default())
        );
    }
}

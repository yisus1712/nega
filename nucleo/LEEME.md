# nega-nucleo

Núcleo de Nega en Rust. Mide el estado de la pantalla y lo anota. **Solo lectura**: no oculta la
barra, no mueve ventanas y no cambia ajustes de Windows.

Sin dependencias (solo llama a Win32 a mano), el exe pesa 218 KB.

## Compilar

```
cargo build --release --manifest-path nucleo/Cargo.toml
```

Queda en `nucleo/target/release/nega-nucleo.exe`.

## Usar

```
nega-nucleo.exe --snapshot                                   una medida en JSON y sale
nega-nucleo.exe --watch --hz 20                              una línea JSON por muestra (Ctrl+C)
nega-nucleo.exe --grabar ruta.jsonl --hz 30 --segundos 20    graba a un archivo
nega-nucleo.exe --servir                                     se queda vivo y contesta por stdin
nega-nucleo.exe --bandeja [--port 8765 --padre PID --forzar --log RUTA]   receptor de iconos de bandeja
```

Opciones: `--hz` (1-60, por defecto 25), `--segundos` (por defecto 20 al grabar; 0 = sin fin al
vigilar), `--version`.

## Proceso vivo (`--servir`)

Comandos por stdin, una respuesta JSON por línea:

| Comando | Respuesta |
|---|---|
| `estado` | la misma medida del `--snapshot` |
| `juicio` | `pantalla_completa` con la memoria de `taskbar.foreground_fullscreen()` |
| `juicio-hwnd N` | juicio sobre una ventana: `ok` / `saltar` / `parar` y si está completa |
| `ping` | versión |
| `cerrar` | termina |

`nega/nucleo.py` lo mantiene vivo y lo cierra al salir. Medido: 0,45 ms por consulta con el
proceso vivo frente a 55,9 ms arrancando un exe cada vez.

## Receptor de bandeja (`--bandeja`)

Crea una ventana invisible de clase `Shell_TrayWnd`, delante de la de Explorer. Las apps mandan
ahí el icono que registran con `Shell_NotifyIcon`; el receptor copia el icono, el tooltip y el
estado, y **reenvía cada mensaje intacto a Explorer**, que sigue teniendo su bandeja entera. Así
NEGA ve los iconos reales sin abrir el desplegable de Windows, que era lo que robaba el foco y
cerraba los menús.

| Comando | Respuesta |
|---|---|
| `iconos` | lista de iconos: clave, ventana, tooltip, oculto, versión, `irev` |
| `icono CLAVE` | píxeles del icono en base64 (BGRA) y su tamaño |
| `anunciar` | pide a las apps que vuelvan a registrar sus iconos (`TaskbarCreated`) |
| `ping`, `cerrar` | como en `--servir` |

Prueba de punta a punta: `python perf\prueba_bandeja.py`. En esta máquina capturó 10 iconos
reales (Discord, TranslucentTB, Logitech G HUB…) con sus tooltips, reenvió 101 mensajes a Explorer
y devolvió un icono de 16×16 con transparencia. Todavía no está conectado a la aplicación: Nega
sigue usando el receptor de Python hasta que se publique este.

### Publicar a Nega

Con `--port` y el secreto `NEGA_TAP_TOKEN` (por entorno, igual que el receptor de Python), el
receptor manda su retrato a `POST /api/local/traytap` con la cabecera `X-Nega-Tap`: la misma
ruta, el mismo JSON y los mismos campos que manda `nega/traytap.py`. Publica cuando cambia algo y,
si no cambia nada, un latido cada 8 s (Nega da el retrato por viejo a los 20 s). Los iconos van en
PNG hecho por el propio núcleo (`nucleo/src/png.rs`), sin librerías.

Con `--log RUTA` escribe lo que hace en un archivo: inicio con su pid y el del padre, cuándo toma
el sitio, los fallos de publicación y los cierres. Nega lo deja en `datos\bandeja_rust.log`.

### Dos receptores no pueden convivir

Windows manda los iconos a **una** ventana de clase `Shell_TrayWnd`: la primera en orden Z. Si ya
hay otro receptor vivo (el de Nega, en Python), este proceso **no toma el sitio**: avisa por
stderr y se queda en modo pasivo (`ping` responde `"pasivo":true`). Así se puede medir sin quitarle
los iconos a la barra que el usuario está usando. Dos receptores peleando por estar delante se
quitan los mensajes el uno al otro y reavisan a las apps en bucle.

Para sustituir al receptor de Python: cierra Nega, o usa `--forzar` cuando sepas que no hay otro.
`--padre PID` cierra este proceso cuando muere el proceso que lo lanzó.

Desde Python:

```
python -m nega.nucleo --ver          una medida legible
python -m nega.nucleo --grabar 20    graba en datos\registro\nucleo-<fecha>.jsonl
```

## Qué apunta cada muestra

| Campo | Qué es |
|---|---|
| `ts`, `ms` | hora local con milisegundos y tiempo desde que encendió Windows |
| `monitores` | posición, tamaño y cuál es el principal |
| `primero` | ventana de delante: exe, clase, título, rectángulo, monitor, maximizada, ocluida, `pantalla_completa` |
| `barra` | barra de Windows: visible, autocultar, barras de otros monitores |
| `nega` | ventanas de Nega (isla y barras) con su rectángulo y si se ven |
| `ventanas` | cuántas ventanas hay en total |
| `quns` | estado de notificaciones de Windows (2/3/4 = ocupado, juego D3D, presentación) |
| `proceso` | CPU y memoria del propio núcleo, para saber lo que cuesta medir |

`pantalla_completa` usa el mismo criterio que `nega/taskbar.py`: cubre su monitor entero, no está
maximizada, no tiene barra de título ni marco redimensionable, se ve y no está ocluida por DWM.

## Coste medido

`perf/bench_nucleo.py` compara el núcleo con el código de Python que hoy pregunta lo mismo
(`has_maximized_window` y `foreground_fullscreen`), a 25 Hz durante 10 s:

| | Rust | Python (2 preguntas) |
|---|---|---|
| CPU por muestra | 0,235 ms | 0,312 ms |
| CPU de un núcleo | 0,59 % | 0,78 % |
| Memoria | 1,1 MB | — |

Receptor de bandeja, medido igual y seguido (`perf/coste_comparado.py`):

| | Rust | Python |
|---|---|---|
| Memoria privada | **3,2 MB** | 21,5 MB |
| CPU en reposo | 0,16 % de un núcleo | 0,16 % |
| Hilos / handles | 11 / 287 | 5 / 157 |
| Iconos vivos en el Dock | los mismos | los mismos |

Rust hace en ese tiempo mucho más (monitores, ventanas de Nega, barra, autocultar, QUNS, su
propio gasto). La primera versión, sin caché de nombres de exe, costaba 2,37 ms por muestra:
la lección es que preguntar la clase de una ventana de otro proceso es lo caro.

Resultado del banco en `perf/bench_nucleo.json`.

## Prototipo del menú de Inicio (sin Chromium)

`nega-nucleo.exe --prototipo [--segundos S]` abre el panel del menú de Inicio dibujado con Win32 y
GDI: buscador, ancladas con sus colores, rejilla de 6 columnas y pie con el usuario. No carga HTML
ni WebView y no toca Nega.

`nega-nucleo.exe --menu [--port P] [--segundos S]` abre el menú de Inicio **real**: pide la lista de
apps al backend por HTTP (`GET /api/local/startapps`), las dibuja con Win32 + GDI y mide memoria.
Medido: 3,8 MB privados con 234 apps cargadas (iconos .exe/.ico via ExtractIconExW e iconos .png via WIC). Sin Chromium, sin reborde blanco. Búsqueda por texto, navegación con flechas, lanzamiento con Enter/clic.

Otros modos nativos:
- `--dock [--port P] [--segundos S]`: barra de tareas en Rust. Ancladas del backend, iconos, clic para lanzar. Medido 3,1 MB.
- `--isla [--segundos S]`: isla en Rust. Medido 2,1 MB.

| | Menú en Rust (nativo) | Menú en Electron |
|---|---|---|
| Memoria privada | **2,2 MB** | ~100-145 MB (renderer) |

La ventana lleva contorno redondeado por región, así que no hay marco de Windows: el reborde blanco
que salía con Electron no puede aparecer. Código en `src/menu.rs`; captura en
`perf/prototipo_menu.png`. Para compilarlo sin pisar el exe que Nega tiene en marcha:
`CARGO_TARGET_DIR=target/proto cargo build --release`.

## Menú de Inicio residente (`--menu-vivo`) · conectado a Nega

Es el menú de Inicio que usa Nega cuando `menu_rust` está encendido (por defecto). Electron lo
arranca escondido al abrir la isla y le manda órdenes por stdin:

| Orden | Qué hace |
|---|---|
| `alternar X Y ANCHO ALTO` | lo abre en ese rectángulo (píxeles lógicos), o lo cierra si está abierto |
| `mostrar X Y ANCHO ALTO` | lo abre siempre |
| `ocultar` | lo cierra (solo lo esconde: la próxima apertura es instantánea) |
| `recargar` | vuelve a pedir la lista de apps al backend |

Si stdin se cierra (Electron se fue) el proceso termina. Si se cae más de 3 veces, o el exe no
está compilado, Electron vuelve solo al menú HTML. Se apaga en Ajustes con «Menú de Inicio nativo
(Rust)».

Medido en este PC con 235 apps: abre en 16-35 ms, 5,5 MB privados (frente a 100-145 MB del menú
en Electron). Los iconos se cargan detrás al arrancar; los PNG se dibujan con su transparencia
(AlphaBlend), escalados por promedio, y los exe a 48 px. El menú se pinta en memoria y se copia de
una vez, sin parpadeo.

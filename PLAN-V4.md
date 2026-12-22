# Plan de Nega 4.0

**Meta:** Nega bonito, fluido y ligero, estable para pasárselo a los amigos.

**Medida de partida** (18-12-2026, Nega 1.3.17 instalado):

| Parte | RAM |
|---|---|
| Electron: proceso de gráficos | 272 MB |
| Electron: ventanas | ~180 MB |
| Servidor Python | 76 MB |
| Resto | ~40 MB |
| **Total** | **~570 MB** |

**Objetivo 4.0:** menos de 120 MB en total, abrir el menú, la isla y la barra en menos de 50 ms y animaciones a 60 fps.

---

## Reglas para trabajar (para mí, Claude, en cada sesión)

1. **Leer este plan y la memoria del proyecto antes de empezar.** Marcar aquí lo hecho al acabar cada sesión.
2. **Una pieza no sustituye a la de Electron hasta que se vea igual o mejor.** Se comprueba con capturas comparadas lado a lado. Siempre tiene vuelta atrás: un ajuste para usar la vieja y una caída automática si falla.
3. **Probar sin molestar a Don:**
   - capturas con `NEGA_MENU_PRUEBA=1` y mensajes directos a la ventana, nunca moviendo su ratón;
   - si hay que cerrar su Nega, pedirlo antes y copiar antes sus ajustes (`datos\config.json`) a la copia de pruebas.
4. **Medir siempre.** Anotar RAM y tiempos antes y después de cada fase.
5. **Guardar en la rama `claude/project-thread-qayzmr`.** Nada a GitHub hasta que la 4.0 esté estable y Don diga que sí.
6. **Lo que no se pueda hacer bien en Rust se queda en Electron** hasta tener un sustituto mejor. Nunca se cambia por algo peor.

---

## Fase 0: base del motor (hecha)

- [x] Motor Direct2D + DirectWrite + DirectComposition (`nucleo/src/d2d.rs`).
- [x] Cristal acrílico real y esquinas del sistema.
- [x] Menú de Inicio nuevo (`nucleo/src/menu2.rs`), con caída al de GDI si falla. ~50 MB aislado.
- [x] Doble clic en Inicio arreglado (Rust y HTML).

## Fase 1: un solo proceso Rust para todo lo visual (1 sesión)

Ahora cada ventana Rust carga su propio Direct3D (~45 MB cada una). Juntas en un proceso comparten un solo dispositivo.

- [x] Motor compartido por hilo (`Motor::del_hilo`): cada ventana nueva solo añade su cadena de intercambio.
- [x] `nega-nucleo --ui` (18-12, hospeda el menú; la isla y la barra entrarán aquí): un proceso con un hilo de ventanas que hospeda menú, isla y barra, con un solo `Lienzo` compartido (mismo dispositivo D3D/D2D y una cadena de intercambio por ventana).
- [x] Protocolo por stdin/stdout (18-12: «menu …», «cerrar»; falta «isla …» y «barra …») con Electron/Python: `menu alternar …`, `isla …`, `barra …`.
- [x] (18-12, `nucleo/src/muelle.rs`, solución exacta por tiempo) Animaciones de ventana comunes: muelle (*spring*) en lugar de curvas fijas, para que se sientan naturales.
- [x] (18-12, menú) DPI por monitor: pintar a la escala de cada pantalla (el segundo monitor está al 125 %) para que no salga borroso.

## Fase 2: la isla en Rust (2–3 sesiones, la más importante)

Hoy son 2.939 líneas de JS y 1.181 de CSS, con 12 pestañas.

- [~] (18-12: prototipo `nucleo/src/isla2.rs` dentro de `--ui`, solo con NEGA_ISLA_RUST=1: muesca con orejas, hora, música con ecualizador, avisos y muelle; probar con «isla probar Título|Cuerpo». 19-12: letra de la canción, `idleShow`, clic en la alarma, monitor elegido y tema blanco; paso a la isla abierta de Electron sin salto, insignia de la app y tinte de la carátula. Falta: colores de marca en avisos) **Isla compacta:** píldora con hora, notificación, música y llamada, y la animación de crecer/encoger con muelle. Es lo que se ve siempre, así que va primero.
- [x] (19-12) Letra de la canción en la compacta: réplica de `compactPos`/`compactLyricAt` (reloj local), relleno tipo karaoke con recorte y desplazamiento de frases largas con muelle; prueba con «isla canto Título|Artista|Frase 1|Frase 2».
- [x] (19-12) Ajuste `idleShow`: hora, solo hora, fecha, CPU/RAM, hora y tiempo (open-meteo por HTTPS en el hilo de sondeo, caché 20 min) o nada.
- [x] (19-12) Clic en la alarma que suena: manda `timer_ack` al servidor (igual que la isla HTML); prueba con «isla silenciar».
- [x] (19-12) Isla en el monitor elegido (`island_monitor`): recoloca la ventana, rehace la cadena de intercambio y la escala del monitor (el segundo está al 125 %), y Electron da `?rust=1` a la ventana HTML del monitor nuevo.
- [x] (19-12) Tema blanco: tabla `Tema` con los colores de `THEMES` de la isla HTML; el texto, el borde y el cristal salen del tema.
- [x] (19-12) **Pestaña de música abierta en Rust** (`isla2.rs`): carátula con esquinas redondeadas, insignia de la app, título/artista, controles anterior/play/siguiente, barra de progreso (puntos o lisa, con arrastre para buscar), tiempos, volumen con arrastre, botones Aa y tinte, pestañas con iconos de Segoe Fluent Icons; letra sincronizada tipo karaoke, letra plana en 3 líneas o mensajes («Buscando letra…», «♪ Instrumental», «Sin letra disponible»); alturas 244 vacía / 204 sin letra / 268 letra plana o espera / 336 sincronizada. Hoja de estilos: `islandOpenScale`, `shapeOpen` (muesca/flotante), `progressStyle`, tema y `music_tint`; fondo con tinte calculado de la carátula igual que `tintFrom` de la isla HTML.
- [x] (19-12) **Las demás pestañas se abren en Electron sin destruir ventanas:** la isla Rust pide `isla abrir <tab>` por stdout; Electron muestra su isla HTML con `__rustAbrir(tab)` y cede (`rustIsla("ocultar")`); desde el HTML, clic en música encoge y devuelve `rustIsla("abrir music")` a Rust. La ventana HTML solo se enseña abierta y se oculta al volver a compacta, sin cerrar ni recrear ventanas (solo se recrea al cambiar de monitor).
- [x] (22-12) **Avisos, controles, lanzador, actividad, recordatorios y portapapeles abiertos en Rust** (`isla2.rs`): lista con rueda, no molestar y vaciar; brillo, volumen, luz nocturna, enfoque, silencio, salida, micro y energía. Se abren con `isla abrir notifs|controls|launcher|activity|remind|clip`. Aviso compacto rediseñado (app, título y dos líneas, fondo casi opaco).
- [~] **Pestañas por orden de uso:**
  1. música hecha en Rust; notificaciones siguen en Electron;
  2. llamadas y teléfono;
  3. portapapeles y estante;
  4. controles y widgets;
  5. recordatorios, actividad, lanzador y ajustes.
- [x] (19-12) Mientras falte alguna pestaña, la isla Rust abre esa pestaña en Electron. Así nunca se pierde nada.
- [ ] Medir antes y después. Eliminar el «tosco»: nada de saltos, todo interpolado.

## Fase 3: la barra (dock) en Rust (2 sesiones)

1.976 líneas.

- [x] (22-12, `nucleo/src/dock2.rs`) Iconos anclados y abiertos, vista previa al pasar el ratón, bandeja, reloj, volumen, red, música, menús, lupa y onda. Ajuste `dock_rust`.
- [~] (22-12) Autoocultar, todas las pantallas y la posición abajo. A izquierda o derecha sigue la de Electron.
- [~] (22-12) Arrastrar un archivo hasta un icono trae su ventana delante, como la HTML. Compila; falta probarlo con un archivo de verdad.
- [ ] La bandeja ya está en Rust (`--bandeja`): se integra.

## Fase 4: quitar Electron del arranque normal (1 sesión)

- [ ] Electron solo se abre bajo demanda para lo que siga en HTML (ajustes, agente) y se cierra al terminar.
- [ ] **Meta de RAM:** Rust UI ~60 MB, Python ~60 MB. Total por debajo de 120 MB.

## Fase 5: servidor Python más ligero (1 sesión)

- [ ] Medir qué módulos pesan (76 MB) y cargar bajo demanda lo que no se usa siempre (agente local, actualizador, etc.).
- [ ] Revisar sondeos periódicos que despiertan la CPU sin necesidad.

## Fase 6: app del móvil (1–2 sesiones)

Es una WebView que muestra `web/phone` servida por el PC.

- [ ] Que Don diga qué le parece «raro», con capturas.
- [ ] Rediseño con el mismo lenguaje visual que el PC (cristal, Segoe/Inter, animaciones suaves).
- [ ] Revisar arranque, reconexión y modo oscuro nativo.

## Avisos de los amigos (con la 1.3.17)

- [x] Foto de la cuenta de Windows en el menú de Inicio, en vez de la inicial (18-12).
- [x] Iconos ocultos de la bandeja que salían como «App» sin icono: arreglado el 13-12 en la copia de desarrollo (`_apply_tap`, `_ficha_vacia`), pero no está en la 1.3.17.
- [ ] Iconos que «se rayan» y no salen: falta una captura para saber cuáles (¿barra o bandeja?).

## Fase 7: versión 4.0 estable (1 sesión)

- [ ] Pruebas completas en el PC de Don durante unos días (él la usa a diario).
- [~] (22-12) Instalador nuevo con el núcleo Rust dentro (`nega/bin`). Falta probar la actualización desde la 1.3.18 en un PC real.
- [ ] README y página de descarga para los amigos.
- [ ] Subir a GitHub solo cuando Don lo confirme.

---

## Registro

- **18-12, madrugada:**
  - menú Rust GDI completo;
  - arreglos: Esc colgaba el menú y las rutas con «\» no se abrían.
- **18-12, mañana:**
  - prueba real dentro de Nega;
  - doble clic arreglado;
  - motor Direct2D y menú nuevo con acrílico (fase 0 terminada).
- 18-12 mediodía: plan V4 escrito; motor partido en Motor (compartido) + Lienzo (por ventana); menú sigue igual (49 MB).
- 18-12 tarde: Don prueba la copia de trabajo; arreglos (estrellitas, enlace de clave IA, iconos .url de Steam, foco del buscador, segundo zoom de la isla). Publicada la 1.3.18 en GitHub (main + v1.3.18 + instalador). OJO: el instalador y la actualización NO llevan nega-nucleo.exe (nucleo/target está en .gitignore): los amigos usan el menú HTML. Empaquetar el exe es tarea de la fase 7.
- 18-12: barra: mover iconos dejando pulsado o arrastrando, anclados y abiertos mezclados (orden en localStorage `nega.dockOrder`, anclados también en config). Cerrar ventanas de administrador con EndTask. Fase 1: menú nítido al 125 %, `--ui` en marcha (Electron ya lo usa), muelle con pruebas. Siguiente: isla compacta en Rust dentro de `--ui` (fase 2).
- 18-12 (tarde): fase 2 empezada. `json.rs` (lector), `http.rs` con `get_bytes` (arreglado el corte de tildes cada 4 KB), `d2d.rs` con formas/degradados/capas con máscara/imágenes desde bytes, `isla2.rs` prototipo. RAM del proceso `--ui` con menú + isla: ~48 MB privados. Problema abierto: la isla HTML hace compacta y abierta en la misma ventana; para cambiar solo la compacta hay que coordinar el paso a la abierta (Electron) sin salto, o hacer también la abierta en Rust.
- 18-12 (noche): isla Rust con las tres formas (flotante/muesca/rayita al maximizar), cristal líquido con reflejo que sigue al ratón y Nunito cargada desde /static/fonts (woff2 en memoria). Pendiente: comprobar el reposo flotante con juego a pantalla completa (en una captura salió pequeño: mirar fgFull/oculta), colores de marca en avisos, y el paso a la isla abierta de Electron. No hacer pruebas en pantalla mientras Don juega: la ventana de prueba es TOPMOST.
- 19-12 (mañana): isla compacta Rust terminada en lo que pedía el plan: letra sincronizada tipo karaoke (con `RelojCancion`, muelle para frases largas y fundido de entrada), `idleShow` (time/time_only/date/cpu/time_weather/none; clima por HTTPS a open-meteo), clic en la alarma (`timer_ack`), monitor elegido (`island_monitor`, con DPI por monitor y recreación de la ventana HTML de Electron), tema blanco y los demás temas de CSS. Pruebas: `cargo test --release` (12 verdes, 4 nuevas de isla2), capturas en `%TEMP%\nega-capturas` (idle_show, tema blanco, monitor disp:1 con píldora y rayita al 125 %, letra con «isla canto», alarma con aviso y `timer_ack` verificado por estado; el clic se envió con `WM_LBUTTONUP` a una ventana de prueba, sin tocar el ratón del dueño). Ajustes restaurados por API (theme negro, idle_show time, island_monitor primary, shape_max slim, timer_sound una_vez). RAM medida tras reiniciar: `nega-nucleo` 47,1 MB de trabajo (33,5 MB privados), CPU 1,0 % de un núcleo en reposo; Electron sigue en 574 MB (fase 4).
- 19-12 (tarde): fase 2, pestaña de música abierta en Rust (`isla2.rs`, `d2d.rs` con `triangulo` y `tinte_arte`; `isla/main.js` y `web/island/island.js` para el puente). Alturas 244/204/268/336, muelle al abrir/cerrar, arrastre de progreso y volumen, Aa (letra), tinte, pestañas, karaoke con letra sincronizada real de Spotify, letra plana/mensajes, sondeo de `/api/lyrics`, `/api/art` (clave numérica o texto), `/api/appicon` e insignia; fondo con tinte neutro para carátulas blancas como `tintFrom`. Las demás pestañas piden `isla abrir <tab>` y se abren en la ventana HTML de Electron; al volver a música el HTML se encoge y oculta su ventana sin cerrar ni recrear ninguna (solo se recrea al cambiar de monitor), comprobado por CDP: `rust=1`, compacta → clic Rust → Avisos HTML → clic música → Rust compacta, con `NegaIsla` única ventana visible y mismos 6 procesos `Nega`. Pruebas: `cargo test --release` (15 verdes, 3 nuevas de isla2), `node --check` en los dos JS, capturas en `%TEMP%\nega-capturas` (`f2_*.png`: vacía, sincronizada de prueba, sin letra, tinte off, arrastre seek, Avisos HTML, vuelta a Rust, y con Spotify real `f2_real_final_rec.png` carátula/insignia/tinte gris/karaoke y `f2_real_plano_rec.png` sin panel de letra; el clic se envió con `WM_LBUTTONUP` a una ventana de prueba y los clics del HTML por CDP). Ajustes restaurados por API (lyrics true, musicTint true, theme negro, island_monitor primary, shape_max slim, timer_sound una_vez). RAM tras reiniciar la copia: `nega-nucleo` 53,1 MB de trabajo (53,7 MB privados; 48,8 MB antes del arreglo de carátula), CPU 0,52 % de un núcleo en reposo, lanzadores `pythonw` 10,8 MB; Electron 596,8 MB en 6 procesos (fase 4). Queda de fase 2: avisos y demás pestañas en Rust (siguen en Electron), pruebas de letra plana con canción real sin letra sincronizada y colores de marca en avisos.
- 22-12 (madrugada), versión 4.0.0 local, sin publicar:
  - Discord salía como «D»: el anclado guardaba `Discord\app-1.0.X\Discord.exe` y esa carpeta desaparece al actualizarse. `taskbar.current_exe` busca la carpeta nueva, el anclado se corrige solo y la barra reintenta los iconos que fallan. Un icono de un solo color (EarTrumpet) se cambia por la inicial.
  - Arranque con Windows: la clave Run usaba `-m nega` sin carpeta de trabajo. Ahora usa `scripts/nega-arranque.pyw`. Falta ver un reinicio real.
  - Barra en Rust (`dock2.rs`), encendida por defecto igual que la isla. Órdenes: `barra crear [una]`, `barra quitar`, `proteger 1|0`. Contesta `barra lista|fallo|inicio|ajustes|isla <pestaña>|salir`. El orden de los iconos vive ahora en el servidor (`dock_order`). Si el núcleo se cae, vuelve en unos segundos; a la tercera, regresa la de Electron.
  - Pruebas de la barra: `NEGA_BARRA_FIJA=1` (no se esconde y admite ratón simulado con mensajes) y `NEGA_BARRA_SUBE=300`.
  - Memoria de Electron: de 6 procesos y unos 560 MB a 4 procesos y unos 340 MB (memoria de trabajo). El núcleo, 56 MB y 0,2 % de un núcleo de CPU en reposo.
  - El instalador compila el núcleo sin depender de Visual C++ y lo mete en `nega/bin`, que también viaja en la actualización automática.

## Estado 22-12, 04:05 (para retomar)
- Hecho: 7 pestañas de la isla en Rust, fuente Instrument Sans, botones en avisos, reconexión del móvil, pruebas de aguante (isla, barra, menú, servidor).
- Falta: rehacer el instalador (scripts/build-setup.ps1 con OutputDir relativo) y guardar Nega.exe y nega/bin; pestañas de estante, widgets, teléfono y llamadas; probar con un móvil real.

## Estado, 22-12 05:20 (retomar por aquí)
- Hecho en Rust: isla compacta, avisos (Limpia y Gota, silenciar ráfagas), franja de rendimiento, letras y las once pestañas (`isla2.rs`, `isla2/archivos.rs`, `isla2/widgets.rs`, `isla2/llamadas.rs`, `soltar.rs`). La isla obedece todos los ajustes de la lista anterior.
- La lista de pestañas en Rust está en tres sitios y tiene que ser igual: `TABS_RUST` (isla2.rs), `ISLA_RUST_TABS` (isla/main.js) y `RUST_TABS` (web/island/island.js).
- Sigue en HTML: la imagen de la cámara en Llamadas («Revisar cámara» abre la isla HTML), la isla en los lados o bordes, la barra en los lados, Ajustes y el agente.
- Sin probar: la cámara, arrastrar archivos con el ratón de verdad, un móvil real, letras con una canción real, Discord en el PC de un amigo, un reinicio real y actualizar desde la 1.3.18 con el instalador.
- Publicar la 4.0.0: solo cuando Don la pruebe y lo diga.

## Estado, 22-12, última tanda de la noche

- Arreglado: la isla HTML fallaba en cada sondeo (`sc` sin definir en `shapeSig`; también en la 1.3.18 publicada), cuadro translúcido del menú oculto al arrancar, textos medidos al justo que salían con «…», e isla en los bordes demasiado ancha y descolocada al abrirse.
- Instalador 4.0.0 rehecho después de estos arreglos.
- Revisados los fallos que el código se traga en las siete páginas web, con unas 650 pulsaciones contra un servidor fingido: ninguno en isla, barra, Ajustes, inicio, panel y agente; en el móvil, solo dos esperas agotadas y un permiso de copiar, ya previstos en el código.
- Sin probar: cámara, móvil real, letras con una canción real, instalar con el instalador, Discord en el PC de un amigo, reinicio de Windows.

## Estado, 22-12 12:10: fluidez y memoria

- Don: «va muy mal de FPS», la apertura «no es limpia» y 185 MB de RAM. Causa: `SetTimer` no baja de ~15,6 ms (su pantalla va a 144 Hz) y la región de la ventana cambiaba en cada fotograma.
- `nucleo/src/reloj.rs`: un aviso por refresco para isla, barra y menú, con hora de fotograma alisada. Todo lo animado usa `reloj::ahora()`, `reloj::pedir` y `reloj::parar`; no volver a `SetTimer` para animar.
- Apertura, cierre, avisos y letras rehechos (`agrandar`, `texto_barrido` y `suelto` en d2d.rs).
- Banco: `python scripts/banco_fluidez.py [--monitor 0|1] [--solo escena,…]`. Medido dentro del núcleo: barra 144 fps, menú 141, línea fina y letra cerrada sin fotogramas perdidos. Si Don pasa el ratón por esa zona, la escena sale falseada.
- Electron ya no tiene una página de la isla escondida: `conIslaHtml` la crea para la cámara y se cierra a los 30 s. En la copia de pruebas, 156 MB con ella y 107 sin ella (Electron más núcleo, sin el servidor).
- Instalador rehecho a las 12:06. Falta: que Don dé permiso para reiniciar su Nega y la pruebe, medir su memoria real, probar la cámara.

## Publicada la 4.0.0 (22-12, tarde)

- Con el sí de Don, en GitHub: main, v4.0.0 y su instalador. Instalada por encima en su PC sin perder ajustes ni dispositivos.
- Botones de miniatura: una app abierta antes que Nega sigue usando la barra de Windows hasta que se reabre.
- Sin probar: cámara y móvil reales con esta versión, el orden de arranque de Nega y Discord al encender, y el PC de un amigo.

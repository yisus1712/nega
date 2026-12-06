# Nega

Controla tu PC con Windows desde el móvil y pasa archivos entre los dos, todo por tu Wi-Fi.
No hay cuentas, ni nube, ni app que instalar en el móvil: el móvil abre una página que sirve el propio PC
y la puedes dejar en la pantalla de inicio como si fuera una app.

## Qué hace

**En el PC**
- **La isla** (estilo Dynamic Island): una muesca negra arriba que se ensancha para mostrar lo que pasa (canción con
  ecualizador, micro silenciado, cuenta atrás, avisos). Al pasar el ratón se abre con pestañas: Música (carátula, barra,
  volumen, letras), Estante (suelta archivos encima y arrástralos fuera), Portapapeles (filtros, búsqueda, fijados),
  Widgets (reloj, reloj mundial, tiempo, uso del PC), Recordatorios (y Enfoque 25), Controles, Móvil (QR) y Ajustes
  (temas Negro, Grafito, Medianoche y Cristal; forma muesca o flotante; posición; letras). Necesita Node.js (lo instala
  `instalar.bat`); sin él se usa una isla sencilla. `iniciar.bat --isla-clasica` fuerza la sencilla.
- **Isla sencilla (antigua)**: una píldora arriba de la pantalla. Al pasar el ratón se abre con lo que suena (y sus botones),
  CPU/RAM, cuántos móviles hay conectados y botones para vincular un móvil, abrir el panel o la carpeta de recibidos.
  Te avisa cuando un móvil te manda archivos. Clic derecho: ocultarla o salir.
- **Atajos de teclado** (en cualquier app): `Ctrl+Alt+Mayús+M` silencia o activa el micrófono en todas las apps
  (la isla se pone roja con un contador), `Ctrl+Alt+Mayús+P` play/pausa, `Ctrl+Alt+Mayús+I` muestra u oculta la isla.
  Se cambian en `datos\config.json` (`hotkeys`). No usan Ctrl+Alt+M/P para no chocar con NotchPixel.
- **Letras de canciones** sincronizadas en la isla, el panel y el móvil (actívalas en el panel; salen de lrclib.net).
- **Volumen** del PC con barra (isla, panel y móvil) y botón de micrófono.
- **El panel** (se abre solo al arrancar): código QR para vincular, móviles vinculados (y quitarlos),
  Estante (arrastra archivos para tenerlos en el móvil), Recibidos, historial del portapapeles, posición de la isla
  y los botones personalizados.
- **Enviar a → Nega (móvil)**: clic derecho en cualquier archivo del Explorador y lo tienes en el móvil.

**En el móvil** (pestañas abajo)
- **Ratón**: trackpad con gestos (toque = clic, dos dedos = clic derecho y scroll, doble toque y arrastrar = seleccionar),
  barra de scroll, clic izquierdo/central/derecho, teclado del móvil escribiendo en el PC en directo (con tildes y emojis),
  teclas especiales y modificadores (Ctrl, Alt, Mayús, Win, flechas, F5…), y “Enviar texto” para textos largos.
- **Pantalla**: ves la pantalla del PC y tocas donde quieras hacer clic (mantén pulsado = clic derecho, zoom 2×).
- **Música**: lo que suena en cualquier app (Spotify, navegador, VLC…), carátula, play/pausa, anterior/siguiente,
  barra para saltar a un punto, volumen del PC con barra, silenciar el micrófono y letras sincronizadas.
- **Archivos**: manda fotos o archivos al PC con barra de progreso y velocidad, descarga lo que hay en el Estante,
  y portapapeles en los dos sentidos (lo que copias en el PC aparece aquí, incluso archivos copiados con Ctrl+C).
- **Botones**: grupos listos (Presentación, Películas, Juegos, Trabajo, Apps) y **tus propios botones**:
  atajos de teclado, escribir textos, abrir programas o webs, y cadenas de pasos (`win+r ; wait 300 ; texto: notepad ; enter`).
- **PC**: temporizadores y recordatorios (avisan en el PC y vibran en el móvil), CPU, memoria, disco, batería, y energía con “mantén pulsado” (bloquear, apagar pantalla, suspender,
  reiniciar, apagar y cancelar el apagado; reiniciar/apagar esperan 10 s).
- Español e inglés (botón arriba a la derecha).

## Instalar (una vez)

1. Necesitas Python 3.10 o más nuevo (ya lo tienes: 3.14).
2. Doble clic en **`instalar.bat`**. Crea el entorno, instala lo necesario y pone un acceso directo
   **Nega** en el escritorio, en el menú Inicio y en “Enviar a”.

## Usar

1. Abre **Nega** (acceso del escritorio, o `iniciar.bat`). Sale la isla y se abre el panel.
2. La primera vez Windows pregunta por el firewall: marca **Redes privadas** y pulsa **Permitir**.
   Sin eso el móvil no puede llegar al PC.
3. Con el móvil en la **misma Wi-Fi**, escanea el QR del panel con la cámara (o abre la dirección
   que pone, tipo `http://192.168.0.62:8765`, y escribe el código de 6 cifras).
4. En el navegador del móvil: **Añadir a pantalla de inicio**. A partir de ahí se abre como una app
   y ya no pide código.

Para cerrar Nega: clic derecho en la isla → **Salir de Nega**.
Si quieres ver los mensajes del servidor, usa `iniciar-con-consola.bat`.

## Si el móvil no conecta

- Mismo Wi-Fi en los dos (no datos móviles, no Wi-Fi de invitados).
- Ejecuta **`abrir-firewall.bat`** (pide permisos de administrador): abre el puerto 8765 solo en redes privadas.
- Una VPN en el PC o en el móvil puede bloquearlo.
- Si la isla no se ve, en el panel → Isla, marca “Mostrar” o cambia la posición (si usas otra app que
  pone algo arriba en el centro, ponla a un lado).

## Seguridad

- Solo responde a móviles vinculados. El código de vinculación caduca a los 5 minutos, sirve una vez,
  y se cambia solo tras 8 intentos fallidos. Cada móvil guarda una llave aleatoria; quítalo desde el panel cuando quieras.
- El panel solo se abre desde el propio PC.
- Va por tu red local sin cifrar (HTTP). Úsalo en tu Wi-Fi de casa, no en redes públicas.
- El historial del portapapeles vive en memoria (se borra al cerrar) y no guarda lo que copian los gestores de contraseñas.

## Dónde está cada cosa

| qué | dónde |
| --- | --- |
| Archivos que manda el móvil | `D:\APP\datos\Recibidos` |
| Estante (para el móvil) | `D:\APP\datos\Estante` |
| Ajustes y móviles vinculados | `D:\APP\datos` |
| Código | `nega\` (servidor en Python), `web\phone\` (app del móvil), `web\panel\` (panel) |

## Opciones de arranque

```
iniciar.bat --sin-isla      sin la isla
iniciar.bat --sin-panel     no abre el panel al empezar
iniciar.bat --puerto 9000   otro puerto
```

## Actualizaciones

Nega consulta las **Releases** publicadas de su repositorio de GitHub (al arrancar y cada
pocos minutos). Solo una release con versión mayor que la instalada cuenta como
actualización; un commit suelto no avisa. Cuando la hay, la campana del Dock se anima y,
al pulsarla, se abre **Ajustes > Actualizaciones** con la versión y sus novedades.

Al pulsar «Descargar e instalar» se baja el instalador de la release, se comprueba que su
SHA-256 coincide con el que publica GitHub y se ejecuta en silencio sobre la misma carpeta;
Nega se cierra, devuelve la barra de Windows y vuelve a abrirse sola. Si la huella no
coincide o falta, no se instala nada. La carpeta `datos/` no se toca.

Detalles y cómo publicar una versión, en `README.md`.

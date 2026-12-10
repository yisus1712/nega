# Nega

Controla tu PC desde el móvil por tu Wi-Fi, sin nube ni cuentas: ratón y teclado, pantalla, música, archivos, botones personalizados, cámara del móvil como webcam y una isla en el escritorio con lo que estás haciendo.

Todo va directo de tu teléfono a tu ordenador, en tu red local.

## Descargar

**[Descargar NEGA](https://github.com/yisus1712/nega/releases/latest)**: en la última versión, descarga `Nega-Setup-X.Y.Z.exe`. Doble clic y siguiente, siguiente. Lleva Python, la isla y todo lo necesario dentro, y crea el acceso directo en el escritorio. Si ya tienes NEGA, se instala encima y conserva tus ajustes.

La primera vez Windows pregunta por el firewall: marca **Redes privadas** y *Permitir*.

## Qué hace

- **Móvil como mando**: trackpad, clic izquierdo/derecho, teclado, gestos y scroll con inercia.
- **Pantalla del PC en el móvil**: se ve en vivo, con pantalla completa, zoom con dos dedos y clic donde tocas.
- **Cámara del móvil como webcam**: el PC la publica como cámara virtual (OBS Virtual Camera) para Zoom, Meet, Teams u OBS. Nega deja la cámara virtual lista sola — OBS no hace falta abrirlo — y en *Ajustes → Cámara del móvil* puedes elegir resolución de salida, fps, espejo y si arranca al abrir la pestaña. Si al PC le falta el módulo, se registra o se instala OBS desde ahí con un botón (sin abrir OBS).
- **Archivos**: enviar y recibir entre móvil y PC, más un estante para arrastrar cosas.
- **Música y volumen**, reproducción, carátula y letras.
- **Botones personalizados**: teclas, texto, abrir programas, encadenar acciones.
- **Isla y dock**: isla flotante, barra de tareas propia, widgets y energía.
- **Actualizaciones** desde GitHub Releases: la campana avisa y el instalador se verifica por SHA-256 antes de instalarse.

## Requisitos

- Windows 10/11 (x64).
- **Con el instalador no necesitas nada más**: ya trae Python y la isla completa (Electron) dentro.
- Solo si ejecutas el código fuente: Python 3.12 o superior (probado con 3.14) y Node.js (para la isla completa con Electron).
- Opcional: [OBS Studio](https://obsproject.com) (para usar el móvil como webcam; si falta, Ajustes → *Cámara del móvil* lo instala con `winget`).

## Instalación

1. Descarga el repositorio:
   ```bat
   git clone https://github.com/TU_USUARIO/nega.git
   cd nega
   ```
2. Ejecuta `instalar.bat`. Crea el entorno en `.venv`, instala las dependencias, la isla y los accesos directos.
3. Abre Nega con `iniciar.bat` o con `Nega.exe`.
4. En el móvil, abre la dirección que muestra la consola (o escanea el código QR del panel) y escribe el código de 6 cifras. Se vincula una sola vez.

Si Windows pregunta por el firewall la primera vez, marca **Redes privadas**.

## Uso desde el móvil

- Ábrelo desde el icono de la pantalla de inicio (la app se instala como PWA) y escribe el código del PC la primera vez.
- La primera visita en el navegador solo muestra cómo añadirla a inicio.
- La **cámara** necesita HTTPS: la app abre sola una segunda dirección segura en el puerto siguiente (por defecto `8766`) con un certificado local. En iPhone hay que aceptar el aviso una vez.

## App de Android (opcional)

Nega tiene su propia app para Android, sin tiendas. Escanea el QR del PC, toca **Descargar la app de Android**, instala el APK y vuelve a la página para abrirla ya vinculada. La app trae su propio enlace directo, así que no hace falta instalar el certificado del PC.

La app es una ventana que carga la web que sirve el PC: todo lo que cambie en Nega llega solo, sin volver a instalar el APK. Solo se recompila si cambia la app en sí:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-android.ps1 -VersionCode 2 -VersionName 1.0.1
```

Necesita JDK 17 y el SDK de Android (platforms;android-34 y build-tools;34.0.0). La clave de firma se crea sola en `datos\nega-android.jks` y no se sube: sin ella no se pueden publicar actualizaciones de la app.

## Compilar el instalador

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-setup.ps1
```

Genera `dist\Nega-Setup.exe` con Inno Setup 6. Requiere .NET Framework 4 (para `Nega.exe`) e Inno Setup 6 instalado.

## Actualizaciones

El actualizador solo mira **GitHub Releases** de `update_repo` (por defecto `yisus1712/nega`):

1. Al arrancar y cada pocos minutos lista las releases (sin borradores). El canal `stable` ignora las prereleases; `beta` también las incluye (`update_channel` en Ajustes > Actualizaciones).
2. Compara versiones como semver (`1.3.0-beta.2 < 1.3.0-rc.1 < 1.3.0`). Un commit nuevo en `main` ya no cuenta como actualización.
3. Si hay una versión mayor: aviso único por versión, campana del Dock animada y Ajustes > Actualizaciones con nombre, fecha, tamaño y notas.
4. «Descargar e instalar» baja el asset `Nega-Setup*.exe` con 3 reintentos, comprueba tamaño y **SHA-256** contra el campo `digest` que publica GitHub y lo lanza con `/SILENT /DIR=<carpeta actual> /NEGAUPDATE=1`. El instalador cierra Nega, devuelve la barra de Windows y la vuelve a abrir. Sin huella publicada o con huella distinta no se instala nada.
5. `auto_update` (desactivado por defecto) instala sola la versión un minuto después de avisar.
6. El zip de código fuente solo se usa como último recurso si se activa a mano `update_allow_source`, porque GitHub no publica su huella.

Para publicar una versión: sube la versión en `nega/__init__.py`, genera el instalador con `scripts/build-setup.ps1` y crea una release `vX.Y.Z` adjuntando el `Nega-Setup*.exe` (GitHub calcula su SHA-256 automáticamente). Marca la release como prerelease para que solo la reciba el canal beta.

## Estructura

```
nega/            servidor local (aiohttp), integración con Windows, actualizador
  camsetup.py    deja lista la cámara virtual del PC (registra o instala OBS) automáticamente
web/phone/       app del móvil (PWA, sin frameworks)
web/island/      isla de escritorio (Electron)
web/panel/       panel de control
web/ajustes/     ajustes
isla/            proceso Electron de la isla
scripts/         instalador, accesos directos, compilación
tests/           pruebas del backend
```

## Referencia e inspiración

La idea de la isla está tomada como referencia de **[NotchPixel](https://notchpixel.com/es/)** (*Dynamic Island* para Windows 11 y 10). Nega es un proyecto aparte, escrito desde cero y sin relación con ellos: no comparte código ni está afiliado de ninguna forma. Todo el mérito de la idea original es suyo.

El aspecto de la letra sincronizada (frase activa que se rellena palabra a palabra, el resto atenuado y desenfocado, y los puntos de las pausas) está inspirado en **[Spicy Lyrics](https://github.com/Spikerko/spicy-lyrics)** y **[Beautiful Lyrics](https://github.com/surfbryce/beautiful-lyrics)**, extensiones de letras para Spotify. Nega lo implementa con código propio y no comparte código con ellos.

## Notas

- No hay nube: el servidor escucha solo en tu red local y cada móvil se vincula con un código de un solo uso.
- `datos/` está fuera del repositorio (ajustes, tokens y archivos personales).
- El certificado HTTPS local es autofirmado y solo cubre tu red.

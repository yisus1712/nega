# Nega

Controla tu PC desde el móvil por tu Wi-Fi, sin nube ni cuentas: ratón y teclado, pantalla, música, archivos, botones personalizados, cámara del móvil como webcam y una isla en el escritorio con lo que estás haciendo.

Todo va directo de tu teléfono a tu ordenador, en tu red local.

## Descargar (beta)

**[Nega-Setup.exe](https://github.com/yisus1712/nega/releases/latest/download/Nega-Setup.exe)** — lo más fácil: descarga, doble clic y siguiente, siguiente. Lleva Python, la isla y todo lo necesario dentro, y crea el acceso directo en el escritorio.

**[Nega-Portable-1.2.0.zip](https://github.com/yisus1712/nega/releases/latest/download/Nega-Portable-1.2.0.zip)** — si prefieres no instalar: descomprime, abre `iniciar.bat` y listo.

La primera vez Windows pregunta por el firewall: marca **Redes privadas** y *Permitir*.

## Qué hace

- **Móvil como mando**: trackpad, clic izquierdo/derecho, teclado, gestos y scroll con inercia.
- **Pantalla del PC en el móvil**: se ve en vivo, con pantalla completa, zoom con dos dedos y clic donde tocas.
- **Cámara del móvil como webcam**: el PC la publica como cámara virtual (OBS Virtual Camera) para Zoom, Meet, Teams u OBS. Nega deja la cámara virtual lista sola — OBS no hace falta abrirlo — y en *Ajustes → Cámara del móvil* puedes elegir resolución de salida, fps, espejo y si arranca al abrir la pestaña. Si al PC le falta el módulo, se registra o se instala OBS desde ahí con un botón (sin abrir OBS).
- **Archivos**: enviar y recibir entre móvil y PC, más un estante para arrastrar cosas.
- **Música y volumen**, reproducción, carátula y letras.
- **Botones personalizados**: teclas, texto, abrir programas, encadenar acciones.
- **Isla y dock**: isla flotante, barra de tareas propia, widgets y energía.
- **Actualizaciones automáticas** desde GitHub: si hay cambios, avisa y se actualiza sola.

## Requisitos

- Windows 10/11 (x64).
- Python 3.12 o superior (probado con 3.14). La versión ZIP ya lo trae: solo hace falta si ejecutas el código fuente.
- Opcional: Node.js (para la isla completa con Electron) y [OBS Studio](https://obsproject.com) (para usar el móvil como webcam; si falta, Ajustes → *Cámara del móvil* lo instala con `winget`).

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

## Compilar el instalador

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-setup.ps1
```

Genera `dist\Nega-Setup.exe` con Inno Setup 6. Requiere .NET Framework 4 (para `Nega.exe`) e Inno Setup 6 instalado.

## Actualizaciones automáticas

Nega mira su propio repositorio de GitHub y se mantiene al día sola:

1. Al arrancar y cada pocos minutos consulta la **rama por defecto** (o la release más reciente).
2. Si hay un commit nuevo respecto a la versión que tienes, avisa en la isla y en los ajustes.
3. Si `auto_update` está activo (por defecto), espera un minuto, descarga el código, lo copia en caliente y se reinicia. La carpeta `datos/` (tus ajustes, móviles vinculados, archivos) no se toca nunca.
4. Las dependencias se reinstalan solas solo si cambia `requirements.txt`.

El repositorio se deduce del remoto `origin` de git, así que no hay que configurar nada: en cuanto subas el proyecto a GitHub, la app de cada equipo empieza a actualizarse desde ahí. También puedes fijarlo en los ajustes con `update_repo` (`usuario/repo`) y desactivar el piloto automático con `auto_update: false`.

Para publicar una versión con etiqueta, crea una release (`v1.1.0`, `v1.2.0`…): la app compara esa etiqueta con su versión y la prefija a la comprobación de commits.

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

## Notas

- No hay nube: el servidor escucha solo en tu red local y cada móvil se vincula con un código de un solo uso.
- `datos/` está fuera del repositorio (ajustes, tokens y archivos personales).
- El certificado HTTPS local es autofirmado y solo cubre tu red.

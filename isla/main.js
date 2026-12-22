// Nega · isla, barra de tareas e icono en la bandeja.
const { app, BrowserWindow, ipcMain, screen, nativeImage, Tray, Menu, session } = require("electron");
const fs = require("fs");
const path = require("path");

// OJO: aquí estaba app.commandLine.appendSwitch("process-per-site"). Ahorraba ~150 MB al compartir
// un solo renderer entre isla, barra y menú de Inicio, pero en Windows la segunda ventana transparente
// del mismo proceso se pintaba OPACA EN BLANCO: el menú de Inicio salía con un reborde blanco grueso.
// Comprobado con capturas. Si algún día se vuelve a poner, hay que arreglar antes la transparencia.

// Perfil de Electron aparte para una copia de pruebas (NEGA_ISLA_USERDATA).
try {
  if (process.env.NEGA_ISLA_USERDATA) app.setPath("userData", process.env.NEGA_ISLA_USERDATA);
} catch {}

const arg = (name, def) => {
  const a = process.argv.find((x) => x.startsWith(`--${name}=`));
  return a ? a.split("=")[1] : def;
};
const rawPort = Number.parseInt(arg("port", "8765"), 10);
const PORT = String(Number.isInteger(rawPort) && rawPort >= 1024 && rawPort <= 65535 ? rawPort : 8765);
const BASE = `http://127.0.0.1:${PORT}`;
// Sello de arranque: cambia la URL de la isla y de la barra para que Electron no sirva
// la página vieja de su caché después de instalar una versión nueva.
const BOOT_V = Date.now();
const ALLOW_DEVTOOLS = process.argv.includes("--devtools");
const ALLOWED_POS = new Set(["centro", "izquierda", "derecha", "centro-izq", "centro-der", "borde_izq", "borde_der"]);
const ALLOWED_TABS = new Set(["notifs", "music", "media", "shelf", "clip", "widgets", "controls", "phone", "activity", "calls", "launcher", "remind", "settings", "last"]);
const LOCAL_CSP = [
  "default-src 'self'",
  "script-src 'self' 'unsafe-inline'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data: blob:",
  "font-src 'self' data:",
  `connect-src 'self' ${BASE} ws://127.0.0.1:${PORT} https://api.open-meteo.com https://geocoding-api.open-meteo.com`,
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
].join("; ");

const isLocalUrl = (u) => {
  try {
    const p = new URL(String(u || ""));
    return p.origin === BASE;
  } catch {
    return false;
  }
};
const isLocalSender = (e) => {
  const u = (e && e.senderFrame && e.senderFrame.url) || (e && e.sender && typeof e.sender.getURL === "function" ? e.sender.getURL() : "");
  return isLocalUrl(u);
};
const baseWebPrefs = (extra = {}) => ({
  preload: path.join(__dirname, "preload.js"),
  contextIsolation: true,
  sandbox: true,
  nodeIntegration: false,
  nodeIntegrationInWorker: false,
  nodeIntegrationInSubFrames: false,
  webSecurity: true,
  allowRunningInsecureContent: false,
  devTools: ALLOW_DEVTOOLS,
  ...extra,
});
if (process.argv.includes("--cpu")) app.disableHardwareAcceleration();
app.commandLine.appendSwitch("js-flags", "--max-old-space-size=512");
// Solo para medir y depurar (NEGA_DEPURAR=puerto): abre el depurador de Chromium en 127.0.0.1.
if (/^\d{4,5}$/.test(process.env.NEGA_DEPURAR || "")) {
  app.commandLine.appendSwitch("remote-debugging-port", process.env.NEGA_DEPURAR);
  app.commandLine.appendSwitch("remote-debugging-address", "127.0.0.1");
}
app.commandLine.appendSwitch("disable-features", "BackForwardCache,Translate,OptimizationHints,MediaRouter");
// OJO: no poner --process-per-site (ver la cabecera del archivo). Ahorra ~150 MB compartiendo un
// proceso de render entre isla, barra y menú, pero en Windows la segunda ventana transparente se
// pinta opaca en blanco: sale un marco blanco alrededor del menú. Comprobado con capturas.
// Si ya hay otra isla abierta (p. ej. de una copia anterior que se quedó huérfana), salimos con código 3
// para que Nega sepa que no es un cierre normal.
if (!app.requestSingleInstanceLock()) app.exit(3);
// Si Nega (Python) se cierra de golpe, la isla y la barra se cierran también: nada de ventanas huérfanas.
const PPID = Number(arg("ppid", "0"));
if (PPID) setInterval(() => { try { process.kill(PPID, 0); } catch { app.exit(0); } }, 2000);

const ICON = path.join(__dirname, "..", "web", "phone", "icon-192.png");
// .ico con todas las medidas: Windows no usa bien un PNG para el icono de la ventana / barra
const ICO = path.join(__dirname, "..", "nega.ico");
const ICON_EXE = fs.existsSync(ICO) ? ICO : ICON;
app.setName("Nega");
app.setAppUserModelId("Nega");
const W = 680, H = 400, DOCK_H = 260, DOCK_W_SIDE = 320;
const bootDock = arg("dock", "");
const bootDockPos = arg("dock-pos", "abajo");
const bootSidePct = Number(arg("side-pct", "50"));
let win = null, islandWins = [], docks = [], tray = null, quitting = false;
let pos = arg("island-pos", "centro");
let islandMonitor = arg("island-mon", "primary");
let sideHeightPct = Number.isFinite(bootSidePct) ? Math.max(10, Math.min(90, bootSidePct)) : 50;
let islandVisible = arg("island", "1") !== "0";
let dockOn = false;
let dockAllScreens = arg("dock-all", "1") !== "0";
let dockPos = (bootDockPos === "izquierda" || bootDockPos === "derecha") ? bootDockPos : "abajo";
let dockBelow = arg("dock-below", "0") === "1";
let dockAuto = arg("dock-auto", "1") === "1";
let updateAvail = false, contentProt = false;
const ESTANTE_ROOT = path.resolve(__dirname, "..", "datos", "Estante");

const act = (body) => fetch(`${BASE}/api/local/action`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }).catch(() => {});
// Ocultar la barra de Windows y esperar a que esté hecha (máx. 700 ms).
const hideWinTaskbar = () => {
  const ctl = new AbortController();
  const t = setTimeout(() => ctl.abort(), 700);
  return fetch(`${BASE}/api/local/action`, {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ a: "hide_taskbar" }), signal: ctl.signal,
  }).catch(() => {}).finally(() => clearTimeout(t));
};
const state = () => fetch(`${BASE}/api/local/state?lite=1`).then((r) => r.json()).catch(() => null);
function postMetric(wid, label, st) {
  if (!wid) return;
  const ts = Date.now();
  const mono = (typeof performance !== "undefined" && performance.now) ? performance.now() : ts;
  fetch(`${BASE}/api/local/startup_metric`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ wid, label, state: st, ts, mono }) }).catch(() => {});
}

/* ---------- handshake de ventanas listas ----------
   Cada ventana avisa: dom -> renderer -> data (datos pintados) -> interactive.
   Solo se muestra al usuario con "data" y la barra de Windows solo se oculta
   cuando la isla y TODOS los Dock han enviado "data". */
const readyStates = new Map();
function markReady(w, st) {
  if (!w || w.isDestroyed()) return;
  let s = readyStates.get(w.id);
  if (!s) { s = new Set(); readyStates.set(w.id, s); }
  s.add(st);
  postMetric(w._wid, w._label || "win", st === "dom" ? "dom" : st);
  if (st === "data") {
    try {
      if (w === win && !islandVisible) { /* isla oculta por config */ }
      else if (!w.isVisible() && w._label === "dock" && !w._shownOnce) {
        // Primera vez: quitar la barra de Windows ANTES de enseñar la de Nega.
        // Si no, al arrancar se ven las dos a la vez y luego una desaparece.
        w._shownOnce = true;
        hideWinTaskbar().finally(() => { try { if (!w.isDestroyed()) w.showInactive(); } catch {} });
      }
      else if (!w.isVisible()) w.showInactive();
    } catch {}
  }
  if (st === "data" || st === "interactive") maybeWindowsReady();
}
let windowsReadySent = false;
function maybeWindowsReady() {
  const wins = [...islandWins, ...docks].filter((w) => w && !w.isDestroyed());
  if ((!wins.length && !islaSinHtml()) || (dockRustPuesta && !dockRustLista)) return;
  const all = wins.every((w) => (readyStates.get(w.id) || new Set()).has("data"));
  if (all && !windowsReadySent) {
    windowsReadySent = true;
    act({ a: "windows_ready" });
  }
}

/* ---------- isla ---------- */
function targetDisplays() {
  const all = screen.getAllDisplays();
  if (islandMonitor === "all") return all.length ? all : [screen.getPrimaryDisplay()];
  if (typeof islandMonitor === "string" && islandMonitor.startsWith("disp:")) {
    const idx = parseInt(islandMonitor.slice(5), 10);
    if (!Number.isNaN(idx) && all[idx]) return [all[idx]];
  }
  return [screen.getPrimaryDisplay()];
}
function dispScreenCenter(disp) {
  const b = (disp || screen.getPrimaryDisplay()).bounds;
  const dipCenter = { x: Math.round(b.x + b.width / 2), y: Math.round(b.y + b.height / 2) };
  try { return screen.dipToScreenPoint(dipCenter); } catch { return dipCenter; }
}
function placeWinOn(w, disp) {
  if (!w || !disp) return;
  const d = disp.bounds;
  let x = d.x + Math.round((d.width - W) / 2);
  let y = d.y;
  if (pos === "izquierda") x = d.x;
  else if (pos === "derecha") x = d.x + d.width - W;
  else if (pos === "centro-izq") x = d.x + Math.round(d.width * 0.25 - W / 2);
  else if (pos === "centro-der") x = d.x + Math.round(d.width * 0.75 - W / 2);
  else if (pos === "borde_izq") {
    x = d.x;
    y = Math.max(d.y, Math.min(d.y + d.height - H, Math.round(d.y + (d.height * sideHeightPct / 100) - H / 2)));
  } else if (pos === "borde_der") {
    x = d.x + d.width - W;
    y = Math.max(d.y, Math.min(d.y + d.height - H, Math.round(d.y + (d.height * sideHeightPct / 100) - H / 2)));
  }
  w.setBounds({ x, y, width: W, height: H });
  const scPt = dispScreenCenter(disp);
  const monKey = `${scPt.x},${scPt.y}`;
  if (w._monKey !== monKey) {
    w._monKey = monKey;
    try { w.webContents.executeJavaScript(`window.__setMonPt && window.__setMonPt(${scPt.x}, ${scPt.y})`).catch(() => {}); } catch {}
  }
}
function place() {
  const targets = targetDisplays();
  islandWins.forEach((w, i) => {
    try { placeWinOn(w, targets[i] || targets[0]); } catch {}
  });
}
function makeIslandWindow(disp) {
  const w = new BrowserWindow({
    width: W, height: H, transparent: true, frame: false, thickFrame: false, roundedCorners: false,
    backgroundMaterial: 'none', resizable: false, movable: false,
    minimizable: false, maximizable: false, fullscreenable: false, skipTaskbar: true, hasShadow: false,
    alwaysOnTop: true, show: false, backgroundColor: "#00000000", title: "Nega", icon: ICON_EXE,
    webPreferences: baseWebPrefs({ backgroundThrottling: false, spellcheck: false }),
  });
  w.setAlwaysOnTop(true, "screen-saver");
  w.setVisibleOnAllWorkspaces(true);
  if (contentProt) w.setContentProtection(true);
  w.setShape([{ x: Math.round((W - 260) / 2), y: 0, width: 260, height: 70 }]);
  const scPt = dispScreenCenter(disp);
  w._monKey = `${scPt.x},${scPt.y}`;
  w._wid = `isla-${Date.now()}-${Math.random().toString(36).slice(2,6)}`;
  w._label = "isla";
  postMetric(w._wid, w._label, "created");
  placeWinOn(w, disp);
  // con la isla compacta en Rust, la de Electron de SU monitor (el principal, o el elegido en
  // island_monitor) solo se ve abierta; las demás pantallas (modo «all») siguen en HTML
  const rustDisp = islandMonitor === "all" ? screen.getPrimaryDisplay() : targetDisplays()[0];
  w._rust = islaRustSirve() && !!disp && !!rustDisp && disp.id === rustDisp.id;
  w.loadURL(`${BASE}/island?mx=${scPt.x}&my=${scPt.y}&wid=${encodeURIComponent(w._wid)}&v=${BOOT_V}${w._rust ? "&rust=1" : ""}`);
  // No se muestra aqui: se muestra cuando la pagina avisa de que tiene datos ("data").
  w.webContents.on("did-finish-load", () => markReady(w, "dom"));
  w.webContents.on("did-fail-load", () => setTimeout(() => {
    try {
      const [mx, my] = String(w._monKey || "").split(",");
      const qs = (mx && my ? `?mx=${encodeURIComponent(mx)}&my=${encodeURIComponent(my)}&v=${BOOT_V}` : `?v=${BOOT_V}`) + (w._rust ? "&rust=1" : "");
      w.loadURL(`${BASE}/island${qs}`);
    } catch {}
  }, 150));
  w.on("closed", () => { islandWins = islandWins.filter((x) => x !== w); if (win === w) win = islandWins[0] || null; });
  // Si alguien cierra la isla (Windows, Alt+F4, un cierre que venga de fuera) se cierra Nega
  // entera; si el cierre normal no llega en 1,2 s, se destruye igual.
  w.on("close", (e) => {
    if (quitting) return;
    e.preventDefault();
    act({ a: "quit" });
    setTimeout(() => {
      try { if (!w.isDestroyed()) { quitting = true; w.close(); } } catch {}
    }, 1200);
  });
  return w;
}
/* La isla la dibuja Rust: la ventana HTML (~40 MB, más lo que ocupa en la gráfica) solo se crea para
   lo que Rust no sabe hacer, la imagen de la cámara, y se cierra al poco de terminar. Con la isla en
   los lados, en todas las pantallas o con el núcleo caído, vuelve a estar siempre, como antes. */
let htmlPedida = false, htmlSueltaT = null;
const islaSinHtml = () => islaRustSirve() && islandMonitor !== "all";
function conIslaHtml(js) {
  htmlPedida = true;
  clearTimeout(htmlSueltaT);
  if (!islandWins.length) syncIslands();
  const w = islandWins.find((x) => x._rust && !x.isDestroyed()) || islandWins[0];
  if (!w) return;
  let quedan = 80; // hasta 8 s para que la página esté pintada
  const prueba = () => {
    if (w.isDestroyed()) return;
    if ((readyStates.get(w.id) || new Set()).has("data")) { w.webContents.executeJavaScript(js).catch(() => {}); soltarIslaHtml(); }
    else if (--quedan > 0) setTimeout(prueba, 100);
    else soltarIslaHtml();
  };
  prueba();
}
function soltarIslaHtml() {
  clearTimeout(htmlSueltaT);
  htmlSueltaT = setTimeout(() => {
    if (islaHtmlAbierta) return; // al cerrarse avisa con «mostrar» y se vuelve a contar
    htmlPedida = false;
    if (islaSinHtml() && islandWins.length) syncIslands();
  }, 30000);
}
function syncIslands() {
  windowsReadySent = false;
  const targets = islaSinHtml() && !htmlPedida ? [] : targetDisplays();
  while (islandWins.length > targets.length) {
    const extra = islandWins.pop();
    try { if (extra && !extra.isDestroyed()) extra.destroy(); } catch {}
  }
  while (islandWins.length < targets.length) {
    const w = makeIslandWindow(targets[islandWins.length]);
    islandWins.push(w);
  }
  win = islandWins[0] || null;
  place();
}
function createIsland() {
  syncIslands();
}

/* ---------- barra de tareas ---------- */
function dockGeom(i) {
  const disps = dockAllScreens ? screen.getAllDisplays() : [screen.getPrimaryDisplay()];
  const b = (disps[i] || screen.getPrimaryDisplay()).bounds;
  return dockPos === "izquierda"
    ? { x: b.x, y: b.y, width: DOCK_W_SIDE, height: b.height }
    : dockPos === "derecha"
    ? { x: b.x + b.width - DOCK_W_SIDE, y: b.y, width: DOCK_W_SIDE, height: b.height }
    : { x: b.x, y: b.y + b.height - DOCK_H, width: b.width, height: DOCK_H };
}
function placeDocks() {
  const disps = dockAllScreens ? screen.getAllDisplays() : [screen.getPrimaryDisplay()];
  docks.forEach((d, i) => {
    const disp = disps[i] || screen.getPrimaryDisplay();
    d.setBounds(dockGeom(i));
    const scPt = dispScreenCenter(disp);
    const monKey = `${scPt.x},${scPt.y}`;
    if (d._monKey !== monKey) {
      d._monKey = monKey;
      try { d.webContents.executeJavaScript(`window.__setMonPt && window.__setMonPt(${scPt.x}, ${scPt.y})`).catch(() => {}); } catch {}
    }
  });
}
// Windows mueve las ventanas para que quepan en el área de trabajo cuando la barra reserva su hueco:
// la barra de Nega vuelve siempre a su sitio, pegada al borde de la pantalla.
function keepDocksInPlace() {
  if (!dockOn) return;
  docks.forEach((d, i) => {
    try {
      const g = dockGeom(i), c = d.getBounds();
      if (c.x !== g.x || c.y !== g.y || c.width !== g.width || c.height !== g.height) d.setBounds(g);
    } catch {}
  });
}
// Cada 400 ms y en cuanto la ventana se mueve: si Explorer reclama su hueco al entrar a Windows,
// la barra vuelve a su sitio en el mismo instante en vez de quedarse subida 3 s.
setInterval(keepDocksInPlace, 400);
function createDocks() {
  if (docks.length || dockRustPuesta) return;
  windowsReadySent = false;
  if (dockRustSirve()) {
    dockRustPuesta = true; dockRustLista = false;
    if (menuRustOrden(dockAllScreens ? "barra crear" : "barra crear una")) {
      // si en 12 s no ha pintado nada, vuelve la barra de siempre
      const intento = ++dockRustIntento;
      setTimeout(() => { if (dockRustPuesta && !dockRustLista && intento === dockRustIntento) dockRustFuera("no llegó a pintar"); }, 12000);
      return;
    }
    dockRustPuesta = false;
  }
  const targets = dockAllScreens ? screen.getAllDisplays() : [screen.getPrimaryDisplay()];
  for (const disp of targets) {
    const b = disp.bounds;
    const scPt = dispScreenCenter(disp);
    const geom = dockPos === "izquierda"
      ? { x: b.x, y: b.y, width: DOCK_W_SIDE, height: b.height }
      : dockPos === "derecha"
      ? { x: b.x + b.width - DOCK_W_SIDE, y: b.y, width: DOCK_W_SIDE, height: b.height }
      : { x: b.x, y: b.y + b.height - DOCK_H, width: b.width, height: DOCK_H };
    const d = new BrowserWindow({
      ...geom,
      transparent: true, frame: false, thickFrame: false, roundedCorners: false, backgroundMaterial: 'none',
      resizable: false, movable: false,
      minimizable: false, maximizable: false, fullscreenable: false, skipTaskbar: true, hasShadow: false,
      alwaysOnTop: true, show: false, backgroundColor: "#00000000", title: "Nega · barra", icon: ICON_EXE,
      // sin frenar temporizadores: escondida por un juego tiene que seguir enterándose de cuándo salir
      webPreferences: baseWebPrefs({ backgroundThrottling: false, spellcheck: false }),
    });
    d._monKey = `${scPt.x},${scPt.y}`;
    d._wid = `dock-${Date.now()}-${Math.random().toString(36).slice(2,6)}`;
    d._label = "dock";
    postMetric(d._wid, d._label, "created");
    d.setAlwaysOnTop(!dockBelow, dockBelow ? "normal" : "screen-saver");
    if (contentProt) d.setContentProtection(true);
    d.setShape([{ x: 0, y: 0, width: 1, height: 1 }]);
    const dockUrl = `${BASE}/dock?mx=${scPt.x}&my=${scPt.y}&pos=${encodeURIComponent(dockPos)}&wid=${encodeURIComponent(d._wid)}&v=${BOOT_V}`;
    d.loadURL(dockUrl);
    // No se muestra aqui: se muestra cuando el renderer avisa de que tiene datos ("data").
    d.webContents.on("did-finish-load", () => markReady(d, "dom"));
    d.webContents.on("did-fail-load", () => setTimeout(() => {
      try { if (dockOn && !d.isDestroyed()) d.loadURL(dockUrl); } catch {}
    }, 150));
    d.on("closed", () => { docks = docks.filter((x) => x !== d); });
    // Windows mueve la ventana al cambiar el área de trabajo: volver a su borde al instante.
    d.on("move", () => {
      try {
        const g = dockGeom(docks.indexOf(d)), c = d.getBounds();
        if (c.x !== g.x || c.y !== g.y) d.setBounds(g);
      } catch {}
    });
    docks.push(d);
  }
}
/* ---------- barra de tareas nativa (Rust) ----------
   La dibuja el mismo proceso del menú. Solo abajo: en los lados sigue la de Electron. Si falla o se
   cae 3 veces, vuelve la barra HTML sola. */
const DOCK_RUST = process.argv.includes("--dock-rust");
let dockRustPuesta = false, dockRustLista = false, dockRustMal = false, dockRustIntento = 0;
const dockRustSirve = () => DOCK_RUST && !!MENU_RUST_EXE && !dockRustMal && menuRustFallos < 3 && dockPos === "abajo";
function dockRustFuera(motivo) {
  dockRustMal = true; dockRustPuesta = false;
  diag(`barra Rust: ${motivo}; vuelve la de Electron`);
  if (menuRust) menuRustOrden("barra quitar");
  if (dockOn) createDocks();
}
function dockRustDice(resto) {
  const [que, ...mas] = resto.split(" ");
  if (que === "lista") {
    if (!dockRustPuesta) return;
    dockRustLista = true;
    hideWinTaskbar().finally(maybeWindowsReady);
  } else if (que === "fallo") { if (dockRustPuesta) dockRustFuera("sin Direct2D"); }
  else if (que === "inicio") toggleStart();
  else if (que === "ajustes") openSettings(mas[0] === "update" ? "update" : "");
  else if (que === "isla") openIslandTab(mas[0]);
  else if (que === "salir") act({ a: "quit" });
}
function setDock(on) {
  dockOn = on;
  if (!on && dockRustPuesta) { dockRustPuesta = false; dockRustLista = false; menuRustOrden("barra quitar"); }
  if (on) createDocks();
  else {
    for (const d of docks) { try { d.destroy(); } catch {} }
    docks = [];
  }
  refreshTray();
}

/* ---------- mensajes de las páginas ---------- */
// Mientras se arrastra un archivo la barra no se reafirma encima de todo: si se sube cada 3 s,
// tapa la miniatura del archivo y se ve raro. La miniatura sube ella sola.
let dockDragUntil = 0;
ipcMain.on("dock-drag", (e, on) => {
  if (!isLocalSender(e)) return;
  dockDragUntil = on ? Date.now() + 4000 : 0;
});
ipcMain.on("shape", (e, r) => {
  if (!isLocalSender(e)) return;
  const w = BrowserWindow.fromWebContents(e.sender);
  if (!w || !r) return;
  try { w.setShape(Array.isArray(r) ? r : [r]); } catch {}
});
ipcMain.on("mouse", () => {});
ipcMain.on("win-ready", (e, st) => {
  if (!isLocalSender(e)) return;
  const w = BrowserWindow.fromWebContents(e.sender);
  if (!w) return;
  const s = String(st || "");
  if (!["dom", "renderer", "data", "interactive"].includes(s)) return;
  markReady(w, s);
});
ipcMain.on("focus", (e, on) => {
  if (!isLocalSender(e)) return;
  const w = BrowserWindow.fromWebContents(e.sender) || win;
  if (!w) return;
  if (on) w.focus(); else w.blur();
});
ipcMain.on("pos", (e, p) => {
  if (!isLocalSender(e) || !ALLOWED_POS.has(String(p || ""))) return;
  pos = String(p);
  place();
});
ipcMain.on("island-config", (e, cfg) => { if (isLocalSender(e) && cfg && typeof cfg === "object") aplicarIsla(cfg); });
function aplicarIsla(cfg) {
  const rawPos = String(cfg.pos || pos);
  const nextPos = ALLOWED_POS.has(rawPos) ? rawPos : pos;
  const rawMon = String(cfg.monitor || islandMonitor);
  const nextMon = (rawMon === "primary" || rawMon === "all" || /^disp:\d+$/.test(rawMon)) ? rawMon : islandMonitor;
  const nextSh = Number.isFinite(+cfg.sideHeightPct) ? Math.max(10, Math.min(90, +cfg.sideHeightPct)) : sideHeightPct;
  const monChanged = nextMon !== islandMonitor;
  const sirvePrev = islaRustSirve();
  const posChanged = nextPos !== pos || nextSh !== sideHeightPct;
  pos = nextPos; islandMonitor = nextMon; sideHeightPct = nextSh;
  // a los lados y en los bordes solo sabe ponerse la isla de Electron: se cambia de una a otra
  if (sirvePrev !== islaRustSirve()) { islaHtmlAbierta = false; menuRustOrden(islaRustSirve() ? "isla mostrar" : "isla ocultar"); }
  if (monChanged || sirvePrev !== islaRustSirve()) {
    // con la isla Rust, la ventana HTML que hace de isla abierta cambia de monitor: se rehace
    // para que ?rust=1 quede en la ventana del monitor nuevo y no en la anterior
    if (ISLA_RUST) {
      if (islaRustSirve()) menuRustOrden("isla mostrar");
      for (const w of islandWins) { try { if (!w.isDestroyed()) w.destroy(); } catch {} }
      islandWins = [];
      syncIslands();
    } else syncIslands();
  } else if (posChanged) place();
}
ipcMain.on("visible", (e, v) => {
  if (!isLocalSender(e)) return;
  const senderWin = BrowserWindow.fromWebContents(e.sender);
  if (senderWin && !senderWin.isDestroyed()) {
    try {
      if (v && !senderWin.isVisible()) {
        senderWin.showInactive();
        // Al volver a enseñarla (tras un juego a pantalla completa) Chromium a veces no repinta
        // una ventana transparente: quedaba visible pero vacía. Se fuerza el repintado.
        const wc = senderWin.webContents;
        try { wc.invalidate(); } catch {}
        setTimeout(() => { try { if (!senderWin.isDestroyed()) wc.invalidate(); } catch {} }, 120);
      }
      if (!v && senderWin.isVisible()) senderWin.hide();
    } catch {}
    islandVisible = islandWins.some((w) => { try { return !w.isDestroyed() && w.isVisible(); } catch { return false; } });
    refreshTray();
    return;
  }
  islandVisible = !!v;
  for (const w of islandWins) {
    try {
      if (v && !w.isVisible()) w.showInactive();
      if (!v && w.isVisible()) w.hide();
    } catch {}
  }
  refreshTray();
});
ipcMain.on("dock-state", (e, on, allScreens, dPos, dBelow, dAuto) => { if (isLocalSender(e)) aplicarDock(on, allScreens, dPos, dBelow, dAuto); });
function aplicarDock(on, allScreens, dPos, dBelow, dAuto) {
  const all = allScreens !== false;
  const nextPos = (dPos === "izquierda" || dPos === "derecha") ? dPos : "abajo";
  const nextBelow = !!dBelow;
  dockAuto = !!dAuto;
  if (nextBelow !== dockBelow) {
    dockBelow = nextBelow;
    for (const d of docks) { try { d.setAlwaysOnTop(!dockBelow, dockBelow ? "normal" : "screen-saver"); } catch {} }
  }
  if (on !== dockOn || (on && (all !== dockAllScreens || nextPos !== dockPos))) {
    dockAllScreens = all;
    dockPos = nextPos;
    if (dockOn && on) { setDock(false); setDock(true); }
    else setDock(on);
  }
}
/* Los ajustes que la página de la isla iba pasando a esta ventana: sin página, se leen aquí. */
let ultimoOpenSeq = 0;
function aplicarEstado(s) {
  aplicarIsla({ pos: s.islandPos || "centro", monitor: s.islandMonitor || "primary", sideHeightPct: s.sideHeightPct ?? 50 });
  aplicarDock(!!s.dock, s.dockAllScreens !== false, s.dockPos || "abajo", !!s.dockBelow, !!(s.dockAutohide || s.dockAutohideMode === "always"));
  if (!!s.hideInCapture !== contentProt) aplicarCaptura(!!s.hideInCapture);
  const ve = s.island !== false;
  if (ve !== islandVisible) { islandVisible = ve; refreshTray(); }
  if (s.openTab && s.openTab.seq && s.openTab.seq !== ultimoOpenSeq) { ultimoOpenSeq = s.openTab.seq; openIslandTab(s.openTab.tab); }
}
ipcMain.on("drag-out", (e, file) => {
  if (!isLocalSender(e)) return;
  try {
    const raw = String(file || "").trim();
    if (!raw) return;
    const rp = fs.realpathSync(raw);
    const estReal = fs.existsSync(ESTANTE_ROOT) ? fs.realpathSync(ESTANTE_ROOT) : ESTANTE_ROOT;
    if (!rp.toLowerCase().startsWith(estReal.toLowerCase() + path.sep)) return;
    if (!fs.statSync(rp).isFile()) return;
    const icon = nativeImage.createFromPath(ICON).resize({ width: 48 });
    e.sender.startDrag({ file: rp, icon });
  } catch {}
});
ipcMain.handle("icon", async (e, p) => {
  if (!isLocalSender(e)) return null;
  const s = String(p || "").trim();
  if (!s || s.startsWith("\\\\") || !path.isAbsolute(s) || s.includes("..")) return null;
  try { return (await app.getFileIcon(s, { size: "large" })).toDataURL(); } catch { return null; }
});
ipcMain.on("app-menu", (e, item) => {
  if (!isLocalSender(e) || !item || typeof item !== "object") return;
  const tpl = [];
  if (Number.isInteger(item.hwnd) && item.hwnd > 0) tpl.push({ label: "Cerrar ventana", click: () => act({ a: "closewin", hwnd: item.hwnd }) });
  if (typeof item.launch === "string" && item.launch && !item.launch.startsWith("\\\\")) tpl.push({ label: "Abrir otra ventana", click: () => act({ a: "launch", path: item.launch }) });
  if (typeof item.pinned === "string" && item.pinned) tpl.push({ label: "Quitar de la barra", click: () => act({ a: "unpin", path: item.pinned }) });
  else if (typeof item.exe === "string" && item.exe && !item.exe.startsWith("\\\\")) tpl.push({ label: "Fijar en la barra", click: () => act({ a: "pin", path: item.exe, exe: item.exe, name: String(item.name || "").slice(0, 60) }) });
  if (!tpl.length) return;
  Menu.buildFromTemplate(tpl).popup({ window: BrowserWindow.fromWebContents(e.sender) });
});
ipcMain.on("quit", (e) => { if (isLocalSender(e)) act({ a: "quit" }); });

/* ---------- ventana de ajustes ---------- */
let settings = null;
function openSettings(opt) {
  const url = `${BASE}/ajustes` + (opt === "update" ? "?upd=1" : "");
  if (settings) { settings.show(); settings.focus(); if (opt === "update") settings.loadURL(url); return; }
  settings = new BrowserWindow({
    width: 980, height: 680, minWidth: 820, minHeight: 520, frame: false, backgroundColor: "#0a0a0b", title: "Nega · Ajustes",
    icon: ICON_EXE, show: false, webPreferences: baseWebPrefs({ spellcheck: false }),
  });
  /* Tras actualizar, la isla arranca ANTES que el servidor y Ajustes se abría sola contra un
     servidor que aún no escuchaba: la carga fallaba y se quedaba una ventana negra sin marco
     que no se podía cerrar. Ahora se reintenta hasta que el servidor responde (máx. ~60 s) y,
     si nunca responde, la ventana se cierra sola. */
  const sw = settings;
  let tries = 0, failedNow = false;
  sw.webContents.on("did-fail-load", (_e, code, _desc, _u, isMain) => {
    if (!isMain || code === -3 || sw.isDestroyed()) return;  // -3 = carga cancelada por otra
    failedNow = true;
    if (++tries > 80) { try { sw.destroy(); } catch {} return; }
    setTimeout(() => { try { if (!sw.isDestroyed()) sw.loadURL(url); } catch {} }, 750);
  });
  sw.webContents.on("did-start-loading", () => { failedNow = false; });
  sw.webContents.on("did-stop-loading", () => { try { if (!failedNow && !sw.isDestroyed() && !sw.isVisible()) sw.show(); } catch {} });
  settings.loadURL(url);
  settings.once("ready-to-show", () => { if (!tries) settings.show(); });
  settings.on("closed", () => { settings = null; });
}
ipcMain.on("open-settings", (e, opt) => { if (isLocalSender(e)) openSettings(opt === "update" ? "update" : ""); });
let agentWin = null;
function openAgent() {
  toggleNotch();
}
let notchWin = null;
function placeNotchWin(anchor) {
  if (!notchWin || notchWin.isDestroyed()) return;
  const targets = targetDisplays();
  const disp = targets[0] || screen.getPrimaryDisplay();
  const d = disp.bounds;
  const nw = 348, nh = 440;
  let x, y = d.y + 6;
  if (anchor && Number.isFinite(anchor.right)) {
    const iw = win && !win.isDestroyed() ? win.getBounds() : { x: d.x, y: d.y };
    const absRight = iw.x + anchor.right;
    const absTop = iw.y + Math.max(4, anchor.top || 6);
    x = absRight + 12;
    y = Math.max(d.y + 4, Math.min(d.y + d.height - nh, absTop));
    if (x + nw > d.x + d.width - 8) {
      x = Math.max(d.x + 8, iw.x + (anchor.left || 0) - nw - 12);
    }
  } else {
    x = Math.min(d.x + d.width - nw - 12, d.x + Math.round(d.width / 2) + 224);
  }
  notchWin.setBounds({ x: Math.round(x), y: Math.round(y), width: nw, height: nh });
}
function toggleNotch(anchor) {
  if (notchWin && !notchWin.isDestroyed()) {
    try { notchWin.webContents.executeJavaScript("window.__notchExit && window.__notchExit()").catch(() => {}); } catch {}
    setTimeout(() => { try { if (notchWin && !notchWin.isDestroyed()) { notchWin.destroy(); notchWin = null; } } catch {} }, 220);
    return;
  }
  notchWin = new BrowserWindow({
    width: 348, height: 440, transparent: true, frame: false, thickFrame: false, roundedCorners: false,
    backgroundMaterial: 'none', resizable: false, movable: false,
    skipTaskbar: true, alwaysOnTop: true, show: false, hasShadow: false, backgroundColor: "#00000000",
    title: "Nega", icon: ICON_EXE,
    webPreferences: baseWebPrefs({ backgroundThrottling: false, spellcheck: false }),
  });
  notchWin.setAlwaysOnTop(true, "screen-saver");
  notchWin.setVisibleOnAllWorkspaces(true);
  if (contentProt) notchWin.setContentProtection(true);
  notchWin.setShape([{ x: 0, y: 0, width: 348, height: 440 }]);
  placeNotchWin(anchor);
  notchWin.loadURL(`${BASE}/agent-ui`);
  notchWin.once("ready-to-show", () => { try { notchWin.show(); notchWin.focus(); } catch {} });
  notchWin.on("closed", () => { notchWin = null; });
}
ipcMain.on("open-agent", (e) => { if (isLocalSender(e)) toggleNotch(); });
ipcMain.on("open-island-tab", (e, tab) => { if (isLocalSender(e)) openIslandTab(tab); });
function openIslandTab(tab) {
  const rawTab = String(tab || "notifs");
  const safeTab = ALLOWED_TABS.has(rawTab) ? rawTab : "notifs";
  const t = JSON.stringify(safeTab);
  // estas pestañas las dibuja Rust, salvo que la isla HTML ya esté abierta
  if (islaRustSirve() && ISLA_RUST_TABS.has(safeTab) && !islaHtmlAbierta && menuRustVivo()) { menuRustOrden(`isla abrir ${safeTab}`); return; }
  if (safeTab === "settings") { openSettings(); return; }
  if (islaSinHtml() && !islaHtmlAbierta && menuRustVivo()) { menuRustOrden(safeTab === "media" ? "isla abrir music" : "isla abrir"); return; }
  const w = islandWins[0];
  if (w && !w.isDestroyed()) {
    try { w.show(); w.focus(); } catch {}
    w.webContents.executeJavaScript(`window.__openTab && window.__openTab(${t})`).catch(() => {});
  }
}
ipcMain.on("toggle-notch", (e, anchor) => { if (isLocalSender(e)) toggleNotch(anchor); });
ipcMain.on("close-notch", (e) => {
  if (!isLocalSender(e)) return;
  if (notchWin && !notchWin.isDestroyed()) {
    try { notchWin.destroy(); } catch {}
    notchWin = null;
  }
});
ipcMain.on("notch-shape", (e, rects) => {
  if (!isLocalSender(e) || !notchWin || notchWin.isDestroyed()) return;
  try {
    const arr = (Array.isArray(rects) ? rects : [rects]).filter((r) => r && r.width > 0 && r.height > 0);
    if (arr.length) notchWin.setShape(arr.map((r) => ({ x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height) })));
  } catch {}
});
ipcMain.on("content-protection", (e, on) => { if (isLocalSender(e)) aplicarCaptura(on); });
function aplicarCaptura(on) {
  contentProt = !!on;
  if (menuRust) menuRustOrden(`proteger ${contentProt ? 1 : 0}`);
  for (const w of islandWins) { try { if (!w.isDestroyed()) w.setContentProtection(contentProt); } catch {} }
  for (const d of docks) { try { if (!d.isDestroyed()) d.setContentProtection(contentProt); } catch {} }
  try { if (notchWin && !notchWin.isDestroyed()) notchWin.setContentProtection(contentProt); } catch {}
  try { if (start && !start.isDestroyed()) start.setContentProtection(contentProt); } catch {}
}

/* ---------- menú de Inicio de Nega (creación perezosa para ahorrar RAM/GPU) ---------- */
let start = null, startHiddenAt = 0, startShownAt = 0, startDestroyTimer = null;
function scheduleStartCleanup() {
  clearTimeout(startDestroyTimer);
  startDestroyTimer = setTimeout(() => {
    try { if (start && !start.isVisible()) { start.destroy(); start = null; } } catch {}
  }, 90000);
}
function createStart() {
  start = new BrowserWindow({
    // thickFrame: false quita el marco de Windows (WS_THICKFRAME). Con él, Windows 11 pintaba su
    // borde claro alrededor de la ventana y el menú salía con una franja blanca de 8-12 px.
    width: 660, height: 700, transparent: true, frame: false, thickFrame: false, roundedCorners: false,
    backgroundMaterial: 'none', resizable: true, maximizable: false, movable: false, skipTaskbar: true,
    alwaysOnTop: true, show: false, backgroundColor: "#00000000", title: "Nega · Inicio", hasShadow: false, icon: ICON_EXE,
    webPreferences: baseWebPrefs({ spellcheck: false }),
  });
  start._ready = false;
  start._wantShow = false;
  start.once("ready-to-show", () => { if (start) start._ready = true; });
  start.setAlwaysOnTop(true, "screen-saver", 1);
  if (contentProt) start.setContentProtection(true);
  start.loadURL(`${BASE}/start`);
  start.on("blur", () => {
    if (Date.now() - startShownAt < 350) return;
    if (start && start.isVisible()) { start.hide(); startHiddenAt = Date.now(); scheduleStartCleanup(); }
  });
  start.on("closed", () => { clearTimeout(startDestroyTimer); start = null; });
}
/* Dónde va el menú: centrado en la pantalla de la barra que lo pidió y apoyado ENCIMA de la barra
   de Nega (nunca debajo ni tapado por ella). En píxeles lógicos (DIP), los mismos que usa el menú
   en Rust, que no es «DPI aware» y Windows le da esas mismas coordenadas en cada monitor. */
function startRect(e) {
  let srcWin = null;
  try { srcWin = e && e.sender ? BrowserWindow.fromWebContents(e.sender) : null; } catch {}
  const d = srcWin ? screen.getDisplayMatching(srcWin.getBounds()) : screen.getPrimaryDisplay();
  const dockReserve = dockOn && !dockBelow && dockPos === "abajo" ? 62 : 0;
  const bottom = Math.min(d.workArea.y + d.workArea.height, d.bounds.y + d.bounds.height - dockReserve);
  const avail = bottom - d.workArea.y;
  const h = Math.min(700, Math.max(360, avail - 4));
  const w = Math.min(660, Math.max(340, d.workArea.width - 16));
  const x = Math.max(d.bounds.x, Math.min(d.bounds.x + d.bounds.width - w, d.bounds.x + Math.round((d.bounds.width - w) / 2)));
  const y = Math.max(d.bounds.y, Math.min(d.bounds.y + d.bounds.height - h, Math.max(d.workArea.y, bottom - h)));
  return { x, y, width: w, height: h };
}

/* ---------- menú de Inicio nativo (Rust) ----------
   Un proceso de ~4 MB que vive escondido y se abre al instante; el de Electron cuesta 100-145 MB.
   Si no está compilado, si se cae más de 3 veces o si se apaga en Ajustes (menu_rust), se usa el
   menú HTML de siempre, sin que el usuario note nada. */
const MENU_RUST_EXE = arg("menu-rust", "");
/* Isla compacta en Rust (en pruebas, island_rust en la configuración). El mismo proceso del menú
   la dibuja; un clic en ella abre la isla de Electron, que al cerrarse le devuelve el relevo. */
const ISLA_RUST = !!MENU_RUST_EXE && process.argv.includes("--isla-rust");
let menuRust = null, menuRustFallos = 0;
/* La compacta la dibuja Rust si no se ha caído 3 veces y la isla está en una de las posiciones centradas. */
function islaRustSirve() { return ISLA_RUST && menuRustFallos < 3 && pos.startsWith("centro"); }
function menuRustVivo() {
  if (menuRust && menuRust.exitCode === null && !menuRust.killed && menuRust.stdin && menuRust.stdin.writable) return menuRust;
  if (!MENU_RUST_EXE || menuRustFallos >= 3) return null;
  try {
    const { spawn } = require("child_process");
    const env = ISLA_RUST ? { ...process.env, NEGA_ISLA_RUST: "1" } : process.env;
    const p = spawn(MENU_RUST_EXE, ["--ui", "--port", PORT], { stdio: ["pipe", "pipe", "ignore"], windowsHide: true, env });
    // el menú pide por su salida lo que solo puede hacer Electron (abrir el asistente)
    let resto = "";
    p.stdout.on("data", (buf) => {
      resto += buf.toString("utf8");
      let i;
      while ((i = resto.indexOf("\n")) >= 0) {
        const linea = resto.slice(0, i).trim();
        resto = resto.slice(i + 1);
        if (linea.startsWith("barra ")) { try { dockRustDice(linea.slice(6)); } catch {} }
        if (linea === "agente") { try { toggleNotch(); } catch {} }
        if (linea === "isla abrir" || linea.startsWith("isla abrir ")) {
          const tab = linea.slice("isla abrir".length).trim();
          conIslaHtml(`window.__rustAbrir && window.__rustAbrir(${JSON.stringify(tab)})`);
        }
      }
    });
    p.on("error", () => { menuRustFallos++; if (menuRust === p) menuRust = null; });
    p.on("exit", (code) => {
      if (code) menuRustFallos++;
      if (menuRust === p) menuRust = null;
      // la isla Rust tiene que estar siempre: se vuelve a lanzar (como mucho 3 caídas)
      if (ISLA_RUST && menuRustFallos >= 3 && !quitting) {
        // ya no vuelve: la isla de Electron se queda con todo (antes no quedaba ninguna)
        islaHtmlAbierta = false;
        for (const w of islandWins) { try { if (!w.isDestroyed()) w.destroy(); } catch {} }
        islandWins = [];
        try { syncIslands(); } catch {}
      }
      if (ISLA_RUST && !dockRustPuesta) setTimeout(() => { try { menuRustVivo(); } catch {} }, 800);
      // y la barra también: se vuelve a poner, o regresa la de Electron si ya van 3 caídas
      if (dockRustPuesta && !quitting) {
        dockRustPuesta = false; dockRustLista = false;
        setTimeout(() => { try { if (dockOn) createDocks(); } catch {} }, menuRustFallos < 3 ? 300 : 0);
      }
    });
    p.stdin.on("error", () => {});
    menuRust = p;
    if (contentProt) p.stdin.write("proteger 1\n");
    // si se ha vuelto a lanzar con la isla de Electron abierta, la de Rust espera su turno
    if (ISLA_RUST && (islaHtmlAbierta || !islaRustSirve())) p.stdin.write("isla ocultar\n");
    return p;
  } catch { menuRustFallos++; return null; }
}
function menuRustOrden(linea) {
  const p = menuRustVivo();
  if (!p) return false;
  try { p.stdin.write(linea + "\n"); return true; } catch { return false; }
}

function toggleStart(e) {
  if (MENU_RUST_EXE && menuRustFallos < 3) {
    const r = startRect(e);
    // el menú Rust trabaja en píxeles reales (nítido en monitores al 125 %): se le pasa la esquina convertida
    let p = { x: r.x, y: r.y };
    try { p = screen.dipToScreenPoint(p); } catch {}
    if (menuRustOrden(`menu alternar ${p.x} ${p.y} ${r.width} ${r.height}`)) return;
  }
  clearTimeout(startDestroyTimer);
  const isNew = !start || start.isDestroyed();
  if (isNew) createStart();
  if (start.isVisible()) {
    // segundo clic de un doble clic: el menú se queda abierto (antes se abría y se cerraba al momento)
    if (Date.now() - startShownAt < 450) return;
    start._wantShow = false; start.hide(); startHiddenAt = Date.now(); scheduleStartCleanup(); return;
  }
  if (Date.now() - startHiddenAt < 300) return; // el clic que lo cerró al perder el foco
  const rect = startRect(e);
  const showIt = () => {
    if (!start || start.isDestroyed()) return;
    start._wantShow = false;
    try { start.setBounds(rect); } catch {}
    startShownAt = Date.now();
    try { start.setAlwaysOnTop(true, "screen-saver", 1); } catch {}
    start.show();
    try { start.moveTop(); } catch {}
    start.focus();
    start.webContents.executeJavaScript("window.dispatchEvent(new Event('focus'))").catch(() => {});
    // En Windows, si el monitor tiene otra escala (125 %, 150 %), el setBounds que se hace
    // antes de enseñar la ventana se pierde y el menú salía centrado en la pantalla
    // equivocada. Se repite cuando la ventana ya está en su monitor.
    const apply = () => { try { if (start && !start.isDestroyed() && start.isVisible()) start.setBounds(rect); } catch {} };
    setTimeout(apply, 50);
    setTimeout(apply, 220);
  };
  if (!start._ready) {
    if (!start._wantShow) {
      start._wantShow = true;
      start.once("ready-to-show", showIt);
    }
  } else {
    showIt();
  }
}
ipcMain.on("toggle-start", (e) => { if (isLocalSender(e)) toggleStart(e); });
const ISLA_RUST_TABS = new Set(["music", "notifs", "controls", "launcher", "activity", "remind", "clip", "shelf", "phone", "widgets", "calls"]);
let islaHtmlAbierta = false; // la isla abierta de Electron tiene el relevo
ipcMain.on("rust-isla", (e, orden) => {
  if (!isLocalSender(e) || !islaRustSirve()) return;
  if (typeof orden === "string" && orden.startsWith("relevo ") && ISLA_RUST_TABS.has(orden.slice(7))) { islaHtmlAbierta = false; menuRustOrden(`isla ${orden}`); soltarIslaHtml(); }
  else if (orden === "mostrar" || orden === "ocultar") { islaHtmlAbierta = orden === "ocultar"; menuRustOrden(`isla ${orden}`); if (!islaHtmlAbierta) soltarIslaHtml(); }
  else if (orden === "abrir music") menuRustOrden("isla abrir");
  else if (typeof orden === "string" && orden.startsWith("abrir ") && ISLA_RUST_TABS.has(orden.slice(6))) menuRustOrden(`isla ${orden}`);
});
ipcMain.on("hide-start", (e) => {
  if (!isLocalSender(e)) return;
  if (menuRust) menuRustOrden("menu ocultar");
  if (start) { start.hide(); startHiddenAt = Date.now(); scheduleStartCleanup(); }
});

/* ---------- icono en la bandeja (iconos ocultos) ---------- */
function refreshTray() {
  if (!tray) return;
  tray.setToolTip(updateAvail ? "Nega · Actualización lista" : "Nega");
  const items = [{ label: "Nega", enabled: false }];
  if (updateAvail) items.push({ label: "Actualización lista · Actualizar en Ajustes", click: openSettings });
  items.push(
    { type: "separator" },
    { label: "Nega (Asistente)", click: () => toggleNotch() },
    { label: "Ajustes", click: openSettings },
    { label: "Panel web (vincular, archivos)", click: () => act({ a: "openpanel" }) },
    { label: "Mostrar la isla", type: "checkbox", checked: islandVisible, click: (m) => act({ a: "island", on: m.checked }) },
    { label: "Barra de tareas de Nega", type: "checkbox", checked: dockOn, click: (m) => { act({ a: "dock", on: m.checked }); setDock(m.checked); } },
    { type: "separator" },
    { label: "Salir de Nega", click: () => act({ a: "quit" }) }
  );
  tray.setContextMenu(Menu.buildFromTemplate(items));
}
function createTray() {
  tray = new Tray(nativeImage.createFromPath(ICON).resize({ width: 16, height: 16 }));
  tray.setToolTip("Nega");
  tray.on("click", openSettings);
  refreshTray();
}

app.on("web-contents-created", (_e, contents) => {
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  contents.on("will-navigate", (ev, url) => {
    if (!isLocalUrl(url)) ev.preventDefault();
  });
  contents.on("will-attach-webview", (ev) => ev.preventDefault());
});

app.whenReady().then(async () => {
  // el menú de Inicio nativo se arranca escondido al poco de abrir, así el primer clic ya es instantáneo
  if (MENU_RUST_EXE) setTimeout(() => menuRustVivo(), 1500);
  // Solo la app local puede pedir permisos, y solo cámara/micro (vista previa de Llamada)
  session.defaultSession.setPermissionRequestHandler((wc, perm, cb) => {
    const url = wc ? wc.getURL() : "";
    cb(perm === "media" && isLocalUrl(url));
  });
  session.defaultSession.setPermissionCheckHandler((_wc, perm, origin) => {
    return perm === "media" && isLocalUrl(origin);
  });
  session.defaultSession.webRequest.onHeadersReceived((details, cb) => {
    const hdrs = { ...(details.responseHeaders || {}) };
    if (isLocalUrl(details.url)) {
      hdrs["Content-Security-Policy"] = [LOCAL_CSP];
    }
    cb({ responseHeaders: hdrs });
  });
  createIsland();
  if (ISLA_RUST) menuRustVivo(); // la isla Rust tiene que estar desde el arranque
  if (bootDock === "1") setDock(true);
  createTray();
  session.defaultSession.clearCache().catch(() => {});
  state().then((s) => {
    if (s && bootDock === "" && s.dock) setDock(true);
    if (s && s.update && !!s.update.available !== updateAvail) { updateAvail = !!s.update.available; refreshTray(); }
  }).catch(() => {});
  if (process.argv.includes("--open-settings")) openSettings();
  // Nega ajusta el área de trabajo de Windows (para que maximizar llene la pantalla), y eso
  // dispara display-metrics-changed aunque ningún monitor cambie. Antes cada aviso recargaba
  // las barras: subían y bajaban durante el primer minuto del arranque. Ahora solo se actúa
  // si cambian de verdad los monitores, su tamaño o su escala.
  const dispSig = () => JSON.stringify(screen.getAllDisplays().map((d) => [d.id, d.bounds, d.scaleFactor]));
  const dispScales = (s) => JSON.parse(s).map((d) => d[2]).join(",");
  let lastDispSig = dispSig();
  for (const ev of ["display-metrics-changed", "display-added", "display-removed"]) screen.on(ev, () => {
    const sig = dispSig();
    if (sig === lastDispSig) return;
    const before = lastDispSig;
    lastDispSig = sig;
    syncIslands();
    if (!dockOn || dockRustPuesta) return; // la barra Rust se recoloca ella sola
    const want = (dockAllScreens ? screen.getAllDisplays() : [screen.getPrimaryDisplay()]).length;
    if (want !== docks.length) { setDock(false); setDock(true); return; }
    placeDocks();
    // solo se recarga si cambió la escala: la página está pintada para esa escala
    if (dispScales(before) !== dispScales(sig)) {
      docks.forEach((d) => { try { d.webContents.reloadIgnoringCache(); } catch {} });
    }
  });
  // sin página de la isla que lo cuente, el estado se mira aquí
  let mirando = false;
  setInterval(async () => {
    if (islandWins.length || mirando || quitting) return;
    mirando = true;
    try { const s = await state(); if (s && !islandWins.length) { aplicarEstado(s); maybeWindowsReady(); } } catch {} finally { mirando = false; }
  }, 1000);
  setInterval(async () => {
    const cur = await state();
    if (cur && cur.dock && !docks.length && !dockRustPuesta) setDock(true);
    const next = !!(cur && cur.update && cur.update.available);
    if (next !== updateAvail) { updateAvail = next; refreshTray(); }
  }, 15000);
  // que la isla y la barra sigan encima aunque otra app se ponga "siempre encima"
  setInterval(() => {
    for (const w of islandWins) { try { if (w.isVisible()) w.setAlwaysOnTop(true, "screen-saver"); } catch {} }
    for (const d of docks) { try { if (!dockBelow && Date.now() >= dockDragUntil && d.isVisible()) d.setAlwaysOnTop(true, "screen-saver"); } catch {} }
    try { if (notchWin && !notchWin.isDestroyed() && notchWin.isVisible()) notchWin.setAlwaysOnTop(true, "screen-saver"); } catch {}
    try { if (start && !start.isDestroyed() && start.isVisible()) { start.setAlwaysOnTop(true, "screen-saver", 1); start.moveTop(); } } catch {}
  }, 3000);
  // Sensor del borde de pantalla (40 ms): sigue siendo instantáneo al desplegar la barra, pero despierta menos
  const lastEdgePing = new WeakMap();
  const dockRevealed = new WeakMap();
  setInterval(() => {
    if (!dockOn || !dockAuto || !docks.length) return;
    let pt;
    try { pt = screen.getCursorScreenPoint(); } catch { return; }
    const now = Date.now();
    const disps = dockAllScreens ? screen.getAllDisplays() : [screen.getPrimaryDisplay()];
    docks.forEach((d, i) => {
      try {
        const b = (disps[i] || screen.getPrimaryDisplay()).bounds;
        const onEdge = dockPos === "izquierda"
          ? (pt.y >= b.y && pt.y <= b.y + b.height && pt.x >= b.x && pt.x <= b.x + 8)
          : dockPos === "derecha"
          ? (pt.y >= b.y && pt.y <= b.y + b.height && pt.x >= b.x + b.width - 8 && pt.x <= b.x + b.width)
          : (pt.x >= b.x && pt.x <= b.x + b.width && pt.y >= b.y + b.height - 8 && pt.y <= b.y + b.height);
        const inBand = dockPos === "izquierda"
          ? (pt.y >= b.y && pt.y <= b.y + b.height && pt.x >= b.x && pt.x <= b.x + 84)
          : dockPos === "derecha"
          ? (pt.y >= b.y && pt.y <= b.y + b.height && pt.x >= b.x + b.width - 84 && pt.x <= b.x + b.width)
          : (pt.x >= b.x && pt.x <= b.x + b.width && pt.y >= b.y + b.height - 84 && pt.y <= b.y + b.height);
        if (onEdge) {
          dockRevealed.set(d, true);
          const prevPing = lastEdgePing.get(d) || 0;
          if (now - prevPing > 80) {
            lastEdgePing.set(d, now);
            d.webContents.send("dock-edge", true);
          }
        } else if (inBand) {
          /* Dentro de la franja pero sin tocar el borde: no se fuerza la barra. Si el ratón
             sube desde la barra, debe quedarse escondida sin volver a salir. */
          dockRevealed.set(d, true);
        } else if (dockRevealed.get(d)) {
          dockRevealed.set(d, false);
          d.webContents.send("dock-edge", false);
        }
      } catch {}
    });
  }, 40);
});
/* Fallos de Electron (GPU, ventanas) apuntados en datos/taskbar.log: en algunos PCs la barra
   «parpadea» porque la isla o la GPU se caen y la barra de Windows vuelve mientras se recupera. */
const diag = (msg) => { try { act({ a: "diag", msg: String(msg).slice(0, 200) }); } catch {} };
app.on("child-process-gone", (_e, d) => { if (d && d.reason !== "clean-exit") diag(`proceso ${d.type} ${d.reason} code=${d.exitCode}`); });
app.on("render-process-gone", (_e, wc, details) => {
  try { if (details && details.reason !== "clean-exit") diag(`ventana caida ${details.reason} code=${details.exitCode}`); } catch {}
  try {
    const bw = BrowserWindow.fromWebContents(wc);
    if (bw && !bw.isDestroyed() && details && details.reason !== "clean-exit") {
      setTimeout(() => { try { if (!bw.isDestroyed()) bw.reloadIgnoringCache(); } catch {} }, 400);
    }
  } catch {}
});
app.on("window-all-closed", () => {});

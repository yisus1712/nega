"use strict";
/* Nega · app del móvil. Todo va por tu Wi-Fi, directo al PC. */

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const LS = {
  get: (k, d) => { try { const v = localStorage.getItem("nega." + k); return v === null ? d : JSON.parse(v); } catch { return d; } },
  set: (k, v) => localStorage.setItem("nega." + k, JSON.stringify(v)),
  del: (k) => localStorage.removeItem("nega." + k),
};

/* ---------- idioma ---------- */
const EN = {
  pairTitle: "Connect to your PC", pairHelp: "Type the 6-digit code shown on your PC (on the island or the panel). You only do this once.",
  code: "Code", phoneName: "Name for this phone", connect: "Connect",
  padHint: "Slide to move · tap to click · two fingers: right click and scroll · double tap and drag to select",
  left: "Left", right: "Right", keyboard: "Keyboard", sendText: "Send text",
  watch: "Watch screen", stop: "Stop", tapClick: "Tap = click", tapMove: "Tap = move",
  screenHelp: "Tap to click where you tap. Long press for right click. In full screen your finger is the mouse: drag to move it, tap for left click and long press for right click. The screen is only streamed while this tab is open.",
  nothing: "Nothing playing", toPC: "Send to PC", choose: "Choose photos or files", fromPC: "From the PC (Shelf)",
  clipboard: "Clipboard", clipPh: "Type or paste here to send it to the PC clipboard", copyPC: "Copy on PC", pastePC: "Paste on PC",
  clipHelp: "What you copy on the PC shows up below. Tap a text to copy it here, or a file to download it.",
  received: "Received on the PC", addBtn: "New button", edit: "Edit", done: "Done",
  power: "Power (press and hold)", lock: "Lock", screenoff: "Screen off", sleep: "Sleep", restart: "Restart",
  shutdown: "Shut down", cancel: "Cancel shutdown", thisPhone: "This phone", sens: "Speed", accel: "Acceleration",
  androidApp: "Android app",
  trustTitle: "Remove the “not secure” warning", trustGet: "Download certificate",
  trustLead: "Nega is encrypted over your Wi-Fi, but the phone does not know its certificate and warns you. Install it once and both the warning and the “N” icon go away. It only works for addresses in your home, not for websites.",
  wolSetup: "⚡ Turn the PC on from the phone", wakePC: "Turn the PC on",
  natural: "Natural scrolling", unpair: "Forget this PC on this phone", tMouse: "Mouse", tScreen: "Screen", tMedia: "Music",
  tFiles: "Files", tMacros: "Buttons", tPC: "PC", name: "Name", icon: "Icon", group: "Group", does: "What it does",
  aKeys: "Press keys (e.g. ctrl+shift+t)", aText: "Type some text", aOpen: "Open a program or file on the PC", aUrl: "Open a website",
  value: "Value", chainHelp: "To chain steps, separate them with \" ; \". Example: win+r ; wait 300 ; text: notepad ; enter",
  delete: "Delete", cancelBtn: "Cancel", save: "Save", typeOnPC: "Type on the PC", send: "Type",
  g_slides: "Slides", g_movies: "Movies", g_games: "Games", g_work: "Work", g_apps: "Apps", g_custom: "Mine",
  empty: "Nothing here yet", copied: "Copied", sent: "Sent", uploading: "Sending", uploaded: "Sent to the PC",
  offline: "Not connected. Retrying…", badCode: "Wrong or expired code", holdIt: "Hold to confirm",
  download: "Download", del: "Delete", cpu: "CPU", ram: "Memory", disk: "Disk", battery: "Battery", uptime: "On for",
  confirmUnpair: "Unlink this phone? You will need a new code to connect again.", files: "files", folder: "folder", connecting: "Connecting to your PC", tApps: "Apps", appsHelp: "These are the apps pinned to your PC's taskbar. Tap one to open it.",
  padSpeed: "Trackpad speed", scrollSpeed: "Scroll speed", look: "Look", tNow: "Now", trackpad: "Trackpad",
  powerHelp: "Press and hold. Restart and Shut down wait 10 seconds.", noPC: "Can't find your PC. It may be off, Nega may be closed, or you are not on the same Wi-Fi.",
  retry: "Try again", repair: "Pair again", howScan: "Scan your PC's code", pairFoot: "The code only shows on your PC and works once.", gotIt: "Got it", micOn: "Microphone on", micOff: "Microphone muted", timers: "Timer and reminders",
  timerPh: "What should I remind you of?", start: "Start", reminder: "Reminder",
  camTitle: "Phone camera", camLead: "Use this phone as the PC webcam",
  camHelp: "On the PC it shows up as the «OBS Virtual Camera»: pick it in Zoom, Meet or Teams. The video never leaves your Wi-Fi.",
  camOpen: "Turn camera on",
};
const ES = {
  stop: "Parar", done: "Hecho", g_slides: "Presentación", g_movies: "Películas", g_games: "Juegos", g_work: "Trabajo",
  g_apps: "Apps", g_custom: "Míos", empty: "Aún no hay nada", copied: "Copiado", sent: "Enviado", uploading: "Enviando",
  uploaded: "Enviado al PC", offline: "Sin conexión. Reintentando…", badCode: "Código incorrecto o caducado",
  holdIt: "Mantén pulsado para confirmar", download: "Descargar", del: "Borrar", cpu: "CPU", ram: "Memoria", disk: "Disco",
  battery: "Batería", uptime: "Encendido", confirmUnpair: "¿Desvincular este móvil? Necesitarás un código nuevo para volver a conectar.",
  files: "archivos", folder: "carpeta", gotIt: "Entendido", micOff: "Micrófono silenciado", reminder: "Recordatorio",
  androidApp: "App de Android",
  trustTitle: "Quitar el aviso de seguridad", trustGet: "Descargar certificado",
  trustLead: "Nega va cifrado por tu Wi-Fi, pero el móvil no conoce su certificado y avisa. Instálalo una vez y desaparecen el aviso y el icono de «N». Solo sirve para direcciones de tu casa, no para webs de Internet.",
};
let lang = LS.get("lang", (navigator.language || "es").startsWith("es") ? "es" : "en");
const esDefaults = {};
function t(k) { return lang === "en" ? (EN[k] ?? esDefaults[k] ?? k) : (ES[k] ?? esDefaults[k] ?? k); }
function applyLang() {
  document.documentElement.lang = lang;
  $$("[data-i18n]").forEach((el) => {
    const k = el.dataset.i18n;
    if (!(k in esDefaults)) esDefaults[k] = el.textContent;
    el.textContent = t(k);
  });
  $$("[data-i18n-ph]").forEach((el) => {
    const k = el.dataset.i18nPh;
    if (!(k in esDefaults)) esDefaults[k] = el.placeholder;
    el.placeholder = t(k);
  });
  $("#lang").textContent = lang === "es" ? "EN" : "ES";
  renderMacros();
}

/* ---------- utilidades ---------- */
let token = LS.get("token", null);
let sessionByCookie = false;
let bootCam = /[#&]cam=1/.test(location.hash);   /* hay que leerlo antes de limpiar la URL */
(() => {
  const m = location.hash.match(/[#&]t=([\w-]{20,})/);
  if (m) { token = m[1]; LS.set("token", token); history.replaceState(null, "", "/"); }
})();
const isIOS = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
/* La app de Android carga la web con ?app=1: dentro de ella ya es una app, no un navegador. */
const standalone = navigator.standalone === true || matchMedia("(display-mode: standalone)").matches
  || /[?&]app=1(&|$)/.test(location.search);
const isMobile = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
/* En el móvil la app no se usa hasta estar en la pantalla de inicio (como app).
   En un PC se deja pasar: ahí es solo una vista previa. */
const isAndroid = /Android/i.test(navigator.userAgent);
/* Dirección segura del PC (HTTPS). Chrome solo deja instalar Nega desde ahí. */
function secureUrl() {
  const m = document.querySelector('meta[name="nega-lan-port"]');
  const p = m ? m.getAttribute("content") : "";
  return p && /^\d+$/.test(p) ? `https://${location.hostname}:${p}/` : "";
}
/* ¿El móvil ya se fía del certificado del PC? Se prueba con una imagen: si el
   certificado no está instalado, la imagen no llega. */
function certTrusted(cb) {
  const url = secureUrl();
  if (!url) { cb(false); return; }
  let done = false;
  const finish = (ok) => { if (!done) { done = true; cb(ok); } };
  const img = new Image();
  img.onload = () => finish(true);
  img.onerror = () => finish(false);
  img.src = url + "static/icon-192.png?trust=" + Date.now();
  setTimeout(() => finish(false), 2600);
}
/* En Android, Chrome solo deja «Instalar» si el móvil se fía del certificado del PC. Si no, solo
   ofrece un acceso directo que se abre en Chrome… y volvía a esta misma pantalla para siempre.
   En Android se puede elegir usarla en el navegador, y se recuerda (el acceso directo comparte
   los datos con Chrome, así que ya entra directo). */
const browserOk = isAndroid && LS.get("browserOk", false);
const needInstall = isMobile && !standalone && !browserOk;
window.info = { lyrics: false };
function toast(msg) {
  const el = $("#toast"); el.textContent = msg; el.classList.add("show");
  clearTimeout(toast.h); toast.h = setTimeout(() => el.classList.remove("show"), 2200);
}
async function api(path, opts = {}) {
  const headers = { ...(opts.headers || {}) };
  if (token) headers["X-Token"] = token;
  if (opts.json !== undefined) { headers["Content-Type"] = "application/json"; opts.body = JSON.stringify(opts.json); }
  const r = await fetch(path, { ...opts, headers, credentials: "same-origin" });
  if (r.status === 401) { unpaired(); throw new Error("401"); }
  if (!r.ok) throw new Error(await r.text());
  return r;
}
const fmtSize = (b) => b < 1024 ? b + " B" : b < 1048576 ? (b / 1024).toFixed(0) + " KB" : b < 1073741824 ? (b / 1048576).toFixed(1) + " MB" : (b / 1073741824).toFixed(2) + " GB";
const fmtTime = (s) => { s = Math.max(0, Math.round(s || 0)); const m = Math.floor(s / 60); return `${m}:${String(s % 60).padStart(2, "0")}`; };
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const vibrate = (ms = 8) => navigator.vibrate && navigator.vibrate(ms);

/* ---------- conexión ---------- */
let ws = null, wsBackoff = 500, wsTimer = null, wsSeen = 0, wsAsk = null;
function send(msg) { if (ws && ws.readyState === 1) ws.send(JSON.stringify(msg)); }
/* Siempre una sola conexión: antes, al volver a la app durante una espera, quedaban dos abiertas a la vez. */
function connect() {
  clearTimeout(wsTimer); wsTimer = null;
  if (ws && ws.readyState <= 1) return;
  const proto = location.protocol === "https:" ? "wss" : "ws";
  const q = token ? "?t=" + encodeURIComponent(token) : "";
  const s = new WebSocket(`${proto}://${location.host}/ws${q}`);
  ws = s;
  // con el PC apagado o en otra red el intento puede quedarse colgado más de un minuto
  setTimeout(() => { if (s.readyState === 0) s.close(); }, 8000);
  s.onopen = () => { wsBackoff = 500; wsSeen = Date.now(); $("#dot").classList.add("ok"); hideSplash(); sendView(); };
  s.onclose = () => {
    if (ws !== s) return;   // ya hay otra en marcha
    $("#dot").classList.remove("ok");
    if (!token) return;
    wsTimer = setTimeout(connect, wsBackoff); wsBackoff = Math.min(wsBackoff * 2, 8000);
  };
  s.onmessage = (e) => {
    wsSeen = Date.now();
    const m = JSON.parse(e.data);
    if (m.t === "state") onState(m);
    else if (m.t === "files") { if (current === "files") loadFiles(); }
    else if (m.t === "macros") { macros = m.macros; renderMacros(); }
    else if (m.t === "error") toast(m.msg);
    else if (m.t === "cursor") placeCursor(m.x, m.y);
    else if (m.t === "lyrics") loadLyrics(true);
    else if (m.t === "notif") toast(`${m.app}: ${m.title}${m.body ? " · " + m.body : ""}`);
    else if (m.t === "revoked") { unpaired(); toast(t("badCode")); }
    else if (m.t === "alert") { toast("⏰ " + m.text); vibrate([300, 150, 300, 150, 300]); try { new Notification("Nega", { body: m.text }); } catch {} }
  };
}
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) wsProbe();
});
/* Tras dormir el móvil o cambiar de red la conexión puede estar muerta y seguir pareciendo abierta:
   se pregunta al PC y, si no contesta en 3,5 s, se abre otra. */
function wsProbe() {
  if (!token) return;
  if (!ws || ws.readyState > 1) { wsBackoff = 500; connect(); return; }
  if (ws.readyState !== 1) return;
  const s = ws, at = Date.now();
  sendView();
  clearTimeout(wsAsk);
  wsAsk = setTimeout(() => {
    if (ws !== s || wsSeen >= at) return;
    ws = null; $("#dot").classList.remove("ok");
    try { s.close(); } catch {}
    wsBackoff = 500; connect();
  }, 3500);
}
addEventListener("online", wsProbe);
setInterval(() => { if (!document.hidden && Date.now() - wsSeen > 15000) wsProbe(); }, 5000);

/* ---------- vincular ---------- */
function guessName() {
  const ua = navigator.userAgent;
  const m = ua.match(/Android [\d.]+; ([^;)]+)/);
  if (m) return m[1].replace(/Build.*/, "").trim().slice(0, 40);
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  return "Móvil";
}
let lastPairCode = "";
function unpaired() {
  token = null; sessionByCookie = false; LS.del("token");
  if (ws) { try { ws.close(); } catch {} }
  $("#app").classList.add("hidden"); $("#splash").classList.add("hidden");
  if (needInstall) showInstall(); else showPair();
}
async function pair(code) {
  $("#pair-error").textContent = "";
  try {
    const r = await fetch("/api/pair", {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code, name: $("#pair-name").value.trim() || guessName() }),
    });
    if (!r.ok) throw new Error(await r.text());
    const d = await r.json();
    token = d.token; LS.set("token", token);
    lastPairCode = String(code || "");
    history.replaceState(null, "", "/");
    LS.del("installSeen");
    /* si aún no está en la pantalla de inicio, se queda en ese paso */
    if (needInstall) { showInstall(); return; }
    await start();
  } catch (e) {
    $("#pair-error").textContent = e.message && e.message.length < 120 ? e.message : t("badCode");
  }
}
/* ---------- código de 6 cifras: seis casillas de verdad ---------- */
const otpCells = () => Array.from(document.querySelectorAll(".otp-c"));
function otpCode() { return otpCells().map((c) => c.value).join("").replace(/\D/g, ""); }
function otpSet(code) {
  const v = String(code || "").replace(/\D/g, "").slice(0, 6);
  otpCells().forEach((c, i) => { c.value = v[i] || ""; c.classList.toggle("on", !!c.value); });
}
function otpFocus(i) {
  const cs = otpCells();
  const el = cs[Math.max(0, Math.min(cs.length - 1, i))];
  if (!el) return;
  try { el.focus({ preventScroll: true }); } catch { try { el.focus(); } catch {} }
}
otpCells().forEach((c, i) => {
  c.addEventListener("input", () => {
    const d = c.value.replace(/\D/g, "").slice(-1);
    c.value = d;
    c.classList.toggle("on", !!d);
    const code = otpCode();
    if (d && code.length === 6) { c.blur(); pair(code); return; }
    if (d && i < 5) otpFocus(i + 1);
  });
  c.addEventListener("keydown", (e) => {
    if (e.key === "Backspace") {
      e.preventDefault();
      if (c.value) { c.value = ""; c.classList.remove("on"); return; }
      const prev = otpCells()[i - 1];
      if (prev) { prev.value = ""; prev.classList.remove("on"); otpFocus(i - 1); }
    } else if (e.key === "ArrowLeft") { e.preventDefault(); otpFocus(i - 1); }
    else if (e.key === "ArrowRight") { e.preventDefault(); otpFocus(i + 1); }
    else if (e.key === "Enter") { const code = otpCode(); if (code.length === 6) pair(code); }
  });
  c.addEventListener("focus", () => { try { c.select(); } catch {} });
});
/* pegar el código entero (WhatsApp, notas, el enlace del PC) */
const otpRow = $("#otp");
if (otpRow) otpRow.addEventListener("paste", (e) => {
  const txt = (e.clipboardData || window.clipboardData).getData("text") || "";
  const v = txt.replace(/\D/g, "").slice(0, 6);
  if (!v) return;
  e.preventDefault(); otpSet(v);
  if (v.length === 6) pair(v); else otpFocus(v.length);
});
$("#pair-btn").onclick = () => { const code = otpCode(); if (code.length === 6) pair(code); else { $("#pair-error").textContent = t("badCode"); otpFocus(code.length); } };
$("#pair-name").addEventListener("keydown", (e) => { const code = otpCode(); if (e.key === "Enter" && code.length === 6) pair(code); });

/* ---------- arranque, código y hojas ---------- */
let splashTimer = null;
function showSplash() {
  $("#splash").classList.remove("hidden"); $("#splash-fail").classList.add("hidden"); $("#splash-text").classList.remove("hidden");
  clearTimeout(splashTimer);
  splashTimer = setTimeout(() => {
    $("#splash-text").classList.add("hidden"); $("#splash-fail").classList.remove("hidden");
    /* ¿PC apagado? Si ya sabemos su MAC, se ofrece encenderlo */
    const w = LS.get("wol", null);
    $("#splash-wake").classList.toggle("hidden", !(w && w.mac));
  }, 7000);
}
function hideSplash() { clearTimeout(splashTimer); $("#splash").classList.add("hidden"); }
$("#splash-retry").onclick = () => { showSplash(); if (ws) try { ws.close(); } catch {} wsBackoff = 300; start(); };
$("#splash-repair").onclick = () => { hideSplash(); unpaired(); };
function paintOtp() {
  otpCells().forEach((c) => {
    const d = c.value.replace(/\D/g, "").slice(-1);
    c.value = d;
    c.classList.toggle("on", !!d);
  });
}
function sheet(html) {
  $("#sheet-body").innerHTML = html; $("#sheet").classList.remove("hidden");
}
$("#sheet-ok").onclick = () => $("#sheet").classList.add("hidden");
$("#sheet").addEventListener("click", (e) => { if (e.target.id === "sheet") $("#sheet").classList.add("hidden"); });
const SHARE = '<svg viewBox="0 0 24 24"><path d="M12 3v12M8 7l4-4 4 4"/><path d="M6 11H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-6a2 2 0 0 0-2-2h-1"/></svg>';
$("#pair-scan").onclick = () => sheet(lang === "en"
  ? `<h3>Scan with the Camera</h3><p>A web app can't open the camera over your home Wi-Fi, so use the iPhone's own Camera:</p>
     <div class="steps"><div class="step"><b class="n">1</b>On the PC, open the island → Phone tab (or the panel).</div>
     <div class="step"><b class="n">2</b>Open the <b>Camera</b> app and point it at the QR code.</div>
     <div class="step"><b class="n">3</b>Tap the yellow link. Nega opens already paired.</div></div>`
  : `<h3>Escanéalo con la Cámara</h3><p>Una web no puede abrir la cámara por la Wi-Fi de casa, así que usa la Cámara del iPhone:</p>
     <div class="steps"><div class="step"><b class="n">1</b>En el PC, abre la isla → pestaña Móvil (o el panel).</div>
     <div class="step"><b class="n">2</b>Abre la app <b>Cámara</b> y apunta al código QR.</div>
     <div class="step"><b class="n">3</b>Toca el enlace amarillo. Nega se abre ya vinculado.</div></div>`);
/* Primera vez: solo la pantalla de añadir a inicio. El código va después, ya abierta como app. */
let installPrompt = null;
addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault(); installPrompt = e;
  /* si el aviso llega con la pantalla de instalar abierta, se repinta con «Instalar» */
  if ($("#install") && !$("#install").classList.contains("hidden")) showInstall();
});

function showInstall() {
  hideSplash();
  $("#pair").classList.add("hidden");
  $("#app").classList.add("hidden");
  $("#install").classList.remove("hidden");
  const en = lang === "en";
  const iosSteps = en
    ? ["Tap " + SHARE + " <b>Share</b> at the bottom of Safari.", "Choose <b>Add to Home Screen</b>.", "Tap <b>Add</b>. Open <b>Nega</b> from its new icon and type the code from your PC."]
    : ["Toca " + SHARE + " <b>Compartir</b>, abajo en Safari.", "Elige <b>Añadir a pantalla de inicio</b>.", "Pulsa <b>Añadir</b>. Abre <b>Nega</b> desde su icono y escribe el código de tu PC."];
  const andSteps = en
    ? ["Open the browser menu <b>⋮</b> and choose <b>Install app</b>.", "Confirm with <b>Install</b>.", "Open <b>Nega</b> from its new icon and type the code from your PC."]
    : ["Abre el menú del navegador <b>⋮</b> y elige <b>Instalar aplicación</b>.", "Confirma con <b>Instalar</b>.", "Abre <b>Nega</b> desde su icono y escribe el código de tu PC."];
  const steps = isIOS ? iosSteps : andSteps;
  const codeTxt = String(lastPairCode || "").replace(/(\d{3})(\d{3})/, "$1 $2");
  const codeHtml = codeTxt
    ? `<div class="codebox"><b>${codeTxt}</b><span>${en ? "Type this code the first time you open Nega from its icon." : "Escribe este código la primera vez que abras Nega desde su icono."}</span></div>`
    : "";
  /* En Android por HTTP los pasos del menú no sirven: primero hay que entrar por la
     dirección segura. Ahí solo se enseña el botón que lleva a ella. */
  const httpAndroid = isAndroid && location.protocol !== "https:";
  $("#install-body").innerHTML =
    `<p class="sub">${en ? "To use Nega on your phone you have to add it to the Home Screen first. Then open it from its icon: full screen, like an app." : "Para usar Nega en el móvil hay que ponerla antes en la pantalla de inicio. Después ábrela desde su icono: a pantalla completa, como una app."}</p>` +
    (httpAndroid ? "" : `<div class="steps">${steps.map((s, i) => `<div class="step"><b class="n">${i + 1}</b>${s}</div>`).join("")}</div>`) +
    codeHtml;
  $("#install-native-txt").textContent = en ? "Install Nega" : "Instalar Nega";
  $("#install-foot").textContent = en
    ? "Nega only works from its Home Screen icon: in the browser it cannot open full screen or use the camera."
    : "Nega se usa desde su icono de pantalla de inicio: en el navegador no puede abrirse a pantalla completa ni usar la cámara.";
  $("#install-native").style.display = installPrompt ? "" : "none";
  const br = $("#install-browser");
  if (br) {
    br.style.display = isAndroid ? "" : "none";
    $("#install-browser-txt").textContent = en ? "Use it in the browser" : "Usar en el navegador";
  }
  /* Android: Chrome solo instala si el móvil se fía del certificado del PC. Un solo
     botón lleva al arreglo; si ya se fía, se dice qué falta (menú ⋮ → Instalar). */
  const trustBtn = $("#install-trust"), retryBtn = $("#install-retry");
  if (trustBtn) trustBtn.style.display = "none";
  if (retryBtn) retryBtn.style.display = "none";
  /* App de Android: se descarga por HTTP (sin aviso de certificado) desde la página del APK. */
  const apkBtn = $("#install-apk");
  if (apkBtn) {
    const boot = (document.querySelector('meta[name="nega-boot-port"]') || {}).content || "";
    apkBtn.style.display = isAndroid && boot ? "" : "none";
    if (isAndroid && boot) {
      apkBtn.href = `http://${location.hostname}:${boot}/android`;
      $("#install-apk-txt").textContent = en ? "Get the Android app" : "Descargar la app de Android";
    }
  }
  if (isAndroid && trustBtn && secureUrl() && !installPrompt) {
    const onHttps = location.protocol === "https:";
    trustBtn.style.display = "";
    trustBtn.dataset.action = onHttps ? "trust" : "secure";
    $("#install-trust-txt").textContent = onHttps
      ? (en ? "Let Chrome install Nega" : "Dejar que Chrome instale Nega")
      : (en ? "Open the secure address" : "Abrir la dirección segura");
    if (onHttps) retryBtn.style.display = "";
    /* el pie es una fila flex: el texto y las negritas van dentro de un solo span */
    $("#install-foot").innerHTML = "<span>" + (onHttps
      ? (en
        ? "Chrome says <b>“This app can’t be installed”</b>? Your phone does not trust this PC yet. Tap the button: it takes a minute and you only do it once."
        : "¿Chrome dice <b>«Esta aplicación no se puede instalar»</b>? Tu móvil aún no se fía de este PC. Toca el botón: es un minuto y solo se hace una vez.")
      : (en
        ? "You are on the unencrypted address. Chrome only installs Nega from the secure address of your PC."
        : "Estás en la dirección sin cifrar. Chrome solo instala Nega desde la dirección segura de tu PC.")) + "</span>";
    if (onHttps) certTrusted((ok) => {
      if (!ok || installPrompt) return;
      trustBtn.style.display = "none";
      retryBtn.style.display = "none";
      $("#install-foot").innerHTML = "<span>" + (en
        ? "Your phone trusts this PC now. Open the browser menu <b>⋮</b> and tap <b>Install app</b>."
        : "Tu móvil ya se fía de este PC. Abre el menú del navegador <b>⋮</b> y toca <b>Instalar aplicación</b>.") + "</span>";
    });
  }
}
$("#install-browser").onclick = () => {
  LS.set("browserOk", true);
  /* con el código del QR, en Android ya se vinculó al abrir: recargar entra con la sesión */
  location.replace("/");
};
if ($("#install-trust")) $("#install-trust").onclick = () => {
  if ($("#install-trust").dataset.action === "secure") location.href = secureUrl();
  else trustSheet();
};
if ($("#install-retry")) $("#install-retry").onclick = () => location.reload();

function showPair() {
  hideSplash();
  $("#install").classList.add("hidden");
  $("#app").classList.add("hidden");
  $("#pair").classList.remove("hidden");
  $("#pair-error").textContent = "";
  paintOtp();
  $("#pair").scrollTop = 0;
  setTimeout(() => otpFocus(otpCode().length), 200);
}

$("#install-native").onclick = async () => {
  if (!installPrompt) { showInstall(); return; }
  try { installPrompt.prompt(); await installPrompt.userChoice; } catch {}
  installPrompt = null;
  /* ya instalada: la pantalla vuelve a pintarse con el paso de abrirla desde el icono */
  showInstall();
};

/* ---------- pestañas ---------- */
let current = "mouse";
/* el PC solo mide y manda lo que esta pestaña enseña (música, rendimiento...), y nada en segundo plano */
function sendView() { try { send({ t: "view", tab: current, hidden: document.hidden }); } catch {} }
document.addEventListener("visibilitychange", () => { if (document.hidden) sendView(); });   // al volver lo manda wsProbe
function show(tab) {
  current = tab;
  $$("nav button").forEach((b) => b.classList.toggle("active", b.dataset.tab === (tab === "screen" ? "mouse" : tab)));
  $$("section.tab").forEach((s) => s.classList.toggle("active", s.id === "tab-" + tab));
  $$("[data-sub]").forEach((b) => {
    b.setAttribute("role", "tab");
    b.setAttribute("aria-selected", b.dataset.sub === tab ? "true" : "false");
  });
  LS.set("tab", tab);
  sendView();
  if (tab !== "screen") { stopScreen(); exitFull(); }
  if (tab === "files") loadFiles();
  if (tab === "apps") loadApps();
}
$$("nav button").forEach((b) => (b.onclick = () => show(b.dataset.tab === "mouse" && LS.get("sub", "mouse") === "screen" ? "screen" : b.dataset.tab)));
$$("[data-sub]").forEach((b) => (b.onclick = () => { LS.set("sub", b.dataset.sub); show(b.dataset.sub); }));

/* ---------- trackpad ---------- */
const pad = $("#pad");
const cfg = { sens: LS.get("sens", 1.6), accel: LS.get("accel", 0.8), natural: LS.get("natural", true), scroll: LS.get("scroll", 1) };
let acc = { x: 0, y: 0 }, scrollAcc = 0, rafOn = false;
function flush() {
  rafOn = false;
  const dx = Math.trunc(acc.x), dy = Math.trunc(acc.y);
  if (dx || dy) { send({ t: "move", dx, dy }); acc.x -= dx; acc.y -= dy; }
  const s = Math.trunc(scrollAcc);
  if (s) { send({ t: "scroll", dy: s }); scrollAcc -= s; }
}
function queue() { if (!rafOn) { rafOn = true; requestAnimationFrame(flush); } }
const gain = (d, dt) => {
  const v = Math.abs(d) / Math.max(dt, 8);           // px por ms
  return cfg.sens * (1 + cfg.accel * Math.min(v, 3));
};
let tp = { last: null, start: null, moved: false, two: false, drag: false, lastTap: 0, lastT: 0 };
const mid = (ts) => ({ x: (ts[0].clientX + ts[1].clientX) / 2, y: (ts[0].clientY + ts[1].clientY) / 2 });
const glow = $("#pad .glow");
/* puntos que se encienden alrededor del dedo */
const dotsCv = $("#dots"), dctx = dotsCv.getContext("2d");
let finger = null, fade = 0, dotsOn = false;
function dotsLoop() {
  const r = pad.getBoundingClientRect(), dpr = devicePixelRatio || 1;
  if (dotsCv.width !== Math.round(r.width * dpr) || dotsCv.height !== Math.round(r.height * dpr)) { dotsCv.width = Math.round(r.width * dpr); dotsCv.height = Math.round(r.height * dpr); }
  dctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  dctx.clearRect(0, 0, r.width, r.height);
  fade = finger ? Math.min(1, fade + 0.12) : Math.max(0, fade - 0.06);
  if (fade > 0 && lastFinger) {
    const step = 12, R = 120;
    for (let y = step / 2; y < r.height; y += step) {
      for (let x = step / 2; x < r.width; x += step) {
        const d = Math.hypot(x - lastFinger.x, y - lastFinger.y);
        if (d > R) continue;
        const k = (1 - d / R) * fade;
        dctx.globalAlpha = 0.15 + 0.85 * k;
        dctx.fillStyle = "#e9ebef";
        dctx.beginPath(); dctx.arc(x, y, 0.6 + 2.2 * k, 0, 6.283); dctx.fill();
      }
    }
  }
  if (fade > 0 || finger) requestAnimationFrame(dotsLoop); else dotsOn = false;
}
let lastFinger = null;
function glowAt(t) {
  const r = pad.getBoundingClientRect();
  finger = lastFinger = { x: t.clientX - r.left, y: t.clientY - r.top };
  if (!dotsOn) { dotsOn = true; requestAnimationFrame(dotsLoop); }
}
pad.addEventListener("touchstart", (e) => {
  e.preventDefault();
  pad.classList.add("touching"); glowAt(e.touches[0]);
  const now = performance.now();
  if (e.touches.length === 1) {
    const p = e.touches[0];
    tp.last = { x: p.clientX, y: p.clientY }; tp.start = { ...tp.last, time: now }; tp.moved = false; tp.lastT = now;
    if (now - tp.lastTap < 280) { tp.drag = true; send({ t: "button", b: "left", down: true }); vibrate(); }
  } else if (e.touches.length === 2) {
    tp.two = true; tp.last = mid(e.touches); tp.start = { ...tp.last, time: now }; tp.moved = false;
  }
}, { passive: false });
pad.addEventListener("touchmove", (e) => {
  e.preventDefault();
  const now = performance.now(), dt = now - tp.lastT; tp.lastT = now;
  if (e.touches.length >= 2) {
    const m = mid(e.touches), dy = m.y - tp.last.y; tp.last = m;
    if (Math.abs(m.y - tp.start.y) > 8) tp.moved = true;
    scrollAcc += dy * 4 * cfg.scroll * (cfg.natural ? 1 : -1); queue();
    return;
  }
  if (tp.two) return;
  const p = e.touches[0], dx = p.clientX - tp.last.x, dy = p.clientY - tp.last.y;
  glowAt(p);
  tp.last = { x: p.clientX, y: p.clientY };
  if (Math.hypot(p.clientX - tp.start.x, p.clientY - tp.start.y) > 6) tp.moved = true;
  const g = gain(Math.hypot(dx, dy), dt);
  acc.x += dx * g; acc.y += dy * g; queue();
}, { passive: false });
pad.addEventListener("touchend", (e) => {
  e.preventDefault();
  if (e.touches.length) return;
  pad.classList.remove("touching"); finger = null;
  const now = performance.now(), dt = now - tp.start.time;
  if (tp.drag) { send({ t: "button", b: "left", down: false }); tp.drag = false; tp.lastTap = 0; }
  else if (tp.two) { if (!tp.moved && dt < 350) { send({ t: "click", b: "right" }); vibrate(); } }
  else if (!tp.moved && dt < 260) { send({ t: "click", b: "left" }); tp.lastTap = now; vibrate(5); }
  tp.two = false;
}, { passive: false });
/* también con ratón (para probar desde un PC) */
let mdown = null;
pad.addEventListener("pointerdown", (e) => { if (e.pointerType === "mouse") { mdown = { x: e.clientX, y: e.clientY }; pad.setPointerCapture(e.pointerId); } });
pad.addEventListener("pointermove", (e) => { if (mdown) { acc.x += (e.clientX - mdown.x) * cfg.sens; acc.y += (e.clientY - mdown.y) * cfg.sens; mdown = { x: e.clientX, y: e.clientY }; queue(); } });
pad.addEventListener("pointerup", () => { mdown = null; });

const sb = $("#scrollbar");
let sbLast = null;
sb.addEventListener("touchstart", (e) => { e.preventDefault(); sbLast = e.touches[0].clientY; }, { passive: false });
sb.addEventListener("touchmove", (e) => {
  e.preventDefault(); const y = e.touches[0].clientY;
  scrollAcc += (y - sbLast) * 5 * (cfg.natural ? 1 : -1); sbLast = y; queue();
}, { passive: false });

$$("[data-click]").forEach((b) => (b.onclick = () => { send({ t: "click", b: b.dataset.click }); vibrate(); }));

/* ---------- teclado ---------- */
const KEYS = [["Esc", "esc"], ["Tab", "tab"], ["Ctrl", "ctrl", 1], ["Alt", "alt", 1], ["⇧", "shift", 1], ["⊞", "win", 1],
  ["←", "left"], ["↑", "up"], ["↓", "down"], ["→", "right"], ["⌫", "backspace"], ["Supr", "delete"], ["↵", "enter"],
  ["Inicio", "home"], ["Fin", "end"], ["RePág", "pgup"], ["AvPág", "pgdn"], ["F5", "f5"], ["F11", "f11"], ["Impr", "prtsc"]];
const mods = new Set();
const keysEl = $("#keys");
KEYS.forEach(([label, k, isMod]) => {
  const b = document.createElement("button");
  b.textContent = label;
  b.onclick = () => {
    vibrate(5);
    if (isMod) { mods.has(k) ? mods.delete(k) : mods.add(k); b.classList.toggle("on", mods.has(k)); return; }
    send({ t: "key", k: [...mods, k].join("+") }); clearMods();
  };
  b.dataset.key = k;
  keysEl.appendChild(b);
});
function clearMods() { mods.clear(); $$("#keys button").forEach((b) => b.classList.remove("on")); }
/* Un toque en ⊞ solo (sin otra tecla) abre Inicio: doble toque largo no hace falta */
keysEl.addEventListener("dblclick", (e) => { if (e.target.dataset.key === "win") { send({ t: "key", k: "win" }); clearMods(); } });

const kb = $("#kb");
const SENT = " ";
let prev = SENT;
function resetKb() { kb.value = SENT; prev = SENT; }
resetKb();
kb.addEventListener("input", () => {
  const v = kb.value;
  let i = 0;
  while (i < prev.length && i < v.length && prev[i] === v[i]) i++;
  const del = prev.length - i, add = v.slice(i);
  for (let n = 0; n < del; n++) send({ t: "key", k: "backspace" });
  if (add) {
    if (mods.size && add.length === 1 && /[a-z0-9]/i.test(add)) { send({ t: "key", k: [...mods, add.toLowerCase()].join("+") }); clearMods(); }
    else send({ t: "text", s: add });
  }
  prev = v;
  if (!v.length || v.length > 120 || add.includes("\n")) resetKb();
});
$("#kb-btn").onclick = () => { $("#keys").classList.toggle("hidden"); $("#kb-btn").classList.toggle("on"); if (!$("#keys").classList.contains("hidden")) { resetKb(); kb.focus(); } else kb.blur(); };
$("#text-btn").onclick = () => { $("#t-text").value = ""; $("#t-dialog").showModal(); };
$("#t-dialog").addEventListener("close", () => {
  if ($("#t-dialog").returnValue === "send" && $("#t-text").value) { send({ t: "text", s: $("#t-text").value }); toast(t("sent")); }
});

/* ---------- pantalla ---------- */
let screenOn = false, screenUrl = null, scrWs = null, scrWsFailed = false;
const img = $("#screen-img");
function screenWant() {
  /* en pantalla completa la imagen se encaja (no se estira): se pide al menos del ancho del hueco */
  const bw = isFull() ? Math.max(screenBox.clientWidth, screenBox.clientHeight * 16 / 9) : img.clientWidth;
  return Math.min(1920, Math.round(bw * (window.devicePixelRatio || 1)) || 1100);
}
function showFrame(blob) {
  const url = URL.createObjectURL(blob);
  const prev = screenUrl;
  screenUrl = url;
  img.onload = () => { if (prev && prev !== url) URL.revokeObjectURL(prev); if (curPos) placeCursor(curPos.x, curPos.y); };
  img.src = url;
}
/* Pantalla en directo por WebSocket: el PC manda fotogramas seguidos (hasta ~20 por segundo) y solo
   cuando algo cambia; el móvil pide el siguiente al recibir cada uno, así nunca se atasca. */
function screenLoop() {
  if (!screenOn) return;
  if (document.hidden) { setTimeout(screenLoop, 600); return; }
  if (scrWsFailed) return screenPoll();
  if (scrWs) return;
  const proto = location.protocol === "https:" ? "wss" : "ws";
  const s = new WebSocket(`${proto}://${location.host}/api/screen/ws?t=${encodeURIComponent(token || "")}`);
  s.binaryType = "blob";
  let got = false;
  scrWs = s;
  s.onopen = () => {
    const cfg = JSON.stringify({ t: "cfg", w: screenWant(), q: 62 });
    s.send(cfg); s.send(JSON.stringify({ t: "more" }));   // dos en camino: mientras uno se pinta llega el siguiente
  };
  s.onmessage = (e) => {
    if (typeof e.data === "string") {
      try { const m = JSON.parse(e.data); if (m.t === "cur" && performance.now() - curAskAt > 400) placeCursor(m.x, m.y); } catch {}
      return;
    }
    got = true;
    try { s.send('{"t":"more"}'); } catch {}
    showFrame(e.data);
  };
  s.onclose = () => {
    if (scrWs === s) scrWs = null;
    if (!got && screenOn && ws && ws.readyState === 1) scrWsFailed = true;   // PC sin el directo (versión vieja): se usa el modo de fotos
    if (screenOn) setTimeout(screenLoop, got ? 400 : scrWsFailed ? 0 : 1000);
  };
}
document.addEventListener("visibilitychange", () => {
  if (document.hidden && scrWs) { try { scrWs.close(); } catch {} }
});
addEventListener("resize", () => { if (scrWs && scrWs.readyState === 1) try { scrWs.send(JSON.stringify({ t: "cfg", w: screenWant(), q: 62 })); } catch {} });
async function screenPoll() {
  if (!screenOn) return;
  if (document.hidden) { setTimeout(screenPoll, 600); return; }
  const t0 = performance.now();
  try {
    const w = screenWant();
    const r = await api(`/api/screen.jpg?w=${w}&_=${Date.now()}`);
    const cur = (r.headers.get("X-Cursor") || "").split(",").map(Number);
    if (cur.length === 2 && cur.every(Number.isFinite) && performance.now() - curAskAt > 400) placeCursor(cur[0], cur[1]);
    showFrame(await r.blob());
  } catch (e) { if (String(e.message).includes("Pillow")) { toast(e.message); stopScreen(); return; } }
  setTimeout(screenPoll, Math.max(60, 350 - (performance.now() - t0)));
}
function stopScreen() {
  screenOn = false; $("#scr-toggle").textContent = t("watch"); $("#scr-cursor").classList.add("hidden");
  if (scrWs) { try { scrWs.close(); } catch {} scrWs = null; }
}
/* Ratón del PC encima de la imagen: llega con cada captura y, mientras mueves el dedo en pantalla
   completa, se pide al PC unas 12 veces por segundo para que siga al dedo sin esperar a la imagen. */
let curAskAt = 0, curTimer = null, curPos = null;
function placeCursor(x, y) {
  curPos = { x, y };
  const c = $("#scr-cursor"), box = screenBox, ir = img.getBoundingClientRect(), br = box.getBoundingClientRect();
  if (!ir.width || !ir.height || !img.naturalWidth) return;
  /* en otra pantalla (la imagen es la principal): se esconde */
  if (x < 0 || y < 0 || x > 1 || y > 1) { c.classList.add("hidden"); return; }
  c.style.left = (ir.left - br.left + box.scrollLeft + x * ir.width) + "px";
  c.style.top = (ir.top - br.top + box.scrollTop + y * ir.height) + "px";
  c.classList.remove("hidden");
}
function askCursor() {
  if (curTimer) return;
  curTimer = setTimeout(() => { curTimer = null; curAskAt = performance.now(); send({ t: "cursor" }); }, 80);
}
function flashClick() { const c = $("#scr-cursor"); c.classList.add("click"); setTimeout(() => c.classList.remove("click"), 180); }
addEventListener("resize", () => { if (curPos) setTimeout(() => placeCursor(curPos.x, curPos.y), 50); });
$("#scr-toggle").onclick = () => {
  if (screenOn) return stopScreen();
  screenOn = true; $("#scr-toggle").textContent = t("stop"); screenLoop();
};
$("#scr-zoom").onclick = () => $("#screen-box").classList.toggle("zoom");

/* ---------- pantalla grande: pantalla completa, zoom y arrastre ---------- */
const screenBox = $("#screen-box");
let scrZoom = 1, scrX = 0, scrY = 0, lastTap = 0, fsT = null, fsHold = null;
function applyScr() {
  img.style.transform = `translate(${scrX}px, ${scrY}px) scale(${scrZoom})`;
  if (curPos) setTimeout(() => placeCursor(curPos.x, curPos.y), 180);
}
function isFull() { const b = document.getElementById("screen-box"); return !!(b && b.classList.contains("full")); }
let exitPulse = 0;
function pulseExit() {
  const b = $("#scr-exit");
  if (!b) return;
  b.classList.add("lit");
  clearTimeout(exitPulse);
  exitPulse = setTimeout(() => b.classList.remove("lit"), 1500);
}
function exitFull() {
  if (!isFull()) return;
  screenBox.classList.remove("full");
  document.body.classList.remove("screenfull");
  clearTimeout(fsHold); fsT = null;
  $("#scr-exit").classList.add("hidden");
  scrZoom = 1; scrX = 0; scrY = 0; applyScr();
  if (document.fullscreenElement) { try { document.exitFullscreen(); } catch {} }
}
function enterFull() {
  screenBox.classList.add("full");
  document.body.classList.add("screenfull");
  $("#scr-exit").classList.remove("hidden");
  scrZoom = 1; scrX = 0; scrY = 0; applyScr();
  pulseExit(); vibrate(6);
  if (!screenOn) { screenOn = true; $("#scr-toggle").textContent = t("stop"); screenLoop(); }
  if (screenBox.requestFullscreen) { try { screenBox.requestFullscreen({ navigationUI: "hide" }).catch(() => {}); } catch {} }
}
$("#scr-full").onclick = () => (isFull() ? exitFull() : enterFull());
$("#scr-exit").onclick = exitFull;
document.addEventListener("fullscreenchange", () => { if (!document.fullscreenElement) exitFull(); });
/* Pantalla completa = touchpad, con los mismos gestos que la pestaña Ratón:
   - un dedo: mover · tocar: clic · mantener sin moverte: clic derecho
   - tocar y volver a apoyar enseguida y mover: ARRASTRAR (soltar el dedo suelta)
   - dos dedos: desplazar (scroll) · tocar con dos dedos: clic derecho */
let fsLastTap = 0, fsClickT = null;
/* El clic de un toque espera un instante por si llega un segundo toque: así «tocar y arrastrar»
   no hace antes un clic suelto (que en el Explorador abriría el archivo en vez de moverlo) */
const FS_WAIT = 240;
screenBox.addEventListener("touchstart", (e) => {
  if (!isFull()) return;
  pulseExit();
  const now = performance.now();
  clearTimeout(fsHold);
  if (e.touches.length === 2) {
    if (fsT && fsT.drag) { flush(); send({ t: "button", b: "left", down: false }); }
    const m = mid(e.touches);
    fsT = { two: true, x: m.x, y: m.y, sy: m.y, t: now, moved: false };
    return;
  }
  if (e.touches.length !== 1) { fsT = null; return; }
  const p = e.touches[0];
  const second = fsClickT !== null && now - fsLastTap < FS_WAIT + 120;
  if (second) { clearTimeout(fsClickT); fsClickT = null; }
  fsT = { x: p.clientX, y: p.clientY, sx: p.clientX, sy: p.clientY, t: now, lastT: now, moved: false, held: false, second, drag: false };
  if (second) return;
  fsHold = setTimeout(() => {
    if (fsT && !fsT.moved && !fsT.two) { fsT.held = true; send({ t: "click", b: "right" }); vibrate(14); }
  }, 520);
}, { passive: true });
screenBox.addEventListener("touchmove", (e) => {
  if (!isFull() || !fsT) return;
  const now = performance.now();
  if (fsT.two) {
    if (e.touches.length < 2) return;
    const m = mid(e.touches), dy = m.y - fsT.y;
    fsT.y = m.y;
    if (Math.abs(m.y - fsT.sy) > 8) fsT.moved = true;
    scrollAcc += dy * 4 * cfg.scroll * (cfg.natural ? 1 : -1); queue();
    return;
  }
  if (e.touches.length !== 1) return;
  const p = e.touches[0], dt = now - fsT.lastT;
  const dx = p.clientX - fsT.x, dy = p.clientY - fsT.y;
  fsT.x = p.clientX; fsT.y = p.clientY; fsT.lastT = now;
  if (!fsT.moved && Math.hypot(p.clientX - fsT.sx, p.clientY - fsT.sy) > 8) {
    fsT.moved = true; clearTimeout(fsHold);
    if (fsT.second) {   // tocar + volver a apoyar y mover = arrastrar
      fsT.drag = true;
      send({ t: "button", b: "left", down: true }); vibrate(12); $("#scr-cursor").classList.add("click");
    }
  }
  if (!fsT.moved) return;
  const g = gain(Math.hypot(dx, dy), dt);
  acc.x += dx * g; acc.y += dy * g; queue(); askCursor();
}, { passive: true });
screenBox.addEventListener("touchend", (e) => {
  if (!isFull()) return;
  clearTimeout(fsHold);
  if (!fsT || e.touches.length) return;
  const now = performance.now(), quick = now - fsT.t < 300;
  if (fsT.drag) {
    flush(); send({ t: "button", b: "left", down: false }); $("#scr-cursor").classList.remove("click");
  } else if (fsT.two) {
    if (!fsT.moved && quick) { send({ t: "click", b: "right" }); vibrate(10); }
  } else if (fsT.second && !fsT.moved) {
    send({ t: "click", b: "left" }); send({ t: "click", b: "left" }); vibrate(8); flashClick();   // doble toque = doble clic
  } else if (!fsT.held && !fsT.moved && quick) {
    fsLastTap = now; vibrate(5); flashClick();
    fsClickT = setTimeout(() => { fsClickT = null; send({ t: "click", b: "left" }); }, FS_WAIT);
  }
  askCursor();
  fsT = null;
}, { passive: true });
screenBox.addEventListener("touchcancel", () => {
  clearTimeout(fsHold);
  if (fsT && fsT.drag) { flush(); send({ t: "button", b: "left", down: false }); $("#scr-cursor").classList.remove("click"); }
  fsT = null;
});
function ripple(cx, cy) {
  const d = document.createElement("div");
  d.className = "ripple"; d.style.left = cx + "px"; d.style.top = cy + "px";
  document.body.appendChild(d);
  setTimeout(() => d.remove(), 470);
}
let sTouch = null, sHold = null;
const norm = (cx, cy) => {
  const r = img.getBoundingClientRect();
  if (!r.width || !r.height) return { x: 0.5, y: 0.5 };
  return { x: Math.max(0, Math.min(1, (cx - r.left) / r.width)), y: Math.max(0, Math.min(1, (cy - r.top) / r.height)) };
};
/* Vista normal: el dedo va donde quieres en la imagen.
   - tocar: mover ahí (y clic si el modo es «Clic») · mantener: clic derecho · doble toque: zoom
   - deslizar el dedo: ARRASTRAR de verdad (ventanas, archivos, seleccionar texto...) */
let sDragRaf = 0, sDragAt = null;
function dragMoveTo(n) {
  sDragAt = n;
  if (sDragRaf) return;
  sDragRaf = requestAnimationFrame(() => { sDragRaf = 0; if (sDragAt) { send({ t: "tap", ...sDragAt, b: null }); placeCursor(sDragAt.x, sDragAt.y); } });
}
const canDragImg = () => !isFull() && scrZoom === 1 && !screenBox.classList.contains("zoom");
img.addEventListener("touchstart", (e) => {
  if (isFull()) { sTouch = null; clearTimeout(sHold); return; }
  if (e.touches.length !== 1) { if (sTouch && sTouch.drag) send({ t: "button", b: "left", down: false }); sTouch = null; clearTimeout(sHold); return; }
  const p = e.touches[0]; sTouch = { x: p.clientX, y: p.clientY, time: performance.now(), held: false, drag: false };
  clearTimeout(sHold);
  sHold = setTimeout(() => { if (sTouch && !sTouch.drag) { sTouch.held = true; const n = norm(sTouch.x, sTouch.y); send({ t: "tap", ...n, b: "right" }); vibrate(15); } }, 550);
}, { passive: true });
img.addEventListener("touchmove", (e) => {
  if (isFull() || !sTouch || sTouch.held) return;
  if (canDragImg() && e.touches.length === 1) e.preventDefault();   // sin zoom no hay nada que desplazar: el dedo es del PC
  const p = e.touches[0];
  if (!sTouch.drag && Math.hypot(p.clientX - sTouch.x, p.clientY - sTouch.y) > 10) {
    clearTimeout(sHold);
    if (!canDragImg()) { sTouch = null; return; }      // con zoom, deslizar mueve la imagen
    sTouch.drag = true;
    const n0 = norm(sTouch.x, sTouch.y);
    send({ t: "tap", ...n0, b: null });
    send({ t: "button", b: "left", down: true });
    $("#scr-cursor").classList.add("click"); vibrate(10);
  }
  if (sTouch.drag) { e.preventDefault(); dragMoveTo(norm(p.clientX, p.clientY)); }
}, { passive: false });
img.addEventListener("touchend", (e) => {
  clearTimeout(sHold);
  if (sTouch && sTouch.drag) {
    const p = e.changedTouches && e.changedTouches[0];
    if (sDragRaf) { cancelAnimationFrame(sDragRaf); sDragRaf = 0; }
    if (p) send({ t: "tap", ...norm(p.clientX, p.clientY), b: null });
    send({ t: "button", b: "left", down: false });
    $("#scr-cursor").classList.remove("click");
    sTouch = null;
    return;
  }
  if (isFull() || !sTouch || sTouch.held) { sTouch = null; return; }
  const now = performance.now();
  /* doble toque = ampliar / reducir */
  if (now - lastTap < 300) {
    lastTap = 0;
    scrZoom = scrZoom > 1 ? 1 : 2;
    if (scrZoom === 1) { scrX = 0; scrY = 0; }
    applyScr(); vibrate(8);
    sTouch = null;
    return;
  }
  lastTap = now;
  const n = norm(sTouch.x, sTouch.y);
  send({ t: "tap", ...n, b: $("#scr-mode").value === "click" ? "left" : null });
  placeCursor(n.x, n.y); if ($("#scr-mode").value === "click") flashClick();
  ripple(sTouch.x, sTouch.y); vibrate(5);
  sTouch = null;
});
img.addEventListener("touchcancel", () => {
  clearTimeout(sHold);
  if (sTouch && sTouch.drag) { send({ t: "button", b: "left", down: false }); $("#scr-cursor").classList.remove("click"); }
  sTouch = null;
});
img.addEventListener("pointerup", (e) => {
  if (isFull() || e.pointerType !== "mouse") return;
  send({ t: "tap", ...norm(e.clientX, e.clientY), b: $("#scr-mode").value === "click" ? "left" : null });
  ripple(e.clientX, e.clientY);
});

/* ---------- música ---------- */
let mediaState = null, mediaAt = 0, seeking = false, artKey = null, artTries = 0;
const ART_NOTE = '<svg viewBox="0 0 24 24"><path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/></svg>';
function onState(m) {
  if (m.media !== undefined) { mediaState = m.media; mediaAt = performance.now(); renderMedia(); }
  if (m.stats) renderStats(m.stats);
  if (m.audio) renderAudio(m.audio);
  if (m.timers) { timers = m.timers; renderTimers(); }
  if (m.clip !== undefined && m.clip !== onState.clip) { onState.clip = m.clip; if (current === "files") loadClips(); }
}
function renderMedia() {
  const m = mediaState;
  $("#np-title").textContent = m && m.title ? m.title : t("nothing");
  $("#np-artist").textContent = m ? [m.artist, m.album].filter(Boolean).join(" · ") : "";
  $("#np-app").textContent = m && m.app ? m.app : "";
  $("#play").innerHTML = m && m.playing
    ? '<svg viewBox="0 0 24 24"><rect x="6" y="4" width="4" height="16" rx="1" class="fill"/><rect x="14" y="4" width="4" height="16" rx="1" class="fill"/></svg>'
    : '<svg viewBox="0 0 24 24"><path d="M7 4v16l13-8z" class="fill"/></svg>';
  const art = $("#art");
  if (m && m.hasArt) {
    if (artKey !== m.artKey) {
      artKey = m.artKey;
      artTries = 0;
      /* <img> directo con el token en la URL: el navegador la pinta y la cachea sola.
         Si falla, se vuelve al icono y se reintenta en el siguiente estado. */
      art.innerHTML = "";
      art.style.backgroundImage = "";
      const img = new Image();
      img.className = "art-img";
      img.alt = "";
      img.onerror = () => {
        if (artKey !== m.artKey) return;
        art.innerHTML = ART_NOTE;
        if (++artTries < 3) artKey = null;   /* reintenta con el siguiente estado; luego se rinde */
      };
      img.src = "/api/art?k=" + encodeURIComponent(m.artKey) + (token ? "&t=" + encodeURIComponent(token) : "");
      art.appendChild(img);
    }
  } else if (artKey !== null || !art.innerHTML) { artKey = null; art.style.backgroundImage = ""; art.innerHTML = ART_NOTE; }
  tickMedia();
  if (window.info.lyrics) loadLyrics(false);
}
function tickMedia() {
  const m = mediaState;
  if (!m || !m.duration) { $("#seek").value = 0; $("#t-pos").textContent = "0:00"; $("#t-dur").textContent = "0:00"; return; }
  let pos = m.position + (m.playing ? (performance.now() - mediaAt) / 1000 : 0);
  pos = Math.min(pos, m.duration);
  if (!seeking) { $("#seek").max = Math.round(m.duration); $("#seek").value = Math.round(pos); }
  $("#t-pos").textContent = fmtTime(seeking ? $("#seek").value : pos); $("#t-dur").textContent = fmtTime(m.duration);
}
setInterval(() => { if (current === "media") tickMedia(); }, 500);
$("#seek").addEventListener("input", () => { seeking = true; tickMedia(); });
$("#seek").addEventListener("change", () => { send({ t: "media", a: "seek", v: +$("#seek").value }); seeking = false; });
$$("[data-media]").forEach((b) => (b.onclick = () => { send({ t: "media", a: b.dataset.media }); vibrate(); }));

/* ---------- volumen, micro, letras ---------- */
let volDragging = false, lyr = null, lyrKey = null;
function renderAudio(a) {
  if (a.volume !== undefined && !volDragging) { $("#vol").value = a.volume; $("#vol-v").textContent = a.volume + "%"; }
  $("#mute-btn").innerHTML = a.muted
    ? '<svg viewBox="0 0 24 24"><path d="M11 5 6 9H2v6h4l5 4z" class="fill"/><path d="m22 9-6 6M16 9l6 6"/></svg>'
    : '<svg viewBox="0 0 24 24"><path d="M11 5 6 9H2v6h4l5 4z" class="fill"/><path d="M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13"/></svg>';
  const mb = $("#mic-btn");
  mb.classList.toggle("hidden", a.hasMic === false);
  mb.classList.toggle("off", !!a.micMuted);
  mb.querySelector("span").textContent = t(a.micMuted ? "micOff" : "micOn");
}
$("#vol").addEventListener("input", () => {
  volDragging = true; $("#vol-v").textContent = $("#vol").value + "%";
  clearTimeout(renderAudio.h); renderAudio.h = setTimeout(() => send({ t: "volume", v: +$("#vol").value }), 60);
});
$("#vol").addEventListener("change", () => { send({ t: "volume", v: +$("#vol").value }); setTimeout(() => (volDragging = false), 800); });
$("#mute-btn").onclick = () => { send({ t: "mute" }); vibrate(); };
$("#mic-btn").onclick = () => { send({ t: "mic" }); vibrate(20); };
async function loadLyrics(force) {
  const key = mediaState && mediaState.title ? mediaState.title + "|" + mediaState.artist : null;
  if (!force && key === lyrKey) return;
  lyrKey = key; lyr = null; renderLyrics();
  if (!key) return;
  try { const d = await api("/api/lyrics").then((r) => r.json()); if (!d.off && d.key === key) lyr = d; } catch {}
  renderLyrics();
}
function renderLyrics() {
  const el = $("#lyrics");
  if (!lyr || lyr.loading || lyr.none || (!(lyr.synced && lyr.synced.length) && !lyr.plain)) { el.classList.add("hidden"); return; }
  el.classList.remove("hidden");
  if (!(lyr.synced && lyr.synced.length)) { el.classList.add("plain"); el.textContent = lyr.plain; return; }
  el.classList.remove("plain");
  const m = mediaState || {};
  const pos = (m.position || 0) + (m.playing ? (performance.now() - mediaAt) / 1000 : 0);
  let i = -1; while (i + 1 < lyr.synced.length && lyr.synced[i + 1][0] <= pos) i++;
  const at = (k) => (lyr.synced[k] ? lyr.synced[k][1] : "");
  el.innerHTML = `<div class="prev">${esc(at(i - 1))}</div><div class="cur">${esc(at(i) || "♪")}</div><div class="next">${esc(at(i + 1))}</div>`;
}
setInterval(() => { if (current === "media" && lyr) renderLyrics(); }, 400);

/* ---------- temporizadores ---------- */
let timers = [];
function renderTimers() {
  const el = $("#timers"); if (!el) return;
  el.innerHTML = "";
  timers.forEach((x) => {
    const left = Math.max(0, x.at - Date.now() / 1000);
    const div = document.createElement("div"); div.className = "item";
    div.innerHTML = `<div class="name">⏰ ${esc(x.text)}<small>${fmtTime(left)}</small></div><button>✕</button>`;
    div.querySelector("button").onclick = () => send({ t: "untimer", id: x.id });
    el.appendChild(div);
  });
}
setInterval(() => { if (current === "pc" && timers.length) renderTimers(); }, 1000);
function startTimer(min) {
  send({ t: "timer", min, text: $("#tm-text").value.trim() || t("reminder") });
  $("#tm-text").value = ""; vibrate(); toast(`⏰ ${min} min`);
  if (window.Notification && Notification.permission === "default") Notification.requestPermission().catch(() => {});
}
$("#tm-go").onclick = () => startTimer(+$("#tm-min").value || 10);
$$("[data-tmq]").forEach((b) => (b.onclick = () => startTimer(+b.dataset.tmq)));

/* ---------- apps del PC ---------- */
async function loadApps() {
  try {
    const apps = await api("/api/apps").then((r) => r.json());
    const g = $("#appgrid"); g.innerHTML = "";
    apps.forEach((a) => {
      const b = document.createElement("button"); b.className = "appbtn";
      const qTok = token ? "&t=" + encodeURIComponent(token) : "";
      const src = "/api/appicon?p=" + encodeURIComponent(a.exe || a.path) + qTok;
      const im = document.createElement("img");
      im.alt = "";
      im.src = src;
      im.onerror = () => {
        const ph = document.createElement("span");
        ph.className = "ph";
        ph.textContent = (a.name || "?")[0];
        im.replaceWith(ph);
      };
      const sp = document.createElement("span");
      sp.textContent = a.name || "";
      b.append(im, sp);
      b.onclick = () => { send({ t: "launchapp", path: a.path }); vibrate(10); toast("↗ " + a.name); };
      g.appendChild(b);
    });
  } catch {}
}

/* ---------- archivos ---------- */
$("#file-btn").onclick = () => $("#file-in").click();
$("#file-in").onchange = () => { const f = [...$("#file-in").files]; $("#file-in").value = ""; if (f.length) upload(f); };
function upload(files) {
  const fd = new FormData();
  let total = 0;
  files.forEach((f) => { fd.append("file", f, f.name); total += f.size; });
  const xhr = new XMLHttpRequest();
  const prog = $("#up-prog"), bar = $("#up-prog div"), st = $("#up-status");
  prog.classList.remove("hidden"); bar.style.width = "0";
  const t0 = performance.now();
  xhr.upload.onprogress = (e) => {
    if (!e.lengthComputable) return;
    bar.style.width = (100 * e.loaded / e.total).toFixed(1) + "%";
    const speed = e.loaded / Math.max(1, (performance.now() - t0) / 1000);
    st.textContent = `${t("uploading")} ${files.length} · ${fmtSize(e.loaded)} / ${fmtSize(e.total)} · ${fmtSize(speed)}/s`;
  };
  xhr.onload = () => {
    prog.classList.add("hidden");
    if (xhr.status === 200) { st.textContent = `${t("uploaded")}: ${files.length} (${fmtSize(total)})`; vibrate(20); loadFiles(); }
    else st.textContent = xhr.responseText || "Error";
  };
  xhr.onerror = () => { prog.classList.add("hidden"); st.textContent = t("offline"); };
  xhr.open("POST", "/api/upload/received");
  if (token) xhr.setRequestHeader("X-Token", token);
  xhr.send(fd);
}
function fileRow(area, f, canDelete) {
  const qTok = token ? "?t=" + encodeURIComponent(token) : "";
  const url = `/api/files/${area}/${encodeURIComponent(f.name)}`;
  const div = document.createElement("div"); div.className = "item";
  div.innerHTML = `<div class="name">${esc(f.name)}<small>${fmtSize(f.size)} · ${new Date(f.mtime * 1000).toLocaleString()}</small></div>
    <a href="${url}${qTok}" download="${esc(f.name)}">${t("download")}</a>${canDelete ? `<button>${t("del")}</button>` : ""}`;
  if (canDelete) div.querySelector("button").onclick = async () => { await api(url, { method: "DELETE" }); loadFiles(); };
  return div;
}
/* Descargas en iPhone con Nega en la pantalla de inicio: abrir el archivo dentro de la app lo
   enseña a pantalla completa SIN botón de volver (no hay barra de Safari) y te quedas atrapado.
   En su lugar se baja aquí y se abre el menú de compartir de iOS (Guardar imagen, Guardar en
   Archivos, AirDrop...). Si iOS no deja compartir archivos, se abre en Safari, que sí tiene «Listo». */
const dlCache = new Map();
document.addEventListener("click", async (e) => {
  const a = e.target.closest && e.target.closest("a[download]");
  if (!a || !(isIOS && standalone)) return;
  e.preventDefault();
  const href = a.getAttribute("href");
  const name = a.getAttribute("download") || a.textContent.split(" · ")[0].trim() || "archivo";
  const en = lang === "en";
  const openOutside = () => window.open(href, "_blank");
  let file = dlCache.get(href);
  if (!file) {
    const old = a.textContent;
    a.textContent = en ? "Preparing…" : "Preparando…";
    try {
      const r = await fetch(href, { credentials: "same-origin", headers: token ? { "X-Token": token } : {} });
      if (!r.ok) throw new Error(String(r.status));
      const b = await r.blob();
      file = new File([b], name, { type: b.type || "application/octet-stream" });
      dlCache.set(href, file);
    } catch { a.textContent = old; toast(en ? "Could not download" : "No se pudo descargar"); return; }
    a.textContent = old;
  }
  if (!(navigator.canShare && navigator.canShare({ files: [file] }))) { openOutside(); return; }
  try {
    await navigator.share({ files: [file] });
  } catch (err) {
    /* el permiso del toque puede caducar mientras se bajaba: un segundo toque ya lo abre al momento */
    if (err && err.name === "NotAllowedError") { a.dataset.ready = "1"; toast(en ? "Ready: tap again to save" : "Listo: toca otra vez para guardarlo"); }
  }
});
function fill(el, rows) { el.innerHTML = ""; if (!rows.length) el.innerHTML = `<p class="muted">${t("empty")}</p>`; rows.forEach((r) => el.appendChild(r)); }
async function loadFiles() {
  try {
    const [shelf, rec] = await Promise.all([api("/api/files/shelf").then((r) => r.json()), api("/api/files/received").then((r) => r.json())]);
    fill($("#shelf"), shelf.map((f) => fileRow("shelf", f, false)));
    fill($("#received"), rec.slice(0, 30).map((f) => fileRow("received", f, true)));
  } catch {}
  loadClips();
}
function copyLocal(text) {
  if (navigator.clipboard && window.isSecureContext) return navigator.clipboard.writeText(text);
  const ta = document.createElement("textarea"); ta.value = text; ta.style.position = "fixed"; ta.style.opacity = "0";
  document.body.appendChild(ta); ta.select(); document.execCommand("copy"); ta.remove();
  return Promise.resolve();
}
async function loadClips() {
  if (window.info && window.info.remoteClip === false) {
    $("#clips").innerHTML = `<p class="muted">Portapapeles remoto desactivado en el PC.</p>`;
    return;
  }
  try {
    const items = await api("/api/clip").then((r) => r.json());
    fill($("#clips"), items.slice(0, 40).map((it) => {
      const div = document.createElement("div"); div.className = "item";
      if (it.type === "text") {
        div.innerHTML = `<div class="clip-text">${it.pinned ? "📌 " : ""}${esc(it.value)}</div><button>📌</button>`;
        div.querySelector(".clip-text").onclick = () => copyLocal(it.value).then(() => toast(t("copied")));
      } else {
        const qTok = token ? "?t=" + encodeURIComponent(token) : "";
        const links = it.value.map((f, i) => f.dir || f.missing ? `<span class="muted">${esc(f.name)} (${t("folder")})</span>`
          : `<a href="/api/clip/${it.id}/${i}${qTok}" download>${esc(f.name)} · ${fmtSize(f.size)}</a>`).join("<br>");
        div.innerHTML = `<div class="name" style="white-space:normal">📎 ${it.value.length} ${t("files")}<br>${links}</div><button>📌</button>`;
      }
      div.querySelector("button").onclick = async () => { await api("/api/clip", { method: "POST", json: { pin: it.id, value: !it.pinned } }); loadClips(); };
      return div;
    }));
  } catch {}
}
$("#clip-send").onclick = () => { const s = $("#clip-in").value; if (s) { send({ t: "clipset", s }); toast(t("sent")); } };
$("#clip-paste").onclick = () => { const s = $("#clip-in").value; if (s) { send({ t: "clipset", s, paste: true }); toast(t("sent")); } };

/* ---------- botones personalizables ---------- */
let macros = [], group = LS.get("group", "slides"), editing = false, editId = null;
const GROUPS = ["slides", "movies", "games", "work", "apps", "custom"];
function renderMacros() {
  const gEl = $("#groups"); if (!gEl) return;
  gEl.innerHTML = "";
  GROUPS.forEach((g) => {
    const b = document.createElement("button"); b.textContent = t("g_" + g);
    b.classList.toggle("on", g === group);
    b.onclick = () => { group = g; LS.set("group", g); renderMacros(); };
    gEl.appendChild(b);
  });
  const grid = $("#macros"); grid.innerHTML = "";
  const list = macros.filter((m) => (m.group || "custom") === group);
  if (!list.length) grid.innerHTML = `<p class="muted" style="grid-column:1/-1">${t("empty")}</p>`;
  list.forEach((m) => {
    const b = document.createElement("button");
    if (editing) b.classList.add("edit");
    b.innerHTML = `<span class="ic">${esc(m.icon || "★")}</span><span>${esc(m.label)}</span>`;
    b.onclick = () => editing ? openEditor(m) : (send({ t: "macro", id: m.id }), vibrate());
    grid.appendChild(b);
  });
  $("#m-edit").textContent = editing ? t("done") : t("edit");
  const sel = $("#m-group"); sel.innerHTML = GROUPS.map((g) => `<option value="${g}">${esc(t("g_" + g))}</option>`).join("");
}
$("#m-edit").onclick = () => { editing = !editing; renderMacros(); };
$("#m-add").onclick = () => openEditor(null);
const TAGS = { "texto:": "text", "text:": "text", "abrir:": "open", "open:": "open", "web:": "url", "url:": "url", "teclas:": "keys", "keys:": "keys" };
function toActions(type, value) {
  const parts = value.split(/\s+;\s+/).map((s) => s.trim()).filter(Boolean);
  return parts.map((p) => {
    const w = p.match(/^(wait|espera)\s+(\d+)$/i); if (w) return { wait: +w[2] };
    const tag = Object.keys(TAGS).find((k) => p.toLowerCase().startsWith(k));
    if (tag) return { [TAGS[tag]]: p.slice(tag.length).trim() };
    return { [type]: p };
  });
}
function fromActions(acts) {
  const type = Object.keys(acts[0] || { keys: "" })[0];
  const val = acts.map((a) => { const [k, v] = Object.entries(a)[0]; return k === "wait" ? `wait ${v}` : k === type ? v : `${{ text: "texto", open: "abrir", url: "web", keys: "teclas" }[k]}: ${v}`; }).join(" ; ");
  return { type: type === "wait" ? "keys" : type, val };
}
function openEditor(m) {
  editId = m ? m.id : null;
  $("#m-label").value = m ? m.label : ""; $("#m-icon").value = m ? m.icon : "★";
  $("#m-group").value = m ? m.group : (group || "custom");
  const fa = fromActions(m ? m.actions : [{ keys: "" }]);
  $("#m-type").value = fa.type; $("#m-value").value = fa.val;
  $("#m-del").classList.toggle("hidden", !m);
  $("#m-dialog").showModal();
}
$("#m-dialog").addEventListener("close", async () => {
  const rv = $("#m-dialog").returnValue;
  if (rv === "cancel" || !rv) return;
  let list = macros.slice();
  if (rv === "delete") list = list.filter((x) => x.id !== editId);
  else {
    const item = { id: editId || Math.random().toString(16).slice(2, 10), label: $("#m-label").value.trim() || "★",
      icon: $("#m-icon").value.trim() || "★", group: $("#m-group").value, actions: toActions($("#m-type").value, $("#m-value").value) };
    const i = list.findIndex((x) => x.id === editId);
    if (i >= 0) list[i] = item; else list.push(item);
  }
  try { const r = await api("/api/macros", { method: "PUT", json: list }).then((r) => r.json()); macros = r.macros; renderMacros(); }
  catch (e) { toast(e.message); }
});

/* ---------- PC ---------- */
function renderStats(s) {
  const tile = (v, label, pct) => `<div class="tile4"><i style="height:${Math.max(0, Math.min(100, pct || 0))}%"></i><b>${v}</b><span>${label}</span></div>`;
  /* tiempo encendido legible: «45 min», «3 h 20 min», «2 d 4 h» (antes «0d 0h» la primera hora) */
  const u = Math.max(0, Math.floor(s.uptime || 0));
  const up = !s.uptime ? "" : u < 3600 ? `${Math.max(1, Math.floor(u / 60))} min`
    : u < 86400 ? `${Math.floor(u / 3600)} h ${Math.floor(u % 3600 / 60)} min` : `${Math.floor(u / 86400)} d ${Math.floor(u % 86400 / 3600)} h`;
  /* rendimiento como el Administrador de tareas: CPU, RAM, GPU y actividad del disco
     (lo que hace ahora, no lo lleno que está) */
  const tiles = [tile(Math.round(s.cpu) + "%", t("cpu"), s.cpu), tile(Math.round(s.ram) + "%", t("ram"), s.ram)];
  if (s.gpu !== undefined) tiles.push(tile(Math.round(s.gpu) + "%", "GPU", s.gpu));
  if (s.diskBusy !== undefined) tiles.push(tile(Math.round(s.diskBusy) + "%", t("disk"), s.diskBusy));
  if (s.battery) tiles.push(tile(s.battery.percent + "%", t("battery"), s.battery.percent));
  if (tiles.length < 4) tiles.push(tile(up, t("uptime"), 0));
  const html = tiles.slice(0, 4).join("");
  $("#stats").innerHTML = html; $("#np-stats").innerHTML = html;
  if (s.host) { $("#host").textContent = s.host; $("#pc-name").textContent = s.host; }
}
$$("[data-power]").forEach((b) => {
  let timer = null, startT = 0;
  const fillEl = b.querySelector(".fill");
  const HOLD = b.dataset.power === "lock" || b.dataset.power === "cancel" || b.dataset.power === "screenoff" ? 500 : 1500;
  const stop = () => { clearInterval(timer); timer = null; fillEl.style.transform = "scaleX(0)"; };
  const begin = (e) => {
    e.preventDefault(); startT = performance.now();
    timer = setInterval(() => {
      const p = (performance.now() - startT) / HOLD; fillEl.style.transform = `scaleX(${Math.min(1, p)})`;
      if (p >= 1) { stop(); send({ t: "power", a: b.dataset.power }); vibrate(40); toast("✓"); }
    }, 30);
  };
  b.addEventListener("pointerdown", begin);
  ["pointerup", "pointerleave", "pointercancel"].forEach((ev) => b.addEventListener(ev, () => { if (timer) { stop(); toast(t("holdIt")); } }));
  b.addEventListener("contextmenu", (e) => e.preventDefault());
});
function segBind(id, val, onSet) {
  const btns = $$(`#${id} button`);
  const mark = (v) => btns.forEach((b) => b.classList.toggle("on", b.dataset.v === String(v)));
  mark(val);
  btns.forEach((b) => (b.onclick = () => { mark(b.dataset.v); onSet(b.dataset.v); vibrate(5); }));
}
segBind("seg-speed", cfg.sens, (v) => { cfg.sens = +v; LS.set("sens", cfg.sens); });
segBind("seg-scroll", cfg.scroll, (v) => { cfg.scroll = +v; LS.set("scroll", cfg.scroll); });
const look = LS.get("look", "frost");
document.body.classList.toggle("dark", look === "dark");
segBind("seg-look", look, (v) => { LS.set("look", v); document.body.classList.toggle("dark", v === "dark"); });
$("#natural").checked = cfg.natural; $("#natural").onchange = () => { cfg.natural = $("#natural").checked; LS.set("natural", cfg.natural); };
$("#unpair").onclick = () => { if (confirm(t("confirmUnpair"))) unpaired(); };
$("#lang").onclick = () => { lang = lang === "es" ? "en" : "es"; LS.set("lang", lang); applyLang(); };

/* ---------- cámara: este móvil como webcam del PC ---------- */
const CAM_TXT = {
  es: {
    secureTitle: "Hace falta una conexión segura",
    secureBody: "Safari y Chrome no dejan usar la cámara desde una dirección http. Abre la app una vez en modo seguro, acepta el aviso del certificado y la cámara se enciende sola.",
    secureBtn: "Abrir en modo seguro",
    denied: "No hay permiso para la cámara. Actívalo en Ajustes → Safari → Cámara y vuelve a intentarlo.",
    noCam: "No encuentro ninguna cámara en este móvil.",
    pcOff: "No hay conexión con el PC. Comprueba que Nega está abierto y en la misma Wi-Fi.",
    camOff: "El PC no tiene cámara virtual lista.",
    prepBtn: "Preparar la cámara del PC",
    prepping: "Preparando el PC…",
    starting: "Encendiendo la cámara…",
    sending: "PC recibiendo ✓",
    waiting: "Esperando al PC…",
    ready: "El PC ya tiene la cámara «{d}». Elígela en Zoom, Meet o Teams.",
    torch: "Linterna no disponible",
    live: "Dejar de emitir",
    dark: "La cámara sigue emitiendo · toca para volver",
    slow: "La cámara no responde. Cierra las demás apps que la estén usando y vuelve a intentarlo.",
  },
  en: {
    secureTitle: "A secure connection is needed",
    secureBody: "Safari and Chrome block the camera on a plain http address. Open the app once in secure mode, accept the certificate warning and the camera starts by itself.",
    secureBtn: "Open in secure mode",
    denied: "No camera permission. Allow it in Settings → Safari → Camera and try again.",
    noCam: "No camera found on this phone.",
    pcOff: "Not connected to the PC. Check that Nega is open and on the same Wi-Fi.",
    camOff: "The PC has no virtual camera ready.",
    prepBtn: "Set up the PC camera",
    prepping: "Setting up the PC…",
    starting: "Starting the camera…",
    sending: "PC receiving ✓",
    waiting: "Waiting for the PC…",
    ready: "The PC now has the camera «{d}». Pick it in Zoom, Meet or Teams.",
    torch: "Torch not available",
    live: "Stop streaming",
    dark: "The camera keeps streaming · tap to go back",
    slow: "The camera is not responding. Close any other app using it and try again.",
  },
};
const ct = (k, v) => {
  const s = (CAM_TXT[lang] || CAM_TXT.es)[k] || CAM_TXT.es[k] || "";
  return v ? s.replace("{d}", v) : s;
};
const cam = {
  stream: null, track: null, ws: null, live: false, facing: "environment",
  w: 0, h: 0, bw: 0, bh: 0, rot: Number(LS.get("camRot", 0)) ? 90 : 0, fps: 30, quality: 0.72, encodeMs: 0,
  sent: 0, bytes: 0, skipped: 0, t0: 0, busy: false,
  canvas: null, ctx: null, status: null, wake: null, toldDevice: false,
  rvfc: 0, lastGrab: 0, loopTimer: null, tickTimer: null,
};
function camStats(text) { $("#cam-stats").textContent = text || ""; }
function camNote(text) {
  const n = $("#cam-note");
  n.innerHTML = `<b>${esc(text)}</b>`;
  n.classList.remove("hidden");
}
async function openCam(force) {
  $("#cam").classList.remove("hidden");
  $("#cam-note").classList.add("hidden");
  camStats("");
  /* el PC puede pedir que no arranque sola (Ajustes → Cámara del móvil) */
  if (!force && !cam.live && window.info && window.info.camOpts && window.info.camOpts.autostart === false) {
    const n = $("#cam-note");
    n.innerHTML = `<button id="cam-go">${esc(ct("camOpen"))}</button>`;
    n.classList.remove("hidden");
    $("#cam-go").onclick = () => openCam(true);
    return;
  }
  if (!window.isSecureContext || !navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
    const port = window.info.camPort || (+(location.port || 80) + 1);
    const url = `https://${location.hostname}:${port}/#t=${encodeURIComponent(token || "")}&cam=1`;
    const n = $("#cam-note");
    n.innerHTML = `<b>${esc(ct("secureTitle"))}</b>${esc(ct("secureBody"))}<button id="cam-secure">${esc(ct("secureBtn"))}</button>`;
    n.classList.remove("hidden");
    $("#cam-secure").onclick = () => { location.href = url; };
    return;
  }
  await camStart();
}
/* al recargar o cerrar la pestaña, suelta la cámara (si no, el móvil la deja ocupada) */
addEventListener("pagehide", () => { if (cam.live || cam.stream) camStop(true); });
let camStarting = false;
async function camStart() {
  if (camStarting) return;
  camStarting = true;
  try { await camStartReal(); } finally { camStarting = false; }
}
async function camStartReal() {
  camStop(true);
  const [tw, th, qfps] = $("#cam-q").value.split("x").map(Number);
  /* los fps los manda el PC (Ajustes → Cámara), así el móvil no envía de más */
  const pfps = window.info && window.info.camOpts && window.info.camOpts.fps;
  const tfps = (pfps && pfps > 0) ? pfps : qfps;
  camNote(ct("starting"));
  let stream;
  try {
    stream = await Promise.race([
      navigator.mediaDevices.getUserMedia({
        audio: false,
        video: {
          facingMode: cam.facing,
          width: { ideal: tw }, height: { ideal: th },
          frameRate: { ideal: tfps, max: tfps },
        },
      }),
      new Promise((_, rej) => setTimeout(() => { const e = new Error("slow"); e.name = "TimeoutError"; rej(e); }, 14000)),
    ]);
  } catch (e) {
    const s = `${e.name} ${e.message}`;
    camNote(/Timeout|slow/i.test(s) ? ct("slow")
      : /NotAllowed|Permission|Security/i.test(s) ? ct("denied")
      : /NotFound|Devices/i.test(s) ? ct("noCam")
      : (e.message || ct("noCam")));
    return;
  }
  cam.stream = stream;
  const v = $("#cam-video");
  v.srcObject = stream;
  try { await v.play(); } catch {}
  if (!v.videoWidth) await new Promise((r) => v.addEventListener("loadedmetadata", r, { once: true }));
  const vw = v.videoWidth || tw, vh = v.videoHeight || th;
  let w = Math.min(tw, vw); w -= w % 2;
  let h = Math.round((w * vh) / vw); h -= h % 2;
  cam.bw = w; cam.bh = h;
  cam.fps = tfps;
  cam.canvas = document.createElement("canvas");
  camApplySize();
  cam.ctx = cam.canvas.getContext("2d", { alpha: false, desynchronized: true });
  cam.track = stream.getVideoTracks()[0] || null;
  $("#cam").classList.toggle("mirror", cam.facing === "user");
  camTorchIcon();
  camNote(ct("starting"));
  await camOpenWs();
  cam.live = true; cam.sent = 0; cam.bytes = 0; cam.skipped = 0; cam.busy = false;
  cam.t0 = performance.now(); cam.lastGrab = 0;
  camLoop(); camTick();
  camWake();
  $("#cam-badge").textContent = `${cam.w}×${cam.h} · ${tfps} fps`;
  $("#cam-note").classList.add("hidden");
  $("#cam-live").classList.add("rec");
  $("#cam-live").setAttribute("aria-label", ct("live"));
}
function camOpenWs() {
  return new Promise((resolve) => {
    const proto = location.protocol === "https:" ? "wss" : "ws";
    const url = `${proto}://${location.host}/api/cam/ws?t=${encodeURIComponent(token || "")}`;
    let s;
    try { s = new WebSocket(url); } catch { camNote(ct("pcOff")); return resolve(); }
    s.binaryType = "arraybuffer";
    const fail = setTimeout(() => { if (s.readyState !== 1) { try { s.close(); } catch {} camNote(ct("pcOff")); resolve(); } }, 6000);
    s.onopen = () => {
      clearTimeout(fail);
      cam.ws = s;
      s.send(JSON.stringify({ t: "start", w: cam.w, h: cam.h, fps: cam.fps, name: guessName() }));
      resolve();
    };
    s.onmessage = (e) => {
      let m;
      try { m = JSON.parse(e.data); } catch { return; }
      if (m.t !== "cam") return;
      cam.status = m;
      /* solo es fatal si la cámara no llegó a abrirse; un fotograma suelto no */
      if (m.error && !m.active) {
        if (/virtual|cámara virtual|camera|pyvirtualcam/i.test(m.error)) camNoVirtual(m);
        else camNote(m.error);
        camStop(true);
        return;
      }
      camShowStatus(m);
    };
    s.onerror = () => { clearTimeout(fail); camNote(ct("pcOff")); resolve(); };
    s.onclose = () => {
      if (cam.ws === s) cam.ws = null;
      if (cam.live) { camNote(ct("pcOff")); camStop(true); }
    };
  });
}
/* el PC no tiene cámara virtual: se arregla desde aquí, sin tocar OBS */
function camNoVirtual(st) {
  const n = $("#cam-note");
  const why = (st && st.setup && (st.setup.error || st.setup.note)) || "";
  n.innerHTML = `<b>${esc(ct("camOff"))}</b>${why ? `<span class="muted">${esc(why)}</span>` : ""}<button id="cam-prep">${esc(ct("prepBtn"))}</button>`;
  n.classList.remove("hidden");
  $("#cam-prep").onclick = async () => {
    const b = $("#cam-prep");
    b.disabled = true; b.textContent = ct("prepping");
    try {
      const r = await fetch("/api/cam/prepare", { method: "POST", headers: { "X-Token": token || "" } }).then((x) => x.json());
      if (r && r.ok) { n.classList.add("hidden"); await camStart(); }
      else camNoVirtual(r);
    } catch { camNote(ct("pcOff")); }
    if (b) { b.disabled = false; b.textContent = ct("prepBtn"); }
  };
}

function camShowStatus(st, fps, kbps) {
  const f = fps != null ? fps : (st.fpsReal || 0);
  const k = kbps != null ? kbps : (st.kbps || 0);
  const head = st.stale ? ct("waiting") : ct("sending");
  camStats(`${head} · ${cam.w}x${cam.h} · ${Math.round(f)} fps · ${(k / 1000).toFixed(1)} Mbps · ${Math.round(st.decodeMs || 0)} ms`);
  $("#cam-badge").textContent = `${st.stale ? "⏸" : "●"} ${cam.w}×${cam.h} · ${cam.fps} fps`;
  $("#cam-badge").classList.toggle("rec", !st.stale);
  if (st.device && !cam.toldDevice) { cam.toldDevice = true; toast(ct("ready", st.device)); }
}
function camLoop() {
  const v = $("#cam-video");
  clearInterval(cam.loopTimer);
  if (!v.requestVideoFrameCallback) {
    cam.loopTimer = setInterval(camGrab, Math.max(16, 1000 / cam.fps));
    return;
  }
  const step = (now) => {
    if (!cam.live) return;
    cam.rvfc = v.requestVideoFrameCallback(step);
    if (now - cam.lastGrab >= 1000 / cam.fps - 1.5) { cam.lastGrab = now; camGrab(); }
  };
  cam.rvfc = v.requestVideoFrameCallback(step);
}
/* Vertical u horizontal: el marco que se manda al PC (y el canvas) cambia de forma */
function camApplySize() {
  cam.w = cam.rot ? cam.bh : cam.bw;
  cam.h = cam.rot ? cam.bw : cam.bh;
  if (cam.canvas) { cam.canvas.width = cam.w; cam.canvas.height = cam.h; }
  const b = $("#cam-rot");
  if (b) { b.classList.toggle("on", !!cam.rot); b.setAttribute("aria-pressed", cam.rot ? "true" : "false"); }
}
/* Si el móvil gira, el vídeo cambia de forma (p. ej. 1280x720 -> 720x1280). Antes se seguía
   pintando con el tamaño del arranque y la imagen salía estirada: se rehace el marco */
function camFollowVideo(v) {
  const vw = v.videoWidth, vh = v.videoHeight;
  if (!vw || !vh || !cam.bw || !cam.bh) return;
  if ((vw > vh) === (cam.bw > cam.bh) && Math.abs(vw / vh - cam.bw / cam.bh) < 0.02) return;
  const long = Math.max(cam.bw, cam.bh);
  let w, h;
  if (vw >= vh) { w = Math.min(long, vw); h = Math.round((w * vh) / vw); }
  else { h = Math.min(long, vh); w = Math.round((h * vw) / vh); }
  w -= w % 2; h -= h % 2;
  if (w < 16 || h < 16) return;
  cam.bw = w; cam.bh = h;
  camApplySize();
  camSendFormat();
}
/* manda la forma nueva al PC para que la cámara virtual cambie de tamaño en caliente */
function camSendFormat() {
  if (cam.ws && cam.ws.readyState === 1) {
    cam.ws.send(JSON.stringify({ t: "start", w: cam.w, h: cam.h, fps: cam.fps, name: guessName() }));
  }
}
async function camGrab() {
  const s = cam.ws;
  if (!cam.live || !s || s.readyState !== 1) return;
  /* hasta dos fotogramas comprimiéndose a la vez: en iPhone toBlob tarda casi lo que dura un
     fotograma y con uno solo se perdían la mitad (vídeo a saltos) */
  if ((cam.busy || 0) >= 2 || s.bufferedAmount > 300000) { cam.skipped++; return; }
  cam.busy = (cam.busy || 0) + 1;
  const t0 = performance.now();
  try {
    const v = $("#cam-video");
    camFollowVideo(v);
    const c = cam.ctx;
    if (cam.rot) {
      c.save();
      c.translate(cam.w, 0);
      c.rotate(Math.PI / 2);
      c.drawImage(v, 0, 0, cam.bw, cam.bh);
      c.restore();
    } else {
      c.drawImage(v, 0, 0, cam.bw, cam.bh);
    }
    const seq = (cam.seq = (cam.seq || 0) + 1);
    const blob = await new Promise((r) => cam.canvas.toBlob(r, "image/jpeg", cam.quality));
    /* si uno más nuevo ya salió, este se descarta: nunca un salto hacia atrás */
    if (blob && cam.live && s.readyState === 1 && seq > (cam.sentSeq || 0)) {
      cam.sentSeq = seq;
      s.send(blob);
      cam.sent++; cam.bytes += blob.size;
    }
  } catch {}
  cam.encodeMs = cam.encodeMs * 0.8 + (performance.now() - t0) * 0.2;
  cam.busy = Math.max(0, (cam.busy || 0) - 1);
}
function camTick() {
  clearInterval(cam.tickTimer);
  cam.tickTimer = setInterval(() => {
    if (!cam.live) return;
    const now = performance.now();
    const span = Math.max(0.2, (now - cam.t0) / 1000);
    const fps = cam.sent / span, kbps = (cam.bytes * 8) / 1000 / span;
    if (cam.skipped > 2 && cam.quality > 0.5) cam.quality = Math.max(0.5, cam.quality - 0.06);
    else if (cam.skipped === 0 && cam.quality < 0.78) cam.quality = Math.min(0.78, cam.quality + 0.015);
    cam.skipped = 0; cam.sent = 0; cam.bytes = 0; cam.t0 = now;
    camShowStatus(cam.status || {}, fps, kbps);
    if (cam.ws && cam.ws.readyState === 1) cam.ws.send(JSON.stringify({ t: "stats" }));
  }, 1000);
}
function camStop(keepOpen) {
  cam.live = false;
  clearInterval(cam.loopTimer); cam.loopTimer = null;
  clearInterval(cam.tickTimer); cam.tickTimer = null;
  const v = $("#cam-video");
  try { if (cam.rvfc && v.cancelVideoFrameCallback) v.cancelVideoFrameCallback(cam.rvfc); } catch {}
  cam.rvfc = 0;
  try { if (cam.ws && cam.ws.readyState === 1) cam.ws.send(JSON.stringify({ t: "stop" })); } catch {}
  try { if (cam.ws) cam.ws.close(); } catch {}
  cam.ws = null;
  try { cam.stream && cam.stream.getTracks().forEach((t) => t.stop()); } catch {}
  cam.stream = null; cam.track = null;
  try { cam.wake && cam.wake.release(); } catch {}
  cam.wake = null;
  v.srcObject = null;
  cam.busy = false; cam.toldDevice = false; cam.status = null;
  $("#cam-live").classList.remove("rec");
  $("#cam-badge").textContent = "";
  $("#cam-badge").classList.remove("rec");
  $("#cam-torch").classList.add("hidden");
  camStats("");
  camDark(false);
  if (!keepOpen) { $("#cam").classList.add("hidden"); $("#cam-note").classList.add("hidden"); }
}
function camTorchIcon() {
  const t = cam.track;
  let has = false;
  try { has = !!(t && t.getCapabilities && "torch" in t.getCapabilities()); } catch {}
  $("#cam-torch").classList.toggle("hidden", !has);
  let on = false;
  try { on = !!(t && t.getSettings && t.getSettings().torch); } catch {}
  cam.torch = on;
  $("#cam-torch").classList.toggle("rec", on);
}
async function camWake() {
  try {
    if (!navigator.wakeLock) return;
    cam.wake = await navigator.wakeLock.request("screen");
    cam.wake.addEventListener("release", () => { cam.wake = null; });
  } catch {}
}
document.addEventListener("visibilitychange", () => {
  if (!cam.live) return;
  if (document.hidden) return;
  if (!cam.track || cam.track.readyState === "ended") { camStart(); return; }
  if (!cam.wake) camWake();
});
if ($("#cam-open")) $("#cam-open").onclick = () => openCam(true);
$("#cam-close").onclick = () => camStop();
$("#cam-live").onclick = () => (cam.live ? camStop() : camStart());
$("#cam-flip").onclick = () => {
  cam.facing = cam.facing === "user" ? "environment" : "user";
  if (cam.live) camStart();
  else $("#cam").classList.toggle("mirror", cam.facing === "user");
};
$("#cam-rot").onclick = () => {
  cam.rot = cam.rot ? 0 : 90;
  LS.set("camRot", cam.rot ? 1 : 0);
  camApplySize();
  camSendFormat();
  if (cam.live) camShowStatus(cam.status || {}, null, null);
};
/* Pantalla negra: tapa todo y deja la cámara emitiendo; un toque la quita */
function camDark(on) {
  const b = $("#cam-black");
  if (!b) return;
  clearTimeout(cam.darkT);
  b.classList.toggle("hidden", !on);
  if (on) {
    $("#cam-black-tip").textContent = ct("dark");
    b.classList.remove("quiet");
    cam.darkT = setTimeout(() => b.classList.add("quiet"), 3000);
    if (!cam.wake) camWake();
  }
}
if ($("#cam-dark")) $("#cam-dark").onclick = () => camDark(true);
if ($("#cam-black")) $("#cam-black").onclick = () => camDark(false);
$("#cam-q").onchange = () => { if (cam.live) camStart(); };
$("#cam-torch").onclick = async () => {
  const t = cam.track;
  if (!t) return;
  const on = !cam.torch;
  try {
    await t.applyConstraints({ advanced: [{ torch: on }] });
    cam.torch = on;
    $("#cam-torch").classList.toggle("rec", on);
  } catch { toast(ct("torch")); }
};

/* ---------- certificado de casa (quita el aviso y la «N» del icono en iPhone) ---------- */
const TRUST_STEPS = {
  ios: {
    es: ["Toca «Descargar certificado» y luego «Permitir».",
      "Ajustes → General → VPN y gestión de dispositivos → «Nega» → Instalar.",
      "Ajustes → General → Información → Ajustes de confianza de certificados → activa «Nega».",
      "Si ya tenías Nega en la pantalla de inicio, bórrala y vuelve a añadirla para que salga el logo."],
    en: ["Tap “Download certificate”, then “Allow”.",
      "Settings → General → VPN & Device Management → “Nega” → Install.",
      "Settings → General → About → Certificate Trust Settings → turn on “Nega”.",
      "If Nega is already on your home screen, remove it and add it again to get the logo."],
  },
  android: {
    es: ["Toca «Descargar certificado» y espera a que acabe la descarga.",
      "Abre Ajustes → Seguridad → Cifrado y credenciales. En Samsung: Biometría y seguridad.",
      "Toca Instalar un certificado → Certificado de CA y elige «Nega.crt».",
      "Toca «Instalar de todas formas» y pon tu PIN o patrón.",
      "Vuelve a Nega, toca «Ya lo he instalado» y luego menú ⋮ → Instalar aplicación."],
    en: ["Tap “Download certificate” and wait for the download to finish.",
      "Open Settings → Security → Encryption & credentials. On Samsung: Biometrics and security.",
      "Tap Install a certificate → CA certificate and pick “Nega.crt”.",
      "Tap “Install anyway” and enter your PIN or pattern.",
      "Go back to Nega, tap “I already installed it”, then menu ⋮ → Install app."],
  },
};
function trustSheet() {
  const ios = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
  const en = lang === "en";
  const steps = TRUST_STEPS[ios ? "ios" : "android"][en ? "en" : "es"];
  const lead = ios ? t("trustLead") : (en
    ? "Chrome installs Nega only if your phone trusts the certificate of your PC. Install it once: it only works for your home network, never for websites."
    : "Chrome solo instala Nega si tu móvil se fía del certificado de tu PC. Instálalo una vez: solo sirve para tu red de casa, nunca para webs de Internet.");
  sheet(`<h3>${esc(ios ? t("trustTitle") : (en ? "Let Chrome install Nega" : "Dejar que Chrome instale Nega"))}</h3><p>${esc(lead)}</p>` +
    `<a class="btnlink" href="${ios ? "/nega.mobileconfig" : "/nega-ca.crt"}" target="_blank" rel="noopener" style="margin:2px 0 16px">${esc(t("trustGet"))}</a>` +
    `<div class="steps">${steps.map((x, i) => `<div class="step"><b class="n">${i + 1}</b>${esc(x)}</div>`).join("")}</div>`);
}
if ($("#trust-help")) $("#trust-help").onclick = trustSheet;

/* ---------- arranque ---------- */
async function start() {
  $("#pair").classList.add("hidden");
  /* En Android siempre hay un camino a la app: aunque ya esté vinculado, en la pestaña PC. */
  const apkLink = $("#android-app");
  if (apkLink) {
    const boot = (document.querySelector('meta[name="nega-boot-port"]') || {}).content || "";
    apkLink.style.display = isAndroid && boot ? "" : "none";
    if (isAndroid && boot) apkLink.href = `http://${location.hostname}:${boot}/android`;
  }
  if (!ws || ws.readyState !== 1) showSplash();
  try {
    const info = await api("/api/info").then((r) => r.json());
    document.body.classList.toggle("reduce-motion", !!info.reduceMotion);
    macros = info.macros; $("#host").textContent = info.host; window.info.lyrics = info.lyrics; window.info.remoteClip = !!info.remoteClip; $("#ver").textContent = `Nega ${info.version} · ${info.device}`;
    window.info.camPort = info.camPort;
    if (info.wol && info.wol.mac) {
      LS.set("wol", info.wol);
      if ($("#wol-meta")) $("#wol-meta").textContent = `${info.wol.mac} · ${info.wol.broadcast || "255.255.255.255"}`;
    }
  } catch (e) { if (!token && !sessionByCookie) return; }
  $("#app").classList.remove("hidden");
  renderMacros(); show(LS.get("tab", "media")); connect();
}
/* ---------- encender el PC apagado desde el móvil ----------
   Con el PC apagado no hay servidor y un navegador no puede mandar el «paquete mágico»
   (UDP). Lo manda una app de Wake-on-LAN del propio móvil; Nega guarda la MAC del PC
   mientras está encendido y, cuando no lo encuentra, ofrece «Encender el PC»:
   en iPhone lanza el atajo «Encender PC» (también vale «Oye Siri, Encender PC»). */
const WAKE_SHORTCUT = "Encender PC";
const isIOSDev = () => /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
function wolSheet() {
  const w = LS.get("wol", null) || {};
  const en = lang === "en";
  const mac = w.mac || "?", bc = w.broadcast || "255.255.255.255";
  const ios = isIOSDev();
  const steps = ios
    ? (en ? [
        "On the PC: Nega Settings → Phone → <b>Prepare</b> (Wake-on-LAN). Once.",
        "Install <b>RemoteBoot WOL</b> (free) from the App Store.",
        `In that app add your PC with MAC <b>${esc(mac)}</b> and broadcast <b>${esc(bc)}</b>, port 9.`,
        `Open <b>Shortcuts</b> → <b>+</b> → add the RemoteBoot action that wakes that PC and name the shortcut <b>${WAKE_SHORTCUT}</b>.`,
        `Done: when the PC is off, Nega shows <b>Turn the PC on</b>. You can also say “Hey Siri, ${WAKE_SHORTCUT}”.`,
      ] : [
        "En el PC: Ajustes de Nega → Móvil → <b>Preparar</b> (Wake-on-LAN). Solo una vez.",
        "Instala <b>RemoteBoot WOL</b> (gratis) desde la App Store.",
        `En esa app añade tu PC con la MAC <b>${esc(mac)}</b> y el broadcast <b>${esc(bc)}</b>, puerto 9.`,
        `Abre <b>Atajos</b> → <b>+</b> → añade la acción de RemoteBoot que despierta ese PC y llama al atajo <b>${WAKE_SHORTCUT}</b>.`,
        `Listo: con el PC apagado, Nega muestra <b>Encender el PC</b>. También vale «Oye Siri, ${WAKE_SHORTCUT}».`,
      ])
    : (en ? [
        "On the PC: Nega Settings → Phone → <b>Prepare</b> (Wake-on-LAN). Once.",
        "Install a Wake-on-LAN app from Google Play (for example <b>Wake On Lan</b>).",
        `Add your PC with MAC <b>${esc(mac)}</b> and broadcast <b>${esc(bc)}</b>, port 9.`,
        "Put that app's widget on your home screen: one tap turns the PC on.",
      ] : [
        "En el PC: Ajustes de Nega → Móvil → <b>Preparar</b> (Wake-on-LAN). Solo una vez.",
        "Instala una app de Wake-on-LAN de Google Play (por ejemplo <b>Wake On Lan</b>).",
        `Añade tu PC con la MAC <b>${esc(mac)}</b> y el broadcast <b>${esc(bc)}</b>, puerto 9.`,
        "Pon el widget de esa app en la pantalla de inicio: un toque y el PC se enciende.",
      ]);
  const title = en ? "Turn the PC on from the phone" : "Encender el PC desde el móvil";
  const lead = en
    ? "When the PC is off, Nega cannot answer and a web app cannot send the wake-up signal. A small Wake-on-LAN app on the phone does it, over your home network. The PC must be plugged in by cable."
    : "Con el PC apagado Nega no puede responder, y una app web no puede mandar la señal de encendido. La manda una app pequeña de Wake-on-LAN del móvil, por la red de casa. El PC tiene que estar conectado por cable.";
  sheet(`<h3>${title}</h3><p>${lead}</p>` +
    `<div class="steps">${steps.map((x, i) => `<div class="step"><b class="n">${i + 1}</b><span>${x}</span></div>`).join("")}</div>` +
    `<button class="pill" id="wol-copy" style="margin:12px 0 0">${en ? "Copy MAC" : "Copiar MAC"} · ${esc(mac)}</button>` +
    (ios ? `<button class="pill light" id="wol-try" style="margin:8px 0">${en ? "Try it now" : "Probar ahora"}</button>` : ""));
  const cp = $("#wol-copy");
  if (cp) cp.onclick = async () => { try { await navigator.clipboard.writeText(mac); toast(en ? "MAC copied" : "MAC copiada"); } catch { toast(mac); } };
  const tr = $("#wol-try");
  if (tr) tr.onclick = () => { LS.set("wolReady", true); runWakeShortcut(); };
}
function runWakeShortcut() {
  location.href = "shortcuts://run-shortcut?name=" + encodeURIComponent(WAKE_SHORTCUT);
}
if ($("#wol-btn")) $("#wol-btn").onclick = () => wolSheet();
if ($("#splash-wake")) $("#splash-wake").onclick = () => {
  if (isIOSDev() && LS.get("wolReady", false)) { runWakeShortcut(); setTimeout(() => $("#splash-retry").click(), 20000); }
  else wolSheet();
};
(() => { const w = LS.get("wol", null); if (w && w.mac && $("#wol-meta")) $("#wol-meta").textContent = `${w.mac} · ${w.broadcast || ""}`; })();
applyLang();
$("#pair-name").value = guessName();
const hashCode = (location.hash.match(/pair=(\d{6})/) || [])[1];
if (hashCode) {
  /* aunque venga del QR, en el móvil primero se pone en el inicio */
  lastPairCode = hashCode;
  otpSet(hashCode);
  if (needInstall) showInstall(); else showPair();
  /* En iPhone la app de la pantalla de inicio no comparte datos con Safari: vincular aquí
     gastaba el código (sirve una vez) y luego la app pedía otro que el PC aún no enseñaba.
     Se vincula ya dentro de la app; en Android sí se comparten y se vincula directamente. */
  if (!(isIOS && !standalone)) pair(hashCode);
  else history.replaceState(null, "", "/");
} else if (needInstall) {
  showInstall();                       /* primera visita en el móvil: solo se instala */
} else if (token) start().then(() => { if (bootCam) { bootCam = false; openCam(); } });
else {
  /* Si iOS borró localStorage, la cookie HttpOnly sigue siendo la sesión: no se pide
     el código otra vez. Solo se muestra vincular si el PC también rechaza la cookie. */
  fetch("/api/info", { credentials: "same-origin" })
    .then((r) => {
      if (!r.ok) throw new Error("sin sesión");
      sessionByCookie = true;
      return start().then(() => { if (bootCam) { bootCam = false; openCam(); } });
    })
    .catch(() => showPair());
}
if ("serviceWorker" in navigator && window.isSecureContext) navigator.serviceWorker.register("/sw.js").catch(() => {});

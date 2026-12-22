"use strict";
const REPLY_ON = false; // responder WhatsApp desde la isla: desactivado a petición de Don
/* Nega · isla. Habla con el servidor local (mismo origen) y con la ventana (window.isla). */
const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const host = window.isla || { mouse() {}, focus() {}, pos() {}, visible() {}, dragOut() {}, quit() {}, pathOf: () => null, shape() {} };
const _wid = new URLSearchParams(location.search).get("wid") || "";
function reportState(st) { if (!_wid) return; fetch("/api/local/startup_metric", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ wid: _wid, label: "isla", state: st, ts: Date.now(), mono: performance.now() }) }).catch(() => {}); }
reportState("dom");
/* Handshake con Electron: la isla solo se muestra con datos pintados. */
let _readyData = false, _readyInteractive = false;
/* quita .booting cuando ya se pintó la isla con la configuración real (dos fotogramas después
   del primer apply); si el servidor no contesta, a los 3 s como mucho, para no dejarla sin animaciones */
function endBoot() { const el = document.getElementById("island"); if (el && el.classList.contains("booting")) requestAnimationFrame(() => requestAnimationFrame(() => el.classList.remove("booting"))); }
setTimeout(endBoot, 3000);
function signalData() { endBoot(); if (!_readyData) { _readyData = true; requestAnimationFrame(() => { try { host.ready && host.ready("data"); } catch {} reportState("data"); requestAnimationFrame(() => reportState("paint")); }); } }
function signalInteractive() { if (!_readyInteractive) { _readyInteractive = true; try { host.ready && host.ready("interactive"); } catch {} } }
const island = $("#island");
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const fmt = (s) => { s = Math.max(0, Math.round(s || 0)); const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), x = s % 60; return h ? `${h}:${String(m).padStart(2, "0")}:${String(x).padStart(2, "0")}` : `${m}:${String(x).padStart(2, "0")}`; };
const size = (b) => b < 1024 ? b + " B" : b < 1048576 ? (b / 1024).toFixed(0) + " KB" : b < 1073741824 ? (b / 1048576).toFixed(1) + " MB" : (b / 1073741824).toFixed(1) + " GB";
const ago = (t) => { const s = Date.now() / 1000 - t; return s < 60 ? "ahora" : s < 3600 ? `${Math.floor(s / 60)} min` : s < 86400 ? `${Math.floor(s / 3600)} h` : `${Math.floor(s / 86400)} d`; };
const api = (p, o = {}) => fetch(p, o);
const act = (body) => fetch("/api/local/action", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
const post = (p, body) => fetch(p, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

const ICON = {
  play: '<svg viewBox="0 0 24 24"><path d="M7 4v16l13-8z" class="fill"/></svg>',
  pause: '<svg viewBox="0 0 24 24"><rect x="6" y="4" width="4" height="16" rx="1" class="fill"/><rect x="14" y="4" width="4" height="16" rx="1" class="fill"/></svg>',
  text: '<svg viewBox="0 0 24 24"><path d="M4 7V5h16v2M9 19h6M12 5v14"/></svg>',
  link: '<svg viewBox="0 0 24 24"><path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7"/><path d="M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"/></svg>',
  file: '<svg viewBox="0 0 24 24"><path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6"/></svg>',
  pin: '<svg viewBox="0 0 24 24"><path d="M12 17v5M5 17h14l-2-3V6h1V3H6v3h1v8z"/></svg>',
  x: '<svg viewBox="0 0 24 24"><path d="M18 6 6 18M6 6l12 12"/></svg>',
  drop: '<svg viewBox="0 0 24 24"><path d="M12 3v12M7 10l5 5 5-5M4 21h16"/></svg>',
};

let S = {};              // último estado del servidor
let open = false, tab = localStorage.getItem("isla.tab") || "music";
/* Isla compacta en Rust (en pruebas): esta ventana solo se ve abierta. La pequeña la dibuja el
   núcleo; al pasar el ratón o hacer clic en ella pide abrir esta, y al cerrarse se le devuelve. */
const RUST_ISLA = new URLSearchParams(location.search).get("rust") === "1";
let rustRelevoT = 0;
if (RUST_ISLA) {
  document.documentElement.classList.add("rust-compact");
  // si esta página se recarga estando abierta, la de Rust se había quedado apartada
  if (host.rustIsla) host.rustIsla("mostrar");
  // la ventana pudo quedarse escondida (pantalla completa, maximizada): se enseña antes de abrir
  window.__rustAbrir = (t) => {
    // la cámara se ve aquí: el resto de «Llamadas» lo dibuja Rust
    if (t === "calls camara") { t = "calls"; setTimeout(() => $("#call-cam-btn") && $("#call-cam-btn").click(), 250); }
    if (_islandHideTimer) { clearTimeout(_islandHideTimer); _islandHideTimer = null; }
    host.visible(true);
    const tt = t || undefined;
    if (open) { if (tt) showTab(tt); return; }
    // la de Rust está abierta en el mismo sitio y con el mismo ancho: se cambia una por otra de
    // golpe. Si esta creciera desde pequeña se verían las dos islas a la vez.
    const raiz = document.documentElement;
    if (tt) raiz.classList.add("relevo");
    setOpen(true, tt);
    if (tt) {
      clearTimeout(rustRelevoT);
      drawNotchSvg();
      // dos fotogramas y un margen: la de Rust no se quita hasta que esta ya está en pantalla
      requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(() => {
        if (open && host.rustIsla) host.rustIsla("ocultar");
        // se quita cuando las animaciones de entrada ya habrían acabado: antes volvían a empezar
        setTimeout(() => raiz.classList.remove("relevo"), 700);
      }, 34)));
    }
    // si el ratón no llega a entrar en esta ventana, no se queda abierta para siempre
    clearTimeout(leaveTimer);
    leaveTimer = setTimeout(() => { if (open && !island.matches(":hover")) setOpen(false); }, 6000);
  };
}
const RUST_TABS = ["music", "notifs", "controls", "launcher", "activity", "remind", "clip", "shelf", "phone", "widgets", "calls"];
/* Estas pestañas las dibuja Rust: se abre la suya, ya desplegada, y esta desaparece al momento. */
function cederARust(t) {
  clearTimeout(rustRelevoT); clearTimeout(leaveTimer);
  host.rustIsla(`${open ? "relevo" : "abrir"} ${t}`);
  if (!open) return;
  setTimeout(() => {
    document.documentElement.classList.add("rust-compact");
    setOpen(false);
    clearTimeout(rustRelevoT); // la de Rust ya está abierta: no hay que devolverle el relevo
    shape(false);
  }, 50);
}
/* Muchas apps repiten su nombre (o el título) en el texto del aviso: entonces no se enseña. */
function cuerpoAviso(n) {
  const b = String(n.body || "").trim(), k = b.toLowerCase();
  return k === String(n.app || "").trim().toLowerCase() || k === String(n.title || "").trim().toLowerCase() ? "" : b;
}
let hoverTimer = null, leaveTimer = null, toast = null, seenEvents = null, seenNotif = null;
let lastShape = { x: -1, y: -1, width: 0, height: 0 }, shrinkShapeTimer = null;

const THEMES = {
  negro_puro: ["#000000", "#000000", "rgba(255,255,255,.08)"],
  negro: ["#0d0d0e", "#0d0d0e", "rgba(255,255,255,.09)"],
  grafito: ["#1c1d20", "#1c1d20", "rgba(255,255,255,.11)"],
  blanco: ["#f3f4f7", "#e8eaef", "rgba(0,0,0,.14)"],
  medianoche: ["#0e1530", "#05070f", "rgba(120,150,255,.18)"],
  cristal: ["rgba(38,42,50,.84)", "rgba(14,15,18,.80)", "rgba(255,255,255,.18)"],
  lavanda: ["#2a2342", "#161226", "rgba(190,165,255,.22)"],
  melocoton: ["#3b251e", "#1e120f", "rgba(255,180,145,.22)"],
  sakura: ["#3a222d", "#1c1017", "rgba(255,170,205,.22)"],
  caramelo: ["#3a2b1c", "#1b140d", "rgba(255,205,140,.22)"],
};

let notchAnimUntil = 0, notchRaf = 0, lastNotchKey = "";
function hexToRgb(hex) {
  let h = String(hex || "#ffffff").trim().replace("#", "");
  if (h.length === 3) h = h.split("").map((c) => c + c).join("");
  if (h.length !== 6) return [255, 255, 255];
  const n = parseInt(h, 16);
  return Number.isFinite(n) ? [(n >> 16) & 255, (n >> 8) & 255, n & 255] : [255, 255, 255];
}
function cssRgb(col, fallback = [14, 16, 20]) {
  const s = String(col || "").trim();
  if (s.startsWith("#")) return hexToRgb(s);
  const m = s.match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)/i);
  return m ? [Math.round(+m[1]), Math.round(+m[2]), Math.round(+m[3])] : fallback;
}
function isBrightRgb([r, g, b]) { return (r * 0.299 + g * 0.587 + b * 0.114) > 168; }
function updateGlassVars() {
  const lgOn = S.liquidGlass !== false;
  const glowOn = S.glassMouseGlow !== false;
  const inten = Math.max(0, Math.min(100, Number(S.glassIntensity ?? 22))) / 100;
  const op = Math.max(0.20, Math.min(1.0, Number(S.glassOpacity ?? 88) / 100));
  const [r, g, b] = hexToRgb(S.glassColor || "#ffffff");
  const acc = S.accent || "#eef3f8";
  const [ar, ag, ab] = hexToRgb(acc);
  const lum = (0.299 * ar + 0.587 * ag + 0.114 * ab) / 255;
  const root = document.documentElement.style;
  root.setProperty("--accent", acc);
  root.setProperty("--accent-fg", lum > 0.62 ? "#090b0e" : "#ffffff");
  root.setProperty("--lg-rgb", `${r},${g},${b}`);
  root.setProperty("--lg-alpha", lgOn ? op.toFixed(2) : "1");
  root.setProperty("--lg-glow", (lgOn && glowOn) ? (0.16 + inten * 0.68).toFixed(3) : "0");
  island.classList.toggle("liquid-glass", lgOn);
  island.classList.toggle("glass-mouse", lgOn && glowOn);
  syncLightGradient();
}
function drawNotchSvg() {
  notchRaf = 0;
  const svg = $("#notch-svg"), fillP = $("#notch-fill"), washP = $("#notch-wash"), strokeP = $("#notch-stroke");
  if (!svg || !fillP || !strokeP) return;
  const w = island.offsetWidth || 126, h = island.offsetHeight || 30;
  const mode = island.dataset.mode || "muesca";
  const theme = island.dataset.theme || "negro";
  const cScale = (S.cornerScale || 100) / 100;
  const pos = S.islandPos || "centro";
  const isSide = pos === "borde_izq" || pos === "borde_der";
  const toastCol = island.style.getPropertyValue("--toast-col") || "";
  const toastCol2 = island.style.getPropertyValue("--toast-col2") || "";
  const key = `${w}|${h}|${mode}|${theme}|${cScale}|${pos}|${toastCol}|${toastCol2}|${island.className}`;
  if (key !== lastNotchKey) {
    lastNotchKey = key;
    const isSlim = (island.classList.contains("slim") || island.classList.contains("ghost")) && !island.classList.contains("toast");
    const isOpenNow = island.classList.contains("open");
    const isFloat = mode === "flotante" || isSide;
    const isPill = isFloat || isSlim;
    const ear = isPill ? 0 : 14; // en modo muesca los hombros salen siempre, también con el tema Cristal
    const pad = isPill ? 0 : 14;
    svg.style.left = (isPill ? 0 : -14) + "px";
    svg.style.width = (w + pad * 2) + "px";
    svg.style.height = (h + 2) + "px";
    svg.setAttribute("width", String(w + pad * 2));
    svg.setAttribute("height", String(h + 2));
    svg.setAttribute("viewBox", `0 0 ${w + pad * 2} ${h + 2}`);
    /* la carátula desenfocada del fondo de la letra ocupa la silueta entera, hombros incluidos */
    const artI = $("#notch-art");
    if (artI) { artI.setAttribute("width", String(w + pad * 2)); artI.setAttribute("height", String(h + 2)); }

    const th = THEMES[theme] || THEMES.negro;
    const lgOn = S.liquidGlass !== false;
    const glowOn = S.glassMouseGlow !== false;
    const inten = Math.max(0, Math.min(100, Number(S.glassIntensity ?? 22))) / 100;
    const op = Math.max(0.20, Math.min(1.0, Number(S.glassOpacity ?? 88) / 100));
    const [gr, gg, gb] = hexToRgb(S.glassColor || "#ffffff");
    const isLight = theme === "blanco";
    const [t0r, t0g, t0b] = cssRgb(th[0], isLight ? [243, 244, 247] : [14, 16, 20]);
    const [t1r, t1g, t1b] = cssRgb(th[1], isLight ? [232, 234, 239] : [8, 10, 14]);
    const useTint = isOpenNow && tab === "music" && S.musicTint !== false && lastMedia && tintRgb;
    const mixTint = (br, bg, bb, amt) => useTint
      ? [Math.round(br + (tintRgb[0] - br) * amt), Math.round(bg + (tintRgb[1] - bg) * amt), Math.round(bb + (tintRgb[2] - bb) * amt)]
      : [br, bg, bb];
    const c0 = mixTint(t0r, t0g, t0b, 0.42);
    const c1 = mixTint(t1r, t1g, t1b, 0.22);
    const glassFill = `rgba(${c0[0]},${c0[1]},${c0[2]},${op.toFixed(2)})`;
    $("#ng0").setAttribute("stop-color", lgOn ? glassFill : th[0]);
    $("#ng1").setAttribute("stop-color", lgOn ? `rgba(${c1[0]},${c1[1]},${c1[2]},${Math.max(0.18, op - 0.04).toFixed(2)})` : th[1]);
    const hudMode = island.classList.contains("hud-mode") && !isOpenNow;
    const hudNoBg = hudMode && S.hudBgStyle === "ninguno";
    const hudAccBg = hudMode && S.hudBgStyle === "acento";
    const hudGlass = hudMode && S.hudBgStyle === "cristal";
    /* la curva de los hombros tiene que ser exactamente del color del cuerpo: con un negro fijo
       se veía una línea en la esquina en negro puro, en blanco y con el cristal translúcido */
    island.style.setProperty("--ear-bg", hudNoBg ? "transparent" : hudAccBg ? (S.accent || "#eef3f8")
      : ((lgOn || hudGlass) ? glassFill : (isSlim ? "#08080a" : th[0])));
    fillP.setAttribute("fill", hudNoBg ? "transparent" : hudAccBg ? (S.accent || "#eef3f8") : ((lgOn || hudGlass) ? "url(#notch-grad)" : (isSlim ? "#08080a" : (th[0] === th[1] ? th[0] : "url(#notch-grad)"))));
    strokeP.setAttribute("fill", "none");
    const baseStroke = `rgba(${gr},${gg},${gb},${(0.09 + inten * 0.18).toFixed(2)})`;
    strokeP.setAttribute("stroke", hudNoBg ? "none" : ((lgOn || hudGlass) && glowOn ? "url(#notch-light)" : ((lgOn || hudGlass) ? baseStroke : (isSlim ? "rgba(255,255,255,.18)" : (isFloat ? "rgba(255,255,255,.12)" : th[2])))));
    strokeP.setAttribute("stroke-width", (lgOn || hudGlass) ? "1.15" : "1");

    const isToastNow = island.classList.contains("toast");
    // al cerrar hacia la píldora, la altura baja animada: con radio h/2 se veía un óvalo gigante
    const baseR = (isOpenNow ? 28 : (isToastNow ? (isFloat ? 26 : 24) : (isPill ? Math.min(h / 2, 24) : 16))) * cScale;
    const isCapsulePill = isPill && !isOpenNow && !isToastNow;
    const r = isCapsulePill
      ? Math.max(2, Math.min((h - 1) / 2, (w - 1) / 2, baseR))
      : Math.max(2.5, Math.min(h / 2, w / 2 - 2, baseR));
    let fillD = "";
    if (isSlim && !isOpenNow && !isSide) {
      const rr = Math.max(2, (h - 1) / 2);
      const cx0 = rr + 0.5, cx1 = Math.max(cx0 + 2, w - rr - 0.5), y1 = h - 0.5;
      fillD = `M ${cx0} 0.5 L ${cx1} 0.5 A ${rr} ${rr} 0 0 1 ${cx1} ${y1} L ${cx0} ${y1} A ${rr} ${rr} 0 0 1 ${cx0} 0.5 Z`;
      fillP.setAttribute("d", fillD);
      strokeP.setAttribute("d", fillD);
    } else if (isPill) {
      const rr = Math.min(r, (h - 1) / 2, (w - 1) / 2);
      if (isCapsulePill && Math.abs(rr - (h - 1) / 2) < 1.2 && w > h) {
        const cx0 = rr + 0.5, cx1 = w - rr - 0.5, y1 = h - 0.5;
        fillD = `M ${cx0} 0.5 L ${cx1} 0.5 A ${rr} ${rr} 0 0 1 ${cx1} ${y1} L ${cx0} ${y1} A ${rr} ${rr} 0 0 1 ${cx0} 0.5 Z`;
      } else {
        fillD = `M ${rr + 0.5} 0.5 L ${w - rr - 0.5} 0.5 A ${rr} ${rr} 0 0 1 ${w - 0.5} ${rr + 0.5} L ${w - 0.5} ${h - rr - 0.5} A ${rr} ${rr} 0 0 1 ${w - rr - 0.5} ${h - 0.5} L ${rr + 0.5} ${h - 0.5} A ${rr} ${rr} 0 0 1 0.5 ${h - rr - 0.5} L 0.5 ${rr + 0.5} A ${rr} ${rr} 0 0 1 ${rr + 0.5} 0.5 Z`;
      }
      fillP.setAttribute("d", fillD);
      strokeP.setAttribute("d", fillD);
    } else if (ear > 0) {
      const x0 = pad, x1 = pad + w, e = Math.max(4, Math.min(ear, h - r - 1));
      const ri = Math.max(1, r - 0.5);
      fillD = `M ${x0 - e} 0 C ${x0 - e * 0.42} 0 ${x0} ${e * 0.42} ${x0} ${e} L ${x0} ${h - r} A ${r} ${r} 0 0 0 ${x0 + r} ${h} L ${x1 - r} ${h} A ${r} ${r} 0 0 0 ${x1} ${h - r} L ${x1} ${e} C ${x1} ${e * 0.42} ${x1 + e * 0.42} 0 ${x1 + e} 0 Z`;
      const outline = `M ${x0 - e} 0.5 C ${x0 - e * 0.42} 0.5 ${x0 + 0.5} ${e * 0.42} ${x0 + 0.5} ${e} L ${x0 + 0.5} ${h - r} A ${ri} ${ri} 0 0 0 ${x0 + r} ${h - 0.5} L ${x1 - r} ${h - 0.5} A ${ri} ${ri} 0 0 0 ${x1 - 0.5} ${h - r} L ${x1 - 0.5} ${e} C ${x1 - 0.5} ${e * 0.42} ${x1 + e * 0.42} 0.5 ${x1 + e} 0.5`;
      fillP.setAttribute("d", fillD);
      strokeP.setAttribute("d", outline);
    } else {
      const x0 = pad, x1 = pad + w;
      const ri = Math.max(1, r - 0.5);
      fillD = `M ${x0} 0 L ${x0} ${h - r} A ${r} ${r} 0 0 0 ${x0 + r} ${h} L ${x1 - r} ${h} A ${r} ${r} 0 0 0 ${x1} ${h - r} L ${x1} 0 Z`;
      const outline = `M ${x0 + 0.5} 0 L ${x0 + 0.5} ${h - r} A ${ri} ${ri} 0 0 0 ${x0 + r} ${h - 0.5} L ${x1 - r} ${h - 0.5} A ${ri} ${ri} 0 0 0 ${x1 - 0.5} ${h - r} L ${x1 - 0.5} 0`;
      fillP.setAttribute("d", fillD);
      strokeP.setAttribute("d", outline);
    }
    const washP2 = $("#notch-wash2");
    if (washP) {
      const quietNow = island.classList.contains("toast-quiet");
      if (isToastNow && !isOpenNow && !hudNoBg && !quietNow && fillD) {
        const tg = $("#toast-wash"), c = toastCol.trim() || S.accent || "#3ddc97";
        const c2 = toastCol2.trim() || c;
        if (tg) {
          tg.setAttribute("cx", String(pad + 30));
          tg.setAttribute("cy", String(Math.round(h * 0.42)));
          tg.setAttribute("r", String(Math.round(Math.max(190, w * 0.62))));
          [["#tw0", 0.42], ["#tw1", 0.14], ["#tw2", 0]].forEach(([id, op]) => { const st = $(id); if (st) { st.setAttribute("stop-color", c); st.setAttribute("stop-opacity", String(op)); } });
        }
        const tg2 = $("#toast-wash2");
        if (tg2) {
          tg2.setAttribute("cx", String(pad + w - 40));
          tg2.setAttribute("cy", String(Math.round(h * 0.95)));
          tg2.setAttribute("r", String(Math.round(Math.max(200, w * 0.6))));
          [["#tx0", 0.34], ["#tx1", 0.1], ["#tx2", 0]].forEach(([id, op]) => { const st = $(id); if (st) { st.setAttribute("stop-color", c2); st.setAttribute("stop-opacity", String(op)); } });
        }
        washP.setAttribute("d", fillD);
        washP.setAttribute("fill", "url(#toast-wash)");
        if (washP2) { washP2.setAttribute("d", fillD); washP2.setAttribute("fill", "url(#toast-wash2)"); }
      } else {
        washP.setAttribute("d", "");
        washP.setAttribute("fill", "none");
        if (washP2) { washP2.setAttribute("d", ""); washP2.setAttribute("fill", "none"); }
      }
    }
  }
  if (performance.now() < notchAnimUntil) notchRaf = requestAnimationFrame(drawNotchSvg);
}
function wakeNotch(ms = 680) {
  notchAnimUntil = Math.max(notchAnimUntil, performance.now() + ms);
  if (!notchRaf) notchRaf = requestAnimationFrame(drawNotchSvg);
}
island.addEventListener("transitionstart", () => wakeNotch(720));

/* ---------- forma de la ventana: solo la isla recibe el ratón ---------- */
function targetBox() {
  const isOpen = island.classList.contains("open");
  const isFloat = (island.dataset.mode || S.mode || "muesca") === "flotante";
  const pos = S.islandPos || "centro";
  const isSide = pos === "borde_izq" || pos === "borde_der";
  const sc = (isOpen ? (S.islandOpenScale || 100) : (S.islandScale || 100)) / 100;
  let tw = isFloat ? 146 : 126, th = isFloat ? 42 : 30;
  if (!isOpen && document.body.classList.contains("dragging")) {
    tw = 340; th = 68;
  } else if (!isOpen && (island.classList.contains("slim") || island.classList.contains("ghost")) && !island.classList.contains("toast")) {
    tw = isSide ? 6 : (S.slimWidth || 142); th = isSide ? 116 : 6;
  } else if (isOpen) {
    tw = 464;
    const baseOpen = island.classList.contains("tall")
      ? 282
      : (island.classList.contains("music-open") ? (island.classList.contains("has-lyrics") ? (island.classList.contains("lyr-synced") ? LYR_OPEN_H : 268) : 204) : 244);
    th = baseOpen + (island.classList.contains("has-open-toast") ? 42 : 0);
  } else if (island.classList.contains("toast")) {
    if (island.classList.contains("toast-quiet")) { tw = 300; th = Math.max(44, island.offsetHeight || 44); }
    else { tw = isFloat ? 456 : 444; th = Math.max(68, island.offsetHeight || 68); }
  } else if (isSide) {
    tw = 40; th = 136;
  } else if (island.classList.contains("hud-mode")) {
    tw = 280; th = isFloat ? 40 : 30;
  } else if (island.classList.contains("live")) {
    tw = 300; th = isFloat ? 42 : 30;
  } else if (island.classList.contains("wide")) {
    tw = isFloat ? 296 : 250; th = isFloat ? 44 : 30;
  } else if (island.classList.contains("wide-sm")) {
    tw = isFloat ? 246 : 156; th = isFloat ? 44 : 30;
  } else if (island.classList.contains("idle-lg")) {
    tw = isFloat ? 206 : 192; th = isFloat ? 42 : 30;
  } else if (island.classList.contains("idle-md")) {
    tw = isFloat ? 174 : 162; th = isFloat ? 42 : 30;
  }
  if (!isOpen && island.classList.contains("two-line")) th = Math.max(th, 50);
  const w = Math.ceil(tw * sc), h = Math.ceil(th * sc);
  const mg = Number.isFinite(+S.sideMargin) ? +S.sideMargin : 14;
  const isSlimBox = !isOpen && !document.body.classList.contains("dragging") && (island.classList.contains("slim") || island.classList.contains("ghost")) && !island.classList.contains("toast");
  let top = isSide ? Math.round((innerHeight - h) / 2) : (isSlimBox ? 0 : (isFloat ? (S.topGap ?? 6) : 0));
  let left = Math.round((innerWidth - w) / 2);
  if (pos === "izquierda" || pos === "borde_izq") left = mg;
  else if (pos === "derecha" || pos === "borde_der") left = innerWidth - mg - w;
  return { left, top, right: left + w, bottom: top + h };
}
function shape(immediateGrow = false) {
  // isla Rust a cargo de la compacta: esta ventana no recibe el ratón (un píxel en la esquina)
  if (RUST_ISLA && !open && document.documentElement.classList.contains("rust-compact")) {
    lastShape = { x: 0, y: 0, width: 1, height: 1 };
    host.shape(lastShape);
    return;
  }
  // zona de la ventana que recibe el ratón: ajustada al borde real en .slim para nunca tapar botones de pestañas del navegador
  const r = island.getBoundingClientRect();
  const t = targetBox();
  const pos = S.islandPos || "centro";
  const isSide = pos === "borde_izq" || pos === "borde_der";
  const isSlimNow = !open && !document.body.classList.contains("dragging") && (island.classList.contains("slim") || island.classList.contains("ghost")) && !island.classList.contains("toast");
  const isFloat = (island.dataset.mode || S.mode || "muesca") === "flotante";
  const padX = isSlimNow ? 2 : (open ? 18 : (isFloat ? 4 : 14));
  const padT = isSlimNow ? 2 : (open ? 8 : 4);
  const padB = isSlimNow ? 3 : (open ? 16 : 6);
  const minH = isSlimNow ? 10 : 28;
  const minW = isSide ? 8 : (isSlimNow ? 60 : 80);
  const left = Math.max(0, Math.floor((isSlimNow ? t.left : Math.min(r.width ? r.left : t.left, t.left)) - padX));
  const top = Math.max(0, Math.floor((isSlimNow ? t.top : Math.min(r.height ? r.top : t.top, t.top)) - padT));
  const right = Math.min(innerWidth, Math.ceil((isSlimNow ? t.right : Math.max(r.width ? r.right : t.right, t.right)) + padX));
  const bottom = Math.min(innerHeight, Math.ceil((isSlimNow ? t.bottom : Math.max(r.height ? r.bottom : t.bottom, t.bottom)) + padB));
  const y0 = t.top <= 10 ? 0 : top;
  const next = { x: left, y: y0, width: Math.max(minW, right - left), height: Math.max(minH, bottom - y0) };
  if (immediateGrow) {
    // al crecer, amplía el shape al instante para nunca recortar esquinas; al encoger, espera a que acabe la transición
    const grows = next.width > lastShape.width || next.height > lastShape.height || next.x < lastShape.x || next.y < lastShape.y;
    if (grows) {
      clearTimeout(shrinkShapeTimer);
      lastShape = next;
      host.shape(next);
    } else if (next.width < lastShape.width || next.height < lastShape.height || next.x !== lastShape.x || next.y !== lastShape.y) {
      clearTimeout(shrinkShapeTimer);
      const shrinkDelay = S.animSpeed === "relaxed" ? 720 : 560;
      shrinkShapeTimer = setTimeout(() => shape(false), shrinkDelay);
    }
    return;
  }
  lastShape = next;
  host.shape(next);
}
new ResizeObserver(() => {
  wakeNotch(120);
  const r = island.getBoundingClientRect();
  if (r.right + 2 > lastShape.x + lastShape.width || r.left - 2 < lastShape.x || r.bottom + 2 > lastShape.y + lastShape.height) {
    shape(false);
  }
}).observe(island);
island.addEventListener("transitionend", (e) => {
  if (e.target === island && (e.propertyName === "width" || e.propertyName === "height")) shape(false);
});

/* ---------- abrir / cerrar ---------- */
let shelfHintUntil = 0; // acaban de llegar archivos del móvil: la próxima apertura va al Estante
function pickOpenTab() {
  if (Date.now() < shelfHintUntil && !(S.tabsHidden || []).includes("shelf")) { shelfHintUntil = 0; return "shelf"; }
  const m = S.openTabMode || "last";
  if (m === "music") return "music";
  if (m === "activity") return (S.activities || []).length ? "activity" : (S.media && S.media.title ? "music" : "widgets");
  if (m === "widgets") return "widgets";
  return tab === "settings" ? "music" : tab;
}
function resolveIslandShape(isOpenNow, toastLive) {
  const fgExe = (S.fgExe || "").toLowerCase();
  const rule = (S.appRules || []).find((r) => r.exe && fgExe.includes(r.exe.toLowerCase()));
  const ruleMode = rule ? rule.mode : "default";
  const baseMode = S.mode || "flotante";
  if (isOpenNow) return { mode: S.shapeOpen || "muesca", slim: false, hideMax: false };
  const isMax = ruleMode === "slim" || (!!S.fgBig && ruleMode !== "hud");
  const isWin = !isMax && !!fgExe;
  const maxCfg = S.shapeMax || (S.slimWhenMax === false ? baseMode : "slim");
  if (isMax) {
    if (toastLive) return { mode: maxCfg === "muesca" ? "muesca" : "flotante", slim: false, hideMax: false };
    if (maxCfg === "hide") return { mode: baseMode, slim: false, hideMax: true };
    if (maxCfg === "slim") return { mode: "muesca", slim: true, hideMax: false };
    return { mode: maxCfg, slim: false, hideMax: false };
  }
  if (isWin) return { mode: S.shapeWindowed || baseMode, slim: false, hideMax: false };
  return { mode: S.shapeIdle || baseMode, slim: false, hideMax: false };
}
/* La escala (abierta y cerrada son distintas en Ajustes) se pone en el mismo instante que el
   tamaño. Antes la ponía el siguiente sondeo, hasta 0,7-2,6 s después, y la isla hacía un segundo
   «zoom» raro al rato de abrirse o cerrarse. */
function applyScale() {
  const sc = (open ? (S.islandOpenScale || 100) : (S.islandScale || 100)) / 100;
  if (island.style.getPropertyValue("--scale") !== String(sc)) island.style.setProperty("--scale", sc);
}
function setOpen(v, forcedTab) {
  if (open === v && !forcedTab) return;
  open = v;
  applyScale();
  if (RUST_ISLA) {
    clearTimeout(rustRelevoT);
    if (v) {
      document.documentElement.classList.remove("rust-compact");
      // la de Rust se quita cuando esta ya ha aparecido (su opacidad tarda .25 s): sin hueco
      rustRelevoT = setTimeout(() => { if (open && host.rustIsla) host.rustIsla("ocultar"); }, 160);
    } else {
      // cuando acaba de encoger (ya tiene el tamaño de la compacta) se devuelve a la de Rust
      rustRelevoT = setTimeout(() => {
        if (open) return;
        document.documentElement.classList.add("rust-compact");
        if (host.rustIsla) host.rustIsla("mostrar");
        shape(false);
      }, S.animSpeed === "relaxed" ? 760 : 600);
    }
  }
  if (v) {
    const t = forcedTab || pickOpenTab();
    const sh = resolveIslandShape(true, false);
    island.dataset.mode = sh.mode;
    island.classList.add("open");
    island.classList.remove("wide", "wide-sm", "live", "toast", "idle", "idle-md", "idle-lg", "hud-mode", "slim", "ghost", "hide-max");
    showTab(t);
    if (t === "music") renderMusic();
    renderOpenToast();
    $("#clock").textContent = clockStr(new Date());
    shape(true);
    wakeNotch(720);
    requestAnimationFrame(drawNotchSvg);
  } else {
    const toastLive = !!(toast && toast.until > Date.now());
    const sh = resolveIslandShape(false, toastLive);
    island.dataset.mode = sh.mode;
    island.classList.remove("open", "tall", "music-open", "has-lyrics", "lyr-synced", "has-open-toast");
    island.classList.toggle("slim", sh.slim);
    island.classList.toggle("hide-max", sh.hideMax);
    renderOpenToast();
    if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
    host.focus(false);
    renderCompact();
    if (typeof stopCallCam === "function") stopCallCam();
    if (typeof stopMicTest === "function") stopMicTest();
    shape(true);
    wakeNotch(720);
    setTimeout(() => !open && shape(false), S.animSpeed === "relaxed" ? 740 : 620);
  }
}
island.addEventListener("mouseenter", () => {
  clearTimeout(leaveTimer); host.mouse(true);
  const rawDelay = Number.isFinite(+S.openDelay) ? Math.max(0, Math.min(600, +S.openDelay)) : 140;
  const toastShowing = !open && island.classList.contains("toast") && toast && toast.until > Date.now() && toast.title;
  const delay = toastShowing ? Math.max(rawDelay, 950) : rawDelay;
  hoverTimer = setTimeout(() => setOpen(true), delay);
});
island.addEventListener("mouseleave", () => {
  clearTimeout(hoverTimer);
  const tag = document.activeElement ? document.activeElement.tagName : "";
  const busy = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || document.body.classList.contains("dragging");
  leaveTimer = setTimeout(() => {
    const curTag = document.activeElement ? document.activeElement.tagName : "";
    if (curTag === "SELECT") return;
    setOpen(false); host.mouse(false);
  }, busy ? 1800 : 380);
});
const BRAND_CATALOG = [
  { re: /claude|anthropic/i, col: "#e07a4f", col2: "#3b82f6", svg: '<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M12 2.5l1.4 6.1 5.3-3.4-3.4 5.3 6.1 1.4-6.1 1.4 3.4 5.3-5.3-3.4L12 21.5l-1.4-6.1-5.3 3.4 3.4-5.3-6.1-1.4 6.1-1.4-3.4-5.3 5.3 3.4z"/></svg>' },
  { re: /chatgpt|openai/i, col: "#10a37f", col2: "#7dd3fc", svg: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="1.8" d="M12 6.5v11M7.2 9.2l9.6 5.6M7.2 14.8l9.6-5.6"/></svg>' },
  { re: /antigravity|gemini/i, col: "#4f8cff", col2: "#a855f7", svg: '<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M12 2c.6 5.3 4.7 9.4 10 10-5.3.6-9.4 4.7-10 10-.6-5.3-4.7-9.4-10-10 5.3-.6 9.4-4.7 10-10z"/></svg>' },
  { re: /visual\s*studio\s*code|vscode|code\.exe/i, col: "#2f9bf0", col2: "#1e40af", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M17 3l4 2v14l-4 2-10-9 10-9zM3 9l4 3-4 3z"/></svg>' },
  { re: /notion/i, col: "#e5e7eb", col2: "#64748b", svg: '<svg viewBox="0 0 24 24"><rect x="4" y="3.5" width="16" height="17" rx="2.5" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="2" d="M9 16V8l6 8V8"/></svg>' },
  { re: /whatsapp/i, col: "#25d366", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M20.5 11.6a8.5 8.5 0 0 1-12.5 7.5L3.5 20.5l1.4-4.3A8.5 8.5 0 1 1 20.5 11.6z"/><path fill="currentColor" stroke="none" d="M9.6 8.3c-.2-.5-.4-.5-.7-.5h-.6c-.2 0-.5.1-.8.4s-1 1-1 2.4 1 2.8 1.2 3c.1.2 2 3.1 4.9 4.2 2.4 1 2.9.8 3.4.7.5-.1 1.6-.7 1.8-1.3.2-.6.2-1.2.1-1.3-.1-.1-.3-.2-.7-.4l-1.9-.9c-.3-.1-.5-.2-.7.1-.2.3-.8 1-1 1.2-.2.2-.3.2-.7 0-.3-.2-1.4-.5-2.6-1.6-1-.9-1.6-1.9-1.8-2.3-.2-.3 0-.5.1-.7.2-.2.3-.4.5-.5.2-.2.2-.3.3-.5.1-.2 0-.4 0-.5l-.8-1.9z"/></svg>' },
  { re: /discord/i, col: "#5865f2", svg: '<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M19.3 5.4a15 15 0 0 0-3.8-1.2l-.5 1a13.6 13.6 0 0 0-6 0l-.5-1a15 15 0 0 0-3.8 1.2C2.3 9 1.6 12.5 2 16a15 15 0 0 0 4.6 2.3l1-1.6a9.6 9.6 0 0 1-1.6-.8l.4-.3a10.6 10.6 0 0 0 11.2 0l.4.3c-.5.3-1 .6-1.6.8l1 1.6A15 15 0 0 0 22 16c.4-4-.7-7.4-2.7-10.6zM9.2 14.3c-.9 0-1.6-.8-1.6-1.8s.7-1.8 1.6-1.8 1.6.8 1.6 1.8-.7 1.8-1.6 1.8zm5.6 0c-.9 0-1.6-.8-1.6-1.8s.7-1.8 1.6-1.8 1.6.8 1.6 1.8-.7 1.8-1.6 1.8z"/></svg>' },
  { re: /telegram/i, col: "#29b6f6", svg: '<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M21.4 3.9 2.6 11.2c-1.3.5-1.3 1.3-.2 1.6l4.8 1.5 11.1-7c.5-.3 1-.1.6.2l-9 8.1-.3 5c.5 0 .7-.2 1-.5l2.4-2.3 5 3.7c.9.5 1.6.2 1.8-.8l3.2-15.1c.3-1.3-.5-1.9-1.6-1.6z"/></svg>' },
  { re: /instagram/i, col: "#e4405f", svg: '<svg viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="5" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="12" cy="12" r="4" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="17.3" cy="6.7" r="1.2" fill="currentColor" stroke="none"/></svg>' },
  { re: /spotify/i, col: "#1db954", svg: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9.5" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" d="M7.5 9.6c3.2-.9 6.7-.6 9.4.8M8.2 12.7c2.7-.7 5.6-.4 7.8.7M8.9 15.6c2.1-.5 4.4-.3 6.2.6"/></svg>' },
  { re: /youtube/i, col: "#ff0033", svg: '<svg viewBox="0 0 24 24"><rect x="2.5" y="5.5" width="19" height="13" rx="4" fill="none" stroke="currentColor" stroke-width="2"/><path fill="currentColor" stroke="none" d="M10 9.2v5.6l5-2.8z"/></svg>' },
  { re: /twitch/i, col: "#9146ff", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M4 3h16v11l-4 4h-4l-3 3v-3H4z"/><path stroke="currentColor" stroke-width="2" d="M11 7v4M15 7v4"/></svg>' },
  { re: /gmail|google\s*mail/i, col: "#ea4335", svg: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="14" rx="2.5" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="2" d="m4 7 8 6 8-6"/></svg>' },
  { re: /outlook|thunderbird|correo|mail/i, col: "#0a84ff", svg: '<svg viewBox="0 0 24 24"><rect x="3" y="5" width="18" height="14" rx="2.5" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="2" d="m4 7 8 6 8-6"/></svg>' },
  { re: /teams|slack/i, col: "#7c6ff6", svg: '<svg viewBox="0 0 24 24"><circle cx="15.5" cy="7.5" r="2.2" fill="currentColor" stroke="none"/><rect x="4" y="6" width="9" height="9" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="2" d="M13 11h5a2 2 0 0 1 2 2v3.5A2.5 2.5 0 0 1 17.5 19H14"/></svg>' },
  { re: /steam/i, col: "#66c0f4", svg: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="15" cy="9.5" r="2.3" fill="currentColor" stroke="none"/><circle cx="9" cy="14.5" r="2" fill="currentColor" stroke="none"/><path stroke="currentColor" stroke-width="2" d="m9.5 14 4.8-3.8"/></svg>' },
  { re: /xbox/i, col: "#22c55e", svg: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9.2" fill="none" stroke="currentColor" stroke-width="2"/><path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" d="M6.8 7.5c2.2 1.6 3.9 3.6 5.2 6.8M17.2 7.5c-2.2 1.6-3.9 3.6-5.2 6.8M7 17.2c2-2.6 3.5-4.3 5-5.6 1.5 1.3 3 3 5 5.6"/></svg>' },
  { re: /brave/i, col: "#fb542b", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" d="M12 2.8 19.5 6l-1.4 9.5L12 21.2 5.9 15.5 4.5 6z"/><path fill="none" stroke="currentColor" stroke-width="1.8" d="m8.5 10.5 3.5 2.2 3.5-2.2"/></svg>' },
  { re: /chrome|edge|firefox|opera|vivaldi/i, col: "#4285f4", svg: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="12" cy="12" r="3.4" fill="currentColor" stroke="none"/></svg>' },
  { re: /messenger|facebook/i, col: "#0084ff", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" d="M12 3a9 8.5 0 0 0-7.2 13L4 20.5l4-1.5A9.5 8.5 0 1 0 12 3z"/><path fill="currentColor" stroke="none" d="m8 13 3-3.2 2.2 2.1L16.3 9.7 13.3 13l-2.2-2.1z"/></svg>' },
  { re: /\b(twitter|x)\b/i, col: "#f1f5f9", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" d="M5 4l14 16M19 4 5 20"/></svg>' },
  { re: /code|orca|terminal|powershell|nega|notch/i, col: "#3ddc97", svg: '<svg viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" d="m5 17 5-5-5-5M12 17h7"/></svg>' },
];
/* color de la app de origen sacado de su propio icono (con caché) */
const iconColCache = new Map(), badIcons = new Set();
function renderedNotifsSig() { const el = document.getElementById("notifs"); if (el) { el.dataset.sig = ""; if (typeof renderNotifs === "function" && tab === "notifs") renderNotifs(); } }
function rgbHex(r, g, b) { return "#" + [r, g, b].map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, "0")).join(""); }
function iconColors(url) {
  if (!url) return null;
  if (iconColCache.has(url)) return iconColCache.get(url);
  iconColCache.set(url, null);
  const img = new Image();
  // si el icono no carga (p. ej. un acceso directo sin icono), se vuelve al dibujo en vez de dejar un hueco
  img.onerror = () => { badIcons.add(url); renderedNotifsSig(); if (toast && toast.until > Date.now()) { lastNotchKey = ""; renderCompact(); renderOpenToast(); } };
  img.onload = () => {
    try {
      const cv = document.createElement("canvas"); cv.width = cv.height = 24;
      const cx = cv.getContext("2d", { willReadFrequently: true });
      cx.drawImage(img, 0, 0, 24, 24);
      const d = cx.getImageData(0, 0, 24, 24).data;
      const bins = new Map();
      for (let i = 0; i < d.length; i += 4) {
        const r = d[i], g = d[i + 1], b = d[i + 2], a = d[i + 3];
        if (a < 140) continue;
        const mx = Math.max(r, g, b), mn = Math.min(r, g, b), sat = mx ? (mx - mn) / mx : 0;
        if (mx < 40 || sat < 0.22) continue;
        let hh = 0;
        if (mx !== mn) {
          if (mx === r) hh = ((g - b) / (mx - mn)) % 6; else if (mx === g) hh = (b - r) / (mx - mn) + 2; else hh = (r - g) / (mx - mn) + 4;
        }
        const bin = Math.round(((hh * 60 + 360) % 360) / 30) % 12;
        const e = bins.get(bin) || { n: 0, cnt: 0, r: 0, g: 0, b: 0 };
        e.n += 1 + sat; e.cnt += 1; e.r += r; e.g += g; e.b += b; bins.set(bin, e);
      }
      const sorted = [...bins.entries()].sort((a, b) => b[1].n - a[1].n);
      if (!sorted.length) return;
      const mean = (e) => [e.r, e.g, e.b].map((v) => v / Math.max(1, e.cnt));
      const [b1, e1] = sorted[0];
      const c1 = rgbHex(...mean(e1).map((v) => v * 1.2));
      const far = sorted.find(([bn]) => Math.min(Math.abs(bn - b1), 12 - Math.abs(bn - b1)) >= 3);
      // sin segundo tono propio: un azul frío que combina con casi todo
      const c2 = far ? rgbHex(...mean(far[1]).map((v) => v * 1.2)) : "#3b6fd8";
      iconColCache.set(url, { c1, c2 });
      if (toast && toast.until > Date.now()) { lastNotchKey = ""; renderCompact(); wakeNotch(300); }
    } catch {}
  };
  img.src = url;
  return null;
}
/* iconos reales de las apps instaladas (los mismos del menú de inicio y la barra) */
let startApps = [], startAppsAt = 0;
function loadStartApps() {
  if (Date.now() - startAppsAt < 10 * 60 * 1000) return;
  startAppsAt = Date.now();
  fetch("/api/local/startapps").then((r) => r.json()).then((d) => { startApps = (d && d.apps) || []; lastNotchKey = ""; if (toast) renderCompact(); }).catch(() => { startAppsAt = 0; });
}
loadStartApps();
function realAppIcon(appName, aumid) {
  loadStartApps();
  if (!startApps.length) return null;
  const nm = String(appName || "").trim().toLowerCase();
  const am = String(aumid || "").trim().toLowerCase();
  let a = am && startApps.find((x) => String(x.id || "").toLowerCase() === am);
  if (!a && am) { const pfn = am.split("!")[0]; a = startApps.find((x) => String(x.id || "").toLowerCase().split("!")[0] === pfn); }
  if (!a && nm && nm !== "nega" && nm !== "aviso") a = startApps.find((x) => String(x.name || "").toLowerCase() === nm)
    || startApps.find((x) => { const n = String(x.name || "").toLowerCase(); return n.length > 2 && (n.startsWith(nm + " ") || nm.startsWith(n + " ")); });
  // los paréntesis ("Program Files (x86)") rompían el url(...) del CSS: se codifican también
  return a && a.icon ? `/api/appicon?p=${encodeURIComponent(a.icon).replace(/[()'"]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase())}` : null;
}
function appBrand(appName, aumid = "", iconKey = "") {
  const probe = `${appName || ""} ${aumid || ""}`;
  const hit = BRAND_CATALOG.find((b) => b.re.test(probe));
  // 1º el icono que trae el aviso de Windows, 2º el icono real de la app instalada; el dibujo solo si no hay ninguno
  let iconUrl = iconKey ? `/api/notif-icon/${iconKey}` : realAppIcon(appName, aumid);
  if (iconUrl && badIcons.has(iconUrl)) iconUrl = iconKey && !badIcons.has(realAppIcon(appName, aumid) || "") ? realAppIcon(appName, aumid) : null;
  if (iconUrl) iconColors(iconUrl);
  // con icono real de la app se usa ese icono; el catálogo solo pone los colores
  if (hit) return { col: hit.col, col2: hit.col2 || hit.col, svg: hit.svg, url: iconUrl, label: appName || "Aviso" };
  if (iconUrl) {
    const ic = iconColors(iconUrl);
    return { col: ic ? ic.c1 : (S.accent || "#eef3f8"), col2: ic ? ic.c2 : "#3b6fd8", svg: null, url: iconUrl, label: appName || "Aviso" };
  }
  const clean = (appName || "A").trim();
  const mono = clean.slice(0, 2).toUpperCase();
  return { col: "#60a5fa", svg: `<span class="ni-badge">${esc(mono)}</span>`, url: null, label: clean };
}
function applyBadgeEl(el, brand) {
  if (!el) return;
  el.style.color = brand.col;
  el.classList.remove("img-only");
  if (brand.url) {
    el.innerHTML = "";
    el.style.backgroundImage = `url(${brand.url})`;
    el.classList.add("img-only");
  } else {
    el.style.backgroundImage = "";
    el.innerHTML = brand.svg || "";
  }
}
let toastClearTimer = null, lastToastPopKey = null;
function scheduleToastClear(ms) {
  clearTimeout(toastClearTimer);
  toastClearTimer = setTimeout(() => {
    if (toast && toast.until <= Date.now()) {
      toast = null;
      apply();
    }
  }, Math.max(200, ms + 80));
}
function openToastTarget(item) {
  if (!item) return false;
  const appNm = String(item.app || "").trim();
  const aumid = String(item.aumid || "").trim();
  const hasAppTarget = !!(aumid || (appNm && !/^nega$/i.test(appNm)));
  if (!hasAppTarget) return false;
  act({
    a: "open_notif",
    id: item.id || 0,
    app: appNm,
    aumid,
    title: String(item.title || ""),
    body: String(item.body || ""),
  });
  return true;
}
function renderOpenToast() {
  const el = $("#open-toast");
  if (!el) return;
  const active = open && toast && toast.until > Date.now();
  const had = island.classList.contains("has-open-toast");
  el.classList.toggle("on", !!active);
  island.classList.toggle("has-open-toast", !!active);
  if (had !== !!active && open) {
    shape(true);
    wakeNotch(520);
    requestAnimationFrame(drawNotchSvg);
  }
  if (!active) return;
  const br = appBrand(toast.app || "Nega", toast.aumid || "", toast.icon || "");
  const tx = toast.title ? `<b>${esc(toast.title)}</b>${esc(toast.body || "")}` : esc(toast.text || "");
  const c2 = br.col2 || br.col;
  el.style.borderColor = `color-mix(in srgb, ${br.col} 30%, rgba(255,255,255,.08))`;
  el.style.background = `radial-gradient(120% 160% at 0% 30%, color-mix(in srgb, ${br.col} 34%, transparent), transparent 62%), radial-gradient(120% 180% at 100% 100%, color-mix(in srgb, ${c2} 28%, transparent), transparent 60%), rgba(14,15,18,.94)`;
  const canRep = REPLY_ON && isWhatsApp(toast) && toast.title && toast.id;
  el.innerHTML = `<span class="ot-ic${br.url ? " img" : ""}" style="color:${br.col}${br.url ? `;background-image:url(${br.url})` : ""}">${br.url ? "" : (br.svg || "")}</span><span class="ot-tx">${tx}</span>${canRep ? `<button class="ot-rep">Responder</button>` : `<span class="ot-app">${esc(br.label)}</span>`}`;
  const rb = $(".ot-rep", el);
  if (rb) rb.onclick = (e) => { e.stopPropagation(); pendingReplyId = toast.id; toast = null; showTab("notifs"); const el2 = $("#notifs"); if (el2) el2.dataset.sig = ""; renderNotifs(); };
  el.onclick = (e) => {
    e.stopPropagation();
    const cur = toast;
    if (cur && openToastTarget(cur)) {
      toast = null;
      setOpen(false);
      apply();
    } else {
      showTab("notifs");
    }
  };
}
island.addEventListener("click", () => {
  if (S.ringing) act({ a: "timer_ack" }).then(poll1);
  if (!open) {
    if (toast && toast.until > Date.now() && toast.title) {
      const cur = toast;
      if (openToastTarget(cur)) {
        toast = null;
        clearTimeout(toastClearTimer);
        apply();
        return;
      }
      setOpen(true);
      showTab("notifs");
      return;
    }
    setOpen(true);
  }
});
document.addEventListener("focusin", (e) => { if ((e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA") && e.target.type !== "range") host.focus(true); });

/* ---------- pestañas ---------- */
function showTab(t) {
  if (t === "settings" && host.openSettings) {
    setOpen(false);
    host.openSettings();
    return;
  }
  if (tab === "calls" && t !== "calls") stopCallCam();
  tab = t; localStorage.setItem("isla.tab", t);
  $$("#tabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === t));
  $$("section").forEach((s) => s.classList.toggle("on", s.dataset.pane === t));
  island.classList.toggle("tall", t === "clip" || t === "shelf");
  island.classList.toggle("music-tab", t === "music");
  island.classList.toggle("music-open", t === "music" && !!(S.media && S.media.title));
  if (open) shape(true);
  if (t === "music") wakeWave();
  if (t === "clip") loadClips();
  if (t === "phone") loadFull();
  if (t === "widgets") { loadWidgetsData(); renderWidgets(true); }
  if (t === "shelf") renderShelf();
  if (t === "controls") renderControls(true);
  if (t === "calls") renderCalls(true);
  if (t === "launcher") renderLauncher();
  // antes estas dos pestañas salían vacías hasta el siguiente sondeo (hasta 2,5 s)
  if (t === "notifs" && typeof renderNotifs === "function") renderNotifs();
  if (t === "activity" && typeof renderActs === "function") renderActs();
}
$$("#tabs button").forEach((b) => (b.onclick = (e) => {
  e.stopPropagation();
  // estas pestañas las dibuja Rust: se encoge esta y, al volver a la compacta, Rust la abre
  if (RUST_ISLA && RUST_TABS.includes(b.dataset.tab) && host.rustIsla) { cederARust(b.dataset.tab); return; }
  // el engranaje abre la ventana de Ajustes completa, como en el vídeo (en el navegador, la pestaña sencilla)
  if (b.dataset.tab === "settings" && host.openSettings) { setOpen(false); host.openSettings(); return; }
  showTab(b.dataset.tab);
}));
if ($("#shelf-phone")) $("#shelf-phone").onclick = (e) => { e.stopPropagation(); showTab("phone"); };
if ($("#shelf-shot")) $("#shelf-shot").onclick = async (e) => { e.stopPropagation(); await act({ a: "screenshot_shelf" }); poll1(); };
let lyricsLockUntil = 0, lyricsLockVal = null, tintLockUntil = 0, tintLockVal = null;
function popBtn(btn) {
  if (!btn) return;
  btn.classList.remove("pop"); void btn.offsetWidth; btn.classList.add("pop");
}
if ($("#m-tint-btn")) $("#m-tint-btn").onclick = async (e) => {
  e.stopPropagation();
  const next = (S.musicTint === false);
  S.musicTint = next;
  tintLockVal = next; tintLockUntil = Date.now() + 2500;
  island.classList.toggle("music-tint-on", next);
  $("#m-tint-btn").classList.toggle("on", next);
  popBtn($("#m-tint-btn"));
  if (next && lastMedia && lastMedia.hasArt) tintFrom("/api/art?k=" + encodeURIComponent(lastMedia.artKey));
  else if (!next) setTintColor(null);
  await act({ a: "set", key: "music_tint", value: next });
  poll1();
};

/* ---------- estado ---------- */
const _qs = new URLSearchParams(location.search);
let _monMx = _qs.get("mx"), _monMy = _qs.get("my");
function stateUrl(lite = true) {
  const p = new URLSearchParams();
  if (lite) p.set("lite", "1");
  if (_monMx != null && _monMy != null) { p.set("mx", _monMx); p.set("my", _monMy); }
  return `/api/local/state?${p.toString()}`;
}
window.__setMonPt = (mx, my) => { _monMx = String(mx); _monMy = String(my); poll1(); };
let _pollBusy = false;
/* Un fallo al pintar no puede dejar la isla sin salir: se apunta en el registro y se sigue. */
let _falloDicho = "";
function aplicar() {
  try { apply(); } catch (e) {
    const m = String((e && e.stack) || e).slice(0, 300);
    if (m !== _falloDicho) { _falloDicho = m; console.error("isla:", m); act({ a: "diag", msg: "isla " + m }); }
  }
}
async function poll() {
  if (_pollBusy) return;                 /* una sola cadena de sondeo por ventana */
  _pollBusy = true;
  /* ventana oculta o minimizada: no hay nada que pintar, se sondea muy de vez en cuando */
  if (document.hidden) { _pollBusy = false; setTimeout(poll, 10000); return; }
  try {
    const r = await api(stateUrl(true));
    if (r.ok) {
      S = await r.json();
      aplicar();
      signalData();
    }
  } catch {}
  $("#clock").textContent = clockStr(new Date());
  _pollBusy = false;
  const busyNow = open || (toast && toast.until > Date.now()) || (S.timers && S.timers.length) || (S.activities && S.activities.length) || (S.media && S.media.playing) || S.hudStripOn;
  setTimeout(poll, open ? 700 : (S.fgFull ? 2400 : (busyNow ? 1000 : 2600)));
}
let lastPos = null, lastMon = null, lastShPct = null, lastCap = null, lastMicHud = null, lastBat = null, lastOpenSeq = 0, lastShapeSig = "";
let _notchSig = "";
function connectWs() {
  try {
    const ws = new WebSocket(`ws://${location.host}/api/local/ws`);
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data);
        if (msg.t === "config_changed" || msg.t === "notif") poll1();
        else if (msg.t === "fg") {
          if (typeof msg.big === "boolean") S.fgBig = msg.big;
          if (typeof msg.full === "boolean") S.fgFull = msg.full;
          if (typeof msg.exe === "string") S.fgExe = msg.exe;
          apply();
        }
      } catch {}
    };
    ws.onclose = () => setTimeout(connectWs, 3000);
    ws.onerror = () => { try { ws.close(); } catch {} };
  } catch {
    setTimeout(connectWs, 4000);
  }
}
connectWs();
const FONTS = {
  segoe: "\"Segoe UI Variable Text\",\"Segoe UI\",system-ui,sans-serif",
  instrument: "\"Instrument Sans\",\"Segoe UI\",system-ui,sans-serif",
  nunito: "Nunito,\"Segoe UI\",system-ui,sans-serif",
  quicksand: "Quicksand,\"Segoe UI\",system-ui,sans-serif",
  comfortaa: "Comfortaa,\"Segoe UI\",system-ui,sans-serif",
  rounded: "\"Trebuchet MS\",\"Segoe UI\",sans-serif",
  candara: "Candara,Calibri,\"Segoe UI\",sans-serif",
  corbel: "Corbel,Calibri,\"Segoe UI\",sans-serif",
  verdana: "Verdana,Tahoma,\"Segoe UI\",sans-serif",
  century: "\"Century Gothic\",\"Segoe UI\",sans-serif",
  aptos: "Aptos,\"Segoe UI\",sans-serif",
  inter: "Inter,\"Segoe UI Variable Text\",\"Segoe UI\",sans-serif",
  bahnschrift: "Bahnschrift,\"Segoe UI\",sans-serif",
  cascadia: "\"Cascadia Code\",\"Cascadia Mono\",Consolas,monospace",
  georgia: "Georgia,serif",
  calibri: "Calibri,\"Segoe UI\",sans-serif",
};
const fmtTemp = (c) => S.tempUnit === "F" ? `${Math.round(c * 9 / 5 + 32)}°F` : `${Math.round(c)}°`;
function clockStr(d) {
  const o = { hour: "2-digit", minute: "2-digit" };
  if (S.clock24 === "12") o.hour12 = true; else if (S.clock24 === "24") o.hour12 = false;
  return d.toLocaleTimeString([], o);
}
/* Al maximizar (o con un vídeo a pantalla completa) la isla se apaga con la misma animación
   que la barra, no de golpe. En un juego a pantalla completa se oculta al instante, como antes. */
let _islandHideTimer = null;
function setIslandWinVisible(v, soft) {
  if (v) {
    if (_islandHideTimer) { clearTimeout(_islandHideTimer); _islandHideTimer = null; }
    host.visible(true);
    return;
  }
  if (!soft) {
    if (_islandHideTimer) { clearTimeout(_islandHideTimer); _islandHideTimer = null; }
    host.visible(false);
    return;
  }
  if (_islandHideTimer) return;
  _islandHideTimer = setTimeout(() => { _islandHideTimer = null; host.visible(false); }, 200);
}
function apply() {
  if (Date.now() < lyricsLockUntil && lyricsLockVal !== null) S.lyrics = lyricsLockVal;
  if (Date.now() < tintLockUntil && tintLockVal !== null) S.musicTint = tintLockVal;
  island.dataset.theme = S.theme || "negro";
  document.body.style.fontFamily = FONTS[S.font] || FONTS.segoe;
  document.documentElement.style.setProperty("--gap", (S.topGap ?? 6) + "px");
  document.documentElement.style.setProperty("--slim-w", (S.slimWidth || 142) + "px");
  document.documentElement.style.setProperty("--side-gap", (S.sideMargin ?? 14) + "px");
  /* la forma y el cristal del notch solo se recalculan si cambió algo que los afecte:
     antes se reconstruía el SVG en cada sondeo de estado (cada ~1,8 s) */
  const _nsig = [S.theme, S.mode, S.islandScale, S.islandOpenScale, S.cornerScale, S.topGap, S.slimWidth,
    S.sideMargin, S.liquidGlass, S.glassOpacity, S.glassIntensity, S.glassColor, S.accent, S.glassMouseGlow].join("|");
  if (_nsig !== _notchSig) {
    _notchSig = _nsig;
    updateGlassVars();
    lastNotchKey = "";
    wakeNotch(120);
  }
  island.classList.toggle("idle-left", S.idleAlign === "izquierda");
  if (S.idleShow === "time_weather" && S.weatherCity && !weather) loadWeather();
  const fb = $("#r-quick button[data-focus]");
  if (fb) { const fm = S.focusMin || 25; fb.dataset.m = String(fm); fb.textContent = "Enfoque " + fm; }
  applyScale();
  island.style.setProperty("--corner", (S.cornerScale || 100) / 100);
  // reglas por app y pantalla completa
  const fgExe = (S.fgExe || "").toLowerCase();
  const rule = (S.appRules || []).find((r) => r.exe && fgExe.includes(r.exe.toLowerCase()));
  const ruleMode = rule ? rule.mode : "default";
  const hideFs = (S.hideInFullscreen !== false && S.fgFull) || ruleMode === "hide";
  island.classList.toggle("music-tint-on", S.musicTint !== false);
  if ($("#m-tint-btn")) $("#m-tint-btn").classList.toggle("on", S.musicTint !== false);
  island.classList.toggle("anim-idle", S.animIdle !== false);
  island.classList.toggle("hud-sm", S.hudFontSize === "pequena");
  island.classList.toggle("hud-lg", S.hudFontSize === "mediana");
  const durMs = Math.max(2000, Math.min(15000, (S.notifDuration || 6) * 1000));
  const evs = S.events || [];
  const top = evs[0] ? evs[0].time : 0;
  if (seenEvents === null) seenEvents = top;
  else if (top > seenEvents) {
    seenEvents = top;
    const txt = evs[0].text;
    // avisos internos ("Claude · … terminó"): usan los colores de la app que nombran
    const evApp = (String(txt).split(" · ")[0] || "").trim();
    const evBrand = evApp && !/^nega$/i.test(evApp) && BRAND_CATALOG.some((b) => b.re.test(evApp)) ? evApp : "Nega";
    const quiet = !!evs[0].quiet;
    const ms = quiet ? 2400 : 4500;
    if (/ te envió \d+ archivo/.test(txt)) shelfHintUntil = Date.now() + 120000;
    if (!/^Conectado/.test(txt)) { toast = { key: `ev-${top}`, app: evBrand, text: txt, quiet, until: Date.now() + ms }; scheduleToastClear(ms); }
  }
  const ns = S.notifs || [];
  const nTop = ns[0] ? ns[0].id : 0;
  if (seenNotif === null) seenNotif = nTop;
  else if (nTop && nTop !== seenNotif && (S.notifIsland === false || S.notifDnd || (S.notifMuted || {})[ns[0].app]) && !ns[0].test) seenNotif = nTop;
  else if (nTop && nTop !== seenNotif) {
    seenNotif = nTop;
    const n = ns[0];
    toast = { key: `n-${n.id}-${n.time}`, id: n.id, app: n.app, aumid: n.aumid || "", title: n.title, body: cuerpoAviso(n), icon: n.icon, until: Date.now() + durMs };
    scheduleToastClear(durMs);
  }
  const toastLiveEarly = !!(toast && toast.until > Date.now());
  const sh = resolveIslandShape(open, toastLiveEarly);
  const modeChanged = island.dataset.mode !== sh.mode;
  island.classList.toggle("slim", sh.slim);
  island.classList.toggle("hide-max", sh.hideMax);
  island.classList.toggle("ghost", !toastLiveEarly && !!S.hideUntilHover && !open);
  const anim = S.animSpeed || "normal";
  document.body.classList.toggle("anim-relaxed", anim === "relaxed");
  document.body.classList.toggle("anim-fast", anim === "fast");
  document.body.classList.toggle("reduce-motion", !!S.reduceMotion);
  document.body.classList.toggle("txt-large", S.textSize === "large");
  document.body.classList.toggle("txt-xlarge", S.textSize === "xlarge");
  document.body.classList.toggle("hi-contrast", !!S.highContrast);
  island.dataset.mode = sh.mode;
  island.classList.toggle("toast-quiet", !!(toastLiveEarly && !open && toast && toast.quiet));
  if (toastLiveEarly && !open) island.classList.add("toast");
  else if (open) island.classList.remove("toast");
  const shapeSig = `${open ? S.islandOpenScale : S.islandScale}|${S.slimWidth}|${S.topGap}|${S.sideMargin}|${S.cornerScale}|${sh.mode}|${sh.slim}|${sh.hideMax}|${S.idleShow}|${S.idleAlign}|${S.hideUntilHover}|${S.islandPos}|${S.islandMonitor}|${S.sideHeightPct}|${toastLiveEarly}`;
  if (modeChanged || toastLiveEarly || shapeSig !== lastShapeSig) {
    lastShapeSig = shapeSig;
    shape(true);
    wakeNotch(560);
    requestAnimationFrame(drawNotchSvg);
    if (!open) setTimeout(() => { if (!open) shape(false); }, 620);
  }
  const pos = S.islandPos || "centro";
  const mon = S.islandMonitor || "primary";
  const shPct = S.sideHeightPct ?? 50;
  document.body.classList.remove("pos-centro", "pos-izquierda", "pos-derecha", "pos-centro-izq", "pos-centro-der", "pos-borde_izq", "pos-borde_der");
  document.body.classList.add("pos-" + pos);
  if (pos !== lastPos || mon !== lastMon || shPct !== lastShPct) {
    lastPos = pos; lastMon = mon; lastShPct = shPct;
    if (host.islandConfig) host.islandConfig({ pos, monitor: mon, sideHeightPct: shPct });
    else host.pos(pos);
    setTimeout(() => shape(false), 300);
  }
  if (S.hideInCapture !== lastCap) { lastCap = !!S.hideInCapture; if (host.contentProtection) host.contentProtection(lastCap); }
  if (S.openTab && S.openTab.seq && S.openTab.seq !== lastOpenSeq) {
    lastOpenSeq = S.openTab.seq;
    if (RUST_ISLA && RUST_TABS.includes(S.openTab.tab) && host.rustIsla) cederARust(S.openTab.tab);
    else { setOpen(true, S.openTab.tab); showTab(S.openTab.tab); }
  }
  /* a pantalla completa (un juego, un vídeo) no sale nada, ni siquiera los avisos, como hace
     Windows: una ventana que aparece encima de un juego a pantalla completa lo hace parpadear */
  const fsNow = S.hideInFullscreen !== false && !!S.fgFull;
  const toastOk = toastLiveEarly && !fsNow;
  if (hideFs && !toastOk && open) setOpen(false);
  const videoFs = !!(S.fgFull && /^(brave|chrome|msedge|firefox|opera|vivaldi|iexplore|vlc|mpc-hc|mpv|wmplayer|spotify)(\.exe)?$/i.test(String(S.fgExe || "")));
  const softHide = !!((S.fgBig && !S.fgFull) || videoFs);
  // con la compacta en Rust esta ventana espera transparente y sin recibir el ratón: si se
  // escondiera, Windows la fundiría al enseñarla y habría un hueco sin ninguna isla
  if (RUST_ISLA && !open && document.documentElement.classList.contains("rust-compact")) setIslandWinVisible(S.island !== false && !hideFs, softHide);
  else setIslandWinVisible(S.island !== false && (!hideFs || toastOk) && (!sh.hideMax || toastOk || open), softHide);
  island.classList.toggle("hud-acc-dark", S.hudBgStyle === "acento" && isBrightRgb(hexToRgb(S.accent || "#eef3f8")));
  const hid = new Set(S.tabsHidden || []);
  $$("#tabs button[data-tab]").forEach((b) => { if (b.dataset.tab !== "settings") b.style.display = hid.has(b.dataset.tab) ? "none" : ""; });
  if (host.dockState) host.dockState(!!S.dock, S.dockAllScreens !== false, S.dockPos || "abajo", !!S.dockBelow, !!(S.dockAutohide || S.dockAutohideMode === "always"));
  // HUD de micrófono cuando cambia fuera (el OSD de volumen se ha eliminado a petición del usuario)
  const au = S.audio || {};
  if (au.micMuted !== undefined) {
    if (lastMicHud !== null && au.micMuted !== lastMicHud && S.micHud !== false && !open) {
      toast = { text: au.micMuted ? "Micrófono silenciado" : "Micrófono activo", until: Date.now() + 2200 };
    }
    lastMicHud = au.micMuted;
  }
  const bat = (S.stats || {}).battery;
  if (bat && S.hudBattery !== false) {
    const bSig = `${bat.plugged}|${bat.percent <= 20}`;
    if (lastBat !== null && bSig !== lastBat && !open) {
      toast = { text: bat.plugged ? `Cargando · ${bat.percent}%` : (bat.percent <= 20 ? `Batería baja · ${bat.percent}%` : `Con batería · ${bat.percent}%`), until: Date.now() + 2600 };
    }
    lastBat = bSig;
  }
  wakeNotch(120);
  renderOpenToast();
  if (!open) renderCompact();
  if (open) {
    if (tab === "notifs") renderNotifs();
    if (tab === "activity") renderActs();
    if (tab === "music") renderMusic();
    if (tab === "controls") renderControls(false);
    if (tab === "calls") renderCalls(false);
    if (tab === "remind") renderTimers();
    if (tab === "widgets") renderWidgets(false);
    if (tab === "shelf") renderShelf();
    if (tab === "launcher") renderLauncher();
    if (tab === "settings") renderSettings();
    if (tab === "phone") renderPhoneLite();
  }
  $("#clock").textContent = clockStr(new Date());
}

/* ---------- compacta: la "actividad" más importante ---------- */
let artKey = null;
/* Fondo de la letra: la carátula muy desenfocada, saturada y oscurecida, pintada una sola vez
   en un lienzo pequeño (barato) y puesta dentro de la silueta de la isla (SVG), así cubre
   también los hombros de arriba y no se ve un corte de color en las esquinas. */
let notchArtTok = 0;
function makeNotchArt(src) {
  const tok = ++notchArtTok;
  const put = (url) => {
    if (tok !== notchArtTok) return;
    const im = $("#notch-art");
    if (im) im.setAttribute("href", url || "");
    island.classList.toggle("has-notch-art", !!url);
  };
  if (!src) { put(""); return; }
  const img = new Image();
  img.onload = () => {
    try {
      /* se desenfoca en un lienzo con 40 px de margen y luego se recorta el centro: el
         desenfoque junto al borde mezcla con transparente y dejaría una franja más clara */
      const big = document.createElement("canvas");
      big.width = 280; big.height = 200;
      const gb = big.getContext("2d");
      gb.filter = "blur(10px) saturate(2.3) brightness(0.5)";
      gb.drawImage(img, -10, -40, 300, 300);
      const c = document.createElement("canvas");
      c.width = 200; c.height = 120;
      c.getContext("2d").drawImage(big, 40, 40, 200, 120, 0, 0, 200, 120);
      put(c.toDataURL("image/jpeg", 0.85));
    } catch { put(""); }
  };
  img.onerror = () => put("");
  img.src = src;
}
function setArt(m) {
  const k = m && m.hasArt ? m.artKey : null;
  if (k === artKey) return;
  artKey = k;
  const url = k ? `url(/api/art?k=${k})` : "";
  tintFrom(k ? `/api/art?k=${k}` : null);
  $("#c-art").style.backgroundImage = url; $("#m-art").style.backgroundImage = url;
  makeNotchArt(k ? `/api/art?k=${k}` : null);
  $("#c-art").classList.toggle("on", !!k); $("#m-art").classList.toggle("has-art", !!k); $("#m-art").textContent = k ? "" : "♪";
}
/* El texto largo no se corta con «…». Los títulos (canciones, vídeos, avisos) pasan en
   carrusel: avanzan siempre hacia la izquierda, salen por un lado y vuelven a entrar por
   el otro sin retroceder. Lo hacen 3 veces y se quedan quietos en el primer fotograma,
   cortados, para poder leerlos sin que sigan moviéndose.
   La letra de las canciones conserva su ida y vuelta de siempre (modo «lyric»).
   El ancho se mide del texto de verdad y se vuelve a medir cuando cambia la burbuja. */
const MARQ_SPEED = 58;      /* px/s: ritmo de lectura, sin carreras */
const MARQ_HOLD = 1200;     /* pausa con el principio a la vista, solo antes de la primera vuelta */
const MARQ_GAP = 40;        /* hueco entre el final del título y su repetición */
const MARQ_LOOPS = 3;

function stopCompactMarquee(el) {
  if (el._anim) { try { el._anim.cancel(); } catch (e) { } el._anim = null; }
  el._marqDone = false;
  el._follow = 0;
  el.classList.remove("marq", "follow", "follow-l");
  const tx = el.querySelector(".c-tx");
  if (tx) {
    tx.style.transform = "";
    tx.querySelectorAll(".c-copy").forEach((cp) => cp.remove());
    const main = tx.querySelector(".c-main");
    if (main) main.style.paddingRight = "";
  }
}

/* Las vueltas de un carrusel en una sola animación. Hay LOOPS+1 copias iguales del título
   (cada una con su hueco) y cada vuelta avanza una copia: la posición se da en % del ancho
   total, así que la costura no depende de ninguna medida (ni de cuándo carga la fuente).
   Todas las vueltas van a la misma velocidad salvo la última, que frena suave hasta el
   primer fotograma: empieza a la misma velocidad (pendiente 1,6 con 1,6 veces la duración)
   y llega con velocidad cero, sin parón brusco. */
function carouselFrames(loops, travel, pre, post) {
  const n = loops + 1, unit = 100 / n, last = 1.6;
  const total = travel * (loops - 1 + last);
  const at = (travel * (loops - 1)) / total;
  const frames = [{ transform: `${pre}0%${post}`, offset: 0, easing: "linear" }];
  if (loops > 1) frames.push({ transform: `${pre}${-unit * (loops - 1)}%${post}`, offset: at, easing: "cubic-bezier(.25,.4,.4,1)" });
  else frames[0].easing = "cubic-bezier(.25,.4,.4,1)";
  frames.push({ transform: `${pre}${-unit * loops}%${post}`, offset: 1 });
  return [frames, { duration: total, iterations: 1, fill: "none" }];
}

/* ancho del título sin el hueco del carrusel */
/* Se mide en píxeles de la propia burbuja (offsetWidth), igual que su ancho (clientWidth):
   getBoundingClientRect ya viene multiplicado por la escala de la isla y, con una escala
   distinta de 1, el texto parecía más corto de lo que es y el final quedaba fuera. */
function compactTextWidth(main) {
  return main.offsetWidth - (parseFloat(main.style.paddingRight) || 0);
}

function fitCompactLine(el) {
  if (!el || open) return;
  const tx = el.querySelector(".c-tx");
  const main = tx && tx.querySelector(".c-main");
  if (!tx || !main || !el.clientWidth) return;
  const bw = Math.round(el.clientWidth);
  const twx = compactTextWidth(main);
  const tw = Math.round(twx);
  if (!tw) return;
  /* misma medida (rAF, ResizeObserver, shape…): no se reinicia el recorrido */
  if (el._bw === bw && el._tw === tw && (el._anim || el._marqDone || el._follow || tw <= bw + 1)) return;
  /* el carrusel solo depende del ancho del título: si la burbuja cambia de tamaño pero el
     título sigue sin caber, la vuelta en marcha continúa sin saltar al principio */
  if (el._tw === tw && !el._lyric && (el._anim || el._marqDone) && tw > bw + 1) { el._bw = bw; return; }
  el._bw = bw; el._tw = tw;
  /* letra sincronizada: solo se actualiza cuánto sobra; la posición la lleva stepCompactLyric
     sin volver a cero, así un cambio de ancho de la burbuja no da un salto */
  if (el._lyric && compactLyrics() && !el._anim) {
    el._follow = Math.max(0, tw - bw);
    el.classList.toggle("follow", el._follow > 0);
    startCompactLyric();
    return;
  }
  stopCompactMarquee(el);
  if (tw <= bw + 1) return;                       /* cabe entero: se queda quieto */
  if (el._lyric) {
    /* con la letra sincronizada, la frase se desliza siguiendo lo que se canta (stepCompactLyric) */
    if (compactLyrics()) { el._follow = tw - bw; el.classList.add("follow"); startCompactLyric(); return; }
    return lyricPingPong(el, tx, tw - bw);
  }
  /* carrusel: dos copias idénticas (título + hueco) y se desplaza exactamente la mitad
     (-50 %). La costura la calcula el navegador con el ancho real del momento, así que no
     hay salto aunque la fuente (Nunito…) termine de cargar o cambie a mitad de vuelta */
  main.style.paddingRight = MARQ_GAP + "px";
  for (let i = 0; i < MARQ_LOOPS; i++) {
    const cp = document.createElement("span");
    cp.className = "c-copy";
    cp.setAttribute("aria-hidden", "true");
    cp.style.paddingRight = MARQ_GAP + "px";
    cp.textContent = main.textContent;
    tx.appendChild(cp);
  }
  const travel = Math.max(1500, Math.round(((twx + MARQ_GAP) / MARQ_SPEED) * 1000));
  el.classList.add("marq");
  const [frames, timing] = carouselFrames(MARQ_LOOPS, travel, "translate3d(", ", 0, 0)");
  const anim = tx.animate(frames, { ...timing, delay: MARQ_HOLD });
  el._anim = anim;
  anim.onfinish = () => {
    if (el._anim !== anim) return;
    /* tercera vuelta terminada: primer fotograma, cortado y quieto */
    el._anim = null;
    stopCompactMarquee(el);
    el._marqDone = true;
  };
}

/* letra de la canción: se desliza lo que sobra, espera con el final a la vista y vuelve */
function lyricPingPong(el, tx, dist) {
  const travel = Math.max(1500, Math.round((dist / MARQ_SPEED) * 1000));
  const holdA = 1000, holdB = 1500, outMs = 210, inMs = 260;
  const total = holdA + travel + holdB + outMs + inMs;
  const at = (ms) => Math.min(0.9995, ms / total);
  const o3 = at(holdA + travel + holdB);
  el._anim = tx.animate([
    { transform: "translate3d(0px, 0px, 0)", opacity: 1, offset: 0 },
    { transform: "translate3d(0px, 0px, 0)", opacity: 1, offset: at(holdA) },
    { transform: `translate3d(${-dist}px, 0px, 0)`, opacity: 1, offset: at(holdA + travel) },
    { transform: `translate3d(${-dist}px, 0px, 0)`, opacity: 1, offset: o3, easing: "ease-in" },
    { transform: `translate3d(${-dist}px, 9px, 0)`, opacity: 0, offset: at(holdA + travel + holdB + outMs) },
    { transform: "translate3d(0px, 9px, 0)", opacity: 0, offset: Math.min(0.9996, o3 + (outMs + 1) / total), easing: "cubic-bezier(.22,.61,.36,1)" },
    { transform: "translate3d(0px, 0px, 0)", opacity: 1, offset: at(holdA + travel + holdB + outMs + inMs) },
    { transform: "translate3d(0px, 0px, 0)", opacity: 1, offset: 1 },
  ], { duration: total, iterations: Infinity, easing: "linear" });
}

/* ---- letra en la burbuja: palabra a palabra y, si no cabe, sigue lo que se canta ---- */
let cmMedia = null, cmMediaAt = 0, cmBase = 0, cmLastOut = null, cmRaf = 0;
/* Reloj de la canción para la burbuja. Cada estado del servidor trae la posición con algo de
   retraso y unas centésimas de error: si se tomara tal cual, el relleno de la letra daría
   saltitos hacia atrás. Mientras sigue la misma canción sonando, el reloj corre por su cuenta
   y solo se corrige poco a poco; nunca va hacia atrás salvo que haya un salto de verdad. */
function compactPos() {
  const m = S.media;
  if (!m) return 0;
  const now = performance.now();
  if (m !== cmMedia) {
    const age = (S.serverTime && m.posAt && m.playing) ? Math.max(0, Math.min(1, S.serverTime - m.posAt)) : 0;
    const fresh = (m.position || 0) + age;
    const same = !!(cmMedia && m.playing && cmMedia.playing && cmMedia.title === m.title && cmMedia.artist === m.artist);
    const pred = cmBase + (now - cmMediaAt) / 1000;
    if (same && Math.abs(fresh - pred) < 0.8) cmBase = pred + (fresh - pred) * 0.15;
    else { cmBase = fresh; cmLastOut = null; }
    cmMediaAt = now;
    cmMedia = m;
  }
  let p = cmBase + (m.playing ? (now - cmMediaAt) / 1000 : 0);
  if (m.playing && cmLastOut !== null && p < cmLastOut && cmLastOut - p < 0.8) p = cmLastOut;
  cmLastOut = p;
  return Math.min(m.duration || 1e9, p);
}
function compactLyrics() {
  const L = S.lyricsData, m = S.media;
  if (!S.lyrics || !L || !L.synced || !L.synced.length || !m || L.loading) return null;
  return L.key === (m.title || "") + "|" + (m.artist || "") ? L.synced : null;
}
function compactLyricAt(rows, pos) { let i = -1; while (i + 1 < rows.length && rows[i + 1][0] <= pos) i++; return i; }
function compactLineText(rows, i) { return i >= 0 ? String(rows[i][1] || "").trim() : ""; }
function compactWords(txt, wt) {
  if (wt && wt.length) return wt.map(([a, b, t]) => `<span class="cw" data-ws="${a}" data-we="${b}" data-len="${t.length}">${esc(t)}</span>`).join(" ");
  return String(txt).split(/(\s+)/).map((tok) => !tok ? "" : (/^\s+$/.test(tok) ? tok : `<span class="cw" data-len="${tok.length}">${esc(tok)}</span>`)).join("");
}
function startCompactLyric() { if (!cmRaf) cmRaf = requestAnimationFrame(stepCompactLyric); }
function stepCompactLyric(now) {
  cmRaf = 0;
  const el = $("#c-text");
  const m = S.media;
  if (open || !el || !el._lyric || !m || !m.playing) return;
  const rows = compactLyrics();
  if (!rows) return;
  const pos = compactPos();
  const i = compactLyricAt(rows, pos);
  if (compactLineText(rows, i) !== el._txt) { renderCompact(); if (!el._lyric) return; startCompactLyric(); return; }
  const main = el.querySelector(".c-line:last-child .c-main");
  const tx = main && main.parentElement;
  if (main && i >= 0) {
    const words = el._words || (el._words = [...main.querySelectorAll(".cw")]);
    if (words.length) {
      const t0 = Number(rows[i][0]) || 0;
      const next = i + 1 < rows.length ? Number(rows[i + 1][0]) : t0 + 4.5;
      const singDur = Math.max(0.45, Math.min(Math.max(0.45, next - t0), Math.max(2.6, words.length * 0.48)));
      let frac = Math.max(0, Math.min(1, (pos - t0) / (singDur * 0.9)));  /* la última palabra se llega a ver encendida */
      const weights = words.map((w) => Math.max(2, Number(w.dataset.len) || 2));
      const total = weights.reduce((a, b) => a + b, 0) || 1;
      if (words[0].dataset.ws !== undefined) {
        /* palabras con su tiempo exacto; el desplazamiento sigue lo que ya está encendido */
        let lit = 0;
        for (let k = 0; k < words.length; k++) {
          const wp = timedWp(words[k], pos);
          words[k].style.setProperty("--wp", wp.toFixed(1) + "%");
          lit += weights[k] * wp / 100;
        }
        /* va un poco por delante para que el final se vea antes de que termine la frase */
        frac = Math.min(1, (lit / total) * 1.1);
      } else {
        let acc = 0;
        for (let k = 0; k < words.length; k++) {
          const a = acc / total; acc += weights[k]; const b = acc / total;
          const wp = frac <= a ? 0 : (frac >= b ? 100 : ((frac - a) / Math.max(1e-4, b - a)) * 100);
          words[k].style.setProperty("--wp", wp.toFixed(1) + "%");
        }
      }
      /* frase larga: empieza a desplazarse cuando lo cantado llega a la mitad de la burbuja
         y termina de mostrar la última palabra (con margen para el difuminado del borde) al
         82 % del tiempo de la frase, así el final se ve entero antes de que cambie */
      if (el._follow > 0 && tx) {
        const tw = el._tw || 0, bw = el._bw || 0, end = el._follow + 22, lead = bw * 0.5;
        const rev = Math.min(1, frac / 0.82);
        const want = Math.max(0, Math.min(end, ((rev * tw - lead) / Math.max(1, tw - lead)) * end));
        el._fx = (el._fx || 0) + (want - (el._fx || 0)) * 0.18;
        if (Math.abs(want - el._fx) < 0.25) el._fx = want;
        tx.style.transform = `translate3d(${(-el._fx).toFixed(1)}px, 0, 0)`;
        el.classList.toggle("follow-l", el._fx > 2);
      }
    }
  }
  cmRaf = requestAnimationFrame(stepCompactLyric);
}

function setCompactText(el, txt, lyric = false) {
  if (!el) return;
  /* mismo texto y sigue montado: no se recoloca nada (un aviso con HTML propio lo habría quitado) */
  if (el._txt === txt && el._lyric === lyric && (!txt || el.querySelector(".c-line"))) return;
  el._txt = txt;
  el._lyric = lyric;
  el._bw = 0; el._tw = 0;
  island.classList.remove("two-line");
  const tok = (el._swapTok = (el._swapTok || 0) + 1);
  const old = el.querySelector(".c-line");
  /* frase nueva: la anterior baja y se desvanece, y la nueva entra desde la izquierda.
     Así el cambio de frase reinicia la posición sin deslizar de vuelta. */
  const build = () => {
    if (tok !== el._swapTok) return;    /* mientras salía llegó otro texto */
    stopCompactMarquee(el);
    el.textContent = "";
    if (!txt) return;
    const line = document.createElement("span");
    line.className = "c-line";
    const tx = document.createElement("span");
    tx.className = "c-tx";
    const main = document.createElement("span");
    main.className = "c-main";
    if (lyric && compactLyrics()) {
      const rows = compactLyrics(), i = compactLyricAt(rows, compactPos());
      main.innerHTML = compactWords(txt, compactLineText(rows, i) === txt ? wordTimes(S.lyricsData, i) : null);
    } else main.textContent = txt;
    el._words = null; el._fx = 0;
    tx.appendChild(main);
    line.appendChild(tx);
    el.appendChild(line);
    /* la letra sube como en un karaoke: la frase nueva entra desde abajo */
    line.animate(lyric ? [{ opacity: 0, transform: "translateY(10px)", filter: "blur(2px)" }, { opacity: 1, transform: "translateY(0px)", filter: "blur(0px)" }]
      : [{ opacity: 0, transform: "translateX(-14px)" }, { opacity: 1, transform: "translateX(0px)" }],
      { duration: lyric ? 300 : 260, easing: "cubic-bezier(.22,.61,.36,1)" });
    if (lyric) startCompactLyric();
    /* ResizeObserver ya vuelve a medir cuando termina de cambiar el ancho; no hace falta
       un temporizador que fuerce otro layout 450 ms después. */
    requestAnimationFrame(() => requestAnimationFrame(() => fitCompactLine(el)));
  };
  if (old && txt) {
    const followX = el._follow ? (old.querySelector(".c-tx") || {}).style?.transform : "";
    stopCompactMarquee(el);
    if (followX) old.querySelector(".c-tx").style.transform = followX;
    const wasLyric = old.querySelector(".cw") && lyric;
    const oldTx = old.querySelector(".c-tx"), keepX = oldTx ? oldTx.style.transform : "";
    if (oldTx && keepX) oldTx.style.transform = keepX;   /* sale desde donde estaba, sin volver al principio */
    old.animate(wasLyric ? [{ opacity: 1, transform: "translateY(0px)", filter: "blur(0px)" }, { opacity: 0, transform: "translateY(-10px)", filter: "blur(2px)" }]
      : [{ opacity: 1, transform: "translateY(0px)" }, { opacity: 0, transform: "translateY(9px)" }],
      { duration: wasLyric ? 160 : 170, easing: "ease-in", fill: "forwards" });
    /* con temporizador, no con onfinish: si la ventana está oculta el reloj de animaciones
       se congela y el texto nuevo no llegaría a montarse */
    clearTimeout(el._swapT);
    el._swapT = setTimeout(build, wasLyric ? 160 : 170);
    return;
  }
  build();
}

function renderCompact() {
  if (open) return;
  const m = S.media, a = S.audio || {}, timers = S.timers || [], obsSt = S.obs || {};
  const fgExe = (S.fgExe || "").toLowerCase();
  const rule = (S.appRules || []).find((r) => r.exe && fgExe.includes(r.exe.toLowerCase()));
  const eq = $("#eq"), icon = $("#c-icon"), text = $("#c-text"), badge = $("#c-badge");
  let mode = "", txt = "", bdg = "", bcls = "", isLyricLine = false;
  icon.className = "c-icon"; eq.className = "eq";
  setArt(m);
  const ni = $("#c-nicon");
  ni.classList.remove("on", "img-only");
  ni.innerHTML = "";
  ni.style.backgroundImage = "";
  const acts = S.activities || [];
  const activeActs = acts.filter((x) => !x.done);
  const waitingAgent = acts.find((x) => x.kind === "agent" && x.waiting);
  if (toast && toast.until > Date.now()) {
    mode = "toast";
    const br = appBrand(toast.app || (toast.title ? "Aviso" : "Nega"), toast.aumid || "", toast.icon || "");
    island.style.setProperty("--toast-col", br.col);
    island.style.setProperty("--toast-col2", br.col2 || br.col);
    applyBadgeEl(ni, br);
    ni.classList.add("on");
    if (toast.title) {
      txt = null;
      text.innerHTML = `<b>${esc(toast.title)}</b><span>${esc(toast.body || "")}</span>`;
    } else txt = toast.text;
    const pk = toast.key || `${toast.title || toast.text}`;
    if (pk !== lastToastPopKey) {
      lastToastPopKey = pk;
      island.classList.remove("toast-pop");
      void island.offsetWidth;
      island.classList.add("toast-pop");
    }
  } else {
    lastToastPopKey = null;
    island.classList.remove("toast-pop");
  }
  if (mode === "toast") {
    // ya pintado arriba
  }
  else if (S.nightlightWarnActive) { mode = "wide"; txt = `⚠ Luz nocturna en ${S.nightlightWarnActive}`; icon.classList.add("red"); bdg = "COLOR"; bcls = "amber"; }
  else if (obsSt.connected && (obsSt.recording || obsSt.streaming)) {
    mode = "wide";
    txt = obsSt.recording ? `REC${obsSt.paused ? " (pausa)" : ""} · ${obsSt.scene || "OBS"}` : `EN VIVO · ${obsSt.scene || "OBS"}`;
    bdg = obsSt.recording ? (obsSt.recTime || "") : (obsSt.streamTime || ""); bcls = "red"; icon.classList.add("red");
  }
  else if (waitingAgent) {
    mode = "live"; txt = null; icon.classList.add("ok");
    $("#c-art").classList.remove("on");
    text.innerHTML = `<b>${esc(waitingAgent.app)}</b><span>${esc(waitingAgent.status)}</span>`;
    bdg = "ESPERA"; bcls = "amber";
  }
  else if (a.micMuted) { mode = "wide"; txt = "Micrófono silenciado"; icon.classList.add("red"); bdg = S.callTimer !== false ? fmt(Date.now() / 1000 - (a.micSince || Date.now() / 1000)) : ""; bcls = "red"; }
  else if (activeActs.length) {
    const ac = activeActs[0];
    mode = "live"; txt = null; icon.classList.add("hide");
    // la carátula de la música no debe salir junto al icono de la actividad (se veían dos iconos)
    $("#c-art").classList.remove("on");
    text.innerHTML = `<b>${esc(ac.title)}</b><span>${esc(ac.status)}</span>`;
    bdg = fmt(Date.now() / 1000 - ac.since);
    if (ac.icon) { ni.style.backgroundImage = `url('${String("/api/appicon?p=" + encodeURIComponent(ac.icon)).replace(/'/g, "%27")}')`; ni.classList.add("on"); }
    else if (ac.kind === "download" || ac.kind === "export") { ni.style.backgroundImage = ""; ni.classList.remove("on"); icon.classList.remove("hide"); icon.classList.add("ok"); }
  }
  else if (S.ringing) { mode = "wide"; txt = "⏰ ¡Tiempo! · clic para silenciar"; icon.classList.add("red"); bdg = "FIN"; bcls = "amber"; }
  else if (timers.length) { mode = "wide"; txt = "⏰ " + timers[0].text; bdg = fmt(timers[0].at - Date.now() / 1000); bcls = "amber"; icon.classList.add("hide"); }
  else if (m && m.title && S.liveMusic !== false) {
    mode = S.closedTitle ? "wide" : "wide-sm"; icon.classList.add(m.hasArt ? "hide" : "ok");
    /* un aviso o una actividad (descarga, agente…) quita la carátula de la burbuja; al volver
       la música hay que ponerla otra vez, porque setArt no repite si la canción es la misma */
    $("#c-art").classList.toggle("on", !!(m.hasArt && artKey));
    /* la frase se calcula aquí con la letra y el tiempo de la canción: cambia en su momento
       exacto, no cuando llega el siguiente estado del servidor */
    const rows = compactLyrics();
    const line = rows ? compactLineText(rows, compactLyricAt(rows, compactPos())) : S.line;
    isLyricLine = !!(S.closedTitle && line && m.playing);
    txt = S.closedTitle ? (isLyricLine ? line : m.title + (m.artist ? " · " + m.artist : "")) : "";
    eq.classList.add("on"); if (S.visualizer === "pixeles") eq.classList.add("px"); if (!m.playing) eq.classList.add("paused");
  }
  else if (S.hudStripOn || (rule && rule.mode === "hud")) {
    const st = S.stats || {};
    mode = "hud-mode"; icon.classList.add("hide");
    if (S.hudBars) {
      txt = null;
      const bar = (lbl, pct) => `<span class="hud-b"><span>${lbl}</span><i><em style="width:${Math.min(100, Math.round(pct || 0))}%"></em></i><b>${Math.round(pct || 0)}%</b></span>`;
      text.innerHTML = `<span class="hud-bars">${S.hudCpu !== false ? bar("CPU", st.cpu) : ""}${(S.hudGpu !== false && st.gpu !== undefined) ? bar("GPU", st.gpu) : ""}${S.hudRam !== false ? bar("RAM", st.ram) : ""}</span>`;
    } else {
      const parts = [];
      if (S.hudCpu !== false) parts.push(`CPU ${Math.round(st.cpu || 0)}%`);
      if (S.hudGpu !== false && st.gpu !== undefined) parts.push(`GPU ${Math.round(st.gpu)}%`);
      if (S.hudRam !== false) parts.push(`RAM ${Math.round(st.ram || 0)}%`);
      if (S.hudNet) {
        const sp = (st.netDown || 0);
        parts.push(S.netUnit === "Mbps" ? `↓${(sp * 8 / 1e6).toFixed(1)}Mb` : `↓${(sp / 1048576).toFixed(1)}MB`);
      }
      if (S.hudUp) {
        const up = (st.netUp || 0);
        parts.push(S.netUnit === "Mbps" ? `↑${(up * 8 / 1e6).toFixed(1)}Mb` : `↑${(up / 1048576).toFixed(1)}MB`);
      }
      if (S.hudClock) parts.push(clockStr(new Date()));
      txt = parts.length ? parts.join(" · ") : `CPU ${Math.round(st.cpu || 0)}% · RAM ${Math.round(st.ram || 0)}%`;
    }
  } else {
    const d = new Date();
    const idle = S.idleShow || "time_only";
    icon.classList.add("hide");
    if (idle === "none") { txt = ""; }
    else if (idle === "time_only") { txt = clockStr(d); }
    else if (idle === "time_weather") {
      const cur = weather && weather.d && weather.d.current;
      const wIc = cur ? WMO(cur.weather_code)[0] + " " + fmtTemp(cur.temperature_2m) : "·";
      txt = `${clockStr(d)}  ${wIc}`; mode = "idle-md";
    }
    else if (idle === "date") { txt = d.toLocaleDateString("es", { weekday: "short", day: "numeric" }); mode = "idle-md"; }
    else if (idle === "cpu") { const st = S.stats || {}; txt = `CPU ${Math.round(st.cpu || 0)}% · RAM ${Math.round(st.ram || 0)}%`; mode = "idle-lg"; }
    else { txt = `${clockStr(d)} · ${d.toLocaleDateString("es", { weekday: "short", day: "numeric" })}`; mode = "idle-md"; }
    if (!txt && S.hudCpu) { const st = S.stats || {}; txt = `CPU ${Math.round(st.cpu || 0)}%`; mode = "idle-md"; }
  }
  const prev = island.className;
  island.classList.toggle("idle", mode === "" || mode === "idle-md" || mode === "idle-lg");
  island.classList.toggle("idle-md", mode === "idle-md");
  island.classList.toggle("idle-lg", mode === "idle-lg");
  island.classList.toggle("hud-mode", mode === "hud-mode");
  island.classList.toggle("wide-sm", mode === "wide-sm");
  island.classList.toggle("wide", mode === "wide");
  island.classList.toggle("live", mode === "live");
  island.classList.toggle("toast", mode === "toast");
  island.classList.toggle("has-music-wash", !!(m && m.title && S.liveMusic !== false && S.musicTint !== false && (mode === "wide" || mode === "wide-sm")));
  if (txt !== null) setCompactText(text, txt, isLyricLine);
  if (isLyricLine && compactLyrics()) startCompactLyric();
  badge.textContent = bdg; badge.className = "c-badge " + bcls;
  if (island.className !== prev) { shape(true); wakeNotch(680); }
  if (mode === "toast" && !open) {
    requestAnimationFrame(() => {
      if (!open && island.classList.contains("toast")) {
        lastNotchKey = "";
        drawNotchSvg();
        shape(true);
      }
    });
  }
}

/* ---------- música ---------- */
let seeking = false, mediaAt = 0, lastMedia = null, lyr = null, lyrKey = null, mediaLockUntil = 0;
function renderMusic() {
  const m = S.media;
  const has = m && m.title;
  $(".music").style.display = has ? "grid" : "none";
  $(".m-seek").style.display = has ? "block" : "none";
  $(".m-bottom").style.display = has ? "grid" : "none";
  $("#m-empty").style.display = has ? "none" : "flex";
  $('section[data-pane="music"]').classList.toggle("has-media", !!has);
  island.classList.toggle("has-media-now", !!has);
  island.classList.toggle("music-tab", tab === "music");
  island.classList.toggle("music-open", !!has && open && tab === "music");
  if (!has) return;
  if (Date.now() < mediaLockUntil && lastMedia && lastMedia.title === m.title) {
    m.playing = lastMedia.playing;
    m.position = curPos();
    mediaAt = performance.now();
  } else {
    const age = (S.serverTime && m.posAt && m.playing) ? Math.max(0, Math.min(1.0, S.serverTime - m.posAt)) : 0;
    m.position = Math.min(m.duration || 99999, (m.position || 0) + age);
    mediaAt = performance.now();
  }
  lastMedia = m;
  setArt(m);
  $("#m-title").textContent = m.title; $("#m-artist").textContent = m.artist || m.album || "";
  $("#m-app").textContent = m.app ? "en " + m.app : "";
  $("#m-play").innerHTML = m.playing ? ICON.pause : ICON.play;
  const bi = $("#m-badge-img"), bs = $("#m-badge-svg");
  if (bi && bs) {
    const appLow = (m.app || "").toLowerCase();
    if (m.exe) {
      bi.src = `/api/appicon?p=${encodeURIComponent(m.exe)}`;
      bi.style.display = "block"; bs.style.display = "none";
      bi.onerror = () => {
        bi.style.display = "none"; bs.style.display = "block";
        if (appLow.includes("spotify")) {
          bs.style.color = "#1db954";
          bs.innerHTML = '<circle cx="12" cy="12" r="10" class="fill"/><path d="M7.5 9.5c3-.9 6.5-.6 9 .8M8.2 12.6c2.5-.7 5.3-.5 7.3.6M8.9 15.5c2-.5 4-.3 5.7.5" stroke="#0b0b0c" stroke-width="1.8" fill="none"/>';
        } else {
          bs.style.color = "var(--tint)";
          bs.innerHTML = '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>';
        }
      };
    } else if (appLow.includes("spotify")) {
      bi.style.display = "none"; bs.style.display = "block";
      bs.style.color = "#1db954";
      bs.innerHTML = '<circle cx="12" cy="12" r="10" class="fill"/><path d="M7.5 9.5c3-.9 6.5-.6 9 .8M8.2 12.6c2.5-.7 5.3-.5 7.3.6M8.9 15.5c2-.5 4-.3 5.7.5" stroke="#0b0b0c" stroke-width="1.8" fill="none"/>';
    } else {
      bi.style.display = "none"; bs.style.display = "block";
      bs.style.color = "var(--tint)";
      bs.innerHTML = '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>';
    }
  }
  const st = S.progressStyle || "pixeles";
  bar.classList.toggle("dots", st === "pixeles");
  const a = S.audio || {}, appAu = a.appAudio || null;
  const mVol = (appAu && appAu.volume !== undefined) ? appAu.volume : a.volume;
  if ($(".m-volwrap")) $(".m-volwrap").title = (appAu && appAu.name) ? `Volumen de ${appAu.name}` : "Volumen de la app";
  if (mVol !== undefined && Date.now() >= appVolLockUntil && document.activeElement !== $("#m-vol")) {
    $("#m-vol").value = mVol; paintVol($("#m-vol"));
  }
  const lkey = m ? (m.title || "") + "|" + (m.artist || "") : null;
  if (S.lyrics && lkey && S.lyricsData && S.lyricsData.key === lkey && !S.lyricsData.loading) {
    if (lyr !== S.lyricsData) lastLyrIdx = -99;
    lyrKey = lkey; lyrLoadingKey = null; lyr = S.lyricsData;
  }
  tickBar();
  wakeWave();
  if (S.lyrics) loadLyrics(); else renderLyrics();
}
function curPos() { const m = lastMedia; if (!m) return 0; return Math.min(m.duration || 0, m.position + (m.playing ? (performance.now() - mediaAt) / 1000 : 0)); }
function tickBar() {
  const m = lastMedia; if (!m || seeking) return;
  const p = m.duration ? curPos() / m.duration : 0;
  bar.style.setProperty("--p", p * 100 + "%");
  $("#m-pos").textContent = fmt(curPos()); $("#m-dur").textContent = "-" + fmt((m.duration || 0) - curPos());
  renderLyrics();
}
setInterval(() => { if (open && tab === "music" && lastMedia && lastMedia.playing) tickBar(); }, 300);
const bar = $("#m-bar");
function seekAt(e) { const r = bar.getBoundingClientRect(); const p = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)); bar.style.setProperty("--p", p * 100 + "%"); return p; }
/* onda animada mientras suena (bajo demanda: 0% GPU/CPU cuando no se ve o es estática) */
let wavePhase = 0, waveRaf = 0;
function wakeWave() { if (!waveRaf && open && tab === "music" && lastMedia) waveRaf = requestAnimationFrame(drawWave); }
function drawWave() {
  waveRaf = 0;
  if (!open || tab !== "music" || !lastMedia) return;
  const w = bar.getBoundingClientRect().width * (parseFloat(bar.style.getPropertyValue("--p")) || 0) / 100;
  const st = S.progressStyle || "pixeles";
  if (w < 2 || st === "pixeles") {
    $("#m-wave").setAttribute("d", "");
    return;
  }
  const svg = $(".wave", bar); svg.setAttribute("viewBox", `0 0 ${w} 12`);
  if (st === "simple") {
    $("#m-wave").setAttribute("d", `M0 6 L${w.toFixed(1)} 6`);
    return;
  }
  if (st === "cometa") {
    $("#m-wave").setAttribute("d", `M0 6 L${Math.max(0, w - 8).toFixed(1)} 6 M${Math.max(0, w - 8).toFixed(1)} 4 L${w.toFixed(1)} 6 L${Math.max(0, w - 8).toFixed(1)} 8`);
    return;
  }
  if (st === "barras") {
    if (lastMedia.playing) wavePhase += 0.14;
    let d = "";
    for (let x = 2; x < w; x += 5) {
      const h = lastMedia.playing ? 2 + Math.abs(Math.sin(x * 0.18 + wavePhase)) * 4 : 2.5;
      d += `M${x} ${(6 - h).toFixed(1)} L${x} ${(6 + h).toFixed(1)} `;
    }
    $("#m-wave").setAttribute("d", d);
    if (lastMedia.playing) waveRaf = requestAnimationFrame(drawWave);
    return;
  }
  if (st === "corazones") {
    let d = "";
    for (let x = 5; x + 4 < w; x += 14) {
      d += `M${x} 9 C${x - 4} 6.5 ${x - 4} 2.5 ${x} 4.5 C${x + 4} 2.5 ${x + 4} 6.5 ${x} 9 `;
    }
    $("#m-wave").setAttribute("d", d || `M0 6 L${w.toFixed(1)} 6`);
    return;
  }
  if (lastMedia.playing) wavePhase += 0.12;
  const amp = lastMedia.playing ? 3.2 : 0.4;
  let d = "";
  for (let x = 0; x <= w; x += 2) d += (x ? "L" : "M") + x.toFixed(1) + " " + (6 + Math.sin(x / 6 + wavePhase) * amp).toFixed(2);
  $("#m-wave").setAttribute("d", d);
  if (lastMedia.playing) waveRaf = requestAnimationFrame(drawWave);
}
/* color dominante de la carátula (incluye portadas blanco/negro o neutras sin forzar naranja) */
let tintRgb = null;
function setTintColor(rgb) {
  tintRgb = rgb;
  if (rgb) {
    island.style.setProperty("--tint", `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`);
    island.style.setProperty("--tint-fg", isBrightRgb(rgb) ? "#090b0e" : "#f5f6f7");
  } else {
    const acc = S.accent || "#eef3f8";
    island.style.setProperty("--tint", acc);
    island.style.setProperty("--tint-fg", isBrightRgb(hexToRgb(acc)) ? "#090b0e" : "#f5f6f7");
  }
  lastNotchKey = ""; wakeNotch(20);
}
function tintFrom(url) {
  if (!url || S.musicTint === false) { setTintColor(null); return; }
  const img = new Image(); img.crossOrigin = "anonymous";
  img.onload = () => {
    try {
      const c = document.createElement("canvas"); c.width = c.height = 24; const x = c.getContext("2d");
      x.drawImage(img, 0, 0, 24, 24); const d = x.getImageData(0, 0, 24, 24).data;
      const buckets = new Map();
      let chromCount = 0, pixCount = 0, lumaSum = 0;
      for (let py = 2; py < 22; py++) {
        for (let px = 2; px < 22; px++) {
          const i = (py * 24 + px) * 4;
          if (d[i + 3] < 128) continue;
          const r = d[i], g = d[i + 1], b = d[i + 2], mx = Math.max(r, g, b), mn = Math.min(r, g, b);
          const sat = mx ? (mx - mn) / mx : 0;
          pixCount++;
          lumaSum += r * 0.299 + g * 0.587 + b * 0.114;
          if (mx < 32 || sat < 0.14) continue;
          chromCount++;
          const key = `${r >> 5},${g >> 5},${b >> 5}`;
          const cur = buckets.get(key) || { w: 0, r: 0, g: 0, b: 0 };
          const wt = Math.pow(sat, 1.35) * (mx / 255);
          cur.w += wt; cur.r += r * wt; cur.g += g * wt; cur.b += b * wt;
          buckets.set(key, cur);
        }
      }
      let best = null;
      for (const cur of buckets.values()) if (!best || cur.w > best.w) best = cur;
      if (best && best.w > 0.45 && (chromCount / Math.max(1, pixCount)) >= 0.04) {
        let r = best.r / best.w, g = best.g / best.w, b = best.b / best.w;
        const k = Math.min(2.2, 205 / Math.max(r, g, b, 1));
        [r, g, b] = [r, g, b].map((v) => Math.min(255, Math.round(v * Math.max(1, k))));
        setTintColor([r, g, b]);
      } else {
        const avgL = lumaSum / Math.max(1, pixCount);
        const neutral = avgL >= 145 ? [224, 228, 235] : (avgL >= 80 ? [170, 176, 186] : [136, 142, 152]);
        setTintColor(neutral);
      }
    } catch { setTintColor(null); }
  };
  img.src = url;
}
async function seekToPos(pos) {
  if (!lastMedia || !lastMedia.duration) return;
  const clamped = Math.max(0, Math.min(lastMedia.duration, pos));
  lastMedia.position = clamped; mediaAt = performance.now(); mediaLockUntil = Date.now() + 2200;
  tickBar();
  await act({ a: "media", v: "seek", pos: clamped });
  clearTimeout(seekToPos.t);
  seekToPos.t = setTimeout(poll1, 180);
}
bar.addEventListener("mousedown", (e) => {
  if (!lastMedia || !lastMedia.duration) return;
  e.stopPropagation();
  seeking = true; seekAt(e);
  const mv = (ev) => seekAt(ev);
  const up = async (ev) => {
    removeEventListener("mousemove", mv); removeEventListener("mouseup", up);
    const p = seekAt(ev); seeking = false;
    await seekToPos(p * lastMedia.duration);
  };
  addEventListener("mousemove", mv); addEventListener("mouseup", up);
});
$$("[data-media]").forEach((b) => (b.onclick = async (e) => {
  e.stopPropagation();
  const v = b.dataset.media;
  if (v === "toggle" && lastMedia) {
    lastMedia.position = curPos();
    lastMedia.playing = !lastMedia.playing;
    mediaAt = performance.now();
    mediaLockUntil = Date.now() + 900;
    $("#m-play").innerHTML = lastMedia.playing ? ICON.pause : ICON.play;
  }
  const r = await act({ a: "media", v });
  try {
    const res = await r.json();
    if (res && res.media) { S.media = res.media; renderMusic(); }
  } catch {}
  setTimeout(poll1, 160);
  if (v === "prev" || v === "next") {
    setTimeout(poll1, 420);
    setTimeout(poll1, 850);
  }
}));
async function poll1() { try { S = await api(stateUrl(true)).then((r) => r.json()); aplicar(); signalData(); } catch {} }
let appVolLockUntil = 0;
function paintVol(el) { el.style.setProperty("--p", el.value + "%"); }
function volInput(el) {
  paintVol(el);
  appVolLockUntil = Date.now() + 1200;
  const v = +el.value;
  clearTimeout(volInput.t);
  volInput.t = setTimeout(() => act({
    a: "mediavol",
    v,
    app: (lastMedia && lastMedia.app) || "",
    exe: (lastMedia && lastMedia.exe) || "",
  }), 45);
}
$("#m-vol").addEventListener("input", (e) => volInput(e.target));
$("#m-vol").addEventListener("wheel", (e) => {
  e.preventDefault();
  const el = $("#m-vol"), step = (e.deltaY < 0 ? 4 : -4) * (S.invertScroll ? -1 : 1);
  el.value = Math.max(0, Math.min(100, (+el.value || 0) + step));
  volInput(el);
}, { passive: false });
let lyrLoadingKey = null;
async function loadLyrics() {
  const m = S.media; const key = m ? (m.title || "") + "|" + (m.artist || "") : null;
  if (!key) return;
  if (key === lyrKey && lyr && !lyr.loading) return;
  if (lyrLoadingKey === key) return;
  lyrKey = key; lyrLoadingKey = key;
  if (!lyr || lyr.key !== key) { lyr = null; renderLyrics(); }
  const tryLoad = async (n) => {
    try {
      const d = await api("/api/lyrics").then((r) => r.json());
      if (d && d.key === key && !d.loading) {
        lyr = d; lyrLoadingKey = null; renderLyrics(); return;
      }
    } catch {}
    if (n > 0 && lyrKey === key) setTimeout(() => tryLoad(n - 1), n > 6 ? 350 : 800);
    else if (lyrLoadingKey === key) lyrLoadingKey = null;
  };
  tryLoad(10);
}
let lastLyrIdx = -99, lastLyrCurIdx = -99, lastLyrRenderKey = "", lyricsRaf = 0;
let lyrOffset = 0, lyrPlainOffset = 0, lyrManualUntil = 0, lastLyrTrackKey = "";
function stopLyricsSweep() { if (lyricsRaf) { cancelAnimationFrame(lyricsRaf); lyricsRaf = 0; } }
function resetLyricsScroll() { lyrOffset = 0; lyrPlainOffset = 0; lyrManualUntil = 0; }
const LYR_OPEN_H = 336;   /* isla abierta con letra: sitio para 4-5 frases */
function renderKaraokeTokens(rawText) {
  return String(rawText || "♪").split(/(\s+)/).map((tok) => {
    if (!tok) return "";
    if (/^\s+$/.test(tok)) return tok;
    return `<span class="w" data-len="${tok.length}">${esc(tok)}</span>`;
  }).join("");
}
/* Una frase de la letra sincronizada. Lo que va entre paréntesis son los coros (voces de
   fondo): van en una línea más pequeña debajo de la voz principal. El orden de relleno es el
   del texto original, así un coro del final se ilumina al final de la frase. */
/* Letras «Word Synced» de LRCLIB: cada palabra trae su momento exacto. Devuelve
   [[inicio, fin, palabra], ...] de la frase idx, o null si esa letra no lo trae. Una palabra
   alargada se rellena como mucho en 1,6 s, igual que se canta. */
function wordTimes(L, idx) {
  const ws = L && L.words && L.words[idx];
  if (!ws || !ws.length) return null;
  const lineEnd = (L.ends && L.ends[idx]) || (ws[ws.length - 1][0] + 1);
  return ws.map((w, j) => {
    const a = Number(w[0]) || 0;
    const nx = j + 1 < ws.length ? Number(ws[j + 1][0]) : lineEnd;
    return [a, a + Math.max(0.12, Math.min(1.6, nx - a)), String(w[1] || "").trim()];
  }).filter((w) => w[2]);
}
/* relleno de una palabra con tiempos propios */
const timedWp = (w, pos) => {
  const a = +w.dataset.ws, b = +w.dataset.we;
  return pos <= a ? 0 : (pos >= b ? 100 : ((pos - a) / Math.max(0.05, b - a)) * 100);
};
function renderTimedRow(wt) {
  const main = [], back = [];
  let bg = false;
  wt.forEach(([a, b, tok], k) => {
    let t = tok;
    if (t.startsWith("(")) { bg = true; t = t.slice(1); }
    const closes = t.endsWith(")");
    if (closes) t = t.slice(0, -1);
    if (t) (bg ? back : main).push(`<span class="w" data-k="${k}" data-ws="${a}" data-we="${b}" data-len="${t.length}">${esc(t)}</span>`);
    if (closes) bg = false;
  });
  if (!main.length) return back.join(" ");
  return main.join(" ") + (back.length ? `<span class="lbg">${back.join(" ")}</span>` : "");
}
function renderLyricRow(raw, wt) {
  if (wt && wt.length) return renderTimedRow(wt);
  const segs = [], re = /\(([^()]*)\)/g;
  let last = 0, mt;
  while ((mt = re.exec(raw))) {
    if (mt.index > last) segs.push({ t: raw.slice(last, mt.index), bg: false });
    if (mt[1].trim()) segs.push({ t: mt[1], bg: true });
    last = re.lastIndex;
  }
  if (last < raw.length) segs.push({ t: raw.slice(last), bg: false });
  if (!segs.some((g) => !g.bg && g.t.trim())) segs.forEach((g) => { g.bg = false; });  /* todo coro: va como principal */
  let k = 0;
  const main = [], back = [];
  for (const g of segs) {
    for (const tok of g.t.split(/\s+/)) {
      if (!tok) continue;
      (g.bg ? back : main).push(`<span class="w" data-k="${k++}" data-len="${tok.length}">${esc(tok)}</span>`);
    }
  }
  return main.join(" ") + (back.length ? `<span class="lbg">${back.join(" ")}</span>` : "");
}
function updateLyricsKaraoke(pos) {
  if (!lyr || !lyr.synced || !lyr.synced.length || lyrOffset !== 0) return;
  const row = $("#m-lyrics .l.cur[data-t]:not(.browse)");
  if (!row) return;
  const curIdx = lastLyrCurIdx;
  /* pausa (frase vacía o intro): los tres puntos se van llenando hasta la siguiente frase */
  if (row.classList.contains("gap")) {
    const g0 = curIdx < 0 ? 0 : (Number(lyr.synced[curIdx][0]) || 0);
    const g1 = Number((lyr.synced[curIdx + 1] || [g0 + 4])[0]) || (g0 + 4);
    row.style.setProperty("--gp", Math.max(0, Math.min(1, (pos - g0) / Math.max(0.5, g1 - g0))).toFixed(3));
    row.classList.toggle("ending", g1 - pos < 0.35);
    return;
  }
  const words = row._words || (row._words = [...row.querySelectorAll(".w")].sort((a, b) => (+a.dataset.k || 0) - (+b.dataset.k || 0)));
  if (!words.length) return;
  if (curIdx < 0 || curIdx >= lyr.synced.length) return;
  if (words[0].dataset.ws !== undefined) {
    for (const w of words) {
      const wp = timedWp(w, pos);
      w.style.setProperty("--wp", wp.toFixed(1) + "%");
      w.classList.toggle("sung", wp >= 100);
      w.classList.toggle("singing", wp > 0 && wp < 100);
    }
    return;
  }
  const t0 = Number(lyr.synced[curIdx][0]) || 0;
  const rawNext = (curIdx + 1 < lyr.synced.length) ? Number(lyr.synced[curIdx + 1][0]) : (t0 + 4.5);
  const gap = Math.max(0.45, rawNext - t0);
  const singDur = Math.max(0.45, Math.min(gap, Math.max(2.6, words.length * 0.48)));
  const frac = Math.max(0, Math.min(1, (pos - t0) / singDur));
  const weights = words.map((w) => Math.max(2, Number(w.dataset.len) || 2));
  const totalW = weights.reduce((a, b) => a + b, 0) || 1;
  let acc = 0;
  for (let i = 0; i < words.length; i++) {
    const start = acc / totalW;
    acc += weights[i];
    const end = acc / totalW;
    const wp = frac <= start ? 0 : (frac >= end ? 100 : ((frac - start) / Math.max(1e-4, end - start)) * 100);
    words[i].style.setProperty("--wp", wp.toFixed(1) + "%");
    words[i].classList.toggle("sung", wp >= 100);
    words[i].classList.toggle("singing", wp > 0 && wp < 100);
  }
}
function stepLyricsSweep() {
  lyricsRaf = 0;
  if (!open || tab !== "music" || !S.lyrics || !lyr || !lyr.synced || !lyr.synced.length) return;
  if (lyrOffset !== 0 && Date.now() > lyrManualUntil) { lyrOffset = 0; renderLyrics(true); }
  const pos = curPos();
  let i = -1;
  while (i + 1 < lyr.synced.length && lyr.synced[i + 1][0] <= pos) i++;
  if (i !== lastLyrCurIdx) renderLyrics();
  else updateLyricsKaraoke(pos);
  if (lastMedia && lastMedia.playing) lyricsRaf = requestAnimationFrame(stepLyricsSweep);
}
/* la frase activa se queda a un tercio del alto: se ve lo que viene y algo de lo anterior */
function placeLyricsTrack(el, active) {
  const rows = el._rows;
  if (!rows || !rows.length) return;
  const stage = el.clientHeight || 180;
  /* la frase activa arriba del todo, como en Spicy Lyrics: debajo se ve lo que viene */
  const y = Math.round(active ? Math.max(0, active.offsetTop - Math.min(22, stage * 0.08)) : 0);
  const ai = active ? rows.indexOf(active) : 0;
  /* cada línea se mueve por su cuenta: las que van detrás del salto salen un poco más tarde */
  const fwd = ai >= (el._lastAi ?? ai);
  el._lastAi = ai;
  const moved = y !== el._lastY;
  el._lastY = y;
  for (let k = 0; k < rows.length; k++) {
    const r = rows[k];
    const behind = fwd ? k - ai : ai - k;
    r.style.setProperty("--dl", moved && behind > 0 ? String(Math.min(6, behind) * 45) : "0");
    r.style.setProperty("--ty", -y + "px");
  }
}
/* ¿se ha cantado ya la última frase? (deja unos segundos para que termine de oírse) */
function lyricsOver(L, pos) {
  if (!L || !L.synced || !L.synced.length) return false;
  if (L._endT === undefined) {
    let k = L.synced.length - 1;
    while (k >= 0 && !/[^\s♪]/.test(String(L.synced[k][1] || ""))) k--;
    if (k < 0) L._endT = Infinity;
    else {
      const words = String(L.synced[k][1]).trim().split(/\s+/).length;
      const end = L.ends && L.ends[k];
      L._endT = (end ? Number(end) : Number(L.synced[k][0]) + Math.min(7, Math.max(3, words * 0.55))) + 1.5;
    }
  }
  return pos > L._endT;
}
function renderLyrics(force = false) {
  const el = $("#m-lyrics"), box = $(".music");
  /* renderLyrics se llama muchas veces por segundo (tickBar), pero el HTML casi nunca cambia:
     repintarlo reiniciaba la animación de entrada y las letras parpadeaban sin parar. */
  const paint = (html) => {
    if (el._html === html) return false;
    el._html = html;
    el.innerHTML = html;
    return true;
  };
  const lb = $("#m-lyr-btn");
  if (lb) lb.classList.toggle("on", !!S.lyrics);
  const curKey = (lyr && lyr.key) || "";
  if (curKey !== lastLyrTrackKey) {
    lastLyrTrackKey = curKey;
    resetLyricsScroll();
  }
  if (lyrOffset !== 0 && Date.now() > lyrManualUntil) lyrOffset = 0;
  let synced = !!(S.lyrics && lyr && lyr.synced && lyr.synced.length);
  /* la letra ya terminó (solo queda música hasta el final): la isla vuelve a su tamaño de
     reproductor sin letra; si se rebobina, la letra vuelve */
  const over = synced && lyricsOver(lyr, curPos());
  if (over) synced = false;
  const plainLines = (!synced && S.lyrics && lyr && lyr.plain) ? String(lyr.plain).split(/\r?\n/).map((x) => x.trim()).filter(Boolean) : [];
  const waiting = !!(S.lyrics && S.media && S.media.title && !lyr);
  const inst = !!(S.lyrics && S.media && S.media.title && lyr && lyr.instrumental && !synced && !plainLines.length);
  const noLyr = !!(S.lyrics && S.media && S.media.title && lyr && (lyr.none || (!synced && !plainLines.length && !inst)));
  const has = !over && (synced || plainLines.length > 0 || waiting || inst || noLyr);
  el.classList.toggle("on", has);
  if (box) {
    /* el cambio de disposición se funde para que no salte de golpe mientras la isla cambia de alto */
    if (box.classList.contains("has-lyrics") !== has && open && tab === "music") box.animate([{ opacity: 0.15 }, { opacity: 1 }], { duration: 420, easing: "ease-out" });
    box.classList.toggle("has-lyrics", has);
  }
  island.classList.toggle("has-lyrics", has && open && tab === "music");
  island.classList.toggle("lyr-synced", synced && open && tab === "music");
  if (!has) { el._html = null; lastLyrIdx = -99; lastLyrCurIdx = -99; lastLyrRenderKey = ""; stopLyricsSweep(); wakeNotch(120); shape(open); return; }
  if (waiting || inst || noLyr) {
    el.classList.remove("synced"); el._trackKey = null;
    lastLyrIdx = -99; lastLyrCurIdx = -99; lastLyrRenderKey = "";
    stopLyricsSweep();
    if (paint(`<div class="l next">${waiting ? "Buscando letra…" : (inst ? "♪ Instrumental" : "Sin letra disponible")}</div>`)) {
      wakeNotch(120);
      shape(open);
    }
    return;
  }
  if (!synced) {
    el.classList.remove("synced"); el._trackKey = null;
    lastLyrIdx = -99; lastLyrCurIdx = -99; lastLyrRenderKey = "";
    stopLyricsSweep();
    const maxOff = Math.max(0, plainLines.length - 3);
    lyrPlainOffset = Math.max(0, Math.min(maxOff, lyrPlainOffset));
    const focusAt = lyrPlainOffset > 0 && plainLines.length > 2 ? 1 : 0;
    if (paint(plainLines.slice(lyrPlainOffset, lyrPlainOffset + 3).map((t, idx) => `<div class="l ${idx === focusAt ? "cur plain" : "next"}">${esc(t)}</div>`).join(""))) {
      wakeNotch(120);
      shape(open);
    }
    return;
  }
  const pos = curPos(); let cur = -1;
  while (cur + 1 < lyr.synced.length && lyr.synced[cur + 1][0] <= pos) cur++;
  const view = lyrOffset !== 0 ? Math.max(0, Math.min(lyr.synced.length - 1, cur + lyrOffset)) : cur;
  /* La letra entera se monta una vez por canción; al cambiar de frase solo se mueven clases
     y la pista se desliza (transición CSS), sin repintar ni parpadeos. */
  if (el._trackKey !== curKey || !el.querySelector(".lyr-track")) {
    el._trackKey = curKey;
    el._html = null;
    const first = Number(lyr.synced[0][0]) || 0;
    const intro = first > 3 ? `<div class="l gap intro" data-i="-1" data-t="0"><i></i><i></i><i></i></div>` : "";
    el.innerHTML = `<div class="lyr-track">${intro}${lyr.synced.map((row, k) => {
      const raw = String(row[1] || "").trim();
      if (!raw || raw === "♪") return `<div class="l gap" data-i="${k}" data-t="${row[0]}"><i></i><i></i><i></i></div>`;
      return `<div class="l" data-i="${k}" data-t="${row[0]}">${renderLyricRow(raw, wordTimes(lyr, k))}</div>`;
    }).join("")}</div>`;
    el._rows = [...el.querySelectorAll(".lyr-track > .l")];
    lastLyrIdx = -99; lastLyrCurIdx = -99;
    wakeNotch(120);
    shape(open);
  }
  el.classList.add("synced");
  if (force || view !== lastLyrIdx || cur !== lastLyrCurIdx || lastLyrRenderKey !== curKey) {
    lastLyrIdx = view; lastLyrCurIdx = cur; lastLyrRenderKey = curKey;
    const browsing = lyrOffset !== 0;
    let active = null;
    for (const r of el._rows) {
      const i = Number(r.dataset.i);
      const on = i === view;
      if (on) active = r;
      r.classList.toggle("cur", on);
      r.classList.toggle("browse", on && browsing);
      r.classList.toggle("prev", i < view);
      r.classList.toggle("next", i > view);
      r.style.setProperty("--d", String(Math.min(4, Math.abs(i - view))));
      if (!on) r.classList.remove("ending");
      if (!on) r.querySelectorAll(".w.sung, .w.singing").forEach((w) => { w.classList.remove("sung", "singing"); w.style.removeProperty("--wp"); });
    }
    placeLyricsTrack(el, active);
    updateLyricsKaraoke(pos);
  } else {
    updateLyricsKaraoke(pos);
  }
  if (open && tab === "music" && !lyricsRaf) lyricsRaf = requestAnimationFrame(stepLyricsSweep);
}
if ($("#m-lyrics")) {
  /* al abrir la isla o cambiar su alto, la frase activa vuelve a su sitio */
  try { new ResizeObserver(() => { const el = $("#m-lyrics"); if (el.classList.contains("synced")) placeLyricsTrack(el, el.querySelector(".lyr-track > .l.cur")); }).observe($("#m-lyrics")); } catch {}
  $("#m-lyrics").onclick = (e) => {
    const row = e.target.closest(".l[data-t]");
    if (!row) return;
    e.stopPropagation();
    const t = parseFloat(row.dataset.t);
    if (Number.isFinite(t)) {
      resetLyricsScroll();
      seekToPos(t);
    }
  };
  $("#m-lyrics").addEventListener("wheel", (e) => {
    if (!S.lyrics || !lyr) return;
    e.preventDefault();
    e.stopPropagation();
    const dir = ((e.deltaY || e.deltaX) > 0 ? 1 : -1) * (S.invertScroll ? -1 : 1);
    if (lyr.synced && lyr.synced.length) {
      const pos = curPos();
      let cur = -1;
      while (cur + 1 < lyr.synced.length && lyr.synced[cur + 1][0] <= pos) cur++;
      const nextView = Math.max(0, Math.min(lyr.synced.length - 1, cur + lyrOffset + dir));
      lyrOffset = nextView - cur;
      lyrManualUntil = Date.now() + 6000;
      renderLyrics(true);
    } else if (lyr.plain) {
      const plainLines = String(lyr.plain).split(/\r?\n/).map((x) => x.trim()).filter(Boolean);
      if (plainLines.length > 3) {
        lyrPlainOffset = Math.max(0, Math.min(plainLines.length - 3, lyrPlainOffset + dir));
        renderLyrics(true);
      }
    }
  }, { passive: false });
}
if ($("#m-lyr-btn")) $("#m-lyr-btn").addEventListener("click", async (e) => {
  e.preventDefault(); e.stopPropagation();
  const next = !S.lyrics;
  S.lyrics = next;
  lyricsLockVal = next; lyricsLockUntil = Date.now() + 5000;
  popBtn($("#m-lyr-btn"));
  lyrKey = null; lyrLoadingKey = null; lastLyrIdx = -99; lastLyrRenderKey = "";
  if (!next) lyr = null;
  renderLyrics();
  await act({ a: "lyrics", on: next });
  await poll1();
});

/* ---------- actividad + OBS + tiles ---------- */
function renderActs() {
  const ob = $("#obs-bar"), oSt = S.obs || {};
  if (oSt.connected) {
    ob.style.display = "flex";
    ob.innerHTML = `<span class="obs-dot" style="opacity:${oSt.recording || oSt.streaming ? 1 : 0.35}"></span>
      <b>OBS</b> <span class="muted">${esc(oSt.scene || "")}</span><span class="sp"></span>
      <button class="chip" id="obs-rec-b">${oSt.recording ? `Detener (${oSt.recTime || "REC"})` : "Grabar"}</button>
      <button class="chip" id="obs-str-b">${oSt.streaming ? "Fin directo" : "Directo"}</button>`;
    $("#obs-rec-b").onclick = () => act({ a: "obs", cmd: "rec_toggle" }).then(poll1);
    $("#obs-str-b").onclick = () => act({ a: "obs", cmd: "stream_toggle" }).then(poll1);
  } else ob.style.display = "none";

  const tb = $("#tiles-box"), tiles = S.tiles || [];
  tb.innerHTML = tiles.map((t) => `<div class="tile-pill ${esc(t.state || "ok")}"><b>${esc(t.title)}</b><span>${esc(t.value)}</span><button data-tid="${esc(t.id)}" title="Quitar">×</button></div>`).join("");
  $$("[data-tid]", tb).forEach((b) => (b.onclick = () => act({ a: "tile_clear", id: b.dataset.tid }).then(poll1)));

  const list = S.activities || [], el = $("#acts");
  if (!list.length) { el.innerHTML = `<div class="empty" style="display:flex"><svg viewBox="0 0 24 24"><path d="m4 17 6-6-6-6M12 19h8"/></svg><b>Nada trabajando ahora</b><span>Cuando Orca, Claude, Codex o una descarga estén en marcha, saldrán aquí.</span></div>`; return; }
  const cssUrl = (u) => `url('${String(u || "").replace(/['()\\\r\n]/g, (c) => "%" + c.charCodeAt(0).toString(16).padStart(2, "0"))}')`;
  el.innerHTML = list.map((a) => `<div class="clip act ${a.waiting ? "waiting" : ""}"><div class="ty" style="${a.icon ? `background-image:${cssUrl("/api/appicon?p=" + encodeURIComponent(a.icon))}` : ""}">${a.icon ? "" : ICON.drop}</div>
    <div class="tx"><b>${esc(a.title)}</b> <span class="muted">· ${esc(a.app)}</span><br><span class="st ${a.done ? "" : "run"}">${esc(a.status)}</span></div><span class="tm">${fmt(Date.now() / 1000 - a.since)}</span></div>`).join("");
}

/* ---------- avisos ---------- */
const fmtNotifTime = (t) => S.notifExactTime ? clockStr(new Date(t * 1000)) : ago(t);
const BELL = '<svg viewBox="0 0 24 24"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>';
function renderNotifs() {
  paintDnd();
  const ns = S.notifs || [];
  $("#n-sub").textContent = S.notifOk === false ? "Windows no deja leer los avisos: Configuración → Privacidad → Notificaciones." : "Los avisos de Windows aparecen aquí y en la isla. No salen de tu PC.";
  const el = $("#notifs");
  const sig = (S.notifExactTime ? "E|" : "R|") + ns.map((n) => n.id).join();
  if (el.dataset.sig === sig && el.childElementCount) { $$(".tm", el).forEach((t, i) => ns[i] && (t.textContent = fmtNotifTime(ns[i].time))); return; }
  el.dataset.sig = sig;
  if (!ns.length) { el.innerHTML = `<div class="empty" style="display:flex">${BELL}<b>Sin avisos</b><span>Cuando te llegue un WhatsApp, un correo o un mensaje de Discord, saldrá aquí.</span></div>`; return; }
  el.innerHTML = ns.map((n, idx) => {
    const br = appBrand(n.app, n.aumid || "", n.icon || "");
    const tyStyle = br.url ? `background:url(${br.url}) center/contain no-repeat transparent;color:transparent;box-shadow:none` : `color:${br.col};background:color-mix(in srgb, ${br.col} 14%, #141519)`;
    const canReply = REPLY_ON && isWhatsApp(n) && n.title;
    return `<div class="clip nitem" data-nidx="${idx}" style="cursor:pointer" title="Abrir ${esc(n.app || "aplicación")}"><div class="ty" style="${tyStyle}">${br.url ? "" : (br.svg || BELL)}</div>
      <div class="tx"><b>${esc(n.title)}</b><span>${esc(n.body || n.app)}</span></div><span class="tm">${esc(n.app || "")} · ${fmtNotifTime(n.time)}</span>${canReply ? `<button class="nrep-btn" data-nrep="${idx}" title="Responder sin salir de la isla">Responder</button>` : ""}</div>`;
  }).join("");
  $$(".nitem", el).forEach((row) => (row.onclick = (e) => {
    e.stopPropagation();
    if (e.target.closest(".nreply") || e.target.closest(".nrep-btn")) return;
    const n = ns[Number(row.dataset.nidx)];
    if (n && openToastTarget(n)) setOpen(false);
  }));
  $$(".nrep-btn", el).forEach((b) => (b.onclick = (e) => { e.stopPropagation(); openReply(b.closest(".nitem"), ns[Number(b.dataset.nrep)]); }));
  if (pendingReplyId) {
    const i = ns.findIndex((n) => n.id === pendingReplyId);
    pendingReplyId = null;
    if (i >= 0) openReply($(`.nitem[data-nidx="${i}"]`, el), ns[i]);
  }
}
/* responder WhatsApp desde la isla */
var pendingReplyId = null;
function isWhatsApp(n) { return /whatsapp/i.test(String((n && (n.app || "")) + " " + (n && (n.aumid || "")))); }
function openReply(row, n) {
  if (!row || !n) return;
  $$(".nreply").forEach((x) => x.remove());
  const f = document.createElement("div");
  f.className = "nreply";
  f.innerHTML = `<input maxlength="4000" placeholder="Responder a ${esc(n.title)}…"><button class="send" title="Enviar"><svg viewBox="0 0 24 24"><path d="M4 12l16-8-6 16-2.5-6.5z"/></svg></button><span class="st"></span>`;
  row.appendChild(f);
  const inp = $("input", f), st = $(".st", f), btn = $(".send", f);
  f.onclick = (e) => e.stopPropagation();
  host.focus(true);
  setTimeout(() => inp.focus(), 30);
  const send = async () => {
    const text = inp.value.trim();
    if (!text || f.dataset.busy) return;
    f.dataset.busy = "1"; btn.disabled = true; inp.disabled = true;
    st.textContent = "Enviando…"; f.className = "nreply busy";
    let r = null;
    try { r = await act({ a: "wa_reply", chat: n.title, text, aumid: n.aumid || "" }).then((x) => x.json()); } catch {}
    if (r && r.ok) {
      st.textContent = "Enviado"; f.className = "nreply ok";
      setTimeout(() => f.remove(), 1600);
    } else {
      st.textContent = (r && r.error) || "No se pudo enviar";
      f.className = "nreply err"; delete f.dataset.busy; btn.disabled = false; inp.disabled = false;
    }
  };
  btn.onclick = send;
  inp.onkeydown = (e) => { e.stopPropagation(); if (e.key === "Enter") send(); if (e.key === "Escape") f.remove(); };
}
$("#n-clear").onclick = async () => {
  try {
    const r = await fetch("/api/notifs", { method: "DELETE" });
    if (!r.ok) { poll1(); return; }
    S.notifs = [];
    const el = $("#notifs"); if (el) el.dataset.sig = "";
    renderNotifs();
  } catch {}
  poll1();
};
/* no molestar: los avisos siguen llegando a la lista, pero no saltan en la isla */
function paintDnd() {
  const on = !!S.notifDnd, b = $("#n-dnd");
  if (b) { b.classList.toggle("on", on); b.title = on ? "No molestar activado: pulsa para volver a recibir avisos en la isla" : "No molestar: los avisos se guardan aquí pero no saltan en la isla"; }
  const tb = $('#tabs button[data-tab="notifs"]'); if (tb) tb.classList.toggle("dnd-on", on);
}
if ($("#n-dnd")) $("#n-dnd").onclick = async (e) => {
  e.stopPropagation();
  S.notifDnd = !S.notifDnd; paintDnd();
  await act({ a: "set", key: "notif_dnd", value: S.notifDnd }).catch(() => {});
  poll1();
};
if ($("#act-open-agent")) $("#act-open-agent").onclick = (e) => {
  e.stopPropagation();
  const r = island.getBoundingClientRect();
  if (host.toggleNotch) host.toggleNotch({ left: r.left, right: r.right, top: r.top });
  else if (host.openAgent) host.openAgent();
  else window.open("/agent-ui");
};

/* ---------- estante ---------- */
let shelfSig = "";
const EXT_COLORS = { pdf: "#ff7a7a", doc: "#7aa7ff", docx: "#7aa7ff", xls: "#4fd18b", xlsx: "#4fd18b", ppt: "#ffaa5c", pptx: "#ffaa5c", zip: "#c9a2ff", rar: "#c9a2ff", mp3: "#ff8ad8", wav: "#ff8ad8", mp4: "#ffd25c", mov: "#ffd25c", txt: "#d7dbe0", exe: "#9aa3ab" };
const IMG = /\.(png|jpe?g|gif|webp|bmp)$/i;
function fileTile(f) {
  const ext = (f.name.split(".").pop() || "").toLowerCase();
  const fromPhone = f.area === "received";
  const d = document.createElement("div");
  d.className = "file" + (fromPhone ? " from-phone" : ""); d.draggable = true;
  d.title = f.name + (f.mediaInfo ? " · " + f.mediaInfo : "") + (fromPhone ? " · llegó del móvil" : "") + " · doble clic para abrir";
  const isImg = IMG.test(f.name);
  const url = `/api/files/${f.area}/${encodeURIComponent(f.name)}?inline=1`.replace(/'/g, "%27");
  const tag = f.tag !== undefined ? f.tag : (fromPhone ? "Del móvil" : (f.mediaInfo || ""));
  d.innerHTML = `<div class="ext" style="${isImg ? "color:transparent" : `background:${EXT_COLORS[ext] || "#3ddc97"}`}">${esc(ext.slice(0, 4).toUpperCase())}</div>
    <div class="nm">${esc(f.name)}</div><div class="sz">${size(f.size)}</div>${tag ? `<div class="mtag">${esc(tag)}</div>` : ""}<button class="x" title="${fromPhone ? "Borrar" : "Quitar del Estante"}">${ICON.x}</button>`;
  if (isImg) d.querySelector(".ext").style.backgroundImage = `url("${url}")`;
  const dir = fromPhone ? (S.received || "") : (S.shelf || "");
  d.addEventListener("dragstart", (e) => { e.preventDefault(); host.dragOut(dir + "\\" + f.name); });
  d.addEventListener("dblclick", () => act({ a: "openfile", area: f.area, name: f.name }));
  d.querySelector(".x").onclick = async (e) => { e.stopPropagation(); await fetch(`/api/files/${f.area}/${encodeURIComponent(f.name)}`, { method: "DELETE" }); poll1(); };
  d.addEventListener("contextmenu", (e) => { e.preventDefault(); e.stopPropagation(); fileMenu(e, f, d); });
  return d;
}
/* Clic derecho en un archivo: copiar la imagen o el archivo para pegarlo donde sea, abrir, verlo en
   su carpeta, guardarlo en el Estante o borrarlo. El menú vive dentro de la isla (la ventana es justa). */
function closeFileMenu() { const m = $("#file-menu"); if (m) m.remove(); }
function fileMenu(e, f, tile) {
  closeFileMenu();
  const isImg = IMG.test(f.name);
  const items = [
    ["open", "Abrir"],
    ...(isImg ? [["copyimage", "Copiar imagen"]] : []),
    ["copyfile", "Copiar archivo"],
    ["copypath", "Copiar ruta"],
    ["reveal", "Mostrar en la carpeta"],
    ...(f.area === "received" ? [["toshelf", "Guardar en el Estante"]] : []),
    ["delete", f.area === "received" ? "Borrar" : "Quitar del Estante", "danger"],
  ];
  const m = document.createElement("div");
  m.id = "file-menu"; m.className = "file-menu";
  m.innerHTML = items.map(([k, label, cls]) => `<button data-k="${k}" class="${cls || ""}">${esc(label)}</button>`).join("");
  island.appendChild(m);
  const ir = island.getBoundingClientRect();
  const mw = m.offsetWidth, mh = m.offsetHeight;
  m.style.left = Math.max(6, Math.min(ir.width - mw - 6, e.clientX - ir.left)) + "px";
  m.style.top = Math.max(6, Math.min(ir.height - mh - 6, e.clientY - ir.top)) + "px";
  const DONE = { copyimage: "Imagen copiada", copyfile: "Archivo copiado", copypath: "Ruta copiada", toshelf: "En el Estante" };
  m.querySelectorAll("button").forEach((b) => (b.onclick = async (ev) => {
    ev.stopPropagation();
    const k = b.dataset.k;
    closeFileMenu();
    if (k === "open") return act({ a: "openfile", area: f.area, name: f.name });
    if (k === "delete") { await fetch(`/api/files/${f.area}/${encodeURIComponent(f.name)}`, { method: "DELETE" }); return poll1(); }
    let ok = false;
    try { ok = (await act({ a: "fileaction", area: f.area, name: f.name, how: k }).then((r) => r.json())).ok; } catch {}
    if (DONE[k] || !ok) {
      tile.dataset.flash = ok ? (DONE[k] || "Hecho") : "No se pudo";
      tile.classList.add("flash");
      setTimeout(() => tile.classList.remove("flash"), 1300);
    }
    if (k === "toshelf") poll1();
  }));
}
document.addEventListener("mousedown", (e) => { if (!e.target.closest || !e.target.closest("#file-menu")) closeFileMenu(); }, true);
window.addEventListener("keydown", (e) => { if (e.key === "Escape") closeFileMenu(); });
window.addEventListener("blur", closeFileMenu);
const rxFiles = () => (S.receivedFiles || []).slice().sort((x, y) => (y.mtime || 0) - (x.mtime || 0)).slice(0, 20).map((f) => ({ ...f, area: "received" }));
function renderShelf() {
  /* Lo que llega del móvil (carpeta Recibidos) sale aquí arriba, marcado «Del móvil» */
  const files = rxFiles().concat((S.shelfFiles || []).map((f) => ({ ...f, area: "shelf" })));
  const sig = files.map((f) => f.area + f.name + f.size + (f.mediaInfo || "")).join("|");
  if (sig === shelfSig && $("#shelf").childElementCount) return;
  shelfSig = sig;
  const el = $("#shelf");
  if (!files.length) {
    el.className = "shelf empty-drop";
    el.innerHTML = `${ICON.drop}<b>Suelta archivos aquí</b><span>Lo que mandes desde el móvil también aparece aquí</span>`;
    return;
  }
  el.className = "shelf";
  el.innerHTML = "";
  files.forEach((f) => el.appendChild(fileTile(f)));
}
/* soltar archivos sobre la isla */
let dragDepth = 0;
const isFileDrag = (e) => e.dataTransfer && [...e.dataTransfer.types].includes("Files");
document.addEventListener("dragenter", (e) => { if (!isFileDrag(e)) return; e.preventDefault(); dragDepth++; document.body.classList.add("dragging"); clearTimeout(leaveTimer); shape(true); wakeNotch(520); });
document.addEventListener("dragover", (e) => { if (isFileDrag(e)) e.preventDefault(); });
document.addEventListener("dragleave", () => { if (--dragDepth <= 0) { dragDepth = 0; document.body.classList.remove("dragging"); shape(false); wakeNotch(520); } });
document.addEventListener("drop", async (e) => {
  e.preventDefault(); dragDepth = 0; document.body.classList.remove("dragging"); shape(false); wakeNotch(520);
  const paths = [...(e.dataTransfer.files || [])].map((f) => host.pathOf(f)).filter(Boolean);
  if (paths.length) { await act({ a: "shelfadd", paths }); toast = { text: `${paths.length} archivo(s) en el Estante`, until: Date.now() + 3000 }; poll1(); if (open) showTab("shelf"); }
});

/* ---------- portapapeles ---------- */
let clipFilter = "all", clips = [];
async function loadClips() {
  try { clips = await api("/api/clip").then((r) => r.json()); } catch { clips = []; }
  renderClips();
}
setInterval(() => { if (open && tab === "clip") loadClips(); }, 2000);
const isLink = (s) => /^https?:\/\/\S+$/i.test(String(s).trim());
function renderClips() {
  const el = $("#clips");
  el.classList.toggle("list", S.clipLayout === "lista");
  const q = $("#clip-q").value.trim().toLowerCase();
  if (clipFilter === "snippets") {
    const snips = (S.clipSnippets || []).filter((sn) => !q || (sn.title + " " + sn.text).toLowerCase().includes(q));
    if (!snips.length) { el.innerHTML = `<div class="empty" style="display:flex"><b>Sin fragmentos</b><span>Añade fragmentos rápidos en Ajustes → Pestañas.</span></div>`; return; }
    el.innerHTML = "";
    snips.forEach((sn) => {
      const d = document.createElement("div"); d.className = "clip";
      d.innerHTML = `<div class="ty">${ICON.text}</div><div class="tx"><b>${esc(sn.title)}</b><br><span class="muted">${esc(sn.text)}</span></div><span class="clip-snip-tag">Fragmento</span><span class="clip-go">&gt;</span>`;
      d.onclick = async () => { await post("/api/clip", { text: sn.text }); d.classList.add("copied"); setTimeout(() => d.classList.remove("copied"), 700); };
      el.appendChild(d);
    });
    return;
  }
  const list = clips.filter((c) => {
    const kind = c.type === "files" ? "files" : c.type === "image" ? "image" : isLink(c.value) ? "link" : "text";
    if (clipFilter === "pin" && !c.pinned) return false;
    if (!["all", "pin"].includes(clipFilter) && kind !== clipFilter) return false;
    const hay = c.type === "files" ? c.value.map((f) => f.name).join(" ") : c.type === "image" ? `${c.value.w}x${c.value.h} imagen` : c.value;
    return !q || hay.toLowerCase().includes(q);
  });
  if (!list.length) { el.innerHTML = `<div class="empty" style="display:flex"><b>Nada por aquí</b><span>Copia texto, enlaces, archivos o imágenes con Ctrl+C.</span></div>`; return; }
  el.innerHTML = "";
  list.forEach((c) => {
    const kind = c.type === "files" ? "file" : c.type === "image" ? "image" : isLink(c.value) ? "link" : "text";
    const d = document.createElement("div"); d.className = "clip";
    const thumb = c.type === "image" ? `<img class="clip-thumb" src="/api/local/clip_img/${c.id}" alt="">` : `<div class="ty">${ICON[kind] || ICON.text}</div>`;
    const body = c.type === "files" ? c.value.map((f) => esc(f.name)).join(", ")
      : c.type === "image" ? `Imagen · ${c.value.w || "?"}×${c.value.h || "?"} px`
      : esc(c.value);
    d.innerHTML = `${thumb}<div class="tx">${body}</div><span class="tm">${ago(c.time)}</span><button class="pin ${c.pinned ? "on" : ""}" title="Fijar">${ICON.pin}</button><span class="clip-go">&gt;</span>`;
    d.onclick = async () => {
      if (c.type === "files") { await act({ a: "shelfadd", paths: c.paths || [] }); toast = { text: "Copiado al Estante", until: Date.now() + 2500 }; }
      else if (c.type === "image") { await act({ a: "clip_copy_img", id: c.id }); }
      else { await post("/api/clip", { text: c.value }); }
      d.classList.add("copied"); setTimeout(() => d.classList.remove("copied"), 700);
    };
    d.querySelector(".pin").onclick = async (e) => { e.stopPropagation(); await post("/api/clip", { pin: c.id, value: !c.pinned }); loadClips(); };
    el.appendChild(d);
  });
}
$$("#clip-filter button").forEach((b) => (b.onclick = () => { clipFilter = b.dataset.f; $$("#clip-filter button").forEach((x) => x.classList.toggle("on", x === b)); renderClips(); }));
$("#clip-q").addEventListener("input", renderClips);
if ($("#clip-layout-btn")) $("#clip-layout-btn").onclick = async () => { await act({ a: "set", key: "clip_layout", value: S.clipLayout === "lista" ? "tarjetas" : "lista" }); await poll1(); renderClips(); };
if ($("#clip-clear")) $("#clip-clear").onclick = async () => { await post("/api/clip", { clear: true }); loadClips(); };

/* ---------- widgets dinámicos 2x2 ---------- */
const WMO = (c) => c === 0 ? ["☀", "Despejado"] : c <= 2 ? ["⛅", "Poco nuboso"] : c === 3 ? ["☁", "Nublado"] : c <= 48 ? ["🌫", "Niebla"] : c <= 57 ? ["🌦", "Llovizna"] : c <= 67 ? ["🌧", "Lluvia"] : c <= 77 ? ["❄", "Nieve"] : c <= 82 ? ["🌧", "Chubascos"] : ["⛈", "Tormenta"];
let weather = null, weatherAt = 0, WD = {}, photoRev = 1, calcExpr = localStorage.getItem("nega.calc") || "";
async function loadWeather() {
  const c = S.weatherCity; if (!c) return;
  if (weather && Date.now() - weatherAt < 20 * 60e3 && weather.city === c.name) return;
  try {
    const u = `https://api.open-meteo.com/v1/forecast?latitude=${c.lat}&longitude=${c.lon}&current=temperature_2m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=4`;
    const d = await fetch(u).then((r) => r.json());
    weather = { city: c.name, d }; weatherAt = Date.now(); if (open && tab === "widgets") renderWidgets(true);
  } catch {}
}
async function loadWidgetsData() {
  try { WD = await api("/api/local/widgets_data").then((r) => r.json()); if (open && tab === "widgets") renderWidgets(true); } catch {}
}
function ring(label, pct, sub) {
  const C = 2 * Math.PI * 16, off = C * (1 - Math.min(100, pct || 0) / 100);
  return `<div class="ring"><svg viewBox="0 0 40 40"><circle class="bg" cx="20" cy="20" r="16"/><circle class="fg" cx="20" cy="20" r="16" stroke-dasharray="${C}" stroke-dashoffset="${off}"/></svg><div><b>${Math.round(pct || 0)}%</b><span class="muted small">${label}${sub ? " · " + sub : ""}</span></div></div>`;
}
function safeEval(expr) {
  const clean = String(expr || "").replace(/[^0-9+\-*/().,% ]/g, "").replace(/,/g, ".");
  if (!clean.trim()) return "";
  try {
    const v = Function(`"use strict"; return (${clean})`)();
    return Number.isFinite(v) ? String(Math.round(v * 1e6) / 1e6) : "Error";
  } catch { return "…"; }
}
function parseQuickReminder(txt) {
  const s = txt.trim();
  const mRel = s.match(/^(\d+)\s*(m|min|h|hora|horas)\s+(.+)$/i);
  if (mRel) {
    const n = +mRel[1] * (/^h/i.test(mRel[2]) ? 60 : 1);
    return { min: n, text: mRel[3].trim() };
  }
  const mAbs = s.match(/^(\d{1,2}):(\d{2})\s+(.+)$/);
  if (mAbs) {
    const now = new Date(), tgt = new Date();
    tgt.setHours(+mAbs[1], +mAbs[2], 0, 0);
    if (tgt <= now) tgt.setDate(tgt.getDate() + 1);
    return { min: Math.max(1, (tgt - now) / 60000), text: mAbs[3].trim() };
  }
  return null;
}
function renderWidgets(full) {
  const grid = $("#widgets-grid");
  if (!grid) return;
  const active = (S.widgetsActive && S.widgetsActive.length) ? S.widgetsActive.slice(0, 4) : ["today", "focus", "weather", "stats"];
  const sig = active.join(",");
  const now = new Date();
  if (!full && grid.dataset.sig === sig && grid.children.length === active.length) {
    if (grid.contains(document.activeElement)) {
      const wt = $(".w-live-time", grid); if (wt) wt.textContent = clockStr(now);
      const cur = (S.timers || [])[0], tl = $(".w-timer-left", grid);
      if (tl) tl.textContent = fmt(cur ? Math.max(0, cur.at - Date.now() / 1000) : (S.focusMin || 25) * 60);
      return;
    }
    const skip = new Set(["note", "calc", "todos"]);
    if (!S.weatherCity) skip.add("weather");
    const replaced = [];
    active.forEach((id, idx) => {
      if (skip.has(id)) return;
      const tmp = document.createElement("div");
      tmp.innerHTML = renderWidgetCard(id, now);
      const nextCard = tmp.firstElementChild;
      if (nextCard && grid.children[idx]) {
        grid.children[idx].replaceWith(nextCard);
        replaced.push(nextCard);
      }
    });
    const wt = $(".w-live-time", grid); if (wt) wt.textContent = clockStr(now);
    replaced.forEach((card) => wireWidgetEvents(card));
    return;
  }
  grid.dataset.sig = sig;
  const cards = active.map((id) => renderWidgetCard(id, now));
  grid.innerHTML = cards.join("");
  wireWidgetEvents(grid);
}
const WICON = {
  today: ["#ff6b6b", '<rect x="3" y="4" width="18" height="17" rx="3"/><path d="M8 2v4M16 2v4M3 9h18"/><circle cx="12" cy="15" r="1.5" fill="currentColor" stroke="none"/>'],
  focus: ["#ff9f43", '<circle cx="12" cy="13" r="8"/><path d="M12 9v4l2.5 2M9 2h6"/>'],
  weather: ["#ffd166", '<circle cx="10" cy="10" r="4"/><path d="M10 3v1.5M10 15.5V17M3 10h1.5M15.5 10H17M5.2 5.2l1 1M13.8 13.8l1 1M14.8 5.2l-1 1M8 18h8a3 3 0 0 0 .3-6 4 4 0 0 0-7.7-1A2.5 2.5 0 0 0 8 18z"/>'],
  stats: ["#a855f7", '<path d="M4 18v-5M9 18V8M14 18v-7M19 18V5"/>'],
  clock: ["#60a5fa", '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>'],
  todos: ["#34d399", '<path d="M9 11l3 3L21 5"/><path d="M20 12v6a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h9"/>'],
  note: ["#fbbf24", '<path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6M8 13h8M8 17h5"/>'],
  calc: ["#818cf8", '<rect x="4" y="3" width="16" height="18" rx="3"/><path d="M8 7h8M8 12h2M14 12h2M8 16h2M14 16h2"/>'],
  countdown: ["#22d3ee", '<path d="M6 3h12M6 21h12M8 3c0 5 4 6 4 9s-4 4-4 9M16 3c0 5-4 6-4 9s4 4 4 9"/>'],
  batteries: ["#4ade80", '<rect x="2" y="7" width="17" height="10" rx="2.5"/><path d="M21 10v4M11 9.5L9 12.5h3l-1.5 2.5"/>'],
  photos: ["#f472b6", '<rect x="3" y="4" width="18" height="16" rx="3"/><circle cx="8.5" cy="9.5" r="1.5" fill="currentColor" stroke="none"/><path d="M21 16l-5-5-4 4-3-3-6 5"/>'],
  fx: ["#f59e0b", '<path d="M4 8h13l-3-3M20 16H7l3 3"/>'],
  ping: ["#10b981", '<path d="M2 12h4l2.5-6 4 12 2.5-6H22"/>'],
  webs: ["#38bdf8", '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18"/>'],
  aqi: ["#2dd4bf", '<path d="M4 10h11a2.5 2.5 0 1 0-2.5-2.5M4 14h14a2.5 2.5 0 1 1-2.5 2.5M4 18h8"/>'],
  sunmoon: ["#fb923c", '<path d="M12 3v3M4.9 6.9l2.1 2.1M3 14h18"/><path d="M7 14a5 5 0 0 1 10 0"/><path d="M17.5 7.5a3.5 3.5 0 0 0 3 3"/>'],
  progress: ["#c084fc", '<circle cx="12" cy="12" r="9" opacity=".3"/><path d="M12 3a9 9 0 1 1-6.4 15.3"/>'],
  vinyl: ["#fb7185", '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="1" fill="currentColor" stroke="none"/>'],
  cover: ["#fb7185", '<rect x="3" y="3" width="18" height="18" rx="4"/><circle cx="12" cy="12" r="4"/><circle cx="12" cy="12" r="1" fill="currentColor" stroke="none"/>'],
};
function wIcon(id) {
  const [col, svg] = WICON[id] || ["#8ab4f8", '<circle cx="12" cy="12" r="6"/>'];
  return `<span class="w-ic" style="--wi:${col}"><svg viewBox="0 0 24 24">${svg}</svg></span>`;
}
const wHead = (id, label, right = "") => `<div class="w-head"><span class="w-title">${wIcon(id)}<span>${label}</span></span>${right ? `<span>${right}</span>` : ""}</div>`;

function batDevIcon(item) {
  const txt = `${item && item.kind ? item.kind : ""} ${item && item.name ? item.name : ""}`.toLowerCase().trim();
  let svg = '<path d="M7 7l10 10-5 5V2l5 5L7 17"/>';
  if (/^(pc|laptop|port[aá]til)$/.test(txt) || txt.includes("laptop") || txt.includes("portátil")) {
    svg = '<rect x="4" y="5" width="16" height="10" rx="2"/><path d="M2 18h20"/>';
  } else if (/headset|headphone|casco|auric|g435|g455|g535|g733|g935|g533|g635|arctis|kraken|barracuda|cloud|airpod|buds|wh-|wf-|jabra|sennheiser|bose|hyperx/.test(txt)) {
    svg = '<path d="M4 14v-2a8 8 0 0 1 16 0v2"/><rect x="3" y="13" width="4" height="7" rx="1.5"/><rect x="17" y="13" width="4" height="7" rx="1.5"/>';
  } else if (/mouse|rat[oó]n|g305|g502|g604|g703|g903|g pro|superlight|mx master|mx anywhere|viper|deathadder|basilisk|aerox|pulsar/.test(txt)) {
    svg = '<rect x="6" y="2.5" width="12" height="19" rx="6"/><path d="M12 2.5v6"/><path d="M12 6v2"/>';
  } else if (/keyboard|teclad|keychron|g915|g715|g515|k380|k780|mx keys|huntsman|blackwidow|nuphy|rk61/.test(txt)) {
    svg = '<rect x="2" y="6" width="20" height="12" rx="2.5"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>';
  } else if (/gamepad|controller|xbox|dualsense|dualshock|mando|8bitdo|pro controller/.test(txt)) {
    svg = '<rect x="2" y="7" width="20" height="10" rx="5"/><path d="M7 12h4M9 10v4M15.5 11h.01M17.5 13h.01"/>';
  }
  const title = esc((item && item.name) || "Dispositivo");
  return `<span class="w-bat-ic" title="${title}"><svg viewBox="0 0 24 24">${svg}</svg></span>`;
}
function renderWidgetCard(id, now) {
  const st = S.stats || {}, m = S.media;
  if (id === "today") {
    const dow = (now.getDay() + 6) % 7, mon = new Date(now); mon.setDate(now.getDate() - dow);
    const t0 = new Date(now.getFullYear(), 0, 1), wk = Math.ceil(((now - t0) / 86400000 + ((t0.getDay() + 6) % 7) + 1) / 7);
    const days = ["L", "M", "X", "J", "V", "S", "D"].map((l) => `<span>${l}</span>`).join("")
      + [0, 1, 2, 3, 4, 5, 6].map((i) => { const d = new Date(mon); d.setDate(mon.getDate() + i); return `<b class="${i === dow ? "on" : ""}">${d.getDate()}</b>`; }).join("");
    return `<div class="wv wv-day"><div class="top"><span class="num">${now.getDate()}</span><span class="wd"><span>${esc(now.toLocaleDateString("es", { weekday: "short" }).replace(".", ""))}</span><span class="muted">${esc(now.toLocaleDateString("es", { month: "short" }).replace(".", ""))}</span></span><span class="wk">Sem. ${wk}</span></div><div class="week">${days}</div></div>`;
  }
  if (id === "clock") {
    const worlds = (S.cities || []).map((c) => {
      try {
        const wo = { hour: "2-digit", minute: "2-digit", timeZone: c.tz };
        if (S.clock24 === "12") wo.hour12 = true; else if (S.clock24 === "24") wo.hour12 = false;
        return `<div><span class="muted">${esc(c.name)}</span><span>${esc(now.toLocaleTimeString([], wo))}</span></div>`;
      } catch { return ""; }
    }).join("");
    return `<div class="w">${wHead("clock", "Reloj", esc(now.toLocaleDateString("es", { weekday: "short", day: "numeric", month: "short" })))}<div class="w-time w-live-time">${esc(clockStr(now))}</div><div class="w-world">${worlds}</div></div>`;
  }
  if (id === "focus") {
    const fm = S.focusMin || 25, ts = S.timers || [], cur = ts[0];
    const total = cur ? Math.max(1, (cur.dur || fm * 60)) : fm * 60, left = cur ? Math.max(0, cur.at - Date.now() / 1000) : fm * 60;
    const C = 2 * Math.PI * 25, off = C * (1 - left / total);
    const play = '<svg viewBox="0 0 24 24"><path d="M7 4v16l13-8z" class="fill"/></svg>';
    return `<div class="wv wv-timer"><div class="ring2"><svg viewBox="0 0 58 58"><circle class="bg" cx="29" cy="29" r="25"/><circle class="fg" cx="29" cy="29" r="25" stroke-dasharray="${C}" stroke-dashoffset="${cur ? off : 0}"/></svg><b class="w-timer-left">${fmt(left)}</b></div>
      <div class="tx"><b>${cur ? esc(cur.text) : "Temporizador de enfoque"}</b><span>${fm} + 5 min</span>
      <div class="btns">${cur ? `<button data-w-untimer="${esc(cur.id)}" title="Parar">■</button>` : `<button class="play" data-w-focus="${fm}" title="Empezar">${play}</button>`}<button data-w-fm="-5" title="Menos">−</button><button data-w-fm="5" title="Más">+</button></div></div></div>`;
  }
  if (id === "weather") {
    if (!S.weatherCity) return `<div class="w w-weather">${wHead("weather", "Tiempo")}<button class="chip" id="w-geo">Mi ubicación</button><input id="w-city" placeholder="Ciudad + Intro…"></div>`;
    loadWeather();
    if (!weather) return `<div class="w w-weather">${wHead("weather", esc(S.weatherCity.name))}<span class="muted small">Cargando…</span></div>`;
    const d = weather.d, cur = d.current || {}, [ic, desc] = WMO(cur.weather_code);
    const mx = d.daily ? fmtTemp(d.daily.temperature_2m_max[0]) : "", mn = d.daily ? fmtTemp(d.daily.temperature_2m_min[0]) : "";
    if (S.weatherStyle === "detalle" && d.daily && d.daily.time) {
      const days = d.daily.time.slice(1, 4).map((t, i) => `<div>${esc(new Date(t).toLocaleDateString("es", { weekday: "short" }))} ${WMO(d.daily.weather_code[i + 1])[0]} ${esc(fmtTemp(d.daily.temperature_2m_max[i + 1]))}</div>`).join("");
      return `<div class="w w-weather"><div class="w-head"><span class="w-title">${wIcon("weather")}<span>${esc(weather.city)}</span></span><button id="w-chg">cambiar</button></div><div class="row"><span class="temp">${esc(fmtTemp(cur.temperature_2m))}</span><span class="icon">${ic}</span><span class="muted small">${esc(desc)}</span></div><div class="days">${days}</div></div>`;
    }
    const cityName = String(weather.city || "").split(",")[0].trim();
    return `<div class="wv wv-weather" title="${esc(weather.city)}"><div class="t0"><svg viewBox="0 0 24 24"><path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11z"/><circle cx="12" cy="10" r="2.3"/></svg><span>${esc(cityName)}</span></div><div class="t1"><b>${esc(fmtTemp(cur.temperature_2m))}</b><span>${ic}</span></div><div class="t2"><span>${esc(desc)}</span><span>Máx ${esc(mx)} Mín ${esc(mn)}</span></div></div>`;
  }
  if (id === "stats") {
    const bar = (label, v, col) => `<div class="r"><span>${label}</span><div class="bar2"><i style="width:${Math.max(0, Math.min(100, Number(v) || 0))}%;background:${col}"></i></div><b>${v == null ? "n/d" : Math.round(Number(v)) + "%"}</b></div>`;
    const sp = (b) => b >= 1048576 ? (b / 1048576).toFixed(1) + " MB/s" : Math.round((b || 0) / 1024) + " KB/s";
    return `<div class="wv wv-stats">${bar("CPU", st.cpu, "#eceef1")}${bar("GPU", st.gpu, "#a855f7")}${bar("RAM", st.ram, "#f59e0b")}<div class="net"><span>↓ ${esc(sp(st.netDown))}</span><span>↑ ${esc(sp(st.netUp))}</span></div></div>`;
  }
  if (id === "todos") {
    const list = S.todos || [];
    const rows = list.slice(0, 6).map((t) => `<div class="w-todo-item ${t.done ? "done" : ""}" data-todo-tog="${esc(t.id)}"><input type="checkbox" ${t.done ? "checked" : ""}><span>${esc(t.text)}</span><button data-todo-del="${esc(t.id)}">×</button></div>`).join("");
    return `<div class="w">${wHead("todos", "Tareas", `${list.filter((t) => !t.done).length} pend.`)}<div class="w-todo-list">${rows || '<span class="muted small">Sin tareas</span>'}</div><div class="w-mini-in"><input id="w-todo-in" placeholder="Nueva tarea…"></div></div>`;
  }
  if (id === "note") {
    return `<div class="w w-note">${wHead("note", "Nota")}<textarea id="w-note" placeholder="Escribe algo…">${esc(S.note || "")}</textarea></div>`;
  }
  if (id === "calc") {
    return `<div class="w">${wHead("calc", "Calculadora")}<div class="w-calc-res" id="w-calc-out">${esc(safeEval(calcExpr) || "0")}</div><div class="w-mini-in"><input id="w-calc-in" value="${esc(calcExpr)}" placeholder="12*45/2"></div></div>`;
  }
  if (id === "countdown") {
    let txt = "Sin fecha", sub = S.countdownTitle || "Configura en Ajustes";
    if (S.countdownDate) {
      const diff = (new Date(S.countdownDate) - now) / 86400000;
      txt = diff >= 0 ? `${Math.ceil(diff)} d` : `Hace ${Math.abs(Math.floor(diff))} d`;
    }
    return `<div class="w">${wHead("countdown", "Cuenta atrás")}<div class="w-time" style="font-size:24px">${esc(txt)}</div><span class="muted small">${esc(sub)}</span></div>`;
  }
  if (id === "batteries") {
    const b = st.battery, bts = WD.btBatteries || [];
    const fmtBat = (sec) => { const m = Math.round((Number(sec) || 0) / 60); return m > 0 ? `${Math.floor(m / 60)}h ${m % 60}m` : ""; };
    const bTime = (S.batteryTime !== false && b && !b.plugged && b.secsLeft > 0) ? fmtBat(b.secsLeft) : "";
    const pct = (v) => Math.max(0, Math.min(100, Math.round(Number(v) || 0)));
    const rows = [b ? `<div class="w-bar-row">${batDevIcon({ name: "PC" })}<div class="w-bar-track"><div class="w-bar-fill" style="width:${pct(b.percent)}%"></div></div><b>${pct(b.percent)}%${bTime ? ` <span class="muted">${esc(bTime)}</span>` : ""}</b></div>` : "", ...bts.slice(0, 5).map((x) => `<div class="w-bar-row">${batDevIcon(x)}<div class="w-bar-track"><div class="w-bar-fill" style="width:${pct(x.pct)}%"></div></div><b>${pct(x.pct)}%</b></div>`)].filter(Boolean).join("");
    return `<div class="w">${wHead("batteries", "Baterías")}${rows || '<span class="muted small">Sin baterías detectadas</span>'}</div>`;
  }
  if (id === "photos") {
    return `<div class="w w-photo" style="background-image:url('/api/local/photo?r=${encodeURIComponent(photoRev)}')"><div class="w-head"><span class="w-title">${wIcon("photos")}<span>Fotos</span></span><button id="w-photo-next">↻</button></div></div>`;
  }
  if (id === "fx") {
    const fx = WD.fx || {}, entries = Object.entries(fx.rates || {});
    return `<div class="w">${wHead("fx", "Divisas", esc(fx.base || "USD"))}${entries.length ? entries.map(([k, v]) => `<div class="w-bar-row"><b>1 ${esc(fx.base)}</b><span class="sp"></span><span>${esc(v)} ${esc(k)}</span></div>`).join("") : '<span class="muted small">Cargando tasas…</span>'}</div>`;
  }
  if (id === "ping") {
    const p = WD.ping || {};
    return `<div class="w">${wHead("ping", "Ping", esc(p.host || S.pingHost || "1.1.1.1"))}<div class="w-time" style="font-size:26px">${p.ok ? `${esc(p.ms)} ms` : "Sin resp."}</div><span class="muted small">${p.ok ? "En línea" : "Tiempo agotado"}</span></div>`;
  }
  if (id === "webs") {
    const ws = WD.webs || [];
    return `<div class="w">${wHead("webs", "Webs", String(ws.length))}${ws.length ? ws.slice(0, 3).map((x) => `<div class="w-bar-row"><span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${esc(x.url)}</span><span class="sp"></span><b>${x.ok ? esc(x.ms) + "ms" : "ERR"}</b></div>`).join("") : '<span class="muted small">Añade URLs en Ajustes</span>'}</div>`;
  }
  if (id === "aqi") {
    const a = WD.aqi || {};
    return `<div class="w">${wHead("aqi", "Aire", esc(a.city || ""))}<div class="w-time" style="font-size:26px">${esc(a.aqi ?? "--")} <span class="small muted">${esc(a.level || "")}</span></div><span class="muted small">PM2.5: ${esc(a.pm25 ?? "--")} · UV: ${esc(a.uv ?? "--")}</span></div>`;
  }
  if (id === "sunmoon") {
    const sm = WD.sunmoon || {};
    return `<div class="w">${wHead("sunmoon", "Sol y luna", `${sm.illum ?? "--"}%`)}<div class="small">☀ ${esc(sm.sunrise || "--:--")} · 🌇 ${esc(sm.sunset || "--:--")}</div><div class="small muted">🌙 ${esc(sm.moon || "Cargando…")}</div></div>`;
  }
  if (id === "progress") {
    const yrStart = new Date(now.getFullYear(), 0, 1), yrEnd = new Date(now.getFullYear() + 1, 0, 1);
    const pDay = Math.round(((now.getHours() * 60 + now.getMinutes()) / 1440) * 100);
    const pYr = Math.round(((now - yrStart) / (yrEnd - yrStart)) * 100);
    return `<div class="w">${wHead("progress", "Progreso")}<div class="w-bar-row"><span>Día</span><div class="w-bar-track"><div class="w-bar-fill" style="width:${pDay}%"></div></div><b>${pDay}%</b></div><div class="w-bar-row"><span>Año</span><div class="w-bar-track"><div class="w-bar-fill" style="width:${pYr}%"></div></div><b>${pYr}%</b></div></div>`;
  }
  if (id === "vinyl" || id === "cover") {
    const has = m && m.title, art = m && m.hasArt ? `background-image:url(/api/art?k=${m.artKey})` : "";
    return `<div class="w">${wHead(id, id === "vinyl" ? "Vinilo" : "Portada")}<div class="w-vinyl" data-w-media><div class="w-disc ${has && m.playing && id === "vinyl" ? "spin" : ""}" style="${art}"></div><div style="min-width:0"><b class="small" style="display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${has ? esc(m.title) : "Sin reproducción"}</b><span class="muted small">${has ? (m.playing ? "Sonando" : "En pausa") : "Toca para play"}</span></div></div></div>`;
  }
  return `<div class="w"><div class="w-head"><span>${esc(id)}</span></div></div>`;
}
function wireWidgetEvents(grid) {
  const wireOnce = (el, ev, fn) => {
    if (!el || el.dataset["w_" + ev]) return;
    el.dataset["w_" + ev] = "1";
    el.addEventListener(ev, fn);
  };
  const wc = $("#w-city", grid);
  wireOnce(wc, "keydown", async (e) => {
    if (e.key !== "Enter") return;
    const q = e.target.value.trim(); if (!q) return;
    const g = await fetch(`https://geocoding-api.open-meteo.com/v1/search?count=1&language=es&name=${encodeURIComponent(q)}`).then((r) => r.json()).catch(() => ({}));
    const r = g.results && g.results[0]; if (!r) return;
    await act({ a: "set", key: "weather_city", value: { name: r.name, lat: r.latitude, lon: r.longitude } });
    await poll1(); loadWeather(); loadWidgetsData();
  });
  const wgeo = $("#w-geo", grid);
  if (wgeo) wgeo.onclick = async () => { await act({ a: "geolocate" }); weather = null; await poll1(); renderWidgets(true); };
  const wchg = $("#w-chg", grid);
  if (wchg) wchg.onclick = async () => { await act({ a: "set", key: "weather_city", value: null }); weather = null; await poll1(); renderWidgets(true); };
  const wn = $("#w-note", grid);
  wireOnce(wn, "input", (e) => { clearTimeout(e.target._t); e.target._t = setTimeout(() => act({ a: "set", key: "note", value: e.target.value }), 400); });
  const wrem = $("[data-w-rem]", grid);
  wireOnce(wrem, "keydown", (e) => {
    if (e.key !== "Enter") return;
    const p = parseQuickReminder(e.target.value) || { min: 15, text: e.target.value.trim() || "Recordatorio" };
    act({ a: "timer", min: p.min, text: p.text }).then(() => { e.target.value = ""; poll1().then(() => renderWidgets(true)); });
  });
  $$("[data-w-fm]", grid).forEach((b) => (b.onclick = async () => {
    const v = Math.max(5, Math.min(120, (S.focusMin || 25) + (+b.dataset.wFm)));
    await act({ a: "set", key: "focus_min", value: v }); await poll1(); renderWidgets(true);
  }));
  const wf = $("[data-w-focus]", grid);
  if (wf) wf.onclick = () => act({ a: "timer", min: +wf.dataset.wFocus || 25, text: "Enfoque" }).then(() => poll1().then(() => renderWidgets(true)));
  $$("[data-w-untimer]", grid).forEach((b) => (b.onclick = () => act({ a: "untimer", id: b.dataset.wUntimer }).then(() => poll1().then(() => renderWidgets(true)))));
  const wti = $("#w-todo-in", grid);
  wireOnce(wti, "keydown", async (e) => {
    if (e.key !== "Enter" || !e.target.value.trim()) return;
    const next = [...(S.todos || []), { id: String(Date.now()), text: e.target.value.trim(), done: false }];
    await act({ a: "set", key: "todos", value: next }); e.target.value = ""; await poll1(); renderWidgets(true);
  });
  $$("[data-todo-tog]", grid).forEach((r) => (r.onclick = async () => {
    const id = r.dataset.todoTog;
    const next = (S.todos || []).map((t) => t.id === id ? { ...t, done: !t.done } : t);
    await act({ a: "set", key: "todos", value: next }); await poll1(); renderWidgets(true);
  }));
  $$("[data-todo-del]", grid).forEach((b) => (b.onclick = async (e) => {
    e.stopPropagation();
    const id = b.dataset.todoDel;
    const next = (S.todos || []).filter((t) => t.id !== id);
    await act({ a: "set", key: "todos", value: next }); await poll1(); renderWidgets(true);
  }));
  const wci = $("#w-calc-in", grid);
  wireOnce(wci, "input", (e) => { calcExpr = e.target.value; localStorage.setItem("nega.calc", calcExpr); $("#w-calc-out", grid).textContent = safeEval(calcExpr) || "0"; });
  const wpn = $("#w-photo-next", grid);
  if (wpn) wpn.onclick = () => { photoRev++; renderWidgets(true); };
  const wvm = $("[data-w-media]", grid);
  if (wvm) wvm.onclick = () => act({ a: "media", v: "toggle" }).then(() => setTimeout(poll1, 250));
}

/* ---------- recordatorios ---------- */
let timerSig = "";
function renderTimers() {
  const list = S.timers || [];
  const el = $("#timers");
  if (!list.length) { el.innerHTML = `<div class="empty" style="display:flex"><b>Sin recordatorios</b><span>Elige un tiempo a la izquierda. Te aviso aquí y en el móvil.</span></div>`; timerSig = ""; return; }
  const sig = list.map((x) => x.id).join();
  if (sig !== timerSig) {
    timerSig = sig;
    el.innerHTML = list.map((x) => `<div class="timer" data-id="${x.id}"><span class="left"></span><span class="tx">${esc(x.text)}</span><button title="Quitar">${ICON.x}</button></div>`).join("");
    $$(".timer button", el).forEach((b) => (b.onclick = () => act({ a: "untimer", id: b.parentElement.dataset.id }).then(poll1)));
  }
  list.forEach((x) => { const row = $(`.timer[data-id="${x.id}"] .left`, el); if (row) row.textContent = fmt(x.at - Date.now() / 1000); });
}
let _compactTick = 0;
setInterval(() => {
  if (open && tab === "remind") renderTimers();
  if (open || S.island === false || island.classList.contains("slim") || island.classList.contains("hide-max")) return;
  // con aviso, recordatorio o música en marcha se repinta cada segundo; si no, cada 3
  // (el reloj y la temperatura no cambian antes y así la isla queda en reposo)
  const urgent = !!toast || (S.timers || []).length > 0 || !!((S.media || {}).playing);
  _compactTick = (_compactTick + 1) % 3;
  if (urgent || _compactTick === 0) renderCompact();
}, 1000);
function addTimer(min, focus) {
  const text = $("#r-text").value.trim() || (focus ? "Fin del enfoque: descansa " + (S.breakMin || 5) + " min" : "Recordatorio");
  act({ a: "timer", min, text }).then(poll1);
  $("#r-text").value = "";
}
$$("#r-quick button").forEach((b) => (b.onclick = () => addTimer(+b.dataset.m, !!b.dataset.focus)));
$("#r-go").onclick = () => addTimer(+$("#r-min").value || 20);
$("#r-text").addEventListener("keydown", (e) => { if (e.key === "Enter") addTimer(+$("#r-min").value || 20); });

/* ---------- controles ---------- */
let ctrlState = {}, mixerCache = { devices: [] };
async function loadControls() {
  try { ctrlState = await api("/api/local/controls").then((r) => r.json()); } catch {}
}
function renderControls(fetchNow) {
  if (fetchNow) loadControls().then(() => renderControls(false));
  const a = S.audio || {};
  const br = ctrlState.brightness;
  if ($("#c-bright") && br !== null && br !== undefined && document.activeElement !== $("#c-bright") && Date.now() >= ctrlLockUntil) {
    $("#c-bright").value = br; $("#c-brightv").textContent = br + "%";
  } else if ($("#c-brightv") && br == null) { $("#c-brightv").textContent = "--"; }
  if ($("#c-vol") && a.volume !== undefined && document.activeElement !== $("#c-vol")) {
    $("#c-vol").value = a.volume; $("#c-volv").textContent = a.volume + "%";
  }
  const sub = (id, on, yes, no) => { const b = $(id); if (!b) return; b.classList.toggle("on", !!on); b.style.setProperty("--c", b.dataset.col); const s = $("span", b); if (s && yes !== undefined) s.textContent = on ? yes : no; };
  sub("#c-mute", a.muted, "Silenciado", "Con sonido");
  sub("#c-mic", !a.micMuted, "Activado", "Silenciado");
  sub("#c-night", ctrlState.nightlight, "Activada", "Desactivada");
  sub("#c-focus", (S.timers || []).length > 0, "Activado", "Desactivado");
  sub("#c-audio-cycle", true);
  if ($("#c-out-name")) $("#c-out-name").textContent = (a.deviceName || "Salida").replace(/\s*\(.*\)\s*$/, "");
  vslPaint("vs-bright", ctrlState.brightness, ctrlState.brightness == null ? "--" : ctrlState.brightness + "%");
  vslPaint("vs-vol", a.volume, a.muted ? "Silenciado" : (a.volume ?? "--") + "%");
  const pm = ctrlState.powerMode || "balanced";
  $$("#pw-seg button").forEach((b) => b.classList.toggle("on", b.dataset.pw === pm));
}
var ctrlLockUntil = 0;
// envío "fluido": como mucho cada 70 ms mientras arrastras y siempre el último valor al soltar
function throttledSend(el, kind) {
  const now = Date.now();
  clearTimeout(el._t);
  const send = () => { el._last = Date.now(); ctrlLockUntil = Date.now() + 1500; act({ a: kind, v: +el.value }); };
  if (!el._last || now - el._last > 70) send();
  else el._t = setTimeout(send, 70 - (now - el._last));
}
if ($("#c-bright")) $("#c-bright").addEventListener("input", (e) => {
  $("#c-brightv").textContent = e.target.value + "%";
  throttledSend(e.target, "brightness");
});
if ($("#c-vol")) $("#c-vol").addEventListener("input", (e) => {
  $("#c-volv").textContent = e.target.value + "%";
  throttledSend(e.target, "volume");
});
$("#c-mute").onclick = () => act({ a: "mute" }).then(poll1);
$("#c-mic").onclick = () => act({ a: "mic" }).then(poll1);
if ($("#c-bt")) $("#c-bt").onclick = () => act({ a: "open_settings", what: "bluetooth" });
if ($("#c-night")) $("#c-night").onclick = () => act({ a: "nightlight_toggle" });
if ($("#c-focus")) $("#c-focus").onclick = () => {
  const ts = S.timers || [];
  if (ts.length) act({ a: "untimer", id: ts[0].id }).then(poll1);
  else act({ a: "timer", min: S.focusMin || 25, text: "Enfoque" }).then(poll1);
};
if ($("#c-audio-cycle")) $("#c-audio-cycle").onclick = () => act({ a: "audio_cycle" }).then(poll1);
if ($("#c-shot")) $("#c-shot").onclick = () => { setOpen(false); setTimeout(() => act({ a: "key", k: "win+shift+s" }), 220); };
$$("#pw-seg button").forEach((b) => (b.onclick = async () => { await act({ a: "power_mode", v: b.dataset.pw }); loadControls().then(() => renderControls(false)); }));
$$("[data-power]").forEach((b) => { b.onclick = () => act({ a: "power", v: b.dataset.power }); });

/* deslizadores verticales (brillo y volumen) */
function vslPaint(id, v, label) {
  const el = $("#" + id); if (!el || el.dataset.drag || Date.now() < ctrlLockUntil) return;
  el.classList.toggle("off", v == null);
  el.style.setProperty("--v", (v == null ? 0 : v) + "%");
  el.classList.toggle("hi", (v || 0) > 82);
  const lab = $(".vsl-val", el); if (lab) lab.textContent = label;
}
$$(".vsl").forEach((el) => {
  const inp = $("#" + el.dataset.for);
  const setFrom = (e, final) => {
    const r = el.getBoundingClientRect();
    const min = +inp.min || 0, max = +inp.max || 100;
    const v = Math.round(min + (max - min) * Math.min(1, Math.max(0, (r.bottom - e.clientY) / r.height)));
    inp.value = v; el.style.setProperty("--v", v + "%"); $(".vsl-val", el).textContent = v + "%";
    inp.dispatchEvent(new Event(final ? "change" : "input"));
  };
  el.addEventListener("pointerdown", (e) => {
    if (el.classList.contains("off")) return;
    el.dataset.drag = "1"; el.setPointerCapture(e.pointerId); setFrom(e, false);
  });
  el.addEventListener("pointermove", (e) => { if (el.dataset.drag) setFrom(e, false); });
  el.addEventListener("pointerup", (e) => { if (!el.dataset.drag) return; setFrom(e, true); delete el.dataset.drag; });
  el.addEventListener("wheel", (e) => {
    if (el.classList.contains("off")) return;
    e.preventDefault(); const step = (e.deltaY < 0 ? 4 : -4) * (S.invertScroll ? -1 : 1);
    const v = Math.min(+inp.max || 100, Math.max(+inp.min || 0, (+inp.value || 0) + step));
    inp.value = v; el.style.setProperty("--v", v + "%"); $(".vsl-val", el).textContent = v + "%"; inp.dispatchEvent(new Event("input"));
  }, { passive: false });
});

/* ---------- llamadas ---------- */
let callStream = null, micTest = null;
function stopCallCam() {
  if (callStream) { callStream.getTracks().forEach((t) => t.stop()); callStream = null; }
  if ($("#call-video")) { $("#call-video").srcObject = null; $("#call-video").classList.remove("on"); }
  if ($("#call-cam")) $("#call-cam").hidden = true;
  $(".calls-v3") && $(".calls-v3").classList.remove("cam");
}
function stopMicTest() {
  if (!micTest) return;
  micTest.stream.getTracks().forEach((t) => t.stop()); try { micTest.ctx.close(); } catch {}
  clearTimeout(micTest.t); cancelAnimationFrame(micTest.raf); micTest = null;
  if ($("#call-level")) $("#call-level").style.width = "0";
  if ($("#call-mic-test")) $("#call-mic-test").textContent = "Probar";
}
async function renderCalls(fetchNow) {
  const a = S.audio || {};
  $("#call-mic-btn").classList.toggle("red", !!a.micMuted);
  $("#call-mic-lbl").textContent = a.micMuted ? "Micro silenciado" : "Micro activo";
  $("#call-dur").textContent = a.micMuted ? "Clic para activar" : "Clic para silenciar";
  $("#call-title").textContent = "Listo para llamadas";
  if (fetchNow) {
    try { mixerCache = await api("/api/local/audio_mixer").then((r) => r.json()); } catch {}
    const fill = (sel, list) => { if (sel && document.activeElement !== sel) sel.innerHTML = (list || []).map((d) => `<option value="${esc(d.id)}" ${d.default ? "selected" : ""}>${esc(d.name)}</option>`).join("") || "<option>Sin dispositivos</option>"; };
    fill($("#call-out-sel"), mixerCache.devices);
    fill($("#call-in-sel"), mixerCache.inputs);
  }
}
setInterval(() => { if (open && tab === "calls") renderCalls(false); }, 1000);
/* niveles en vivo: halo verde del micro al hablar + barra del micro (abajo) y del sonido (arriba) */
let lvBusy = false, lvMic = 0, lvOut = 0, lvTalkUntil = 0;
async function pollLevels() {
  if (!(open && tab === "calls") || micTest || lvBusy) {
    if (!(open && tab === "calls") && (lvMic || lvOut)) { lvMic = lvOut = 0; paintLevels(); }
    return;
  }
  lvBusy = true;
  try {
    const r = await fetch("/api/local/levels").then((x) => x.json());
    const muted = !!(S.audio || {}).micMuted;
    // subida rápida y caída suave, como un vúmetro
    const m = muted ? 0 : Math.min(1, (r.mic || 0) * 1.6), o = Math.min(1, (r.out || 0) * 1.2);
    lvMic = m > lvMic ? m : lvMic * 0.72;
    lvOut = o > lvOut ? o : lvOut * 0.72;
    if (lvMic > 0.06) lvTalkUntil = Date.now() + 600;
    paintLevels();
  } catch {}
  lvBusy = false;
}
function paintLevels() {
  const btn = $("#call-mic-btn"), wrap = $(".call-mic");
  if (btn) btn.style.setProperty("--lv", lvMic.toFixed(3));
  if (wrap) wrap.classList.toggle("talking", Date.now() < lvTalkUntil);
  const lbl = $("#call-mic-lbl");
  if (lbl && !(S.audio || {}).micMuted) lbl.textContent = Date.now() < lvTalkUntil ? "Te escucho" : "Micro activo";
  if (!micTest && $("#call-level")) $("#call-level").style.width = Math.round(lvMic * 100) + "%";
  if ($("#call-out-level")) $("#call-out-level").style.width = Math.round(lvOut * 100) + "%";
}
/* el vúmetro solo late cuando la pestaña de llamadas está abierta */
setInterval(() => {
  if (open && tab === "calls") pollLevels();
  else if (lvMic || lvOut) { lvMic = lvOut = 0; paintLevels(); }
}, 120);
if ($("#call-mic-btn")) $("#call-mic-btn").onclick = () => act({ a: "mic" }).then(poll1);
if ($("#call-out-sel")) $("#call-out-sel").onchange = (e) => act({ a: "audio_device", id: e.target.value }).then(poll1);
if ($("#call-in-sel")) $("#call-in-sel").onchange = (e) => act({ a: "audio_device", id: e.target.value }).then(poll1);
if ($("#call-test-btn")) $("#call-test-btn").onclick = () => act({ a: "test_beep" });
if ($("#call-mic-test")) $("#call-mic-test").onclick = async () => {
  if (micTest) { stopMicTest(); return; }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
    const ctx = new AudioContext(), an = ctx.createAnalyser(); an.fftSize = 512;
    ctx.createMediaStreamSource(stream).connect(an);
    const buf = new Uint8Array(an.fftSize);
    micTest = { stream, ctx };
    $("#call-mic-test").textContent = "Parar";
    const loop = () => {
      an.getByteTimeDomainData(buf);
      let peak = 0; for (const v of buf) peak = Math.max(peak, Math.abs(v - 128));
      $("#call-level").style.width = Math.min(100, peak / 0.9) + "%";
      micTest && (micTest.raf = requestAnimationFrame(loop));
    };
    loop();
    micTest.t = setTimeout(stopMicTest, 8000);
  } catch { $("#call-mic-test").textContent = "Sin permiso"; }
};
if ($("#call-cam-btn")) $("#call-cam-btn").onclick = async () => {
  $("#call-cam").hidden = false; $(".calls-v3").classList.add("cam");
  $("#call-cam-ph").style.display = ""; $("#call-cam-ph").textContent = "Encendiendo la cámara…";
  try {
    if (callStream) stopCallCam();
    $("#call-cam").hidden = false; $(".calls-v3").classList.add("cam");
    callStream = await navigator.mediaDevices.getUserMedia({ video: { width: { ideal: 640 }, height: { ideal: 360 } }, audio: false });
    const v = $("#call-video");
    v.srcObject = callStream;
    v.muted = true;
    await v.play().catch(() => {});
    v.classList.add("on");
    $("#call-cam-ph").style.display = "none";
    const tr = callStream.getVideoTracks()[0];
    if ($("#call-cam-name")) $("#call-cam-name").textContent = tr ? tr.label.replace(/\s*\([0-9a-f]{4}:[0-9a-f]{4}\)\s*$/i, "") : "";
  } catch (err) {
    const busy = err && /NotReadable|TrackStart|Could not start/i.test(String(err.name || "") + String(err.message || ""));
    $("#call-cam-ph").textContent = busy ? "La cámara la está usando otra app." : (err && err.name === "NotFoundError" ? "No hay ninguna cámara conectada." : "Sin permiso para usar la cámara.");
  }
};
if ($("#call-cam-close")) $("#call-cam-close").onclick = stopCallCam;

/* ---------- lanzador 6 espacios ---------- */
let launcherSig = "";
function renderLauncher() {
  const el = $("#launcher-grid");
  if (!el) return;
  const slots = S.launcherSlots || [];
  /* se repinta cuando cambian los accesos en Ajustes (antes solo al entrar en la pestaña, y salía «Vacío») */
  const sig = JSON.stringify(slots);
  if (sig === launcherSig && el.childElementCount) return;
  launcherSig = sig;
  el.innerHTML = Array.from({ length: 6 }, (_, i) => {
    const s = slots[i] || {};
    const pth = (s.path || "").trim();
    const isUrl = /^https?:\/\//i.test(pth);
    let auto = "";
    if (pth) {
      if (isUrl) { try { auto = new URL(pth).hostname.replace(/^www\./, "").split(".")[0]; auto = auto.charAt(0).toUpperCase() + auto.slice(1); } catch {} }
      else auto = pth.split(/[\\/]/).pop().replace(/\.(exe|lnk|url)$/i, "");
    }
    const nm = (s.label || "").trim() || auto || `Espacio ${i + 1}`;
    if (!pth) return `<button class="lslot empty-slot" data-lslot="${i}"><b>${esc(nm)}</b><span class="muted small">Vacío</span></button>`;
    /* webs: su propio icono (lo descarga Nega de la web y lo guarda); si no hay, la inicial */
    const src = isUrl ? `/api/favicon?slot=${i}&v=${encodeURIComponent(pth)}` : `/api/appicon?p=${encodeURIComponent(pth)}`;
    return `<button class="lslot" data-lslot="${i}" title="${esc(pth)}"><span class="lico"><img src="${src}" alt=""><i>${esc(nm.charAt(0).toUpperCase())}</i></span><b>${esc(nm)}</b></button>`;
  }).join("");
  $$(".lico img", el).forEach((im) => {
    im.onload = () => im.parentElement.classList.add("ok");
    im.onerror = () => { im.style.display = "none"; };
  });
  $$("[data-lslot]", el).forEach((b) => (b.onclick = () => {
    const i = +b.dataset.lslot;
    const cur = (S.launcherSlots || [])[i];
    if (!(cur && cur.path)) { if (host.openSettings) host.openSettings(); return; }
    setOpen(false);
    act({ a: "launcher_run", slot: i });
  }));
}

/* ---------- móvil ---------- */
async function loadFull() {
  try { const full = await api("/api/local/state").then((r) => r.json()); if (full.qrPng) $("#p-qr").src = full.qrPng; renderPhone(full); } catch {}
}
setInterval(() => { if (open && tab === "phone") loadFull(); }, 8000);
function renderPhoneLite() { renderPhone(S); }
/* Con un móvil ya vinculado la pestaña enseña lo que ha mandado (con vista previa), no el QR;
   «Vincular otro móvil» vuelve a enseñar el código. */
let phonePairView = false, phoneSig = "";
$("#p-pair-again").onclick = () => { phonePairView = true; phoneSig = ""; loadFull(); };
let phoneDevCount = -1;
function renderPhone(s) {
  const nDev = (s.devices || []).length;
  if (phoneDevCount >= 0 && nDev > phoneDevCount) phonePairView = false;   // se acaba de vincular: fuera el QR
  phoneDevCount = nDev;
  const linked = nDev > 0;
  const showPair = !linked || phonePairView;
  $("#p-linked").style.display = showPair ? "none" : "";
  $("#p-pair").style.display = showPair ? "" : "none";
  if (!showPair) {
    const names = (s.devices || []).map((d) => d.name).join(", ");
    $("#p-linked-sub").textContent = `${names}${s.connected ? " · conectado" : ""}. Lo que envíes desde el móvil sale aquí: arrástralo fuera o doble clic para abrir.`;
    const files = rxFiles().map((f) => ({ ...f, tag: "" }));
    const sig = files.map((f) => f.name + f.size).join("|");
    const el = $("#p-files");
    if (sig !== phoneSig || !el.childElementCount) {
      phoneSig = sig;
      if (!files.length) {
        el.className = "shelf empty-drop";
        el.innerHTML = `${ICON.drop}<b>Aún no has enviado nada</b><span>En el móvil: pestaña Archivos → Enviar al PC</span>`;
      } else {
        el.className = "shelf"; el.innerHTML = "";
        files.forEach((f) => el.appendChild(fileTile(f)));
      }
    }
    return;
  }
  const lanOn = !!s.lanEnabled;
  $("#p-qr").style.display = lanOn ? "" : "none";
  $("#p-code").textContent = lanOn ? (s.code || "").replace(/(\d{3})(\d{3})/, "$1 $2") : "LAN OFF";
  $("#p-url").textContent = lanOn ? (s.url || "").split("#")[0] : "Acceso Wi-Fi desactivado (solo 127.0.0.1). Actívalo en Ajustes → Móvil.";
  $("#p-devs").innerHTML = (s.devices || []).map((d) => `<span class="chip">📱 ${esc(d.name)}</span>`).join("") + `<span class="chip">${s.connected || 0} conectado(s)</span>`;
  const rec = s.receivedFiles || [];
  $("#p-rec-h").style.display = rec.length ? "" : "none";
  $("#p-rec").innerHTML = rec.slice(0, 8).map((f) => `<button data-n="${esc(f.name)}" title="Abrir">${esc(f.name)}</button>`).join("");
  $$("#p-rec button").forEach((b) => (b.onclick = () => act({ a: "openfile", area: "received", name: b.dataset.n })));
}

/* ---------- ajustes ---------- */
function renderSettings() {
  const mark = (id, v) => $$(`#${id} button`).forEach((b) => b.classList.toggle("on", b.dataset.v === String(v)));
  mark("s-dock", S.dock ? 1 : 0);
  mark("s-theme", S.theme || "negro"); mark("s-mode", S.mode || "muesca"); mark("s-pos", S.islandPos || "centro"); mark("s-lyrics", S.lyrics ? 1 : 0); mark("s-clock", S.clock24 || "sistema");
  const hk = S.hotkeys || {};
  $("#s-hk").textContent = `${hk.mic || "-"} micro · ${hk.play || "-"} play/pausa · ${hk.island || "-"} mostrar/ocultar`;
  const upd = S.update && S.update.available;
  const su = $("#s-upd");
  if (su) { su.style.display = upd ? "" : "none"; if (upd) su.textContent = `Actualizar (${S.update.count || 1})`; }
  /* «Novedades» solo mientras hay una versión nueva esperando; después desaparece */
  const sn = $("#s-news");
  if (sn) sn.style.display = upd ? "" : "none";
}
const setCfg = (key, value) => act({ a: "set", key, value }).then(poll1);
$$("#s-theme button").forEach((b) => (b.onclick = () => setCfg("theme", b.dataset.v)));
$$("#s-mode button").forEach((b) => (b.onclick = () => setCfg("mode", b.dataset.v)));
$$("#s-pos button").forEach((b) => (b.onclick = () => act({ a: "island", pos: b.dataset.v }).then(poll1)));
$$("#s-dock button").forEach((b) => (b.onclick = () => act({ a: "dock", on: b.dataset.v === "1" }).then(poll1)));
$$("#s-lyrics button").forEach((b) => (b.onclick = () => setCfg("lyrics", b.dataset.v === "1")));
$$("#s-clock button").forEach((b) => (b.onclick = () => setCfg("clock", b.dataset.v)));
$("#s-panel").onclick = () => { setOpen(false); if (host.openSettings) host.openSettings(); else act({ a: "openpanel" }); };
if ($("#s-news")) $("#s-news").onclick = () => {
  try { localStorage.setItem("aj.s", "update"); localStorage.setItem("aj.news", "1"); } catch {}
  setOpen(false); if (host.openSettings) host.openSettings(); else act({ a: "openpanel" });
};
if ($("#s-upd")) $("#s-upd").onclick = () => { setOpen(false); if (host.openSettings) host.openSettings(); else act({ a: "openpanel" }); };
$("#s-hide").onclick = () => { setOpen(false); act({ a: "island", on: false }); };
$("#s-quit").onclick = () => act({ a: "quit" });

$("#tabs").addEventListener("wheel", (e) => {
  if (!open) return;
  const vis = $$("#tabs button[data-tab]").filter((b) => b.style.display !== "none" && b.dataset.tab !== "settings").map((b) => b.dataset.tab);
  if (vis.length < 2) return;
  const dir = ((e.deltaY || e.deltaX) > 0 ? 1 : -1) * (S.invertScroll ? -1 : 1);
  const idx = (vis.indexOf(tab) + dir + vis.length) % vis.length;
  showTab(vis[idx]);
}, { passive: true });
let lightHover = false, lightAlpha = 0.25, lightAlphaTarget = 0.25, lightRaf = 0;
function syncLightGradient() {
  const l0 = $("#ng-l0"), l1 = $("#ng-l1"), l2 = $("#ng-l2");
  if (!l0 || !l1 || !l2) return;
  const inten = Math.max(0, Math.min(100, Number(S.glassIntensity ?? 22))) / 100;
  const gc = S.glassColor || "#ffffff";
  l0.setAttribute("stop-color", gc); l1.setAttribute("stop-color", gc); l2.setAttribute("stop-color", gc);
  const k = lightAlpha;
  l0.setAttribute("stop-opacity", ((0.22 + inten * 0.65) * k + 0.08 * (1 - k)).toFixed(3));
  l1.setAttribute("stop-opacity", ((0.09 + inten * 0.28) * k + 0.07 * (1 - k)).toFixed(3));
  l2.setAttribute("stop-opacity", (0.07 + inten * 0.14).toFixed(3));
}
function stepLightFade() {
  lightRaf = 0;
  lightAlpha += (lightAlphaTarget - lightAlpha) * 0.14;
  if (Math.abs(lightAlphaTarget - lightAlpha) < 0.01) lightAlpha = lightAlphaTarget;
  syncLightGradient();
  if (Math.abs(lightAlphaTarget - lightAlpha) >= 0.01) lightRaf = requestAnimationFrame(stepLightFade);
}
/* El reflejo sigue al ratón. Con ratones de 1000 Hz llegan cientos de eventos por segundo:
   antes cada uno medía la isla y repintaba el degradado (tirones al pasar por encima).
   Ahora se guarda la última posición y se pinta como mucho una vez por fotograma. */
let hoverEv = null, hoverRaf = 0;
function paintHover() {
  hoverRaf = 0;
  const e = hoverEv;
  if (!e) return;
  hoverEv = null;
  const nl = $("#notch-light");
  if (nl) {
    const r = island.getBoundingClientRect();
    const svgLeft = (island.dataset.mode === "flotante" || island.classList.contains("slim") || island.classList.contains("ghost") || S.islandPos === "borde_izq" || S.islandPos === "borde_der") ? 0 : -14;
    nl.setAttribute("cx", String(Math.round(e.x - r.left - svgLeft)));
    nl.setAttribute("cy", String(Math.round(e.y - r.top)));
  }
  const trg = e.trg;
  if (trg) {
    const tr = trg.getBoundingClientRect();
    trg.style.setProperty("--mx", `${Math.round(e.x - tr.left)}px`);
    trg.style.setProperty("--my", `${Math.round(e.y - tr.top)}px`);
  }
}
island.addEventListener("pointermove", (e) => {
  if (!lightHover || lightAlphaTarget !== 1.0) {
    lightHover = true;
    lightAlphaTarget = 1.0;
    if (!lightRaf) lightRaf = requestAnimationFrame(stepLightFade);
  }
  const trg = e.target.closest ? e.target.closest(".chips button, .tile, #tabs button, button.primary, .wcard, .rem-row, .clip-item, .file") : null;
  hoverEv = { x: e.clientX, y: e.clientY, trg };
  if (!hoverRaf) hoverRaf = requestAnimationFrame(paintHover);
}, { passive: true });
island.addEventListener("pointerleave", () => {
  lightHover = false;
  lightAlphaTarget = 0.22;
  if (!lightRaf) lightRaf = requestAnimationFrame(stepLightFade);
});

window.__openTab = (t) => {
  host.visible(true);
  host.focus(true);
  setOpen(true, t || "notifs");
  showTab(t || "notifs");
  poll1();
};
window.addEventListener("blur", () => {
  if (!open) return;
  const tag = document.activeElement ? document.activeElement.tagName : "";
  if (tag === "SELECT" || tag === "INPUT" || tag === "TEXTAREA") return;
  if (document.querySelector(".nreply.busy")) return; // respondiendo un WhatsApp de fondo: la isla sigue abierta
  setOpen(false);
});
window.addEventListener("keydown", (e) => { if (e.key === "Escape" && open) setOpen(false); });
/* si la burbuja cambia de ancho (canción larga → corta, abrir/cerrar…), se vuelve a medir
   el texto y la marquesina se ajusta a lo que sobra de verdad */
try {
  const cText = $("#c-text");
  if (cText) new ResizeObserver(() => fitCompactLine(cText)).observe(cText);
  /* la fuente elegida (Nunito, Quicksand…) llega después: se vuelve a medir el título */
  if (cText && document.fonts) {
    document.fonts.addEventListener("loadingdone", () => fitCompactLine(cText));
    document.fonts.ready.then(() => fitCompactLine(cText));
  }
} catch {}
wakeNotch(400);
poll();
signalInteractive();
reportState("interactive");
setTimeout(() => shape(false), 600);

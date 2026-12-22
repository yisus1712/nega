"""Servidor local: sirve la app del móvil y el panel, y recibe órdenes."""
import asyncio
import json
import math
import logging
import os
import re
import secrets
import sys
import threading
import time
import urllib.parse
import webbrowser
from pathlib import Path

import segno
from aiohttp import WSMsgType, web

from . import (
    activity, audio, camera, camsetup, clip, local_agent, localca, localtls, lyrics, media, notif, obs,
    startmenu, store as _store_mod, system, taskbar, tls, updater, widgets_data, winput, wol,
)
from .store import SAFE_MACRO_PRESETS, Store

from . import __version__ as VERSION

WEB = Path(__file__).resolve().parent.parent / "web"
ROOT = WEB.parent
ANDROID_APK = ROOT / "android" / "Nega-Android.apk"
ANDROID_META = ROOT / "android" / "latest.json"
CODE_TTL = 300
_LOCAL_CSP = (
    "default-src 'self'; "
    "script-src 'self' 'unsafe-inline'; "
    "style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data: blob:; "
    "font-src 'self' data:; "
    "connect-src 'self' ws: wss: http://127.0.0.1:* ws://127.0.0.1:* https://api.open-meteo.com https://geocoding-api.open-meteo.com; "
    "object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
)
_LAN_CSP = (
    "default-src 'self'; "
    "script-src 'self' 'unsafe-inline'; "
    "style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data: blob:; "
    "font-src 'self' data:; "
    "connect-src 'self' ws: wss:; "
    "object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
)
_BLOCKED_CLIP_EXTS = {
    ".exe", ".msi", ".bat", ".cmd", ".ps1", ".psm1", ".vbs", ".vbe",
    ".js", ".jse", ".wsf", ".wsh", ".dll", ".scr", ".lnk", ".reg", ".hta",
}


def _safe_remote_clip_path(p: Path, store_obj: Store) -> bool:
    """Un móvil solo descarga archivos del portapapeles desde carpetas de usuario seguras."""
    try:
        rp = p.resolve(strict=True)
    except Exception:
        return False
    if not rp.is_file() or rp.suffix.lower() in _BLOCKED_CLIP_EXTS:
        return False
    try:
        if rp.stat().st_size > 128 * 1024 * 1024:
            return False
    except OSError:
        return False
    home = Path.home()
    roots = [
        home / "Desktop", home / "Downloads", home / "Documents",
        home / "Pictures", home / "Music", home / "Videos",
        Path(store_obj.shelf), Path(store_obj.received),
    ]
    for r in roots:
        try:
            rr = r.resolve(strict=False)
            if rp == rr or rp.is_relative_to(rr):
                return True
        except Exception:
            continue
    return False


# Puertos propios de NEGA en 127.0.0.1: una página de OTRO servidor local (p. ej. un
# servidor de desarrollo en localhost:3000) no puede mandar órdenes a NEGA.
_LOCAL_PORTS = set()


def _is_local(req):
    if req.remote not in ("127.0.0.1", "::1"):
        return False
    host = (req.headers.get("Host") or "").split(":")[0].strip("[]").lower()
    if host and host not in ("127.0.0.1", "localhost", "::1"):
        return False
    if req.headers.get("Sec-Fetch-Site") == "cross-site":
        return False
    org = req.headers.get("Origin")
    if org:
        try:
            u = urllib.parse.urlparse(org)
            oh = (u.hostname or "").lower()
            if u.scheme not in ("http", "https") or oh not in ("127.0.0.1", "localhost", "::1"):
                return False
            if _LOCAL_PORTS and (u.port or (443 if u.scheme == "https" else 80)) not in _LOCAL_PORTS:
                return False
        except Exception:
            return False
    return True


def _safe_name(name):
    name = str(name)
    if "%" in name:
        name = urllib.parse.unquote(name)
    name = Path(str(name).replace("\\", "/")).name
    name = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", name).strip(" .")
    return (name or "archivo")[:150]


def _unique(path):
    if not path.exists():
        return path
    stem, suf = path.stem, path.suffix
    for i in range(1, 10000):
        p = path.with_name(f"{stem} ({i}){suf}")
        if not p.exists():
            return p
    return path.with_name(f"{stem}-{secrets.token_hex(3)}{suf}")


def _listdir(d, with_media_info=False):
    out = []
    for p in d.iterdir():
        if p.is_file():
            st = p.stat()
            item = {"name": p.name, "size": st.st_size, "mtime": st.st_mtime}
            if with_media_info:
                info = system.media_file_info(str(p))
                if info:
                    item["mediaInfo"] = info
            out.append(item)
    return sorted(out, key=lambda f: -f["mtime"])


_UNSAFE_INLINE_EXTS = {".html", ".htm", ".svg", ".xhtml", ".xml", ".js", ".mjs", ".swf"}


def _file_response(path, inline=False):
    allow_inline = bool(inline) and Path(path).suffix.lower() not in _UNSAFE_INLINE_EXTS
    disp = "inline" if allow_inline else "attachment"
    q = urllib.parse.quote(path.name)
    return web.FileResponse(path, headers={
        "Content-Disposition": f"{disp}; filename*=UTF-8''{q}",
        "X-Content-Type-Options": "nosniff",
        "Cache-Control": "no-store"})



_FOTO_CUENTA = {"t": 0.0, "ruta": ""}


def _foto_cuenta() -> str:
    """Ruta de la foto de perfil de la cuenta de Windows ("" si no tiene). Windows la guarda en
    HKLM\\...\\AccountPicture\\Users\\<SID> en varios tamaños; se usa la de 192 px (o la mayor que haya).
    Se recalcula cada minuto por si el usuario la cambia."""
    now = time.time()
    if now - _FOTO_CUENTA["t"] < 60:
        return _FOTO_CUENTA["ruta"]
    ruta = ""
    try:
        import ctypes
        import winreg
        from ctypes import wintypes
        adv, k32 = ctypes.windll.advapi32, ctypes.windll.kernel32
        k32.GetCurrentProcess.restype = wintypes.HANDLE
        adv.OpenProcessToken.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.POINTER(wintypes.HANDLE)]
        adv.GetTokenInformation.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
        adv.ConvertSidToStringSidW.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.LPWSTR)]
        k32.LocalFree.argtypes = [ctypes.c_void_p]
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        tok = wintypes.HANDLE()
        if adv.OpenProcessToken(k32.GetCurrentProcess(), 0x0008, ctypes.byref(tok)):
            try:
                n = wintypes.DWORD()
                adv.GetTokenInformation(tok, 1, None, 0, ctypes.byref(n))
                buf = ctypes.create_string_buffer(n.value)
                if adv.GetTokenInformation(tok, 1, buf, n, ctypes.byref(n)):
                    psid = ctypes.cast(buf, ctypes.POINTER(ctypes.c_void_p))[0]
                    txt = wintypes.LPWSTR()
                    if adv.ConvertSidToStringSidW(ctypes.c_void_p(psid), ctypes.byref(txt)):
                        sid = txt.value
                        k32.LocalFree(ctypes.cast(txt, ctypes.c_void_p))
                        clave = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users" + "\\" + sid
                        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, clave) as k:
                            for nombre in ("Image192", "Image208", "Image240", "Image448", "Image96", "Image64"):
                                try:
                                    v = winreg.QueryValueEx(k, nombre)[0]
                                except OSError:
                                    continue
                                if v and os.path.isfile(v):
                                    ruta = v
                                    break
            finally:
                k32.CloseHandle(tok)
    except Exception:
        ruta = ""
    _FOTO_CUENTA.update(t=now, ruta=ruta)
    return ruta

def cfg_orden(cfg):
    """Orden de la barra guardado, solo textos."""
    v = cfg.get("dock_order")
    return [x for x in v if isinstance(x, str)] if isinstance(v, list) else []


def _silencios(v):
    """Apps silenciadas que siguen vigentes: {app: hasta cuándo}."""
    ahora = time.time()
    return {str(k): t for k, t in (v.items() if isinstance(v, dict) else ())
            if isinstance(t, (int, float)) and ahora < t < ahora + 8 * 86400}


def _recordatorio_vale(t, now):
    """Uno guardado a medias o con una hora imposible no puede impedir que Nega arranque."""
    try:
        return bool(t["id"]) and now < float(t["at"]) < now + 2 * 366 * 86400
    except (TypeError, ValueError, KeyError):
        return False


def _leer_json(t):
    """Como json.loads, pero NaN e Infinity entran como nulo: ningún navegador sabe leerlos después."""
    return json.loads(t, parse_constant=lambda _c: None)


class Server:
    def __init__(self):
        self.store = Store()
        cfg = self.store.config
        taskbar.set_trace(bool(cfg.get("taskbar_trace", False)))
        self.port = int(cfg["port"])
        _LOCAL_PORTS.add(self.port)
        self.lan_port = int(cfg.get("lan_port", self.port + 1))
        self.cam_port = self.port + 1          # HTTPS solo para la cámara (iOS lo exige)
        self.cam = camera.CameraBridge()
        self._cam_site = None
        self.ips = system.local_ips()
        persist_p = str(self.store.APPDATA / "clip.json") if hasattr(self.store, "APPDATA") else None
        if not persist_p:
            from . import store as _st
            persist_p = str(_st.APPDATA / "clip.json")
        self.clip = clip.History(
            limit=int(cfg.get("clip_limit", 30)),
            hours=int(cfg.get("clip_hours", 0)),
            persist_path=persist_p if cfg.get("clip_persist") else None,
        )
        self.clip.start()
        self.clients = set()
        self.local_clients = set()
        self.state = {
            "media": None, "stats": system.stats(), "audio": {}, "line": "", "timers": [],
            "obs": {}, "controls": {}, "nightlightWarn": "", "fgExe": "", "fgFull": False,
        }
        self.like = {"n": 0, "ok": False}  # última vez que se pulsó el corazón de la isla
        self.lyrics = None
        now = time.time()
        saved_timers = [t for t in (cfg.get("timers") or []) if _recordatorio_vale(t, now)]
        self.timers = saved_timers
        self.state["timers"] = self.timers
        self.tiles = {}
        self._ring_until = 0.0
        self._ring_last = 0.0
        self._pair_lock_until = 0.0
        self._pair_fails_by_ip = {}
        self._lan_runner = None
        self._lan_site = None
        self._lan_retry_task = None
        self._boot_runner = None
        self._boot_site = None
        self._bootstrap_ready = False
        self.bootstrap_port = int(cfg.get("bootstrap_port", self.port + 3) or (self.port + 3))
        if self.bootstrap_port in (self.lan_port, self.cam_port):
            self.bootstrap_port = max(self.lan_port, self.cam_port) + 1
        self.lan_error = ""
        self._seen_shots = set()
        self._last_bt = None
        self._disp_cache = {"t": 0.0, "val": []}
        self._stats_demand_until = 0.0
        self.notifs = notif.Watcher(self._on_notif)
        try:
            self.notifs.cleared_at = float(self.store.config.get("notifs_cleared_at", 0) or 0)
        except (TypeError, ValueError):
            pass
        try:
            self.notifs.cleared_keys = set(self.store.config.get("notifs_cleared_keys", []))
        except (TypeError, ValueError):
            self.notifs.cleared_keys = set()

        def _save_cleared(t, keys):
            self.store.config["notifs_cleared_at"] = t
            self.store.config["notifs_cleared_keys"] = list(keys)[-200:]
            self.store.save_config()
        self.notifs.on_clear = _save_cleared
        self.unread = {}
        self._last_locks = system.key_locks()
        self.quit_requested = False
        # Las ventanas (isla + docks) avisan aqui cuando ya tienen datos pintados.
        # La barra de Windows no se oculta hasta que esten todas.
        self.windows_ready = threading.Event()
        self.startup_metrics = {}
        self._auto_upd_at = None
        self._auto_upd_running = False
        self.on_quit = None
        self.on_hotkeys_reload = None
        self.events = []
        self.event_n = 0
        self.loop = None
        self.island_on = bool(cfg.get("island", True))
        self.local_agent = local_agent.LocalAgentManager(self.store, broadcast_fn=self.broadcast)
        self.state["update"] = updater.cached_status()
        # contadores para el perfilado (GET/DELETE no cambian nada, solo cuentan)
        self._perf = {"t0": time.time(), "http": 0, "ws": 0, "paths": {}}
        self.new_code()
        # instantanea visual inicial (sin secretos)
        try:
            self.save_visual_snapshot()
        except Exception:
            pass

    # ---------- vinculación ----------
    def new_code(self):
        self.code = f"{secrets.randbelow(10**6):06d}"
        self.code_exp = time.time() + CODE_TTL
        self.fails = 0

    def current_code(self):
        if time.time() > self.code_exp:
            self.new_code()
        return self.code

    def pair_url(self, ip=None):
        """QR directo a la app HTTPS: Safari avisa una vez y el usuario acepta."""
        return self.pair_url_https(ip)

    def pair_url_https(self, ip=None):
        host = ip or (self.ips[0] if self.ips else "127.0.0.1")
        return f"https://{host}:{self.lan_port}/#pair={self.current_code()}"

    def lyrics_on(self):
        return bool(self.store.config.get("lyrics", False))

    async def _audio_state(self):
        try:
            m = self.state.get("media") or {}
            return await asyncio.get_running_loop().run_in_executor(
                None, audio.state, str(m.get("app") or ""), str(m.get("exe") or ""), bool(m),
            )
        except Exception:
            return {}

    def _save_timers(self):
        self.store.config["timers"] = list(self.timers)
        self.store.save_config()

    def add_timer(self, minutes, text):
        m = float(minutes)
        # sin tope, un número enorme acababa en «Infinity»: la isla y el móvil no saben leerlo y se
        # quedaban sin datos (y se guardaba, así que ni reiniciando)
        if not math.isfinite(m):
            raise ValueError("Tiempo no válido")
        dur = min(max(0.1, m), 60 * 24 * 365) * 60
        t = {"id": secrets.token_hex(4), "at": time.time() + dur, "dur": dur,
             "text": str(text or "Temporizador")[:80]}
        self.timers.append(t)
        self.timers.sort(key=lambda x: x["at"])
        self.state["timers"] = self.timers
        self._save_timers()
        return t

    def notify(self, text, quiet=False):
        self.event_n += 1
        ev = {"time": time.time(), "text": text}
        if quiet:
            ev["quiet"] = True
        self.events.append(ev)
        self.events = self.events[-30:]

    def guard(self, req):
        if _is_local(req) and not req.get("is_lan_site") and not req.secure:
            return {
                "id": "local", "name": "Este PC",
                "perms": {"control": True, "screen": True, "files": True,
                          "clipboard": True, "macros_edit": True, "power": True},
            }
        if not self.store.config.get("lan_enabled", False):
            raise web.HTTPForbidden(text="Acceso móvil LAN desactivado en Nega")
        host = (req.headers.get("Host") or "").split(":")[0].strip("[]").lower()
        if req.remote in ("127.0.0.1", "::1") and not req.get("is_lan_site") and not req.secure and host and host not in ("127.0.0.1", "localhost", "::1"):
            raise web.HTTPForbidden(text="Host no permitido")
        tok = req.headers.get("X-Token") or req.cookies.get("nega") or req.query.get("t")
        dev = self.store.check(tok)
        if not dev:
            raise web.HTTPUnauthorized(text="Este móvil no está vinculado o su sesión caducó")
        return dev

    def require_perm(self, req, perm: str):
        dev = self.guard(req)
        if dev.get("id") != "local" and not (dev.get("perms") or {}).get(perm, False):
            raise web.HTTPForbidden(text=f"Permiso requerido en este PC: {perm}")
        return dev

    def local_only(self, req):
        if req.get("is_lan_site") or req.secure or not _is_local(req):
            raise web.HTTPForbidden(text="Solo desde este PC")

    # ---------- páginas ----------
    async def page_phone(self, req):
        """Página del móvil. Lleva dentro los puertos para ofrecer la dirección segura y el APK."""
        html = (WEB / "phone" / "index.html").read_text(encoding="utf-8")
        html = (html.replace("__LAN_PORT__", str(self.lan_port))
                    .replace("__BOOT_PORT__", str(self.bootstrap_port)))
        return web.Response(text=html, content_type="text/html", headers={
            "Cache-Control": "no-cache", "X-Robots-Tag": "noindex"})

    def android_version(self):
        """Versión del APK que hay en android\\."""
        try:
            return str(json.loads(ANDROID_META.read_text(encoding="utf-8-sig")).get("versionName") or "1.0.0")
        except Exception:
            return "1.0.0"

    async def page_android(self, req):
        """Página para bajar la app de Android. Se abre desde la pantalla de instalar del móvil."""
        page = WEB / "phone" / "android.html"
        if not page.is_file():
            raise web.HTTPNotFound()
        host = self.ips[0] if self.ips else req.host
        html = (page.read_text(encoding="utf-8")
                .replace("__PAIR_CODE__", self.current_code())
                .replace("__APP_URL__", f"https://{host}:{self.lan_port}/")
                .replace("__VERSION__", self.android_version()))
        return web.Response(text=html, content_type="text/html", headers={
            "Cache-Control": "no-store", "X-Robots-Tag": "noindex"})

    async def page_android_apk(self, req):
        if not ANDROID_APK.is_file():
            raise web.HTTPNotFound(text="Todavía no hay app de Android compilada")
        return web.FileResponse(ANDROID_APK, headers={
            "Content-Type": "application/vnd.android.package-archive",
            "Content-Disposition": 'attachment; filename="Nega-Android.apk"',
            "Cache-Control": "no-store"})

    async def api_android_latest(self, req):
        """La app mira aquí si hay una versión nueva del APK."""
        if not ANDROID_APK.is_file():
            return web.json_response({"versionCode": 0, "versionName": "", "apk": ""},
                                     headers={"Cache-Control": "no-store"})
        meta = {}
        try:
            meta = json.loads(ANDROID_META.read_text(encoding="utf-8-sig"))
        except Exception:
            meta = {}
        meta.setdefault("versionCode", 1)
        meta.setdefault("versionName", "1.0.0")
        meta["apk"] = "/android/Nega-Android.apk"
        meta["version"] = VERSION
        return web.json_response(meta, headers={"Cache-Control": "no-store"})

    async def page_ca_profile(self, req):
        """Perfil de iPhone con la autoridad local (quita el aviso de sitio no seguro)."""
        body = await asyncio.get_running_loop().run_in_executor(None, localca.mobileconfig)
        return web.Response(body=body, headers={
            "Content-Type": "application/x-apple-aspen-config",
            "Content-Disposition": 'attachment; filename="Nega.mobileconfig"',
            "Cache-Control": "no-store"})

    async def page_ca_cert(self, req):
        """La misma autoridad en formato .crt para Android."""
        body = await asyncio.get_running_loop().run_in_executor(None, localca.ca_der)
        return web.Response(body=body, headers={
            "Content-Type": "application/x-x509-ca-cert",
            "Content-Disposition": 'attachment; filename="Nega.crt"',
            "Cache-Control": "no-store"})

    async def page_ca_fingerprint(self, req):
        fp = await asyncio.get_running_loop().run_in_executor(None, localca.fingerprint)
        return web.json_response({"sha256": fp, "short": fp[:16].upper()},
                                 headers={"Cache-Control": "no-store"})

    async def page_bootstrap(self, req):
        """Página HTTP mínima: solo perfil, huella e instrucciones. No hay rutas de la app."""
        html = (WEB / "phone" / "bootstrap.html").read_text(encoding="utf-8")
        fp = await asyncio.get_running_loop().run_in_executor(None, localca.fingerprint)
        html = html.replace("__LAN_PORT__", str(self.lan_port)).replace("__CA_FP__", fp)
        return web.Response(text=html, content_type="text/html", headers={
            "Cache-Control": "no-store", "X-Robots-Tag": "noindex"})

    async def page_manifest(self, req):
        """Manifest de la app. Con ?t= (la llave del propio móvil) la app instalada abre ya vinculada."""
        tok = req.query.get("t", "")
        start = "/"
        if tok and self.store.check(tok):
            start = "/#t=" + tok
        return web.json_response({
            "name": "Nega · control del PC", "short_name": "Nega",
            "description": "Controla tu PC desde el móvil y pasa archivos entre los dos, por tu Wi-Fi.",
            "lang": "es", "dir": "ltr",
            "start_url": start, "scope": "/", "id": "/",
            "display": "standalone", "display_override": ["standalone", "minimal-ui"],
            "orientation": "portrait",
            "background_color": "#0B0D10", "theme_color": "#0B0D10",
            "categories": ["utilities", "productivity"],
            "icons": [{"src": "/static/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
                      {"src": "/static/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
                      {"src": "/static/maskable-192.png", "sizes": "192x192", "type": "image/png", "purpose": "maskable"},
                      {"src": "/static/maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}],
        }, content_type="application/manifest+json", headers={"Cache-Control": "no-store"})

    async def page_sw(self, req):
        return web.FileResponse(WEB / "phone" / "sw.js", headers={
            "Cache-Control": "no-cache", "Content-Type": "text/javascript"})

    async def page_island(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "island" / "index.html", headers={"Cache-Control": "no-cache"})

    async def page_start(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "start" / "index.html", headers={"Cache-Control": "no-cache"})

    DEFAULT_START = ["microsoft store", "configuración", "fotos", "whatsapp", "paint", "bloc de notas",
                     "explorador de archivos", "brave", "discord", "spotify", "steam", "calculadora", "outlook", "obs studio"]

    async def local_startapps(self, req):
        self.local_only(req)
        apps = await asyncio.get_running_loop().run_in_executor(None, startmenu.apps)
        cfg = self.store.config
        by_id = {a["id"]: a for a in apps}
        if "start_pins" not in cfg and apps:
            names = {a["name"].lower(): a["id"] for a in apps}
            cfg["start_pins"] = [names[n] for n in self.DEFAULT_START if n in names]
            self.store.save_config()
            self._notify_cfg()
        pinned = [by_id[i] for i in cfg.get("start_pins", []) if i in by_id]
        usage = cfg.get("start_usage", {})
        recent = [by_id[i] for i, _ in sorted(usage.items(), key=lambda kv: -kv[1]) if i in by_id][:6]
        return web.json_response({"apps": apps, "pinned": pinned, "recent": recent,
                                  "user": os.environ.get("USERNAME", ""),
                                  "avatar": "/api/local/avatar" if _foto_cuenta() else "",
                                  "avatarPath": _foto_cuenta(),
                                  "theme": cfg.get("theme", "negro"),
                                  "accent": cfg.get("accent", "#eef3f8")})

    async def local_avatar(self, req):
        """La foto de la cuenta de Windows (la del inicio de sesión) para el menú de Inicio."""
        self.local_only(req)
        ruta = _foto_cuenta()
        if not ruta:
            raise web.HTTPNotFound()
        return web.FileResponse(ruta, headers={"Cache-Control": "no-cache"})

    async def page_ajustes(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "ajustes" / "index.html", headers={"Cache-Control": "no-cache"})

    async def page_agent(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "agent" / "index.html", headers={"Cache-Control": "no-cache"})

    async def local_agent_state(self, req):
        self.local_only(req)
        return web.json_response({"state": self.local_agent.status()})

    async def local_agent_cmd(self, req):
        self.local_only(req)
        d = await req.json()
        a = str(d.get("a") or "")
        if a == "ask":
            res = await self.local_agent.send(str(d.get("prompt") or ""))
            return web.json_response({"ok": True, **res, "state": self.local_agent.status()})
        elif a == "approve":
            ok = str(d.get("decision") or "approve") == "approve"
            res = await self.local_agent.approve(ok)
            return web.json_response({"ok": True, **res, "state": self.local_agent.status()})
        elif a == "job_resolve":
            res = await self.local_agent.resolve_job(str(d.get("choice") or "skip"))
            return web.json_response({"ok": True, **res, "state": self.local_agent.status()})
        elif a in ("reset", "new_chat"):
            self.local_agent.clear_chat()
            return web.json_response({"ok": True, "state": self.local_agent.status()})
        elif a == "save_ai":
            prov = str(d.get("provider") or "gemini").strip().lower()
            if prov in ("gemini", "groq", "custom", "local"):
                self.store.config["notch_ai_provider"] = prov
            if "key" in d:
                k = str(d.get("key") or "").strip()
                # No sobrescribir si el usuario no tocó la máscara
                if not k.startswith("••••"):
                    self.store.config["notch_ai_key"] = k[:300]
            if "model" in d:
                self.store.config["notch_ai_model"] = str(d.get("model") or "").strip()[:120]
            if "url" in d:
                self.store.config["notch_ai_url"] = str(d.get("url") or "").strip()[:300]
            self.store.save_config()
            self._notify_cfg()
            return web.json_response({"ok": True, "state": self.local_agent.status()})
        return web.json_response({"ok": True, "state": self.local_agent.status()})

    async def local_wol(self, req):
        self.local_only(req)
        cfg = self.store.config
        if req.method == "GET":
            info = await asyncio.get_running_loop().run_in_executor(None, wol.primary_network_info)
            return web.json_response({
                **info,
                "savedMac": cfg.get("wol_mac", ""),
                "savedBroadcast": cfg.get("wol_broadcast", ""),
                "alexaWebhook": cfg.get("alexa_webhook_url", ""),
            })
        d = await req.json()
        a = str(d.get("a") or "send")
        if a == "save":
            cfg["wol_mac"] = str(d.get("mac") or "").strip()[:32]
            cfg["wol_broadcast"] = str(d.get("broadcast") or "").strip()[:64]
            cfg["alexa_webhook_url"] = str(d.get("webhook") or "").strip()[:400]
            self.store.save_config()
            self._notify_cfg()
            return web.json_response({"ok": True})
        if a == "ready":
            res = await asyncio.get_running_loop().run_in_executor(None, wol.readiness)
            return web.json_response(res)
        if a == "prepare":
            ok = await asyncio.get_running_loop().run_in_executor(
                None, wol.request_prepare, _store_mod.APPDATA / "wol-preparado.txt")
            return web.json_response({"ok": ok})
        if a == "disable_fast_startup":
            ok = await asyncio.get_running_loop().run_in_executor(None, wol.request_disable_fast_startup)
            return web.json_response({"ok": ok})
        if a == "webhook":
            url = str(d.get("webhook") or cfg.get("alexa_webhook_url") or "").strip()
            ok, msg = await asyncio.get_running_loop().run_in_executor(None, wol.trigger_webhook, url)
            return web.json_response({"ok": ok, "msg": msg})
        if a == "listen":
            info = await asyncio.get_running_loop().run_in_executor(None, wol.primary_network_info)
            mac = str(d.get("mac") or cfg.get("wol_mac") or info.get("mac") or "").strip() or None
            tout = max(1.0, min(20.0, float(d.get("timeout", 15.0))))
            res = await asyncio.get_running_loop().run_in_executor(None, wol.listen_for_magic_packet, tout, mac)
            return web.json_response(res)
        info = await asyncio.get_running_loop().run_in_executor(None, wol.primary_network_info)
        mac = str(d.get("mac") or cfg.get("wol_mac") or info.get("mac") or "").strip()
        bcast = str(d.get("broadcast") or cfg.get("wol_broadcast") or info.get("broadcast") or "255.255.255.255").strip()
        ok, msg = await asyncio.get_running_loop().run_in_executor(None, wol.send_magic_packet, mac, bcast)
        if ok:
            self.notify("Wake-on-LAN enviado")
        return web.json_response({"ok": ok, "msg": msg, **info})

    async def api_wol(self, req):
        """Permite lanzar Wake-on-LAN desde el móvil vinculado o consultar datos WoL del PC."""
        self.require_perm(req, "control")
        cfg = self.store.config
        info = await asyncio.get_running_loop().run_in_executor(None, wol.primary_network_info)
        if req.method == "GET":
            return web.json_response({**info, "savedMac": cfg.get("wol_mac", ""), "savedBroadcast": cfg.get("wol_broadcast", "")})
        self.require_perm(req, "power")
        d = {}
        try:
            d = await req.json()
        except Exception:
            pass
        mac = str(d.get("mac") or cfg.get("wol_mac") or info.get("mac") or "").strip()
        bcast = str(d.get("broadcast") or cfg.get("wol_broadcast") or info.get("broadcast") or "255.255.255.255").strip()
        ok, msg = await asyncio.get_running_loop().run_in_executor(None, wol.send_magic_packet, mac, bcast)
        if ok:
            self.notify("Wake-on-LAN enviado desde móvil")
        return web.json_response({"ok": ok, "msg": msg, **info})

    STARTUP_LNK = Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "Startup" / "Nega.lnk"
    LEGACY_STARTUP_LNK = Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "Startup" / "Nega.lnk"

    LOGON_TASK = "Nega"
    RUN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
    RUN_NAME = "Nega"

    def run_key_active(self):
        """True si Nega está en el arranque de Windows (clave Run: sale en el Administrador de tareas)."""
        import winreg
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, self.RUN_KEY) as k:
                val, _ = winreg.QueryValueEx(k, self.RUN_NAME)
                return bool(str(val or "").strip())
        except OSError:
            return False

    def autostart_active(self):
        return self.run_key_active() or self.STARTUP_LNK.exists() or self.logon_task_active()

    def _run_key(self, on):
        """Escribe (o borra) el arranque en la clave Run del usuario.

        La tarea programada de las versiones anteriores no aparecía en el Administrador de
        tareas (Inicio > Aplicaciones de arranque). La clave Run sí aparece como «Nega»."""
        import winreg
        try:
            if not on:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, self.RUN_KEY, 0, winreg.KEY_SET_VALUE) as k:
                    try:
                        winreg.DeleteValue(k, self.RUN_NAME)
                    except FileNotFoundError:
                        pass
                return True
            root = Path(__file__).resolve().parent.parent
            exe = root / "Nega.exe"
            if exe.exists():
                cmd = f'"{exe}" --sin-panel'
            else:
                pyw = root / "runtime" / "pythonw.exe"
                if not pyw.is_file():
                    pyw = root / ".venv" / "Scripts" / "pythonw.exe"
                cmd = f'"{pyw}" "{root / "scripts" / "nega-arranque.pyw"}" --sin-panel'
            with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, self.RUN_KEY, 0, winreg.KEY_SET_VALUE) as k:
                winreg.SetValueEx(k, self.RUN_NAME, 0, winreg.REG_SZ, cmd)
            # Windows puede tener el arranque desactivado desde el Administrador de tareas:
            # se marca como habilitado para que aparezca encendido y arranque de verdad.
            try:
                with winreg.CreateKeyEx(
                    winreg.HKEY_CURRENT_USER,
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
                    0, winreg.KEY_SET_VALUE,
                ) as k:
                    winreg.SetValueEx(k, self.RUN_NAME, 0, winreg.REG_BINARY, b"\x02" + b"\x00" * 11)
            except Exception:
                pass
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, self.RUN_KEY) as k:
                val, _ = winreg.QueryValueEx(k, self.RUN_NAME)
                return bool(str(val or "").strip())
        except Exception:
            return False

    def logon_task_active(self):
        import subprocess
        try:
            r = subprocess.run(["schtasks", "/query", "/tn", self.LOGON_TASK], capture_output=True, timeout=6,
                               creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            return r.returncode == 0
        except Exception:
            return False

    def _logon_task(self, on):
        """Tarea al iniciar sesión: Windows la lanza enseguida, mientras que los accesos de la
        carpeta Inicio se retrasan hasta un minuto; además arranca con prioridad alta."""
        import subprocess
        import tempfile
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        try:
            if not on:
                subprocess.run(["schtasks", "/delete", "/tn", self.LOGON_TASK, "/f"], capture_output=True, timeout=10, creationflags=flags)
                return True
            root = Path(__file__).resolve().parent.parent
            exe = root / "Nega.exe"
            has_exe = exe.exists()
            cmd = str(exe if has_exe else Path(sys.executable))
            args = "--sin-panel" if has_exe else "-m nega --sin-panel"
            user = f"{os.environ.get('USERDOMAIN', '')}\\{os.environ.get('USERNAME', '')}".strip("\\")
            xml = f"""<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Nega</Description><Author>{user}</Author></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{cmd}</Command><Arguments>{args}</Arguments><WorkingDirectory>{root}</WorkingDirectory></Exec></Actions>
</Task>
"""
            fd, path = tempfile.mkstemp(suffix=".xml")
            os.close(fd)
            try:
                Path(path).write_text(xml, encoding="utf-16")
                r = subprocess.run(["schtasks", "/create", "/tn", self.LOGON_TASK, "/xml", path, "/f"],
                                   capture_output=True, timeout=15, creationflags=flags)
                return r.returncode == 0
            finally:
                try:
                    os.unlink(path)
                except Exception:
                    pass
        except Exception:
            return False

    def set_autostart(self, on):
        # Una copia de desarrollo (con .git al lado) no debe tocar el arranque del Nega
        # instalado: antes, abrir el proyecto cambiaba la clave Run a D:\APP\Nega.exe.
        if (Path(__file__).resolve().parent.parent / ".git").exists():
            return
        lnk = self.STARTUP_LNK
        self.LEGACY_STARTUP_LNK.unlink(missing_ok=True)
        if not on:
            self._logon_task(False)
            self._run_key(False)
            lnk.unlink(missing_ok=True)
            return
        if self._run_key(True):
            # La clave Run sale en el Administrador de tareas, pero Windows retrasa las
            # aplicaciones de arranque hasta un minuto. La tarea de inicio de sesión arranca
            # antes; si las dos coinciden, el mutex de Nega cierra la segunda.
            self._logon_task(True)
            lnk.unlink(missing_ok=True)
            return
        if self._logon_task(True):
            lnk.unlink(missing_ok=True)
            return
        import comtypes
        import comtypes.client
        root = Path(__file__).resolve().parent.parent
        exe = root / "Nega.exe"
        comtypes.CoInitialize()
        try:
            sh = comtypes.client.CreateObject("WScript.Shell", dynamic=True)
            sc = sh.CreateShortcut(str(lnk))
            if exe.exists():
                sc.TargetPath = str(exe)
                sc.Arguments = "--sin-panel"
            else:
                pyw = root / "runtime" / "pythonw.exe"
                if not pyw.is_file():
                    pyw = root / ".venv" / "Scripts" / "pythonw.exe"
                sc.TargetPath = str(pyw)
                sc.Arguments = "-m nega --sin-panel"
            sc.WorkingDirectory = str(root)
            sc.IconLocation = str(root / "nega.ico")
            sc.Save()
        finally:
            try:
                comtypes.CoUninitialize()
            except Exception:
                pass

    async def page_dock(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "dock" / "index.html", headers={"Cache-Control": "no-cache"})

    # ---------- barra de tareas ----------
    def dock_pins(self):
        pins = self.store.config.get("dock_pins")
        if pins is None:
            pins = taskbar.windows_pins()
            self.store.config["dock_pins"] = pins
            self.store.save_config()
            self._notify_cfg()
        else:
            changed = self._refresh_moved_pins(pins)
            for p in pins:
                if not p.get("exe") and "explor" in (p.get("name") or "").lower():
                    p["exe"] = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "explorer.exe")
                    changed = True
            if changed:
                self.store.save_config()
                self._notify_cfg()
        return pins

    def _refresh_moved_pins(self, pins):
        """Pone al día los anclados cuya app cambió de carpeta al actualizarse (ver taskbar.current_exe)."""
        now = time.time()
        if now - getattr(self, "_pins_checked", 0) < 20:
            return False
        self._pins_checked = now
        changed = False
        for p in pins:
            path, exe = str(p.get("path") or ""), str(p.get("exe") or "")
            if path.lower().endswith(".lnk") and os.path.basename(exe).lower() == "update.exe":
                new_exe = taskbar._lnk_target(path) or exe
            else:
                new_exe = taskbar.current_exe(exe)
            new_path = taskbar.current_exe(path)
            if new_path != path:
                p["was"] = path   # la barra guarda el orden por ruta: así conserva su sitio
            if (new_path, new_exe) != (path, exe):
                p["path"], p["exe"] = new_path, new_exe
                changed = True
        return changed

    def _dock_hide_mode(self, cfg=None):
        c = self.store.config if cfg is None else cfg
        mode = c.get("dock_autohide_mode")
        if mode == "full":
            mode = "max"  # la antigua opción «Reservar hueco» ya no existe
        if mode in ("off", "max", "always"):
            return mode
        return "max" if c.get("dock_autohide", True) else "off"

    def set_dock(self, on):
        cfg = self.store.config
        if on and (not cfg.get("taskbar_hidden_by_nega") or cfg.get("taskbar_autohide_before") is None):
            cfg["taskbar_autohide_before"] = taskbar.get_autohide()
            cfg["taskbar_hidden_by_nega"] = True
        cfg["dock"] = bool(on)
        mode = self._dock_hide_mode(cfg)
        cfg["dock_autohide_mode"] = mode
        cfg["dock_autohide"] = mode in ("max", "always")
        self.store.save_config()
        taskbar.guard_set(on)
        if on:
            taskbar.hide_windows_taskbar()
            self.start_traytap()
        else:
            self.stop_traytap()
            self.restore_taskbar()

    def restore_taskbar(self):
        # El vigilante se apaga antes: si no, volvería a esconder la barra nativa en 150 ms
        # y el usuario se quedaría sin ninguna barra (p. ej. cuando la isla falla 3 veces).
        taskbar.guard_set(False)
        cfg = self.store.config
        if cfg.get("taskbar_hidden_by_nega") or cfg.get("dock") or cfg.get("hide_taskbar_only"):
            ah = cfg.get("taskbar_autohide_before")
            taskbar.show_windows_taskbar(False if ah is None else bool(ah))
            cfg["taskbar_hidden_by_nega"] = False
            self.store.save_config()
            self._notify_cfg()

    async def api_apps(self, req):
        """Apps para la pestaña Apps del móvil: las fijadas en la barra."""
        self.guard(req)
        out = []
        for p in self.dock_pins():
            exe = p.get("exe") or ("C:\\Windows\\explorer.exe" if "xplor" in p.get("name", "").lower() else "")
            out.append({"name": p.get("name"), "path": p.get("path"), "exe": exe})
        return web.json_response(out)

    async def local_perfstats(self, req):
        """Contadores de tráfico interno, para medir sin adivinar."""
        self.local_only(req)
        perf = getattr(self, "_perf", {}) or {}
        up = max(0.5, time.time() - perf.get("t0", time.time()))
        http, ws = perf.get("http", 0), perf.get("ws", 0)
        out = {"uptime": round(up, 1), "http": http, "ws": ws,
               "http_per_min": round(http / up * 60, 1), "ws_per_min": round(ws / up * 60, 1),
               "paths": [{"p": k, "n": v} for k, v in sorted((perf.get("paths") or {}).items(), key=lambda kv: -kv[1])[:20]],
               "clients": len(self.clients), "local_clients": len(self.local_clients),
               "msgs": (perf.get("msgs") or {})}
        if req.query.get("reset") == "1":
            self._perf = {"t0": time.time(), "http": 0, "ws": 0, "paths": {}}
        return web.json_response(out)

    async def local_fs_front(self, req):
        """Consulta ligera para la barra: ¿hay un juego a pantalla completa delante en su monitor?
        Se pide en cada cambio de ventana para aparecer o apartarse al instante (Alt+Tab)."""
        self.local_only(req)
        pt = None
        try:
            pt = (int(float(req.query["mx"])), int(float(req.query["my"])))
        except (KeyError, ValueError):
            pt = None
        loop = asyncio.get_running_loop()
        full = await loop.run_in_executor(None, taskbar.foreground_fullscreen_on, pt)
        big = await loop.run_in_executor(None, taskbar.has_maximized_window, pt)
        return web.json_response({"full": bool(full), "big": bool(big), "shell": taskbar.shell_open()})

    async def local_dock_edge(self, req):
        """El ratón ha tocado el borde de la barra: ¿lo tiene atrapado un juego a pantalla completa?"""
        self.local_only(req)
        loop = asyncio.get_running_loop()
        block = await loop.run_in_executor(None, taskbar.game_has_mouse)
        # Queda apuntado cuándo y con qué app delante el borde NO sacó la barra (como mucho una
        # vez cada 5 s), para poder ver la causa si vuelve a pasar con una ventana normal.
        if block and time.time() - getattr(self, "_edge_block_logged", 0) > 5:
            self._edge_block_logged = time.time()
            try:
                taskbar._log(f"edge_block {taskbar._fg_desc()} last_full={taskbar._last_full_fg[0]}")
            except Exception:
                pass
        return web.json_response({"block": bool(block)})

    async def local_dock(self, req):
        self.local_only(req)
        cfg = self.store.config
        # dos barras (una por pantalla) piden a la vez: se reutiliza el resultado 400 ms
        _ck = (req.query.get("mx"), req.query.get("my"))
        _c = getattr(self, "_dock_cache", None)
        if _c and _c[0] > time.time() and _c[1] == _ck:
            return web.json_response(_c[2])
        dock_mon_pt = None
        if "mx" in req.query and "my" in req.query:
            try:
                dock_mon_pt = (int(float(req.query["mx"])), int(float(req.query["my"])))
            except ValueError:
                dock_mon_pt = None
        mon_pt = dock_mon_pt if cfg.get("apps_per_screen") else None
        loop = asyncio.get_running_loop()
        wins = await loop.run_in_executor(None, taskbar.windows, mon_pt)
        hide_mode = self._dock_hide_mode(cfg)
        if dock_mon_pt is not None and hide_mode != "off":
            dock_fg_big = await loop.run_in_executor(None, taskbar.has_maximized_window, dock_mon_pt)
        else:
            dock_fg_big = bool(self.state.get("fgBig", False))
        fg_full_front = await loop.run_in_executor(None, taskbar.foreground_fullscreen_on, dock_mon_pt)
        fg_full_video = await loop.run_in_executor(None, taskbar.foreground_video_full, dock_mon_pt)
        active = next((w for w in wins if w.get("active")), None)
        if active:
            name = Path(active["exe"]).stem.lower().replace(".root", "")
            for app in list(self.unread):
                if app.lower() in name or name in app.lower() or app.lower() in active["title"].lower():
                    self.unread.pop(app, None)
        out = {"windows": wins, "pins": self.dock_pins(), "audio": self.state["audio"],
                                  "appCounts": self.unread, "startMenu": cfg.get("start_menu", "nega"), "clock": cfg.get("clock", "sistema"),
                                  "notifs": len(self.notifs.items), "dock": bool(cfg.get("dock")),
                                  "update": self.state.get("update") or updater.cached_status(),
                                  "theme": cfg.get("theme", "negro"), "dockStyle": cfg.get("dock_style", "isla"),
                                  "dockPos": cfg.get("dock_pos", "abajo"),
                                  "dockMagnify": cfg.get("dock_magnify", True), "dockMagnifyScale": cfg.get("dock_magnify_scale", 150),
                                  "dockWaveAll": cfg.get("dock_wave_all", True),
                                  "dockWaveHeight": cfg.get("dock_wave_height", 16),
                                  "dockWaveRadius": cfg.get("dock_wave_radius", 110),
                                  "dockSize": cfg.get("dock_size", 100),
                                  "dockAutohide": hide_mode in ("max", "always"),
                                  "dockAutohideMode": hide_mode,
                                  "dockAllScreens": cfg.get("dock_all_screens", True),
                                  "appsPerScreen": bool(cfg.get("apps_per_screen", False)),
                                  "winNumKeys": bool(cfg.get("win_num_keys", False)),
                                  "dockPreviews": cfg.get("dock_previews", True),
                                  "dockMedia": cfg.get("dock_media", True),
                                  "dockMediaStyle": cfg.get("dock_media_style", "vinilo"),
                                  "dockMediaTitle": cfg.get("dock_media_title", True),
                                  "dockBadges": cfg.get("dock_badges", True),
                                  "accent": cfg.get("accent", "#eef3f8"),
                                  "liquidGlass": cfg.get("liquid_glass", True),
                                  "glassMouseGlow": cfg.get("glass_mouse_glow", True),
                                  "glassIntensity": cfg.get("glass_intensity", 22),
                                  "glassOpacity": cfg.get("glass_opacity", 88),
                                  "dockOpacity": cfg.get("dock_opacity"),
                                  "glassColor": cfg.get("glass_color", "#ffffff"),
                                  "fgBig": bool(dock_fg_big),
                                  "fgFull": bool(self.state.get("fgFull", False)),
                                  "fgFullFront": bool(fg_full_front),
                                  "fgFullVideo": bool(fg_full_video),
                                  "shellOpen": taskbar.shell_open(),
                                  "timers": self.timers, "activities": self.state.get("activities", []),
                                  "obs": self.state.get("obs", {}),
                                  "callTimer": bool(cfg.get("call_timer", True)),
                                                                     "dockTrayAll": bool(cfg.get("dock_tray_all", False)),
                                   "bandejaRust": bool(cfg.get("bandeja_rust", True)),
                                   "menuRust": bool(cfg.get("menu_rust", True)),
                                  "dockOrder": cfg_orden(cfg),
                                  "dockBelow": bool(cfg.get("dock_below")),
                                  "reduceMotion": bool(cfg.get("reduce_motion", False)),
                                   "trayHidden": cfg.get("tray_hidden", []),
                                  "trayPinned": cfg.get("tray_pinned", []),
                                  "trayUnpinned": cfg.get("tray_unpinned", []),
                                  "dockBadges": cfg.get("dock_badges", True),
                                  "theme": cfg.get("theme", "negro"),
                                  "font": cfg.get("font", "instrument"),
                                  "media": self.state.get("media"),
                                  "net": await asyncio.get_running_loop().run_in_executor(None, taskbar.net_label)}
        self._dock_cache = (time.time() + 0.4, _ck, out)
        return web.json_response(out)

    # ---------- endpoints locales de automatización y widgets ----------
    def _cli_guard(self, req):
        self.local_only(req)
        if req.headers.get("Origin") or req.headers.get("Sec-Fetch-Site") in ("cross-site", "same-site"):
            raise web.HTTPForbidden(text="Origen no permitido")

    async def api_agent_ingest(self, req):
        self._cli_guard(req)
        q = req.query
        if req.method == "GET" and not q:
            raise web.HTTPBadRequest(text="Faltan datos: ?name=…&event=working|waiting|done")
        body = {}
        if req.method == "POST":
            try:
                raw = await req.text()
                if raw.strip():
                    body = json.loads(raw)
            except Exception:
                body = {}
        source = q.get("source") or body.get("source") or "custom"
        name = q.get("name") or body.get("name") or "Agente"
        event = q.get("event") or body.get("event") or "working"
        detail = q.get("detail") or body.get("detail") or ""
        session = q.get("session") or body.get("session") or ""
        cwd = q.get("cwd") or body.get("cwd") or ""
        res = activity.push_agent_event(
            source=source, name=name, event=event, detail=detail, session=session, cwd=cwd, hook_json=body
        )
        cfg = self.store.config
        if source == "custom" and name and name not in (cfg.get("custom_agents") or []):
            # no forzamos añadir, pero refrescamos actividades al instante
            pass
        try:
            self.state["activities"] = await asyncio.get_running_loop().run_in_executor(
                None, activity.scan, cfg.get("export_dirs", "")
            )
        except Exception:
            pass
        return web.json_response({"ok": True, "agent": res})

    async def api_notify_ingest(self, req):
        self._cli_guard(req)
        if not self.store.config.get("api_notify_on", True):
            return web.json_response({"ok": False, "disabled": True})
        body = {}
        if req.method == "POST":
            try:
                body = await req.json()
            except Exception:
                body = {}
        app_nm = str(req.query.get("app") or body.get("app") or "").strip()
        title = str(req.query.get("title") or body.get("title") or "").strip()
        text = str(req.query.get("body") or req.query.get("text") or body.get("body") or body.get("text") or "").strip()
        if app_nm and (title or text):
            await self.notifs.push_custom(app_nm[:40], (title or app_nm)[:120], text[:240])
            return web.json_response({"ok": True})
        msg = f"{title}: {text}" if (title and text) else (title or text)
        if msg:
            self.notify(msg[:140])
        return web.json_response({"ok": bool(msg)})

    async def api_tile_ingest(self, req):
        self._cli_guard(req)
        if req.method == "GET" and not req.query:
            raise web.HTTPBadRequest(text="Faltan datos: ?id=…&title=…&value=…")
        body = {}
        if req.method == "POST":
            try:
                body = await req.json()
            except Exception:
                body = {}
        tid = str(req.query.get("id") or body.get("id") or "default").strip()[:40]
        state = str(req.query.get("state") or body.get("state") or "ok").strip().lower()
        if state in ("clear", "off", "remove", "end"):
            self.tiles.pop(tid, None)
            return web.json_response({"ok": True, "removed": tid})
        title = str(req.query.get("title") or body.get("title") or tid).strip()[:50]
        val = str(req.query.get("value") or body.get("value") or "").strip()[:60]
        if state not in ("ok", "warn", "err", "error", "info"):
            state = "ok"
        if state == "error":
            state = "err"
        self.tiles[tid] = {"id": tid, "title": title, "value": val, "state": state, "ts": time.time()}
        if len(self.tiles) > 12:
            oldest = min(self.tiles.values(), key=lambda x: x["ts"])["id"]
            self.tiles.pop(oldest, None)
        return web.json_response({"ok": True, "tile": self.tiles[tid]})

    async def local_widgets_data(self, req):
        self.local_only(req)
        self._stats_demand_until = time.time() + 15.0
        data = await asyncio.get_running_loop().run_in_executor(None, widgets_data.snapshot, self.store.config)
        return web.json_response(data)

    async def local_photo(self, req):
        self.local_only(req)
        p = await asyncio.get_running_loop().run_in_executor(
            None, widgets_data.random_photo, self.store.config.get("photos_dir", "")
        )
        if not p or not os.path.isfile(p):
            raise web.HTTPNotFound()
        return web.FileResponse(p, headers={"Cache-Control": "no-store"})

    async def local_clip_img(self, req):
        self.local_only(req)
        try:
            iid = int(req.match_info["id"])
        except ValueError:
            raise web.HTTPBadRequest()
        data = self.clip.image_bytes(iid)
        if not data:
            raise web.HTTPNotFound()
        return web.Response(body=data, content_type="image/png", headers={"Cache-Control": "max-age=300"})

    async def local_controls(self, req):
        self.local_only(req)
        def _read():
            return {
                "brightness": system.brightness(),
                "powerMode": system.power_mode(),
                "keyLocks": system.key_locks(),
                "nightlight": system.nightlight_active(),
            }
        data = await asyncio.get_running_loop().run_in_executor(None, _read)
        self.state["controls"] = data
        return web.json_response(data)

    async def local_obs(self, req):
        self.local_only(req)
        return web.json_response(obs.snapshot())

    async def local_agents(self, req):
        self.local_only(req)
        conns = await asyncio.get_running_loop().run_in_executor(None, activity.agent_connectors_status)
        return web.json_response({
            "connectors": conns,
            "custom": self.store.config.get("custom_agents", ["Orca"]),
            "port": self.port,
        })

    async def local_media_apps(self, req):
        self.local_only(req)
        apps = await media.list_apps()
        return web.json_response({"apps": apps})

    def _displays(self):
        now = time.time()
        if now - self._disp_cache["t"] > 5.0 or not self._disp_cache["val"]:
            self._disp_cache["val"] = system.displays()
            self._disp_cache["t"] = now
        return self._disp_cache["val"]

    async def local_audio_mixer(self, req):
        self.local_only(req)
        data = await asyncio.get_running_loop().run_in_executor(None, audio.mixer_state)
        return web.json_response(data)

    async def local_net(self, req):
        self.local_only(req)
        data = await asyncio.get_running_loop().run_in_executor(None, taskbar.net_details, True)
        return web.json_response(data)

    async def local_diag(self, req):
        self.local_only(req)
        import psutil
        proc = psutil.Process()
        mem_mb = round(proc.memory_info().rss / (1024 * 1024), 1)
        for ch in proc.children(recursive=True):
            try:
                mem_mb += round(ch.memory_info().rss / (1024 * 1024), 1)
            except Exception:
                pass
        return web.json_response({"memMb": round(mem_mb, 1), "cpu": round(proc.cpu_percent(None), 1), "port": self.port})

    async def local_thumbbtns(self, req):
        """Botones de miniatura de unas ventanas (h=1,2,3), o el icono de uno (h=1&id=40001)."""
        self.local_only(req)
        try:
            hs = [int(x) for x in req.query.get("h", "").split(",") if x][:8]
            bid = int(req.query.get("id", "0"))
        except ValueError:
            raise web.HTTPBadRequest()
        if not bid:
            return web.json_response({str(h): taskbar.thumb_buttons(h) for h in hs})
        png = taskbar.thumb_icon(hs[0], bid) if hs else None
        if not png:
            raise web.HTTPNotFound()
        return web.Response(body=png, content_type="image/png", headers={"Cache-Control": "no-store"})

    async def local_winthumb(self, req):
        self.local_only(req)
        try:
            hwnd = int(req.query.get("hwnd", "0"))
        except ValueError:
            raise web.HTTPBadRequest()
        data = await asyncio.get_running_loop().run_in_executor(None, taskbar.window_thumb, hwnd)
        if not data:
            raise web.HTTPNotFound()
        return web.Response(body=data, content_type="image/jpeg", headers={"Cache-Control": "no-store"})

    async def local_trayapps(self, req):
        self.local_only(req)
        cfg = self.store.config
        show_all = req.query.get("all") == "1" or bool(cfg.get("dock_tray_all", False))
        hidden = cfg.get("tray_hidden") or []
        apps = await asyncio.get_running_loop().run_in_executor(None, taskbar.tray_apps, show_all, hidden, req.query.get("all") == "1", req.query.get("light") == "1")
        counts = self.unread or {}
        if counts:
            enriched = []
            for it in apps:
                item = dict(it)
                nm = (item.get("name") or "").lower()
                bn = Path(item.get("bn") or "").stem.lower().replace(".root", "")
                badge = 0
                for k_app, c in counts.items():
                    ka = str(k_app or "").lower()
                    if ka and ((nm and (ka in nm or nm in ka)) or (bn and (ka in bn or bn in ka))):
                        badge += int(c or 0)
                if badge > 0:
                    item["badge"] = badge
                enriched.append(item)
            apps = enriched
        return web.json_response(apps)

    async def local_levels(self, req):
        self.local_only(req)
        lv = await asyncio.get_running_loop().run_in_executor(None, audio.levels)
        return web.json_response(lv)

    async def local_menustate(self, req):
        self.local_only(req)
        from . import tray_native
        return web.json_response(tray_native.menu_state())

    # ---------- receptor de iconos de bandeja (nega.traytap) ----------
    def start_traytap(self):
        """Lanza el receptor de iconos reales de bandeja (solo con el Dock activo y la opción encendida)."""
        if os.environ.get("NEGA_NO_TRAYTAP"):
            return False
        cfg = self.store.config
        if not cfg.get("dock") or not cfg.get("tray_real_icons", True):
            return False
        p = getattr(self, "_traytap_proc", None)
        if p is not None and p.poll() is None:
            return True
        import subprocess
        self._traytap_token = secrets.token_hex(24)
        env = dict(os.environ, NEGA_TAP_TOKEN=self._traytap_token)
        raiz = str(Path(__file__).resolve().parent.parent)
        creado = False
        if cfg.get("bandeja_rust", True):
            # Receptor nuevo, en Rust: manda el mismo retrato y con el mismo formato que el de
            # Python, así el Dock no nota la diferencia salvo que va más fino.
            try:
                from . import nucleo
                exe_rust = nucleo.ruta_exe()
            except Exception:
                exe_rust = None
            if exe_rust is not None:
                from .paths import DATA_DIR as _DATOS
                try:
                    self._traytap_proc = subprocess.Popen(
                        [str(exe_rust), "--bandeja", "--port", str(self.port),
                         "--padre", str(os.getpid()), "--forzar",
                         "--log", str(_DATOS / "bandeja_rust.log")],
                        cwd=raiz, env=env, close_fds=True,
                        creationflags=0x08000000 | 0x00000200)
                    creado = True
                except OSError as exc:
                    print("Receptor de bandeja (Rust):", exc)
            else:
                print("Receptor de bandeja: el núcleo en Rust no está compilado; uso el de Python.")
        if not creado:
            exe_p = Path(sys.executable)
            pyw = exe_p.with_name("pythonw.exe")
            try:
                self._traytap_proc = subprocess.Popen(
                    [str(pyw if pyw.is_file() else exe_p), "-m", "nega.traytap", "--port", str(self.port), "--parent", str(os.getpid())],
                    cwd=raiz, env=env, close_fds=True,
                    creationflags=0x08000000 | 0x00000200)  # CREATE_NO_WINDOW | NEW_PROCESS_GROUP
            except OSError as exc:
                print("Receptor de bandeja:", exc)
                return False
        self._traytap_stopping = False
        threading.Thread(target=self._traytap_watch, args=(self._traytap_proc,), daemon=True).start()
        return True

    def _traytap_watch(self, proc):
        """Si el receptor muere mientras NEGA sigue, Windows vuelve solo a su bandeja (la ventana del
        receptor desaparece con el proceso). Aquí se relanza, como mucho 5 veces por hora, para que el
        Dock recupere los iconos reales; si sigue cayendo se queda con los iconos de cada programa."""
        rc = proc.wait()
        # Si este proceso ya no es el receptor actual (se cambió al de Rust o al de Python), no se
        # relanza: se quedarían dos receptores peleando por la primera ventana de la bandeja.
        if proc is not getattr(self, "_traytap_proc", None):
            return
        if getattr(self, "_traytap_stopping", False) or self.quit_requested:
            return
        now = time.monotonic()
        hist = [t for t in getattr(self, "_traytap_restarts", []) if now - t < 3600]
        print(f"Receptor de bandeja terminó (código {rc}); reinicios en la última hora: {len(hist)}")
        if len(hist) >= 5:
            return
        hist.append(now)
        self._traytap_restarts = hist
        time.sleep(3)
        if not getattr(self, "_traytap_stopping", False) and not self.quit_requested:
            self.start_traytap()

    def stop_traytap(self):
        self._traytap_stopping = True
        p = getattr(self, "_traytap_proc", None)
        if p is not None and p.poll() is None:
            try:
                p.terminate()
            except Exception:
                pass
        self._traytap_proc = None

    async def local_traytap(self, req):
        """Instantánea del receptor de bandeja. Solo desde este PC y con el secreto de esta sesión."""
        self.local_only(req)
        tok = getattr(self, "_traytap_token", "")
        if not tok or not secrets.compare_digest(req.headers.get("X-Nega-Tap", ""), tok):
            raise web.HTTPForbidden(text="Receptor no autorizado")
        if req.content_length and req.content_length > 8 * 1024 * 1024:
            raise web.HTTPRequestEntityTooLarge(max_size=8 * 1024 * 1024, actual_size=req.content_length)
        try:
            data = await req.json()
        except Exception:
            raise web.HTTPBadRequest(text="JSON")
        from . import tray_native
        if not isinstance(data, dict):
            raise web.HTTPBadRequest(text="JSON")
        prev = getattr(self, "_traytap_rev", None)
        try:
            n = tray_native.set_tap_snapshot(data)
        except ValueError:
            raise web.HTTPBadRequest(text="items")
        taskbar.set_thumb_buttons(data.get("thumbs"))
        rev = data.get("rev")
        if rev != prev:
            self._traytap_rev = rev
            # solo a las ventanas locales (Dock); nunca al móvil
            delta = tray_native.tap_delta()
            for ws in list(self.local_clients):
                try:
                    await ws.send_json({"t": "tray_icons", "items": delta})
                except Exception:
                    self.local_clients.discard(ws)
        return web.json_response({"ok": True, "n": n})

    async def local_trayicon(self, req):
        self.local_only(req)
        from . import tray_native
        item_id = req.query.get("id", "")
        if item_id:
            png = tray_native.get_tray_icon_png(item_id)
            if png:
                return web.Response(body=png, content_type="image/png", headers={"Cache-Control": "no-store"})
        bn = req.query.get("bn", "").lower()
        sys_tgt = req.query.get("sys", "").lower()
        if bn and bn != "nega.exe" and not sys_tgt:
            png = tray_native.get_last_icon_png(bn)
            if png and not taskbar.icon_is_blank(png):
                return web.Response(body=png, content_type="image/png", headers={"Cache-Control": "no-store"})
        if sys_tgt == "nega" or bn == "nega.exe":
            ic_path = WEB / "phone" / "icon-192.png"
            if ic_path.is_file():
                return web.Response(body=ic_path.read_bytes(), content_type="image/png", headers={"Cache-Control": "max-age=600"})
        p = req.query.get("p", "")
        if p:
            png = await asyncio.get_running_loop().run_in_executor(None, taskbar.icon_png, p, 64)
            # EarTrumpet y otras de la tienda traen en el .exe un cuadrado liso: mejor la inicial
            if png and not taskbar.icon_is_blank(png):
                return web.Response(body=png, content_type="image/png", headers={"Cache-Control": "max-age=600"})
        raise web.HTTPNotFound()

    async def page_panel(self, req):
        self.local_only(req)
        return web.FileResponse(WEB / "panel" / "index.html", headers={"Cache-Control": "no-cache"})

    # ---------- API móvil ----------
    async def api_pair(self, req):
        if not self.store.config.get("lan_enabled", False):
            raise web.HTTPForbidden(text="Acceso móvil LAN desactivado en Nega")
        now = time.time()
        ip_k = str(req.remote or "unknown")
        ip_st = self._pair_fails_by_ip.get(ip_k) or {"fails": 0, "until": 0.0}
        if now < self._pair_lock_until or now < float(ip_st.get("until", 0.0)):
            raise web.HTTPTooManyRequests(text="Espera unos segundos antes de volver a intentarlo.")
        try:
            data = await req.json()
        except Exception:
            raise web.HTTPBadRequest(text="JSON inválido")
        if not isinstance(data, dict):
            raise web.HTTPBadRequest(text="JSON inválido")
        code = str(data.get("code", "")).strip()
        if self.fails >= 8 or ip_st["fails"] >= 5:
            self._pair_lock_until = max(self._pair_lock_until, now + 30.0)
            ip_st["until"] = now + 60.0
            ip_st["fails"] = 0
            self._pair_fails_by_ip[ip_k] = ip_st
            self.new_code()
            raise web.HTTPTooManyRequests(text="Demasiados intentos. Espera y mira el código nuevo en el PC.")
        if not code or not secrets.compare_digest(code, self.current_code()):
            self.fails += 1
            ip_st["fails"] += 1
            self._pair_fails_by_ip[ip_k] = ip_st
            raise web.HTTPForbidden(text="Ese código no vale o ya se usó. Escribe el que sale ahora en el PC.")
        self._pair_fails_by_ip.pop(ip_k, None)
        name = str(data.get("name") or "Móvil")[:40]
        token = self.store.add_device(name)
        ttl_days = int(self.store.config.get("token_ttl_days", 0) or 0)
        ttl_s = (ttl_days if ttl_days > 0 else 3650) * 86400  # 0 = no caduca
        self.new_code()  # cada código sirve una sola vez
        self.notify(f"Móvil vinculado: {name}")
        resp = web.json_response({"token": token, "host": self.state["stats"]["host"], "expiresIn": ttl_s})
        resp.set_cookie("nega", token, max_age=ttl_s, httponly=True, samesite="Strict", secure=bool(req.secure))
        return resp

    async def api_info(self, req):
        dev = self.guard(req)
        wol_info = await asyncio.get_running_loop().run_in_executor(None, wol.primary_network_info)
        resp = web.json_response({
            "version": VERSION, "device": dev["name"], "host": self.state["stats"]["host"],
            "perms": dev.get("perms") or {},
            "remoteClip": bool(self.store.config.get("remote_clip_enabled", False)
                               and (dev.get("perms") or {}).get("clipboard", False)),
            "camPort": self.cam_port, "cam": self.cam.status(),
            "camSetup": camsetup.status(self.cam),
            "camOpts": {
                "out": str(self.store.config.get("cam_out", "auto") or "auto"),
                "fps": int(self.store.config.get("cam_fps") or 30),
                "mirror": bool(self.store.config.get("cam_mirror", False)),
                "autostart": bool(self.store.config.get("cam_autostart", True)),
            },
            "macros": self.store.config["macros"], "screen": winput.screen_size(),
            "hasScreen": system.HAVE_PIL, "hasMedia": media.HAVE_WINRT, "hasAudio": audio.HAVE_AUDIO,
            "lyrics": self.lyrics_on(), "wol": wol_info,
            "reduceMotion": bool(self.store.config.get("reduce_motion", False)),
        })
        tok = req.headers.get("X-Token")
        if tok and not req.cookies.get("nega") and dev["id"] != "local":
            exp = dev.get("expires")
            ttl_s = max(60, int(float(exp) - time.time())) if exp else 3650 * 86400
            resp.set_cookie("nega", tok, max_age=ttl_s, httponly=True, samesite="Strict", secure=bool(req.secure))
        return resp

    async def api_ws(self, req):
        dev = self.guard(req)
        ws = web.WebSocketResponse(heartbeat=20, max_msg_size=1 << 20)
        await ws.prepare(req)
        ws._dev_id = dev.get("id")
        ws._tok = req.headers.get("X-Token") or req.cookies.get("nega") or req.query.get("t")
        ws._view = {"tab": "", "hidden": False}
        self.clients.add(ws)
        self.notify(f"Conectado: {dev['name']}")
        try:
            clip_ok = bool(self.store.config.get("remote_clip_enabled", False)
                           and (dev.get("perms") or {}).get("clipboard", False))
            await ws.send_json({"t": "state", **self.state, "clip": self._clip_head() if clip_ok else 0})
            async for msg in ws:
                if msg.type != WSMsgType.TEXT:
                    continue
                # cada orden revalida el token: revocar un móvil corta su sesión abierta
                cur_dev = dev if dev.get("id") == "local" else self.store.check(ws._tok)
                if cur_dev and cur_dev.get("id") != "local" and not self.store.config.get("lan_enabled", False):
                    # acceso Wi-Fi apagado: se corta, pero el móvil sigue vinculado para cuando se encienda
                    await ws.close()
                    break
                if not cur_dev:
                    try:
                        await ws.send_json({"t": "revoked"})
                    except Exception:
                        pass
                    await ws.close()
                    break
                try:
                    data = _leer_json(msg.data)
                    if isinstance(data, dict) and data.get("t") == "view":
                        # qué está mirando el móvil: solo se calcula y se manda lo que se ve
                        ws._view = {"tab": str(data.get("tab") or "")[:20], "hidden": bool(data.get("hidden"))}
                        self._last_sent_state = None
                        if not ws._view["hidden"]:
                            await ws.send_json({"t": "state", **self.state, "clip": self._clip_head() if clip_ok else 0})
                        continue
                    reply = await self.handle(data, dev=cur_dev)
                    if not reply and isinstance(data, dict):
                        reply = self._uipi_notice(data.get("t"))
                    if reply:
                        await ws.send_json(reply)
                except ValueError as e:
                    await ws.send_json({"t": "error", "msg": str(e)[:140]})
                except Exception:  # ni corta la conexión ni filtra detalles internos
                    await ws.send_json({"t": "error", "msg": "Operación no permitida o inválida"})
        finally:
            self.clients.discard(ws)
        return ws

    # ---------- cámara virtual: el móvil como webcam ----------
    async def api_cam_prepare(self, req):
        """Deja lista la cámara virtual del PC (registra el filtro o instala OBS)."""
        self.guard(req)
        loop = asyncio.get_running_loop()
        st = await loop.run_in_executor(None, camsetup.provision)
        self.state["camSetup"] = st
        self.notify("Cámara virtual lista" if st.get("ready")
                    else "No pude preparar la cámara virtual del PC")
        return web.json_response({"ok": bool(st.get("ready")), "setup": st})

    async def api_cam_status(self, req):
        self.guard(req)
        return web.json_response({"t": "cam", "camPort": self.cam_port, **self.cam.status()})

    async def api_cam_ws(self, req):
        """Un WS solo para vídeo: binario = JPEG del móvil, JSON = control."""
        self.guard(req)
        ws = web.WebSocketResponse(heartbeat=30, max_msg_size=6 << 20, compress=False)
        await ws.prepare(req)
        loop = asyncio.get_running_loop()
        try:
            await ws.send_json({"t": "cam", "camPort": self.cam_port, **self.cam.status()})
            async for msg in ws:
                if msg.type == WSMsgType.BINARY:
                    self.cam.push(msg.data)
                    continue
                if msg.type != WSMsgType.TEXT:
                    continue
                try:
                    m = json.loads(msg.data)
                except Exception:
                    continue
                act = m.get("t")
                if act == "start":
                    cfg = self.store.config
                    outp = str(cfg.get("cam_out", "auto") or "auto")
                    try:
                        out_h = int(outp)
                    except ValueError:
                        out_h = 0
                    try:
                        fps = int(cfg.get("cam_fps") or 0) or int(m.get("fps") or 30)
                    except (TypeError, ValueError):
                        fps = int(m.get("fps") or 30)
                    try:
                        await loop.run_in_executor(
                            None, self.cam.start, m.get("w"), m.get("h"), fps,
                            str(m.get("name") or "Móvil"), bool(cfg.get("cam_mirror", False)), out_h)
                        self.notify(f"Webcam del móvil: {self.cam.device or 'cámara virtual'}")
                    except Exception as e:
                        setup = camsetup.status(self.cam)
                        await ws.send_json({"t": "cam", "error": str(e)[:200],
                                            "setup": setup, **self.cam.status()})
                        continue
                elif act == "stop":
                    await loop.run_in_executor(None, self.cam.stop)
                await ws.send_json({"t": "cam", "camPort": self.cam_port, **self.cam.status()})
        finally:
            pass
        return ws

    async def api_cam_preview(self, req):
        self.local_only(req)
        data = self.cam.preview()
        if not data:
            raise web.HTTPNotFound()
        return web.Response(body=data, content_type="image/jpeg",
                            headers={"Cache-Control": "no-store"})

    async def local_ws(self, req):
        self.local_only(req)
        ws = web.WebSocketResponse(heartbeat=25)
        await ws.prepare(req)
        self.local_clients.add(ws)
        try:
            async for _ in ws:
                pass
        finally:
            self.local_clients.discard(ws)
        return ws

    def _need_ws_perm(self, dev, perm: str):
        if not dev or dev.get("id") == "local":
            return
        if not (dev.get("perms") or {}).get(perm, False):
            raise ValueError(f"Sin permiso para: {perm}")

    def _uipi_notice(self, t):
        """Aviso (como mucho cada 20 s) cuando una ventana de administrador ignora el móvil."""
        if t not in ("click", "button", "scroll", "text", "key", "keystate"):
            return None
        if not winput.foreground_blocked():
            return None
        now = time.monotonic()
        if now - getattr(self, "_uipi_told", 0.0) < 20:
            return None
        self._uipi_told = now
        return {"t": "error", "msg": "Delante hay una ventana de administrador (como el Administrador de tareas). "
                "Windows no deja que el móvil haga clic ni escriba en ella; el cursor sí se mueve. "
                "Para seguir, ciérrala o minimízala desde el propio PC."}

    async def handle(self, m, dev=None):
        is_remote = bool(dev and dev.get("id") != "local")
        t = m.get("t")
        if t in ("move", "click", "button", "scroll", "text", "key", "keystate", "media",
                 "volume", "mediavol", "mute", "mic", "timer", "untimer", "launchapp", "macro"):
            self._need_ws_perm(dev, "control")
        if t == "move":
            dx = max(-2000, min(2000, float(m.get("dx", 0))))
            dy = max(-2000, min(2000, float(m.get("dy", 0))))
            winput.move(round(dx), round(dy))
        elif t == "click":
            winput.click(m.get("b", "left"), m.get("n", 1))
        elif t == "button":
            winput.button(m.get("b", "left"), bool(m.get("down")))
        elif t == "scroll":
            winput.scroll(int(m.get("dy", 0)), int(m.get("dx", 0)))
        elif t == "text":
            winput.type_text(str(m.get("s", ""))[:5000])
        elif t == "key":
            winput.combo(str(m.get("k", "")))
        elif t == "keystate":
            winput.key_state(str(m.get("k", "")), bool(m.get("down")))
        elif t == "cursor":
            self._need_ws_perm(dev, "screen")
            cur = winput.cursor_norm()
            return {"t": "cursor", "x": cur[0], "y": cur[1]} if cur else None
        elif t == "tap":
            self._need_ws_perm(dev, "screen")
            w, h = winput.screen_size()
            winput.move_to(float(m["x"]) * w, float(m["y"]) * h)
            if m.get("b"):
                winput.click(m["b"], m.get("n", 1))
        elif t == "media":
            cfg = self.store.config
            fm, fa = cfg.get("media_filter", "any"), cfg.get("media_apps", "")
            await media.command(m.get("a"), m.get("v"), fm, fa)
            await asyncio.sleep(0.25)
            self.state["media"] = await media.now_playing(fm, fa)
            return {"t": "state", **self.state}
        elif t == "volume":
            await asyncio.get_running_loop().run_in_executor(None, audio.set_volume, float(m.get("v", 50)))
            self.state["audio"] = await self._audio_state()
            return {"t": "state", "audio": self.state["audio"]}
        elif t == "mediavol":
            med = self.state.get("media") or {}
            await asyncio.get_running_loop().run_in_executor(
                None, audio.set_media_volume, float(m.get("v", 50)),
                str(m.get("app") or med.get("app") or ""),
                str(m.get("exe") or med.get("exe") or ""),
            )
            self.state["audio"] = await self._audio_state()
            return {"t": "state", "audio": self.state["audio"]}
        elif t == "mute":
            await asyncio.get_running_loop().run_in_executor(None, audio.toggle_mute)
            self.state["audio"] = await self._audio_state()
            return {"t": "state", "audio": self.state["audio"]}
        elif t == "mic":
            muted = await asyncio.get_running_loop().run_in_executor(None, audio.toggle_mic, None)
            if muted is not None:
                self.notify("Micrófono silenciado" if muted else "Micrófono activado")
            self.state["audio"] = await self._audio_state()
            await self.broadcast({"t": "state", "audio": self.state["audio"]})
        elif t == "timer":
            self.add_timer(m.get("min", 5), m.get("text"))
            await self.broadcast({"t": "state", "timers": self.timers})
        elif t == "untimer":
            self.timers = [x for x in self.timers if x["id"] != m.get("id")]
            self.state["timers"] = self.timers
            self._save_timers()
            await self.broadcast({"t": "state", "timers": self.timers})
        elif t == "launchapp":
            req_path = str(m.get("path") or "").strip()
            allowed_pins = {str(p.get("path") or "").strip() for p in self.dock_pins() if p.get("path")}
            if not req_path or req_path.startswith("\\\\") or req_path not in allowed_pins:
                raise ValueError("Aplicación no autorizada")
            os.startfile(req_path)
        elif t == "macro":
            await self.run_macro(m.get("id"), remote=is_remote)
        elif t == "power":
            self._need_ws_perm(dev, "power")
            system.power(m.get("a"))
            self.notify(f"Energía: {m.get('a')}")
        elif t == "clipset":
            if is_remote and not self.store.config.get("remote_clip_enabled", False):
                raise ValueError("Portapapeles remoto desactivado en este PC")
            self._need_ws_perm(dev, "clipboard")
            await asyncio.get_running_loop().run_in_executor(None, clip.set_text, str(m.get("s", ""))[:200000])
            if m.get("paste"):
                await asyncio.sleep(0.1)
                await asyncio.get_running_loop().run_in_executor(None, winput.combo, "ctrl+v")
        elif t == "ping":
            return {"t": "pong", "ts": m.get("ts")}
        return None

    async def run_macro(self, mid, remote: bool = False):
        mac = next((x for x in self.store.config["macros"] if x.get("id") == mid), None)
        if not mac:
            raise ValueError("Ese botón ya no existe")
        for a in mac["actions"]:
            if "keys" in a:
                winput.combo(a["keys"])
            elif "text" in a:
                winput.type_text(a["text"])
            elif "preset" in a:
                tgt = SAFE_MACRO_PRESETS.get(a["preset"])
                if not tgt:
                    raise ValueError("Preset no permitido")
                if tgt.startswith("https://"):
                    webbrowser.open(tgt)
                else:
                    os.startfile(tgt)
            elif "open" in a:
                if remote:
                    raise ValueError("Apertura arbitraria bloqueada en acceso remoto")
                os.startfile(os.path.expandvars(a["open"]))
            elif "url" in a:
                u = str(a["url"])
                if remote or not u.startswith(("https://", "http://")):
                    raise ValueError("URL no permitida en acceso remoto")
                webbrowser.open(u)
            elif "wait" in a:
                await asyncio.sleep(min(float(a["wait"]), 10000) / 1000)
            await asyncio.sleep(0.04)

    async def api_macros(self, req):
        dev = self.require_perm(req, "macros_edit")
        allow_local_only = (dev.get("id") == "local")
        try:
            body = await req.json()
            self.store.set_macros(body, allow_local_only=allow_local_only)
        except ValueError as e:
            raise web.HTTPBadRequest(text=str(e))
        await self.broadcast({"t": "macros", "macros": self.store.config["macros"]})
        return web.json_response({"ok": True, "macros": self.store.config["macros"]})

    # ---------- archivos ----------
    def _area(self, area):
        if area == "shelf":
            return self.store.shelf
        if area == "received":
            return self.store.received
        raise web.HTTPNotFound()

    async def api_upload(self, req):
        dev = self.require_perm(req, "files")
        area = req.match_info.get("area", "received")
        if area == "shelf" and dev["id"] != "local":
            area = "received"
        folder = self._area(area)
        reader = await req.multipart()
        saved = []
        max_bytes = 512 * 1024 * 1024
        while True:
            part = await reader.next()
            if part is None:
                break
            if not part.filename:
                continue
            dest = _unique(folder / _safe_name(part.filename))
            tmp = dest.with_name(dest.name + ".part")
            written = 0
            try:
                with open(tmp, "wb") as f:
                    while True:
                        chunk = await part.read_chunk(1 << 20)
                        if not chunk:
                            break
                        written += len(chunk)
                        if written > max_bytes:
                            raise web.HTTPRequestEntityTooLarge(max_size=max_bytes, actual_size=written)
                        f.write(chunk)
                os.replace(tmp, dest)
            except BaseException:
                tmp.unlink(missing_ok=True)
                raise
            saved.append(dest.name)
        if saved and dev["id"] != "local":
            self.notify(f"{dev['name']} te envió {len(saved)} archivo(s)")
        await self.broadcast({"t": "files"})
        return web.json_response({"saved": saved})

    async def api_list(self, req):
        self.require_perm(req, "files")
        area_dir = self._area(req.match_info["area"])
        return web.json_response(await asyncio.get_running_loop().run_in_executor(None, _listdir, area_dir))

    def _file(self, req):
        folder = self._area(req.match_info["area"]).resolve()
        p = (folder / _safe_name(req.match_info["name"])).resolve()
        if p.parent != folder or not p.is_file():
            raise web.HTTPNotFound(text="No existe")
        return p

    async def api_download(self, req):
        self.require_perm(req, "files")
        return _file_response(self._file(req), inline=req.query.get("inline") == "1")

    async def api_delete(self, req):
        dev = self.require_perm(req, "files")
        area = req.match_info.get("area", "")
        if area == "shelf" and dev.get("id") != "local":
            raise web.HTTPForbidden(text="El Estante solo puede borrarse desde el PC")
        self._file(req).unlink()
        await self.broadcast({"t": "files"})
        return web.json_response({"ok": True})

    # ---------- portapapeles ----------
    def _clip_head(self):
        items = self.clip.list()
        return items[0]["id"] if items else 0

    def _require_remote_clip(self, req):
        dev = self.guard(req)
        if dev.get("id") != "local":
            if not self.store.config.get("remote_clip_enabled", False):
                raise web.HTTPForbidden(text="El historial remoto del portapapeles está desactivado en este PC")
            if not (dev.get("perms") or {}).get("clipboard", False):
                raise web.HTTPForbidden(text="Este móvil no tiene permiso de portapapeles")
        return dev

    async def api_clip(self, req):
        dev = self._require_remote_clip(req)
        is_local = (dev.get("id") == "local")
        out = []
        for i in self.clip.list():
            if i["type"] == "files":
                files = []
                for p in i["value"]:
                    try:
                        files.append({"name": Path(p).name, "size": os.path.getsize(p),
                                      "dir": os.path.isdir(p)})
                    except OSError:
                        files.append({"name": Path(p).name, "size": 0, "missing": True})
                extra = {"paths": i["value"]} if is_local else {}
                out.append({**i, "value": files, **extra})
            else:
                out.append(i)
        return web.json_response(out)

    async def api_clip_post(self, req):
        self._require_remote_clip(req)
        try:
            d = await req.json()
            if not isinstance(d, dict):
                raise ValueError
            fijar = int(d["pin"]) if "pin" in d else None
            quitar = int(d["remove"]) if "remove" in d else None
        except (ValueError, TypeError, OverflowError):
            raise web.HTTPBadRequest(text="Datos no válidos")
        if "text" in d:
            clip.set_text(str(d["text"])[:200000])
        if fijar is not None:
            self.clip.pin(fijar, bool(d.get("value", True)))
        if quitar is not None:
            self.clip.remove(quitar)
        if d.get("clear"):
            self.clip.clear()
        return web.json_response({"ok": True})

    async def api_clip_file(self, req):
        dev = self._require_remote_clip(req)
        item = self.clip.get(int(req.match_info["id"]))
        idx = int(req.match_info["idx"])
        if not item or item["type"] != "files" or idx < 0 or idx >= len(item["value"]):
            raise web.HTTPNotFound()
        p = Path(item["value"][idx])
        if dev.get("id") != "local" and not _safe_remote_clip_path(p, self.store):
            raise web.HTTPForbidden(text="Archivo bloqueado por ruta o extensión no permitida en acceso remoto")
        if not p.is_file():
            raise web.HTTPNotFound(text="Es una carpeta o ya no existe")
        return _file_response(p)

    # ---------- pantalla, música, energía ----------
    async def api_screen(self, req):
        self.require_perm(req, "screen")
        w = max(320, min(1920, int(req.query.get("w", 1100))))
        res = await asyncio.get_running_loop().run_in_executor(None, system.screenshot, w)
        if not res:
            raise web.HTTPServiceUnavailable(text="Falta Pillow para ver la pantalla")
        hdr = {"Cache-Control": "no-store"}
        cur = winput.cursor_norm()
        if cur:
            hdr["X-Cursor"] = f"{cur[0]},{cur[1]}"   # el móvil pinta el ratón encima (la captura no lo incluye)
        return web.Response(body=res[0], content_type="image/jpeg", headers=hdr)

    async def api_screen_ws(self, req):
        """Pantalla del PC en directo para el móvil (antes: una foto cada ~0,35 s por HTTP).
        El móvil pide «más» al recibir cada fotograma: nunca se acumulan y se adapta a su Wi-Fi.
        Si la pantalla no cambia no se manda imagen, solo la posición del ratón."""
        self.require_perm(req, "screen")
        ws = web.WebSocketResponse(heartbeat=30, max_msg_size=1 << 16, compress=False)
        await ws.prepare(req)
        loop = asyncio.get_running_loop()
        want = {"w": 1280, "q": 62, "credit": 0, "force": True}
        credit = asyncio.Event()

        async def reader():
            async for msg in ws:
                if msg.type != WSMsgType.TEXT:
                    continue
                try:
                    m = json.loads(msg.data)
                except Exception:
                    continue
                if m.get("t") == "cfg":
                    try:
                        want["w"] = max(320, min(1920, int(m.get("w") or 1280)))
                        want["q"] = max(35, min(85, int(m.get("q") or 62)))
                    except (TypeError, ValueError):
                        pass
                    want["force"] = True
                if m.get("t") in ("cfg", "more"):
                    want["credit"] = min(2, want["credit"] + 1)
                    credit.set()

        rt = asyncio.ensure_future(reader())
        try:
            last_cur, min_gap = None, 1 / 24
            while not ws.closed and not rt.done():
                await credit.wait()
                t0 = time.perf_counter()
                cur = winput.cursor_norm()
                if cur and cur != last_cur:
                    last_cur = cur
                    await ws.send_str(json.dumps({"t": "cur", "x": cur[0], "y": cur[1]}))
                force, want["force"] = want["force"], False
                frame = await loop.run_in_executor(None, system.screen_frame, want["w"], want["q"], force)
                if frame:
                    await ws.send_bytes(frame)
                    want["credit"] -= 1
                    if want["credit"] <= 0:
                        want["credit"] = 0
                        credit.clear()
                    await asyncio.sleep(max(0.0, min_gap - (time.perf_counter() - t0)))
                else:
                    await asyncio.sleep(0.05)   # pantalla quieta: mirar otra vez en 50 ms
        except (ConnectionResetError, RuntimeError, asyncio.CancelledError):
            pass
        finally:
            rt.cancel()
        return ws

    async def api_art(self, req):
        self.guard(req)
        data = media.artwork()
        if not data:
            raise web.HTTPNotFound()
        ctype = "image/png" if data[:4] == b"\x89PNG" else "image/jpeg"
        return web.Response(body=data, content_type=ctype, headers={"Cache-Control": "max-age=3600"})

    async def api_lyrics(self, req):
        self.guard(req)
        if not self.lyrics_on():
            return web.json_response({"off": True})
        m = self.state.get("media")
        if m and m.get("title"):
            key = f"{m['title']}|{m.get('artist') or ''}"
            if not self.lyrics or self.lyrics.get("key") != key:
                self.lyrics = {"key": key, "loading": True}
                self.loop.create_task(self._load_lyrics(m, key))
        return web.json_response(self.lyrics or {})

    # ---------- panel local ----------
    async def _local_fg_state(self, req):
        mon_pt = None
        if "mx" in req.query and "my" in req.query:
            try:
                mon_pt = (int(float(req.query["mx"])), int(float(req.query["my"])))
            except ValueError:
                mon_pt = None
        if mon_pt is not None:
            big, full, exe = await asyncio.get_running_loop().run_in_executor(None, taskbar.foreground_info, mon_pt)
        else:
            big = bool(self.state.get("fgBig", False))
            full = bool(self.state.get("fgFull", False))
            exe = self.state.get("fgExe", "")
        return {"fgBig": bool(big), "fgFull": bool(full), "fgExe": exe}

    def _qr_payloads(self, url: str, lite: bool):
        """PNG/SVG del QR cacheados: el estado se consulta cada pocos cientos de ms."""
        key = (url, bool(lite))
        cached = getattr(self, "_qr_cache", None)
        if cached and cached[0] == key:
            return cached[1], cached[2]
        png = None if lite else segno.make(url, error="m").png_data_uri(scale=6, border=2)
        svg = "" if lite else segno.make(url, error="m").svg_inline(scale=6, dark="#111", light="#fff")
        self._qr_cache = (key, png, svg)
        return png, svg

    async def local_state(self, req):
        self.local_only(req)
        url = self.pair_url()
        cfg = self.store.config
        lite = req.query.get("lite") == "1"
        qr_png, qr_svg = ((None, "") if not cfg.get("lan_enabled", False) else self._qr_payloads(url, lite))
        if lite and self.island_on and (time.time() - getattr(self, "_media_polled_at", 0.0)) > 0.45:
            try:
                self.state["media"] = await media.now_playing(cfg.get("media_filter", "any"), cfg.get("media_apps", ""))
                self._media_polled_at = time.time()
            except Exception:
                pass
        loop = asyncio.get_running_loop()
        shelf_files = await loop.run_in_executor(None, _listdir, self.store.shelf, bool(cfg.get("shelf_media_info", True)))
        # lo recibido del móvil también en la consulta ligera de la isla (antes salía vacío y no se veía nada)
        recv_files = await loop.run_in_executor(None, _listdir, self.store.received, False)
        wol_info = None if lite else await loop.run_in_executor(None, wol.primary_network_info)
        return web.json_response({
            "theme": cfg.get("theme", "negro"), "mode": cfg.get("mode", "muesca"),
            "shapeIdle": cfg.get("shape_idle", cfg.get("mode", "flotante")),
            "shapeWindowed": cfg.get("shape_windowed", cfg.get("mode", "flotante")),
            "shapeMax": cfg.get("shape_max", "slim" if cfg.get("slim_when_max", True) else cfg.get("mode", "flotante")),
            "slimWidth": cfg.get("slim_width", 142),
            "shapeOpen": cfg.get("shape_open", "muesca"),
            "cities": cfg.get("cities", []), "weatherCity": cfg.get("weather_city"),
            "lanEnabled": bool(cfg.get("lan_enabled", False)),
            "lanPort": self.lan_port,
            "remoteClipEnabled": bool(cfg.get("remote_clip_enabled", False)),
            "tokenTtlDays": int(cfg.get("token_ttl_days", 0) or 0),
            "qrPng": qr_png,
            "code": self.current_code() if cfg.get("lan_enabled", False) else "",
            "expires": self.code_exp if cfg.get("lan_enabled", False) else 0,
            "url": url if cfg.get("lan_enabled", False) else "",
            "urls": ([self.pair_url(ip) for ip in self.ips] if cfg.get("lan_enabled", False) else []),
            "port": self.port,
            "qr": qr_svg,
            "devices": [{"id": d["id"], "name": d["name"], "added": d["added"], "last": d["last"],
                         "expires": d.get("expires"),
                         "perms": self.store._default_perms(d.get("perms"))}
                        for d in self.store.devices.values()],
            "connected": len(self.clients), "events": self.events[-15:][::-1],
            "received": str(self.store.received), "shelf": str(self.store.shelf),
            "shelfFiles": shelf_files[:60],
            "receivedFiles": recv_files[:20],
            "dock": bool(cfg.get("dock")), "autostart": self.autostart_active(),
            "notifIsland": cfg.get("notif_island", True), "tabsHidden": cfg.get("tabs_hidden", []),
            "lyrics": self.lyrics_on(),
            "lyricsData": (self.lyrics if (self.lyrics_on() and self.lyrics and not self.lyrics.get("loading")) else None),
            "serverTime": round(time.time(), 3),
            "audio": self.state["audio"], "timers": self.timers,
            "notifs": self.notifs.items[:30], "notifOk": self.notifs.ok,
            "wol": wol_info,
            "activities": self.state.get("activities", []),
            **await self._local_fg_state(req),
            "font": cfg.get("font", "instrument"), "topGap": cfg.get("top_gap", 6), "clock24": cfg.get("clock", "sistema"),
            "note": cfg.get("note", ""), "liveMusic": cfg.get("live_music", True),
            "liveDownloads": cfg.get("live_downloads", True), "liveAgents": cfg.get("live_agents", True),
            "slimWhenMax": cfg.get("slim_when_max", True), "startMenu": cfg.get("start_menu", "nega"),
            "openTabMode": cfg.get("open_tab_mode", "last"), "islandCpu": bool(cfg.get("island_cpu", False)),
            "textSize": cfg.get("text_size", "normal"), "highContrast": bool(cfg.get("high_contrast", False)),
            "reduceMotion": bool(cfg.get("reduce_motion", False)), "hideUntilHover": bool(cfg.get("hide_until_hover", False)),
            "openDelay": cfg.get("open_delay", 140), "animSpeed": cfg.get("anim_speed", "normal"),
            "idleShow": cfg.get("idle_show", "time"), "islandScale": cfg.get("island_scale", 90),
            "islandOpenScale": cfg.get("island_open_scale", 95), "cornerScale": cfg.get("corner_scale", 100),
            "hudVolume": cfg.get("hud_volume", True), "hideInCapture": bool(cfg.get("hide_in_capture", False)),
            "notifStyle": cfg.get("notif_style", "limpia"), "notifMuted": _silencios(cfg.get("notif_muted")),
            "notifDuration": cfg.get("notif_duration", 6), "agentNotify": cfg.get("agent_notify", True),
            "notifyLocks": bool(cfg.get("notify_locks", False)),
            "dockStyle": cfg.get("dock_style", "isla"), "dockPos": cfg.get("dock_pos", "abajo"),
            "dockMagnify": cfg.get("dock_magnify", True), "dockMagnifyScale": cfg.get("dock_magnify_scale", 150),
            "dockWaveAll": cfg.get("dock_wave_all", True),
            "dockWaveHeight": cfg.get("dock_wave_height", 16),
            "dockWaveRadius": cfg.get("dock_wave_radius", 110),
            "dockSize": cfg.get("dock_size", 100), "dockAutohide": self._dock_hide_mode(cfg) in ("max", "always"),
            "dockAutohideMode": self._dock_hide_mode(cfg),
            "dockAllScreens": cfg.get("dock_all_screens", True), "appsPerScreen": bool(cfg.get("apps_per_screen", False)),
            "winNumKeys": bool(cfg.get("win_num_keys", False)),
            "hideTaskbarOnly": bool(cfg.get("hide_taskbar_only", False)),
            "taskbarTrace": bool(cfg.get("taskbar_trace", False)),
            "hideTaskbarSide": bool(cfg.get("hide_taskbar_side", False)),
            "dockPreviews": cfg.get("dock_previews", True),
            "dockMedia": cfg.get("dock_media", True), "dockBadges": cfg.get("dock_badges", True),
            "dockMediaStyle": cfg.get("dock_media_style", "vinilo"), "dockMediaTitle": cfg.get("dock_media_title", True),
            "accent": cfg.get("accent", "#eef3f8"), "idleAlign": cfg.get("idle_align", "centro"),
            "liquidGlass": cfg.get("liquid_glass", True),
            "glassMouseGlow": cfg.get("glass_mouse_glow", True),
            "glassIntensity": cfg.get("glass_intensity", 22),
            "glassOpacity": cfg.get("glass_opacity", 88),
            "dockOpacity": cfg.get("dock_opacity"),
            "glassColor": cfg.get("glass_color", "#ffffff"),
            "musicTint": cfg.get("music_tint", True), "focusMin": cfg.get("focus_min", 25),
            "breakMin": cfg.get("break_min", 5),
            "visualizer": cfg.get("visualizer", "barras"),
            "progressStyle": cfg.get("progress_style", "pixeles"),
            "closedTitle": bool(cfg.get("closed_title", False)),
            "mediaFilter": cfg.get("media_filter", "any"),
            "mediaApps": cfg.get("media_apps", ""),
            "sideMargin": cfg.get("side_margin", 24),
            "sideHeightPct": cfg.get("side_height_pct", 50),
            "islandMonitor": cfg.get("island_monitor", "primary"),
            "displays": self._displays(),
            "invertScroll": bool(cfg.get("invert_scroll", False)),
            "hudBattery": cfg.get("hud_battery", True),
            "hudBluetooth": cfg.get("hud_bluetooth", True),
            "batteryTime": cfg.get("battery_time", True),
            "hudCapsNum": cfg.get("hud_caps_num", True),
            "hudCpu": bool(cfg.get("hud_cpu", False)),
            "hudRam": bool(cfg.get("hud_ram", False)),
            "hudNet": bool(cfg.get("hud_net", False)),
            "hudStripOn": bool(cfg.get("hud_strip_on", False)),
            "hudGpu": cfg.get("hud_gpu", True),
            "hudUp": bool(cfg.get("hud_up", False)),
            "hudClock": bool(cfg.get("hud_clock", False)),
            "hudBars": bool(cfg.get("hud_bars", False)),
            "hudBg": cfg.get("hud_bg", True),
            "hideInFullscreen": cfg.get("hide_in_fullscreen", True),
            "like": self.like,
            "gameLyrics": bool(cfg.get("game_lyrics", False)),
            "appRules": cfg.get("app_rules", []),
            "obsOn": cfg.get("obs_on", True),
            "obsUrl": cfg.get("obs_url", ""),
            "obsPw": "",
            "hasObsPw": bool(cfg.get("obs_pw", "")),
            "obs": self.state.get("obs", {}),
            "dockTrayAll": bool(cfg.get("dock_tray_all", False)),
            "bandejaRust": bool(cfg.get("bandeja_rust", True)),
            "menuRust": bool(cfg.get("menu_rust", True)),
            "dockRust": bool(cfg.get("dock_rust", True)), "islandRust": bool(cfg.get("island_rust", True)),
            "trayHidden": cfg.get("tray_hidden", []),
            "notifExactTime": bool(cfg.get("notif_exact_time", False)),
            "notifDnd": bool(cfg.get("notif_dnd", False)),
            "clipLayout": cfg.get("clip_layout", "tarjetas"),
            "clipLimit": cfg.get("clip_limit", 30),
            "clipPersist": bool(cfg.get("clip_persist", False)),
            "clipHours": cfg.get("clip_hours", 0),
            "clipSnippets": cfg.get("clip_snippets", []),
            "widgetsActive": cfg.get("widgets_active", ["today", "focus", "weather", "stats"]),
            "todos": cfg.get("todos", []),
            "photosDir": cfg.get("photos_dir", ""),
            "countdownTitle": cfg.get("countdown_title", ""),
            "countdownDate": cfg.get("countdown_date", ""),
            "fxCfg": cfg.get("fx_cfg", "USD: EUR, GBP"),
            "watchUrls": cfg.get("watch_urls", ""),
            "pingHost": cfg.get("ping_host", "1.1.1.1"),
            "customAgents": cfg.get("custom_agents", ["Orca"]),
            "exportDirs": cfg.get("export_dirs", ""),
            "nightlightWarn": cfg.get("nightlight_warn", True),
            "nightlightWarnActive": self.state.get("nightlightWarn", ""),
            "shelfMediaInfo": cfg.get("shelf_media_info", True),
            "apiNotifyOn": cfg.get("api_notify_on", True),
            "tiles": [t for t in self.tiles.values() if time.time() - t["ts"] < 3600],
            "controls": self.state.get("controls", {}),
            "tempUnit": cfg.get("temp_unit", "C"),
            "weatherStyle": cfg.get("weather_style", "minimo"),
            "timerSound": cfg.get("timer_sound", "una_vez"),
            "netUnit": cfg.get("net_unit", "MB/s"),
            "callTimer": cfg.get("call_timer", True),
            "micHud": cfg.get("mic_hud", True),
            "animIdle": cfg.get("anim_idle", True),
            "dockBelow": bool(cfg.get("dock_below", False)),
            "hudBrightness": cfg.get("hud_brightness", True),
            "hudFontSize": cfg.get("hud_font_size", "normal"),
            "hudBgStyle": cfg.get("hud_bg_style", "oscuro"),
            "shelfScreenshots": bool(cfg.get("shelf_screenshots", False)),
            "launcherSlots": cfg.get("launcher_slots", [{"label": "", "path": ""} for _ in range(6)]),
            "ringing": self._ring_until > time.time(),
            "conflicts": self.state.get("conflicts", []),
            "update": self.state.get("update") or updater.cached_status(),
            "cam": self.cam.status(), "camSetup": self.state.get("camSetup") or camsetup.status(self.cam),
            "camOpts": {"out": str(cfg.get("cam_out", "auto") or "auto"),
                        "fps": int(cfg.get("cam_fps") or 30),
                        "mirror": bool(cfg.get("cam_mirror", False)),
                        "autostart": bool(cfg.get("cam_autostart", True))},
            "hotkeys": self.store.config.get("hotkeys"), "line": self.state["line"],
            "island": self.island_on, "islandPos": self.store.config.get("island_pos", "centro"), "stats": self.state["stats"], "media": self.state["media"],
            "openTab": (self.state.get("openTab") if (self.state.get("openTab") or {}).get("seq", 0) > time.time() - 3 else None),
        })

    async def local_action(self, req):
        try:
            return await self._local_action(req)
        except (ValueError, TypeError, OverflowError, KeyError, AttributeError) as e:
            # datos que no cuadran con la orden: se rechaza sin tratarlo como una avería del servidor
            logging.getLogger("aiohttp.server").warning("orden rechazada: %r", e, exc_info=True)
            raise web.HTTPBadRequest(text="Orden no válida")

    async def _local_action(self, req):
        self.local_only(req)
        try:
            d = await req.json(loads=_leer_json)
        except Exception:
            raise web.HTTPBadRequest(text="JSON inválido")
        if not isinstance(d, dict):
            raise web.HTTPBadRequest(text="JSON inválido")
        a = d.get("a")
        if a == "newcode":
            self.new_code()
        elif a == "revoke":
            target_id = d.get("id")
            self.store.revoke(target_id)
            for ws in list(self.clients):
                if not target_id or getattr(ws, "_dev_id", None) == target_id:
                    try:
                        await ws.send_json({"t": "revoked"})
                    except Exception:
                        pass
                    await ws.close()
        elif a == "open":
            system.open_path(self.store.shelf if d.get("what") == "shelf" else self.store.received)
        elif a == "island":
            if "on" in d:
                self.island_on = bool(d.get("on"))
                self.store.config["island"] = self.island_on
            if d.get("pos") in ("izquierda", "centro-izq", "centro", "centro-der", "derecha", "borde_izq", "borde_der"):
                self.store.config["island_pos"] = d["pos"]
            self.store.save_config()
            self._notify_cfg()
        elif a == "like":
            m = self.state.get("media") or {}
            if Path(str(m.get("exe") or "")).name.lower() != "spotify.exe" or getattr(self, "_guardando", False):
                return web.json_response({"ok": False})
            from . import favoritos
            self._guardando = True
            try:
                ok = await asyncio.get_running_loop().run_in_executor(None, favoritos.guardar)
            finally:
                self._guardando = False
            self.like = {"n": self.like["n"] + 1, "ok": bool(ok)}
            return web.json_response({"ok": bool(ok)})
        elif a == "media":
            cfg = self.store.config
            fm, fa = cfg.get("media_filter", "any"), cfg.get("media_apps", "")
            prev_title = (self.state.get("media") or {}).get("title")
            await media.command(d.get("v"), d.get("pos"), fm, fa, app=str(d.get("app") or ""))
            await asyncio.sleep(0.14)
            try:
                m = await media.now_playing(fm, fa)
                if d.get("v") in ("prev", "next"):
                    for _ in range(4):
                        if m and m.get("title") != prev_title:
                            break
                        await asyncio.sleep(0.18)
                        m = await media.now_playing(fm, fa)
                self.state["media"] = m
                if self.lyrics_on() and m and m.get("title"):
                    key = f"{m['title']}|{m.get('artist') or ''}"
                    if not self.lyrics or self.lyrics.get("key") != key:
                        self.lyrics = {"key": key, "loading": True}
                        self.loop.create_task(self._load_lyrics(m, key))
            except Exception:
                pass
            return web.json_response({"ok": True, "media": self.state.get("media")})
        elif a == "set":
            allowed = {
                "theme": ("negro_puro", "negro", "grafito", "blanco", "medianoche", "cristal", "lavanda", "melocoton", "sakura", "caramelo"),
                "mode": ("muesca", "flotante"),
                "shape_idle": ("flotante", "muesca"),
                "shape_windowed": ("flotante", "muesca"),
                "shape_max": ("slim", "muesca", "flotante", "hide"),
                "shape_open": ("muesca", "flotante"),
                "island_pos": ("izquierda", "centro-izq", "centro", "centro-der", "derecha", "borde_izq", "borde_der"),
                "visualizer": ("barras", "pixeles"),
                "progress_style": ("onda", "pixeles", "cometa", "barras", "simple", "corazones"),
                "clip_layout": ("tarjetas", "lista"),
                "notif_style": ("limpia", "gota"),
                "temp_unit": ("C", "F"),
                "weather_style": ("minimo", "colorido"),
                "dock_media_style": ("vinilo", "portada", "onda"),
                "timer_sound": ("hasta_responder", "una_vez", "desactivado"),
                "net_unit": ("MB/s", "Mbps"),
                "media_filter": ("any", "only", "except"),
                "dock_pos": ("abajo", "izquierda", "derecha"),
                "hud_font_size": ("pequena", "normal", "mediana"),
                "hud_bg_style": ("ninguno", "oscuro", "cristal", "acento"),
                "cam_out": ("auto", "1080", "720", "480"),
                "cam_fps": ("15", "24", "30", "60"),
                "update_channel": ("stable", "beta"),
            }
            k, v = d.get("key"), d.get("value")
            if k in ("cam_out", "cam_fps") and isinstance(v, (int, float)) and not isinstance(v, bool):
                v = str(int(v))
            if k in allowed and v in allowed[k]:
                self.store.config[k] = v
                if k == "cam_fps":
                    self.store.config[k] = int(v)
                if k == "shape_max":
                    self.store.config["slim_when_max"] = (v == "slim")
                elif k == "slim_when_max":
                    self.store.config["shape_max"] = "slim" if v else "flotante"
                elif k == "mode":
                    self.store.config["shape_idle"] = v
                    self.store.config["shape_windowed"] = v
            elif k == "island_monitor" and (v in ("primary", "all") or (isinstance(v, str) and re.fullmatch(r"disp:\d+", v))):
                self.store.config[k] = v
            elif k == "lyrics":
                self.store.config["lyrics"] = bool(v)
                self.lyrics = None
            elif k == "game_lyrics":
                self.store.config[k] = bool(v)
                if v and not self.lyrics_on():  # sin letra no serviría de nada
                    self.store.config["lyrics"] = True
                    self.lyrics = None
            elif k == "weather_city" and (v is None or isinstance(v, dict)):
                self.store.config["weather_city"] = v
            elif k == "start_menu" and v in ("nega", "windows"):
                self.store.config[k] = v
            elif k == "auto_update":
                self.store.config[k] = bool(v)
            elif k == "island_rust":
                # isla compacta en Rust (en pruebas); se aplica al volver a abrir la isla
                self.store.config[k] = bool(v)
            elif k == "dock_rust":
                # barra de tareas en Rust o HTML; se aplica al volver a abrir la isla
                self.store.config[k] = bool(v)
            elif k == "menu_rust":
                # Menú de Inicio en Rust o HTML. Se aplica al volver a abrir la isla (Electron lo
                # recibe al arrancar), igual que las demás opciones de arranque.
                self.store.config[k] = bool(v)
            elif k == "bandeja_rust":
                # Interruptor del receptor de iconos: Rust (nuevo) o Python (el de siempre).
                self.store.config[k] = bool(v)
                self.stop_traytap()
                self.start_traytap()
            elif k in ("slim_when_max", "live_downloads", "live_agents", "live_music",
                       "island_cpu", "high_contrast", "reduce_motion", "hide_until_hover",
                       "hud_volume", "hide_in_capture", "agent_notify", "dock_magnify",
                       "dock_all_screens", "apps_per_screen", "win_num_keys", "hide_taskbar_side",
                       "dock_previews", "dock_media", "dock_badges", "music_tint",
                       "closed_title", "invert_scroll", "hud_battery", "battery_time", "hud_caps_num",
                       "hud_cpu", "hud_ram", "hud_net", "dock_tray_all", "notif_exact_time",
                       "call_timer", "mic_hud", "obs_on", "hide_in_fullscreen",
                       "cam_mirror", "cam_autostart",
                       "hud_strip_on", "hud_gpu", "hud_up", "hud_clock", "hud_bars", "hud_bg",
                       "nightlight_warn", "shelf_media_info", "shelf_screenshots", "api_notify_on",
                       "anim_idle", "dock_below", "hud_brightness", "hud_bluetooth", "dock_wave_all",
                       "dock_media_title", "notif_dnd", "notify_locks", "taskbar_trace"):
                self.store.config[k] = bool(v)
                if k == "taskbar_trace":
                    taskbar.set_trace(bool(v))
                if k == "win_num_keys" and self.on_hotkeys_reload:
                    try:
                        self.on_hotkeys_reload()
                    except Exception:
                        pass
            elif k == "hide_taskbar_only":
                on = bool(v)
                self.store.config[k] = on
                if not self.store.config.get("dock"):
                    if on:
                        if (not self.store.config.get("taskbar_hidden_by_nega")
                                or self.store.config.get("taskbar_autohide_before") is None):
                            self.store.config["taskbar_autohide_before"] = taskbar.get_autohide()
                        self.store.config["taskbar_hidden_by_nega"] = True
                        taskbar.guard_set(True)
                        taskbar.hide_windows_taskbar()
                    else:
                        ah = self.store.config.get("taskbar_autohide_before")
                        taskbar.guard_set(False)
                        taskbar.show_windows_taskbar(False if ah is None else bool(ah))
                        self.store.config["taskbar_hidden_by_nega"] = False
            elif k == "clip_persist":
                on = bool(v)
                self.store.config[k] = on
                from . import store as _st
                self.clip.configure(persist_path=str(_st.APPDATA / "clip.json") if on else None)
            elif k == "clip_hours":
                hrs = max(0, min(168, int(v)))
                self.store.config[k] = hrs
                self.clip.configure(hours=hrs)
            elif k == "remote_clip_enabled":
                self.store.config["remote_clip_enabled"] = bool(v)
            elif k == "lan_enabled":
                await self.set_lan(bool(v))
                return web.json_response({"ok": True, "lanEnabled": bool(self.store.config.get("lan_enabled"))})
            elif k == "lan_port":
                self.store.config["lan_port"] = max(1024, min(65535, int(v)))
                self.lan_port = self.store.config["lan_port"]
            elif k == "token_ttl_days":
                self.store.config["token_ttl_days"] = max(0, min(30, int(v)))
            elif k == "port":
                p = max(1024, min(65535, int(v)))
                self.store.config["port"] = p
            elif k == "idle_align" and v in ("centro", "izquierda"):
                self.store.config[k] = v
            elif k in ("accent", "glass_color") and isinstance(v, str) and re.fullmatch(r"#[0-9a-fA-F]{6}", v.strip()):
                self.store.config[k] = v.strip().lower()
            elif k in ("liquid_glass", "glass_mouse_glow"):
                self.store.config[k] = bool(v)
                if k == "win_num_keys" and self.on_hotkeys_reload:
                    try:
                        self.on_hotkeys_reload()
                    except Exception:
                        pass
            elif k == "glass_intensity":
                self.store.config[k] = max(0, min(100, int(v)))
            elif k == "glass_opacity":
                self.store.config[k] = max(20, min(100, int(v)))
            elif k == "dock_opacity":
                self.store.config[k] = None if v is None else max(20, min(100, int(v)))
            elif k in ("focus_min", "break_min"):
                self.store.config[k] = max(1, min(180, int(v)))
            elif k == "side_margin":
                self.store.config[k] = max(0, min(120, int(v)))
            elif k == "side_height_pct":
                self.store.config[k] = max(10, min(90, int(v)))
            elif k == "clip_limit":
                lim = max(10, min(200, int(v)))
                self.store.config[k] = lim
                self.clip.configure(limit=lim)
            elif k in ("media_apps", "photos_dir", "countdown_title",
                       "countdown_date", "fx_cfg", "watch_urls", "ping_host",
                       "obs_url", "obs_pw", "export_dirs"):
                self.store.config[k] = str(v or "")[:1000]
            elif k == "widgets_active" and isinstance(v, list):
                self.store.config[k] = [str(x)[:24] for x in v][:4]
            elif k == "clip_snippets" and isinstance(v, list):
                self.store.config[k] = [
                    {"id": str(x.get("id") or secrets.token_hex(3))[:16],
                     "title": str(x.get("title") or "Fragmento")[:40],
                     "text": str(x.get("text") or "")[:4000]}
                    for x in v if isinstance(x, dict)
                ][:30]
            elif k == "todos" and isinstance(v, list):
                self.store.config[k] = [
                    {"id": str(x.get("id") or secrets.token_hex(3))[:16],
                     "text": str(x.get("text") or "")[:120],
                     "done": bool(x.get("done"))}
                    for x in v if isinstance(x, dict)
                ][:40]
            elif k == "app_rules" and isinstance(v, list):
                out_r = []
                for x in v[:40]:
                    if isinstance(x, dict) and x.get("exe"):
                        m = x.get("mode") if x.get("mode") in ("default", "hide", "slim", "hud") else "default"
                        out_r.append({"exe": str(x["exe"]).strip()[:80], "mode": m})
                self.store.config[k] = out_r
            elif k == "custom_agents" and isinstance(v, list):
                self.store.config[k] = [str(x).strip()[:32] for x in v if str(x).strip()][:20]
            elif k == "tray_hidden" and isinstance(v, list):
                self.store.config[k] = [str(x).lower()[:80] for x in v][:50]
            elif k == "dock_autohide":
                mode = "max" if bool(v) else "off"
                self.store.config[k] = (mode != "off")
                self.store.config["dock_autohide_mode"] = mode
                if self.store.config.get("dock"):
                    taskbar.guard_set(True)
            elif k == "dock_autohide_mode" and v in ("off", "max", "always", "full"):
                if v == "full":
                    v = "max"
                self.store.config["dock_autohide_mode"] = v
                self.store.config["dock_autohide"] = (v in ("max", "always"))
                if self.store.config.get("dock"):
                    taskbar.guard_set(True)
            elif k == "open_tab_mode" and v in ("last", "music", "activity", "widgets"):
                self.store.config[k] = v
            elif k == "text_size" and v in ("normal", "large", "xlarge"):
                self.store.config[k] = v
            elif k == "anim_speed" and v in ("relaxed", "normal", "fast"):
                self.store.config[k] = v
            elif k == "idle_show" and v in ("time", "time_only", "time_weather", "date", "cpu", "none"):
                self.store.config[k] = v
            elif k == "dock_style" and v in ("muesca", "isla", "integrada"):
                self.store.config[k] = v
            elif k == "open_delay":
                self.store.config[k] = max(0, min(600, int(v)))
            elif k in ("island_scale", "island_open_scale", "corner_scale", "dock_size"):
                self.store.config[k] = max(50, min(140, int(v)))
            elif k == "dock_magnify_scale":
                self.store.config[k] = max(100, min(190, int(v)))
            elif k == "dock_wave_height":
                self.store.config[k] = max(0, min(36, int(v)))
            elif k == "dock_wave_radius":
                self.store.config[k] = max(40, min(260, int(v)))
            elif k == "notif_duration":
                self.store.config[k] = max(2, min(15, int(v)))
            elif k == "hotkeys" and isinstance(v, dict):
                hk = dict(self.store.config.get("hotkeys") or {})
                for hkey in ("mic", "play", "island", "audio_next", "open_island", "timer_toggle",
                             "obs_rec", "obs_stream", "power_cycle", "color_pick", "screenshot_shelf", "new_reminder",
                             "launcher_1", "launcher_2", "launcher_3", "launcher_4", "launcher_5", "launcher_6"):
                    if hkey in v and isinstance(v[hkey], str):
                        hk[hkey] = v[hkey].strip().lower()[:40]
                self.store.config["hotkeys"] = hk
                if self.on_hotkeys_reload:
                    try:
                        self.on_hotkeys_reload()
                    except Exception:
                        pass
            elif k == "launcher_slots" and isinstance(v, list):
                self.store.config["launcher_slots"] = [
                    {"label": str(x.get("label") or "")[:30], "path": str(x.get("path") or "").strip()[:300]}
                    for x in (v + [{}] * 6)[:6] if isinstance(x, dict)
                ]
            elif k == "font" and v in ("segoe", "instrument", "nunito", "quicksand", "comfortaa", "rounded", "candara",
                                       "corbel", "verdana", "century", "aptos", "inter", "bahnschrift",
                                       "cascadia", "georgia", "calibri"):
                self.store.config[k] = v
            elif k == "clock" and v in ("sistema", "12", "24"):
                self.store.config[k] = v
            elif k == "top_gap":
                self.store.config[k] = max(0, min(40, int(v)))
            elif k == "slim_width":
                self.store.config[k] = max(60, min(320, int(v)))
            elif k == "note":
                self.store.config[k] = str(v)[:2000]
            elif k == "notif_island":
                self.store.config["notif_island"] = bool(v)
            elif k == "tabs_hidden" and isinstance(v, list):
                self.store.config["tabs_hidden"] = [str(x)[:20] for x in v][:12]
            elif k == "cities" and isinstance(v, list):
                self.store.config["cities"] = [c for c in v if isinstance(c, dict)][:4]
            else:
                raise web.HTTPBadRequest(text="Ajuste no válido")
            self.store.save_config()
            self._notify_cfg()
        elif a == "power":
            system.power(d.get("v"), now=bool(d.get("now")))
        elif a == "shelfadd":
            import shutil
            added = 0
            for src in (d.get("paths") or [])[:100]:
                sp = Path(src)
                if sp.is_file():
                    shutil.copy2(sp, _unique(self.store.shelf / _safe_name(sp.name)))
                    added += 1
            if added:
                self.notify(f"{added} archivo(s) en el Estante")
                await self.broadcast({"t": "files"})
        elif a == "openfile":
            folder = self._area(d.get("area", "shelf")).resolve()
            fp = (folder / _safe_name(d.get("name", ""))).resolve()
            if fp.parent == folder and fp.exists():
                system.open_path(fp)
        elif a == "fileaction":
            # menú del clic derecho en los archivos de la isla (Estante y lo recibido del móvil)
            folder = self._area(d.get("area", "shelf")).resolve()
            fp = (folder / _safe_name(d.get("name", ""))).resolve()
            if fp.parent != folder or not fp.is_file():
                return web.json_response({"ok": False, "msg": "Ese archivo ya no está"})
            import shutil, subprocess
            how = d.get("how")
            loop = asyncio.get_running_loop()
            if how == "copyimage":
                ok = await loop.run_in_executor(None, clip.set_image_file, fp)
            elif how == "copyfile":
                ok = await loop.run_in_executor(None, clip.set_files, [fp])
            elif how == "copypath":
                ok = await loop.run_in_executor(None, clip.set_text, str(fp))
            elif how == "reveal":
                subprocess.Popen(["explorer.exe", "/select,", str(fp)])
                ok = True
            elif how == "toshelf" and d.get("area") == "received":
                shutil.copy2(fp, _unique(self.store.shelf / fp.name))
                ok = True
            else:
                ok = False
            return web.json_response({"ok": bool(ok)})
        elif a == "startapp":
            startmenu.launch(d.get("id"))
            usage = self.store.config.setdefault("start_usage", {})
            usage[d["id"]] = usage.get(d["id"], 0) + 1
            self.store.save_config()
            self._notify_cfg()
        elif a == "startpin":
            pins = self.store.config.setdefault("start_pins", [])
            if d.get("id") in pins:
                pins.remove(d["id"])
            elif d.get("id"):
                pins.append(d["id"])
            self.store.save_config()
            self._notify_cfg()
        elif a == "autostart":
            want = bool(d.get("on"))
            try:
                self.set_autostart(want)
                self.store.config["autostart_enabled"] = want
                self.store.config["autostart_migrated"] = True
                self.store.save_config()
            except Exception:
                pass
            # se comprueba de verdad: si Windows no dejó crear el inicio automático, se avisa
            # en vez de dejar el interruptor encendido sin que haga nada
            real = self.autostart_active()
            if want and not real:
                self.notify("No se pudo activar el inicio con Windows. Vuelve a instalar Nega y marca «Iniciar Nega con Windows».")
            self._notify_cfg()
        elif a == "focuswin":
            # Un juego a pantalla completa nunca se minimiza desde la barra: al pulsarlo, Windows
            # ya le devuelve el foco al cerrar el menú Inicio o la propia barra, y el «clic en la
            # app activa = minimizar» lo echaba otra vez al escritorio (entraba y salía).
            is_full = await asyncio.get_running_loop().run_in_executor(
                None, taskbar.is_fullscreen_window, d["hwnd"], 0.0
            )
            toggle = not bool(d.get("notoggle")) and not is_full
            await asyncio.get_running_loop().run_in_executor(
                None, taskbar.focus, d["hwnd"], toggle, bool(d.get("minimize")) and not is_full
            )
            # La barra de Nega se aparta ya si la ventana traída delante es un juego a pantalla
            # completa: si espera al sondeo (1,7 s), se queda encima y el juego se minimiza.
            full = await asyncio.get_running_loop().run_in_executor(
                None, taskbar.is_fullscreen_window, d["hwnd"]
            )
            # Solo se aparta la barra de la pantalla donde está el juego: la del otro monitor
            # se quedaba escondida al lanzar el juego desde ella.
            if full and "mx" in d and "my" in d:
                try:
                    full = taskbar.window_on_monitor_of(d["hwnd"], (int(float(d["mx"])), int(float(d["my"]))))
                except (TypeError, ValueError):
                    pass
            return web.json_response({"ok": True, "full": bool(full)})
        elif a == "raisedrag":
            # la miniatura del archivo debe quedar por encima de la barra, como en Windows
            await asyncio.get_running_loop().run_in_executor(None, taskbar.raise_drag_image)
        elif a == "thumbbtn":
            taskbar.press_thumb(d["hwnd"], d["id"])
        elif a == "closewin":
            taskbar.close(d["hwnd"])
        elif a == "killwin":
            taskbar.kill_win(d["hwnd"])
        elif a == "launch":
            req_p = str(d.get("path") or "").strip()
            allowed_launch = {"taskmgr.exe", "explorer.exe"}
            allowed_launch |= {str(p.get("path") or "").strip() for p in self.dock_pins() if p.get("path")}
            allowed_launch |= {str(p.get("exe") or "").strip() for p in self.dock_pins() if p.get("exe")}
            for w in await asyncio.get_running_loop().run_in_executor(None, taskbar.windows, None):
                if w.get("exe"):
                    allowed_launch.add(str(w["exe"]).strip())
            if req_p and not req_p.startswith("\\\\") and req_p in allowed_launch:
                os.startfile(req_p)
            else:
                raise web.HTTPForbidden(text="Ruta de lanzamiento no permitida")
        elif a == "open_url":
            system.open_url(str(d.get("url") or ""), str(d.get("browser") or ""))
        elif a == "launchapp":
            pins = {p.get("path") for p in self.dock_pins()}
            if d.get("path") in pins:
                os.startfile(d["path"])
        elif a == "pin":
            pins = [p for p in self.dock_pins() if p.get("path") != d.get("path")]
            pins.append({"name": str(d.get("name", ""))[:60], "path": d.get("path"), "exe": d.get("exe", "")})
            self.store.config["dock_pins"] = pins
            self.store.save_config()
            self._notify_cfg()
        elif a == "dock_order":
            # orden completo de la barra (anclados y abiertos). Lo comparten la barra Rust y la HTML.
            orden = list(dict.fromkeys(x[:400] for x in (d.get("order") or []) if isinstance(x, str) and x))[:200]
            if not (d.get("migrate") and cfg_orden(self.store.config)) and orden != cfg_orden(self.store.config):
                self.store.config["dock_order"] = orden
                self.store.save_config()
                self._dock_cache = None
        elif a == "pins_order":
            # la barra manda el orden nuevo de los anclados (por su ruta) tras arrastrar uno
            orden = [str(x) for x in (d.get("order") or []) if isinstance(x, str)][:200]
            pins = self.dock_pins()
            pos = {ruta: i for i, ruta in enumerate(orden)}
            nuevos = sorted(pins, key=lambda p: pos.get(str(p.get("path") or ""), len(orden) + pins.index(p)))
            if [p.get("path") for p in nuevos] != [p.get("path") for p in pins]:
                self.store.config["dock_pins"] = nuevos
                self.store.save_config()
                self._notify_cfg()
        elif a == "unpin":
            self.store.config["dock_pins"] = [p for p in self.dock_pins()
                                              if p.get("path") != d.get("path") and p.get("exe") != d.get("path")]
            self.store.save_config()
            self._notify_cfg()
        elif a == "dock":
            self.set_dock(bool(d.get("on")))
            self._notify_cfg()
        elif a == "peektray":
            taskbar.guard_peek(8 if d.get("on") else 0)
            taskbar.peek_windows_taskbar(bool(d.get("on")))
        elif a == "win_tray":
            await asyncio.to_thread(taskbar.open_win_tray)
        elif a == "test_notif":
            samples = [
                ("Nega", "Notificación de prueba", "Así se muestran los avisos reales con título completo y varias líneas de texto legible en la isla."),
                ("WhatsApp", "Elena · Grupo del proyecto", "¿Has visto ya cómo queda la nueva burbuja de avisos? Ahora se lee todo el mensaje sin cortes."),
                ("Terminal", "APP / Compilación completada", "Listo: Nega-Setup.exe generado sin errores y todas las comprobaciones superadas correctamente."),
                ("Discord", "Alex te mencionó en #general", "Pásate un momento cuando puedas para revisar los cambios finales antes de subir la versión."),
            ]
            idx = int(getattr(self, "_test_notif_idx", 0)) % len(samples)
            self._test_notif_idx = idx + 1
            s_app, s_title, s_body = samples[idx]
            app_nm = str(d.get("app") or s_app).strip()[:40]
            title = str(d.get("title") or s_title).strip()[:120]
            body = str(d.get("body") or s_body).strip()[:240]
            it = await self.notifs.push_custom(app_nm, title, body, test=True)
            return web.json_response({"ok": True, "item": it})
        elif a == "wa_reply":
            from . import wa_reply
            res = await asyncio.get_running_loop().run_in_executor(
                None, wa_reply.reply, str(d.get("chat") or "")[:120], str(d.get("text") or "")[:4000], str(d.get("aumid") or ""))
            return web.json_response(res)
        elif a == "open_notif":
            ok = await asyncio.get_running_loop().run_in_executor(
                None,
                taskbar.open_notif,
                str(d.get("app") or ""),
                str(d.get("aumid") or ""),
                str(d.get("title") or ""),
                str(d.get("body") or ""),
                self.dock_pins(),
            )
            return web.json_response({"ok": bool(ok)})
        elif a == "reset_section":
            keys = [str(k) for k in (d.get("keys") or [])][:200]
            changed = self.store.reset_keys(keys)
            cfg = self.store.config
            if "lan_enabled" in changed:
                await self.set_lan(bool(cfg.get("lan_enabled", True)))
            if "autostart_enabled" in changed:
                try:
                    self.set_autostart(bool(cfg.get("autostart_enabled", True)))
                except Exception:
                    pass
            self._notify_cfg()
            return web.json_response({"ok": True, "keys": changed})
        elif a == "reset_config":
            self.store.reset_defaults()
            cfg = self.store.config
            self.island_on = bool(cfg.get("island", True))
            self.timers = []
            self.state["timers"] = []
            self.clip.configure(limit=int(cfg.get("clip_limit", 30)), hours=int(cfg.get("clip_hours", 0)), persist_path=None)
            self.set_dock(bool(cfg.get("dock", True)))
            if self.on_hotkeys_reload:
                try:
                    self.on_hotkeys_reload()
                except Exception:
                    pass
            self._notify_cfg()
            return web.json_response({"ok": True})
        elif a == "diag":
            taskbar._log("electron " + str(d.get("msg") or "")[:200].replace("\n", " "))
            return web.json_response({"ok": True})
        elif a == "windows_ready":
            # Electron avisa de que isla y todos los Dock tienen datos pintados.
            self.windows_ready.set()
            return web.json_response({"ok": True})
        elif a == "hide_taskbar":
            # Electron lo pide justo antes de enseñar la barra de Nega: así la de Windows
            # desaparece primero y las dos no se ven solapadas al arrancar.
            cfg = self.store.config
            if cfg.get("dock") or cfg.get("hide_taskbar_only"):
                if not cfg.get("taskbar_hidden_by_nega") or cfg.get("taskbar_autohide_before") is None:
                    cfg["taskbar_autohide_before"] = taskbar.get_autohide()
                    cfg["taskbar_hidden_by_nega"] = True
                    self.store.save_config()
                # Recién encendido el PC (Nega arranca con Windows), Explorer todavía está
                # colocando su barra y reclamando su hueco: ocultarla en ese momento era una
                # pelea (la barra parpadeaba y las dos se solapaban). Se espera a que Explorer
                # se quede quieto; pasados 5 min desde el encendido no se espera nada.
                await asyncio.to_thread(taskbar.hide_windows_taskbar, not taskbar.taskbar_hidden())
                taskbar.guard_set(True)
                return web.json_response({"ok": True})
            return web.json_response({"ok": False})
        elif a == "reset_startup_metrics":
            self.startup_metrics = {}
            return web.json_response({"ok": True})
        elif a == "quit":
            # Cerrar la app no cambia la preferencia: solo se apagan los listeners.
            self.quit_requested = True
            await self.stop_lan_listeners()
            if self.on_quit:
                self.loop.call_later(0.2, self.on_quit)
        elif a == "check_update":
            self.state["update"] = await asyncio.to_thread(updater.check, self.store.config, True)
            return web.json_response({"ok": True, "update": self.state["update"]})
        elif a == "apply_update":
            res = await asyncio.to_thread(updater.apply, self.port, self.store.config, bool(d.get("reopenSettings", True)))
            self.state["update"] = await asyncio.to_thread(updater.check, self.store.config, False)
            if res.get("ok"):
                self.quit_requested = True
                if self.on_quit and self.loop:
                    self.loop.call_later(0.25, self.on_quit)
            return web.json_response(res)
        elif a == "lyrics":
            self.store.config["lyrics"] = bool(d.get("on"))
            self.store.save_config()
            self._notify_cfg()
            self.lyrics = None
        elif a == "openpanel":
            from .island import open_panel
            open_panel(f"http://127.0.0.1:{self.port}/panel")
        elif a == "openisland":
            self.island_on = True
            self.state["openTab"] = {"tab": str(d.get("tab") or "notifs")[:20], "seq": time.time()}
        elif a == "shortcuts":
            import subprocess
            ps1 = Path(__file__).resolve().parent.parent / "scripts" / "accesos.ps1"
            subprocess.Popen(["powershell", "-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-File", str(ps1)],
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        elif a == "tray_click":
            from . import tray_native
            item_id = str(d.get("id") or "")
            name = str(d.get("name") or "")
            exe = str(d.get("exe") or "")
            bn = str(d.get("bn") or "").lower()
            sys_tgt = str(d.get("systemTarget") or "").lower()
            btn = str(d.get("button") or "left").lower()
            sx = d.get("sx")
            sy = d.get("sy")
            ok, native_menu = await asyncio.get_running_loop().run_in_executor(
                None, tray_native.interact_tray_item, item_id, name, btn,
                int(sx) if sx is not None else None, int(sy) if sy is not None else None,
                bn, d.get("uiaIndex") if isinstance(d.get("uiaIndex"), int) else None,
                bool(d.get("double")),
            )
            if not ok and btn == "left":
                if sys_tgt == "bluetooth" or bn == "sys:bluetooth":
                    import subprocess
                    try:
                        subprocess.Popen(["explorer.exe", "shell:::{28803F59-3A75-4058-995F-4EE5503B023C}"])
                        ok = True
                    except Exception:
                        os.startfile("ms-settings:bluetooth")
                        ok = True
                elif bn == "securityhealthsystray.exe":
                    os.startfile("windowsdefender:")
                    ok = True
                elif exe:
                    wins = await asyncio.get_running_loop().run_in_executor(None, taskbar.windows, None)
                    target_bn = Path(exe).name.lower()
                    w = next((x for x in wins if Path(x.get("exe") or "").name.lower() == target_bn), None)
                    if w:
                        await asyncio.get_running_loop().run_in_executor(None, taskbar.focus, w["hwnd"], False)
                        ok = True
                    elif os.path.exists(exe):
                        os.startfile(exe)
                        ok = True
            return web.json_response({"ok": bool(ok), "nativeMenu": bool(native_menu)})
        elif a == "tray_close":
            bn = str(d.get("bn") or "").strip().lower()
            if bn:
                await asyncio.get_running_loop().run_in_executor(None, taskbar.close_tray_app, bn, bool(d.get("force", True)))
        elif a == "tray_hide":
            bn = str(d.get("bn") or "").lower().strip()
            if bn:
                hid = list(self.store.config.get("tray_hidden") or [])
                if bn not in hid:
                    hid.append(bn)
                self.store.config["tray_hidden"] = hid
                self.store.save_config()
            self._notify_cfg()
        elif a == "tray_pin":
            # sacar un icono de "ocultos" a la barra (pin=True) o devolverlo (pin=False), como arrastrar en Windows
            bn = str(d.get("bn") or "").lower().strip()[:80]
            if bn:
                pin = bool(d.get("pin", True))
                pinned = [x for x in (self.store.config.get("tray_pinned") or []) if x != bn]
                unpinned = [x for x in (self.store.config.get("tray_unpinned") or []) if x != bn]
                if pin:
                    pinned.append(bn)
                else:
                    unpinned.append(bn)
                self.store.config["tray_pinned"] = pinned[:30]
                self.store.config["tray_unpinned"] = unpinned[:50]
                self.store.save_config()
            self._notify_cfg()
        elif a == "tray_unhide":
            bn = str(d.get("bn") or "").lower().strip()
            if bn == "*":
                self.store.config["tray_hidden"] = []
            else:
                self.store.config["tray_hidden"] = [x for x in (self.store.config.get("tray_hidden") or []) if x != bn]
            self.store.save_config()
            self._notify_cfg()
        elif a == "audio_device":
            await asyncio.get_running_loop().run_in_executor(None, audio.set_default_device, d.get("id"))
            self.state["audio"] = await self._audio_state()
        elif a == "audio_cycle":
            nxt = await asyncio.get_running_loop().run_in_executor(None, audio.cycle_output)
            self.state["audio"] = await self._audio_state()
            if nxt:
                self.notify(f"Salida: {nxt['name'][:36]}")
        elif a == "app_vol":
            await asyncio.get_running_loop().run_in_executor(None, audio.set_app_volume, d.get("pid"), d.get("v"))
        elif a == "mediavol":
            med = self.state.get("media") or {}
            h_app = str(d.get("app") or med.get("app") or "")
            h_exe = str(d.get("exe") or med.get("exe") or "")
            res = await asyncio.get_running_loop().run_in_executor(None, audio.set_media_volume, float(d.get("v", 50)), h_app, h_exe)
            self.state["audio"] = await self._audio_state()
            return web.json_response({"ok": bool(res), "appAudio": res or self.state["audio"].get("appAudio")})
        elif a == "app_mute":
            await asyncio.get_running_loop().run_in_executor(None, audio.set_app_mute, d.get("pid"), d.get("muted"))
        elif a == "net_open":
            target = "ms-settings:network-wifi" if d.get("kind") == "wifi" else ("ms-settings:network-ethernet" if d.get("kind") == "ethernet" else "ms-settings:network-status")
            try:
                os.startfile(target)
            except Exception:
                os.startfile("ms-settings:network")
        elif a == "notify":
            msg = str(d.get("text") or d.get("title") or "").strip()[:140]
            if msg:
                self.notify(msg)
        elif a == "diag_save":
            import json as _j
            dest = Path.home() / "Desktop" / "Nega-diagnostico.json"
            redact = {
                "macros", "notch_ai_key", "obs_pw", "alexa_webhook_url", "timers",
                "note", "obs_url", "notch_ai_url", "wol_mac", "wol_broadcast",
                "export_dirs", "photos_dir", "watch_urls",
            }
            loop = asyncio.get_running_loop()
            net_d = await loop.run_in_executor(None, taskbar.net_details, True)
            if isinstance(net_d, dict) and "wifiSsid" in net_d:
                net_d = {**net_d, "wifiSsid": "(redactado)"}
            confs = await loop.run_in_executor(None, taskbar.detect_conflicts)
            diag = {"version": VERSION, "config": {k: v for k, v in self.store.config.items() if k not in redact},
                    "audio": self.state.get("audio"), "net": net_d,
                    "update": self.state.get("update"), "conflicts": confs}
            dest.write_text(_j.dumps(diag, ensure_ascii=False, indent=2), encoding="utf-8")
            system.open_path(dest.parent)
        elif a == "brightness":
            v = int(float(d.get("v", 70)))
            system.set_brightness_async(v)
            self.state.setdefault("controls", {})["brightness"] = max(0, min(100, v))
            # sin aviso: el propio deslizador ya enseña el valor (el aviso salía en cada movimiento)
        elif a == "timer_ack":
            self._ring_until = 0.0
        elif a == "mute_app":
            # silencia los avisos de una app durante «min» minutos (0 = volver a mostrarlos)
            app, minutos = str(d.get("app") or "").strip()[:120], d.get("min", 60)
            if not app or isinstance(minutos, bool) or not isinstance(minutos, (int, float)):
                raise web.HTTPBadRequest(text="Orden no válida")
            callados = _silencios(self.store.config.get("notif_muted"))
            callados.pop(app, None)
            if minutos > 0:
                callados[app] = time.time() + min(minutos, 7 * 1440) * 60
            self.store.config["notif_muted"] = callados
            self.store.save_config()
        elif a == "launcher_run":
            idx = int(d.get("slot", 0))
            slots = self.store.config.get("launcher_slots") or []
            if 0 <= idx < len(slots):
                pth = (slots[idx].get("path") or "").strip()
                if pth:
                    opened = False
                    if pth.startswith(("http://", "https://")):
                        opened = system.open_url(pth)
                    else:
                        try:
                            os.startfile(os.path.expandvars(pth))
                            opened = True
                        except OSError:
                            opened = False
                    if not opened:
                        self.notify("No pude abrir el acceso del lanzador")
        elif a == "power_mode":
            await asyncio.get_running_loop().run_in_executor(None, system.set_power_mode, d.get("v", "balanced"))
            self.state.setdefault("controls", {})["powerMode"] = await asyncio.get_running_loop().run_in_executor(None, system.power_mode)
        elif a == "power_cycle":
            pm = await asyncio.get_running_loop().run_in_executor(None, system.cycle_power_mode)
            self.state.setdefault("controls", {})["powerMode"] = pm
            self.notify(f"Energía: {pm}")
        elif a == "nightlight_toggle":
            winput.combo("win+a")
            self.notify("Abre Centro de acciones para Luz nocturna")
        elif a == "obs":
            cfg = self.store.config
            res = await obs.command(d.get("cmd"), d.get("arg", ""), cfg.get("obs_url", ""), cfg.get("obs_pw", ""))
            self.state["obs"] = res.get("obs") or obs.snapshot()
            return web.json_response(res)
        elif a == "agent_hook":
            res = await asyncio.get_running_loop().run_in_executor(
                None, activity.toggle_agent_hook, str(d.get("id") or ""), bool(d.get("on", True)), self.port
            )
            return web.json_response(res)
        elif a == "agent_test":
            nm = str(d.get("name") or "Orca").strip()[:32]
            activity.push_agent_event(source="custom", name=nm, event="working", detail="Prueba desde Nega", session="test-1")
            async def _finish():
                await asyncio.sleep(3.5)
                activity.push_agent_event(source="custom", name=nm, event="done", detail="Prueba completada", session="test-1")
            if self.loop:
                self.loop.create_task(_finish())
            self.notify(f"Prueba enviada a {nm}")
        elif a == "agent_add":
            nm = str(d.get("name") or "").strip()[:32]
            if nm:
                lst = list(self.store.config.get("custom_agents") or ["Orca"])
                if nm not in lst:
                    lst.append(nm)
                self.store.config["custom_agents"] = lst[:20]
                self.store.save_config()
            self._notify_cfg()
        elif a == "agent_del":
            nm = str(d.get("name") or "").strip()
            self.store.config["custom_agents"] = [x for x in (self.store.config.get("custom_agents") or []) if x != nm]
            self.store.save_config()
            self._notify_cfg()
        elif a == "color_pick":
            c = await asyncio.get_running_loop().run_in_executor(None, system.color_under_cursor)
            if c:
                clip.set_text(c["hex"])
                self.notify(f"Color copiado: {c['hex']} ({c['rgb']})")
                return web.json_response({"ok": True, "color": c})
        elif a == "screenshot_shelf":
            res = await asyncio.get_running_loop().run_in_executor(None, system.screenshot_to_shelf, str(self.store.shelf))
            if res:
                self.notify(f"Captura en Estante: {res['name']}")
                await self.broadcast({"t": "files"})
        elif a == "clip_copy_img":
            raw = self.clip.image_bytes(int(d.get("id", 0)))
            if raw:
                await asyncio.get_running_loop().run_in_executor(None, clip.set_image, raw)
                self.notify("Imagen copiada al portapapeles")
        elif a == "clipboard_set_png":
            import base64
            du = str(d.get("dataUrl") or "")
            if "," in du:
                raw = base64.b64decode(du.split(",", 1)[1])
                await asyncio.get_running_loop().run_in_executor(None, clip.set_image, raw)
                self.notify("Informe copiado como imagen")
        elif a == "geolocate":
            g = await asyncio.get_running_loop().run_in_executor(None, widgets_data.geolocate_city)
            if g and g.get("city"):
                self.store.config["weather_city"] = {"name": g["city"], "lat": g.get("lat"), "lon": g.get("lon")}
                self.store.save_config()
            self._notify_cfg()
            return web.json_response({"ok": True, "city": self.store.config.get("weather_city")})
        elif a == "tile_clear":
            self.tiles.pop(str(d.get("id") or ""), None)
        elif a == "test_beep":
            try:
                import winsound
                winsound.MessageBeep(0x40)
            except Exception:
                pass
        elif a == "lan":
            res = await self.set_lan(bool(d.get("on")))
            return web.json_response(res)
        elif a == "set_device_perm":
            ok_p = self.store.set_device_perm(d.get("id"), str(d.get("perm") or ""), bool(d.get("value")))
            return web.json_response({"ok": bool(ok_p)})
        elif a == "open_settings":
            target = {
                "sound": "ms-settings:sound",
                "bluetooth": "ms-settings:bluetooth",
                "network-wifi": "ms-settings:network-wifi",
                "network-status": "ms-settings:network-status",
                "network-ethernet": "ms-settings:network-ethernet",
            }.get(str(d.get("what") or ""))
            if target:
                try:
                    os.startfile(target)
                except Exception:
                    pass
        elif a == "win_panel":
            # Plan B: bajar un momento las ventanas de Nega para que el panel nativo salga delante.
            await asyncio.get_running_loop().run_in_executor(None, taskbar.lower_nega_windows, 1800)
            what = str(d.get("what") or "")
            if what == "network":
                try:
                    os.startfile("ms-availablenetworks:")
                except Exception:
                    try:
                        os.startfile("ms-settings:network-status")
                    except Exception:
                        pass
            elif what == "calendar":
                # calendario nativo: el centro de notificaciones de Windows 11 (Win+N)
                winput.combo("win+n")
            else:
                winput.combo("win+a")
        elif a in ("volume", "mute", "mic", "timer", "untimer", "key", "macro"):
            await self.handle({"t": a, **{k: v for k, v in d.items() if k != "a"}},
                              dev={"id": "local", "name": "Este PC",
                                   "perms": {"control": True, "screen": True, "files": True,
                                             "clipboard": True, "macros_edit": True, "power": True}})
            self.state["audio"] = await self._audio_state()
        return web.json_response({"ok": True})

    # ---------- bucle de estado ----------
    async def broadcast(self, msg):
        perf = getattr(self, "_perf", None)
        if perf is not None:
            perf["ws"] += 1
            t = str((msg or {}).get("t") or "?")
            perf.setdefault("msgs", {})
            perf["msgs"][t] = perf["msgs"].get(t, 0) + 1
        # todos a la vez y con tope: un móvil que se fue de la Wi-Fi no puede parar a la isla ni a los demás
        await asyncio.gather(*(self._ws_send(g, ws, msg)
                               for g in (self.local_clients, self.clients) for ws in list(g)))

    async def _ws_send(self, group, ws, msg):
        try:
            await asyncio.wait_for(ws.send_json(msg), 4)
        except Exception:
            group.discard(ws)
            asyncio.ensure_future(self._ws_close(ws))

    @staticmethod
    async def _ws_close(ws):
        # al cerrarla, el otro lado se entera y vuelve a conectar
        try:
            await ws.close()
        except Exception:
            pass

    def visual_snapshot(self):
        """Estado visual minimo para pintar la interfaz al instante.
        Sin tokens, contrasenas, dispositivos ni rutas de datos personales."""
        cfg = self.store.config
        try:
            pins = [{"name": p.get("name"), "path": p.get("path"), "exe": p.get("exe")}
                    for p in self.dock_pins()]
        except Exception:
            pins = []
        return {
            "version": 1,
            "dock": bool(cfg.get("dock")),
            "dock_all_screens": bool(cfg.get("dock_all_screens", True)),
            "dock_pos": cfg.get("dock_pos", "abajo"),
            "dock_style": cfg.get("dock_style", "isla"),
            "dock_size": cfg.get("dock_size", 100),
            "dock_pins": pins,
            "island": bool(cfg.get("island", True)),
            "island_pos": cfg.get("island_pos", "centro"),
            "island_monitor": cfg.get("island_monitor", "primary"),
            "theme": cfg.get("theme", "negro"),
            "accent": cfg.get("accent", "#eef3f8"),
            "font": cfg.get("font", "instrument"),
            "clock": cfg.get("clock", "sistema"),
            "start_menu": cfg.get("start_menu", "nega"),
            "liquid_glass": cfg.get("liquid_glass", True),
            "glass_opacity": cfg.get("glass_opacity", 88),
            "dock_hide_mode": self._dock_hide_mode(cfg),
            "dock_magnify": cfg.get("dock_magnify", True),
            "dock_magnify_scale": cfg.get("dock_magnify_scale", 150),
            "dock_previews": cfg.get("dock_previews", True),
            "dock_media": cfg.get("dock_media", True),
            "dock_badges": cfg.get("dock_badges", True),
        }

    def save_visual_snapshot(self):
        """Guarda la instantanea en datos\\visual-snapshot.json (sin secretos)."""
        try:
            p = _store_mod.APPDATA / "visual-snapshot.json"
            p.parent.mkdir(parents=True, exist_ok=True)
            tmp = p.with_name(p.name + ".tmp")
            tmp.write_text(json.dumps(self.visual_snapshot(), ensure_ascii=False), encoding="utf-8")
            tmp.replace(p)
        except Exception:
            pass

    async def local_visual(self, req):
        self.local_only(req)
        return web.json_response(self.visual_snapshot(), headers={"Cache-Control": "no-store"})

    async def local_startup_metric(self, req):
        self.local_only(req)
        try:
            d = await req.json()
        except Exception:
            return web.json_response({"ok": False}, status=400)
        wid = str(d.get("wid") or "")[:64]
        state = str(d.get("state") or "")[:32]
        label = str(d.get("label") or "")[:32]
        ts = float(d.get("ts") or 0.0)
        mono = float(d.get("mono") or 0.0)
        if not wid or not state:
            return web.json_response({"ok": False}, status=400)
        self.startup_metrics.setdefault(wid, {"label": label, "events": []})
        if label and not self.startup_metrics[wid].get("label"):
            self.startup_metrics[wid]["label"] = label
        self.startup_metrics[wid]["events"].append({"state": state, "ts": ts, "mono": mono})
        return web.json_response({"ok": True})

    async def local_startup_metrics(self, req):
        self.local_only(req)
        return web.json_response({"metrics": self.startup_metrics}, headers={"Cache-Control": "no-store"})

    async def local_startup_metrics_reset(self, req):
        self.local_only(req)
        self.startup_metrics = {}
        return web.json_response({"ok": True})

    def _notify_cfg(self):
        try:
            self.save_visual_snapshot()
        except Exception:
            pass
        try:
            loop = asyncio.get_running_loop()
            loop.create_task(self.broadcast({"t": "config_changed"}))
        except RuntimeError:
            pass

    def _update_bt_hud(self, bts, now=None):
        import re as _re
        t = time.monotonic() if now is None else float(now)
        cur = {}
        for x in (bts or []):
            nm = str(x.get("name") or "").strip()
            if not nm or str(x.get("bus") or "bt") != "bt":
                continue
            nk = _re.sub(r"[^a-z0-9]+", "", _re.sub(r"^logitech\s+", "", nm.lower())) or nm.lower()
            cur[nk] = {"name": nm, "pct": x.get("pct"), "idle": bool(x.get("idle", False))}
        if self._last_bt is None:
            self._last_bt = {
                nk: {**v, "missing": 0, "last_seen": t} for nk, v in cur.items()
            }
            return
        prev = self._last_bt
        nxt = {}
        for nk, v in cur.items():
            old = prev.get(nk)
            if old is None:
                if not v["idle"]:
                    pct = v["pct"]
                    self.notify(f"Bluetooth · {v['name']}" + (f" ({pct}%)" if pct is not None else ""))
                nxt[nk] = {**v, "missing": 0, "last_seen": t}
            else:
                nxt[nk] = {**v, "missing": 0, "last_seen": t if not v["idle"] else old["last_seen"]}
        for nk, old in prev.items():
            if nk in cur:
                continue
            miss = int(old.get("missing", 0)) + 1
            if miss >= 3:
                self.notify(f"Bluetooth desconectado · {old['name']}")
            else:
                nxt[nk] = {**old, "missing": miss}
        self._last_bt = nxt

    async def ticker(self):
        n = 0
        while True:
            n += 1
            cfg = self.store.config
            # Solo se trabaja para el móvil si está abierto y mirando algo que lo necesita:
            # música/volumen en «media», rendimiento en «media» y «pc». Con el móvil en otra
            # pestaña o en segundo plano no se mide ni se envía nada.
            views = [getattr(w, "_view", {}) for w in list(self.clients)]
            seen = {v.get("tab") for v in views if not v.get("hidden")}
            busy = bool(seen)
            phone_media = bool(seen & {"media", ""})
            phone_stats = bool(seen & {"media", "pc", ""})
            try:
                if phone_media or self.island_on:
                    m = await media.now_playing(cfg.get("media_filter", "any"), cfg.get("media_apps", ""))
                    self.state["media"] = m
                    self._media_polled_at = time.time()
                    if self.lyrics_on() and m and m.get("title"):
                        key = f"{m['title']}|{m.get('artist') or ''}"
                        if not self.lyrics or self.lyrics.get("key") != key:
                            self.lyrics = {"key": key, "loading": True}
                            self.loop.create_task(self._load_lyrics(m, key))
                        if not self.lyrics.get("loading"):
                            self.state["line"] = lyrics.line_at(self.lyrics, m.get("position", 0))
                    else:
                        self.state["line"] = ""
                    if n % 2 == 0 or not self.state["audio"]:
                        self.state["audio"] = await self._audio_state()
                    if cfg.get("obs_on", True) and n % 2 == 0:
                        try:
                            self.state["obs"] = await obs.poll(cfg.get("obs_url", ""), cfg.get("obs_pw", ""))
                        except Exception:
                            pass
                # el aviso de Bloq Mayús/Num/Despl va aparte del HUD y viene apagado:
                # es muy repetitivo y salta sin que el usuario lo pida
                locks = system.key_locks()
                if cfg.get("notify_locks", False):
                    if locks["caps"] != self._last_locks.get("caps"):
                        self.notify("Bloq Mayús activado" if locks["caps"] else "Bloq Mayús desactivado", quiet=True)
                    elif locks["num"] != self._last_locks.get("num"):
                        self.notify("Bloq Num activado" if locks["num"] else "Bloq Num desactivado", quiet=True)
                    elif locks["scroll"] != self._last_locks.get("scroll"):
                        self.notify("Bloq Despl activado" if locks["scroll"] else "Bloq Despl desactivado", quiet=True)
                self._last_locks = locks
                if n % 10 == 0:
                    await self._ensure_http_listening()
                if cfg.get("hud_bluetooth", True) and n % 10 == 0:
                    try:
                        bts = await asyncio.get_running_loop().run_in_executor(None, widgets_data.bluetooth_batteries)
                        self._update_bt_hud(bts)
                    except Exception:
                        pass
                now = time.time()
                due = [x for x in self.timers if x["at"] <= now]
                if due:
                    self.timers = [x for x in self.timers if x["at"] > now]
                    self.state["timers"] = self.timers
                    self._save_timers()
                    for x in due:
                        self.notify(f"⏰ {x['text']}")
                        await self.broadcast({"t": "alert", "text": x["text"]})
                    tsnd = cfg.get("timer_sound", "una_vez")
                    if tsnd == "hasta_responder":
                        self._ring_until = now + 45.0
                    if tsnd != "desactivado":
                        try:
                            import winsound
                            winsound.MessageBeep(0x40)
                            self._ring_last = now
                        except Exception:
                            pass
                if self._ring_until > now and (now - self._ring_last) >= 3.0:
                    if cfg.get("timer_sound") == "hasta_responder":
                        self._ring_last = now
                        try:
                            import winsound
                            winsound.MessageBeep(0x40)
                        except Exception:
                            pass
                    else:
                        self._ring_until = 0.0
                if cfg.get("shelf_screenshots") and n % 2 == 0:
                    try:
                        import shutil
                        pics = Path.home() / "Pictures" / "Screenshots"
                        if pics.is_dir():
                            for fp in pics.iterdir():
                                if fp.is_file() and fp.suffix.lower() in (".png", ".jpg", ".jpeg"):
                                    key = f"{fp.name}:{fp.stat().st_mtime_ns}"
                                    if key not in self._seen_shots:
                                        is_new = bool(self._seen_shots) and (now - fp.stat().st_mtime < 12)
                                        self._seen_shots.add(key)
                                        if len(self._seen_shots) > 1000:
                                            self._seen_shots = set(list(self._seen_shots)[-500:])
                                        if is_new:
                                            shutil.copy2(fp, _unique(self.store.shelf / _safe_name(fp.name)))
                                            self.notify(f"Captura en Estante: {fp.name}")
                                            await self.broadcast({"t": "files"})
                    except Exception:
                        pass
                if (busy or self.island_on) and n % 2 == 0:
                    want_gpu = phone_stats or bool(cfg.get("hud_strip_on")) or any(
                        r.get("mode") == "hud" for r in (cfg.get("app_rules") or []) if isinstance(r, dict)
                    ) or (now < self._stats_demand_until)
                    # los sensores solo a 1 Hz si alguien los está mirando (HUD, panel);
                    # si no, basta con refrescarlos de vez en cuando (batería incluida)
                    if want_gpu or n % 10 == 0:
                        self.state["stats"] = await asyncio.get_running_loop().run_in_executor(None, system.stats, want_gpu)
                if n % 10 == 1:
                    try:
                        self.state["conflicts"] = await asyncio.get_running_loop().run_in_executor(None, taskbar.detect_conflicts)
                    except Exception:
                        pass
                if n % 6 == 1:
                    try:
                        prev = self.state.get("update") or {}
                        st = await asyncio.to_thread(updater.check, cfg)
                        self.state["update"] = st
                        if st.get("available") and st.get("latest") != prev.get("latest")                                 and updater.should_notify(st):
                            ver = str(st.get("latest") or "").strip()
                            self.notify("Hay una nueva versión de Nega disponible" + (f": {ver}" if ver else ""))
                            await self.broadcast({"t": "state", **self.state, "clip": self._clip_head()})
                        if not st.get("available"):
                            self._auto_upd_at = None
                        await self._maybe_auto_update(st)
                    except Exception:
                        pass
                if busy:
                    # solo si algo cambió: antes se mandaba todo dos veces por segundo aunque fuera igual
                    if phone_media or phone_stats:
                        msg = {"t": "state", **self.state, "clip": self._clip_head()}
                    else:   # ratón, archivos, botones...: solo el aviso de portapapeles nuevo
                        msg = {"t": "state", "clip": self._clip_head()}
                    try:
                        sig = json.dumps(msg, sort_keys=True, default=str)
                    except Exception:
                        sig = None
                    if sig is None or sig != getattr(self, "_last_sent_state", None):
                        self._last_sent_state = sig
                        await self.broadcast(msg)
            except Exception:
                pass
            # con nadie conectado, despierta poco: casi 0 % de CPU en reposo
            fast = phone_media or phone_stats or self.lyrics_on() or bool((self.state.get("media") or {}).get("playing"))
            await asyncio.sleep(0.5 if fast else 2.5)

    async def _on_notif(self, it):
        self.unread[it["app"]] = self.unread.get(it["app"], 0) + 1
        await self.broadcast({"t": "notif", **it})

    async def fg_loop(self):
        """Vigilancia rápida (0.45 s) de ventana en primer plano, pantalla completa y Luz nocturna."""
        loop = asyncio.get_running_loop()
        while True:
            try:
                cfg = self.store.config
                mon_sel = str(cfg.get("island_monitor") or "primary")
                mon_pt = None
                if mon_sel.startswith("disp:") or mon_sel.startswith("display:"):
                    try:
                        idx = int(mon_sel.split(":", 1)[1])
                        disps = self._displays()
                        if 0 <= idx < len(disps):
                            dd = disps[idx]
                            mon_pt = (int(dd["x"] + dd["width"] // 2), int(dd["y"] + dd["height"] // 2))
                    except Exception:
                        mon_pt = None
                big, full, fg_exe = await loop.run_in_executor(None, taskbar.foreground_info, mon_pt)
                self.state["fgBig"] = big
                self.state["fgFull"] = full
                self.state["fgExe"] = fg_exe
                # Aviso inmediato: maximizar o restaurar una ventana no cambia la ventana de
                # delante, así que sin esto la isla y la barra esperaban al siguiente sondeo.
                _fgsig = (bool(big), bool(full), fg_exe)
                if _fgsig != getattr(self, "_fg_sig", None):
                    self._fg_sig = _fgsig
                    await self.broadcast({"t": "fg", "big": bool(big), "full": bool(full), "exe": fg_exe})
                if cfg.get("nightlight_warn", True) and fg_exe.lower() in (
                    "photoshop.exe", "lightroom.exe", "afterfx.exe", "premiere.exe",
                    "adobe premiere pro.exe", "resolve.exe", "blender.exe", "krita.exe", "gimp-2.10.exe"
                ) and system.nightlight_active():
                    self.state["nightlightWarn"] = fg_exe
                else:
                    self.state["nightlightWarn"] = ""
            except Exception:
                pass
            # 0,45 s solo si hay una ventana maximizada o a pantalla completa (la isla se aparta);
            # si no, media: cada vuelta enumera ventanas de todas las apps
            chill = not (self.state.get("fgBig") or self.state.get("fgFull")) and len(self.clients) == 0
            await asyncio.sleep(0.9 if chill else 0.45)

    async def notif_loop(self):
        n = 0
        running_agents = {}
        while True:
            top_before = self.notifs.items[0]["id"] if self.notifs.items else 0
            try:
                await self.notifs.poll()
            except Exception:
                pass
            # Si hay un aviso nuevo se queda escuchando rápido un rato, por si llegan más
            top_now = self.notifs.items[0]["id"] if self.notifs.items else 0
            if top_now and top_now != top_before:
                self._notif_hot_until = time.time() + 45
            n += 1
            if n == 1 or n % 3 == 0:
                cfg = self.store.config
                try:
                    acts = await asyncio.get_running_loop().run_in_executor(
                        None, activity.scan, cfg.get("export_dirs", "")
                    )
                    acts = [a for a in acts if (a["kind"] != "download" or cfg.get("live_downloads", True))
                            and (a["kind"] != "agent" or cfg.get("live_agents", True))]
                    if cfg.get("export_dirs"):
                        for fn in activity.pop_done_exports():
                            self.notify(f"Exportación lista: {fn}")
                    if cfg.get("agent_notify", True):
                        now_map = {a["id"]: a for a in acts if a["kind"] == "agent"}
                        for aid, prev in list(running_agents.items()):
                            cur = now_map.get(aid)
                            if not prev.get("done") and (not cur or cur.get("done")):
                                self.notify(f"{prev['app']} · {prev['title']} terminó")
                        running_agents = {aid: a for aid, a in now_map.items() if not a.get("done")}
                    self.state["activities"] = acts
                except Exception:
                    self.state["activities"] = []

            # Leer los avisos de Windows cuesta ~48 ms por vuelta: con el PC en uso va a 0,8 s
            # (los avisos salen al instante) y en cuanto pasas 90 s sin tocar nada baja a 2,5 s.
            hot = time.time() < getattr(self, "_notif_hot_until", 0)
            await asyncio.sleep(0.8 if (hot or system.idle_seconds() < 90) else 2.5)

    async def api_appicon(self, req):
        """Icono real de una app del PC (para la barra y para la app del móvil)."""
        from .paths import DATA_DIR
        self.require_perm(req, "control")
        path = str(req.query.get("p", "") or "").strip()
        if not path or path.startswith("\\\\") or ".." in Path(path).parts:
            raise web.HTTPNotFound()
        low_ext = Path(path).suffix.lower()
        if low_ext in (".png", ".ico", ".jpg"):
            try:
                rp = Path(path).resolve(strict=True)
                roots = [
                    os.environ.get("ProgramFiles", ""),
                    os.environ.get("ProgramFiles(x86)", ""),
                    os.environ.get("SystemRoot", ""),
                    os.path.join(os.environ.get("LOCALAPPDATA", ""), "Programs"),
                    str(DATA_DIR / "iconos-apps"),   # iconos que genera el menú de Inicio
                ]
                allowed = any(r and str(rp).lower().startswith(str(Path(r).resolve(strict=False)).lower() + "\\") for r in roots)
                if allowed and rp.is_file() and rp.stat().st_size <= 2 * 1024 * 1024:
                    data = await asyncio.to_thread(rp.read_bytes)
                    return web.Response(body=data, content_type="image/png", headers={"Cache-Control": "max-age=86400"})
            except Exception:
                pass
        data = await asyncio.get_running_loop().run_in_executor(None, taskbar.icon_png, path)
        if not data:
            raise web.HTTPNotFound()
        return web.Response(body=data, content_type="image/png", headers={"Cache-Control": "max-age=86400"})

    async def api_favicon(self, req):
        """Icono de la web de un acceso del Lanzador. Solo de las URLs que hay en el Lanzador
        (por número de espacio), nunca de una dirección que llegue en la petición."""
        self.require_perm(req, "control")
        try:
            idx = int(req.query.get("slot", "-1"))
        except ValueError:
            raise web.HTTPNotFound()
        slots = self.store.config.get("launcher_slots") or []
        url = (slots[idx].get("path") or "").strip() if 0 <= idx < len(slots) else ""
        if not url.lower().startswith(("http://", "https://")):
            raise web.HTTPNotFound()
        from . import favicon
        from .store import APPDATA
        data, kind = await favicon.get(url, APPDATA / "favicons")
        if not data:
            raise web.HTTPNotFound()
        return web.Response(body=data, content_type=kind, headers={
            "Cache-Control": "max-age=86400",
            "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'; sandbox",
            "X-Content-Type-Options": "nosniff",
        })

    async def api_notif_icon(self, req):
        self.guard(req)
        data = notif.icon(req.match_info["key"])
        if not data:
            raise web.HTTPNotFound()
        ctype = "image/png" if data[:4] == b"\x89PNG" else "image/jpeg"
        return web.Response(body=data, content_type=ctype, headers={"Cache-Control": "max-age=86400"})

    async def api_notifs(self, req):
        self.guard(req)
        if req.method == "DELETE":
            self.notifs.clear()
            return web.json_response({"ok": True})
        return web.json_response(self.notifs.items)

    async def _load_lyrics(self, m, key):
        res = await lyrics.fetch(m)
        if self.lyrics and self.lyrics.get("key") == key:
            self.lyrics = res or {"key": key, "synced": [], "plain": "", "none": True}
            await self.broadcast({"t": "lyrics"})

    def app(self):
        @web.middleware
        async def _no_cache_ui(req, handler):
            perf = getattr(self, "_perf", None)
            if perf is not None and not req.path.startswith("/api/local/perfstats") and not req.get("_perf_counted"):
                req["_perf_counted"] = True
                perf["http"] += 1
                k = req.method + " " + req.path
                perf["paths"][k] = perf["paths"].get(k, 0) + 1
            resp = await handler(req)
            resp.headers.setdefault("Content-Security-Policy", _LOCAL_CSP)
            resp.headers.setdefault("X-Content-Type-Options", "nosniff")
            resp.headers.setdefault("X-Frame-Options", "DENY")
            if req.path.startswith(("/island", "/dock", "/ajustes", "/panel", "/start", "/agent-ui")):
                resp.headers["Cache-Control"] = "no-store, no-cache, must-revalidate"
            elif req.path.startswith("/static/") and not req.path.endswith(".png"):
                resp.headers["Cache-Control"] = "no-cache"
            return resp

        app = web.Application(client_max_size=512 * 1024 * 1024, middlewares=[_no_cache_ui])
        r = app.router
        r.add_get("/", self.page_phone)
        r.add_get("/sw.js", self.page_sw)
        r.add_get("/app.webmanifest", self.page_manifest)
        r.add_static("/static/", WEB / "phone")
        r.add_get("/nega.mobileconfig", self.page_ca_profile)
        r.add_get("/nega-ca.crt", self.page_ca_cert)
        r.add_get("/android", self.page_android)
        r.add_get("/android/Nega-Android.apk", self.page_android_apk)
        r.add_get("/api/android/latest", self.api_android_latest)
        r.add_get("/panel", self.page_panel)
        r.add_get("/island", self.page_island)
        r.add_get("/dock", self.page_dock)
        r.add_get("/ajustes", self.page_ajustes)
        r.add_get("/agent-ui", self.page_agent)
        r.add_get("/api/local/agent_state", self.local_agent_state)
        r.add_post("/api/local/agent_cmd", self.local_agent_cmd)
        r.add_get("/api/local/wol", self.local_wol)
        r.add_post("/api/local/wol", self.local_wol)
        r.add_get("/api/wol", self.api_wol)
        r.add_post("/api/wol", self.api_wol)
        r.add_get("/start", self.page_start)
        r.add_get("/api/local/startapps", self.local_startapps)
        r.add_get("/api/local/avatar", self.local_avatar)
        r.add_static("/dock-static/", WEB / "dock")
        r.add_get("/api/local/dock", self.local_dock)
        r.add_get("/api/local/dock_edge", self.local_dock_edge)
        r.add_get("/api/local/fs_front", self.local_fs_front)
        r.add_get("/api/local/visual", self.local_visual)
        r.add_post("/api/local/startup_metric", self.local_startup_metric)
        r.add_get("/api/local/startup_metrics", self.local_startup_metrics)
        r.add_post("/api/local/startup_metrics_reset", self.local_startup_metrics_reset)
        r.add_get("/api/local/perfstats", self.local_perfstats)
        r.add_get("/api/local/audio_mixer", self.local_audio_mixer)
        r.add_get("/api/local/net", self.local_net)
        r.add_get("/api/local/diag", self.local_diag)
        r.add_get("/api/local/winthumb", self.local_winthumb)
        r.add_get("/api/local/thumbbtns", self.local_thumbbtns)
        r.add_get("/api/local/trayapps", self.local_trayapps)
        r.add_get("/api/local/trayicon", self.local_trayicon)
        r.add_post("/api/local/traytap", self.local_traytap)
        r.add_get("/api/local/levels", self.local_levels)
        r.add_get("/api/local/menustate", self.local_menustate)
        r.add_get("/api/local/widgets_data", self.local_widgets_data)
        r.add_get("/api/local/photo", self.local_photo)
        r.add_get("/api/local/clip_img/{id}", self.local_clip_img)
        r.add_get("/api/local/controls", self.local_controls)
        r.add_get("/api/local/obs", self.local_obs)
        r.add_get("/api/local/agents", self.local_agents)
        r.add_get("/api/local/media_apps", self.local_media_apps)
        r.add_get("/agent", self.api_agent_ingest)
        r.add_post("/agent", self.api_agent_ingest)
        r.add_get("/api/agent", self.api_agent_ingest)
        r.add_post("/api/agent", self.api_agent_ingest)
        r.add_get("/notify", self.api_notify_ingest)
        r.add_post("/notify", self.api_notify_ingest)
        r.add_get("/api/notify", self.api_notify_ingest)
        r.add_post("/api/notify", self.api_notify_ingest)
        r.add_get("/tile", self.api_tile_ingest)
        r.add_post("/tile", self.api_tile_ingest)
        r.add_get("/api/tile", self.api_tile_ingest)
        r.add_post("/api/tile", self.api_tile_ingest)
        r.add_get("/api/appicon", self.api_appicon)
        r.add_get("/api/favicon", self.api_favicon)
        r.add_get("/api/apps", self.api_apps)
        r.add_static("/island-static/", WEB / "island")
        r.add_static("/panel-static/", WEB / "panel")
        r.add_post("/api/pair", self.api_pair)
        r.add_get("/api/info", self.api_info)
        r.add_get("/ws", self.api_ws)
        r.add_get("/api/local/ws", self.local_ws)
        r.add_put("/api/macros", self.api_macros)
        r.add_post("/api/upload/{area}", self.api_upload)
        r.add_get("/api/files/{area}", self.api_list)
        r.add_get("/api/files/{area}/{name}", self.api_download)
        r.add_delete("/api/files/{area}/{name}", self.api_delete)
        r.add_get("/api/clip", self.api_clip)
        r.add_post("/api/clip", self.api_clip_post)
        r.add_get("/api/clip/{id}/{idx}", self.api_clip_file)
        r.add_get("/api/screen.jpg", self.api_screen)
        r.add_get("/api/screen/ws", self.api_screen_ws)
        r.add_get("/api/cam/status", self.api_cam_status)
        r.add_post("/api/cam/prepare", self.api_cam_prepare)
        r.add_get("/api/cam/ws", self.api_cam_ws)
        r.add_get("/api/cam.jpg", self.api_cam_preview)
        r.add_get("/api/art", self.api_art)
        r.add_get("/api/lyrics", self.api_lyrics)
        r.add_get("/api/notifs", self.api_notifs)
        r.add_delete("/api/notifs", self.api_notifs)
        r.add_get("/api/notif-icon/{key}", self.api_notif_icon)
        r.add_get("/api/local/state", self.local_state)
        r.add_post("/api/local/action", self.local_action)
        return app

    def bootstrap_app(self):
        """App HTTP sin sesión: únicamente el perfil de la CA y su guía."""
        @web.middleware
        async def _boot_headers(req, handler):
            resp = await handler(req)
            resp.headers.setdefault("X-Content-Type-Options", "nosniff")
            resp.headers.setdefault("X-Frame-Options", "DENY")
            resp.headers.setdefault("Referrer-Policy", "no-referrer")
            return resp
        app = web.Application(middlewares=[_boot_headers])
        r = app.router
        r.add_get("/", self.page_bootstrap)
        r.add_get("/nega.mobileconfig", self.page_ca_profile)
        r.add_get("/nega-ca.crt", self.page_ca_cert)
        r.add_get("/ca-fingerprint", self.page_ca_fingerprint)
        r.add_get("/android", self.page_android)
        r.add_get("/android/Nega-Android.apk", self.page_android_apk)
        r.add_static("/static/", WEB / "phone")
        return app

    def lan_app(self):
        """App acotada al móvil (HTTPS/WSS): sin rutas locales ni estáticos de escritorio."""
        @web.middleware
        async def _lan_sec_middleware(req, handler):
            req["is_lan_site"] = True
            resp = await handler(req)
            resp.headers.setdefault("Content-Security-Policy", _LAN_CSP)
            resp.headers.setdefault("X-Content-Type-Options", "nosniff")
            resp.headers.setdefault("X-Frame-Options", "DENY")
            if req.secure:
                resp.headers.setdefault("Strict-Transport-Security", "max-age=86400")
            if req.path.startswith("/static/") and not req.path.endswith(".png"):
                # la app del móvil: que compruebe siempre si hay versión nueva (con ETag apenas cuesta);
                # si no, el navegador podía quedarse días con un app.js/style.css viejo tras actualizar
                resp.headers["Cache-Control"] = "no-cache"
            return resp

        app = web.Application(client_max_size=512 * 1024 * 1024, middlewares=[_lan_sec_middleware])
        r = app.router
        r.add_get("/", self.page_phone)
        r.add_get("/sw.js", self.page_sw)
        r.add_get("/app.webmanifest", self.page_manifest)
        r.add_static("/static/", WEB / "phone")
        r.add_get("/nega.mobileconfig", self.page_ca_profile)
        r.add_get("/nega-ca.crt", self.page_ca_cert)
        r.add_get("/android", self.page_android)
        r.add_get("/android/Nega-Android.apk", self.page_android_apk)
        r.add_get("/api/android/latest", self.api_android_latest)
        r.add_post("/api/pair", self.api_pair)
        r.add_get("/api/info", self.api_info)
        r.add_get("/ws", self.api_ws)
        r.add_get("/api/wol", self.api_wol)
        r.add_post("/api/wol", self.api_wol)
        r.add_get("/api/appicon", self.api_appicon)
        r.add_get("/api/apps", self.api_apps)
        r.add_put("/api/macros", self.api_macros)
        r.add_post("/api/upload/{area}", self.api_upload)
        r.add_get("/api/files/{area}", self.api_list)
        r.add_get("/api/files/{area}/{name}", self.api_download)
        r.add_delete("/api/files/{area}/{name}", self.api_delete)
        r.add_get("/api/clip", self.api_clip)
        r.add_post("/api/clip", self.api_clip_post)
        r.add_get("/api/clip/{id}/{idx}", self.api_clip_file)
        r.add_get("/api/screen.jpg", self.api_screen)
        r.add_get("/api/screen/ws", self.api_screen_ws)
        r.add_get("/api/art", self.api_art)
        r.add_get("/api/lyrics", self.api_lyrics)
        r.add_get("/api/notifs", self.api_notifs)
        r.add_delete("/api/notifs", self.api_notifs)
        r.add_get("/api/notif-icon/{key}", self.api_notif_icon)
        r.add_get("/api/cam/status", self.api_cam_status)
        r.add_post("/api/cam/prepare", self.api_cam_prepare)
        r.add_get("/api/cam/ws", self.api_cam_ws)
        return app

    async def stop_lan_listeners(self):
        """Cierra clientes y listeners del móvil sin tocar la preferencia del usuario."""
        for ws in list(self.clients):
            try:
                await ws.close()
            except Exception:
                pass
        self.clients.clear()
        for attr in ("_lan_site", "_cam_site", "_boot_site"):
            site = getattr(self, attr, None)
            try:
                if site is not None:
                    await site.stop()
            except Exception:
                pass
            setattr(self, attr, None)
        for attr in ("_lan_runner", "_cam_runner", "_boot_runner"):
            runner = getattr(self, attr, None)
            try:
                if runner is not None:
                    await runner.cleanup()
            except Exception:
                pass
            setattr(self, attr, None)
        self._lan_retry_task = None
        self._bootstrap_ready = False
        self.lan_error = ""

    async def set_lan(self, on: bool):
        on = bool(on)
        self.store.config["lan_enabled"] = on
        self.store.config["lan_user_off"] = not on
        self.store.config["lan_default_migrated"] = True
        self.store.save_config()
        if not on:
            await self.stop_lan_listeners()
            self.notify("Acceso móvil LAN desactivado")
            self._notify_cfg()
            return {"ok": True, "lanEnabled": False}
        try:
            await self._ensure_lan_listening()
            await self._start_cam_site()
            await self._start_bootstrap_site()
            self.lan_error = ""
            self.notify("Acceso móvil LAN HTTPS activado")
            self._notify_cfg()
            return {"ok": True, "lanEnabled": True, "lanPort": self.lan_port}
        except Exception as e:
            # Un puerto ocupado o un fallo de TLS no debe apagar la opción para siempre.
            # Se conserva encendida y se reintenta en segundo plano.
            self.lan_error = str(e)[:200]
            print(f"no se pudo abrir el acceso móvil: {e}", file=sys.stderr)
            self._notify_cfg()
            if self.loop and (self._lan_retry_task is None or self._lan_retry_task.done()):
                self._lan_retry_task = self.loop.create_task(self._lan_startup())
            return {"ok": False, "lanEnabled": True, "error": self.lan_error, "retry": True}

    async def _lan_startup(self):
        """Abre el acceso del móvil al arrancar. Tras un reinicio o una actualización el Nega anterior
        puede tener el puerto ocupado unos segundos: se reintenta, y si aun así falla NO se apaga la
        opción (antes se guardaba desactivada y el móvil dejaba de conectar para siempre)."""
        last = None
        for _ in range(15):
            if not self.store.config.get("lan_enabled", False):
                self._lan_retry_task = None
                return
            try:
                await self._ensure_lan_listening()
                await self._start_cam_site()
                await self._start_bootstrap_site()
                self.lan_error = ""
                self._notify_cfg()
                self._lan_retry_task = None
                return
            except Exception as e:
                last = e
                self.lan_error = str(e)[:200]
                await asyncio.sleep(2.0)
        print(f"no se pudo abrir el acceso del móvil al arrancar: {last}", file=sys.stderr)
        self._lan_retry_task = None

    async def _ensure_lan_listening(self):
        if not self.store.config.get("lan_enabled", False):
            return
        site = getattr(self, "_lan_site", None)
        srv_obj = getattr(site, "_server", None) if site else None
        socks = getattr(srv_obj, "sockets", None) if srv_obj else None
        if site is not None and srv_obj is not None and socks and getattr(srv_obj, "is_serving", lambda: True)():
            return
        runner = getattr(self, "_lan_runner", None)
        if runner is None:
            runner = web.AppRunner(self.lan_app(), access_log=None)
            await runner.setup()
            self._lan_runner = runner
        self.ips = system.local_ips()
        ssl_ctx = await asyncio.get_running_loop().run_in_executor(
            None, tls.ensure_lan_ssl_context, self.ips, _store_mod.APPDATA / "certs",
        )
        lan_site = web.TCPSite(runner, "0.0.0.0", self.lan_port, ssl_context=ssl_ctx)
        await lan_site.start()
        self._lan_site = lan_site

    async def _heartbeat_loop(self):
        """Latido del bucle principal: si deja de latir (cuelgue), la barra de Windows vuelve."""
        while True:
            taskbar.heartbeat()
            await asyncio.sleep(2.0)

    def _init_updater_bg(self):
        try:
            self.state["update"] = updater.init(self.store.config)
        except Exception:
            pass

    async def _maybe_auto_update(self, st):
        """Con auto_update activo, aplica el cambio solo tras avisar unos segundos."""
        if not st.get("available") or not st.get("auto") or self._auto_upd_running:
            return
        delay = max(15, int(st.get("autoDelay") or 60))
        if self._auto_upd_at is None:
            self._auto_upd_at = time.time() + delay
            self.notify(f"Nega instalará la versión {st.get('latest') or 'nueva'} en {delay} s (tus ajustes no se tocan)")
            return
        if time.time() < self._auto_upd_at:
            return
        self._auto_upd_running = True
        self.notify("Aplicando la actualización de Nega…")
        res = await asyncio.to_thread(updater.apply, self.port, self.store.config, True)
        if res.get("ok"):
            self.quit_requested = True
            if self.on_quit and self.loop:
                self.loop.call_later(0.4, self.on_quit)
        else:
            self._auto_upd_running = False
            self._auto_upd_at = time.time() + 1800
            self.notify(f"No se pudo actualizar: {res.get('error') or 'error'}")

    async def _ensure_http_listening(self):
        try:
            site = getattr(self, "_site", None)
            srv_obj = getattr(site, "_server", None) if site else None
            socks = getattr(srv_obj, "sockets", None) if srv_obj else None
            if site is not None and srv_obj is not None and socks and getattr(srv_obj, "is_serving", lambda: True)():
                if self.store.config.get("lan_enabled", False):
                    await self._ensure_lan_listening()
                return
            runner = getattr(self, "_runner", None)
            if runner is None:
                runner = web.AppRunner(self.app(), access_log=None)
                await runner.setup()
                self._runner = runner
            try:
                if site is not None:
                    await site.stop()
            except Exception:
                pass
            new_site = web.TCPSite(runner, "127.0.0.1", self.port)
            await new_site.start()
            self._site = new_site
            if self.store.config.get("lan_enabled", False):
                await self._ensure_lan_listening()
        except Exception:
            pass

    async def _start_bootstrap_site(self):
        """Listener HTTP mínimo para instalar el perfil antes de entrar por HTTPS.
        Si falla (puerto ocupado, firewall), no debe tumbar el acceso HTTPS."""
        if not self.store.config.get("lan_enabled", False):
            return
        site = self._boot_site
        srv_obj = getattr(site, "_server", None) if site else None
        if site is not None and srv_obj is not None and getattr(srv_obj, "is_serving", lambda: True)():
            self._bootstrap_ready = True
            return
        try:
            runner = self._boot_runner
            if runner is None:
                runner = web.AppRunner(self.bootstrap_app(), access_log=None)
                await runner.setup()
                self._boot_runner = runner
            try:
                if site is not None:
                    await site.stop()
            except Exception:
                pass
            new_site = web.TCPSite(runner, "0.0.0.0", self.bootstrap_port)
            await new_site.start()
            self._boot_site = new_site
            self._bootstrap_ready = True
        except Exception as e:
            self._boot_site = None
            self._bootstrap_ready = False
            print(f"no se pudo abrir la guía HTTP del certificado: {e}", file=sys.stderr)

    async def _start_cam_site(self):
        """Listener HTTPS extra (puerto+1) con la app del móvil: origen seguro para la cámara."""
        if not self.store.config.get("lan_enabled", False):
            return
        site = self._cam_site
        srv_obj = getattr(site, "_server", None) if site else None
        if site is not None and srv_obj is not None and getattr(srv_obj, "is_serving", lambda: True)():
            return
        try:
            ctx = await asyncio.get_running_loop().run_in_executor(None, localtls.context)
            if not ctx:
                return
            runner = getattr(self, "_cam_runner", None)
            if runner is None:
                runner = web.AppRunner(self.lan_app(), access_log=None)
                await runner.setup()
                self._cam_runner = runner
            try:
                if site is not None:
                    await site.stop()
            except Exception:
                pass
            new_site = web.TCPSite(runner, "0.0.0.0", self.cam_port, ssl_context=ctx)
            await new_site.start()
            self._cam_site = new_site
        except Exception:
            self._cam_site = None

    async def start(self):
        self.loop = asyncio.get_running_loop()
        def _on_loop_err(_loop, ctx):
            try:
                from .paths import DATA_DIR as _DATA_DIR
                lp = _DATA_DIR / "server.log"
                lp.parent.mkdir(parents=True, exist_ok=True)
                msg = ctx.get("message") or ""
                exc = ctx.get("exception")
                prev = lp.read_text(encoding="utf-8", errors="ignore").splitlines()[-80:] if lp.exists() else []
                prev.append(f"{time.strftime('%H:%M:%S')} {msg} {exc!r}")
                lp.write_text("\n".join(prev) + "\n", encoding="utf-8")
            except Exception:
                pass
        self.loop.set_exception_handler(_on_loop_err)
        runner = web.AppRunner(self.app(), access_log=None)
        await runner.setup()
        site = web.TCPSite(runner, "127.0.0.1", self.port)
        await site.start()
        self._runner = runner
        self._site = site
        if self.store.config.get("lan_enabled", False):
            self.loop.create_task(self._lan_startup())
        try:
            wol.warm()   # dato de red listo antes de que se abra el QR o conecte el móvil
        except Exception:
            pass
        # Menú Inicio / buscador de Windows abierto o cerrado: la barra lo sabe al momento.
        loop_ = self.loop
        taskbar.on_shell_change(lambda v: loop_.call_soon_threadsafe(
            lambda: loop_.create_task(self.broadcast({"t": "shell", "open": bool(v)}))))
        # Cambio de ventana delante: la barra apartada por un juego vuelve a mirar si debe salir.
        taskbar.on_foreground_change(lambda: loop_.call_soon_threadsafe(
            lambda: loop_.create_task(self.broadcast({"t": "fg"}))))
        self.loop.create_task(self.ticker())
        self.loop.create_task(self._heartbeat_loop())
        self.loop.create_task(self.notif_loop())
        self.loop.create_task(self.fg_loop())
        self.loop.call_later(6.0, lambda: self.loop.run_in_executor(None, self._init_updater_bg))
        self.loop.call_later(10.0, lambda: self.loop.run_in_executor(None, startmenu.apps))

    def call(self, coro):
        """Ejecuta una corrutina en el bucle del servidor desde otro hilo (la isla)."""
        if self.loop:
            return asyncio.run_coroutine_threadsafe(coro, self.loop)

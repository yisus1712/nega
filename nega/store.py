"""Configuración, móviles vinculados y carpetas."""
import hashlib
import hmac
import json
import os
import secrets
import threading
import time
from pathlib import Path

from .paths import DATA_DIR, ROOT

APPDATA = DATA_DIR
CONFIG_FILE = APPDATA / "config.json"
DEVICES_FILE = APPDATA / "devices.json"
BASE = DATA_DIR

# Presets seguros: el móvil puede pedir estos destinos, nunca rutas ni URLs arbitrarias.
SAFE_MACRO_PRESETS = {
    "explorer": "explorer.exe",
    "notepad": "notepad.exe",
    "calc": "calc.exe",
    "browser": "https://www.google.com",
}

DEFAULT_MACROS = [
    # grupo, etiqueta, icono, acciones
    {"group": "slides", "label": "Empezar", "icon": "▶", "actions": [{"keys": "f5"}]},
    {"group": "slides", "label": "Anterior", "icon": "◀", "actions": [{"keys": "left"}]},
    {"group": "slides", "label": "Siguiente", "icon": "▶▶", "actions": [{"keys": "right"}]},
    {"group": "slides", "label": "Pantalla negra", "icon": "■", "actions": [{"keys": "b"}]},
    {"group": "slides", "label": "Terminar", "icon": "✕", "actions": [{"keys": "esc"}]},
    {"group": "movies", "label": "Play/pausa", "icon": "⏯", "actions": [{"keys": "space"}]},
    {"group": "movies", "label": "-10 s", "icon": "⏪", "actions": [{"keys": "left"}]},
    {"group": "movies", "label": "+10 s", "icon": "⏩", "actions": [{"keys": "right"}]},
    {"group": "movies", "label": "Pantalla completa", "icon": "⛶", "actions": [{"keys": "f"}]},
    {"group": "movies", "label": "Silencio", "icon": "🔇", "actions": [{"keys": "m"}]},
    {"group": "games", "label": "Game Bar", "icon": "🎮", "actions": [{"keys": "win+g"}]},
    {"group": "games", "label": "Captura", "icon": "📷", "actions": [{"keys": "win+alt+prtsc"}]},
    {"group": "games", "label": "Guardar clip", "icon": "🎞", "actions": [{"keys": "win+alt+g"}]},
    {"group": "games", "label": "Grabar", "icon": "⏺", "actions": [{"keys": "win+alt+r"}]},
    {"group": "games", "label": "Cambiar ventana", "icon": "⇄", "actions": [{"keys": "alt+tab"}]},
    {"group": "work", "label": "Escritorio", "icon": "🖥", "actions": [{"keys": "win+d"}]},
    {"group": "work", "label": "Copiar", "icon": "⧉", "actions": [{"keys": "ctrl+c"}]},
    {"group": "work", "label": "Pegar", "icon": "📋", "actions": [{"keys": "ctrl+v"}]},
    {"group": "work", "label": "Deshacer", "icon": "↶", "actions": [{"keys": "ctrl+z"}]},
    {"group": "work", "label": "Administrador de tareas", "icon": "📊", "actions": [{"keys": "ctrl+shift+esc"}]},
    {"group": "work", "label": "Cerrar ventana", "icon": "✖", "actions": [{"keys": "alt+f4"}]},
    {"group": "apps", "label": "Explorador", "icon": "📁", "actions": [{"preset": "explorer"}]},
    {"group": "apps", "label": "Navegador", "icon": "🌐", "actions": [{"preset": "browser"}]},
    {"group": "apps", "label": "Bloc de notas", "icon": "📝", "actions": [{"preset": "notepad"}]},
    {"group": "apps", "label": "Calculadora", "icon": "🧮", "actions": [{"preset": "calc"}]},
]

DEFAULTS = {
    "port": 8765,
    # seguridad móvil: la LAN va apagada hasta que el usuario la active a mano
    "lan_enabled": False,
    "lan_port": 8766,
    "remote_clip_enabled": False,
    "token_ttl_days": 0,  # 0 = el móvil vinculado no caduca
    "auto_update": False,         # instalar sola las releases (por defecto se pregunta)
    "update_channel": "stable",   # "stable" o "beta" (incluye prereleases)
    "auto_update_delay": 60,      # segundos de aviso antes de aplicar
    "update_repo": "yisus1712/nega",   # "usuario/repo"; vacío = se lee del remoto git
    "island": True,
    "island_pos": "centro",
    "lyrics": True,
    "theme": "negro",
    "mode": "muesca",
    "shape_idle": "flotante",
    "shape_windowed": "flotante",
    "shape_max": "slim",
    "slim_width": 99,
    "shape_open": "muesca",
    "weather_city": None,
    "cities": [{"name": "Nueva York", "tz": "America/New_York"}, {"name": "Tokio", "tz": "Asia/Tokyo"}],
    "hotkeys": {
        "mic": "ctrl+alt+shift+m",
        "play": "ctrl+alt+shift+p",
        "island": "ctrl+alt+shift+i",
        "audio_next": "",
        "open_island": "",
        "timer_toggle": "",
        "obs_rec": "",
        "obs_stream": "",
        "power_cycle": "",
        "color_pick": "",
        "screenshot_shelf": "",
        "new_reminder": "",
        "launcher_1": "",
        "launcher_2": "",
        "launcher_3": "",
        "launcher_4": "",
        "launcher_5": "",
        "launcher_6": "",
    },
    "received_dir": str(BASE / "Recibidos"),
    "shelf_dir": str(BASE / "Estante"),
    "macros": DEFAULT_MACROS,
    "open_tab_mode": "last",
    "island_cpu": False,
    "text_size": "normal",
    "high_contrast": False,
    "reduce_motion": False,
    "hide_until_hover": False,
    "open_delay": 110,
    "anim_speed": "normal",
    "idle_show": "time",
    "island_scale": 90,
    "island_open_scale": 95,
    "corner_scale": 100,
    "hud_volume": True,
    "hide_in_capture": False,
    "notif_duration": 6,
    "agent_notify": True,
    "notify_locks": True,
    "dock": True,
    "dock_style": "muesca",
    "dock_magnify": True,
    "dock_magnify_scale": 114,
    "dock_wave_all": True,
    "dock_wave_height": 6,
    "dock_wave_radius": 148,
    "dock_size": 100,
    "dock_opacity": None,
    "dock_autohide": True,
    "dock_autohide_mode": "full",
    "dock_all_screens": True,
    "dock_previews": True,
    "dock_media": True,
    "dock_media_style": "portada",
    "font": "nunito",
    "dock_badges": True,
    "accent": "#eef3f8",
    "liquid_glass": True,
    "glass_mouse_glow": True,
    "glass_intensity": 22,
    "glass_opacity": 92,
    "glass_color": "#ffffff",
    "idle_align": "centro",
    "music_tint": True,
    "focus_min": 25,
    "break_min": 5,
    "visualizer": "barras",
    "progress_style": "pixeles",
    "closed_title": True,
    "side_margin": 14,
    "top_gap": 6,
    "slim_when_max": True,
    "side_height_pct": 50,
    "island_monitor": "primary",
    "invert_scroll": False,
    "hud_battery": True,
    "hud_bluetooth": True,
    "battery_time": True,
    "hud_cpu": False,
    "hud_ram": False,
    "hud_net": False,
    "dock_tray_all": True,
    "tray_hidden": [],
    "notif_exact_time": False,
    "clip_layout": "tarjetas",
    "clip_limit": 30,
    "clip_persist": False,
    "clip_hours": 0,
    "clip_snippets": [
        {"id": "s1", "title": "Saludo", "text": "Hola, ¿cómo estás?"},
        {"id": "s2", "title": "Atentamente", "text": "Un saludo,\n"},
    ],
    "media_filter": "any",
    "media_apps": "",
    "hud_caps_num": True,
    "dock_pos": "abajo",
    "apps_per_screen": False,
    "win_num_keys": False,
    "hide_taskbar_only": False,
    "taskbar_trace": False,
    "hide_taskbar_side": False,
    "widgets_active": ["today", "stats", "weather", "batteries"],
    "todos": [],
    "photos_dir": "",
    "countdown_title": "",
    "countdown_date": "",
    "fx_cfg": "USD: EUR, GBP",
    "watch_urls": "",
    "ping_host": "1.1.1.1",
    "obs_on": True,
    # cámara del móvil como webcam del PC
    "cam_mirror": False,
    "cam_fps": 30,
    "cam_out": "auto",
    "cam_autostart": True,
    "obs_url": "",
    "obs_pw": "",
    "hide_in_fullscreen": True,
    "hud_strip_on": False,
    "hud_gpu": True,
    "hud_up": False,
    "hud_clock": False,
    "hud_bars": False,
    "hud_bg": True,
    "app_rules": [],
    "custom_agents": [],
    "export_dirs": "",
    "nightlight_warn": True,
    "shelf_media_info": True,
    "shelf_screenshots": False,
    "api_notify_on": True,
    "anim_idle": False,
    "dock_below": False,
    "hud_brightness": True,
    "hud_font_size": "normal",
    "hud_bg_style": "oscuro",
    "launcher_slots": [{"label": "", "path": ""} for _ in range(6)],
    "temp_unit": "C",
    "weather_style": "minimo",
    "timer_sound": "una_vez",
    "net_unit": "MB/s",
    "call_timer": True,
    "mic_hud": True,
    "wol_mac": "",
    "wol_broadcast": "",
    "alexa_webhook_url": "",
    "notch_ai_provider": "gemini",
    "notch_ai_key": "",
    "notch_ai_model": "",
    "notch_ai_url": "",
    "timers": [],
    "taskbar_hidden_by_nega": True,
    "taskbar_autohide_before": None,
}

_lock = threading.Lock()


def _read(path, default):
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except Exception:
        return default


def _write(path, data):
    APPDATA.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, path)


class Store:
    def __init__(self):
        self.config = {**DEFAULTS, **_read(CONFIG_FILE, {})}
        if not self.config.get("dock_autohide_migrated_max"):
            if self.config.get("dock_autohide_mode") == "always":
                self.config["dock_autohide_mode"] = "max"
                self.config["dock_autohide"] = True
            self.config["dock_autohide_migrated_max"] = True
        if not self.config.get("dock_max_migrated_full"):
            # "max" ocultaba el Dock al maximizar; el nuevo defecto es reservar su hueco
            # ("full"). Quien prefiera el comportamiento anterior elige "max" en Ajustes.
            if self.config.get("dock_autohide_mode") == "max":
                self.config["dock_autohide_mode"] = "full"
            self.config["dock_max_migrated_full"] = True
        if not self.config.get("update_manual_migrated"):
            # El "true" antiguo era un valor por defecto que nunca se mostró al usuario:
            # desde 1.3 las releases se instalan cuando el usuario lo pide.
            self.config["auto_update"] = False
            self.config["update_manual_migrated"] = True
        for m in self.config["macros"]:
            m.setdefault("id", secrets.token_hex(4))
        self.devices = _read(DEVICES_FILE, {})
        if not self.config.get("devices_no_expiry_migrated"):
            # Antes los móviles caducaban a los 7 días sin que nadie lo hubiera elegido:
            # ahora no caducan (se pueden quitar a mano en Ajustes → Móvil).
            if int(self.config.get("token_ttl_days", 0) or 0) == 7:
                self.config["token_ttl_days"] = 0
            if not int(self.config.get("token_ttl_days", 0) or 0):
                for d in self.devices.values():
                    d.pop("expires", None)
                _write(DEVICES_FILE, dict(self.devices))
            self.config["devices_no_expiry_migrated"] = True
        self.received = Path(self.config["received_dir"])
        self.shelf = Path(self.config["shelf_dir"])
        self.received.mkdir(parents=True, exist_ok=True)
        self.shelf.mkdir(parents=True, exist_ok=True)
        self.save_config()

    def save_config(self):
        with _lock:
            _write(CONFIG_FILE, json.loads(json.dumps(self.config, ensure_ascii=False)))

    def reset_defaults(self):
        prev_hidden = bool(self.config.get("taskbar_hidden_by_nega", False))
        prev_autohide = self.config.get("taskbar_autohide_before")
        fresh = json.loads(json.dumps(DEFAULTS, ensure_ascii=False))
        fresh["received_dir"] = str(APPDATA / "Recibidos")
        fresh["shelf_dir"] = str(APPDATA / "Estante")
        fresh["dock_autohide_migrated_max"] = True
        fresh["dock_max_migrated_full"] = True
        fresh["update_manual_migrated"] = True
        fresh["devices_no_expiry_migrated"] = True
        fresh["taskbar_hidden_by_nega"] = prev_hidden
        fresh["taskbar_autohide_before"] = prev_autohide
        for m in fresh["macros"]:
            m["id"] = secrets.token_hex(4)
        self.config = fresh
        self.received = Path(fresh["received_dir"])
        self.shelf = Path(fresh["shelf_dir"])
        self.received.mkdir(parents=True, exist_ok=True)
        self.shelf.mkdir(parents=True, exist_ok=True)
        self.save_config()

    def save_devices(self):
        with _lock:
            _write(DEVICES_FILE, dict(self.devices))

    @staticmethod
    def _hash_token(token: str) -> str:
        return "sha256:" + hashlib.sha256(str(token).encode("utf-8")).hexdigest()

    @staticmethod
    def _default_perms(overrides: dict | None = None) -> dict:
        """Permisos mínimos: ver y controlar sí; portapapeles, macros y energía no."""
        base = {
            "control": True,
            "screen": True,
            "files": True,
            "clipboard": False,
            "macros_edit": False,
            "power": False,
        }
        if isinstance(overrides, dict):
            for k in list(base):
                if k in overrides:
                    base[k] = bool(overrides[k])
        return base

    # Al vincular, el móvil puede todo (portapapeles, energía y editar botones incluidos):
    # quien vincula es el dueño del PC con el código que solo se ve en su pantalla.
    NEW_DEVICE_PERMS = {"control": True, "screen": True, "files": True,
                        "clipboard": True, "macros_edit": True, "power": True}

    def add_device(self, name, perms=None, ttl_days=None):
        token = secrets.token_urlsafe(32)
        now = time.time()
        days = int(ttl_days if ttl_days is not None else (self.config.get("token_ttl_days", 0) or 0))
        days = max(0, min(30, days))
        clean = (str(name or "").strip()[:40] or "Móvil")
        entry = {
            "id": secrets.token_hex(4),
            "name": clean,
            "added": now,
            "last": now,
            "perms": self._default_perms({**self.NEW_DEVICE_PERMS, **(perms or {})}),
        }
        if days:
            entry["expires"] = now + days * 86400
        key = self._hash_token(token)
        with _lock:
            # Volver a vincular el mismo móvil sustituye al anterior en vez de apilarlos
            self.devices = {k: d for k, d in self.devices.items() if d.get("name") != clean}
            self.devices[key] = entry
            _write(DEVICES_FILE, dict(self.devices))
        return token

    def check(self, token):
        if not token or not isinstance(token, str):
            return None
        hashed = self._hash_token(token)
        now = time.time()
        with _lock:
            matched_key = None
            d = None
            for k, val in list(self.devices.items()):
                if k.startswith("sha256:"):
                    if hmac.compare_digest(k, hashed):
                        matched_key, d = k, val
                        break
                elif hmac.compare_digest(k, token):
                    # Token heredado en claro: se migra a hash sin pedir nada al usuario
                    matched_key, d = hashed, val
                    del self.devices[k]
                    self.devices[hashed] = d
                    _write(DEVICES_FILE, dict(self.devices))
                    break
            if not d:
                return None
            exp = d.get("expires")
            if exp and now > float(exp):
                self.devices.pop(matched_key, None)
                _write(DEVICES_FILE, dict(self.devices))
                return None
            dirty = False
            if "perms" not in d or not isinstance(d["perms"], dict):
                d["perms"] = self._default_perms()
                dirty = True
            if now - d.get("last", 0) > 60:
                d["last"] = now
                dirty = True
            if dirty:
                _write(DEVICES_FILE, dict(self.devices))
            out = dict(d)
            out["perms"] = self._default_perms(d.get("perms"))
            return out

    def set_device_perm(self, dev_id, perm, val):
        if perm not in ("control", "screen", "files", "clipboard", "macros_edit", "power"):
            return False
        with _lock:
            for d in self.devices.values():
                if d.get("id") == dev_id:
                    perms = self._default_perms(d.get("perms"))
                    perms[perm] = bool(val)
                    d["perms"] = perms
                    _write(DEVICES_FILE, dict(self.devices))
                    return True
        return False

    def revoke(self, dev_id):
        with _lock:
            self.devices = {t: d for t, d in self.devices.items() if d["id"] != dev_id}
            _write(DEVICES_FILE, dict(self.devices))

    def set_macros(self, macros, allow_local_only=False):
        if not isinstance(macros, list):
            raise ValueError("Formato de macros inválido")
        allowed_keys = ("keys", "text", "wait", "preset") + (("open", "url") if allow_local_only else ())
        clean = []
        for m in macros[:200]:
            if not isinstance(m, dict):
                continue
            acts = []
            for a in (m.get("actions") or [])[:20]:
                if not isinstance(a, dict):
                    continue
                if not allow_local_only and ("open" in a or "url" in a):
                    raise ValueError("Las macros remotas no pueden abrir ejecutables ni URLs arbitrarias")
                k = next((k for k in allowed_keys if k in a), None)
                if not k:
                    continue
                v = a[k]
                if k == "preset":
                    if str(v) not in SAFE_MACRO_PRESETS:
                        raise ValueError(f"Preset no permitido: {v}")
                    acts.append({"preset": str(v)})
                elif k == "wait":
                    acts.append({"wait": max(0, min(10000, int(v)))})
                elif k in ("keys", "text", "open", "url"):
                    acts.append({k: str(v)[:1000]})
            clean.append({"id": str(m.get("id") or secrets.token_hex(4))[:12],
                          "group": str(m.get("group") or "custom")[:20],
                          "label": str(m.get("label") or "Botón")[:40],
                          "icon": str(m.get("icon") or "★")[:4],
                          "actions": acts})
        with _lock:
            self.config["macros"] = clean
            _write(CONFIG_FILE, json.loads(json.dumps(self.config, ensure_ascii=False)))

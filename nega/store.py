"""Configuración, móviles vinculados y carpetas."""
import hashlib
import hmac
import json
import os
import secrets
import shutil
import sys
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
    # El acceso móvil nace activo: es la función principal y el cierre ya no la apaga.
    # Si el usuario la apaga a mano, lan_user_off lo recuerda y no se vuelve a activar.
    "lan_enabled": True,
    "lan_user_off": False,
    "lan_default_migrated": False,
    "lan_port": 8766,
    "remote_clip_enabled": False,
    "token_ttl_days": 0,  # 0 = el móvil vinculado no caduca
    "pairing_forever_migrated": True,
    "autostart_enabled": True,
    "autostart_migrated": False,
    # 1.3.5: el arranque pasa de la tarea programada ({run} oculta) a la clave Run, que sí
    # aparece en el Administrador de tareas > Inicio > Aplicaciones de arranque.
    "autostart_runkey_migrated": False,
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
    "open_delay": 120,
    "anim_speed": "normal",
    "idle_show": "time",
    "island_scale": 90,
    "island_open_scale": 95,
    "corner_scale": 100,
    "hide_in_capture": False,
    "notif_duration": 6,
    "notif_style": "limpia",
    "notif_muted": {},
    "agent_notify": True,
    "notify_locks": False,
    "dock": True,
    "dock_style": "muesca",
    "dock_rust": True,
    "island_rust": True,
    "dock_order": [],
    "dock_magnify": True,
    "dock_magnify_scale": 114,
    "dock_wave_all": True,
    "dock_wave_height": 6,
    "dock_wave_radius": 148,
    "dock_size": 100,
    "dock_opacity": 69,
    "dock_autohide": True,
    "dock_autohide_mode": "max",
    "dock_all_screens": True,
    "dock_previews": True,
    "dock_media": True,
    "dock_media_style": "portada",
    "font": "instrument",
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
    "game_lyrics": False,  # la canción y su letra encima de los juegos sin bordes
    "hud_strip_on": False,
    "hud_gpu": True,
    "hud_up": False,
    "hud_clock": False,
    "hud_bars": False,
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
    "taskbar_hidden_by_nega": False,
    "taskbar_autohide_before": False,
    "config_schema": 2,
    "local_llm_url": "http://127.0.0.1:1234/v1",
    "local_llm_model": "",
    "local_llm_autostart": False,
    "local_agent_supervised": True,
    "local_agent_think": False,
    "local_agent_vision": False,
    "local_agent_headless": False,
    "dock_pins": [],
    "start_pins": [],
    "start_usage": {},
}

_lock = threading.Lock()


def _preserve_corrupt(path):
    """Guarda una copia legible antes de que el arranque escriba los valores por defecto."""
    try:
        stamp = time.strftime("%Y%m%d-%H%M%S")
        dest = path.with_name(f"{path.stem}.corrupt-{stamp}{path.suffix}")
        n = 1
        while dest.exists():
            dest = path.with_name(f"{path.stem}.corrupt-{stamp}-{n}{path.suffix}")
            n += 1
        shutil.copy2(path, dest)
        return str(dest)
    except Exception:
        return ""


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


CONFIG_SCHEMA = 2
CONFIG_BACKUP = "config.backup-1.3.3.json"
# Claves que son del usuario (rutas, seguridad, accesos, datos): la migración no las toca.
PERSONAL_KEYS = {
    "port", "lan_enabled", "lan_port", "remote_clip_enabled", "token_ttl_days",
    "auto_update", "auto_update_delay", "update_channel", "update_repo",
    "received_dir", "shelf_dir", "photos_dir", "export_dirs",
    "cities", "weather_city", "hotkeys", "macros",
    "obs_url", "obs_pw", "wol_mac", "wol_broadcast", "alexa_webhook_url",
    "notch_ai_key", "notch_ai_url", "notch_ai_model", "local_llm_url", "local_llm_model",
    "launcher_slots", "dock_pins", "start_pins", "start_usage", "tray_hidden", "tray_pinned", "tray_unpinned",
    "app_rules", "notif_muted", "custom_agents", "clip_snippets", "timers", "todos", "countdown_title", "countdown_date",
    "watch_urls", "ping_host", "media_apps", "island_monitor",
}
# Valores de serie hasta la 1.3.7. Desde la 1.3.8 la configuración de serie es la que Don
# usa a diario (probada). Al actualizar, SOLO cambian las opciones que el usuario nunca tocó
# (siguen con el valor de serie antiguo); lo que cada uno haya personalizado se respeta, y
# la migración se hace una sola vez, así que no se repite en actualizaciones posteriores.
DEFAULTS_BEFORE_1_3_8 = {
    "lyrics": False,
    "slim_width": 142,
    "open_delay": 140,
    "island_scale": 100,
    "island_open_scale": 100,
    "notify_locks": True,
    "dock_style": "isla",
    "dock_magnify_scale": 150,
    "dock_wave_height": 16,
    "dock_wave_radius": 110,
    "dock_opacity": None,
    "accent": "#3ddc97",
    "glass_opacity": 88,
    "progress_style": "onda",
    "dock_tray_all": False,
    "widgets_active": ["today", "focus", "weather", "stats"],
    "anim_idle": True,
}

DEAD_KEYS = {"hud_volume", "hud_bg", "sensor_ignore"}
OLD_FLAGS = {"dock_autohide_migrated_max", "update_manual_migrated",
             "devices_no_expiry_migrated", "dock_max_migrated_full"}


class Store:
    def __init__(self):
        self.config_recovered = False
        if CONFIG_FILE.is_file():
            try:
                json.loads(CONFIG_FILE.read_text(encoding="utf-8-sig"))
            except Exception:
                self.config_recovered = True
                self.config_corrupt_path = _preserve_corrupt(CONFIG_FILE)
                print(f"config.json no se pudo leer; copia guardada en {self.config_corrupt_path}", file=sys.stderr)
        raw = _read(CONFIG_FILE, None)
        if not isinstance(raw, dict):
            raw = {}
        self.config = {**DEFAULTS, **raw}
        try:
            schema = int(raw.get("config_schema") or 1)
        except Exception:
            schema = 1
        if raw and schema < CONFIG_SCHEMA:
            self._migrate_config(raw)
        else:
            self.config["config_schema"] = CONFIG_SCHEMA
            self._sanitize_taskbar_state()
            for m in self.config.get("macros") or []:
                m.setdefault("id", secrets.token_hex(4))
        if raw and not raw.get("defaults_1_3_8_migrated"):
            for k, old in DEFAULTS_BEFORE_1_3_8.items():
                if k in raw and raw[k] == old:
                    self.config[k] = json.loads(json.dumps(DEFAULTS[k]))
        self.config["defaults_1_3_8_migrated"] = True
        # La tipografía nueva se enseña a todos una vez: quien seguía con la de serie anterior pasa
        # a ella; quien eligió otra la conserva, y después cada uno la cambia en Ajustes.
        if raw and not raw.get("font_4_0_migrated") and raw.get("font") == "nunito":
            self.config["font"] = DEFAULTS["font"]
        self.config["font_4_0_migrated"] = True
        # El emparejamiento pasa a ser permanente por defecto. Se corrige una vez
        # incluso si la config ya estaba en el esquema 2 con 7 días.
        if not raw.get("pairing_forever_migrated"):
            self.config["token_ttl_days"] = 0
            self.config["pairing_forever_migrated"] = True
        # Una sola vez: el acceso móvil pasa a estar activo por defecto. Si el usuario
        # lo había apagado a mano (lan_user_off), se respeta.
        if not raw.get("lan_default_migrated"):
            if not raw.get("lan_user_off"):
                self.config["lan_enabled"] = True
            self.config["lan_default_migrated"] = True
        # La opción «Reservar hueco» desapareció: las configuraciones que la tenían pasan a
        # «Al maximizar», que es lo que hacía Nega siempre.
        if self.config.get("dock_autohide_mode") == "full":
            self.config["dock_autohide_mode"] = "max"
            self.config["dock_autohide"] = True
        self.devices = _read(DEVICES_FILE, {})
        self.received = Path(self.config["received_dir"])
        self.shelf = Path(self.config["shelf_dir"])
        self.received.mkdir(parents=True, exist_ok=True)
        self.shelf.mkdir(parents=True, exist_ok=True)
        self.save_config()

    def _sanitize_taskbar_state(self):
        """taskbar_hidden_by_nega es estado de ejecución, no una preferencia: nunca debe
        arrancar en True ni con el auto-ocultar anterior sin saberlo."""
        if not isinstance(self.config.get("taskbar_hidden_by_nega"), bool):
            self.config["taskbar_hidden_by_nega"] = False
        if not isinstance(self.config.get("taskbar_autohide_before"), bool):
            self.config["taskbar_autohide_before"] = False

    def _migrate_config(self, raw):
        """Migración de una sola vez: copia, conserva las preferencias del usuario,
        corrige el valor antiguo de auto-ocultar y borra claves muertas.
        No lee ni escribe devices.json."""
        try:
            backup = APPDATA / CONFIG_BACKUP
            if not backup.exists():
                _write(backup, raw)
        except Exception:
            pass
        # Conservar todo lo que el usuario ya tenía; solo se añaden claves nuevas
        # con su valor por defecto. Antes se reiniciaban todas las preferencias
        # visuales, lo que borraba tema, acento, dock, isla y letras.
        if self.config.get("dock_autohide_mode") in ("always", "full"):
            self.config["dock_autohide_mode"] = "max"
        for k in DEAD_KEYS | OLD_FLAGS:
            self.config.pop(k, None)
        # En una instalación nueva no puede quedar Windows en auto-ocultar al cerrar.
        self.config["taskbar_hidden_by_nega"] = False
        self.config["taskbar_autohide_before"] = False
        # El "true" antiguo era el valor por defecto, no una elección visible del
        # usuario: al migrar se vuelve a actualizaciones manuales. Si ya está en el
        # esquema 2, su elección se conserva.
        self.config["auto_update"] = False
        self.config["token_ttl_days"] = 0
        self.config["pairing_forever_migrated"] = True
        self.config["config_schema"] = CONFIG_SCHEMA
        for m in self.config.get("macros") or []:
            m.setdefault("id", secrets.token_hex(4))

    def save_config(self):
        with _lock:
            try:
                if CONFIG_FILE.is_file():
                    shutil.copy2(CONFIG_FILE, CONFIG_FILE.with_name(CONFIG_FILE.name + ".bak"))
            except Exception:
                pass
            _write(CONFIG_FILE, json.loads(json.dumps(self.config, ensure_ascii=False)))

    def reset_keys(self, keys):
        """Restablece solo las claves indicadas. Devuelve las que cambiaron de verdad."""
        changed = []
        for raw_key in keys or []:
            key = "autostart_enabled" if raw_key == "autostart" else str(raw_key)
            if key not in DEFAULTS:
                continue
            value = json.loads(json.dumps(DEFAULTS[key], ensure_ascii=False))
            if self.config.get(key) != value:
                self.config[key] = value
                changed.append(key)
        if "lan_enabled" in changed:
            self.config["lan_user_off"] = False
        if changed:
            self.save_config()
        return changed

    def reset_defaults(self):
        fresh = json.loads(json.dumps(DEFAULTS, ensure_ascii=False))
        fresh["received_dir"] = str(APPDATA / "Recibidos")
        fresh["shelf_dir"] = str(APPDATA / "Estante")
        fresh["config_schema"] = CONFIG_SCHEMA
        fresh["taskbar_hidden_by_nega"] = False
        fresh["taskbar_autohide_before"] = False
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
            ttl_days = int(self.config.get("token_ttl_days", 0) or 0)
            exp = d.get("expires")
            if exp and ttl_days > 0 and now > float(exp):
                self.devices.pop(matched_key, None)
                _write(DEVICES_FILE, dict(self.devices))
                return None
            dirty = False
            if not ttl_days and "expires" in d:
                # El móvil ya está vinculado: al pasar a «para siempre» se quita la fecha
                # sin obligar a volver a escanear el QR.
                d.pop("expires", None)
                dirty = True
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

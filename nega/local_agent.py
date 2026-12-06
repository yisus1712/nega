"""Nega: asistente híbrido ultra-liviano (0 % idle) con IA gratuita (Gemini Flash / Groq) + motor local Windows."""
import asyncio
import ctypes
import ctypes.wintypes as wt
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import uuid
import winreg
from datetime import datetime
from pathlib import Path

import aiohttp

from . import system, wol

DATA_DIR = Path(__file__).resolve().parent.parent / "datos"
HISTORY_FILE = DATA_DIR / "mascot_history.json"

DEFAULT_MODELS = {
    "gemini": "gemini-3.5-flash-lite",
    "groq": "llama-3.3-70b-versatile",
    "custom": "gpt-4o-mini",
}
GEMINI_FALLBACKS = ("gemini-3.5-flash-lite", "gemini-flash-latest", "gemini-3-flash-preview", "gemini-2.5-flash-lite")


def _shell_folder(name, fallback):
    """Resuelve carpetas reales de Windows (incluye redirección OneDrive si existe)."""
    try:
        with winreg.OpenKey(
            winreg.HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        ) as k:
            val, _ = winreg.QueryValueEx(k, name)
            p = Path(os.path.expandvars(str(val)))
            if p.exists():
                return p
    except Exception:
        pass
    return Path(fallback).expanduser()


def known_folders(store=None):
    home = Path.home()
    temp_dir = Path(tempfile.gettempdir())
    folders = {
        "escritorio": _shell_folder("Desktop", home / "Desktop"),
        "desktop": _shell_folder("Desktop", home / "Desktop"),
        "descargas": _shell_folder("{374DE290-123F-4565-9164-39C4925E467B}", home / "Downloads"),
        "descargar": _shell_folder("{374DE290-123F-4565-9164-39C4925E467B}", home / "Downloads"),
        "downloads": _shell_folder("{374DE290-123F-4565-9164-39C4925E467B}", home / "Downloads"),
        "documentos": _shell_folder("Personal", home / "Documents"),
        "documents": _shell_folder("Personal", home / "Documents"),
        "imagenes": _shell_folder("My Pictures", home / "Pictures"),
        "imágenes": _shell_folder("My Pictures", home / "Pictures"),
        "pictures": _shell_folder("My Pictures", home / "Pictures"),
        "fotos": _shell_folder("My Pictures", home / "Pictures"),
        "musica": _shell_folder("My Music", home / "Music"),
        "música": _shell_folder("My Music", home / "Music"),
        "videos": _shell_folder("My Video", home / "Videos"),
        "vídeos": _shell_folder("My Video", home / "Videos"),
        "inicio": home,
        "usuario": home,
        "home": home,
        "temp": temp_dir,
        "temporales": temp_dir,
        "tmp": temp_dir,
        "win_temp": Path(os.environ.get("WINDIR", r"C:\Windows")) / "Temp",
    }
    if store:
        folders["estante"] = Path(store.shelf)
        folders["shelf"] = Path(store.shelf)
        folders["recibidos"] = Path(store.received)
        folders["received"] = Path(store.received)
    return folders


_RISKY_WRITE_EXTS = {
    ".bat", ".cmd", ".ps1", ".psm1", ".psd1", ".vbs", ".vbe", ".js", ".jse", ".mjs", ".cjs",
    ".wsf", ".wsh", ".exe", ".msi", ".dll", ".scr", ".lnk", ".reg", ".hta",
    ".py", ".pyw", ".html", ".htm", ".svg", ".xml", ".json", ".yaml", ".yml",
    ".ini", ".cfg", ".conf", ".url",
}
_SAFE_OPEN_ALIASES = {
    "explorador": "explorer.exe",
    "explorer": "explorer.exe",
    "calculadora": "calc.exe",
    "calc": "calc.exe",
    "bloc": "notepad.exe",
    "notas": "notepad.exe",
    "notepad": "notepad.exe",
}
_SENSITIVE_DIR_MARKERS = (
    "\\windows\\", "\\program files\\", "\\program files (x86)\\", "\\programdata\\",
    "\\.ssh\\", "\\.gnupg\\", "\\.aws\\", "\\.kube\\", "\\.docker\\",
    "\\appdata\\roaming\\microsoft\\windows\\start menu\\programs\\startup",
)
_SENSITIVE_FILES = {"config.json", "devices.json", "id_rsa", "id_ed25519", ".env", "credentials"}


def _is_allowed_agent_path(rp: Path, store=None, write: bool = False) -> tuple[bool, str]:
    """Comprueba que la ruta es segura (sin UNC, sin carpetas de sistema/Nega/credenciales)."""
    raw_s = str(rp)
    if raw_s.startswith("\\\\") or "\x00" in raw_s:
        return False, "No se permiten rutas de red UNC o inválidas."
    try:
        resolved = rp.resolve(strict=False)
    except Exception:
        return False, "No se pudo resolver la ruta."
    low = str(resolved).lower()
    app_root = str(Path(__file__).resolve().parent.parent.resolve(strict=False)).lower()
    kf = known_folders(store)
    est_dir = str(Path(kf["estante"]).resolve(strict=False)).lower()
    rec_dir = str(Path(kf["recibidos"]).resolve(strict=False)).lower()

    if low == app_root or low.startswith(app_root + "\\"):
        if not (low == est_dir or low.startswith(est_dir + "\\") or (not write and (low == rec_dir or low.startswith(rec_dir + "\\")))):
            return False, f"Ruta protegida de Nega: {resolved}"

    if resolved.name.lower() in _SENSITIVE_FILES and not low.startswith(est_dir + "\\"):
        return False, f"Archivo de configuración/credencial protegido: {resolved.name}"

    if any(seg in low for seg in _SENSITIVE_DIR_MARKERS):
        return False, f"Ruta protegida del sistema o credenciales: {resolved}"

    allowed_roots = [
        kf["desktop"], kf["downloads"], kf["documents"], kf["pictures"],
        kf["música"], kf["videos"], kf["estante"], kf["recibidos"], kf["temp"],
    ]
    for r in allowed_roots:
        try:
            rr = Path(r).resolve(strict=False)
            if resolved == rr or resolved.is_relative_to(rr):
                return True, ""
        except Exception:
            continue
    if not write and low.startswith(str(kf["home"].resolve(strict=False)).lower() + "\\"):
        # Lectura limitada fuera de subcarpetas sensibles: solo exigir raíz conocida en escritura,
        # pero bloquear cualquier carpeta oculta/dotfile y AppData en lectura.
        if "\\appdata\\" in low or any(part.startswith(".") for part in resolved.parts):
            return False, f"Ruta privada o AppData protegida: {resolved}"
        return True, ""
    return False, f"Ruta fuera de las carpetas permitidas del usuario: {resolved}"


def _resolve_path(raw: str, store=None) -> Path:
    """Convierte alias o rutas relativas/Windows ('escritorio/notas.txt', '%TEMP%', 'C:\\...') en Path real."""
    s = os.path.expandvars(str(raw or "").strip().strip("\"'"))
    if s.startswith("\\\\") or "\x00" in s:
        raise ValueError("Ruta UNC o nula no permitida")
    kf = known_folders(store)
    if not s:
        return kf["desktop"]
    low = s.replace("\\", "/").lower()
    for alias in sorted(kf.keys(), key=len, reverse=True):
        if low == alias:
            return kf[alias].resolve(strict=False)
        if low.startswith(alias + "/"):
            rest = s.replace("\\", "/")[len(alias) + 1 :]
            if ".." in Path(rest).parts:
                raise ValueError("Traversal '..' no permitido")
            return (kf[alias] / rest).resolve(strict=False)
    p = Path(s).expanduser()
    if not p.is_absolute():
        if ".." in p.parts:
            raise ValueError("Traversal '..' no permitido")
        return (kf["desktop"] / p).resolve(strict=False)
    return p.resolve(strict=False)


def _is_file_locked(path: Path):
    """Comprueba en <0.1 ms si un archivo está abierto/bloqueado por otro proceso."""
    if not path.exists():
        return False, ""
    if path.is_dir():
        return False, ""
    try:
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        GENERIC_READ, GENERIC_WRITE, OPEN_EXISTING = 0x80000000, 0x40000000, 3
        INVALID_HANDLE = wt.HANDLE(-1).value
        h = k32.CreateFileW(str(path), GENERIC_READ | GENERIC_WRITE, 0, None, OPEN_EXISTING, 0, None)
        if h == INVALID_HANDLE:
            err = ctypes.get_last_error()
            if err in (32, 33, 5):  # SHARING_VIOLATION / LOCK_VIOLATION / ACCESS_DENIED
                return True, "Archivo en ejecución o protegido"
            return False, ""
        k32.CloseHandle(h)
        return False, ""
    except Exception:
        return False, ""


def _recycle_file(path: Path) -> bool:
    """Envía archivo o carpeta a la Papelera de reciclaje de Windows (seguro y reversible)."""
    class SHFILEOPSTRUCTW(ctypes.Structure):
        _fields_ = [
            ("hwnd", wt.HWND),
            ("wFunc", wt.UINT),
            ("pFrom", wt.LPCWSTR),
            ("pTo", wt.LPCWSTR),
            ("fFlags", ctypes.c_ushort),
            ("fAnyOperationsAborted", wt.BOOL),
            ("hNameMappings", wt.LPVOID),
            ("lpszProgressTitle", wt.LPCWSTR),
        ]

    FO_DELETE, FOF_SILENT, FOF_NOCONFIRMATION, FOF_ALLOWUNDO, FOF_NOERRORUI = 3, 0x0004, 0x0010, 0x0040, 0x0400
    shell32 = ctypes.WinDLL("shell32", use_last_error=True)
    op = SHFILEOPSTRUCTW()
    op.wFunc = FO_DELETE
    op.pFrom = str(path) + "\0\0"
    op.fFlags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI
    try:
        res = shell32.SHFileOperationW(ctypes.byref(op))
        return res == 0 and not path.exists()
    except Exception:
        return False


def _fmt_size(n: int) -> str:
    if n < 1024:
        return f"{n} B"
    if n < 1024 ** 2:
        return f"{n / 1024:.1f} KB"
    if n < 1024 ** 3:
        return f"{n / (1024 ** 2):.1f} MB"
    return f"{n / (1024 ** 3):.2f} GB"


def _extract_paths(text: str, store=None):
    found = []
    for m in re.finditer(r'"([^"]+)"|\'([^\']+)\'|([A-Za-z]:\\[^\s,;?"<>|]+)', text):
        raw = m.group(1) or m.group(2) or m.group(3)
        if raw:
            found.append(Path(os.path.expandvars(raw.strip().rstrip("."))))
    if found:
        return found
    low = text.lower()
    kf = known_folders(store)
    for alias in sorted(kf.keys(), key=len, reverse=True):
        if re.search(rf"(?<![a-z0-9áéíóúñ]){re.escape(alias)}(?![a-z0-9áéíóúñ])", low):
            found.append(kf[alias])
            break
    return found


def _extract_dir(text: str, store=None, default_alias="desktop") -> Path:
    for p in _extract_paths(text, store):
        if p.exists() and p.is_dir():
            return p
        if p.suffix == "" and p.parent.exists():
            return p
    return known_folders(store).get(default_alias, Path.home() / "Desktop")


def _extract_extensions(text: str):
    low = text.lower()
    exts = set(re.findall(r"(?<![a-z0-9])\.[a-z0-9]{1,6}\b", low))
    aliases = {
        "captura": {".png", ".jpg", ".jpeg"}, "capturas": {".png", ".jpg", ".jpeg"},
        "imagen": {".png", ".jpg", ".jpeg", ".webp", ".gif"}, "imagenes": {".png", ".jpg", ".jpeg", ".webp", ".gif"},
        "imágenes": {".png", ".jpg", ".jpeg", ".webp", ".gif"},
        "foto": {".png", ".jpg", ".jpeg", ".heic"}, "fotos": {".png", ".jpg", ".jpeg", ".heic"},
        "temporal": {".tmp", ".temp", ".log", ".bak", ".old"}, "temporales": {".tmp", ".temp", ".log", ".bak", ".old"},
        "temp": {".tmp", ".temp", ".log", ".bak", ".old"},
        "instalador": {".exe", ".msi"}, "instaladores": {".exe", ".msi"},
        "comprimido": {".zip", ".rar", ".7z"}, "comprimidos": {".zip", ".rar", ".7z"},
        "pdf": {".pdf"}, "pdfs": {".pdf"}, "txt": {".txt"},
        "word": {".doc", ".docx"}, "excel": {".xls", ".xlsx", ".csv"},
        "video": {".mp4", ".mov", ".mkv", ".avi"}, "vídeo": {".mp4", ".mov", ".mkv", ".avi"},
    }
    for word, s in aliases.items():
        if re.search(rf"\b{re.escape(word)}\b", low):
            exts.update(s)
    return exts


def _extract_named_targets(text: str):
    names = []
    for m in re.finditer(r'"([^"]+)"|\'([^\']+)\'', text):
        v = m.group(1) or m.group(2)
        if v and "\\" not in v and "/" not in v:
            names.append(v.strip())
    for m in re.finditer(r"\b([A-Za-z0-9_\-áéíóúÁÉÍÓÚñÑ.]+\.[A-Za-z0-9]{1,6})\b", text):
        cand = m.group(1)
        if not cand.startswith(".") and cand.lower() not in {"nega.exe", "lista_archivos.txt"} and cand not in names:
            names.append(cand)
    return names


def _match_files_in_dir(folder: Path, text: str, include_all_in_temp=False):
    if not folder.exists() or not folder.is_dir():
        return []
    try:
        entries = [p for p in folder.iterdir() if not p.name.startswith(".")]
    except OSError:
        return []
    names = _extract_named_targets(text)
    exts = _extract_extensions(text)
    m_like = re.search(r"(?:contengan?|con la palabra|que digan|llamad[oa]s?|empiecen por)\s+[\"']?([A-Za-z0-9_\-áéíóúñ ]{2,40})[\"']?", text, re.I)
    kw = m_like.group(1).strip().lower() if m_like else ""

    matched = []
    if names:
        nset = {n.lower() for n in names}
        for e in entries:
            if e.name.lower() in nset or e.stem.lower() in nset:
                matched.append(e)
    if not matched and exts:
        for e in entries:
            try:
                if e.is_file() and e.suffix.lower() in exts and (not kw or kw in e.name.lower()):
                    matched.append(e)
            except OSError:
                pass
    if not matched and include_all_in_temp:
        # En %TEMP%, seleccionar archivos seguros de más de 5 minutos para no tocar bloqueos activos
        cutoff = time.time() - 300
        for e in entries:
            try:
                if e.is_file() and e.stat().st_mtime < cutoff:
                    matched.append(e)
            except OSError:
                pass
    if not matched and kw:
        for e in entries:
            if kw in e.name.lower():
                matched.append(e)
    if not matched and not exts and not include_all_in_temp:
        # Búsqueda difusa por nombres de carpetas/archivos citados en lenguaje natural (ej. "fidelity", "_borrar", "open pixel")
        stop = {"borra", "borrar", "bórrame", "borrame", "elimina", "eliminar", "limpia", "quita", "de", "ed", "la", "el", "los", "las", "y", "carpeta", "carpetas", "archivo", "archivos", "descargas", "descargar", "downloads", "escritorio", "desktop", "documentos", "documents", "esta", "este", "esa", "ese", "con", "para", "del", "al", "en", "que"}
        raw_words = [w.lower() for w in re.findall(r"[A-Za-z0-9_áéíóúñÁÉÍÓÚÑ-]{2,}", text)]
        words = [w for w in raw_words if w not in stop]
        probes = set(words)
        for idx in range(len(words) - 1):
            probes.add(words[idx] + words[idx + 1])
        # Filtrar probes largos o muy específicos; evitar coincidir con subcadenas triviales
        for e in entries:
            nm_norm = re.sub(r"[^a-z0-9_áéíóúñ]", "", e.name.lower())
            nm_low = e.name.lower()
            for pr in probes:
                pr_norm = re.sub(r"[^a-z0-9_áéíóúñ]", "", pr)
                if len(pr_norm) >= 4 and (pr in nm_low or pr_norm in nm_norm):
                    matched.append(e)
                    break
    m_days = re.search(r"m[aá]s de\s+(\d+)\s+d[ií]as", text, re.I)
    if m_days:
        cutoff = time.time() - int(m_days.group(1)) * 86400
        base = matched if matched else [e for e in entries if e.is_file()]
        safe_m = []
        for e in base:
            try:
                if e.stat().st_mtime < cutoff:
                    safe_m.append(e)
            except OSError:
                pass
        matched = safe_m
    return sorted(matched, key=lambda x: x.name.lower())


def _unique_path(p: Path) -> Path:
    if not p.exists():
        return p
    for i in range(2, 1000):
        cand = p.with_name(f"{p.stem} ({i}){p.suffix}")
        if not cand.exists():
            return cand
    return p.with_name(f"{p.stem}_{int(time.time())}{p.suffix}")


def _close_app(app_name: str, discard_changes: bool = False):
    """Cierra una aplicación de Windows (p. ej. Bloc de notas descartando pestañas sin guardar)."""
    raw = (app_name or "").strip().lower()
    aliases = {
        "bloc de notas": "Notepad.exe",
        "bloc": "Notepad.exe",
        "notepad": "Notepad.exe",
        "notas": "Notepad.exe",
        "chrome": "chrome.exe",
        "google chrome": "chrome.exe",
        "brave": "brave.exe",
        "edge": "msedge.exe",
        "microsoft edge": "msedge.exe",
        "firefox": "firefox.exe",
        "code": "Code.exe",
        "vscode": "Code.exe",
        "vs code": "Code.exe",
        "calculadora": "CalculatorApp.exe",
        "calc": "CalculatorApp.exe",
        "discord": "Discord.exe",
        "spotify": "Spotify.exe",
        "word": "WINWORD.EXE",
        "excel": "EXCEL.EXE",
        "powerpoint": "POWERPNT.EXE",
        "paint": "mspaint.exe",
    }
    exe = aliases.get(raw)
    if not exe:
        for k, v in aliases.items():
            if k in raw:
                exe = v
                break
    if not exe:
        clean = re.sub(r"[^a-zA-Z0-9_.\-]", "", raw)
        if not clean:
            return False, "No indicaste qué aplicación cerrar."
        exe = clean if clean.lower().endswith(".exe") else f"{clean}.exe"

    protected = {"nega.exe", "electron.exe", "csrss.exe", "wininit.exe", "lsass.exe", "svchost.exe", "dwm.exe", "explorer.exe"}
    if exe.lower() in protected:
        return False, f"No cierro `{exe}` por seguridad del sistema."

    flags = ["/F"] if discard_changes else []
    kw = {"encoding": "utf-8", "errors": "replace"}
    if hasattr(subprocess, "CREATE_NO_WINDOW"):
        kw["creationflags"] = subprocess.CREATE_NO_WINDOW
    res = subprocess.run(["taskkill", *flags, "/IM", exe], capture_output=True, text=True, **kw)
    if res.returncode != 0 and not discard_changes:
        res = subprocess.run(["taskkill", "/F", "/IM", exe], capture_output=True, text=True, **kw)

    if exe.lower() == "notepad.exe" and discard_changes:
        return False, "Descartar sesiones internas de Notepad requiere confirmación manual; cerrando solo la ventana."

    if res.returncode == 0:
        return True, f"Listo: cerré `{exe}`."
    err = (res.stderr or res.stdout or "").strip()
    if "no se encontró" in err.lower() or "not found" in err.lower():
        return False, f"`{exe}` no estaba abierto."
    return False, f"No pude cerrar `{exe}`: {err or 'sin detalles'}"


TOOL_DECLS = [
    {
        "name": "get_windows_paths",
        "description": "Devuelve las rutas exactas reales de Escritorio, Descargas, Documentos, Imágenes, Temp (%TEMP%), Estante, Recibidos y la fecha/hora actual del PC.",
        "parameters": {"type": "object", "properties": {}},
    },
    {
        "name": "fs_list",
        "description": "Lista archivos y carpetas de una ruta o alias ('desktop', 'downloads', 'documents', 'temp', 'estante', 'recibidos', o ruta absoluta Windows).",
        "parameters": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Ruta o alias de carpeta."},
                "ext": {"type": "string", "description": "Filtro opcional de extensión, ej: '.tmp', '.pdf'."},
                "limit": {"type": "integer", "description": "Máximo de resultados (por defecto 40)."},
            },
            "required": ["path"],
        },
    },
    {
        "name": "fs_read",
        "description": "Lee el contenido de un archivo de texto local (máx. 8000 caracteres).",
        "parameters": {
            "type": "object",
            "properties": {"path": {"type": "string", "description": "Ruta o alias/archivo."}},
            "required": ["path"],
        },
    },
    {
        "name": "fs_write",
        "description": "Crea o modifica rápido un archivo de texto, nota, listado o script en cualquier carpeta (crea carpetas padre si faltan).",
        "parameters": {
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Ruta destino, ej. 'desktop/notas.txt' o 'C:\\ruta\\archivo.txt'."},
                "content": {"type": "string", "description": "Contenido completo a escribir."},
                "append": {"type": "boolean", "description": "Si es true, añade al final en vez de sobrescribir."},
            },
            "required": ["path", "content"],
        },
    },
    {
        "name": "fs_mkdir",
        "description": "Crea una carpeta nueva en Windows.",
        "parameters": {
            "type": "object",
            "properties": {"path": {"type": "string", "description": "Ruta o alias/carpeta."}},
            "required": ["path"],
        },
    },
    {
        "name": "fs_move",
        "description": "Mueve archivos concretos a una carpeta destino (si son varios, pide confirmación al usuario).",
        "parameters": {
            "type": "object",
            "properties": {
                "sources": {"type": "array", "items": {"type": "string"}, "description": "Lista de rutas origen."},
                "dest_dir": {"type": "string", "description": "Carpeta destino."},
            },
            "required": ["sources", "dest_dir"],
        },
    },
    {
        "name": "fs_recycle",
        "description": "Solicita confirmación al usuario para enviar archivos a la Papelera de reciclaje de Windows de forma segura. NUNCA borra sin pasar por confirmación.",
        "parameters": {
            "type": "object",
            "properties": {
                "paths": {"type": "array", "items": {"type": "string"}, "description": "Lista exacta de rutas a enviar a la Papelera."},
                "reason": {"type": "string", "description": "Motivo breve, ej. 'Limpiar temporales de Temp'."},
            },
            "required": ["paths"],
        },
    },
    {
        "name": "open_path",
        "description": "Abre una carpeta, archivo o aplicación en Windows ('explorer.exe', 'notepad.exe', 'calc.exe', 'desktop', 'temp', o ruta).",
        "parameters": {
            "type": "object",
            "properties": {"target": {"type": "string", "description": "Ruta, alias o comando."}},
            "required": ["target"],
        },
    },
    {
        "name": "close_app",
        "description": "Cierra una aplicación o sus pestañas abiertas en Windows (p. ej. Bloc de notas / Notepad, Chrome, Brave, Edge, Discord). Si discard_changes=true, fuerza el cierre descartando cambios sin guardar y limpia pestañas pendientes de Notepad.",
        "parameters": {
            "type": "object",
            "properties": {
                "app": {"type": "string", "description": "Nombre de la app o ejecutable (ej. 'notepad', 'bloc de notas', 'chrome')."},
                "discard_changes": {"type": "boolean", "description": "True para cerrar descartando cambios sin guardar."},
            },
            "required": ["app"],
        },
    },
]


class LocalAgentManager:
    """Gestor híbrido de Nega (0 MB en reposo; IA gratuita Gemini/Groq bajo demanda + motor local rápido)."""

    def __init__(self, store, broadcast_fn=None):
        self.store = store
        self.broadcast_fn = broadcast_fn
        self.busy = False
        self.messages = self._load_history()
        self.pending = None
        self.job = None
        self._job_task = None
        self._job_event = None
        self._job_choice = None
        self._op_lock = asyncio.Lock()

    def _load_history(self):
        try:
            if HISTORY_FILE.is_file():
                data = json.loads(HISTORY_FILE.read_text("utf-8"))
                if isinstance(data, list):
                    return data[-16:]
        except Exception:
            pass
        return []

    def _save_history(self):
        try:
            DATA_DIR.mkdir(parents=True, exist_ok=True)
            HISTORY_FILE.write_text(json.dumps(self.messages[-16:], ensure_ascii=False, indent=2), "utf-8")
        except Exception:
            pass

    def _ai_cfg(self):
        cfg = self.store.config
        prov = str(cfg.get("notch_ai_provider") or "gemini").lower()
        key = str(cfg.get("notch_ai_key") or "").strip()
        model = str(cfg.get("notch_ai_model") or "").strip() or DEFAULT_MODELS.get(prov, "gemini-3.5-flash-lite")
        url = str(cfg.get("notch_ai_url") or "").strip()
        return {"provider": prov, "key": key, "model": model, "url": url}

    def status(self):
        ai = self._ai_cfg()
        masked = ("••••" + ai["key"][-4:]) if len(ai["key"]) >= 6 else ("••••" if ai["key"] else "")
        return {
            "mode": "hybrid_ai" if (ai["key"] or (ai["provider"] == "custom" and ai["url"])) else "local_lite",
            "busy": self.busy,
            "ai": {
                "provider": ai["provider"],
                "hasKey": bool(ai["key"] or (ai["provider"] == "custom" and ai["url"])),
                "keyMask": masked,
                "model": ai["model"],
                "url": ai["url"],
            },
            "pending": {
                "id": self.pending["id"],
                "title": self.pending["title"],
                "summary": self.pending["summary"],
                "count": len(self.pending.get("items", [])),
            } if self.pending else None,
            "job": self.job,
            "messages": self.messages[-12:],
        }

    def clear_chat(self):
        self.messages = []
        self.pending = None
        if not (self.job and self.job.get("running")):
            self.job = None
        try:
            HISTORY_FILE.unlink(missing_ok=True)
        except Exception:
            pass

    async def resolve_job(self, choice: str):
        if not self.job or not self.job.get("running"):
            return {"reply": "No hay ninguna tarea en curso."}
        ch = str(choice or "skip").strip().lower()
        if ch not in ("retry", "skip", "skip_all", "cancel"):
            ch = "skip"
        self._job_choice = ch
        self.job["conflict"] = None
        if self._job_event:
            self._job_event.set()
        await asyncio.sleep(0.05)
        return {"ok": True}

    async def _run_delete_job(self, items):
        total = len(items)
        self.job = {
            "id": uuid.uuid4().hex[:8],
            "running": True,
            "index": 0,
            "total": total,
            "pct": 0,
            "current": "",
            "done": 0,
            "skipped": 0,
            "skipAll": False,
            "cancelled": False,
            "conflict": None,
        }
        loop = asyncio.get_running_loop()
        i = 0
        try:
            while i < total:
                item = items[i]
                self.job["index"] = i + 1
                self.job["current"] = item.name
                self.job["pct"] = round(((i) / max(1, total)) * 100)

                if not item.exists():
                    i += 1
                    continue

                locked, reason = await loop.run_in_executor(None, _is_file_locked, item)
                recycled = False
                if not locked:
                    recycled = await loop.run_in_executor(None, _recycle_file, item)
                    if not recycled:
                        locked, reason = True, "No se pudo mover a la Papelera (en uso o protegido)"

                if recycled:
                    self.job["done"] += 1
                    i += 1
                    continue

                if self.job["skipAll"]:
                    self.job["skipped"] += 1
                    i += 1
                    continue

                # Pedir decisión al usuario (Reintentar / Omitir / Omitir todos / Cancelar)
                self._job_event = asyncio.Event()
                self._job_choice = None
                self.job["conflict"] = {
                    "name": item.name,
                    "path": str(item),
                    "reason": reason or "Archivo en ejecución o protegido",
                    "index": i + 1,
                    "total": total,
                }
                await self._job_event.wait()
                ch = self._job_choice
                if ch == "retry":
                    continue
                if ch == "skip_all":
                    self.job["skipAll"] = True
                    self.job["skipped"] += 1
                    i += 1
                    continue
                if ch == "cancel":
                    self.job["cancelled"] = True
                    break
                # skip
                self.job["skipped"] += 1
                i += 1

            self.job["pct"] = 100
            self.job["running"] = False
            self.job["conflict"] = None
            done_n, skip_n = self.job["done"], self.job["skipped"]
            if self.job["cancelled"]:
                reply = f"Limpieza cancelada: envié {done_n} a la Papelera y omití {skip_n}."
            elif skip_n:
                reply = f"Listo: envié {done_n} archivo(s) a la Papelera ({skip_n} en uso omitidos)."
            else:
                reply = f"Hecho: envié {done_n} elemento(s) a la Papelera de reciclaje."
            self.messages.append({"role": "assistant", "text": reply, "ts": time.time()})
            self._save_history()
        except Exception as e:
            if self.job:
                self.job["running"] = False
                self.job["conflict"] = None
            self.messages.append({"role": "assistant", "text": f"Error al borrar: {e}", "ts": time.time()})
            self._save_history()

    async def approve(self, ok: bool):
        async with self._op_lock:
            return await self._approve_unlocked(ok)

    async def _approve_unlocked(self, ok: bool):
        p = self.pending
        if not p:
            return {"reply": "No tengo ninguna acción pendiente."}
        self.pending = None
        if not ok:
            reply = "Cancelado. No he tocado ningún archivo."
            self.messages.append({"role": "assistant", "text": reply, "ts": time.time()})
            self._save_history()
            return {"reply": reply}

        act = p["action"]
        if act == "delete":
            items = list(p["items"])
            self._job_task = asyncio.create_task(self._run_delete_job(items))
            # Esperar brevemente por si es 1-3 archivos rápidos y sin conflictos
            try:
                await asyncio.wait_for(asyncio.shield(self._job_task), timeout=0.18)
            except asyncio.TimeoutError:
                pass
            if self.job and not self.job.get("running"):
                last_msg = self.messages[-1]["text"] if self.messages else "Hecho."
                self.job = None
                return {"reply": last_msg}
            return {"reply": f"Limpiando {len(items)} elemento(s)…"}
        elif act == "organize":
            moved = 0
            folder = p["folder"]
            for src, dst_dir in p["pairs"]:
                try:
                    dst_dir.mkdir(parents=True, exist_ok=True)
                    shutil.move(str(src), str(_unique_path(dst_dir / src.name)))
                    moved += 1
                except Exception:
                    pass
            reply = f"Listo: organicé {moved} archivo(s) en subcarpetas dentro de {folder.name}."
        elif act == "move":
            moved = 0
            dst_dir = p["dest_dir"]
            dst_dir.mkdir(parents=True, exist_ok=True)
            for src in p["items"]:
                try:
                    shutil.move(str(src), str(_unique_path(dst_dir / src.name)))
                    moved += 1
                except Exception:
                    pass
            reply = f"Listo: moví {moved} archivo(s) a {dst_dir}."
        elif act == "write":
            dst = p["path"]
            content = p["content"]
            try:
                dst.parent.mkdir(parents=True, exist_ok=True)
                if p.get("append") and dst.exists():
                    with open(dst, "a", encoding="utf-8") as f:
                        f.write(content)
                else:
                    dst.write_text(content, encoding="utf-8")
                reply = f"Archivo guardado en `{dst}` ({len(content.encode('utf-8'))} bytes)."
            except Exception as exc:
                reply = f"No pude escribir en `{dst}`: {exc}"
        else:
            reply = "Acción completada."
        self.messages.append({"role": "assistant", "text": reply, "ts": time.time()})
        self._save_history()
        return {"reply": reply}

    async def send(self, text: str):
        q = (text or "").strip()
        if not q:
            return {"reply": "Dime qué necesitas con tus archivos o tu PC."}
        async with self._op_lock:
            self.busy = True
            self.messages.append({"role": "user", "text": q, "ts": time.time()})
            try:
                ai = self._ai_cfg()
                low = q.lower()
                if self.pending and low in ("si", "sí", "vale", "ok", "confirmo", "confirmar", "adelante", "hazlo"):
                    res = await self._approve_unlocked(True)
                    return {**res, "pending": None}
                if self.pending and low in ("no", "cancelar", "cancela", "para"):
                    res = await self._approve_unlocked(False)
                    return {**res, "pending": None}

                use_ai = ai["provider"] != "local" and (bool(ai["key"]) or (ai["provider"] == "custom" and bool(ai["url"])))
                if use_ai:
                    try:
                        reply, pending = await self._run_ai(q, ai)
                    except Exception as exc:
                        reply, pending = await asyncio.get_running_loop().run_in_executor(None, self._execute_local, q)
                        if not pending and (not reply or "Puedo ayudarte" in reply or "No encontré" in reply):
                            reply = f"Error conectando con IA ({str(exc)[:110]}). {reply}"
                else:
                    reply, pending = await asyncio.get_running_loop().run_in_executor(None, self._execute_local, q)
                self.pending = pending
                self.messages.append({"role": "assistant", "text": reply, "ts": time.time()})
                self._save_history()
                return {"reply": reply, "pending": self.status()["pending"]}
            finally:
                self.busy = False

    def _write_or_confirm(self, p: Path, content: str, append: bool):
        kf = known_folders(self.store)
        try:
            rp = p.resolve(strict=False)
        except Exception:
            rp = p
        ok_p, err_p = _is_allowed_agent_path(rp, self.store, write=True)
        if not ok_p:
            return {"error": err_p}, None
        safe_roots = [
            kf["desktop"], kf["downloads"], kf["documents"],
            kf["pictures"], kf["estante"], kf["temp"],
        ]
        in_safe_dir = False
        for r in safe_roots:
            try:
                rr = Path(r).resolve(strict=False)
                if rp == rr or rp.is_relative_to(rr):
                    in_safe_dir = True
                    break
            except Exception:
                pass
        risky_ext = rp.suffix.lower() in _RISKY_WRITE_EXTS
        if not in_safe_dir or risky_ext:
            pending = {
                "id": uuid.uuid4().hex[:8],
                "action": "write",
                "title": f"Escribir {rp.name}",
                "summary": f"{'Añadir a' if append else 'Crear/sobrescribir'} {rp}",
                "path": rp,
                "content": content,
                "append": append,
                "items": [rp],
            }
            return {"pending_confirm": True, "path": str(rp), "summary": pending["summary"]}, pending
        rp.parent.mkdir(parents=True, exist_ok=True)
        if append and rp.exists():
            with open(rp, "a", encoding="utf-8") as f:
                f.write(content)
        else:
            rp.write_text(content, encoding="utf-8")
        return {"ok": True, "path": str(rp), "bytes": len(content.encode("utf-8"))}, None

    def _run_tool(self, name: str, args: dict):
        """Ejecuta herramientas reales de Windows de forma síncrona (y devuelve JSON + posible pending)."""
        try:
            return self._run_tool_inner(name, args)
        except ValueError as e:
            return {"error": str(e)}, None

    def _run_tool_inner(self, name: str, args: dict):
        kf = known_folders(self.store)
        if name == "get_windows_paths":
            return {
                "paths": {
                    "desktop": str(kf["desktop"]),
                    "downloads": str(kf["downloads"]),
                    "documents": str(kf["documents"]),
                    "pictures": str(kf["pictures"]),
                    "temp": str(kf["temp"]),
                    "win_temp": str(kf["win_temp"]),
                    "estante": str(kf["estante"]),
                    "recibidos": str(kf["recibidos"]),
                    "home": str(kf["home"]),
                },
                "now": datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
            }, None

        if name == "fs_list":
            p = _resolve_path(args.get("path", ""), self.store)
            ok_p, err_p = _is_allowed_agent_path(p, self.store, write=False)
            if not ok_p:
                return {"error": err_p}, None
            if not p.exists() or not p.is_dir():
                return {"error": f"No existe la carpeta: {p}"}, None
            ext = str(args.get("ext") or "").lower().strip()
            lim = max(1, min(80, int(args.get("limit") or 40)))
            items = []
            for entry in sorted(p.iterdir(), key=lambda x: (not x.is_dir(), x.name.lower())):
                try:
                    if ext and entry.is_file() and entry.suffix.lower() != ext:
                        continue
                    st = entry.stat()
                    items.append({
                        "name": entry.name,
                        "path": str(entry),
                        "dir": entry.is_dir(),
                        "size": 0 if entry.is_dir() else st.st_size,
                        "sizeText": "carpeta" if entry.is_dir() else _fmt_size(st.st_size),
                    })
                except OSError:
                    continue
                if len(items) >= lim:
                    break
            return {"folder": str(p), "count": len(items), "items": items}, None

        if name == "fs_read":
            p = _resolve_path(args.get("path", ""), self.store)
            ok_p, err_p = _is_allowed_agent_path(p, self.store, write=False)
            if not ok_p:
                return {"error": err_p}, None
            if not p.is_file():
                return {"error": f"No existe el archivo: {p}"}, None
            try:
                txt = p.read_text("utf-8", errors="replace")[:8000]
                return {"path": str(p), "content": txt}, None
            except Exception:
                return {"error": "No se pudo leer el archivo solicitado."}, None

        if name == "fs_write":
            p = _resolve_path(args.get("path", ""), self.store)
            return self._write_or_confirm(p, str(args.get("content") or ""), bool(args.get("append")))

        if name == "fs_mkdir":
            p = _resolve_path(args.get("path", ""), self.store)
            ok_p, err_p = _is_allowed_agent_path(p, self.store, write=True)
            if not ok_p:
                return {"error": err_p}, None
            p.mkdir(parents=True, exist_ok=True)
            return {"ok": True, "path": str(p)}, None

        if name == "fs_move":
            srcs = [_resolve_path(x, self.store) for x in (args.get("sources") or [])]
            valid = []
            for s in srcs:
                if s.exists():
                    ok_s, err_s = _is_allowed_agent_path(s, self.store, write=True)
                    if not ok_s:
                        return {"error": err_s}, None
                    valid.append(s)
            dst = _resolve_path(args.get("dest_dir", ""), self.store)
            ok_d, err_d = _is_allowed_agent_path(dst, self.store, write=True)
            if not ok_d:
                return {"error": err_d}, None
            if not valid:
                return {"error": "No se encontraron archivos origen válidos."}, None
            has_risky = any(s.is_file() and s.suffix.lower() in _RISKY_WRITE_EXTS for s in valid)
            if len(valid) <= 2 and not has_risky:
                dst.mkdir(parents=True, exist_ok=True)
                for s in valid:
                    shutil.move(str(s), str(_unique_path(dst / s.name)))
                return {"ok": True, "moved": [str(s) for s in valid], "dest": str(dst)}, None
            pending = {
                "id": uuid.uuid4().hex[:8],
                "action": "move",
                "title": f"Mover {len(valid)} elementos",
                "summary": f"Destino: {dst}",
                "dest_dir": dst,
                "items": valid,
            }
            return {"pending_confirm": True, "count": len(valid), "summary": pending["summary"]}, pending

        if name == "fs_recycle":
            paths = [_resolve_path(x, self.store) for x in (args.get("paths") or [])]
            valid = []
            for p in paths:
                if p.exists():
                    ok_r, err_r = _is_allowed_agent_path(p, self.store, write=True)
                    if not ok_r:
                        return {"error": err_r}, None
                    valid.append(p)
            if not valid:
                return {"error": "No encontré esos archivos para borrar."}, None
            total = sum((p.stat().st_size for p in valid if p.is_file()), 0)
            reason = str(args.get("reason") or "Enviar a la Papelera")
            pending = {
                "id": uuid.uuid4().hex[:8],
                "action": "delete",
                "title": f"Papelera · {len(valid)} elemento(s)",
                "summary": f"{reason} ({_fmt_size(total)})",
                "items": valid,
            }
            return {
                "pending_confirm": True,
                "count": len(valid),
                "totalSize": _fmt_size(total),
                "sample": [p.name for p in valid[:6]],
            }, pending

        if name == "open_path":
            t = str(args.get("target") or "").strip()
            if t.lower() in _SAFE_OPEN_ALIASES:
                cmd_t = _SAFE_OPEN_ALIASES[t.lower()]
                os.startfile(cmd_t)
                return {"ok": True, "opened": cmd_t}, None
            p = _resolve_path(t, self.store)
            ok_o, err_o = _is_allowed_agent_path(p, self.store, write=False)
            if not ok_o:
                return {"error": err_o}, None
            if not p.exists():
                return {"error": f"No existe ni está permitido abrir: {t}"}, None
            if p.is_dir():
                os.startfile(str(p))
                return {"ok": True, "opened": str(p)}, None
            if p.suffix.lower() in _RISKY_WRITE_EXTS:
                return {"error": f"Por seguridad no ejecuto archivos {p.suffix} directamente."}, None
            os.startfile(str(p))
            return {"ok": True, "opened": str(p)}, None

        if name == "close_app":
            ok, msg = _close_app(str(args.get("app") or ""), bool(args.get("discard_changes", False)))
            return {"ok": ok, "message": msg}, None

        return {"error": f"Herramienta desconocida: {name}"}, None

    def _system_prompt(self):
        kf = known_folders(self.store)
        return (
            "Eres Nega, el asistente inteligente del PC Windows del usuario.\n"
            f"Fecha actual: {datetime.now().strftime('%d/%m/%Y %H:%M')}.\n"
            "Rutas reales del usuario:\n"
            f"- Escritorio: {kf['desktop']}\n"
            f"- Descargas: {kf['downloads']}\n"
            f"- Documentos: {kf['documents']}\n"
            f"- Imágenes: {kf['pictures']}\n"
            f"- Temp usuario (%TEMP%): {kf['temp']}\n"
            f"- Estante Nega: {kf['estante']}\n"
            "Instrucciones de comportamiento:\n"
            "1. Conversación natural: si el usuario saluda ('hola', 'buenas', 'qué tal'), da las gracias, pregunta qué sabes hacer o charla, respóndele de forma natural, cercana y directa en español sin forzar herramientas.\n"
            "2. Archivos y carpetas: usa `fs_list`, `fs_write`, `fs_read`, `fs_mkdir`, `fs_move`, `fs_recycle` y `open_path` según la petición. Para borrar archivos o carpetas, lista primero si hace falta y pasa SIEMPRE por `fs_recycle` (nunca borres sin confirmación).\n"
            "3. Aplicaciones y ventanas: usa `close_app` para cerrar programas o pestañas abiertas (por ejemplo, si pide cerrar el Bloc de notas / Notepad descartando cambios, llama a `close_app(app='notepad', discard_changes=true)`).\n"
            "4. Si `fs_recycle` o `fs_move` devuelve `pending_confirm`, indica brevemente qué encontraste y que pulse Confirmar.\n"
            "5. Para crear archivos rápidos (listas, notas, scripts, .txt), usa `fs_write` con la ruta completa e indica dónde se guardó.\n"
            "6. Sé claro, conciso y útil (idealmente 1 a 4 líneas, salvo que te pidan un listado)."
        )

    async def _run_ai(self, user_text: str, ai: dict):
        if ai["provider"] == "gemini":
            return await self._run_gemini(user_text, ai)
        return await self._run_openai_compat(user_text, ai)

    async def _run_gemini(self, user_text: str, ai: dict):
        models_try = []
        for m in (ai["model"], *GEMINI_FALLBACKS):
            if m and m not in models_try:
                models_try.append(m)

        contents = []
        for m in self.messages[-6:-1]:
            role = "user" if m["role"] == "user" else "model"
            contents.append({"role": role, "parts": [{"text": m["text"]}]})
        contents.append({"role": "user", "parts": [{"text": user_text}]})
        last_pending = None
        last_err = None

        async with aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=22)) as sess:
            for model_id in models_try:
                url = f"https://generativelanguage.googleapis.com/v1beta/models/{model_id}:generateContent"
                run_contents = list(contents)
                model_rejected = False
                for _ in range(5):
                    payload = {
                        "systemInstruction": {"parts": [{"text": self._system_prompt()}]},
                        "contents": run_contents,
                        "tools": [{"functionDeclarations": TOOL_DECLS}],
                    }
                    async with sess.post(url, headers={"x-goog-api-key": ai["key"]}, json=payload) as resp:
                        data = await resp.json()
                        if resp.status >= 400:
                            msg = (data.get("error") or {}).get("message") or f"HTTP {resp.status}"
                            last_err = RuntimeError(msg)
                            low_m = msg.lower()
                            if resp.status in (400, 404) and any(k in low_m for k in ("no longer available", "not found", "not supported", "deprecated")):
                                model_rejected = True
                                break
                            raise last_err
                    cand = (data.get("candidates") or [{}])[0]
                    parts = (cand.get("content") or {}).get("parts") or []
                    run_contents.append({"role": "model", "parts": parts})
                    calls = [p["functionCall"] for p in parts if isinstance(p, dict) and "functionCall" in p]
                    if not calls:
                        texts = [p.get("text", "") for p in parts if isinstance(p, dict) and "text" in p]
                        return ("\n".join(t for t in texts if t).strip() or "Hecho."), last_pending
                    fn_responses = []
                    for fc in calls:
                        out, pend = await asyncio.get_running_loop().run_in_executor(
                            None, self._run_tool, fc["name"], fc.get("args") or {}
                        )
                        if pend:
                            last_pending = pend
                        fn_responses.append({"functionResponse": {"name": fc["name"], "response": out}})
                    run_contents.append({"role": "user", "parts": fn_responses})
                if not model_rejected:
                    return "Listo.", last_pending
        raise (last_err or RuntimeError("Ningún modelo Gemini compatible respondió."))

    async def _run_openai_compat(self, user_text: str, ai: dict):
        base = ai["url"].rstrip("/") if ai["url"] else "https://api.groq.com/openai/v1"
        url = f"{base}/chat/completions"
        msgs = [{"role": "system", "content": self._system_prompt()}]
        for m in self.messages[-6:-1]:
            msgs.append({"role": m["role"], "content": m["text"]})
        msgs.append({"role": "user", "content": user_text})
        tools = [{"type": "function", "function": t} for t in TOOL_DECLS]
        headers = {"Content-Type": "application/json"}
        if ai["key"]:
            headers["Authorization"] = f"Bearer {ai['key']}"
        last_pending = None

        async with aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=22)) as sess:
            for _ in range(5):
                payload = {"model": ai["model"], "messages": msgs, "tools": tools, "tool_choice": "auto"}
                async with sess.post(url, headers=headers, json=payload) as resp:
                    data = await resp.json()
                    if resp.status >= 400:
                        msg = (data.get("error") or {}).get("message") or f"HTTP {resp.status}"
                        raise RuntimeError(msg)
                msg_out = (data.get("choices") or [{}])[0].get("message") or {}
                msgs.append(msg_out)
                tcalls = msg_out.get("tool_calls") or []
                if not tcalls:
                    return (msg_out.get("content") or "Hecho.").strip(), last_pending
                for tc in tcalls:
                    fn = tc.get("function") or {}
                    try:
                        args = json.loads(fn.get("arguments") or "{}")
                    except Exception:
                        args = {}
                    out, pend = await asyncio.get_running_loop().run_in_executor(None, self._run_tool, fn.get("name", ""), args)
                    if pend:
                        last_pending = pend
                    msgs.append({"role": "tool", "tool_call_id": tc.get("id", "call_1"), "content": json.dumps(out, ensure_ascii=False)})
        return "Listo.", last_pending

    def _execute_local(self, text: str):
        low = text.lower().strip()
        kf = known_folders(self.store)

        # 0. Saludos y charla básica en modo local
        if re.fullmatch(r"(?:hola+|buenas?(?:\s+(?:tardes|noches|d[ií]as))?|hey+|holi+|qu[eé]\s+tal|como\s+estas|c[oó]mo\s+est[aá]s)[!.? ]*", low):
            return "¡Hola! Soy Nega. Puedo crear archivos rápido, limpiar temporales, borrar o mover carpetas con confirmación y abrir o cerrar apps como el Bloc de notas.", None
        if re.fullmatch(r"(?:gracias+|muchas\s+gracias|perfecto|genial|ok+|vale)[!. ]*", low):
            return "¡De nada! Aquí sigo por si necesitas algo más.", None
        if re.search(r"\b(qui[eé]n eres|qu[eé] puedes hacer|que sabes hacer|ayuda)\b", low):
            return "Soy Nega, tu asistente en Windows: creo notas/archivos, limpio `%TEMP%`, busco o borro carpetas con confirmación y abro o cierro programas.", None

        # 0b. Cerrar aplicaciones / pestañas (ej. Bloc de notas descartando cambios)
        if re.search(r"\b(cierra|cierres|cierre|cierrame|ciérrame|cerrar|mata|mates|matar|termina|termines|terminar|finaliza|finalices)\b", low):
            discard = bool(re.search(r"(descart|sin guardar|fuerza|forzar|todo|todas las pesta)", low))
            for cand in ("bloc de notas", "notepad", "chrome", "brave", "edge", "firefox", "vscode", "vs code", "discord", "spotify", "calculadora", "paint", "word", "excel"):
                if cand in low:
                    _ok, msg = _close_app(cand, discard_changes=discard)
                    return msg, None

        # 1. Crear .txt con lista de archivos de una carpeta
        if re.search(r"\b(txt|texto|lista|listado|indice|índice)\b", low) and re.search(
            r"(cada archivo|archivos|contenido|carpeta|directorio|nombre de cada)", low
        ):
            folder = _extract_dir(text, self.store, default_alias="desktop")
            if not folder.exists() or not folder.is_dir():
                return f"No encontré la carpeta `{folder}`.", None
            items = sorted([p for p in folder.iterdir() if p.is_file() and not p.name.startswith(".")], key=lambda x: x.name.lower())
            m_out = re.search(r"(?:llamad[oa]|bautizad[oa]|como)\s+[\"']?([A-Za-z0-9_\-áéíóúñ.]{2,50})[\"']?", text, re.I)
            out_name = m_out.group(1).strip() if m_out else "lista_archivos.txt"
            if out_name.lower() in {"archivo", "txt", "texto", "lista", "listado", "fichero"}:
                out_name = "lista_archivos.txt"
            if not out_name.lower().endswith(".txt"):
                out_name += ".txt"
            out_path = _unique_path(folder / out_name)
            lines = [p.name for p in items if p.name != out_path.name]
            out_path.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
            preview = ", ".join(lines[:6]) + (f" … (+{len(lines) - 6})" if len(lines) > 6 else "")
            return (f"Listo: creé `{out_path.name}` en `{folder}` con {len(lines)} archivo(s): {preview}" if lines else f"Creé `{out_path}` (carpeta vacía)."), None

        # 2. Crear archivo rápido en cualquier ruta / alias
        if re.search(r"\b(crea|crear|creame|créame|haz|hazme|genera|nuevo|nueva|apunta|guarda|escribe)\b", low) and re.search(
            r"\b(archivo|fichero|nota|txt|md|json|bat|ps1|lista|bloc)\b", low
        ):
            folder = _extract_dir(text, self.store, default_alias="desktop")
            folder.mkdir(parents=True, exist_ok=True)
            m_name = re.search(r"(?:llamad[oa]|con el nombre de|con nombre)\s+[\"']?([A-Za-z0-9_\-áéíóúñ.]+(?:\s+[A-Za-z0-9_\-áéíóúñ.]+)?)[\"']?", text, re.I)
            named_files = [n for n in _extract_named_targets(text) if "\\" not in n and "/" not in n]
            fname = m_name.group(1).strip() if m_name else (named_files[0] if named_files else f"nota_{datetime.now().strftime('%H%M%S')}.txt")
            fname = re.split(r"\s+(?:con|en|que|diciendo)\b", fname, 1, flags=re.I)[0].strip()
            if not fname or fname.lower() in {"rapido", "rápido", "archivo", "nota", "nuevo", "texto"}:
                fname = f"nota_{datetime.now().strftime('%H%M%S')}.txt"
            if "." not in Path(fname).name:
                fname += ".txt"
            m_body = re.search(r"(?:con el texto|que diga|contenido|escribiendo|\bcon)\s+[\"']?(.+)[\"']?$", text, re.I)
            body = m_body.group(1).strip().strip("\"'") if m_body else ""
            if body and body.lower().startswith(Path(fname).name.lower()):
                body = ""
            out_path = _unique_path(folder / fname)
            res_w, pend_w = self._write_or_confirm(out_path, body, False)
            if pend_w:
                return f"Crear `{out_path.name}` requiere confirmación por seguridad. Pulsa Confirmar.", pend_w
            if res_w.get("error"):
                return res_w["error"], None
            return f"Archivo creado rápido en: `{out_path}`", None

        # 3. Crear carpeta nueva
        if re.search(r"\b(crea|crear|creame|créame|haz|nueva)\b.*\bcarpeta\b", low):
            folder = _extract_dir(text, self.store, default_alias="desktop")
            m_name = re.search(r"(?:llamada|nombre)\s+[\"']?([A-Za-z0-9_\-áéíóúñ ]{1,60})[\"']?", text, re.I)
            cname = m_name.group(1).strip() if m_name else "Nueva carpeta"
            target = _unique_path(folder / cname)
            target.mkdir(parents=True, exist_ok=True)
            return f"Carpeta creada: `{target}`", None

        # 4. Limpiar Temp / temporales / borrar archivos (resuelve %TEMP% + Descargas)
        if re.search(r"\b(borra|borrar|bórrame|borrame|elimina|eliminar|limpia|limpiar|quita|vac[ií]a)\b", low):
            is_temp_req = bool(re.search(r"\b(temp|temporales|tmp|basura|cach[eé])\b", low))
            if is_temp_req and not any(k in low for k in ("descargas", "downloads", "escritorio", "desktop", "documentos", ":\\")):
                folder = kf["temp"]
                matches = _match_files_in_dir(folder, text, include_all_in_temp=True)
            else:
                folder = _extract_dir(text, self.store, default_alias="downloads")
                matches = _match_files_in_dir(folder, text, include_all_in_temp=(folder == kf["temp"]))
                if not matches and is_temp_req and folder != kf["temp"]:
                    folder = kf["temp"]
                    matches = _match_files_in_dir(folder, text, include_all_in_temp=True)
            if not matches:
                what = "archivos temporales" if is_temp_req else "archivos o carpetas con ese nombre"
                return f"No encontré {what} en `{folder}`.", None
            total = sum((p.stat().st_size for p in matches if p.is_file()), 0)
            sample = ", ".join(p.name for p in matches[:4]) + (f" (+{len(matches) - 4})" if len(matches) > 4 else "")
            pending = {
                "id": uuid.uuid4().hex[:8],
                "action": "delete",
                "title": f"Limpiar {len(matches)} archivo(s) de {folder.name}",
                "summary": f"{sample} ({_fmt_size(total)})",
                "items": matches,
            }
            return f"Encontré {len(matches)} elemento(s) ({_fmt_size(total)}) en `{folder}`. Pulsa Confirmar para enviarlos a la Papelera.", pending

        # 5. Organizar carpeta
        if re.search(r"\b(organiza|ordenar|ordena|clasifica)\b", low):
            folder = _extract_dir(text, self.store, default_alias="downloads")
            if not folder.exists():
                return f"No encuentro `{folder}`.", None
            cat_map = {
                "Imágenes": {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".heic"},
                "Documentos": {".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".txt", ".md", ".csv"},
                "Comprimidos": {".zip", ".rar", ".7z", ".tar", ".gz"},
                "Instaladores": {".exe", ".msi"},
                "Vídeos": {".mp4", ".mov", ".mkv", ".avi"},
                "Audio": {".mp3", ".wav", ".flac", ".m4a"},
            }
            pairs = []
            for p in folder.iterdir():
                if p.is_file() and not p.name.startswith("."):
                    dest_name = next((cat for cat, s in cat_map.items() if p.suffix.lower() in s), "Otros")
                    pairs.append((p, folder / dest_name))
            if not pairs:
                return f"No hay archivos sueltos para organizar en `{folder.name}`.", None
            pending = {
                "id": uuid.uuid4().hex[:8], "action": "organize",
                "title": f"Organizar {len(pairs)} archivos",
                "summary": f"Mover por categorías en {folder.name}",
                "folder": folder, "items": [s for s, _ in pairs], "pairs": pairs,
            }
            return f"Puedo ordenar {len(pairs)} archivo(s) de `{folder.name}` en subcarpetas. ¿Confirmas?", pending

        # 6. Listar / espacio / rutas / abrir / WoL / hora
        if re.search(r"\b(donde|dónde|ruta|carpeta temp)\b", low) and "temp" in low:
            return f"Tu carpeta Temp está en `{kf['temp']}` (y sistema `{kf['win_temp']}`). Pídeme `Limpiar Temp` o `Abre Temp`.", None

        if re.search(r"\b(lista|listar|que hay|qué hay|muestra|ver archivos|busca|peso)\b", low):
            folder = _extract_dir(text, self.store, default_alias="downloads")
            if not folder.exists():
                return f"No encuentro `{folder}`.", None
            items = _match_files_in_dir(folder, text) or sorted([p for p in folder.iterdir() if not p.name.startswith(".")], key=lambda x: x.stat().st_mtime, reverse=True)
            total = sum((p.stat().st_size for p in items if p.is_file()), 0)
            sample = "\n".join(f"• {p.name} ({_fmt_size(p.stat().st_size) if p.is_file() else 'carpeta'})" for p in items[:8])
            return f"`{folder}` · {len(items)} elemento(s) ({_fmt_size(total)}):\n{sample}", None

        if re.search(r"\b(wake|wol|enciende|despierta)\b", low):
            cfg = self.store.config
            mac = (cfg.get("wol_mac") or "").strip() or wol.primary_network_info().get("mac")
            ok, msg = wol.send_magic_packet(mac, broadcast=cfg.get("wol_broadcast") or "255.255.255.255")
            return msg if ok else f"No pude enviar Magic Packet: {msg}", None

        if re.search(r"\b(abre|abrir)\b", low):
            paths = _extract_paths(text, self.store)
            if paths and paths[0].exists():
                ok_o, err_o = _is_allowed_agent_path(paths[0], self.store, write=False)
                if not ok_o:
                    return err_o, None
                if paths[0].is_file() and paths[0].suffix.lower() in _RISKY_WRITE_EXTS:
                    return f"Por seguridad no abro archivos ejecutables o scripts `{paths[0].name}`.", None
                os.startfile(str(paths[0]))
                return f"Abriendo `{paths[0]}`.", None
            app_aliases = {"explorador": "explorer.exe", "calculadora": "calc.exe", "bloc": "notepad.exe", "notas": "notepad.exe", "temp": str(kf["temp"])}
            for k, cmd in app_aliases.items():
                if k in low:
                    os.startfile(cmd)
                    return f"Abriendo {k}.", None

        if re.search(r"\b(espacio libre|disco|almacenamiento)\b", low):
            usage = shutil.disk_usage(str(Path.home().anchor or "C:\\"))
            return f"Disco principal: {_fmt_size(usage.free)} libres de {_fmt_size(usage.total)}.", None

        ai = self._ai_cfg()
        hint_key = "" if (ai["key"] or (ai["provider"] == "custom" and ai["url"])) else "\n💡 Pulsa ⚙ arriba para activar Gemini/Groq gratis y que entienda cualquier orden natural."
        return (
            "Puedo limpiar Temp (`Limpiar Temp`), crear archivos rápido (`Crea un txt llamado ideas en Escritorio`) u organizar carpetas." + hint_key
        ), None

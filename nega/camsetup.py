"""Deja lista la cámara virtual del PC sin abrir OBS ni tocar nada.

En Windows no se puede inventar una webcam sin un controlador, así que Nega usa
la cámara virtual de OBS y la alimenta directamente (OBS no necesita estar
abierto). Aquí se comprueba que existe y, si falta, se intenta arreglar sola:
registrar el filtro si está el archivo, o instalar OBS con winget.
"""
import os
import subprocess
import threading
import time
from pathlib import Path

WINGET_ID = "OBSProject.OBSStudio"
CLSID = "{A3FCE0F5-3493-419F-958A-ABA1250EC20B}"

_DLL_REL = Path("data") / "obs-plugins" / "win-dshow" / "obs-virtualcam-module64.dll"
_OBS_ROOTS = [
    Path(os.environ.get("ProgramFiles", r"C:\Program Files")),
    Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")),
    Path(os.environ.get("ProgramData", r"C:\ProgramData")),
]

_lock = threading.Lock()
_cache = None
_cache_ts = 0.0
_busy = False
_last_error = ""
_last_try = 0.0


def _dll_from_registry():
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, rf"CLSID\{CLSID}\InprocServer32") as k:
            path = winreg.QueryValueEx(k, "")[0]
        return path if path and Path(path).is_file() else ""
    except Exception:
        return ""


def dll_path():
    """Ruta del módulo de cámara virtual de OBS, si está instalado."""
    reg = _dll_from_registry()
    if reg:
        return reg
    for root in _OBS_ROOTS:
        try:
            for cand in root.glob("obs-studio*/" + str(_DLL_REL)):
                if cand.is_file():
                    return str(cand)
        except Exception:
            continue
    return ""


def obs_exe():
    for root in _OBS_ROOTS:
        for name in ("obs-studio/bin/64bit/obs64.exe", "obs-studio/obs64.exe"):
            p = root / name
            if p.is_file():
                return str(p)
    return ""


def _has_winget():
    try:
        out = subprocess.run(["where", "winget"], capture_output=True, text=True, timeout=6,
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        return out.returncode == 0
    except Exception:
        return False


def _test_open():
    """¿Se puede abrir ya la cámara virtual? (dura ~100 ms y la suelta)."""
    try:
        from . import camera
        if not camera.available():
            return False
        import pyvirtualcam
        for backend in ("obs", None):
            try:
                kw = {"width": 320, "height": 180, "fps": 10, "print_fps": False}
                if backend:
                    kw["backend"] = backend
                with pyvirtualcam.Camera(**kw):
                    return True
            except Exception as e:
                low = str(e).lower()
                if any(w in low for w in ("uso", "in use", "busy", "already", "ocupad")):
                    return True
                continue
    except Exception:
        pass
    return False


def status(bridge=None, max_age=30.0):
    """Estado listo/no listo, cacheado para no abrir el dispositivo en cada consulta."""
    global _cache, _cache_ts
    if bridge is not None and getattr(bridge, "active", False):
        return {"ready": True, "device": getattr(bridge, "device", ""), "dll": dll_path(),
                "obs": bool(obs_exe()), "winget": _has_winget(), "busy": _busy,
                "error": "", "note": ""}
    now = time.time()
    with _lock:
        if _cache is not None and (now - _cache_ts) < max_age:
            out = dict(_cache)
            out["busy"] = _busy
            return out
    ready = _test_open()
    dll = dll_path()
    obs = bool(obs_exe())
    if ready:
        note = "Cámara virtual lista"
    elif dll:
        note = "El archivo está pero Windows no lo reconoce: se puede registrar"
    elif obs:
        note = "OBS está instalado pero sin la cámara virtual: reinstala OBS"
    else:
        note = "Falta la cámara virtual (OBS Studio)"
    st = {"ready": ready, "device": "OBS Virtual Camera" if ready else "", "dll": dll,
          "obs": obs, "winget": _has_winget(), "busy": _busy, "error": _last_error, "note": note}
    with _lock:
        _cache = st
        _cache_ts = now
    return dict(st)


def _invalidate():
    global _cache, _cache_ts
    with _lock:
        _cache = None
        _cache_ts = 0.0


def _regsvr(dll):
    """Registra el filtro (sin elevar: si hace falta permiso, falla y se informa)."""
    try:
        r = subprocess.run(["regsvr32", "/s", dll], capture_output=True, text=True, timeout=30,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        return r.returncode == 0
    except Exception:
        return False


def _winget_install():
    try:
        r = subprocess.run(
            ["winget", "install", "--id", WINGET_ID, "-e", "--silent", "--disable-interactivity",
             "--accept-package-agreements", "--accept-source-agreements"],
            capture_output=True, text=True, timeout=900,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        tail = ((r.stdout or "") + (r.stderr or "")).strip().splitlines()[-3:]
        return r.returncode == 0, " · ".join(tail)[:300]
    except Exception as e:
        return False, str(e)[:200]


def provision(auto_install=True):
    """Deja la cámara virtual funcionando. Devuelve el estado final."""
    global _busy, _last_error, _last_try
    with _lock:
        if _busy:
            return status()
        _busy = True
        _last_try = time.time()
    try:
        st = status()
        if st["ready"]:
            return st
        errs = []
        dll = st["dll"]
        if dll:
            _regsvr(dll)
            _invalidate()
            if status()["ready"]:
                return status()
            errs.append("no pude registrar el filtro (hace falta permiso de administrador)")
        if not st["obs"] and auto_install:
            if st["winget"]:
                ok, detail = _winget_install()
                _invalidate()
                st = status()
                if st["ready"]:
                    return st
                errs.append("winget no dejó la cámara lista" + (f": {detail}" if detail else ""))
            else:
                errs.append("no hay winget para instalar OBS")
        elif st["obs"]:
            errs.append("OBS está instalado pero su cámara virtual no responde")
        _last_error = "; ".join(errs)[:300]
        return status()
    finally:
        with _lock:
            _busy = False


def prepare_async(cb=None, auto_install=True):
    """Lanza la preparación en un hilo (para no bloquear el servidor)."""
    def run():
        st = provision(auto_install=auto_install)
        if cb:
            try:
                cb(st)
            except Exception:
                pass
    threading.Thread(target=run, name="nega-camsetup", daemon=True).start()

"""Quita la información de versión de un .exe.

El Administrador de tareas no muestra el nombre del archivo, muestra la descripción que el
ejecutable lleva dentro: por eso al renombrar electron.exe a Nega.exe seguía poniendo «Electron».
Sin ese recurso, Windows usa el nombre del archivo: Nega.exe.

Uso desde consola: python -m nega.winres <ruta.exe>
"""
import ctypes
import sys
from ctypes import wintypes

RT_VERSION = 16
LOAD_LIBRARY_AS_DATAFILE = 0x00000002

_k32 = ctypes.WinDLL("kernel32", use_last_error=True)

_ENUMNAME = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HMODULE, wintypes.LPVOID,
                               wintypes.LPVOID, wintypes.LPARAM)
_ENUMLANG = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HMODULE, wintypes.LPVOID,
                               wintypes.LPVOID, wintypes.LPVOID, wintypes.LPARAM)

_k32.LoadLibraryExW.restype = wintypes.HMODULE
_k32.LoadLibraryExW.argtypes = [wintypes.LPCWSTR, wintypes.HANDLE, wintypes.DWORD]
_k32.FreeLibrary.argtypes = [wintypes.HMODULE]
_k32.BeginUpdateResourceW.restype = wintypes.HANDLE
_k32.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
_k32.UpdateResourceW.restype = wintypes.BOOL
_k32.UpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.LPVOID, wintypes.LPVOID,
                                 wintypes.WORD, wintypes.LPVOID, wintypes.DWORD]
_k32.EndUpdateResourceW.restype = wintypes.BOOL
_k32.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]
_k32.EnumResourceNamesW.argtypes = [wintypes.HMODULE, wintypes.LPVOID, _ENUMNAME, wintypes.LPARAM]
_k32.EnumResourceLanguagesW.argtypes = [wintypes.HMODULE, wintypes.LPVOID, wintypes.LPVOID,
                                        _ENUMLANG, wintypes.LPARAM]
_ver = ctypes.WinDLL("version", use_last_error=True)
_ver.GetFileVersionInfoSizeW.restype = wintypes.DWORD
_ver.GetFileVersionInfoSizeW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(wintypes.DWORD)]


def has_version(path):
    """¿El ejecutable lleva información de versión (la que usa el Administrador de tareas)?"""
    try:
        return bool(_ver.GetFileVersionInfoSizeW(str(path), None))
    except Exception:
        return False


def _as_id(p):
    return ctypes.cast(p, ctypes.c_void_p).value or 0


def strip(path):
    """Borra el recurso de versión. Devuelve True si cambió algo. Nunca lanza."""
    path = str(path)
    hmod = None
    try:
        hmod = _k32.LoadLibraryExW(path, None, LOAD_LIBRARY_AS_DATAFILE)
        if not hmod:
            return False
        names, langs = [], {}

        def on_name(_mod, _typ, name, _lp):
            names.append(_as_id(name))
            return True

        _k32.EnumResourceNamesW(hmod, ctypes.c_void_p(RT_VERSION), _ENUMNAME(on_name), 0)

        for nm in names:
            def on_lang(_mod, _typ, _name, lang, _lp, _nm=nm):
                langs.setdefault(_nm, []).append(_as_id(lang))
                return True
            _k32.EnumResourceLanguagesW(hmod, ctypes.c_void_p(RT_VERSION),
                                        ctypes.c_void_p(nm), _ENUMLANG(on_lang), 0)
    except Exception:
        return False
    finally:
        if hmod:
            try:
                _k32.FreeLibrary(hmod)
            except Exception:
                pass

    if not langs:
        return False
    try:
        hu = _k32.BeginUpdateResourceW(path, False)
        if not hu:
            return False
        for nm, ids in langs.items():
            for lang in ids:
                _k32.UpdateResourceW(hu, ctypes.c_void_p(RT_VERSION), ctypes.c_void_p(nm),
                                     lang & 0xFFFF, None, 0)
        _k32.EndUpdateResourceW(hu, False)
        return True
    except Exception:
        return False


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if not argv:
        print("uso: python -m nega.winres <ruta.exe>")
        return 2
    for p in argv:
        print(("quitada" if strip(p) else "sin cambios") + ": " + p)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

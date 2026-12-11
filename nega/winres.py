"""Recursos del .exe: descripción e icono.

El Administrador de tareas y la barra de tareas no muestran el nombre del archivo: muestran la
descripción y el icono que el ejecutable lleva dentro. Por eso, al renombrar electron.exe a
Nega.exe, seguía diciendo «Electron» y con su icono. Aquí se borra esa descripción (Windows usa
entonces el nombre del archivo) y se le pone el icono de Nega.

Uso desde consola: python -m nega.winres [--icon nega.ico] <ruta.exe>
"""
import ctypes
import struct
import sys
from pathlib import Path
from ctypes import wintypes

RT_ICON = 3
RT_GROUP_ICON = 14
RT_VERSION = 16
LOAD_LIBRARY_AS_DATAFILE = 0x00000002
LANG = 0x0409
MARCA = ".nega-recursos"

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


def _existentes(path):
    """Lista (tipo, nombre, idioma) de los iconos y grupos de iconos que lleva el exe."""
    hmod = None
    out = []
    try:
        hmod = _k32.LoadLibraryExW(str(path), None, LOAD_LIBRARY_AS_DATAFILE)
        if not hmod:
            return out
        for tipo in (RT_ICON, RT_GROUP_ICON):
            nombres = []

            def on_name(_mod, _typ, name, _lp, _n=nombres):
                _n.append(_as_id(name))
                return True

            _k32.EnumResourceNamesW(hmod, ctypes.c_void_p(tipo), _ENUMNAME(on_name), 0)
            for nm in nombres:
                def on_lang(_mod, _typ, _name, lang, _lp, _t=tipo, _n=nm, _o=out):
                    _o.append((_t, _n, _as_id(lang)))
                    return True
                _k32.EnumResourceLanguagesW(hmod, ctypes.c_void_p(tipo),
                                            ctypes.c_void_p(nm), _ENUMLANG(on_lang), 0)
    except Exception:
        return out
    finally:
        if hmod:
            try:
                _k32.FreeLibrary(hmod)
            except Exception:
                pass
    return out


def _imagenes(ico):
    data = Path(ico).read_bytes()
    _res, tipo, cuenta = struct.unpack_from("<HHH", data, 0)
    if tipo != 1:
        raise ValueError("no es un .ico")
    out = []
    for i in range(cuenta):
        w, h, colores, _r, planos, bpp, tam, off = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        out.append((w or 256, h or 256, colores, planos, bpp, data[off:off + tam]))
    return out


def set_icon(path, ico):
    """Pone el icono del .ico en el ejecutable (es el que enseñan la barra y el Administrador de tareas)."""
    path, ico = str(path), str(ico)
    try:
        imgs = _imagenes(ico)
    except Exception:
        return False
    if not imgs:
        return False
    viejos = _existentes(path)
    try:
        hu = _k32.BeginUpdateResourceW(path, False)
        if not hu:
            return False
        for tipo, nm, lang in viejos:
            _k32.UpdateResourceW(hu, ctypes.c_void_p(tipo), ctypes.c_void_p(nm),
                                 lang & 0xFFFF, None, 0)
        for idx, (w, h, _c, planos, bpp, blob) in enumerate(imgs, start=1):
            _k32.UpdateResourceW(hu, ctypes.c_void_p(RT_ICON), ctypes.c_void_p(idx), LANG,
                                 blob, len(blob))
        grupo = struct.pack("<HHH", 0, 1, len(imgs))
        for idx, (w, h, colores, planos, bpp, blob) in enumerate(imgs, start=1):
            grupo += struct.pack("<BBBBHHIH", w & 0xFF, h & 0xFF, colores, 0, planos, bpp,
                                 len(blob), idx)
        _k32.UpdateResourceW(hu, ctypes.c_void_p(RT_GROUP_ICON), ctypes.c_void_p(1), LANG,
                             grupo, len(grupo))
        return bool(_k32.EndUpdateResourceW(hu, False))
    except Exception:
        return False


def _marca(exe):
    return Path(exe).parent / MARCA


def _firma(exe):
    """Tamaño y fecha del exe: si cambian, hay que volver a mirarlo."""
    st = Path(exe).stat()
    return f"{st.st_size}:{st.st_mtime_ns}"


def listo(exe, ico=None):
    """¿Este mismo archivo ya está preparado? No abre el exe (200 MB al arrancar)."""
    try:
        if ico and not Path(ico).is_file():
            return False
        marca = _marca(exe)
        if not marca.exists():
            return False
        return marca.read_text(encoding="utf-8").strip() == _firma(exe)
    except Exception:
        return False


def necesita(exe, ico=None):
    """¿Hay que tocar todavía este ejecutable?"""
    return has_version(exe) or (bool(ico) and not listo(exe, ico))


def preparar(exe, ico=None):
    """Descripción fuera e icono de Nega dentro. Devuelve True si cambió algo."""
    hecho = False
    try:
        if has_version(exe):
            hecho = strip(exe) or hecho
        if ico:
            # Se llama solo cuando la firma no cuadra: el exe es nuevo o es el primer
            # arranque. El icono se vuelve a poner y se apunta la firma nueva.
            if set_icon(exe, ico):
                hecho = True
                try:
                    _marca(exe).write_text(_firma(exe), encoding="utf-8")
                except Exception:
                    pass
    except Exception:
        pass
    return hecho


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    ico = None
    if "--icon" in argv:
        i = argv.index("--icon")
        try:
            ico = argv[i + 1]
            del argv[i:i + 2]
        except IndexError:
            pass
    if not argv:
        print("uso: python -m nega.winres [--icon nega.ico] <ruta.exe>")
        return 2
    for p in argv:
        print(("tocado" if preparar(p, ico) else "sin cambios") + ": " + p)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

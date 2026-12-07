"""Uso de GPU y actividad del disco como los da el Administrador de tareas (contadores PDH de Windows).

- GPU: «\\GPU Engine(*)\\Utilization Percentage». Se suma por tipo de motor (3D, Copy, VideoDecode...)
  y se queda el mayor, igual que la cifra de GPU del Administrador de tareas. Vale para NVIDIA, AMD e Intel.
- Disco: «\\PhysicalDisk(*)\\% Idle Time». Actividad = 100 - inactividad del disco más ocupado.

Una sola consulta PDH abierta para todo el proceso; cada lectura compara con la anterior, así que la
primera devuelve None. Sin procesos externos ni PowerShell.
"""
import ctypes
import ctypes.wintypes as wt
import re
import threading

PDH_FMT_DOUBLE = 0x00000200
PDH_FMT_NOCAP100 = 0x00008000
PDH_MORE_DATA = 0x800007D2


class _FMT(ctypes.Structure):
    _fields_ = [("CStatus", wt.DWORD), ("doubleValue", ctypes.c_double)]


class _ITEM(ctypes.Structure):
    _fields_ = [("szName", wt.LPWSTR), ("FmtValue", _FMT)]


_lock = threading.Lock()
_q = None
_ctr = {}
_ok = None
_starting = False
_pdh = None
_ENG = re.compile(r"engtype_([A-Za-z0-9]+)")


def _init():
    global _q, _ok, _pdh
    if _ok is not None:
        return _ok
    try:
        _pdh = ctypes.WinDLL("pdh")
        _pdh.PdhOpenQueryW.argtypes = (wt.LPCWSTR, ctypes.c_size_t, ctypes.POINTER(wt.HANDLE))
        _pdh.PdhAddEnglishCounterW.argtypes = (wt.HANDLE, wt.LPCWSTR, ctypes.c_size_t, ctypes.POINTER(wt.HANDLE))
        _pdh.PdhCollectQueryData.argtypes = (wt.HANDLE,)
        for f in ("PdhOpenQueryW", "PdhAddEnglishCounterW", "PdhCollectQueryData", "PdhGetFormattedCounterArrayW"):
            getattr(_pdh, f).restype = wt.DWORD
        _pdh.PdhGetFormattedCounterArrayW.argtypes = (wt.HANDLE, wt.DWORD, ctypes.POINTER(wt.DWORD),
                                                     ctypes.POINTER(wt.DWORD), ctypes.c_void_p)
        q = wt.HANDLE()
        if _pdh.PdhOpenQueryW(None, 0, ctypes.byref(q)) != 0:
            _ok = False
            return _ok
        for key, path in (("gpu", r"\GPU Engine(*)\Utilization Percentage"),
                          ("disk", r"\PhysicalDisk(*)\% Idle Time")):
            h = wt.HANDLE()
            if _pdh.PdhAddEnglishCounterW(q, path, 0, ctypes.byref(h)) == 0:
                _ctr[key] = h
        _q = q
        _pdh.PdhCollectQueryData(_q)
        _ok = bool(_ctr)
        if _ok:
            import time
            time.sleep(0.25)   # la primera lectura necesita dos muestras separadas
    except Exception:
        _ok = False
    return _ok


def _array(h):
    size, count = wt.DWORD(0), wt.DWORD(0)
    fmt = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100
    r = _pdh.PdhGetFormattedCounterArrayW(h, fmt, ctypes.byref(size), ctypes.byref(count), None)
    if r != PDH_MORE_DATA or not size.value:
        return []
    buf = ctypes.create_string_buffer(size.value)
    if _pdh.PdhGetFormattedCounterArrayW(h, fmt, ctypes.byref(size), ctypes.byref(count), buf) != 0:
        return []
    items = ctypes.cast(buf, ctypes.POINTER(_ITEM))
    return [(items[i].szName or "", items[i].FmtValue.doubleValue)
            for i in range(count.value) if items[i].FmtValue.CStatus in (0, 1)]


def sample():
    """{"gpu": %, "diskBusy": %} con lo que se pueda leer; {} si Windows no da los contadores."""
    if _ok is None:
        # abrir los contadores tarda ~1 s: se hace aparte para no retrasar el arranque de Nega
        global _starting
        if not _starting:
            _starting = True
            threading.Thread(target=lambda: _lock.acquire() and (_init(), _lock.release()), daemon=True).start()
        return {}
    with _lock:
        if not _ok:
            return {}
        try:
            if _pdh.PdhCollectQueryData(_q) != 0:
                return {}
            out = {}
            if "gpu" in _ctr:
                by_type = {}
                for name, v in _array(_ctr["gpu"]):
                    m = _ENG.search(name)
                    t = m.group(1) if m else "other"
                    by_type[t] = by_type.get(t, 0.0) + max(0.0, v)
                if by_type:
                    out["gpu"] = int(round(min(100.0, max(by_type.values()))))
            if "disk" in _ctr:
                busy = [100.0 - v for name, v in _array(_ctr["disk"]) if name != "_Total"]
                if busy:
                    out["diskBusy"] = int(round(min(100.0, max(0.0, max(busy)))))
            return out
        except Exception:
            return {}

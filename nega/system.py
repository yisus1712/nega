"""Estado del PC, energía, brillo, GPU/red, color, captura de pantalla e IPs."""
import ctypes
import ctypes.wintypes as wt
import io
import os
import shutil
import socket
import subprocess
import threading
import time
from pathlib import Path

import psutil

try:
    from PIL import Image, ImageGrab
    HAVE_PIL = True
except Exception:  # pragma: no cover
    HAVE_PIL = False

psutil.cpu_percent(None)
_boot = psutil.boot_time()
_sys_lock = threading.Lock()
_net_prev = {"t": time.time(), "rx": 0, "tx": 0}
try:
    _nc0 = psutil.net_io_counters()
    _net_prev["rx"], _net_prev["tx"] = _nc0.bytes_recv, _nc0.bytes_sent
except Exception:
    pass

_gpu_cache = {"t": 0.0, "val": None}
_NVSMI = shutil.which("nvidia-smi") or (r"C:\Windows\System32\nvidia-smi.exe" if os.path.isfile(r"C:\Windows\System32\nvidia-smi.exe") else None)


def _gpu_info():
    now = time.time()
    if now - _gpu_cache["t"] < 3.5:
        return _gpu_cache["val"]
    val = None
    if _NVSMI:
        try:
            out = subprocess.check_output(
                [_NVSMI, "--query-gpu=utilization.gpu,temperature.gpu", "--format=csv,noheader,nounits"],
                stderr=subprocess.DEVNULL, timeout=0.8,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            ).decode("utf-8", "ignore").strip().splitlines()
            if out and "," in out[0]:
                u, t = [x.strip() for x in out[0].split(",")[:2]]
                val = {"pct": int(float(u)), "temp": int(float(t))}
        except Exception:
            val = None
    _gpu_cache.update(t=now, val=val)
    return val


def stats(include_gpu=True):
    vm = psutil.virtual_memory()
    now = time.time()
    down_bps = up_bps = 0
    try:
        nc = psutil.net_io_counters()
        dt = max(0.2, now - _net_prev["t"])
        down_bps = max(0, round((nc.bytes_recv - _net_prev["rx"]) / dt))
        up_bps = max(0, round((nc.bytes_sent - _net_prev["tx"]) / dt))
        _net_prev.update(t=now, rx=nc.bytes_recv, tx=nc.bytes_sent)
    except Exception:
        pass
    out = {
        "host": socket.gethostname(),
        "cpu": psutil.cpu_percent(None),
        "ram": vm.percent,
        "ramUsed": round(vm.used / 2**30, 1),
        "ramTotal": round(vm.total / 2**30, 1),
        "netDown": down_bps,
        "netUp": up_bps,
        "uptime": int(now - _boot),
    }
    if include_gpu:
        gpu = _gpu_info()
        if gpu:
            out["gpu"] = gpu["pct"]
            out["gpuTemp"] = gpu["temp"]
    # GPU (cualquier marca) y actividad del disco, como el Administrador de tareas (~2 ms)
    try:
        from . import perfmon
        pm = perfmon.sample()
        if "gpu" in pm and "gpu" not in out:
            out["gpu"] = pm["gpu"]
        if "diskBusy" in pm:
            out["diskBusy"] = pm["diskBusy"]
    except Exception:
        pass
    try:
        b = psutil.sensors_battery()
        if b:
            bat = {"percent": round(b.percent), "plugged": bool(b.power_plugged)}
            if not b.power_plugged and isinstance(b.secsleft, (int, float)) and 0 < b.secsleft < 86400:
                bat["secsLeft"] = int(b.secsleft)
            out["battery"] = bat
    except Exception:
        pass
    try:
        drv = os.environ.get("SystemDrive", "C:")
        d = psutil.disk_usage(drv + "\\")
        out["disk"] = d.percent
        out["diskFree"] = int(d.free)
        out["diskDrive"] = drv
    except Exception:
        pass
    return out


_bright_cache = {"t": 0.0, "val": None}


class _PHYSICAL_MONITOR(ctypes.Structure):
    _fields_ = [("hPhysicalMonitor", wt.HANDLE), ("szPhysicalMonitorDescription", wt.WCHAR * 128)]


def _ddc_brightness(target_pct=None):
    """Lee o ajusta el brillo por DDC/CI (monitores externos DisplayPort/HDMI). Devuelve % o None."""
    try:
        dxva2 = ctypes.WinDLL("dxva2", use_last_error=True)
        u32 = ctypes.WinDLL("user32", use_last_error=True)
        dxva2.GetNumberOfPhysicalMonitorsFromHMONITOR.argtypes = (wt.HMONITOR, ctypes.POINTER(wt.DWORD))
        dxva2.GetNumberOfPhysicalMonitorsFromHMONITOR.restype = wt.BOOL
        dxva2.GetPhysicalMonitorsFromHMONITOR.argtypes = (wt.HMONITOR, wt.DWORD, ctypes.c_void_p)
        dxva2.GetPhysicalMonitorsFromHMONITOR.restype = wt.BOOL
        dxva2.DestroyPhysicalMonitors.argtypes = (wt.DWORD, ctypes.c_void_p)
        dxva2.DestroyPhysicalMonitors.restype = wt.BOOL
        dxva2.GetMonitorBrightness.argtypes = (wt.HANDLE, ctypes.POINTER(wt.DWORD), ctypes.POINTER(wt.DWORD), ctypes.POINTER(wt.DWORD))
        dxva2.GetMonitorBrightness.restype = wt.BOOL
        dxva2.SetMonitorBrightness.argtypes = (wt.HANDLE, wt.DWORD)
        dxva2.SetMonitorBrightness.restype = wt.BOOL
    except Exception:
        return None
    vals = []
    MONITORENUMPROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HMONITOR, wt.HDC, ctypes.POINTER(wt.RECT), wt.LPARAM)

    def _cb(hmon, _hdc, _rect, _lp):
        cnt = wt.DWORD(0)
        if dxva2.GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, ctypes.byref(cnt)) and cnt.value > 0:
            arr = (_PHYSICAL_MONITOR * cnt.value)()
            if dxva2.GetPhysicalMonitorsFromHMONITOR(hmon, cnt.value, arr):
                try:
                    for i in range(cnt.value):
                        h = arr[i].hPhysicalMonitor
                        mn, cur, mx = wt.DWORD(), wt.DWORD(), wt.DWORD()
                        if dxva2.GetMonitorBrightness(h, ctypes.byref(mn), ctypes.byref(cur), ctypes.byref(mx)) and mx.value > mn.value:
                            if target_pct is not None:
                                raw = mn.value + round((max(0, min(100, int(target_pct))) / 100.0) * (mx.value - mn.value))
                                if dxva2.SetMonitorBrightness(h, raw):
                                    vals.append(int(target_pct))
                            else:
                                pct = round(((cur.value - mn.value) / (mx.value - mn.value)) * 100)
                                vals.append(max(0, min(100, pct)))
                finally:
                    dxva2.DestroyPhysicalMonitors(cnt.value, arr)
        return True

    u32.EnumDisplayMonitors(None, None, MONITORENUMPROC(_cb), 0)
    return vals[0] if vals else None


def brightness():
    now = time.time()
    with _sys_lock:
        ttl = 8.0 if _bright_cache["val"] is not None else 25.0
        if now - _bright_cache["t"] < ttl and _bright_cache["t"] > 0:
            return _bright_cache["val"]
    val = _ddc_brightness(None)
    if val is None:
        try:
            out = subprocess.check_output(
                ["powershell", "-NoProfile", "-WindowStyle", "Hidden", "-Command",
                 "(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -EA 0 | Select -First 1).CurrentBrightness"],
                stderr=subprocess.DEVNULL, timeout=1.5,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            ).decode("utf-8", "ignore").strip()
            if out.isdigit():
                val = max(0, min(100, int(out)))
        except Exception:
            val = None
    with _sys_lock:
        _bright_cache.update(t=now, val=val)
    return val


_bright_q = {"target": None, "busy": False, "method": None}
_bright_cv = threading.Condition()


def _bright_worker():
    while True:
        with _bright_cv:
            while _bright_q["target"] is None:
                _bright_cv.wait()
            v = _bright_q["target"]
            _bright_q["target"] = None
        try:
            _apply_brightness(v)
        except Exception:
            pass


def set_brightness_async(pct):
    """Arrastrar el deslizador manda muchos valores: solo se aplica el último y nunca se encolan
    (antes cada valor lanzaba PowerShell + DDC en serie y el brillo iba "a tirones")."""
    v = max(0, min(100, int(pct)))
    with _sys_lock:
        _bright_cache.update(t=time.time(), val=v)
    with _bright_cv:
        if not _bright_q["busy"]:
            _bright_q["busy"] = True
            threading.Thread(target=_bright_worker, daemon=True, name="brillo").start()
        _bright_q["target"] = v
        _bright_cv.notify()
    return True


def set_brightness(pct):
    return _apply_brightness(pct)


def _apply_brightness(pct):
    v = max(0, min(100, int(pct)))
    # recordamos qué método funciona en este PC para no pagar el otro en cada cambio
    if _bright_q["method"] in (None, "ddc"):
        ddc_ok = _ddc_brightness(v) is not None
        if ddc_ok:
            _bright_q["method"] = "ddc"
            with _sys_lock:
                _bright_cache.update(t=time.time(), val=v)
            return True
    else:
        ddc_ok = False
    wmi_ok = False
    try:
        res = subprocess.run(
            ["powershell", "-NoProfile", "-WindowStyle", "Hidden", "-Command",
             f"(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -EA 0 | Select -First 1).WmiSetBrightness(1,{v})"],
            capture_output=True, timeout=1.5,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        wmi_ok = (res.returncode == 0)
    except Exception:
        wmi_ok = False
    ok = ddc_ok or wmi_ok
    if wmi_ok and _bright_q["method"] is None:
        _bright_q["method"] = "wmi"
    if ok:
        with _sys_lock:
            _bright_cache.update(t=time.time(), val=v)
    return ok


_SCHEMES = {
    "battery": "a1841308-3541-4fab-bc81-f71556f20b4a",
    "balanced": "381b4222-f694-41f0-9685-ff5bb260df2e",
    "performance": "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
}
_pow_cache = {"t": 0.0, "mode": "balanced"}


def power_mode():
    now = time.time()
    if now - _pow_cache["t"] < 6.0:
        return _pow_cache["mode"]
    mode = _pow_cache["mode"]
    try:
        out = subprocess.check_output(
            ["powercfg", "/getactivescheme"], stderr=subprocess.DEVNULL, timeout=1.0,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        ).decode("utf-8", "ignore").lower()
        for k, guid in _SCHEMES.items():
            if guid in out:
                mode = k
                break
    except Exception:
        pass
    _pow_cache.update(t=now, mode=mode)
    return mode


def set_power_mode(mode):
    guid = _SCHEMES.get(mode)
    if not guid:
        return False
    try:
        res = subprocess.run(
            ["powercfg", "/setactive", guid], capture_output=True, timeout=1.5,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if res.returncode != 0:
            return False
        with _sys_lock:
            _pow_cache.update(t=time.time(), mode=mode)
        return True
    except Exception:
        return False


def cycle_power_mode():
    order = ["battery", "balanced", "performance"]
    cur = power_mode()
    idx = order.index(cur) if cur in order else 1
    for step in range(1, 4):
        cand = order[(idx + step) % 3]
        if set_power_mode(cand):
            return cand
    return cur


def key_locks():
    u32 = ctypes.windll.user32
    return {
        "caps": bool(u32.GetKeyState(0x14) & 1),
        "num": bool(u32.GetKeyState(0x90) & 1),
        "scroll": bool(u32.GetKeyState(0x91) & 1),
    }


def color_under_cursor():
    u32 = ctypes.windll.user32
    gdi = ctypes.windll.gdi32
    pt = wt.POINT()
    if not u32.GetCursorPos(ctypes.byref(pt)):
        return None
    hdc = u32.GetDC(None)
    if not hdc:
        return None
    try:
        c = gdi.GetPixel(hdc, pt.x, pt.y)
    finally:
        u32.ReleaseDC(None, hdc)
    if c == -1:
        return None
    r, g, b = c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF
    return {"hex": f"#{r:02X}{g:02X}{b:02X}", "rgb": f"{r}, {g}, {b}", "r": r, "g": g, "b": b}


def nightlight_active():
    try:
        import winreg
        p = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, p) as k:
            data, _ = winreg.QueryValueEx(k, "Data")
            if isinstance(data, (bytes, bytearray)) and len(data) > 18:
                return data[18] == 0x15
    except Exception:
        pass
    return False


def _enable_shutdown_privilege():
    """SetSuspendState y ExitWindowsEx exigen el privilegio SeShutdownPrivilege activo en el proceso."""
    try:
        from ctypes import wintypes
        adv, k32 = ctypes.windll.advapi32, ctypes.windll.kernel32

        class LUID(ctypes.Structure):
            _fields_ = [("LowPart", wintypes.DWORD), ("HighPart", wintypes.LONG)]

        class TP(ctypes.Structure):
            _fields_ = [("Count", wintypes.DWORD), ("Luid", LUID), ("Attr", wintypes.DWORD)]

        tok = wintypes.HANDLE()
        k32.GetCurrentProcess.restype = wintypes.HANDLE
        if not adv.OpenProcessToken(k32.GetCurrentProcess(), 0x0020 | 0x0008, ctypes.byref(tok)):
            return False
        luid = LUID()
        ok = adv.LookupPrivilegeValueW(None, "SeShutdownPrivilege", ctypes.byref(luid))
        if ok:
            tp = TP(1, luid, 0x2)
            ok = adv.AdjustTokenPrivileges(tok, False, ctypes.byref(tp), 0, None, None)
        k32.CloseHandle(tok)
        return bool(ok)
    except Exception:
        return False


def power(action, now=False):
    """now=True: desde el PC (menú Inicio), sin la cuenta atrás de 10 s pensada para el móvil."""
    cflags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    wait = "0" if now else "10"
    if action == "lock":
        ctypes.windll.user32.LockWorkStation()
    elif action == "sleep":
        _enable_shutdown_privilege()
        ok = False
        try:
            ok = bool(ctypes.windll.powrprof.SetSuspendState(0, 0, 0))
        except Exception:
            ok = False
        if not ok:
            # último recurso: el mismo comando que usa Windows (puede hibernar si así está configurado)
            subprocess.Popen(["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"], creationflags=cflags)
    elif action == "hibernate":
        _enable_shutdown_privilege()
        try:
            ctypes.windll.powrprof.SetSuspendState(1, 0, 0)
        except Exception:
            subprocess.Popen(["shutdown", "/h"], creationflags=cflags)
    elif action == "screenoff":
        ctypes.windll.user32.PostMessageW(0xFFFF, 0x0112, 0xF170, 2)
    elif action == "signout":
        subprocess.Popen(["shutdown", "/l"], creationflags=cflags)
    elif action == "restart":
        args = ["shutdown", "/r", "/t", wait]
        if not now:
            args += ["/c", "Nega: reinicio pedido desde el móvil"]
        subprocess.Popen(args, creationflags=cflags)
    elif action == "shutdown":
        args = ["shutdown", "/s", "/t", wait]
        if not now:
            args += ["/c", "Nega: apagado pedido desde el móvil"]
        subprocess.Popen(args, creationflags=cflags)
    elif action == "cancel":
        subprocess.Popen(["shutdown", "/a"], creationflags=cflags)
    else:
        raise ValueError(action)


def screenshot(width=1100, quality=60):
    if not HAVE_PIL:
        return None
    img = ImageGrab.grab()
    w, h = img.size
    if w > width:
        img = img.resize((width, int(h * width / w)))
    buf = io.BytesIO()
    img.convert("RGB").save(buf, "JPEG", quality=quality)
    return buf.getvalue(), (w, h)


_frame_prev = {"sig": None}


def screen_frame(width=1280, quality=62, force=False):
    """Fotograma para ver la pantalla en el móvil en directo. Devuelve bytes JPEG, o None si la
    pantalla no ha cambiado desde el anterior (así no se manda nada y no se gasta CPU en comprimir)."""
    if not HAVE_PIL:
        return None
    img = ImageGrab.grab()
    sig = img.resize((96, 54), Image.NEAREST).tobytes()
    if not force and sig == _frame_prev["sig"]:
        return None
    _frame_prev["sig"] = sig
    w, h = img.size
    if w > width:
        img = img.resize((width, max(1, int(h * width / w))), Image.BILINEAR, reducing_gap=2.0)
    buf = io.BytesIO()
    img.convert("RGB").save(buf, "JPEG", quality=quality, optimize=False)
    return buf.getvalue()


def screenshot_to_shelf(shelf_dir=None):
    if not HAVE_PIL:
        return None
    img = ImageGrab.grab(all_screens=True)
    name = f"Captura-{time.strftime('%Y%m%d-%H%M%S')}.png"
    pics = Path.home() / "Pictures" / "Screenshots"
    pics.mkdir(parents=True, exist_ok=True)
    out_pic = pics / name
    img.save(out_pic, "PNG")
    dest = out_pic
    if shelf_dir:
        sd = Path(shelf_dir)
        sd.mkdir(parents=True, exist_ok=True)
        dest = sd / name
        shutil.copy2(out_pic, dest)
    return {"name": name, "path": str(dest), "pic": str(out_pic)}


_media_info_cache = {}


def media_file_info(path):
    try:
        p = Path(path)
        st = p.stat()
        key = (str(p), st.st_mtime_ns, st.st_size)
        if key in _media_info_cache:
            return _media_info_cache[key]
        ext = p.suffix.lower()
        sz = st.st_size
        sz_s = f"{sz / 1048576:.1f} MB" if sz >= 1048576 else f"{max(1, sz // 1024)} KB"
        res = sz_s
        if HAVE_PIL and ext in (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"):
            with Image.open(p) as im:
                res = f"{im.width}×{im.height} · {sz_s}"
        if len(_media_info_cache) > 256:
            _media_info_cache.clear()
        _media_info_cache[key] = res
        return res
    except Exception:
        return ""


def displays():
    """Lista los monitores conectados con resolución, posición y marca de principal."""
    out = []
    try:
        u32 = ctypes.windll.user32
        class MONITORINFOEXW(ctypes.Structure):
            _fields_ = [
                ("cbSize", wt.DWORD),
                ("rcMonitor", wt.RECT),
                ("rcWork", wt.RECT),
                ("dwFlags", wt.DWORD),
                ("szDevice", wt.WCHAR * 32),
            ]
        PROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HANDLE, wt.HDC, ctypes.POINTER(wt.RECT), wt.LPARAM)
        def _cb(hmon, _hdc, _rc, _lp):
            mi = MONITORINFOEXW()
            mi.cbSize = ctypes.sizeof(MONITORINFOEXW)
            if u32.GetMonitorInfoW(hmon, ctypes.byref(mi)):
                r = mi.rcMonitor
                idx = len(out)
                out.append({
                    "id": f"disp:{idx}",
                    "name": f"Pantalla {idx + 1}",
                    "x": int(r.left), "y": int(r.top),
                    "width": int(r.right - r.left), "height": int(r.bottom - r.top),
                    "primary": bool(mi.dwFlags & 1),
                })
            return True
        u32.EnumDisplayMonitors(None, None, PROC(_cb), 0)
    except Exception:
        pass
    if not out:
        try:
            u32 = ctypes.windll.user32
            out.append({"id": "disp:0", "name": "Pantalla 1", "x": 0, "y": 0,
                        "width": int(u32.GetSystemMetrics(0)), "height": int(u32.GetSystemMetrics(1)), "primary": True})
        except Exception:
            out.append({"id": "disp:0", "name": "Pantalla 1", "x": 0, "y": 0, "width": 1920, "height": 1080, "primary": True})
    return out


def local_ips():
    ips = []
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(("10.255.255.255", 1))
        ips.append(s.getsockname()[0])
        s.close()
    except Exception:
        pass
    for name, addrs in psutil.net_if_addrs().items():
        low = name.lower()
        if any(x in low for x in ("vethernet", "virtual", "vmware", "virtualbox", "loopback", "wsl", "hyper-v", "docker", "tailscale", "zerotier", "wireguard")):
            continue
        for a in addrs:
            if a.family == socket.AF_INET and not a.address.startswith(("127.", "169.254.")):
                if a.address not in ips:
                    ips.append(a.address)
    return ips or ["127.0.0.1"]


def open_path(path):
    os.startfile(str(path))


def open_url(url, browser=""):
    """Abre una URL de forma fiable en Windows (y en Brave si se pide).

    os.startfile usa el navegador predeterminado y funciona aunque webbrowser
    no encuentre un navegador registrado, que era lo que dejaba el lanzador
    mudo en algunos equipos.
    """
    url = str(url or "").strip()
    if not url.startswith(("http://", "https://")):
        return False
    if str(browser or "").lower() == "brave":
        cands = [
            shutil.which("brave"),
            os.path.join(os.environ.get("PROGRAMFILES", r"C:\Program Files"), r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            os.path.join(os.environ.get("PROGRAMFILES(X86)", r"C:\Program Files (x86)"), r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            os.path.join(os.environ.get("LOCALAPPDATA", ""), r"BraveSoftware\Brave-Browser\Application\brave.exe"),
        ]
        exe = next((c for c in cands if c and os.path.isfile(c)), None)
        if exe:
            subprocess.Popen([exe, url])
            return True
    try:
        os.startfile(url)
        return True
    except OSError:
        pass
    try:
        import webbrowser
        return bool(webbrowser.open(url))
    except Exception:
        return False


class _LASTINPUTINFO(ctypes.Structure):
    _fields_ = [("cbSize", wt.UINT), ("dwTime", wt.DWORD)]


def idle_seconds():
    """Segundos desde el último toque de teclado o ratón (0 si no se puede saber)."""
    try:
        info = _LASTINPUTINFO()
        info.cbSize = ctypes.sizeof(_LASTINPUTINFO)
        if not ctypes.windll.user32.GetLastInputInfo(ctypes.byref(info)):
            return 0.0
        now = ctypes.windll.kernel32.GetTickCount64()
        return max(0.0, (now - int(info.dwTime)) / 1000.0)
    except Exception:
        return 0.0

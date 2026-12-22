"""Barra de tareas de Nega: ventanas abiertas, apps fijadas, y ocultar/devolver la de Windows."""
import ctypes
import ctypes.wintypes as wt
import os
import re
from pathlib import Path

import psutil

from .paths import DATA_DIR

u32 = ctypes.WinDLL("user32", use_last_error=True)
dwm = ctypes.WinDLL("dwmapi")
sh32 = ctypes.WinDLL("shell32")

WNDENUMPROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
u32.EnumWindows.argtypes = (WNDENUMPROC, wt.LPARAM)
u32.GetWindowTextLengthW.argtypes = (wt.HWND,)
u32.GetWindowTextW.argtypes = (wt.HWND, wt.LPWSTR, ctypes.c_int)
u32.IsWindowVisible.argtypes = (wt.HWND,)
u32.GetWindow.argtypes = (wt.HWND, wt.UINT)
u32.GetWindow.restype = wt.HWND
u32.GetWindowLongW.argtypes = (wt.HWND, ctypes.c_int)
u32.GetWindowThreadProcessId.argtypes = (wt.HWND, ctypes.POINTER(wt.DWORD))
u32.GetForegroundWindow.restype = wt.HWND
u32.IsIconic.argtypes = (wt.HWND,)
u32.ShowWindow.argtypes = (wt.HWND, ctypes.c_int)
u32.SetForegroundWindow.argtypes = (wt.HWND,)
u32.PostMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
u32.EndTask.argtypes = (wt.HWND, wt.BOOL, wt.BOOL)
u32.FindWindowW.argtypes = (wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowW.restype = wt.HWND
u32.FindWindowExW.argtypes = (wt.HWND, wt.HWND, wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowExW.restype = wt.HWND
u32.GetClassNameW.argtypes = (wt.HWND, wt.LPWSTR, ctypes.c_int)
u32.SetWindowPos.argtypes = (wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT)
u32.ShowWindowAsync.argtypes = (wt.HWND, ctypes.c_int)
u32.BringWindowToTop.argtypes = (wt.HWND,)
u32.AttachThreadInput.argtypes = (wt.DWORD, wt.DWORD, wt.BOOL)
u32.SwitchToThisWindow.argtypes = (wt.HWND, wt.BOOL)
u32.PrintWindow.argtypes = (wt.HWND, wt.HDC, wt.UINT)
u32.AllowSetForegroundWindow.argtypes = (wt.DWORD,)
u32.IsWindow.argtypes = (wt.HWND,)
u32.GetDpiForSystem.restype = wt.UINT
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.GetCurrentThreadId.restype = wt.DWORD
dwm.DwmGetWindowAttribute.argtypes = (wt.HWND, wt.DWORD, ctypes.c_void_p, wt.DWORD)

_EXPLORER_TRAY = [0]


def explorer_tray_wnd():
    """La barra principal de Explorer (Shell_TrayWnd de explorer.exe).

    FindWindow("Shell_TrayWnd") devuelve la primera ventana de esa clase en orden Z; con el receptor
    de iconos de bandeja de NEGA (nega.traytap) activo esa sería la ventana invisible del receptor.
    Todo lo que NEGA hace con la barra de Windows (ocultar, restaurar, leer botones) va a la de Explorer."""
    h = _EXPLORER_TRAY[0]
    if h and u32.IsWindow(h):
        buf = ctypes.create_unicode_buffer(32)
        u32.GetClassNameW(h, buf, 32)
        if buf.value == "Shell_TrayWnd":
            return h
    h = None
    while True:
        h = u32.FindWindowExW(None, h, "Shell_TrayWnd", None)
        if not h:
            _EXPLORER_TRAY[0] = 0
            return 0
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        try:
            name = psutil.Process(pid.value).name().lower()
        except Exception:
            name = ""
        if name == "explorer.exe":
            _EXPLORER_TRAY[0] = h
            return h


GW_OWNER, GWL_EXSTYLE = 4, -20
WS_EX_TOOLWINDOW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE = 0x80, 0x40000, 0x08000000
DWMWA_CLOAKED = 14
SW_RESTORE, SW_MINIMIZE, SW_HIDE, SW_SHOW = 9, 6, 0, 5
SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE, SWP_SHOWWINDOW, SWP_HIDEWINDOW = 0x0001, 0x0002, 0x0004, 0x0010, 0x0040, 0x0080
WM_CLOSE = 0x0010
SKIP_CLASSES = {"Windows.UI.Core.CoreWindow", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"}
SKIP_EXES = {"textinputhost.exe", "shellexperiencehost.exe",
             "startmenuexperiencehost.exe", "searchhost.exe", "lockapp.exe"}
_IGNORE_BG_EXES = SKIP_EXES | {"wallpaper32.exe", "wallpaper64.exe", "wallpaperui.exe", "lively.exe", "rainmeter.exe"}

_LOG = DATA_DIR / "taskbar.log"


def _log(msg):
    try:
        import time as _t
        _LOG.parent.mkdir(parents=True, exist_ok=True)
        prev = _LOG.read_text(encoding="utf-8", errors="ignore").splitlines()[-120:] if _LOG.exists() else []
        prev.append(f"{_t.strftime('%H:%M:%S')} {msg}")
        _LOG.write_text("\n".join(prev) + "\n", encoding="utf-8")
    except Exception:
        pass

_TRACE_LOG = DATA_DIR / "taskbar-trace.log"
_TRACE = {"on": False}


def set_trace(on):
    _TRACE["on"] = bool(on)


def _trace_on():
    return _TRACE["on"]


def _trace(msg):
    if not _TRACE["on"]:
        return
    try:
        import datetime as _dt
        _TRACE_LOG.parent.mkdir(parents=True, exist_ok=True)
        with open(_TRACE_LOG, "a", encoding="utf-8") as f:
            f.write(f"{_dt.datetime.now().strftime('%H:%M:%S.%f')[:-3]} {msg}\n")
    except Exception:
        pass


def _trace_ctx(h=0):
    """Contexto para saber quién provocó la aparición: primer plano, cursor, auto-ocultar y monitor."""
    parts = [f"pid={os.getpid()}"]
    try:
        fg = u32.GetForegroundWindow()
        parts.append(f"fg={int(fg or 0)}")
        if fg:
            p = wt.DWORD()
            u32.GetWindowThreadProcessId(fg, ctypes.byref(p))
            nm = Path(_exe(p.value) or "").name
            parts.append(f"fgexe={nm or '?'}")
    except Exception:
        pass
    try:
        pt = wt.POINT()
        if u32.GetCursorPos(ctypes.byref(pt)):
            parts.append(f"cur={pt.x},{pt.y}")
    except Exception:
        pass
    try:
        parts.append(f"auto={int(bool(get_autohide()))}")
    except Exception:
        pass
    if h:
        try:
            parts.append(f"mon={int(u32.MonitorFromWindow(h, 2) or 0)}")
        except Exception:
            pass
    return " ".join(parts)


_exe_cache = {}
_win_order = {}
_win_seq = 0


def _exe(pid):
    if pid in _exe_cache:
        return _exe_cache[pid]
    try:
        p = psutil.Process(pid).exe()
    except Exception:
        p = ""
    _exe_cache[pid] = p
    if len(_exe_cache) > 500:
        _exe_cache.clear()
    return p


u32.MonitorFromWindow.argtypes = (wt.HWND, wt.DWORD)
u32.MonitorFromWindow.restype = wt.HMONITOR
u32.MonitorFromPoint.argtypes = (wt.POINT, wt.DWORD)
u32.MonitorFromPoint.restype = wt.HMONITOR


def _mon_rect(hmon):
    class MONITORINFO(ctypes.Structure):
        _fields_ = [("cbSize", wt.DWORD), ("rcMonitor", wt.RECT), ("rcWork", wt.RECT), ("dwFlags", wt.DWORD)]
    mi = MONITORINFO(cbSize=ctypes.sizeof(MONITORINFO))
    if hmon and u32.GetMonitorInfoW(hmon, ctypes.byref(mi)):
        r = mi.rcMonitor
        return (int(r.left), int(r.top), int(r.right), int(r.bottom))
    return (0, 0, u32.GetSystemMetrics(0), u32.GetSystemMetrics(1))


_win_list_cache = {"t": 0.0, "key": None, "val": []}


def _uwp_child_exe(hwnd, parent_pid):
    res = [""]
    def cb(ch, _):
        cpid = wt.DWORD()
        u32.GetWindowThreadProcessId(ch, ctypes.byref(cpid))
        if cpid.value and cpid.value != parent_pid:
            e = _exe(cpid.value)
            if e and Path(e).name.lower() != "applicationframehost.exe":
                res[0] = e
                return False
        return True
    try:
        u32.EnumChildWindows(hwnd, WNDENUMPROC(cb), 0)
    except Exception:
        pass
    return res[0]


def _uwp_exe_by_title(title):
    """App real de una ventana UWP minimizada: su CoreWindow queda arriba con el mismo título y
    es de la app (SystemSettings.exe), no del host ApplicationFrameHost.exe."""
    res = [""]
    if not title:
        return ""
    hit = [False]

    def cb(h, _):
        cls = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(h, cls, 64)
        if cls.value != "Windows.UI.Core.CoreWindow":
            return True
        n = u32.GetWindowTextLengthW(h)
        if n == 0:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        u32.GetWindowTextW(h, buf, n + 1)
        if buf.value != title:
            return True
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        e = _exe(pid.value)
        if e and Path(e).name.lower() != "applicationframehost.exe":
            res[0] = e
            hit[0] = True
            return False
        return True

    try:
        u32.EnumWindows(WNDENUMPROC(cb), 0)
    except Exception:
        pass
    return res[0] if hit[0] else ""


# ---------- icono propio de la ventana ----------
# Minecraft es javaw.exe: el .exe lleva el muñeco de Java y el cubito lo pone la ventana. Windows
# enseña el de la ventana; aquí también, salvo que sea el mismo dibujo que el del .exe (ese viene a
# más tamaño y se ve más nítido).
_win_icon = {}       # hwnd -> [cuándo se miró, hicon, clave]
_win_icon_png = {}   # clave -> PNG


def _window_hicon(hwnd):
    """HICON grande que enseña la ventana (0 si no tiene uno suyo), o None si no contesta."""
    u32.SendMessageTimeoutW.argtypes = (wt.HWND, wt.UINT, ctypes.c_size_t, ctypes.c_ssize_t, wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t))
    u32.GetClassLongPtrW.argtypes = (wt.HWND, ctypes.c_int)
    u32.GetClassLongPtrW.restype = ctypes.c_size_t
    u32.LoadIconW.argtypes = (wt.HINSTANCE, ctypes.c_void_p)
    u32.LoadIconW.restype = ctypes.c_size_t
    r = ctypes.c_size_t()
    if not u32.SendMessageTimeoutW(hwnd, 0x007F, 1, 0, 2, 60, ctypes.byref(r)):   # WM_GETICON, ICON_BIG
        return None
    h = r.value or u32.GetClassLongPtrW(hwnd, -14)
    return 0 if h == u32.LoadIconW(None, 32512) else h   # el genérico de Windows no dice nada


def _same_icon(a, b):
    """True si dos PNG son el mismo dibujo, aunque vengan a distinto tamaño."""
    import io
    from PIL import Image, ImageChops, ImageStat

    def lisa(png):
        im = Image.open(io.BytesIO(png)).convert("RGBA")
        caja = im.getchannel("A").getbbox()
        im = (im.crop(caja) if caja else im).resize((24, 24), Image.BILINEAR)
        fondo = Image.new("RGBA", im.size, (128, 128, 128, 255))
        return Image.alpha_composite(fondo, im).convert("RGB")
    return sum(ImageStat.Stat(ImageChops.difference(lisa(a), lisa(b))).mean) / 3 < 22


def window_icon(hwnd, exe):
    """Clave «ventana:…» del icono propio de la ventana, o "" si vale el de su .exe."""
    import time as _t
    now = _t.time()
    c = _win_icon.get(hwnd)
    if c and now < c[0]:
        return c[2]
    low = (exe or "").lower()
    if "windowsapps" in low or "systemapps" in low or "immersivecontrolpanel" in low:
        return ""   # las de la Store llevan el suyo en el paquete
    h = _window_hicon(hwnd)
    if h is None or (c and c[1] == h):
        # colgada: no se le vuelve a preguntar en un rato, y se queda con el que tenía
        clave = c[2] if c else ""
        _win_icon[hwnd] = [now + (15 if h is None else 3), c[1] if c else 0, clave]
        return clave
    clave = ""
    if h:
        try:
            import hashlib
            from .traytap import hicon_to_png
            png = hicon_to_png(h)[0]
            de_exe = icon_png(exe)
            if png and not icon_is_blank(png) and not (de_exe and _same_icon(png, de_exe)):
                clave = "ventana:" + hashlib.sha1(png).hexdigest()[:16]
                if len(_win_icon_png) > 128:
                    _win_icon_png.pop(next(iter(_win_icon_png)))
                _win_icon_png[clave] = png
        except Exception as e:
            _log(f"icono de ventana: {e!r}")
    _win_icon[hwnd] = [now + 3, h, clave]
    return clave


def windows(mon_rect=None):
    """Ventanas que saldrían en la barra de tareas, en orden estable (con caché corta multimonitor)."""
    global _win_seq
    import time as _t
    now = _t.time()
    ckey = tuple(mon_rect) if mon_rect is not None else None
    if ckey == _win_list_cache["key"] and now - _win_list_cache["t"] < 0.35:
        return list(_win_list_cache["val"])
    out = []
    fg = u32.GetForegroundWindow()

    def cb(hwnd, _):
        if not u32.IsWindowVisible(hwnd) or u32.GetWindow(hwnd, GW_OWNER):
            return True
        ex = u32.GetWindowLongW(hwnd, GWL_EXSTYLE)
        if (ex & WS_EX_TOOLWINDOW or ex & WS_EX_NOACTIVATE) and not ex & WS_EX_APPWINDOW:
            return True
        n = u32.GetWindowTextLengthW(hwnd)
        if n == 0:
            return True
        cloaked = wt.DWORD()
        dwm.DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, ctypes.byref(cloaked), 4)
        if cloaked.value:
            return True
        cls = ctypes.create_unicode_buffer(128)
        u32.GetClassNameW(hwnd, cls, 128)
        if cls.value in SKIP_CLASSES:
            return True
        buf = ctypes.create_unicode_buffer(n + 1)
        u32.GetWindowTextW(hwnd, buf, n + 1)
        if buf.value.startswith("Nega"):
            return True
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        exe = _exe(pid.value)
        if Path(exe).name.lower() == "applicationframehost.exe":
            # con la app minimizada no hay ventana hija que leer: el CoreWindow de la app
            # conserva el título, y sin esto la app perdía su icono al minimizarla
            child_exe = _uwp_child_exe(hwnd, pid.value) or _uwp_exe_by_title(buf.value)
            if child_exe:
                exe = child_exe
        if Path(exe).name.lower() in SKIP_EXES:
            return True
        is_min = bool(u32.IsIconic(hwnd))
        if not is_min:
            wr = wt.RECT()
            u32.GetWindowRect(hwnd, ctypes.byref(wr))
            if (wr.right - wr.left) < 24 or (wr.bottom - wr.top) < 24:
                return True
        mr = _mon_rect(u32.MonitorFromWindow(hwnd, 2))
        if mon_rect is not None:
            mx, my = mon_rect
            if not (mr[0] <= mx < mr[2] and mr[1] <= my < mr[3]):
                return True
        out.append({"hwnd": int(hwnd), "title": buf.value, "exe": exe, "icon": window_icon(int(hwnd), exe), "active": hwnd == fg,
                    "min": is_min, "mon": mr})
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    alive = {w["hwnd"] for w in out}
    for old in list(_win_order):
        if old not in alive:
            _win_order.pop(old, None)
    for old in list(_win_icon):
        if old not in alive and not u32.IsWindow(old):
            _win_icon.pop(old, None)
    for w in out:
        if w["hwnd"] not in _win_order:
            _win_seq += 1
            _win_order[w["hwnd"]] = _win_seq
    out.sort(key=lambda w: _win_order[w["hwnd"]])
    _win_list_cache.update(t=_t.time(), key=ckey, val=list(out))
    return out


from . import tray_native


def _expand_known(p):
    return tray_native.expand_known_path(p)


def tray_apps(show_all=False, hidden=None, extras=None, light=False):
    """Iconos reales de la bandeja de Windows (UIA nativo de Win11 con respaldo completo de NotifyIconSettings)."""
    return tray_native.list_tray_items(show_all=show_all, hidden=hidden, extras=extras, light=light)


def close_tray_app(bn: str, force: bool = True):
    """Cierra una aplicación en segundo plano de la bandeja (protegiendo procesos críticos)."""
    name = Path(str(bn or "")).name.lower()
    if not name or not name.endswith(".exe"):
        return False
    protected = {
        "nega.exe", "electron.exe", "explorer.exe", "csrss.exe",
        "wininit.exe", "lsass.exe", "svchost.exe", "dwm.exe", "sihost.exe",
    }
    if name in protected:
        return False
    closed = False
    for p in psutil.process_iter(["name"]):
        try:
            if (p.info.get("name") or "").lower() == name:
                if force:
                    p.kill()
                else:
                    p.terminate()
                closed = True
        except Exception:
            pass
    return closed


def _unlock_foreground():
    """Envía un pulso ALT sin efecto real para liberar el bloqueo de SetForegroundWindow en Windows."""
    class KEYBDINPUT(ctypes.Structure):
        _fields_ = [("wVk", wt.WORD), ("wScan", wt.WORD), ("dwFlags", wt.DWORD), ("time", wt.DWORD), ("dwExtraInfo", ctypes.c_size_t)]
    class _U(ctypes.Union):
        _fields_ = [("ki", KEYBDINPUT), ("_pad", ctypes.c_byte * 24)]
    class INPUT(ctypes.Structure):
        _fields_ = [("type", wt.DWORD), ("u", _U)]
    arr = (INPUT * 2)(
        INPUT(type=1, u=_U(ki=KEYBDINPUT(wVk=0x12, dwFlags=0x0001))),
        INPUT(type=1, u=_U(ki=KEYBDINPUT(wVk=0x12, dwFlags=0x0001 | 0x0002))),
    )
    u32.SendInput(2, ctypes.byref(arr), ctypes.sizeof(INPUT))


def focus(hwnd, toggle=True, force_minimize=False):
    """Clic en una app abierta: con toggle=True minimiza si está delante; si no, la trae delante de forma fiable."""
    hwnd = wt.HWND(int(hwnd))
    if not u32.IsWindow(hwnd):
        return
    if force_minimize and toggle and not u32.IsIconic(hwnd):
        u32.ShowWindowAsync(hwnd, SW_MINIMIZE)
        return
    fg = u32.GetForegroundWindow()
    if fg == hwnd.value and not u32.IsIconic(hwnd):
        if toggle:
            u32.ShowWindowAsync(hwnd, SW_MINIMIZE)
        return
    try:
        u32.AllowSetForegroundWindow(0xFFFFFFFF)
    except Exception:
        pass
    if u32.IsIconic(hwnd):
        u32.ShowWindowAsync(hwnd, SW_RESTORE)
    fg_tid = u32.GetWindowThreadProcessId(fg, None) if fg else 0
    tgt_tid = u32.GetWindowThreadProcessId(hwnd, None)
    cur_tid = k32.GetCurrentThreadId()
    a1 = bool(fg_tid and fg_tid != cur_tid and u32.AttachThreadInput(cur_tid, fg_tid, True))
    a2 = bool(tgt_tid and tgt_tid != cur_tid and tgt_tid != fg_tid and u32.AttachThreadInput(cur_tid, tgt_tid, True))
    try:
        u32.BringWindowToTop(hwnd)
        u32.SetForegroundWindow(hwnd)
        if u32.GetForegroundWindow() != hwnd.value:
            _unlock_foreground()
            u32.ShowWindowAsync(hwnd, SW_SHOW if not u32.IsIconic(hwnd) else SW_RESTORE)
            u32.BringWindowToTop(hwnd)
            u32.SetForegroundWindow(hwnd)
        if u32.GetForegroundWindow() != hwnd.value:
            u32.SetWindowPos(hwnd, wt.HWND(-1), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)
            u32.SetWindowPos(hwnd, wt.HWND(-2), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
            u32.SetForegroundWindow(hwnd)
            u32.SwitchToThisWindow(hwnd, True)
    finally:
        if a2:
            u32.AttachThreadInput(cur_tid, tgt_tid, False)
        if a1:
            u32.AttachThreadInput(cur_tid, fg_tid, False)


WM_COMMAND, THBN_CLICKED = 0x0111, 0x1800
# Los botones que Discord pone bajo su miniatura (cámara, micrófono, auriculares y colgar). Los crea con
# Electron, que los numera desde 40001 en ese orden. Windows no deja leerlos desde fuera, pero avisar de
# que se ha pulsado uno es un mensaje normal a la ventana: el mismo que manda su barra de tareas.
ELECTRON_THUMB_BASE = 40001
CALL_BUTTONS = 4
DISCORD_EXES = ("discord.exe", "discordptb.exe", "discordcanary.exe")


def _exe_of(hwnd):
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(wt.HWND(int(hwnd)), ctypes.byref(pid))
    try:
        return pid.value, psutil.Process(pid.value).name().lower() if pid.value else ""
    except Exception:
        return 0, ""


def call_buttons(hwnd):
    """¿Tiene ahora esa ventana los botones de llamada? Discord solo los pone mientras hay una."""
    from . import audio
    exe = _exe_of(hwnd)[1]
    return exe in DISCORD_EXES and audio.in_call(exe)


def press_thumb(hwnd, i):
    """Pulsa un botón de la miniatura. Va a todas las ventanas de la app: la llamada puede estar en una
    ventana aparte, y las que no tienen ese botón no hacen nada con el aviso."""
    pid = _exe_of(hwnd)[0]
    if not pid:
        return False
    hechas = []

    def cb(h, _):
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and u32.IsWindowVisible(h):
            hechas.append(bool(u32.PostMessageW(h, WM_COMMAND, (THBN_CLICKED << 16) | (ELECTRON_THUMB_BASE + int(i)), 0)))
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    return any(hechas)


def press_call_button(hwnd, i):
    """Solo en Discord, solo en llamada y solo los cuatro botones conocidos."""
    return 0 <= int(i) < CALL_BUTTONS and call_buttons(hwnd) and press_thumb(hwnd, i)


def close(hwnd):
    """Cierra una ventana como la X. A las de administrador (Administrador de tareas, instaladores…)
    Windows no deja mandarles WM_CLOSE desde un proceso normal (UIPI: PostMessage falla con acceso
    denegado); EndTask, lo que usa la barra de Windows para «Cerrar ventana», sí llega."""
    h = wt.HWND(int(hwnd))
    if u32.PostMessageW(h, WM_CLOSE, 0, 0):
        return
    try:
        u32.EndTask(h, False, False)
    except Exception:
        pass


_NOTIF_PROTO = {
    "whatsapp": "whatsapp:",
    "telegram": "tg:",
    "discord": "discord:",
    "spotify": "spotify:",
    "steam": "steam:",
}


def open_notif(app="", aumid="", title="", body="", pins=None):
    """Enfoca o abre la ventana/app exacta de una notificación (priorizando coincidencia con título/chat)."""
    import re
    import subprocess
    app_low = str(app or "").strip().lower()
    aumid_low = str(aumid or "").strip().lower()
    title_low = str(title or "").strip().lower()
    tokens = []
    if app_low:
        tokens.extend(t for t in re.split(r"[^a-z0-9]+", app_low) if len(t) >= 3)
    if aumid_low:
        base_id = aumid_low.split("!", 1)[0]
        tokens.extend(t for t in re.split(r"[^a-z0-9]+", base_id) if len(t) >= 3 and t not in ("com", "app", "desktop", "squirrel", "exe", "microsoft"))
    tokens = list(dict.fromkeys(tokens))
    title_parts = []
    if len(title_low) >= 3:
        title_parts.append(title_low)
        for p in re.split(r"[·:\-–|()]+", title_low):
            p = p.strip()
            if len(p) >= 3 and p not in title_parts:
                title_parts.append(p)

    best_score, best_hwnd = 0, None
    for w in windows(mon_rect=None):
        exe_stem = Path(w.get("exe") or "").stem.lower().replace(".root", "")
        wt_low = (w.get("title") or "").lower()
        app_hit = 0
        if app_low and exe_stem and (exe_stem == app_low or app_low in exe_stem or exe_stem in app_low):
            app_hit = 20
        elif any(t in exe_stem or t in wt_low for t in tokens):
            app_hit = 14
        chat_hit = 0
        for tp in title_parts:
            if tp in wt_low:
                chat_hit = 30 if tp == title_low else 22
                break
        score = app_hit + chat_hit
        if score >= 14 and score > best_score:
            best_score, best_hwnd = score, w["hwnd"]

    if best_hwnd:
        focus(best_hwnd, toggle=False)
        return True

    flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    if aumid:
        try:
            subprocess.Popen(["explorer.exe", f"shell:AppsFolder\\{aumid}"], creationflags=flags)
            return True
        except Exception:
            pass
    for p in (pins or ()):
        pn = str(p.get("name") or "").lower()
        pe = Path(p.get("exe") or "").stem.lower()
        if (app_low and (app_low in pn or pn in app_low or (pe and (pe in app_low or app_low in pe)))) or any(t in pe or t in pn for t in tokens):
            pth = p.get("path") or p.get("exe")
            if pth:
                try:
                    os.startfile(pth)
                    return True
                except Exception:
                    pass
    try:
        from . import startmenu
        _, cached = startmenu._read_disk_cache()
        pool = list(startmenu._cache.get("apps") or cached or ())
        for it in pool:
            nm = str(it.get("name") or "").lower()
            aid = str(it.get("id") or "")
            if aid and (nm == app_low or (app_low and app_low in nm) or any(t in nm for t in tokens)):
                subprocess.Popen(["explorer.exe", f"shell:AppsFolder\\{aid}"], creationflags=flags)
                return True
    except Exception:
        pass
    for k, uri in _NOTIF_PROTO.items():
        if k in app_low or k in aumid_low or k in tokens:
            try:
                os.startfile(uri)
                return True
            except Exception:
                pass
    if any(k in tokens or k in app_low for k in ("terminal", "powershell", "wt")):
        try:
            subprocess.Popen(["wt.exe"], creationflags=flags)
            return True
        except Exception:
            pass
    return False


def kill_win(hwnd):
    """Finalizar tarea de la ventana (sin tocar Explorer ni procesos del sistema)."""
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(wt.HWND(int(hwnd)), ctypes.byref(pid))
    if not pid.value:
        return
    try:
        p = psutil.Process(pid.value)
        if p.name().lower() in ("explorer.exe", "csrss.exe", "winlogon.exe", "dwm.exe"):
            return
        p.terminate()
    except psutil.AccessDenied:
        # proceso de administrador: no se puede matar desde aquí, pero EndTask forzado sí lo cierra
        try:
            u32.EndTask(wt.HWND(int(hwnd)), False, True)
        except Exception:
            pass
    except Exception:
        pass


_net_cache = {"t": 0.0, "label": "Red", "details": None}
_online_cache = {"t": 0.0, "val": None}


def online(timeout=0.6):
    """True si el PC llega de verdad a Internet (no basta con que el cable esté conectado).

    Antes bastaba con que la interfaz estuviera levantada y por eso, al quedarse sin
    conexión, la barra seguía diciendo «Ethernet» o «Wi-Fi»."""
    import socket
    import time as _t
    now = _t.time()
    if _online_cache["val"] is not None and now - _online_cache["t"] < 5:
        return _online_cache["val"]
    ok = False
    for host, port in (("1.1.1.1", 443), ("8.8.8.8", 53), ("9.9.9.9", 53)):
        try:
            sk = socket.create_connection((host, port), timeout=timeout)
            sk.close()
            ok = True
            break
        except Exception:
            pass
    if not ok:
        try:
            socket.getaddrinfo("www.google.com", 443)
            ok = True
        except Exception:
            pass
    _online_cache.update(t=now, val=ok)
    return ok


def net_details(force=False):
    import socket
    import subprocess
    import time as _t
    now = _t.time()
    if not force and _net_cache["details"] and now - _net_cache["t"] < 5:
        return _net_cache["details"]
    adapters = []
    lbl = "Sin red"
    wifi_ssid = ""
    try:
        stats = psutil.net_if_stats()
        addrs = psutil.net_if_addrs()
        for name, st in stats.items():
            low = name.lower()
            if any(x in low for x in ("loopback", "vethernet", "virtual", "vmware", "wsl", "hyper-v", "bluetooth")):
                continue
            kind = "wifi" if any(x in low for x in ("wi-fi", "wifi", "wlan", "wireless")) else ("ethernet" if "ethernet" in low else "other")
            ip = ""
            for a in addrs.get(name, []):
                if a.family == socket.AF_INET and not a.address.startswith("169.254."):
                    ip = a.address
                    break
            if st.isup:
                if kind == "wifi":
                    lbl = "Wi-Fi"
                elif kind == "ethernet" and lbl == "Sin red":
                    lbl = "Ethernet"
                adapters.append({"name": name, "kind": kind, "up": True, "speed": int(st.speed or 0), "ip": ip})
            elif kind in ("wifi", "ethernet"):
                adapters.append({"name": name, "kind": kind, "up": False, "speed": 0, "ip": ""})
        if lbl == "Wi-Fi":
            try:
                out = subprocess.check_output(
                    ["netsh", "wlan", "show", "interfaces"],
                    stderr=subprocess.DEVNULL, timeout=1.5,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                ).decode("utf-8", "ignore")
                for line in out.splitlines():
                    if line.strip().lower().startswith("ssid") and "bssid" not in line.lower() and ":" in line:
                        wifi_ssid = line.split(":", 1)[1].strip()
                        break
            except Exception:
                pass
    except Exception:
        lbl = "Red"
    online_now = online()
    if not online_now:
        lbl = "Sin red"
    adapters.sort(key=lambda x: (not x["up"], x["kind"] == "other"))
    det = {"label": lbl, "wifiSsid": wifi_ssid, "online": online_now, "adapters": adapters[:6]}
    _net_cache.update(t=now, label=lbl, details=det)
    return det


def net_label():
    import time as _t
    now = _t.time()
    if _net_cache["label"] and now - _net_cache["t"] < 5:
        return _net_cache["label"]
    if not online():
        _net_cache.update(t=now, label="Sin red")
        return "Sin red"
    lbl = "Sin red"
    # conexión real: la interfaz que tiene la IP con la que se sale a internet (cable o Wi-Fi)
    try:
        import socket as _s
        sk = _s.socket(_s.AF_INET, _s.SOCK_DGRAM)
        try:
            sk.connect(("8.8.8.8", 53))  # UDP: no envía nada, solo elige la ruta
            my_ip = sk.getsockname()[0]
        finally:
            sk.close()
        for name, addrs in psutil.net_if_addrs().items():
            if any(getattr(a, "address", "") == my_ip for a in addrs):
                low = name.lower()
                lbl = "Wi-Fi" if any(x in low for x in ("wi-fi", "wifi", "wlan", "wireless", "inal")) else "Ethernet"
                break
    except Exception:
        pass
    try:
        for name, st in ([] if lbl != "Sin red" else psutil.net_if_stats().items()):
            low = name.lower()
            if any(x in low for x in ("loopback", "vethernet", "virtual", "vmware", "wsl", "hyper-v", "bluetooth")):
                continue
            if st.isup:
                if any(x in low for x in ("wi-fi", "wifi", "wlan", "wireless")):
                    lbl = "Wi-Fi"
                elif "ethernet" in low and lbl == "Sin red":
                    lbl = "Ethernet"
    except Exception:
        lbl = "Red"
    _net_cache["label"] = lbl
    if not _net_cache["details"]:
        _net_cache["t"] = now
    return lbl


_gdi_inst = None


def _gdi():
    global _gdi_inst
    if _gdi_inst is not None:
        return _gdi_inst
    g = ctypes.WinDLL("gdi32", use_last_error=True)
    g.CreateCompatibleDC.argtypes = (wt.HDC,)
    g.CreateCompatibleDC.restype = wt.HDC
    g.CreateDIBSection.argtypes = (wt.HDC, ctypes.c_void_p, wt.UINT, ctypes.POINTER(ctypes.c_void_p), wt.HANDLE, wt.DWORD)
    g.CreateDIBSection.restype = wt.HBITMAP
    g.SelectObject.argtypes = (wt.HDC, wt.HGDIOBJ)
    g.SelectObject.restype = wt.HGDIOBJ
    g.DeleteObject.argtypes = (wt.HGDIOBJ,)
    g.DeleteObject.restype = wt.BOOL
    g.DeleteDC.argtypes = (wt.HDC,)
    g.DeleteDC.restype = wt.BOOL
    u32.GetDC.argtypes = (wt.HWND,)
    u32.GetDC.restype = wt.HDC
    u32.ReleaseDC.argtypes = (wt.HWND, wt.HDC)
    u32.ReleaseDC.restype = ctypes.c_int
    u32.DestroyIcon.argtypes = (wt.HICON,)
    u32.DestroyIcon.restype = wt.BOOL
    u32.PrintWindow.argtypes = (wt.HWND, wt.HDC, wt.UINT)
    u32.PrintWindow.restype = wt.BOOL
    u32.DrawIconEx.argtypes = (wt.HDC, ctypes.c_int, ctypes.c_int, wt.HICON, ctypes.c_int, ctypes.c_int, wt.UINT, wt.HBRUSH, wt.UINT)
    u32.DrawIconEx.restype = wt.BOOL
    _gdi_inst = g
    return g


def window_thumb(hwnd, max_w=260):
    """Captura rápida de la miniatura en vivo de una ventana (JPEG) con PrintWindow."""
    hwnd = wt.HWND(int(hwnd))
    if not u32.IsWindowVisible(hwnd) or u32.IsIconic(hwnd):
        return None
    r = wt.RECT()
    if not u32.GetWindowRect(hwnd, ctypes.byref(r)):
        return None
    w, h = r.right - r.left, r.bottom - r.top
    if w < 40 or h < 40 or w > 6000 or h > 4000:
        return None
    hdc = mem = hbmp = old = None
    gdi = _gdi()
    try:
        import io
        from PIL import Image
        hdc = u32.GetDC(None)
        if not hdc:
            return None
        mem = gdi.CreateCompatibleDC(hdc)
        if not mem:
            return None

        class BITMAPINFOHEADER(ctypes.Structure):
            _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG), ("biPlanes", wt.WORD),
                        ("biBitCount", wt.WORD), ("biCompression", wt.DWORD), ("biSizeImage", wt.DWORD),
                        ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                        ("biClrImportant", wt.DWORD)]
        bih = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
        bits = ctypes.c_void_p()
        hbmp = gdi.CreateDIBSection(mem, ctypes.byref(bih), 0, ctypes.byref(bits), None, 0)
        if not hbmp or not bits.value:
            return None
        old = gdi.SelectObject(mem, hbmp)
        ok = u32.PrintWindow(hwnd, mem, 2)  # PW_RENDERFULLCONTENT
        if not ok:
            ok = u32.PrintWindow(hwnd, mem, 0)
        data = None
        if ok:
            buf = ctypes.string_at(bits, w * h * 4)
            img = Image.frombuffer("RGBX", (w, h), buf, "raw", "BGRX", 0, 1).convert("RGB")
            if img.getextrema() != ((0, 0), (0, 0), (0, 0)):
                img.thumbnail((max_w, int(max_w * 0.75)), Image.LANCZOS)
                out = io.BytesIO()
                img.save(out, "JPEG", quality=78)
                data = out.getvalue()
        return data
    except Exception:
        return None
    finally:
        if mem and old:
            gdi.SelectObject(mem, old)
        if hbmp:
            gdi.DeleteObject(hbmp)
        if mem:
            gdi.DeleteDC(mem)
        if hdc:
            u32.ReleaseDC(None, hdc)


# ---------- apps fijadas: las mismas que tienes en la barra de Windows ----------
PINNED_DIR = Path(os.environ.get("APPDATA", "")) / "Microsoft" / "Internet Explorer" / "Quick Launch" / "User Pinned" / "TaskBar"


_VERSION_DIR = re.compile(r"^(app-)?\d+(\.\d+)+[\w.-]*$", re.I)
_PACKAGE_DIR = re.compile(r"^(?P<name>[^_]+)_\d[\d.]*_[^_]*_[^_]*_(?P<pub>[a-z0-9]{13})$", re.I)


def _version_key(name):
    return [int(x) for x in re.findall(r"\d+", name)]


def _package_dir(family):
    """Carpeta actual de una app empaquetada (Store) a partir de su familia, o ""."""
    try:
        n, size = wt.UINT(0), wt.UINT(0)
        k32.GetPackagesByPackageFamily(family, ctypes.byref(n), None, ctypes.byref(size), None)
        if not n.value or not size.value:
            return ""
        names, buf = (wt.LPWSTR * n.value)(), ctypes.create_unicode_buffer(size.value)
        if k32.GetPackagesByPackageFamily(family, ctypes.byref(n), names, ctypes.byref(size), buf):
            return ""
        ln = wt.UINT(1024)
        out = ctypes.create_unicode_buffer(ln.value)
        return "" if k32.GetPackagePathByFullName(names[0], ctypes.byref(ln), out) else out.value
    except Exception:
        return ""


def current_exe(path):
    """Ruta actual de un programa que se ha actualizado y ha cambiado de carpeta.

    Discord, Medal, Slack y otras viven en «app-1.0.9271» y borran esa carpeta al pasar a la
    siguiente versión; las de la Store hacen lo mismo con el nombre del paquete. Un anclado con
    la ruta vieja se quedaba sin icono (salía la inicial) y no abría nada. Si la ruta existe, o
    no se encuentra otra mejor, se devuelve tal cual."""
    if not path or path.startswith("\\\\") or os.path.exists(path):
        return path
    p = Path(path)
    for d in p.parents:
        rel = p.relative_to(d)
        m = _PACKAGE_DIR.match(d.name)
        if m:
            base = _package_dir(f"{m['name']}_{m['pub']}")
            return str(Path(base) / rel) if base and (Path(base) / rel).is_file() else path
        if _VERSION_DIR.match(d.name):
            try:
                hermanas = [x for x in d.parent.iterdir() if x.is_dir() and _VERSION_DIR.match(x.name)]
            except OSError:
                return path
            hermanas.sort(key=lambda x: _version_key(x.name), reverse=True)
            for h in hermanas + [d.parent]:
                if (h / rel).is_file():
                    return str(h / rel)
            return path
    return path


def _squirrel_exe(target, args):
    """Los accesos de Discord y similares apuntan a «Update.exe --processStart Discord.exe»: la
    app de verdad es la segunda. Sin esto el anclado no se juntaba con su ventana."""
    if Path(target).name.lower() != "update.exe":
        return target
    m = re.search(r"--processStart[= ]+(?:\"([^\"]+)\"|(\S+))", args or "", re.I)
    if not m:
        return target
    name, root = Path(m.group(1) or m.group(2)).name, Path(target).parent
    real = root / name
    if real.is_file():
        return str(real)
    real = current_exe(str(root / "app-0.0" / name))
    return real if os.path.isfile(real) else target


def _lnk_target(lnk):
    inited = False
    try:
        import comtypes
        import comtypes.client
        comtypes.CoInitialize()
        inited = True
        sh = comtypes.client.CreateObject("WScript.Shell", dynamic=True)
        sc = sh.CreateShortcut(str(lnk))
        return _squirrel_exe(sc.TargetPath or "", sc.Arguments or "")
    except Exception:
        return ""
    finally:
        if inited:
            try:
                comtypes.CoUninitialize()
            except Exception:
                pass


def windows_pins():
    out = []
    if PINNED_DIR.exists():
        for lnk in sorted(PINNED_DIR.glob("*.lnk")):
            exe = _lnk_target(lnk)
            if not exe and "explor" in lnk.stem.lower():
                exe = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "explorer.exe")
            out.append({"name": lnk.stem, "path": str(lnk), "exe": exe})
    return out


# ---------- la barra de Windows ----------
class APPBARDATA(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("hWnd", wt.HWND), ("uCallbackMessage", wt.UINT),
                ("uEdge", wt.UINT), ("rc", wt.RECT), ("lParam", wt.LPARAM)]


ABM_GETSTATE, ABM_SETSTATE = 4, 10
ABS_AUTOHIDE, ABS_ALWAYSONTOP = 1, 2
sh32.SHAppBarMessage.argtypes = (wt.DWORD, ctypes.POINTER(APPBARDATA))
sh32.SHAppBarMessage.restype = ctypes.c_size_t


def _trays():
    out = []
    main = explorer_tray_wnd()
    if main:
        out.append(main)
    h = None
    while True:
        h = u32.FindWindowExW(None, h, "Shell_SecondaryTrayWnd", None)
        if not h:
            break
        out.append(h)
    return out


def get_autohide():
    h = explorer_tray_wnd()
    if h:
        abd = APPBARDATA(cbSize=ctypes.sizeof(APPBARDATA), hWnd=h)
        return bool(sh32.SHAppBarMessage(ABM_GETSTATE, ctypes.byref(abd)) & ABS_AUTOHIDE)
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3") as k:
            val, _ = winreg.QueryValueEx(k, "Settings")
            return bool(val[8] & ABS_AUTOHIDE)
    except Exception:
        return False


def set_autohide(on):
    try:
        was = int(bool(get_autohide()))
    except Exception:
        was = -1
    h = explorer_tray_wnd()
    if h:
        abd = APPBARDATA(cbSize=ctypes.sizeof(APPBARDATA), hWnd=h)
        abd.lParam = (ABS_AUTOHIDE | ABS_ALWAYSONTOP) if on else ABS_ALWAYSONTOP
        sh32.SHAppBarMessage(ABM_SETSTATE, ctypes.byref(abd))
        _trace(f"set_autohide was={was} now={int(bool(on))} appbar hwnd={int(h)} {_trace_ctx(h)}")
        return
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3", 0, winreg.KEY_READ | winreg.KEY_SET_VALUE) as k:
            val, typ = winreg.QueryValueEx(k, "Settings")
            buf = bytearray(val)
            buf[8] = (buf[8] | ABS_AUTOHIDE) if on else (buf[8] & ~ABS_AUTOHIDE)
            winreg.SetValueEx(k, "Settings", 0, typ, bytes(buf))
    except Exception:
        pass
    _trace(f"set_autohide was={was} now={int(bool(on))} registro {_trace_ctx()}")


DOCK_PX = 52


def dock_px():
    try:
        dpi = u32.GetDpiForSystem()
        if dpi and dpi >= 96:
            return round(DOCK_PX * dpi / 96.0)
    except Exception:
        pass
    return DOCK_PX


def _hide_hwnd(h, why="?"):
    before = bool(u32.IsWindowVisible(h))
    u32.ShowWindow(h, SW_HIDE)
    u32.SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW)
    if u32.IsWindowVisible(h):
        u32.ShowWindowAsync(h, SW_HIDE)
    after = bool(u32.IsWindowVisible(h))
    if before or after:
        _trace(f"hide why={why} hwnd={int(h)} before={int(before)} after={int(after)} {_trace_ctx(h)}")


def taskbar_hidden():
    """True si la barra de Explorer ya no se ve (la ocultó Nega hace un instante)."""
    try:
        return not any(u32.IsWindowVisible(h) for h in _trays())
    except Exception:
        return False


def hide_windows_taskbar(settle=False):
    # La barra de Windows se esconde sin activar su auto-ocultar: con auto-ocultar activo,
    # Windows la saca sola al llevar el ratón al borde (en el segundo monitor también) y el
    # vigilante la vuelve a esconder: eso era el parpadeo que se veía a veces.
    # settle: al arrancar Windows, esperar a que Explorer deje de cambiar el área de trabajo.
    if settle:
        wait_workarea_stable()
    set_autohide(False)
    trays = _trays()
    for h in trays:
        _hide_hwnd(h, "hide_all")
    try:
        # versiones anteriores pasaban los iconos fijados a "ocultos" en el registro (Explorer no lo aplica en vivo):
        # se deja todo como estaba; los iconos fijados ahora se leen directamente de la barra de Windows
        from . import tray_native
        tray_native.restore_promoted_icons()
    except Exception:
        pass
    # La barra oculta sigue reservando sus 48 px: se devuelve el área de trabajo entera de
    # todos los monitores para que maximizar ocupe toda la pantalla (sin avisar a Explorer).
    release_workareas(force=True)
    wa = wt.RECT()
    u32.SystemParametersInfoW(SPI_GETWORKAREA, 0, ctypes.byref(wa), 0)
    _log(f"hide_windows_taskbar trays={trays} vis={[bool(u32.IsWindowVisible(h)) for h in trays]} dock_px={dock_px()} wa={(wa.left, wa.top, wa.right, wa.bottom)}")
    _trace(f"hide_all trays={trays} {_trace_ctx()}")


def show_windows_taskbar(autohide=True):
    # Usada solo cuando el usuario quiere ver la barra (p. ej. iconos ocultos de la bandeja)
    # o para devolverla al cerrarse Nega (watchdog). Respeta el auto-ocultar que se pide.
    release_workareas(notify=True)  # Explorer vuelve a descontar el hueco de su barra
    for h in _trays():
        u32.ShowWindow(h, SW_SHOW)
    set_autohide(bool(autohide))
    try:
        from . import tray_native
        tray_native.restore_promoted_icons()
    except Exception:
        pass
    _log(f"show_windows_taskbar autohide={autohide}")
    _trace(f"nega_show why=restore autohide={int(bool(autohide))} {_trace_ctx()}")


SPI_GETWORKAREA, SPI_SETWORKAREA, SPIF_SENDCHANGE = 0x30, 0x2F, 0x2
u32.SystemParametersInfoW.argtypes = (wt.UINT, wt.UINT, ctypes.c_void_p, wt.UINT)


def release_bottom(notify=False):
    """Compatibilidad: el monitor principal a pantalla completa."""
    w, h = u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)
    rc = wt.RECT(0, 0, w, h)
    cur = wt.RECT()
    u32.SystemParametersInfoW(SPI_GETWORKAREA, 0, ctypes.byref(cur), 0)
    if (cur.left, cur.top, cur.right, cur.bottom) != (rc.left, rc.top, rc.right, rc.bottom):
        u32.SystemParametersInfoW(SPI_SETWORKAREA, 0, ctypes.byref(rc), SPIF_SENDCHANGE if notify else 0)


_wa = {"last": 0.0}


def workarea_sig():
    """Huella del área de trabajo de todos los monitores (para saber si Explorer la está cambiando)."""
    try:
        return tuple((r, w) for r, w, _p in _monitors())
    except Exception:
        return ()


def wait_workarea_stable(stable_s=2.5, max_s=15.0):
    """Espera a que Explorer termine de colocarse al entrar a Windows.

    Durante el inicio de sesión Explorer devuelve su hueco, lo quita, lo vuelve a pedir… Si Nega
    oculta la barra en ese momento, los dos se pelean: el área de trabajo sube y baja y la barra de
    Nega (y las ventanas maximizadas) se mueven con ella. Ocultarla cuando el área lleva quieta
    unos segundos deja un solo cambio en pantalla.
    """
    import time as _t
    try:
        # Solo al encender el PC: en un arranque normal Explorer ya está quieto y no hay
        # que retrasar el ocultar la barra.
        import psutil
        if _t.time() - psutil.boot_time() > 300:
            return False
    except Exception:
        pass
    t0 = last = _t.monotonic()
    sig = workarea_sig()
    while _t.monotonic() - t0 < max_s:
        _t.sleep(0.25)
        cur = workarea_sig()
        if cur != sig:
            sig = cur
            last = _t.monotonic()
        elif _t.monotonic() - last >= stable_s:
            return True
    return False


def release_workareas(notify=False, force=False):
    """Deja el área de trabajo de CADA monitor a pantalla completa.

    Con el rectángulo de un monitor, SPI_SETWORKAREA cambia el área de ESE monitor (Windows 11):
    también la del secundario, donde la barra de Windows oculta seguía reservando sus 48 px y
    una ventana maximizada no llegaba abajo. Con notify=False Explorer no se entera y no vuelve
    a reclamar el hueco; con notify=True (al devolver la barra) lo recalcula y lo descuenta."""
    import time as _t
    now = _t.monotonic()
    # Al encender Windows, Explorer reclama su hueco varias veces. Se aplica como mucho una vez
    # cada 3 s para no entrar en un tira y afloja (cada cambio movía cosas en pantalla).
    if not notify and not force and now - _wa["last"] < 3.0:
        return
    changed = False
    for rect, work, _prim in _monitors():
        if work == rect:
            # ya está entera: no se vuelve a llamar
            continue
        rc = wt.RECT(*rect)
        u32.SystemParametersInfoW(SPI_SETWORKAREA, 0, ctypes.byref(rc), SPIF_SENDCHANGE if notify else 0)
        changed = True
    if changed:
        _wa["last"] = now
    if not notify and (changed or force):
        try:
            refit_maximized()
        except Exception as e:
            _log(f"refit_maximized {e!r}")


def _falta_abajo(win, mon):
    """Píxeles que le faltan por abajo a una ventana maximizada para llenar su monitor (0 = nada).

    Solo cuenta el hueco típico de la barra de Windows: si no toca los otros tres bordes, es que
    la app limita su propio tamaño y no hay que tocarla."""
    if win[0] > mon[0] or win[1] > mon[1] or win[2] < mon[2]:
        return 0
    falta = mon[3] - win[3]
    return falta if 16 <= falta <= 160 else 0


def refit_maximized():
    """Estira las ventanas que ya estaban maximizadas cuando se liberó el hueco de la barra.

    Al encender el PC, lo que se abre antes que Nega se maximiza dejando sitio a la barra de
    Windows, y como el cambio de área se hace sin avisar, se quedaba una franja vacía abajo."""
    mons = [r for r, _w, _p in _monitors()]
    pend = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cada(h, _l):
        if u32.IsWindowVisible(h) and u32.IsZoomed(h) and not u32.IsIconic(h):
            pend.append(h)
        return True

    u32.EnumWindows(cada, 0)
    for h in pend:
        rc = wt.RECT()
        if not u32.GetWindowRect(h, ctypes.byref(rc)):
            continue
        cx, cy = (rc.left + rc.right) // 2, (rc.top + rc.bottom) // 2
        mon = next((m for m in mons if m[0] <= cx < m[2] and m[1] <= cy < m[3]), None)
        if not mon or not _falta_abajo((rc.left, rc.top, rc.right, rc.bottom), mon):
            continue
        borde = max(0, mon[0] - rc.left)  # el marco invisible que Windows deja fuera de la pantalla
        # sin mover, sin cambiar el orden, sin activar y sin esperar a la app
        u32.SetWindowPos(h, None, 0, 0, rc.right - rc.left, mon[3] + borde - rc.top, 0x0002 | 0x0004 | 0x0010 | 0x4000)
        _log(f"refit_maximized hwnd={int(h)} abajo {rc.bottom} -> {mon[3] + borde}")


def _overflow_hwnd():
    for cls in ("TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow"):
        h = u32.FindWindowW(cls, None)
        if not h or not u32.IsWindowVisible(h):
            continue
        cloaked = wt.DWORD()
        if dwm.DwmGetWindowAttribute(h, DWMWA_CLOAKED, ctypes.byref(cloaked), 4) == 0 and cloaked.value:
            continue
        rc = wt.RECT()
        if u32.GetWindowRect(h, ctypes.byref(rc)) and (rc.right - rc.left) > 10 and (rc.bottom - rc.top) > 10:
            return h
    return 0


def peek_windows_taskbar(show):
    """Enseña la barra de Windows un momento (para los iconos ocultos de la bandeja)."""
    for h in _trays():
        if show:
            u32.ShowWindow(h, SW_SHOW)
            u32.SetWindowPos(h, wt.HWND(-1), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW)
            _trace(f"nega_show why=peek_on hwnd={int(h)} {_trace_ctx(h)}")
        else:
            _hide_hwnd(h, "peek_off")


def open_win_tray():
    """Abre (o cierra) el panel nativo de iconos ocultos de Windows junto al botón ^."""
    import time as _t
    from . import winput
    ov = _overflow_hwnd()
    if ov:
        _log(f"open_win_tray close ov={ov}")
        winput.combo("esc")
        guard_peek(0)
        peek_windows_taskbar(False)
        return
    pt = wt.POINT()
    has_pt = bool(u32.GetCursorPos(ctypes.byref(pt)))
    guard_peek(10)
    peek_windows_taskbar(True)
    main = explorer_tray_wnd()
    if main:
        try:
            u32.SetForegroundWindow(main)
        except Exception:
            pass
    _t.sleep(0.10)
    winput.combo("win+b")
    _t.sleep(0.12)
    winput.combo("space")
    ov = 0
    for _ in range(12):
        _t.sleep(0.03)
        ov = _overflow_hwnd()
        if ov:
            break
    if not ov:
        winput.combo("win+b")
        _t.sleep(0.12)
        winput.combo("enter")
        for _ in range(12):
            _t.sleep(0.03)
            ov = _overflow_hwnd()
            if ov:
                break
    if ov and has_pt:
        try:
            orc = wt.RECT()
            if u32.GetWindowRect(ov, ctypes.byref(orc)):
                ow = max(40, orc.right - orc.left)
                oh = max(40, orc.bottom - orc.top)
                # antes estas dos constantes no existían: el NameError se tragaba y el panel de
                # iconos ocultos de Windows nunca se colocaba junto al botón de la barra
                class _MONITORINFO(ctypes.Structure):
                    _fields_ = [("cbSize", wt.DWORD), ("rcMonitor", wt.RECT), ("rcWork", wt.RECT), ("dwFlags", wt.DWORD)]
                hmon = u32.MonitorFromPoint(pt, 2)  # MONITOR_DEFAULTTONEAREST
                mi = _MONITORINFO()
                mi.cbSize = ctypes.sizeof(mi)
                if hmon and u32.GetMonitorInfoW(hmon, ctypes.byref(mi)):
                    mb = mi.rcMonitor
                else:
                    mb = wt.RECT(0, 0, u32.GetSystemMetrics(0), u32.GetSystemMetrics(1))
                tx = max(mb.left + 8, min(mb.right - ow - 8, pt.x - ow // 2))
                ty = max(mb.top + 8, min(mb.bottom - oh - 8, pt.y - oh - 18))
                if ty < mb.top + 8:
                    ty = min(mb.bottom - oh - 8, pt.y + 18)
                u32.SetWindowPos(ov, wt.HWND(-1), int(tx), int(ty), 0, 0, 0x0001 | 0x0010 | SWP_SHOWWINDOW)
        except Exception:
            pass
    _log(f"open_win_tray opened ov={ov}")


# ---------- iconos de apps (PNG) ----------
_icon_cache = {}


class _SHFILEINFO(ctypes.Structure):
    _fields_ = [("hIcon", wt.HICON), ("iIcon", ctypes.c_int), ("dwAttributes", wt.DWORD),
                ("szDisplayName", wt.WCHAR * 260), ("szTypeName", wt.WCHAR * 80)]


def _uwp_icon_bytes(path, size=64):
    """Extrae el PNG real del manifiesto AppxManifest.xml para apps Store/WindowsApps (p. ej. WhatsApp)."""
    try:
        from PIL import Image
        import io
        from . import startmenu
        p = Path(path)
        for par in (p.parent, p.parent.parent, p.parent.parent.parent):
            if (par / "AppxManifest.xml").is_file():
                logo = startmenu._uwp_logo(str(par), "")
                if logo and Path(logo).is_file():
                    with Image.open(logo) as im:
                        im = im.convert("RGBA").resize((size, size), Image.LANCZOS)
                        out = io.BytesIO()
                        im.save(out, "PNG")
                        return out.getvalue()
                break
    except Exception:
        pass
    return None


def _resolve_lnk_icon(path):
    """Fuente del icono de un acceso directo SIN la flecha de Windows.

    Se abre el .lnk con IShellLink/IPersistFile (API documentada del Shell) y se usa:
    1) el icono que declara el propio acceso (GetIconLocation), 2) si no, su destino real
    (GetPath), 3) si no hay archivo destino (apps empaquetadas, carpetas especiales), su
    IDList para pedir la imagen al Shell con IShellItemImageFactory (sin superposiciones).
    El .lnk no se modifica: solo se lee. Devuelve ("file", ruta, índice) o ("idl", pidl_bytes, 0).
    """
    try:
        import comtypes
        import comtypes.client
        import comtypes.shelllink as sl
        from comtypes.persist import IPersistFile
        try:
            ctypes.windll.ole32.CoInitializeEx(None, 2)
        except Exception:
            pass
        lk = comtypes.client.CreateObject(sl.ShellLink, interface=sl.IShellLinkW)
        lk.QueryInterface(IPersistFile).Load(path, 0)
        ico, idx = lk.GetIconLocation()
        ico = os.path.expandvars(ico or "")
        if ico and Path(ico).is_file() and Path(ico).suffix.lower() in (".exe", ".dll", ".ico", ".icl", ".cpl", ".ocx"):
            return ("file", ico, int(idx))
        try:
            tgt = os.path.expandvars(lk.GetPath(0) or "")
        except Exception:
            tgt = ""
        if tgt and Path(tgt).is_file() and Path(tgt).suffix.lower() in (".exe", ".dll", ".ico"):
            return ("file", tgt, 0)
        pidl = lk.GetIDList()
        if pidl:
            return ("idl", pidl, 0)
    except Exception:
        pass
    return None


class _SIZE(ctypes.Structure):
    _fields_ = [("cx", wt.LONG), ("cy", wt.LONG)]


def _hbitmap_png(hbmp, size):
    """HBITMAP de 32 bits (con alfa) del Shell -> PNG cuadrado de `size`."""
    import io
    from PIL import Image
    gdi = _gdi()

    class BITMAP(ctypes.Structure):
        _fields_ = [("bmType", wt.LONG), ("bmWidth", wt.LONG), ("bmHeight", wt.LONG), ("bmWidthBytes", wt.LONG),
                    ("bmPlanes", wt.WORD), ("bmBitsPixel", wt.WORD), ("bmBits", ctypes.c_void_p)]
    bm = BITMAP()
    gdi.GetObjectW.argtypes = (wt.HANDLE, ctypes.c_int, ctypes.c_void_p)
    if not gdi.GetObjectW(hbmp, ctypes.sizeof(bm), ctypes.byref(bm)) or bm.bmWidth <= 0:
        return None
    w, h = bm.bmWidth, abs(bm.bmHeight)

    class BIH(ctypes.Structure):
        _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG), ("biPlanes", wt.WORD),
                    ("biBitCount", wt.WORD), ("biCompression", wt.DWORD), ("biSizeImage", wt.DWORD),
                    ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                    ("biClrImportant", wt.DWORD)]
    bih = BIH(ctypes.sizeof(BIH), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    buf = (ctypes.c_ubyte * (w * h * 4))()
    hdc = u32.GetDC(None)
    try:
        gdi.GetDIBits.argtypes = (wt.HDC, wt.HANDLE, wt.UINT, wt.UINT, ctypes.c_void_p, ctypes.c_void_p, wt.UINT)
        if not gdi.GetDIBits(hdc, hbmp, 0, h, buf, ctypes.byref(bih), 0):
            return None
    finally:
        u32.ReleaseDC(None, hdc)
    img = Image.frombuffer("RGBA", (w, h), bytes(buf), "raw", "BGRA", 0, 1)
    if img.getextrema()[3][1] == 0:
        img = img.convert("RGB").convert("RGBA")
    else:
        # el Shell entrega alfa premultiplicado: deshacerlo para no oscurecer los bordes
        px = img.load()
        for y in range(h):
            for x in range(w):
                r, g, b, a = px[x, y]
                if 0 < a < 255:
                    px[x, y] = (min(255, r * 255 // a), min(255, g * 255 // a), min(255, b * 255 // a), a)
    bb = img.getbbox()
    if bb is None:
        return None
    if (w, h) != (size, size):
        img = img.resize((size, size), Image.LANCZOS)
    out = io.BytesIO()
    img.save(out, "PNG")
    return out.getvalue()


def _shell_image_png(pidl_or_path, size=64):
    """Imagen del Shell (IShellItemImageFactory, SIIGBF_ICONONLY): sin flecha ni otras superposiciones."""
    import comtypes
    from comtypes import GUID, COMMETHOD, HRESULT, IUnknown

    class IShellItemImageFactory(IUnknown):
        _iid_ = GUID("{BCC18B79-BA16-442F-80C4-8A59C30C463B}")
        _methods_ = [COMMETHOD([], HRESULT, "GetImage", (["in"], _SIZE, "size"), (["in"], ctypes.c_int, "flags"),
                               (["out"], ctypes.POINTER(wt.HBITMAP), "phbm"))]
    try:
        ctypes.windll.ole32.CoInitializeEx(None, 2)
    except Exception:
        pass
    p = ctypes.POINTER(IShellItemImageFactory)()
    iid = IShellItemImageFactory._iid_
    if isinstance(pidl_or_path, str):
        sh32.SHCreateItemFromParsingName.argtypes = (wt.LPCWSTR, ctypes.c_void_p, ctypes.POINTER(GUID), ctypes.c_void_p)
        hr = sh32.SHCreateItemFromParsingName(pidl_or_path, None, ctypes.byref(iid), ctypes.byref(p))
    else:
        sh32.SHCreateItemFromIDList.argtypes = (ctypes.c_void_p, ctypes.POINTER(GUID), ctypes.c_void_p)
        hr = sh32.SHCreateItemFromIDList(pidl_or_path, ctypes.byref(iid), ctypes.byref(p))
    if hr != 0 or not p:
        return None
    big = max(size, 256)
    hbmp = p.GetImage(_SIZE(big, big), 0x1 | 0x4)  # SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY
    if not hbmp:
        return None
    try:
        return _hbitmap_png(hbmp, size)
    finally:
        _gdi().DeleteObject(hbmp)


def _file_icon_png(path, index=0, size=64):
    """Icono grande (256 si existe) de un .exe/.dll/.ico por índice, con su canal alfa."""
    import io
    from PIL import Image
    gdi = _gdi()
    hicon = wt.HICON()
    hdc = mem = hbmp = old = None
    data = None
    try:
        u32.PrivateExtractIconsW.argtypes = (wt.LPCWSTR, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.POINTER(wt.HICON), ctypes.c_void_p, wt.UINT, wt.UINT)
        n = u32.PrivateExtractIconsW(path, int(index), 256, 256, ctypes.byref(hicon), None, 1, 0)
        if not n or not hicon:
            return None
        S = 256
        hdc = u32.GetDC(None)
        mem = gdi.CreateCompatibleDC(hdc) if hdc else None
        if not mem:
            return None

        class BITMAPINFOHEADER(ctypes.Structure):
            _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG), ("biPlanes", wt.WORD),
                        ("biBitCount", wt.WORD), ("biCompression", wt.DWORD), ("biSizeImage", wt.DWORD),
                        ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                        ("biClrImportant", wt.DWORD)]
        bih = BITMAPINFOHEADER(ctypes.sizeof(BITMAPINFOHEADER), S, -S, 1, 32, 0, 0, 0, 0, 0, 0)
        bits = ctypes.c_void_p()
        hbmp = gdi.CreateDIBSection(mem, ctypes.byref(bih), 0, ctypes.byref(bits), None, 0)
        if hbmp and bits.value:
            old = gdi.SelectObject(mem, hbmp)
            u32.DrawIconEx(mem, 0, 0, hicon, S, S, 0, None, 3)  # DI_NORMAL
            buf = ctypes.string_at(bits, S * S * 4)
            img = Image.frombuffer("RGBA", (S, S), buf, "raw", "BGRA", 0, 1)
            if img.getextrema()[3][1] == 0:  # iconos sin alfa
                img = Image.frombuffer("RGBX", (S, S), buf, "raw", "BGRX", 0, 1).convert("RGBA")
            img = img.resize((size, size), Image.LANCZOS)
            out = io.BytesIO()
            img.save(out, "PNG")
            data = out.getvalue()
    except Exception:
        data = None
    finally:
        if mem and old:
            gdi.SelectObject(mem, old)
        if hbmp:
            gdi.DeleteObject(hbmp)
        if mem:
            gdi.DeleteDC(mem)
        if hdc:
            u32.ReleaseDC(None, hdc)
        if hicon:
            u32.DestroyIcon(hicon)
    return data


def _icon_png_uncached(path, size):
    low = path.lower()
    if low.endswith(".lnk"):
        src = _resolve_lnk_icon(path)
        if src and src[0] == "file":
            tl = src[1].lower()
            if "windowsapps" in tl or (Path(src[1]).parent / "AppxManifest.xml").is_file():
                d = _uwp_icon_bytes(src[1], size)
                if d:
                    return d
            d = _file_icon_png(src[1], src[2], size)
            if d:
                return d
        elif src and src[0] == "idl":
            try:
                d = _shell_image_png(src[1], size)
                if d:
                    return d
            except Exception:
                pass
            finally:
                try:
                    ctypes.windll.ole32.CoTaskMemFree(src[1])
                except Exception:
                    pass
        # último recurso, sigue sin flecha: la imagen del Shell del propio .lnk
        try:
            return _shell_image_png(path, size)
        except Exception:
            return None
    if "windowsapps" in low or "systemapps" in low or "immersivecontrolpanel" in low \
            or (Path(path).parent / "AppxManifest.xml").is_file():
        d = _uwp_icon_bytes(path, size)
        if d:
            return d
    d = _file_icon_png(path, 0, size)
    if d:
        return d
    d = _uwp_icon_bytes(path, size)
    if d:
        return d
    try:
        return _shell_image_png(path, size)
    except Exception:
        return None


def icon_is_blank(png):
    """True si el icono es un cuadrado de un solo color (o vacío): no dice nada de la app."""
    try:
        import io
        from PIL import Image
        with Image.open(io.BytesIO(png)) as im:
            return all(lo == hi for lo, hi in im.convert("RGBA").getextrema())
    except Exception:
        return False


def icon_png(path, size=64):
    """PNG del icono de un .exe o acceso directo, sin la flecha de acceso directo."""
    if not path or str(path).startswith("\\\\"):
        return None
    if str(path).startswith("ventana:"):
        return _win_icon_png.get(path)
    key = (path, size)
    if key in _icon_cache:
        return _icon_cache[key]
    data = _icon_png_uncached(current_exe(path), size)
    if data:
        if len(_icon_cache) > 256:
            _icon_cache.clear()
        _icon_cache[key] = data
    return data


# ---------- vigilante: la barra de Windows no vuelve a salir mientras la de Nega esté puesta ----------
_guard = {"on": False, "peek_until": 0, "peek_show": True, "beat": 0.0, "wa_last": 0.0}
# Si el bucle principal de NEGA deja de latir este tiempo (cuelgue), el vigilante deja de
# esconder la barra de Windows: así el proceso vigilante aparte puede devolverla sin pelearse.
BEAT_STALE_S = 45.0


def heartbeat():
    import time as _t
    _guard["beat"] = _t.time()


def _guard_active(now_t):
    return _guard["on"] and (now_t - _guard["beat"]) < BEAT_STALE_S


_SHELL_UI_EXES = {"startmenuexperiencehost.exe", "searchhost.exe", "searchapp.exe", "shellexperiencehost.exe", "shellhost.exe"}


def _shell_ui_open():
    """True si el menú Inicio o la búsqueda de Windows tienen el foco.

    Con el menú abierto el usuario quiere su barra: el vigilante no debe esconderla hasta que
    lo cierre. Antes la escondía al instante y el menú quedaba sin barra debajo."""
    try:
        h = u32.GetForegroundWindow()
        if not h:
            return False
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        exe = Path(_exe(pid.value) or "").name.lower()
        if exe in _SHELL_UI_EXES:
            return True
        # Builds recientes: el menú corre dentro de explorer.exe como isla XAML.
        cls = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(h, cls, 64)
        return exe == "explorer.exe" and cls.value in ("XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow")
    except Exception:
        return False


def guard_set(on):
    if on:
        heartbeat()
    _guard["on"] = bool(on)


def guard_peek(seconds, auto_show=True):
    import time as _t
    _guard["peek_until"] = _t.time() + seconds
    _guard["peek_show"] = bool(auto_show)


def _fg_desc():
    """App en primer plano y si está maximizada, para el registro de la barra."""
    try:
        h = u32.GetForegroundWindow()
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(p))
        exe = (_exe(p.value) or "").split("\\")[-1]
        return f"fg={exe} max={int(bool(u32.IsZoomed(h)))}"
    except Exception:
        return "fg=?"


EVENT_SYSTEM_FOREGROUND = 0x0003
_shell = {"open": False, "listeners": [], "fg_listeners": []}


def on_foreground_change(fn):
    """Avisa cada vez que cambia la ventana de delante (Alt+Tab, clic, juego que entra o sale)."""
    _shell["fg_listeners"].append(fn)


def shell_open():
    return bool(_shell["open"])


def on_shell_change(fn):
    _shell["listeners"].append(fn)


def _set_shell_open(v):
    v = bool(v)
    if v == _shell["open"]:
        return
    _shell["open"] = v
    try:
        _c = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(u32.GetForegroundWindow(), _c, 64)
        _cls = _c.value
    except Exception:
        _cls = "?"
    _log(f"shell_open={int(v)} {_fg_desc()} cls={_cls}")
    for fn in list(_shell["listeners"]):
        try:
            fn(v)
        except Exception:
            pass


def start_guard():
    import threading
    import time as _t

    def loop():
        n = 0
        last_rehide_log = 0.0
        was_ov = False
        prev_vis = {}
        import collections as _c
        fights = _c.deque(maxlen=64)
        while True:
            try:
                now_t = _t.time()
                peeking = False
                if _guard_active(now_t):
                    # Menú Inicio o búsqueda abiertos: quien sale es la barra de Nega (aviso
                    # «shell» al Dock). Enseñar aquí la de Windows ponía las dos a la vez.
                    _set_shell_open(_shell_ui_open())
                    peeking = now_t < _guard["peek_until"]
                    primary = explorer_tray_wnd() if peeking else None
                    for h in _trays():
                        vis = bool(u32.IsWindowVisible(h))
                        if peeking and vis and not _guard.get("peek_show", True) and primary and int(h) != int(primary):
                            # Lectura de iconos con la barra principal transparente: Explorer saca
                            # también la del otro monitor, que no es transparente. Esa se esconde ya.
                            _hide_hwnd(h, "peek_secondary")
                        elif peeking and not vis:
                            if _guard.get("peek_show", True):
                                u32.ShowWindow(h, SW_SHOW)
                                _trace(f"nega_show why=guard_peek hwnd={int(h)} {_trace_ctx(h)}")
                        elif not peeking and vis:
                            _hide_hwnd(h, "guard")
                            # Explorer acaba de reservar su hueco otra vez: devolverlo YA,
                            # sin esperar al límite de 3 s (la barra de Nega subía y bajaba).
                            release_workareas(force=True)
                            fights.append(_t.time())
                            if _t.time() - last_rehide_log > 2.0:
                                last_rehide_log = _t.time()
                                recent = sum(1 for x in fights if _t.time() - x < 10.0)
                                _log(f"guard_rehid hwnd={h} still_vis={bool(u32.IsWindowVisible(h))} en_10s={recent} {_fg_desc()}")
                        if vis != prev_vis.get(int(h)):
                            prev_vis[int(h)] = vis
                            _trace(f"vis hwnd={int(h)} now={int(vis)} peek={int(peeking)} {_trace_ctx(h)}")
                # La barra de Windows oculta deja su hueco reservado: se devuelve el área
                # de trabajo entera cada 1,5 s, pero SOLO mientras la barra está oculta por
                # Nega. Antes se hacía siempre, también con la barra de Windows visible: cada
                # cambio de área de trabajo movía las ventanas maximizadas (sube y baja).
                if _guard_active(now_t) and not peeking and now_t - _guard["wa_last"] >= 1.5:
                    _guard["wa_last"] = now_t
                    release_workareas()
                n += 1
            except Exception as e:
                _log(f"guard_err {e}")
            _t.sleep(0.15)

    threading.Thread(target=loop, daemon=True, name="taskbar-guard").start()
    threading.Thread(target=_hook_loop, daemon=True, name="taskbar-hook").start()
    threading.Thread(target=_alt_tab_loop, daemon=True, name="taskbar-alt-tab").start()


# Windows avisa al instante cuando su barra intenta aparecer (al llevar el ratón abajo, al pulsar la tecla
# Windows, al llegar un aviso…). La escondemos en ese mismo momento, antes de que se pinte encima.
EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, WINEVENT_OUTOFCONTEXT = 0x8002, 0x800B, 0
WinEventProc = ctypes.WINFUNCTYPE(None, wt.HANDLE, wt.DWORD, wt.HWND, wt.LONG, wt.LONG, wt.DWORD, wt.DWORD)
u32.SetWinEventHook.argtypes = (wt.DWORD, wt.DWORD, wt.HMODULE, WinEventProc, wt.DWORD, wt.DWORD, wt.DWORD)
u32.SetWinEventHook.restype = wt.HANDLE
u32.UnhookWinEvent.argtypes = (wt.HANDLE,)
u32.UnhookWinEvent.restype = wt.BOOL
u32.SetTimer.argtypes = (wt.HWND, ctypes.c_size_t, wt.UINT, ctypes.c_void_p)
u32.SetTimer.restype = ctypes.c_size_t


def _hook_loop():
    import time as _t
    trays = set()
    refreshed = 0.0

    def refresh_trays(force=False):
        nonlocal refreshed
        now = _t.time()
        if force or not trays or now - refreshed > 2.0:
            trays.clear()
            trays.update(int(h) for h in _trays())
            refreshed = now

    last_trace = {}

    def cb(hook, event, hwnd, id_obj, id_child, thread, ms):
        if id_obj != 0 or not hwnd or not _guard_active(_t.time()) or _t.time() < _guard["peek_until"]:
            return
        refresh_trays()
        if int(hwnd) not in trays:
            return
        vis = bool(u32.IsWindowVisible(hwnd))
        if event == EVENT_OBJECT_SHOW:
            _trace(f"hook_show hwnd={int(hwnd)} vis={int(vis)} {_trace_ctx(hwnd)}")
        elif vis and _t.time() - last_trace.get(int(hwnd), 0) > 0.5:
            last_trace[int(hwnd)] = _t.time()
            _trace(f"hook_move hwnd={int(hwnd)} {_trace_ctx(hwnd)}")
        if vis:
            _hide_hwnd(hwnd, "hook")
            release_workareas(force=True)
            _log(f"hook_rehid hwnd={int(hwnd)} event={hex(event)}")

    proc = WinEventProc(cb)
    _hook_loop.proc = proc  # que no lo borre el recolector

    # Menú Inicio, buscador o paneles de Windows delante (tecla Windows): se avisa al momento
    # para que la barra de Nega aparezca aunque haya un juego a pantalla completa o una ventana
    # maximizada, como hace la de Windows.
    def fg_cb(hook, event, hwnd, id_obj, id_child, thread, ms):
        try:
            _set_shell_open(_shell_ui_open())
        except Exception:
            pass
        for fn in list(_shell["fg_listeners"]):
            try:
                fn()
            except Exception:
                pass

    fg_proc = WinEventProc(fg_cb)
    _hook_loop.fg_proc = fg_proc
    u32.SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, fg_proc, 0, 0, WINEVENT_OUTOFCONTEXT)
    hooks = []
    hooked_pid = [None]

    def explorer_pid():
        main = explorer_tray_wnd()
        if not main:
            return 0
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(main, ctypes.byref(p))
        return int(p.value)

    def arm():
        """Engancha los avisos al Explorer que hay AHORA. Si Explorer se reinicia (se cuelga,
        lo reinicia una actualización o una app de personalizar la barra), el gancho antiguo
        quedaba apuntando al proceso muerto y la barra nueva de Windows ya no se escondía al
        instante: solo el vigilante, hasta 150 ms tarde, y se veía parpadear."""
        pid = explorer_pid()
        if pid == hooked_pid[0]:
            return
        for hk in hooks:
            try:
                u32.UnhookWinEvent(hk)
            except Exception:
                pass
        hooks.clear()
        if not pid:
            hooked_pid[0] = None
            return
        hooked_pid[0] = pid
        refresh_trays(force=True)
        for ev in (EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE):
            hk = u32.SetWinEventHook(ev, ev, None, proc, pid, 0, WINEVENT_OUTOFCONTEXT)
            if hk:
                hooks.append(hk)
        _log(f"hook_started exp_pid={pid} nega_pid={os.getpid()} trays={list(trays)} hooks={len(hooks)}")
        _trace(f"hook_started exp_pid={pid} trays={list(trays)} {_trace_ctx()}")

    arm()
    # cada 2 s se comprueba si Explorer cambió (un temporizador del propio hilo del gancho)
    u32.SetTimer(None, 0, 2000, None)
    msg = wt.MSG()
    while u32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
        if msg.message == 0x0113:  # WM_TIMER
            try:
                arm()
            except Exception as e:
                _log(f"hook_rearm_err {e}")
            continue
        u32.TranslateMessage(ctypes.byref(msg))
        u32.DispatchMessageW(ctypes.byref(msg))


# ---------- ventana delante maximizada o a pantalla completa ----------
u32.IsZoomed.argtypes = (wt.HWND,)
u32.GetWindowRect.argtypes = (wt.HWND, ctypes.POINTER(wt.RECT))


def _quns_fullscreen():
    try:
        st = wt.DWORD()
        if sh32.SHQueryUserNotificationState(ctypes.byref(st)) == 0:
            return int(st.value) in (2, 3, 4)  # QUNS_BUSY, RUNNING_D3D_FULL_SCREEN, PRESENTATION_MODE
    except Exception:
        pass
    return False


_max_win_cache = {}
_fg_info_cache = {}
WS_EX_TRANSPARENT = 0x20


def _inspect_window_candidate(hwnd, hmon, mr, h_fg):
    cls = ctypes.create_unicode_buffer(64)
    u32.GetClassNameW(hwnd, cls, 64)
    if cls.value == "Progman" and u32.IsWindowVisible(hwnd):
        return ("stop", False, False, "")
    if not u32.IsWindowVisible(hwnd) or u32.IsIconic(hwnd) or u32.GetWindow(hwnd, GW_OWNER):
        return ("skip", False, False, "")
    if cls.value in SKIP_CLASSES:
        return ("skip", False, False, "")
    ex = u32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    if ex & WS_EX_TRANSPARENT:
        return ("skip", False, False, "")
    if (ex & WS_EX_TOOLWINDOW or ex & WS_EX_NOACTIVATE) and not (ex & WS_EX_APPWINDOW):
        return ("skip", False, False, "")
    n = u32.GetWindowTextLengthW(hwnd)
    if n == 0:
        return ("skip", False, False, "")
    cloaked = wt.DWORD()
    dwm.DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, ctypes.byref(cloaked), 4)
    if cloaked.value:
        return ("skip", False, False, "")
    buf = ctypes.create_unicode_buffer(n + 1)
    u32.GetWindowTextW(hwnd, buf, n + 1)
    if buf.value.startswith("Nega"):
        return ("skip", False, False, "")
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    exe_path = _exe(pid.value) or ""
    exe_name = Path(exe_path).name
    if exe_name.lower() in _IGNORE_BG_EXES:
        return ("skip", False, False, "")
    r = wt.RECT()
    u32.GetWindowRect(hwnd, ctypes.byref(r))
    if (r.right - r.left) < 120 or (r.bottom - r.top) < 80:
        return ("skip", False, False, "")
    if hmon and u32.MonitorFromWindow(hwnd, 2) != hmon:
        return ("skip", False, False, "")
    zoomed = bool(u32.IsZoomed(hwnd))
    covers = (r.left <= mr[0] + 2 and r.top <= mr[1] + 2
              and r.right >= mr[2] - 2 and r.bottom >= mr[3] - 2)
    style = u32.GetWindowLongW(hwnd, -16)
    is_max = zoomed or (covers and (hwnd == h_fg or not (style & 0x00C00000)))
    is_full = covers and not zoomed and not (style & 0x00C00000) and not (style & 0x00040000)
    return ("ok", is_max, is_full, exe_name)


def _is_real_maximized_candidate(hwnd, hmon, mr, h_fg):
    st, is_max, _, _ = _inspect_window_candidate(hwnd, hmon, mr, h_fg)
    if st == "stop":
        return "stop"
    return "max" if (st == "ok" and is_max) else "skip"


def has_maximized_window(mon_pt=None):
    """True si existe alguna ventana real maximizada o a pantalla completa en el monitor dado (por defecto, el principal)."""
    import time as _t
    hmon = u32.MonitorFromPoint(wt.POINT(int(mon_pt[0]), int(mon_pt[1])), 2) if mon_pt else u32.MonitorFromPoint(wt.POINT(0, 0), 1)
    now = _t.monotonic()
    key = int(hmon or 0)
    cached = _max_win_cache.get(key)
    if cached and (now - cached[0]) < 0.14:
        return cached[1]
    mr = _mon_rect(hmon)
    h_fg = u32.GetForegroundWindow()
    res = [False]

    def cb(hwnd, _):
        st = _is_real_maximized_candidate(hwnd, hmon, mr, h_fg)
        if st == "stop":
            return False
        if st == "max":
            res[0] = True
            return False
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    if len(_max_win_cache) > 8:
        _max_win_cache.clear()
    _max_win_cache[key] = (now, res[0])
    return res[0]


def _top_non_nega_big():
    """Inspecciona si hay una ventana real maximizada en el monitor principal cuando el foco está en Nega."""
    return has_maximized_window()


def foreground_fullscreen():
    """True si la ventana en primer plano ocupa su monitor entero sin bordes (un juego en
    ventana sin bordes, un vídeo a pantalla completa). Solo mira la de delante: una ventana a
    pantalla completa que se quedó detrás no cuenta."""
    try:
        h = u32.GetForegroundWindow()
        if not h:
            return _still_fullscreen()
        # La barra o la isla de Nega delante = el usuario la está usando (clic en un icono tras la
        # tecla Windows): el vídeo/juego de detrás ya no está delante. Antes contaba como «de paso»
        # y la barra se apartaba en mitad del clic, así que el clic no cambiaba de aplicación.
        if _is_nega_window(h):
            return False
        hmon = u32.MonitorFromWindow(h, 2)
        st, _is_max, is_full, _exe_name = _inspect_window_candidate(h, hmon, _mon_rect(hmon), h)
        if st != "ok":
            return _still_fullscreen()   # el foco está un momento en algo de paso (la barra, el buscador)
        _last_full_fg[0] = h if is_full else 0
        return bool(is_full)
    except Exception:
        return False


def foreground_fullscreen_on(mon_pt=None):
    """Como foreground_fullscreen, pero solo cuenta si el juego está en ese monitor.

    Cada barra pregunta por su pantalla: un juego a pantalla completa en una no debe esconder
    la barra de la otra."""
    if not foreground_fullscreen():
        return False
    if mon_pt is None:
        return True
    try:
        h = u32.GetForegroundWindow()
        # Si lo de delante es algo de paso (el buscador, la barra de otro monitor), el monitor
        # que cuenta es el de la ventana a pantalla completa, no el de lo de paso: si no, un
        # vídeo en el monitor 1 escondía la barra del monitor 2 al pulsarla.
        if _last_full_fg[0] and h != _last_full_fg[0]:
            h = _last_full_fg[0]
        if not h:
            return False
        hmon = u32.MonitorFromPoint(wt.POINT(int(mon_pt[0]), int(mon_pt[1])), 2)
        return u32.MonitorFromWindow(h, 2) == hmon
    except Exception:
        return False


def window_on_monitor_of(hwnd, pt):
    """True si la ventana está en el mismo monitor que el punto (coordenadas de la barra)."""
    try:
        hmon = u32.MonitorFromPoint(wt.POINT(int(pt[0]), int(pt[1])), 2)
        return u32.MonitorFromWindow(wt.HWND(int(hwnd)), 2) == hmon
    except Exception:
        return True


def is_fullscreen_window(hwnd, wait_s=0.18):
    """True si ESA ventana ocupa su monitor entero sin bordes.

    Se mira la ventana y no la de delante porque al restaurarla desde la barra el foco y el
    tamaño tardan unos milisegundos: se reintenta un poco en vez de dar el juego por normal."""
    import time as _t
    deadline = _t.monotonic() + max(0.0, wait_s)
    h = wt.HWND(int(hwnd))
    while True:
        try:
            if not u32.IsWindow(h) or not u32.IsWindowVisible(h):
                return False
            if not u32.IsIconic(h):
                hmon = u32.MonitorFromWindow(h, 2)
                st, _is_max, is_full, _exe_name = _inspect_window_candidate(h, hmon, _mon_rect(hmon), h)
                return st == "ok" and is_full
        except Exception:
            return False
        if _t.monotonic() >= deadline:
            return False
        _t.sleep(0.03)


# Navegadores y reproductores: en un vídeo a pantalla completa no encierran el ratón, así que
# el borde debe sacar la barra como con cualquier ventana maximizada. Un juego a pantalla
# completa sí puede encerrarlo y ahí el borde no debe saltar encima de la partida.
_VIDEO_FULL_EXES = {
    "brave.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "vivaldi.exe",
    "iexplore.exe", "vlc.exe", "mpc-hc64.exe", "mpc-hc.exe", "mpv.exe", "wmplayer.exe",
    "spotify.exe",
}


def game_has_mouse():
    """True si un juego (o vídeo) a pantalla completa delante tiene el ratón «atrapado»: la
    ventana de delante ocupa su monitor entero y el puntero está encerrado en él (ClipCursor,
    lo que hacen los juegos mientras mueves la cámara). Cuando el juego lo suelta (menús, al
    morir) el encierro desaparece y vuelve a valer el borde. Con una sola pantalla el encierro
    coincide con la pantalla y no se distingue: entonces se da por atrapado."""
    try:
        if not foreground_fullscreen():
            return False
        # Un vídeo a pantalla completa (YouTube, VLC…) no atrapa el ratón: el borde debe
        # desplegar la barra. Antes se bloqueaba solo porque el puntero estaba en el mismo
        # monitor y la barra no salía nunca mientras durase el vídeo.
        try:
            _h = u32.GetForegroundWindow()
            _p = wt.DWORD()
            u32.GetWindowThreadProcessId(_h, ctypes.byref(_p))
            if Path(_exe(_p.value) or "").name.lower() in _VIDEO_FULL_EXES:
                return False
        except Exception:
            pass
        # Como hace Windows con su barra: con un juego o vídeo a pantalla completa delante, el
        # borde de ESE monitor no saca la barra nunca. Muchos juegos en pantalla completa
        # exclusiva no encierran el ratón (ClipCursor) y, con dos monitores, la barra salía
        # encima del juego cada vez que el puntero rozaba el borde: se ponía y se quitaba.
        pt = wt.POINT()
        if u32.GetCursorPos(ctypes.byref(pt)):
            if u32.MonitorFromPoint(pt, 2) == u32.MonitorFromWindow(u32.GetForegroundWindow(), 2):
                return True
            return False   # el ratón está en el otro monitor: ahí la barra funciona normal
        clip = wt.RECT()
        if not u32.GetClipCursor(ctypes.byref(clip)):
            return True
        vx, vy = u32.GetSystemMetrics(76), u32.GetSystemMetrics(77)
        vr, vb = vx + u32.GetSystemMetrics(78), vy + u32.GetSystemMetrics(79)
        if (clip.left, clip.top, clip.right, clip.bottom) != (vx, vy, vr, vb):
            return True
        mon = _mon_rect(u32.MonitorFromWindow(u32.GetForegroundWindow(), 2))
        return mon == (vx, vy, vr, vb)
    except Exception:
        return False


def foreground_video_full(mon_pt=None):
    """True si lo que hay a pantalla completa delante es un navegador o un reproductor de
    vídeo, no un juego. En ese caso la barra se aparta con la animación normal, como una
    ventana maximizada, y el borde sigue pudiendo sacarla."""
    try:
        if not foreground_fullscreen_on(mon_pt):
            return False
        h = u32.GetForegroundWindow()
        if _last_full_fg[0] and h != _last_full_fg[0]:
            h = _last_full_fg[0]
        p = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(p))
        return Path(_exe(p.value) or "").name.lower() in _VIDEO_FULL_EXES
    except Exception:
        return False


def foreground_info(mon_pt=None):
    """Devuelve (has_max_on_monitor, is_fullscreen, exe_name) por monitor de forma independiente y determinista."""
    import time as _t
    if mon_pt is not None:
        hmon = u32.MonitorFromPoint(wt.POINT(int(mon_pt[0]), int(mon_pt[1])), 2)
        now = _t.monotonic()
        key = int(hmon or 0)
        cached = _fg_info_cache.get(key)
        if cached and (now - cached[0]) < 0.15:
            return cached[1]
        mr = _mon_rect(hmon)
        h_fg = u32.GetForegroundWindow()
        big = False
        full = bool(h_fg and u32.MonitorFromWindow(h_fg, 2) == hmon and _quns_fullscreen())
        top_exe = ""
        fg_exe = ""

        def cb(hwnd, _):
            nonlocal big, full, top_exe, fg_exe
            st, is_max, is_full, exe_name = _inspect_window_candidate(hwnd, hmon, mr, h_fg)
            if st == "stop":
                return False
            if st == "ok":
                if is_max:
                    big = True
                if is_full:
                    full = True
                if not top_exe and exe_name:
                    top_exe = exe_name
                if hwnd == h_fg and exe_name:
                    fg_exe = exe_name
            return True

        u32.EnumWindows(WNDENUMPROC(cb), 0)
        val = (big, full, fg_exe or top_exe)
        if len(_fg_info_cache) > 8:
            _fg_info_cache.clear()
        _fg_info_cache[key] = (now, val)
        if len(_max_win_cache) > 8:
            _max_win_cache.clear()
        _max_win_cache[key] = (now, big)
        return val

    big = has_maximized_window(None)
    h = u32.GetForegroundWindow()
    if not h:
        return big, _quns_fullscreen() or _still_fullscreen(), ""
    cls = ctypes.create_unicode_buffer(64)
    u32.GetClassNameW(h, cls, 64)
    if cls.value in SKIP_CLASSES or (cls.value.startswith("Chrome_WidgetWin") and _is_nega(h)):
        return big, _quns_fullscreen() or _still_fullscreen(), ""
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
    exe = Path(_exe(pid.value) or "").name
    if exe.lower() in _IGNORE_BG_EXES:
        return big, _quns_fullscreen() or _still_fullscreen(), ""
    r = wt.RECT()
    u32.GetWindowRect(h, ctypes.byref(r))
    mr = _mon_rect(u32.MonitorFromWindow(h, 2))
    covers = (r.left <= mr[0] + 2 and r.top <= mr[1] + 2
              and r.right >= mr[2] - 2 and r.bottom >= mr[3] - 2)
    style = u32.GetWindowLongW(h, -16)
    zoomed = bool(u32.IsZoomed(h))
    # Solo ocultar por fullscreen en D3D exclusivo o ventana real sin barra de título ni marco redimensionable
    full = _quns_fullscreen() or (covers and not zoomed and not (style & 0x00C00000) and not (style & 0x00040000))
    _last_full_fg[0] = h if full else 0
    return big, full, exe


# Ventana a pantalla completa que estaba delante la última vez. Mientras el foco pasa un momento
# por algo que no cuenta (la propia barra de Nega, el buscador, ninguna ventana al cambiar), el
# juego sigue ahí: se mantiene «pantalla completa» en vez de enseñar la isla un instante y volver
# a ocultarla, que es lo que la hacía parpadear encima del juego.
_last_full_fg = [0]


def _is_nega_window(h):
    """True si la ventana es de Nega (barra, isla, Inicio: el Electron se llama Nega.exe)."""
    try:
        pid = wt.DWORD()
        u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value == os.getpid():
            return True
        return Path(_exe(pid.value) or "").name.lower() == "nega.exe"
    except Exception:
        return False


def _still_fullscreen():
    h = _last_full_fg[0]
    if not h:
        return False
    try:
        if not u32.IsWindow(h) or not u32.IsWindowVisible(h) or u32.IsIconic(h):
            _last_full_fg[0] = 0
            return False
        # Una ventana oculta por el compositor (DWM) sigue siendo «visible» para Windows y puede
        # conservar el rectángulo de cuando estaba a pantalla completa. Si no se descarta, una
        # ventana vieja (el vídeo que ya se cerró) seguía contando como pantalla completa mientras
        # el foco estaba en algo de paso (menú Inicio, buscador, la barra) y la barra no salía.
        cloaked = wt.DWORD()
        if dwm.DwmGetWindowAttribute(h, DWMWA_CLOAKED, ctypes.byref(cloaked), 4) == 0 and cloaked.value:
            _last_full_fg[0] = 0
            return False
        r = wt.RECT()
        u32.GetWindowRect(h, ctypes.byref(r))
        mr = _mon_rect(u32.MonitorFromWindow(h, 2))
        covers = r.left <= mr[0] + 2 and r.top <= mr[1] + 2 and r.right >= mr[2] - 2 and r.bottom >= mr[3] - 2
        # Mismo criterio que al detectarla: una ventana MAXIMIZADA también ocupa el monitor entero
        # (la barra de Windows está oculta y el área de trabajo es toda la pantalla). Al salir de un
        # vídeo a pantalla completa el navegador queda maximizado: sin esto seguía contando como
        # pantalla completa y el borde de abajo no sacaba la barra.
        style = u32.GetWindowLongW(h, -16)
        if covers and not u32.IsZoomed(h) and not (style & 0x00C00000) and not (style & 0x00040000):
            return True
    except Exception:
        pass
    _last_full_fg[0] = 0
    return False


def foreground_big():
    """True si la ventana de delante está maximizada o a pantalla completa (para encoger la isla)."""
    return foreground_info()[0]


def _is_nega(h):
    n = u32.GetWindowTextLengthW(h)
    buf = ctypes.create_unicode_buffer(n + 1)
    u32.GetWindowTextW(h, buf, n + 1)
    v = buf.value
    return v in ("Nega", "Nega — Ajustes") or v.startswith(("Nega ·", "Nega -"))


def lower_nega_windows(ms=1800):
    """Baja un momento las ventanas de Nega para que el panel nativo de Windows (Quick Settings,
    flyout de red) salga delante. Vuelve a subirlas sola. Devuelve cuántas bajó."""
    import threading
    import time as _t
    try:
        u32.SetWindowPos.argtypes = (wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int,
                                     ctypes.c_int, ctypes.c_int, wt.UINT)
        u32.SetWindowPos.restype = wt.BOOL
    except Exception:
        pass
    wins = []

    def cb(h, _):
        try:
            if u32.IsWindowVisible(h) and _is_nega(h):
                wins.append(h)
        except Exception:
            pass
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    if not wins:
        return 0
    flags = 0x0001 | 0x0002 | 0x0010  # NOSIZE | NOMOVE | NOACTIVATE
    for h in wins:
        try:
            u32.SetWindowPos(h, wt.HWND(-2), 0, 0, 0, 0, flags)  # HWND_NOTOPMOST
        except Exception:
            pass

    def back():
        _t.sleep(max(0.2, ms / 1000.0))
        for h in wins:
            try:
                if u32.IsWindow(h):
                    u32.SetWindowPos(h, wt.HWND(-1), 0, 0, 0, 0, flags)  # HWND_TOPMOST
            except Exception:
                pass

    threading.Thread(target=back, daemon=True, name="nega-lower").start()
    return len(wins)


# ---------- área de trabajo con toda la pantalla ----------
# La barra de Windows, aunque esté oculta con ShowWindow, sigue reservando sus 48 px de abajo:
# una ventana maximizada dejaba esa franja sin cubrir. Con auto-ocultar activo Windows daba el
# área entera, pero su barra se asomaba al tocar el borde (el parpadeo). Se deja el auto-ocultar
# apagado y se ensancha el área de trabajo sin avisar: con aviso, Explorer la recorta otra vez.
u32.GetMonitorInfoW.argtypes = (wt.HMONITOR, ctypes.c_void_p)


def raise_drag_image():
    """Pone la miniatura que se arrastra por encima de la barra de Nega, como hace Windows.

    La miniatura del Shell vive en una ventana aparte (clase SysDragImage) que también es
    «siempre encima». Si la barra de Nega se sube después, tapa el archivo y se ve raro.
    """
    hits = []

    def cb(h, _):
        try:
            cls = ctypes.create_unicode_buffer(64)
            u32.GetClassNameW(h, cls, 64)
            if cls.value.lower() in ("sysdragimage", "dragimage"):
                hits.append(int(h))
        except Exception:
            pass
        return True

    try:
        u32.EnumWindows(WNDENUMPROC(cb), 0)
    except Exception:
        return 0
    for h in hits:
        try:
            u32.SetWindowPos(wt.HWND(h), wt.HWND(-1), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
        except Exception:
            pass
    _trace(f"raise_drag_image hits={hits}")
    return len(hits)


def _monitors():
    """[(rect, area_trabajo, es_principal)] de todos los monitores."""
    out = []

    class MI(ctypes.Structure):
        _fields_ = [("cbSize", wt.DWORD), ("rcMonitor", wt.RECT), ("rcWork", wt.RECT), ("dwFlags", wt.DWORD)]

    MON = ctypes.WINFUNCTYPE(wt.BOOL, wt.HMONITOR, wt.HDC, ctypes.POINTER(wt.RECT), wt.LPARAM)

    def cb(hm, hdc, prc, lp):
        mi = MI()
        mi.cbSize = ctypes.sizeof(MI)
        if u32.GetMonitorInfoW(hm, ctypes.byref(mi)):
            r, w_ = mi.rcMonitor, mi.rcWork
            out.append(((int(r.left), int(r.top), int(r.right), int(r.bottom)),
                        (int(w_.left), int(w_.top), int(w_.right), int(w_.bottom)), bool(mi.dwFlags & 1)))
        return True

    try:
        u32.EnumDisplayMonitors(None, None, MON(cb), 0)
    except Exception:
        pass
    return out


# ---------- la isla y la barra fuera de Alt+Tab ----------
# skipTaskbar de Electron quita la ventana de la barra, pero Alt+Tab sigue enseñándola.
# Windows solo excluye de Alt+Tab las ventanas de herramienta (WS_EX_TOOLWINDOW).
_NEGA_TITLES = ("Nega", "Nega · isla", "Nega · barra", "Nega · Inicio")


def _is_nega_overlay(title):
    """Ventanas que van siempre encima y no deben salir en Alt+Tab. Ajustes sí sale."""
    if title in _NEGA_TITLES:
        return True
    return (title.startswith("Nega · ") or title.startswith("Nega - ")) and not title.startswith("Nega · Ajustes")


def hide_overlays_from_alt_tab():
    """Marca la isla, la barra y el menú de Inicio como ventanas de herramienta: no salen en Alt+Tab."""
    changed = 0

    def cb(h, _):
        nonlocal changed
        try:
            n = u32.GetWindowTextLengthW(h)
            if not n:
                return True
            buf = ctypes.create_unicode_buffer(n + 1)
            u32.GetWindowTextW(h, buf, n + 1)
            if not _is_nega_overlay(buf.value):
                return True
            pid = wt.DWORD()
            u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if Path(_exe(pid.value) or "").name.lower() not in ("nega.exe", "electron.exe", "nega-nucleo.exe"):
                return True
            ex = u32.GetWindowLongW(h, GWL_EXSTYLE)
            want = (ex | WS_EX_TOOLWINDOW) & ~WS_EX_APPWINDOW
            if want != ex:
                u32.SetWindowLongW(h, GWL_EXSTYLE, want)
                changed += 1
                _trace(f"alt_tab_off hwnd={int(h)} before=0x{ex & 0xFFFFFFFF:08X} after=0x{want & 0xFFFFFFFF:08X}")
        except Exception:
            pass
        return True

    try:
        u32.EnumWindows(WNDENUMPROC(cb), 0)
    except Exception:
        pass
    return changed


def _alt_tab_loop():
    import time as _t
    while True:
        try:
            # siempre, no solo con el vigilante activo: así también cubre ventanas nuevas
            # (el menú de Inicio se crea la primera vez que se abre)
            hide_overlays_from_alt_tab()
        except Exception:
            pass
        _t.sleep(1.5)


_conflict_cache = {"t": 0.0, "list": []}


def detect_conflicts():
    """Detecta si otra app de isla/barra (OpenPixel/NotchPixel) está abierta compitiendo."""
    import time as _t
    now = _t.time()
    if now - _conflict_cache["t"] < 5:
        return _conflict_cache["list"]
    found = []
    for p in psutil.process_iter(["name"]):
        try:
            n = (p.info["name"] or "").lower()
            if "openpixel" in n or "notchpixel" in n:
                label = "OpenPixel" if "openpixel" in n else "NotchPixel"
                if label not in found:
                    found.append(label)
        except Exception:
            pass
    _conflict_cache.update(t=now, list=found)
    return found

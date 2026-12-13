"""Bandeja de iconos ocultos 100 % nativa de Windows 11 para Nega."""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import hashlib
import io
import json
import os
import re
import threading
import time
import winreg
from pathlib import Path

import psutil
from PIL import Image

from .paths import DATA_DIR

u32 = ctypes.WinDLL("user32", use_last_error=True)
g32 = ctypes.WinDLL("gdi32", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
dwm = ctypes.WinDLL("dwmapi")

SW_HIDE, SW_SHOWNA, SW_SHOW = 0, 4, 5
SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE, SWP_SHOWWINDOW = 0x0001, 0x0002, 0x0004, 0x0010, 0x0040
GWL_EXSTYLE = -20
WS_EX_TRANSPARENT = 0x00000020
WS_EX_TOOLWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE = 0x00000080, 0x00080000, 0x08000000
LWA_ALPHA = 0x00000002
DWMWA_CLOAK = 13
DWMWA_CLOAKED = 14
PW_RENDERFULLCONTENT = 0x00000002
SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN = 76, 77

WNDENUMPROC = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
u32.FindWindowW.argtypes = (wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowW.restype = wt.HWND
u32.FindWindowExW.argtypes = (wt.HWND, wt.HWND, wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowExW.restype = wt.HWND
u32.EnumChildWindows.argtypes = (wt.HWND, WNDENUMPROC, wt.LPARAM)
u32.EnumChildWindows.restype = wt.BOOL
u32.IsWindowVisible.argtypes = (wt.HWND,)
u32.IsWindowVisible.restype = wt.BOOL
u32.ShowWindow.argtypes = (wt.HWND, ctypes.c_int)
u32.ShowWindow.restype = wt.BOOL
u32.GetWindowLongW.argtypes = (wt.HWND, ctypes.c_int)
u32.GetWindowLongW.restype = ctypes.c_long
u32.SetWindowLongW.argtypes = (wt.HWND, ctypes.c_int, ctypes.c_long)
u32.SetWindowLongW.restype = ctypes.c_long
u32.SetLayeredWindowAttributes.argtypes = (wt.HWND, wt.COLORREF, ctypes.c_ubyte, wt.DWORD)
u32.SetLayeredWindowAttributes.restype = wt.BOOL
u32.SetWindowPos.argtypes = (wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT)
u32.SetWindowPos.restype = wt.BOOL
u32.GetWindowRect.argtypes = (wt.HWND, ctypes.POINTER(wt.RECT))
u32.GetWindowRect.restype = wt.BOOL
u32.GetForegroundWindow.restype = wt.HWND
u32.SetForegroundWindow.argtypes = (wt.HWND,)
u32.SetForegroundWindow.restype = wt.BOOL
u32.BringWindowToTop.argtypes = (wt.HWND,)
u32.GetWindowThreadProcessId.argtypes = (wt.HWND, ctypes.POINTER(wt.DWORD))
u32.GetWindowThreadProcessId.restype = wt.DWORD
u32.AttachThreadInput.argtypes = (wt.DWORD, wt.DWORD, wt.BOOL)
u32.GetCursorPos.argtypes = (ctypes.POINTER(wt.POINT),)
u32.GetSystemMetrics.argtypes = (ctypes.c_int,)
u32.PostMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
u32.PrintWindow.argtypes = (wt.HWND, wt.HDC, wt.UINT)
u32.GetDC.argtypes = (wt.HWND,)
u32.GetDC.restype = wt.HDC
u32.ReleaseDC.argtypes = (wt.HWND, wt.HDC)
k32.GetCurrentThreadId.restype = wt.DWORD
dwm.DwmSetWindowAttribute.argtypes = (wt.HWND, wt.DWORD, ctypes.c_void_p, wt.DWORD)
# Sin argtypes, ctypes pasa los handles como int de 32 bits y falla con handles altos
# ("OverflowError: int too long to convert"), lo que hacía que la bandeja leyera mal a ratos.
g32.CreateCompatibleDC.argtypes = (wt.HDC,)
g32.CreateCompatibleDC.restype = wt.HDC
g32.CreateDIBSection.argtypes = (wt.HDC, ctypes.c_void_p, wt.UINT, ctypes.POINTER(ctypes.c_void_p), wt.HANDLE, wt.DWORD)
g32.CreateDIBSection.restype = wt.HBITMAP
g32.SelectObject.argtypes = (wt.HDC, wt.HGDIOBJ)
g32.SelectObject.restype = wt.HGDIOBJ
g32.DeleteObject.argtypes = (wt.HGDIOBJ,)
g32.DeleteObject.restype = wt.BOOL
g32.DeleteDC.argtypes = (wt.HDC,)
g32.DeleteDC.restype = wt.BOOL
dwm.DwmSetWindowAttribute.restype = ctypes.c_long

_LOG_PATH = DATA_DIR / "tray_native.log"


def _log(msg: str) -> None:
    try:
        _LOG_PATH.parent.mkdir(parents=True, exist_ok=True)
        prev = _LOG_PATH.read_text(encoding="utf-8", errors="ignore").splitlines()[-140:] if _LOG_PATH.exists() else []
        prev.append(f"{time.strftime('%H:%M:%S')} {msg}")
        _LOG_PATH.write_text("\n".join(prev) + "\n", encoding="utf-8")
    except Exception:
        pass

_UIA_CLSID = "{FF48DBA4-60EF-4201-AA87-54103EEF594E}"
_UIA_LOCK = threading.Lock()
_UIA_MOD = None

_DYNAMIC_LIVE_TRAY_EXES = {
    "batteryhub.exe", "eartrumpet.exe", "obs64.exe", "voicemeeter.exe", "voicemeeterpro.exe", "sharex.exe",
}
_CACHE_LOCK = threading.Lock()
_ICON_PNG_CACHE: dict[str, bytes] = {}
_SNAPSHOT_CACHE: dict[tuple, tuple[float, list[dict]]] = {}

_TRAY_KNOWN = {
    "{6D809377-6AF0-444B-8957-A3773F02200E}": os.environ.get("ProgramW6432", r"C:\Program Files"),
    "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}": os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"),
    "{F38BF404-1D43-42F2-9305-67DE0B28FC23}": os.environ.get("WINDIR", r"C:\Windows"),
    "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}": os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "System32"),
    "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}": os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "SysWOW64"),
}

_GENERIC_HOST_EXES = {"electron.exe", "python.exe", "pythonw.exe", "node.exe", "java.exe", "javaw.exe",
                      "rundll32.exe", "powershell.exe", "pwsh.exe", "cmd.exe", "wscript.exe", "cscript.exe"}
_SHELL_HOST_EXES = {
    "explorer.exe", "rundll32.exe", "taskmgr.exe", "mmc.exe", "svchost.exe",
    "textinputhost.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe",
    "searchhost.exe", "lockapp.exe", "applicationframehost.exe",
}

_BROWSER_AND_WINDOW_ONLY_EXES = {
    "brave.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe",
    "orca.exe", "code.exe", "cursor.exe", "claude.exe", "antigravity.exe",
    "python.exe", "pythonw.exe", "vlc.exe",
}

_TRAY_FRIENDLY = {
    "whatsapp.root.exe": "WhatsApp",
    "phoneexperiencehost.exe": "Enlace Móvil",
    "securityhealthsystray.exe": "Seguridad de Windows",
    "radeonsoftware.exe": "AMD Software: Adrenalin Edition",
    "amdinstallmanager.exe": "AMD Install Manager",
    "lghub_system_tray.exe": "Logitech G HUB",
    "batteryhub.exe": "BatteryHub",
    "skydimo-core.exe": "Skydimo",
    "wallpaper64.exe": "Wallpaper Engine",
    "translucenttb.exe": "TranslucentTB",
    "notchpixel.exe": "NotchPixel",
    "teraboxunite.exe": "TeraBox",
    "terabox.exe": "TeraBox",
    "googledrivefs.exe": "Google Drive",
    "geminiapplauncher.exe": "Gemini",
    "steam.exe": "Steam",
    "discord.exe": "Discord",
    "obs64.exe": "OBS Studio",
    "eartrumpet.exe": "EarTrumpet",
    "qbittorrent.exe": "qBittorrent",
    "vgtray.exe": "Riot Vanguard",
    "riotclientservices.exe": "Riot Client",
    "electron.exe": "Nega",
    "nega.exe": "Nega",
}


class _BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wt.DWORD),
        ("biWidth", ctypes.c_long),
        ("biHeight", ctypes.c_long),
        ("biPlanes", wt.WORD),
        ("biBitCount", wt.WORD),
        ("biCompression", wt.DWORD),
        ("biSizeImage", wt.DWORD),
        ("biXPelsPerMeter", ctypes.c_long),
        ("biYPelsPerMeter", ctypes.c_long),
        ("biClrUsed", wt.DWORD),
        ("biClrImportant", wt.DWORD),
    ]


def expand_known_path(p: str) -> str:
    s = str(p or "").strip()
    up = s.upper()
    for guid, val in _TRAY_KNOWN.items():
        if up.startswith(guid):
            return val + s[len(guid):]
    return os.path.expandvars(s)


def _explorer_tray() -> int:
    from . import taskbar as _tb
    return _tb.explorer_tray_wnd() or 0


def _item_id(prefix: str, key: str) -> str:
    h = hashlib.sha1(f"{prefix}:{key}".encode("utf-8", errors="ignore")).hexdigest()[:16]
    return f"{prefix}_{h}"


def extract_live_cell_png(full_im: Image.Image, box: tuple[int, int, int, int], size: int = 40) -> bytes | None:
    """Recorta una celda del flyout nativo y quita solo el fondo conectado al borde exterior (conserva iconos oscuros)."""
    l, t, r, b = [int(v) for v in box]
    l = max(0, l)
    t = max(0, t)
    r = min(full_im.width, r)
    b = min(full_im.height, b)
    if (r - l) < 10 or (b - t) < 10:
        return None
    cell = full_im.crop((l, t, r, b)).convert("RGBA")
    cw, ch = cell.size
    px = cell.load()

    # Muestrear fondo en el borde exterior (sin entrar al padding del glifo)
    corners = [px[0, 0][:3], px[cw - 1, 0][:3], px[0, ch - 1][:3], px[cw - 1, ch - 1][:3]]
    bg_r = sum(c[0] for c in corners) // 4
    bg_g = sum(c[1] for c in corners) // 4
    bg_b = sum(c[2] for c in corners) // 4

    def bg_dist(x: int, y: int) -> int:
        pr, pg, pb, _ = px[x, y]
        return max(abs(pr - bg_r), abs(pg - bg_g), abs(pb - bg_b))

    visited = bytearray(cw * ch)
    queue: list[tuple[int, int]] = []
    for x in range(cw):
        queue.append((x, 0))
        queue.append((x, ch - 1))
    for y in range(1, ch - 1):
        queue.append((0, y))
        queue.append((cw - 1, y))

    for sx, sy in queue:
        idx = sy * cw + sx
        if not visited[idx] and bg_dist(sx, sy) <= 22:
            visited[idx] = 1

    head = 0
    seeds = [(i % cw, i // cw) for i, v in enumerate(visited) if v]
    while head < len(seeds):
        cx, cy = seeds[head]
        head += 1
        px[cx, cy] = (0, 0, 0, 0)
        for nx, ny in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
            if 0 <= nx < cw and 0 <= ny < ch:
                nidx = ny * cw + nx
                if not visited[nidx]:
                    d = bg_dist(nx, ny)
                    if d <= 22:
                        visited[nidx] = 1
                        seeds.append((nx, ny))
                    elif d <= 36:
                        pr, pg, pb, pa = px[nx, ny]
                        alpha = int(pa * ((d - 22) / 14.0))
                        px[nx, ny] = (pr, pg, pb, max(0, min(255, alpha)))
                        visited[nidx] = 2

    bbox = cell.getbbox()
    if not bbox:
        return None
    cropped = cell.crop(bbox)
    bw, bh = cropped.size
    if bw <= 0 or bh <= 0:
        return None
    # Nunca reescalar hacia arriba un glifo de 16-20 px (provoca desenfoque): conservar 1:1 nítido
    if bw <= size and bh <= size:
        side = max(18, bw, bh)
        canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
        canvas.paste(cropped, ((side - bw) // 2, (side - bh) // 2), cropped)
    else:
        scale = min(size / max(1, bw), size / max(1, bh))
        nw = max(1, int(round(bw * scale)))
        nh = max(1, int(round(bh * scale)))
        resized = cropped.resize((nw, nh), Image.LANCZOS)
        canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        canvas.paste(resized, ((size - nw) // 2, (size - nh) // 2), resized)
    buf = io.BytesIO()
    canvas.save(buf, "PNG")
    return buf.getvalue()


def _capture_window_bitmap(hwnd: int) -> tuple[Image.Image | None, tuple[int, int, int, int]]:
    rc = wt.RECT()
    if not u32.GetWindowRect(wt.HWND(hwnd), ctypes.byref(rc)):
        return None, (0, 0, 0, 0)
    w = int(rc.right - rc.left)
    h = int(rc.bottom - rc.top)
    if w < 12 or h < 12:
        return None, (rc.left, rc.top, rc.right, rc.bottom)

    hdc = u32.GetDC(0)
    mdc = g32.CreateCompatibleDC(hdc)
    bmi = _BITMAPINFOHEADER(
        biSize=ctypes.sizeof(_BITMAPINFOHEADER),
        biWidth=w,
        biHeight=-h,
        biPlanes=1,
        biBitCount=32,
    )
    bits = ctypes.c_void_p()
    hb = g32.CreateDIBSection(mdc, ctypes.byref(bmi), 0, ctypes.byref(bits), None, 0)
    if not hb or not bits.value:
        if hb:
            g32.DeleteObject(hb)
        g32.DeleteDC(mdc)
        u32.ReleaseDC(0, hdc)
        return None, (rc.left, rc.top, rc.right, rc.bottom)

    old = g32.SelectObject(mdc, hb)
    ok = u32.PrintWindow(wt.HWND(hwnd), mdc, PW_RENDERFULLCONTENT)
    im = None
    if ok:
        raw = (ctypes.c_ubyte * (w * h * 4)).from_address(bits.value)
        im = Image.frombuffer("RGBA", (w, h), bytes(raw), "raw", "BGRA", 0, 1).copy()
    g32.SelectObject(mdc, old)
    g32.DeleteObject(hb)
    g32.DeleteDC(mdc)
    u32.ReleaseDC(0, hdc)
    return im, (int(rc.left), int(rc.top), int(rc.right), int(rc.bottom))


def _get_uia():
    global _UIA_MOD
    import comtypes
    import comtypes.client

    try:
        ctypes.windll.ole32.CoInitializeEx(None, 2)  # COINIT_APARTMENTTHREADED
    except Exception:
        pass
    if _UIA_MOD is None:
        _UIA_MOD = comtypes.client.GetModule("UIAutomationCore.dll")
    U = _UIA_MOD
    uia = comtypes.client.CreateObject(_UIA_CLSID, interface=U.IUIAutomation)
    return uia, U


def _offscreen_xy() -> tuple[int, int]:
    try:
        vx = int(u32.GetSystemMetrics(SM_XVIRTUALSCREEN))
        vy = int(u32.GetSystemMetrics(SM_YVIRTUALSCREEN))
        return vx - 2400, vy - 2400
    except Exception:
        return -3200, -3200


def _cloak_and_park(hwnd: int, park: bool = True, alpha_zero: bool = True) -> None:
    if not hwnd:
        return
    if alpha_zero:
        try:
            ex = u32.GetWindowLongW(wt.HWND(hwnd), GWL_EXSTYLE)
            if not (ex & WS_EX_LAYERED):
                u32.SetWindowLongW(wt.HWND(hwnd), GWL_EXSTYLE, ex | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            u32.SetLayeredWindowAttributes(wt.HWND(hwnd), 0, 0, LWA_ALPHA)
        except Exception:
            pass
    try:
        cloaked = ctypes.c_int(1)
        dwm.DwmSetWindowAttribute(wt.HWND(hwnd), DWMWA_CLOAK, ctypes.byref(cloaked), 4)
    except Exception:
        pass
    if park:
        try:
            ox, oy = _offscreen_xy()
            u32.SetWindowPos(wt.HWND(hwnd), None, ox, oy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
        except Exception:
            pass


def _restore_ov_hidden(ov: int, old_rc: wt.RECT, orig_ex: int) -> None:
    if not ov:
        return
    try:
        u32.ShowWindow(wt.HWND(ov), SW_HIDE)
        try:
            u32.SetLayeredWindowAttributes(wt.HWND(ov), 0, 255, LWA_ALPHA)
        except Exception:
            pass
        if old_rc.right > old_rc.left:
            u32.SetWindowPos(wt.HWND(ov), None, old_rc.left, old_rc.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
        u32.SetWindowLongW(wt.HWND(ov), GWL_EXSTYLE, orig_ex & ~(WS_EX_LAYERED | WS_EX_TRANSPARENT))
        uncloak = ctypes.c_int(0)
        dwm.DwmSetWindowAttribute(wt.HWND(ov), DWMWA_CLOAK, ctypes.byref(uncloak), 4)
    except Exception:
        pass


def _force_foreground(hwnd: int) -> None:
    if not hwnd:
        return
    fg = u32.GetForegroundWindow()
    if fg == hwnd:
        return
    cur_tid = k32.GetCurrentThreadId()
    fg_tid = u32.GetWindowThreadProcessId(wt.HWND(fg), None) if fg else 0
    tgt_tid = u32.GetWindowThreadProcessId(wt.HWND(hwnd), None)
    att_fg = bool(fg_tid and fg_tid != cur_tid and u32.AttachThreadInput(cur_tid, fg_tid, True))
    att_tgt = bool(tgt_tid and tgt_tid != cur_tid and tgt_tid != fg_tid and u32.AttachThreadInput(cur_tid, tgt_tid, True))
    try:
        u32.BringWindowToTop(wt.HWND(hwnd))
        u32.SetForegroundWindow(wt.HWND(hwnd))
    except Exception:
        pass
    finally:
        if att_fg:
            u32.AttachThreadInput(cur_tid, fg_tid, False)
        if att_tgt:
            u32.AttachThreadInput(cur_tid, tgt_tid, False)


def _uia_overflow_buttons(uia, U, ov_hwnd: int):
    if not ov_hwnd:
        return []
    candidates = []
    bridge = u32.FindWindowExW(wt.HWND(ov_hwnd), None, "Windows.UI.Composition.DesktopWindowContentBridge", None)
    if bridge:
        candidates.append(bridge)
    candidates.append(ov_hwnd)

    def _child_cb(ch, _):
        if int(ch) not in candidates:
            candidates.append(int(ch))
        return True

    try:
        u32.EnumChildWindows(wt.HWND(ov_hwnd), WNDENUMPROC(_child_cb), 0)
    except Exception:
        pass

    cond = uia.CreatePropertyCondition(U.UIA_ControlTypePropertyId, U.UIA_ButtonControlTypeId)
    for root_hwnd in candidates:
        try:
            root = uia.ElementFromHandle(wt.HWND(root_hwnd))
        except Exception:
            root = None
        if not root:
            continue
        arr = root.FindAll(U.TreeScope_Descendants, cond)
        if not arr or arr.Length == 0:
            arr = root.FindAll(U.TreeScope_Children, uia.CreateTrueCondition())
        out = []
        for i in range(arr.Length if arr else 0):
            el = arr.GetElement(i)
            try:
                name = (el.CurrentName or "").strip()
                aid = (el.CurrentAutomationId or "").strip()
                rc = el.CurrentBoundingRectangle
                w = int(rc.right - rc.left)
                h = int(rc.bottom - rc.top)
                if w < 10 or h < 10 or (not name and aid != "NotifyItemIcon"):
                    continue
                out.append((el, name, aid, (int(rc.left), int(rc.top), int(rc.right), int(rc.bottom))))
            except Exception:
                continue
        if out:
            return out
    return []


def _guard_peek_tray(seconds: float, auto_show: bool = False) -> None:
    try:
        from . import taskbar
        taskbar.guard_peek(seconds, auto_show=auto_show)
    except Exception:
        pass


def _find_chevron_button(uia, U, shell: int):
    roots = [shell]
    def _cb(ch, _):
        roots.append(int(ch))
        return True
    try:
        u32.EnumChildWindows(wt.HWND(shell), WNDENUMPROC(_cb), 0)
    except Exception:
        pass
    cond = uia.CreatePropertyCondition(U.UIA_ControlTypePropertyId, U.UIA_ButtonControlTypeId)
    fallback_btn = None
    for rh in roots:
        try:
            root = uia.ElementFromHandle(wt.HWND(rh))
            if not root:
                continue
            btns = root.FindAll(U.TreeScope_Descendants, cond)
            for i in range(btns.Length if btns else 0):
                b = btns.GetElement(i)
                aid = (b.CurrentAutomationId or "").lower()
                nm = (b.CurrentName or "").lower()
                if any(k in nm for k in ("iconos ocultos", "hidden icons", "desbordamiento", "overflow", "show hidden")):
                    return b, aid, nm
                if "chevron" in aid or "overflow" in aid:
                    fallback_btn = (b, aid, nm)
        except Exception:
            continue
    return fallback_btn or (None, "", "")


def _wake_overflow(uia, U, force: bool = False) -> tuple[int, dict | None]:
    """Despierta TopLevelWindowForOverflowXamlIsland silenciosamente y devuelve (ov, shell_state) sin cerrarlo antes de leerlo."""
    pre_ov = u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)
    if pre_ov and not force and u32.IsWindowVisible(wt.HWND(pre_ov)) and _uia_overflow_buttons(uia, U, pre_ov):
        return pre_ov, None

    shell = _explorer_tray()
    if not shell:
        _log("wake no Shell_TrayWnd")
        return 0, None

    was_vis = bool(u32.IsWindowVisible(wt.HWND(shell)))
    old_ex = u32.GetWindowLongW(wt.HWND(shell), GWL_EXSTYLE)
    prev_fg = u32.GetForegroundWindow()
    orig_ov_ex = (u32.GetWindowLongW(wt.HWND(pre_ov), GWL_EXSTYLE) & ~(WS_EX_LAYERED | WS_EX_TRANSPARENT)) if pre_ov else 0
    state = {"shell": shell, "was_vis": was_vis, "old_ex": old_ex, "prev_fg": prev_fg, "fg_changed": False, "orig_ov_ex": orig_ov_ex}

    def _wait_ready_ov(polls: int = 120) -> tuple[int, bool]:
        for idx_p in range(polls):
            time.sleep(0.002)
            found = u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)
            if found:
                if not state["orig_ov_ex"]:
                    try:
                        state["orig_ov_ex"] = u32.GetWindowLongW(wt.HWND(found), GWL_EXSTYLE) & ~(WS_EX_LAYERED | WS_EX_TRANSPARENT)
                    except Exception:
                        pass
                _cloak_and_park(found, park=True, alpha_zero=True)
                if idx_p % 3 == 0:
                    vis = bool(u32.IsWindowVisible(wt.HWND(found)))
                    rc = wt.RECT()
                    u32.GetWindowRect(wt.HWND(found), ctypes.byref(rc))
                    if vis and (rc.right - rc.left) > 10 and (rc.bottom - rc.top) > 10:
                        if _uia_overflow_buttons(uia, U, found):
                            return found, True
        found = u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)
        if found:
            _cloak_and_park(found, park=True, alpha_zero=True)
            if _uia_overflow_buttons(uia, U, found):
                return found, True
        return found, False

    _guard_peek_tray(3.5, auto_show=False)
    ov = pre_ov
    ready = False
    try:
        if pre_ov:
            _cloak_and_park(pre_ov, park=True, alpha_zero=True)

        # Despertar la bandeja NO necesita enseñar Shell_TrayWnd: UIA encuentra el chevron y lo
        # invoca aunque la barra esté oculta. Mostrarla aquí era lo que hacía parpadear la barra
        # nativa cada pocos segundos (el sondeo de iconos de la bandeja).
        b, aid, nm = _find_chevron_button(uia, U, shell)
        if b is None and not was_vis:
            # respaldo: solo si el chevron no aparece oculto, se muestra el "fantasma" transparente
            u32.SetWindowLongW(wt.HWND(shell), GWL_EXSTYLE, old_ex | WS_EX_LAYERED)
            u32.SetLayeredWindowAttributes(wt.HWND(shell), 0, 0, LWA_ALPHA)
            u32.ShowWindow(wt.HWND(shell), SW_SHOW)
            time.sleep(0.08)
            b, aid, nm = _find_chevron_button(uia, U, shell)
        if b is not None:
            invoked = False
            try:
                inv = b.GetCurrentPattern(U.UIA_InvokePatternId).QueryInterface(U.IUIAutomationInvokePattern)
                inv.Invoke()
                invoked = True
            except Exception:
                try:
                    tog = b.GetCurrentPattern(U.UIA_TogglePatternId).QueryInterface(U.IUIAutomationTogglePattern)
                    tog.Toggle()
                    invoked = True
                except Exception:
                    pass
            if invoked:
                ov, ready = _wait_ready_ov(45)
                _log(f"wake chevron aid={aid!r} nm={nm!r} ov={ov} ready={ready}")

        if not ready:
            from . import winput
            _force_foreground(shell)
            state["fg_changed"] = True
            time.sleep(0.06)
            winput.combo("win+b")
            time.sleep(0.11)
            winput.combo("space")
            ov, ready = _wait_ready_ov(55)
            if not ready:
                winput.combo("enter")
                ov, ready = _wait_ready_ov(35)
            _log(f"wake win+b ov={ov} ready={ready} pre_ov={pre_ov} was_vis={was_vis}")
    except Exception as exc:
        _log(f"wake err={exc!r}")
    return (ov or u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)), state


def _restore_shell_state(state: dict | None, restore_fg: bool = True) -> None:
    if not state:
        return
    try:
        if restore_fg and state.get("fg_changed") and state.get("prev_fg") and state["prev_fg"] != state["shell"]:
            _force_foreground(state["prev_fg"])
    except Exception:
        pass
    try:
        if not state["was_vis"]:
            u32.ShowWindow(wt.HWND(state["shell"]), SW_HIDE)
            u32.SetWindowLongW(wt.HWND(state["shell"]), GWL_EXSTYLE, state["old_ex"])
    except Exception:
        pass
    _guard_peek_tray(0.0, auto_show=False)


def _match_exe_for_label(label: str, notify_entries: list[dict]) -> dict | None:
    low = (label or "").lower()
    if not low:
        return None
    for e in notify_entries:
        bn_stem = Path(e["bn"]).stem.lower().replace(".root", "")
        if bn_stem and len(bn_stem) >= 3 and bn_stem in low:
            return e
        nm_low = (e["name"] or "").lower()
        if nm_low and len(nm_low) >= 3 and (nm_low in low or low.startswith(nm_low)):
            return e
    tokens = [t for t in re.split(r"[^a-z0-9]+", low) if len(t) >= 4]
    for e in notify_entries:
        hay = f"{e['bn']} {e['name']}".lower()
        if any(t in hay for t in tokens):
            return e
    return None


def _read_win11_overflow_uia(notify_entries: list[dict], wake: bool = True) -> list[dict]:
    """Lee en vivo los iconos reales de TopLevelWindowForOverflowXamlIsland con sus bitmaps reales."""
    with _UIA_LOCK:
        try:
            uia, U = _get_uia()
        except Exception as exc:
            _log(f"read uia init err={exc!r}")
            return []
        ov = u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)
        already_open = bool(ov and u32.IsWindowVisible(wt.HWND(ov)) and _uia_overflow_buttons(uia, U, ov))
        if not already_open and not wake:
            return []
        shell_state = None
        if not already_open:
            ov, shell_state = _wake_overflow(uia, U, force=bool(ov))
        if not ov:
            _restore_shell_state(shell_state)
            _log("read no ov")
            return []

        was_vis = already_open
        old_rc = wt.RECT()
        u32.GetWindowRect(wt.HWND(ov), ctypes.byref(old_rc))
        old_ex = (shell_state.get("orig_ov_ex") if shell_state else 0) or (
            u32.GetWindowLongW(wt.HWND(ov), GWL_EXSTYLE) & ~(WS_EX_LAYERED | WS_EX_TRANSPARENT)
        )
        items_out: list[dict] = []
        try:
            if not was_vis:
                _cloak_and_park(ov, park=True, alpha_zero=True)
                u32.SetWindowLongW(wt.HWND(ov), GWL_EXSTYLE, old_ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE)
                u32.SetLayeredWindowAttributes(wt.HWND(ov), 0, 0, LWA_ALPHA)
                ox, oy = _offscreen_xy()
                u32.SetWindowPos(wt.HWND(ov), None, ox, oy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW)
                time.sleep(0.05)

            btns = _uia_overflow_buttons(uia, U, ov)
            if not btns and wake and not was_vis and not shell_state:
                ov2, shell_state = _wake_overflow(uia, U, force=True)
                if ov2:
                    ov = ov2
                    _cloak_and_park(ov, park=True, alpha_zero=True)
                    u32.ShowWindow(wt.HWND(ov), SW_SHOWNA)
                    time.sleep(0.06)
                    btns = _uia_overflow_buttons(uia, U, ov)
            if not btns and wake and not was_vis:
                # la primera invocación a veces no abre el panel (justo tras cerrarlo, al cambiar
                # de monitor…). Se reintenta una vez antes de dar la bandeja por vacía.
                time.sleep(0.12)
                ov_r, _st_r = _wake_overflow(uia, U, force=True)
                if ov_r:
                    ov = ov_r
                    _cloak_and_park(ov, park=True, alpha_zero=True)
                    u32.ShowWindow(wt.HWND(ov), SW_SHOWNA)
                    time.sleep(0.06)
                    btns = _uia_overflow_buttons(uia, U, ov)
            if not btns:
                _log(f"read 0 btns ov={ov}")
                return []

            # Sin recortes de la ventana de Windows: el icono real lo aporta el receptor de bandeja
            # (nega.traytap, ver _apply_tap); si no lo hay, el del programa.
            for idx, (_el, name, aid, brc) in enumerate(btns):
                # Hay iconos (BlueStacks, por ejemplo) cuyo botón de UIA no trae nombre. No se puede
                # adivinar aquí: se marcan y `_apply_tap` los empareja con el icono que el receptor
                # vio y que ningún otro elemento ha reclamado.
                m = _match_exe_for_label(name, notify_entries)
                exe = m["exe"] if m else ""
                bn = m["bn"] if m else f"uia:{re.sub(r'[^a-z0-9]+', '_', name.lower()).strip('_') or idx}"
                sys_tgt = (m.get("systemTarget") or "") if m else ""
                if bn == "nega.exe" or (name or "").strip().lower().startswith("nega"):
                    sys_tgt = "nega"
                iid = _item_id("uia", f"{idx}:{name}:{aid}")
                has_live = False
                items_out.append({
                    "id": iid,
                    "name": (name or (m["name"] if m else "App"))[:60],
                    "exe": exe,
                    "bn": bn,
                    "systemTarget": sys_tgt,
                    "native": True,
                    "uiaIndex": idx,
                    "hasLiveIcon": has_live,
                })
            _log(f"read ok count={len(items_out)}")
        except Exception as exc:
            _log(f"read err={exc!r}")
            return []
        finally:
            if not was_vis:
                _restore_ov_hidden(ov, old_rc, old_ex)
            _restore_shell_state(shell_state, restore_fg=True)
        return items_out


def _has_bluetooth_radio() -> bool:
    try:
        bt = ctypes.WinDLL("BluetoothAPIs.dll")
        class FIND_PARAMS(ctypes.Structure):
            _fields_ = [("dwSize", wt.DWORD)]
        fp = FIND_PARAMS(dwSize=ctypes.sizeof(FIND_PARAMS))
        h = wt.HANDLE()
        f = bt.BluetoothFindFirstRadio(ctypes.byref(fp), ctypes.byref(h))
        if f:
            if h.value:
                ctypes.windll.kernel32.CloseHandle(h)
            bt.BluetoothFindRadioClose(f)
            return True
    except Exception:
        pass
    return False


def _nega_running_exe(running_list: list[tuple[str, str]]) -> str:
    for bn, exe in running_list:
        low = exe.lower()
        if bn in ("nega.exe", "electron.exe") and ("nega" in low or r"\isla\node_modules\electron" in low):
            return exe
    return ""


def _running_exe_index() -> tuple[dict[str, str], dict[str, str], list[tuple[str, str]]]:
    by_full: dict[str, str] = {}
    by_bn: dict[str, str] = {}
    pairs: list[tuple[str, str]] = []
    for p in psutil.process_iter(["exe"]):
        try:
            exe = p.info.get("exe") or ""
            if not exe:
                continue
            bn = Path(exe).name.lower()
            by_full[exe.lower()] = exe
            by_bn.setdefault(bn, exe)
            pairs.append((bn, exe))
        except Exception:
            continue
    return by_full, by_bn, pairs


def read_notify_icon_settings(show_all: bool = False) -> list[dict]:
    """Lee HKCU\\Control Panel\\NotifyIconSettings contra procesos vivos, sin descartar apps reales por falta de tooltip."""
    by_full, by_bn, pairs = _running_exe_index()
    out: list[dict] = []
    seen_keys: set[tuple[str, str]] = set()
    nega_exe = _nega_running_exe(pairs)

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\NotifyIconSettings") as root:
            i = 0
            while True:
                try:
                    sub = winreg.EnumKey(root, i)
                    i += 1
                except OSError:
                    break
                try:
                    with winreg.OpenKey(root, sub) as k:
                        exe_raw, _ = winreg.QueryValueEx(k, "ExecutablePath")
                        exe = expand_known_path(str(exe_raw))
                        bn = Path(exe).name.lower()
                        if not bn.endswith(".exe"):
                            continue
                        if bn in _SHELL_HOST_EXES:
                            continue

                        # Coincidencia por ruta exacta primero; después por ejecutable (para updates de WhatsApp/Discord)
                        real_exe = by_full.get(exe.lower())
                        if not real_exe:
                            if bn in _GENERIC_HOST_EXES:
                                # Electron, Python, Node, Java… alojan programas distintos: solo cuenta la
                                # ruta exacta (p. ej. "2S2H Discord Presence" con pythonw.exe no es el
                                # pythonw.exe de Nega)
                                continue
                            real_exe = by_bn.get(bn)
                        if not real_exe:
                            continue

                        if not show_all and bn in _BROWSER_AND_WINDOW_ONLY_EXES:
                            continue

                        try:
                            promoted, _ = winreg.QueryValueEx(k, "IsPromoted")
                        except OSError:
                            promoted = 0
                        if not show_all and promoted == 1:
                            continue

                        try:
                            tip, _ = winreg.QueryValueEx(k, "InitialTooltip")
                        except OSError:
                            tip = ""
                        try:
                            uid, _ = winreg.QueryValueEx(k, "UID")
                        except OSError:
                            uid = ""

                        is_nega = ("nega" in real_exe.lower() and bn in ("nega.exe", "electron.exe"))
                        if bn == "batteryhub.exe" and ("no se encontraron" in str(tip or "").lower() or not str(tip or "").strip()):
                            continue
                        dedup_key = (real_exe.lower() if bn == "electron.exe" else bn, str(uid) if bn == "batteryhub.exe" else "")
                        if dedup_key in seen_keys:
                            continue
                        seen_keys.add(dedup_key)

                        first_tip = str(tip or "").replace("\r", "").splitlines()[0].strip() if tip else ""
                        if first_tip and bn in _TRAY_FRIENDLY and (":" in first_tip or "\n" in str(tip or "")):
                            first_tip = ""
                        if is_nega:
                            label = "Nega"
                        else:
                            label = _TRAY_FRIENDLY.get(bn) or first_tip or Path(real_exe).stem.replace(".Root", "")
                            if tip and "\n" in str(tip):
                                label = str(tip).replace("\r", "").replace("\n", " · ").strip()

                        iid = _item_id("reg", f"{real_exe.lower()}:{uid}")
                        out.append({
                            "id": iid,
                            "name": label[:60],
                            "exe": real_exe,
                            "bn": "nega.exe" if is_nega else bn,
                            "native": False,
                            "systemTarget": "nega" if is_nega else "",
                        })
                except OSError:
                    continue
    except OSError:
        pass

    # Asegurar iconos del sistema / propios que Windows muestra en el desbordamiento aunque no usen subclave aparte
    if nega_exe and not any(x["bn"] == "nega.exe" for x in out):
        out.append({
            "id": _item_id("sys", "nega"),
            "name": "Nega",
            "exe": nega_exe,
            "bn": "nega.exe",
            "native": False,
            "systemTarget": "nega",
        })

    if _has_bluetooth_radio() and not any("bluetooth" in x["name"].lower() for x in out):
        bth_dll = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "System32", "bthprops.cpl")
        out.append({
            "id": _item_id("sys", "bluetooth"),
            "name": "Dispositivos Bluetooth",
            "exe": bth_dll if os.path.isfile(bth_dll) else "",
            "bn": "sys:bluetooth",
            "native": False,
            "systemTarget": "bluetooth",
        })

    return sorted(out, key=lambda x: x["name"].lower())[:30]


def list_tray_items(show_all: bool = False, hidden=None, extras: bool | None = None, light: bool = False) -> list[dict]:
    """Devuelve los iconos ocultos reales: prioriza UIA nativo de Windows 11 y usa NotifyIconSettings completo si no es accesible."""
    if light:
        return _list_light(show_all, hidden, extras)
    hidden_set = {str(x).lower() for x in (hidden or ())}
    # extras: añadir apps que solo están en el registro (sin icono real en Windows). Solo para Ajustes;
    # el desplegable ^ enseña lo mismo que Windows para que clic y menú sean siempre los de la app.
    extras = bool(show_all) if extras is None else bool(extras)
    key = (bool(show_all), extras)
    now = time.monotonic()
    with _CACHE_LOCK:
        entry = _SNAPSHOT_CACHE.get(key)
        cached = entry[1] if entry else []
        age = (now - entry[0]) if entry else 999.0

    if age < 1.2 and cached:
        items = list(cached)
    else:
        notify_all = read_notify_icon_settings(show_all=True)
        # también con "mostrar todos": primero los iconos reales de Windows (icono vivo y menú nativo)
        # y después las apps que solo están en el registro
        native_items = _read_win11_overflow_uia(notify_all, wake=True)
        try:
            with _UIA_LOCK:
                promoted = _read_promoted(notify_all)
        except Exception as exc:
            _log(f"promoted err={exc!r}")
            promoted = []
        if promoted:
            have0 = {(it.get("bn") or "").lower() for it in native_items}
            native_items = [p for p in promoted if p["bn"].lower() not in have0] + list(native_items)
        if native_items and extras:
            have = {(it.get("bn") or "").lower() for it in native_items}
            native_items = native_items + [it for it in notify_all if (it.get("bn") or "").lower() not in have]
        if native_items:
            items = native_items
            with _CACHE_LOCK:
                _SNAPSHOT_CACHE[key] = (time.monotonic(), list(items))
        elif cached:
            # lectura en vivo fallida: se mantiene la última lista buena en vez de dejar
            # el panel vacío con «No hay iconos ocultos»
            items = list(cached)
            with _CACHE_LOCK:
                _SNAPSHOT_CACHE[key] = (time.monotonic(), list(items))
        else:
            items = notify_all if show_all else read_notify_icon_settings(show_all=False)
            if show_all:
                with _CACHE_LOCK:
                    _SNAPSHOT_CACHE[key] = (time.monotonic(), list(items))

    items = _apply_tap(items)
    if show_all:
        return items
    return [
        it for it in items
        if (it.get("bn") or "").lower() not in hidden_set
        and (it.get("name") or "").lower() not in hidden_set
    ]


# ---------------------------------------------------------------- iconos reales (receptor nega.traytap)
# El receptor es un proceso aparte que ve los iconos que cada app registra con Shell_NotifyIcon y se
# los pasa a NEGA (POST /api/local/traytap). Aquí se guardan y se emparejan con los elementos que
# UI Automation y el registro enumeran. Si el receptor no está activo, cada elemento conserva el
# icono de su programa (nunca un recorte de la bandeja de Windows).
_TAP_LOCK = threading.Lock()
_TAP: dict = {"t": 0.0, "rev": -1, "items": []}
TAP_STALE_S = 20.0          # el receptor publica al menos cada 5 s
_TAP_MAX_ITEMS = 256
_TAP_MAX_PNG = 512 * 1024
PNG_SIG = bytes([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])


def set_tap_snapshot(data: dict) -> int:
    """Guarda la instantánea del receptor. Devuelve cuántos iconos se aceptaron."""
    import base64
    raw = data.get("items") if isinstance(data, dict) else None
    if not isinstance(raw, list):
        raise ValueError("items")
    items = []
    for it in raw[:_TAP_MAX_ITEMS]:
        if not isinstance(it, dict):
            continue
        png = b""
        b64 = it.get("png") or ""
        if isinstance(b64, str) and b64 and len(b64) <= _TAP_MAX_PNG * 4 // 3 + 4:
            try:
                png = base64.b64decode(b64, validate=True)
            except Exception:
                png = b""
            if png[:8] != PNG_SIG:
                png = b""
        exe = str(it.get("exe") or "")
        items.append({
            "key": str(it.get("key") or "")[:80],
            "guid": str(it.get("guid") or "")[:64].lower(),
            "hwnd": int(it.get("hwnd") or 0),
            "uid": int(it.get("uid") or 0) & 0xFFFFFFFF,
            "cb": int(it.get("cb") or 0) & 0xFFFF,
            "version": int(it.get("version") or 0),
            "pid": int(it.get("pid") or 0),
            "exe": exe,
            "bn": Path(exe).name.lower() if exe else "",
            "tip": str(it.get("tip") or "")[:128],
            "hidden": bool(it.get("hidden")),
            "irev": int(it.get("irev") or 0),
            "png": png,
        })
    with _TAP_LOCK:
        _TAP.update(t=time.monotonic(), rev=int(data.get("rev") or 0), items=items)
    return len(items)


def tap_active() -> bool:
    with _TAP_LOCK:
        return bool(_TAP["t"]) and (time.monotonic() - _TAP["t"]) < TAP_STALE_S


def _tip_key(s: str) -> str:
    return (str(s or "").replace(chr(13), "").split(chr(10))[0]).strip().lower()


def tap_match(bn: str, name: str = "", tip: str = "", guid: str = "") -> dict | None:
    """Icono registrado que corresponde a un elemento: GUID exacto, mismo ejecutable o mismo texto."""
    if not tap_active():
        return None
    with _TAP_LOCK:
        items = list(_TAP["items"])
    bn = str(bn or "").lower()
    guid = str(guid or "").lower()
    if guid:
        for i in items:
            if i.get("guid") and i["guid"] == guid:
                return i
    labels = [k for k in (_tip_key(tip), _tip_key(name)) if len(k) >= 3]

    def tip_hits(i):
        t = _tip_key(i["tip"])
        if not t:
            return False
        tb = t.split(":", 1)[0].strip()
        return any(t == k or k.startswith(t) or t.startswith(k) or
                   (tb and (tb == k or k.startswith(tb) or tb.startswith(k))) for k in labels)

    cands = [i for i in items if bn and bn.endswith(".exe") and i["bn"] == bn]
    if len(cands) > 1:
        better = [i for i in cands if tip_hits(i)]
        cands = better or [i for i in cands if i["png"] and not i["hidden"]] or cands
    if not cands and labels:
        cands = [i for i in items if tip_hits(i)]
    cands.sort(key=lambda i: (bool(i.get("hidden")), not i.get("png")))
    return cands[0] if cands else None


_LAST_LIST: list[dict] = []


def tap_delta() -> list[dict]:
    """Iconos y textos actuales de la última lista entregada al Dock (sin volver a leer Windows)."""
    with _CACHE_LOCK:
        base = list(_LAST_LIST)
    return [{"id": it.get("id"), "hasLiveIcon": bool(it.get("hasLiveIcon")), "iconRev": it.get("iconRev", 0),
             "tip": it.get("tip") or ""} for it in _apply_tap(base, remember=False)]


def _apply_tap(items: list[dict], remember: bool = True) -> list[dict]:
    """Pone el icono real (y su texto vivo) a cada elemento que el receptor conoce."""
    out = []
    for it in items:
        it = dict(it)
        if it.get("systemTarget") == "bluetooth":
            out.append(it)
            continue
        m = tap_match(it.get("bn") or "", it.get("name") or "", it.get("tip") or "", it.get("guid") or "")
        iid = str(it.get("id") or "")
        if m and m["png"]:
            with _CACHE_LOCK:
                _ICON_PNG_CACHE[iid] = m["png"]
            _remember_icon(it.get("bn") or "", m["png"])
            it["hasLiveIcon"] = True
            it["iconRev"] = m["irev"]
            if m["tip"]:
                it["tip"] = m["tip"][:120]
            it["tap"] = {"hwnd": m["hwnd"], "uid": m["uid"], "cb": m["cb"], "version": m["version"], "pid": m["pid"]}
        else:
            with _CACHE_LOCK:
                _ICON_PNG_CACHE.pop(iid, None)
            it["hasLiveIcon"] = False
            it.pop("tap", None)
        out.append(it)

    # Botones de la bandeja sin nombre (BlueStacks es uno): Windows no da su texto, así que el
    # elemento llegaba como «App» sin icono y al pulsarlo se abría el menú de otra app. El icono real
    # que el receptor vio y que ningún otro elemento reclamó es suyo, y con él llegan nombre y icono.
    sin_nombre = [x for x in out if x.get("native") and not x.get("hasLiveIcon")
                  and (x.get("name") or "").strip().lower() in ("", "app")]
    if sin_nombre:
        usados = {(x["tap"]["hwnd"], x["tap"]["uid"]) for x in out if x.get("tap")}
        activo = tap_active()   # antes de tomar el cerrojo: tap_active lo toma también
        with _TAP_LOCK:
            sobrantes = [i for i in _TAP["items"] if i.get("png") and not i.get("hidden")] if activo else []
        sobrantes = [i for i in sobrantes if (i["hwnd"], i["uid"]) not in usados]
        for x in sin_nombre:
            if not sobrantes:
                break
            i = sobrantes.pop(0)
            tip1 = (i.get("tip") or "").replace("\r", "").splitlines()[0].strip()
            nombre = tip1 or (Path(i["exe"]).stem if i.get("exe") else "")
            x["hasLiveIcon"] = True
            x["iconRev"] = i["irev"]
            if nombre:
                x["name"] = nombre[:60]
            if i.get("exe"):
                x["exe"] = i["exe"]
                x["bn"] = i["bn"]
            if tip1:
                x["tip"] = i["tip"][:120]
            x["tap"] = {"hwnd": i["hwnd"], "uid": i["uid"], "cb": i["cb"], "version": i["version"], "pid": i["pid"]}
            with _CACHE_LOCK:
                _ICON_PNG_CACHE[str(x.get("id") or "")] = i["png"]
            _remember_icon(x.get("bn") or "", i["png"])

    # Ficha sin nada que enseñar: sin programa, sin icono y sin nombre de verdad. Antes salía una
    # ficha «App» con la letra A y al pulsarla se abría el menú de una app al azar de la bandeja.
    out = [x for x in out if not _ficha_vacia(x)]
    if remember:
        with _CACHE_LOCK:
            _LAST_LIST[:] = out
    return out


def _ficha_vacia(it: dict) -> bool:
    if not it.get("native") or it.get("exe") or it.get("hasLiveIcon"):
        return False
    return (it.get("name") or "").strip().lower() in ("", "app")


def tap_click(tap: dict, button: str, screen_x: int | None, screen_y: int | None, double: bool = False) -> bool:
    """Clic en un icono de bandeja enviando a su ventana el mismo mensaje de retorno que envía Explorer.

    Shell_NotifyIcon: la app registra (hWnd, uID, uCallbackMessage). Explorer notifica los clics así:
    - NOTIFYICON_VERSION_4: wParam = MAKEWPARAM(x, y) en pantalla, lParam = MAKELPARAM(mensaje, uID);
      tras soltar el botón izquierdo manda NIN_SELECT y tras el derecho WM_CONTEXTMENU.
    - versiones anteriores: wParam = uID, lParam = mensaje del ratón.
    Se usa PostMessage (como SendNotifyMessage en Explorer, sin esperar a la app) y se permite a la app
    traer su ventana o menú al frente con AllowSetForegroundWindow."""
    try:
        hwnd = int(tap.get("hwnd") or 0)
        cb = int(tap.get("cb") or 0)
        uid = int(tap.get("uid") or 0) & 0xFFFF
        ver = int(tap.get("version") or 0)
        pid = int(tap.get("pid") or 0)
    except Exception:
        return False
    if not hwnd or not cb or not u32.IsWindow(wt.HWND(hwnd)):
        return False
    if screen_x is None or screen_y is None:
        pt = wt.POINT()
        u32.GetCursorPos(ctypes.byref(pt))
        screen_x, screen_y = pt.x, pt.y
    x, y = int(screen_x) & 0xFFFF, int(screen_y) & 0xFFFF
    right = str(button or "left").lower() == "right"
    if right:
        seq = [0x0204, 0x0205]          # WM_RBUTTONDOWN, WM_RBUTTONUP
        tail = 0x007B                   # WM_CONTEXTMENU
    elif double:
        seq = [0x0201, 0x0202, 0x0203, 0x0202]   # down, up, WM_LBUTTONDBLCLK, up
        tail = 0x0400                   # NIN_SELECT
    else:
        seq = [0x0201, 0x0202]          # WM_LBUTTONDOWN, WM_LBUTTONUP
        tail = 0x0400                   # NIN_SELECT
    allow = _grant_foreground(pid)
    ok = True
    if ver >= 4:
        wp = (y << 16) | x
        for m in seq + [tail]:
            ok = bool(u32.PostMessageW(wt.HWND(hwnd), cb, wp, (uid << 16) | m)) and ok
    else:
        for m in seq:
            ok = bool(u32.PostMessageW(wt.HWND(hwnd), cb, uid, m)) and ok
    _log(f"tap_click hwnd={hwnd} uid={uid} ver={ver} btn={'right' if right else 'left'} dbl={double} ok={ok} allow={allow}")
    return ok


def _grant_foreground(pid: int) -> str:
    """Deja que la app de la bandeja ponga su menú o ventana delante, como hace Explorer.

    AllowSetForegroundWindow solo funciona si quien lo llama puede poner ventanas delante, y el
    proceso de Nega casi nunca es el de delante (lo es la barra, que es otro proceso). Cuando
    fallaba, la app no podía traer su menú: el clic derecho no hacía nada y al rato sí (cuando
    Windows relajaba el bloqueo). Se prueba en tres pasos y se apunta cuál funcionó."""
    if not pid:
        return "sin-pid"
    try:
        if u32.AllowSetForegroundWindow(wt.DWORD(pid)):
            return "ok"
        # 1) compartir la entrada con la ventana de delante (la barra de Nega): sin efectos visibles
        fg = u32.GetForegroundWindow()
        fg_tid = u32.GetWindowThreadProcessId(fg, None) if fg else 0
        cur_tid = k32.GetCurrentThreadId()
        if fg_tid and fg_tid != cur_tid and u32.AttachThreadInput(cur_tid, fg_tid, True):
            try:
                if u32.AllowSetForegroundWindow(wt.DWORD(pid)):
                    return "ok-attach"
            finally:
                u32.AttachThreadInput(cur_tid, fg_tid, False)
        # 2) un pulso de ALT hace a Nega «el último que recibió una tecla», como en focus()
        from . import taskbar as _tb
        _tb._unlock_foreground()
        if u32.AllowSetForegroundWindow(wt.DWORD(pid)):
            return "ok-alt"
        return f"fallo-{ctypes.get_last_error() or k32.GetLastError()}"
    except Exception as exc:
        return f"err-{exc!r}"[:40]


# Último icono real de cada app, guardado en disco: al arrancar Nega el receptor tarda unos
# segundos en recibir los iconos y mientras tanto se veía el icono del programa (EarTrumpet
# salía con su trompeta amarilla en vez del altavoz). Así se enseña el último que tuvo.
_LAST_ICON_DIR = DATA_DIR / "iconos-bandeja"
_LAST_ICON_SAVED: dict[str, tuple[int, float]] = {}


def _last_icon_path(bn: str):
    import re as _re
    safe = _re.sub(r"[^a-z0-9._-]", "_", str(bn or "").lower())[:80]
    return _LAST_ICON_DIR / f"{safe}.png" if safe else None


def _remember_icon(bn: str, png: bytes) -> None:
    if not bn or not png:
        return
    h = hash(png)
    now = time.monotonic()
    prev = _LAST_ICON_SAVED.get(bn)
    if prev and (prev[0] == h or now - prev[1] < 20.0):
        return
    _LAST_ICON_SAVED[bn] = (h, now)
    try:
        path = _last_icon_path(bn)
        if path is None:
            return
        _LAST_ICON_DIR.mkdir(parents=True, exist_ok=True)
        tmp = path.with_suffix(".tmp")
        tmp.write_bytes(png)
        tmp.replace(path)
    except Exception:
        pass


def get_last_icon_png(bn: str) -> bytes | None:
    try:
        path = _last_icon_path(bn)
        if path is not None and path.is_file():
            return path.read_bytes()
    except Exception:
        pass
    return None


def get_tray_icon_png(item_id: str) -> bytes | None:
    with _CACHE_LOCK:
        return _ICON_PNG_CACHE.get(str(item_id or ""))


def interact_tray_item(item_id: str = "", name: str = "", button: str = "left", screen_x: int | None = None, screen_y: int | None = None,
                       bn: str = "", uia_index: int | None = None, double: bool = False) -> tuple[bool, bool]:
    # 1) Igual que Explorer: el mensaje de retorno que la app registró (lo conoce el receptor de bandeja)
    m = tap_match(bn, name)
    if m and tap_click(m, button, screen_x, screen_y, double=double):
        return True, str(button or "left").lower() == "right"
    # 2) Sin receptor: pulsar el botón real de Windows por UI Automation
    res = _interact_overflow(item_id, name, button, screen_x, screen_y, bn, uia_index)
    if not res[0] and bn and not str(item_id or "").startswith("tb_"):
        # puede que esté fijado en la barra de Windows en vez de en "iconos ocultos"
        with _UIA_LOCK:
            res = _interact_promoted(bn, name, str(button or "left").lower())
    return res


def _interact_overflow(item_id: str = "", name: str = "", button: str = "left", screen_x: int | None = None, screen_y: int | None = None,
                       bn: str = "", uia_index: int | None = None) -> tuple[bool, bool]:
    """Ejecuta clic izquierdo o menú contextual nativo sobre un elemento de la bandeja. Devuelve (ok, opened_native_menu)."""
    btn = str(button or "left").lower()
    if str(item_id or "").startswith("tb_"):
        with _UIA_LOCK:
            return _interact_promoted(bn, name, btn)
    with _UIA_LOCK:
        try:
            uia, U = _get_uia()
        except Exception as exc:
            _log(f"interact uia err={exc!r}")
            return False, False
        ov = u32.FindWindowW("TopLevelWindowForOverflowXamlIsland", None)
        already_open = bool(ov and u32.IsWindowVisible(wt.HWND(ov)) and _uia_overflow_buttons(uia, U, ov))
        shell_state = None
        if not already_open:
            ov, shell_state = _wake_overflow(uia, U, force=bool(ov))
        if not ov:
            _restore_shell_state(shell_state, restore_fg=True)
            _log(f"interact no ov name={name!r} btn={btn}")
            return False, False

        was_vis = already_open
        old_rc = wt.RECT()
        u32.GetWindowRect(wt.HWND(ov), ctypes.byref(old_rc))
        old_ex = (shell_state.get("orig_ov_ex") if shell_state else 0) or (
            u32.GetWindowLongW(wt.HWND(ov), GWL_EXSTYLE) & ~(WS_EX_LAYERED | WS_EX_TRANSPARENT)
        )
        opened_menu = False
        invoked_left = False
        try:
            if not was_vis:
                _cloak_and_park(ov, park=True, alpha_zero=True)
                u32.SetWindowLongW(wt.HWND(ov), GWL_EXSTYLE, old_ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE)
                u32.SetLayeredWindowAttributes(wt.HWND(ov), 0, 0, LWA_ALPHA)
                ox, oy = _offscreen_xy()
                u32.SetWindowPos(wt.HWND(ov), None, ox, oy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW)
                time.sleep(0.06)

            btns = _uia_overflow_buttons(uia, U, ov)
            if not btns and not was_vis and not shell_state:
                ov2, shell_state = _wake_overflow(uia, U, force=True)
                if ov2:
                    ov = ov2
                    _cloak_and_park(ov, park=True, alpha_zero=True)
                    u32.ShowWindow(wt.HWND(ov), SW_SHOWNA)
                    time.sleep(0.06)
                    btns = _uia_overflow_buttons(uia, U, ov)

            target = None
            target_brc = None
            low_name = (name or "").strip().lower()
            for _idx, (el, nm, aid, brc) in enumerate(btns):
                if nm.strip().lower() == low_name:
                    target, target_brc = el, brc
                    break
            if target is None and low_name:
                for _idx, (el, nm, aid, brc) in enumerate(btns):
                    if low_name in nm.strip().lower() or nm.strip().lower() in low_name:
                        target, target_brc = el, brc
                        break
            if target is None and bn:
                # iconos cuyo texto cambia (EarTrumpet: "Altavoces: 40 %", baterías...): se buscan por su programa
                notify_all = read_notify_icon_settings(show_all=True)
                want = bn.strip().lower()
                for _idx, (el, nm, aid, brc) in enumerate(btns):
                    m = _match_exe_for_label(nm, notify_all)
                    if m and (m.get("bn") or "").lower() == want:
                        target, target_brc = el, brc
                        break
            if target is None and uia_index is not None and 0 <= int(uia_index) < len(btns):
                el, nm, aid, brc = btns[int(uia_index)]
                target, target_brc = el, brc
            if target is None:
                _log(f"interact target not found name={name!r} bn={bn!r} btns={[b[1] for b in btns]}")
                return False, False

            if btn == "right":
                from . import winput
                pt = wt.POINT()
                has_pt = bool(u32.GetCursorPos(ctypes.byref(pt)))
                if has_pt and (screen_x is None or (abs(int(pt.x) - int(screen_x)) < 400 and abs(int(pt.y) - int(screen_y)) < 400)):
                    cx, cy = int(pt.x), int(pt.y)
                elif screen_x is not None and screen_y is not None:
                    cx, cy = int(screen_x), int(screen_y)
                elif has_pt:
                    cx, cy = int(pt.x), int(pt.y)
                else:
                    cx, cy = 960, 960

                # Opacidad 1/255 (sin cloak) bajo el cursor real para recibir clic derecho genuino y lanzar menú nativo de la app
                uncloak = ctypes.c_int(0)
                dwm.DwmSetWindowAttribute(wt.HWND(ov), DWMWA_CLOAK, ctypes.byref(uncloak), 4)
                u32.SetWindowLongW(wt.HWND(ov), GWL_EXSTYLE, (old_ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED) & ~WS_EX_NOACTIVATE & ~WS_EX_TRANSPARENT)
                u32.SetLayeredWindowAttributes(wt.HWND(ov), 0, 1, LWA_ALPHA)
                if target_brc:
                    cur_rc = wt.RECT()
                    u32.GetWindowRect(wt.HWND(ov), ctypes.byref(cur_rc))
                    rel_cx = ((target_brc[0] + target_brc[2]) // 2) - cur_rc.left
                    rel_cy = ((target_brc[1] + target_brc[3]) // 2) - cur_rc.top
                    u32.SetWindowPos(
                        wt.HWND(ov), wt.HWND(-1),
                        int(cx - rel_cx), int(cy - rel_cy),
                        0, 0, SWP_NOSIZE | SWP_SHOWWINDOW,
                    )
                _force_foreground(ov)
                time.sleep(0.035)
                winput.move_to(cx, cy)
                winput.click("right")
                time.sleep(0.09)
                ox, oy = _offscreen_xy()
                u32.SetWindowLongW(wt.HWND(ov), GWL_EXSTYLE, old_ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)
                u32.SetWindowPos(wt.HWND(ov), None, ox, oy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)
                _log(f"interact right sent name={name!r} at={(cx, cy)} brc={target_brc}")
                opened_menu = True
                return True, True

            inv = target.GetCurrentPattern(U.UIA_InvokePatternId).QueryInterface(U.IUIAutomationInvokePattern)
            inv.Invoke()
            invoked_left = True
            _log(f"interact left invoked name={name!r}")
            return True, False
        except Exception as exc:
            _log(f"interact err={exc!r}")
            return False, False
        finally:
            if not was_vis and not opened_menu:
                _restore_ov_hidden(ov, old_rc, old_ex)
                _restore_shell_state(shell_state, restore_fg=(not invoked_left))
            elif opened_menu:
                def _cleanup_ov(ss=shell_state):
                    deadline = time.monotonic() + 10.0
                    time.sleep(0.35)
                    while time.monotonic() < deadline:
                        if not u32.FindWindowW("#32768", None) and u32.GetForegroundWindow() != ov:
                            break
                        time.sleep(0.15)
                    if not was_vis:
                        _restore_ov_hidden(ov, old_rc, old_ex)
                    _restore_shell_state(ss, restore_fg=False)
                threading.Thread(target=_cleanup_ov, daemon=True).start()


# ---------- deshacer el cambio de registro de una versión anterior ----------
# Una versión previa pasaba los iconos fijados (IsPromoted=1) a "ocultos" en el registro; Explorer no lo aplica
# en vivo, así que ya no se hace y aquí solo se devuelve cada icono a como estaba.
_PROMO_PATH = DATA_DIR / "tray_promoted.json"
_NIS_KEY = r"Control Panel\NotifyIconSettings"


def restore_promoted_icons() -> int:
    import json
    if not _PROMO_PATH.exists():
        return 0
    try:
        saved = json.loads(_PROMO_PATH.read_text(encoding="utf-8"))
    except Exception:
        saved = []
    n = 0
    for sub in saved:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _NIS_KEY + "\\" + sub, 0, winreg.KEY_SET_VALUE) as k:
                winreg.SetValueEx(k, "IsPromoted", 0, winreg.REG_DWORD, 1)
                n += 1
        except OSError:
            continue
    try:
        _PROMO_PATH.unlink()
    except Exception:
        pass
    _log(f"restore promoted={n}")
    return n


# ---------- iconos fijados en la barra de Windows (EarTrumpet, etc.) ----------
# Windows los pinta en Shell_TrayWnd (no en "iconos ocultos"). Con la barra de Windows oculta se leen de ahí
# y se pulsan allí mismo: así el clic izquierdo y el menú del botón derecho son los de la propia app.
def _show_shell_ghost(shell: int, alpha: int = 0) -> int:
    _guard_peek_tray(2.5, auto_show=False)
    old_ex = u32.GetWindowLongW(wt.HWND(shell), GWL_EXSTYLE)
    u32.SetWindowLongW(wt.HWND(shell), GWL_EXSTYLE, old_ex | WS_EX_LAYERED)
    u32.SetLayeredWindowAttributes(wt.HWND(shell), 0, alpha, LWA_ALPHA)
    u32.ShowWindow(wt.HWND(shell), SW_SHOWNA)
    return old_ex


def _hide_shell_ghost(shell: int, was_vis: bool, old_ex: int) -> None:
    if was_vis:
        u32.SetLayeredWindowAttributes(wt.HWND(shell), 0, 255, LWA_ALPHA)
        u32.SetWindowLongW(wt.HWND(shell), GWL_EXSTYLE, old_ex)
        return
    u32.ShowWindow(wt.HWND(shell), SW_HIDE)
    u32.SetWindowLongW(wt.HWND(shell), GWL_EXSTYLE, old_ex)
    _guard_peek_tray(0.0, auto_show=False)


def _promoted_buttons(uia, U, shell: int, tries: int = 12):
    br = u32.FindWindowExW(wt.HWND(shell), None, "Windows.UI.Composition.DesktopWindowContentBridge", None)
    if not br:
        return []
    cond = uia.CreatePropertyCondition(U.UIA_AutomationIdPropertyId, "NotifyItemIcon")
    for _ in range(tries):
        try:
            arr = uia.ElementFromHandle(wt.HWND(br)).FindAll(U.TreeScope_Descendants, cond)
        except Exception:
            arr = None
        out = []
        for i in range(arr.Length if arr else 0):
            el = arr.GetElement(i)
            try:
                rc = el.CurrentBoundingRectangle
                if rc.right - rc.left < 6:
                    continue
                out.append((el, (el.CurrentName or "").strip(), (int(rc.left), int(rc.top), int(rc.right), int(rc.bottom))))
            except Exception:
                continue
        if out:
            return out
        time.sleep(0.03)
    return []


# El «fantasma» (enseñar la barra de Windows transparente para leer sus iconos fijados) solo
# se usa en las lecturas completas y como mucho una vez cada 5 minutos. Si con el fantasma tampoco
# aparece nada, es que ese PC no tiene iconos fijados en la barra y no se vuelve a intentar en
# 30 minutos. Antes se hacía en CADA refresco (cada ~1 s): en los PCs sin iconos fijados, o
# donde la transparencia no se aplica, la barra de Windows asomaba y se escondía sin parar.
# El resultado se guarda en disco: si no, cada vez que Nega se reiniciaba (al actualizar, al
# cambiar ciertos ajustes) volvía a enseñar la barra de Windows nada más arrancar.
_GHOST_PATH = DATA_DIR / "tray_ghost.json"
_GHOST = {"next": None}


def _ghost_allowed() -> bool:
    if _GHOST["next"] is None:
        try:
            _GHOST["next"] = float(json.loads(_GHOST_PATH.read_text(encoding="utf-8")).get("next", 0))
        except Exception:
            _GHOST["next"] = 0.0
    return time.time() >= _GHOST["next"]


def _ghost_done(found: bool) -> None:
    _GHOST["next"] = time.time() + (300.0 if found else 1800.0)
    try:
        _GHOST_PATH.write_text(json.dumps({"next": _GHOST["next"], "found": bool(found)}), encoding="utf-8")
    except Exception:
        pass


def _read_promoted(notify_entries: list[dict], allow_ghost: bool = True) -> list[dict]:
    shell = _explorer_tray()
    if not shell:
        return []
    try:
        uia, U = _get_uia()
    except Exception:
        return []
    was_vis = bool(u32.IsWindowVisible(wt.HWND(shell)))
    old_ex = 0
    ghosted = False
    try:
        # Los botones se leen igual con la barra oculta; solo si no aparecen se recurre al
        # "fantasma" transparente (mostrarla siempre hacía parpadear la barra cada 4 s).
        btns = _promoted_buttons(uia, U, shell)
        if not btns and not was_vis and allow_ghost and _ghost_allowed():
            old_ex = _show_shell_ghost(shell, 0)
            ghosted = True
            btns = _promoted_buttons(uia, U, shell, tries=6)
            _ghost_done(bool(btns))
            _log(f"promoted ghost found={len(btns)}")
    except Exception as exc:
        _log(f"promoted read err={exc!r}")
        btns = []
    finally:
        if not was_vis and ghosted:
            _hide_shell_ghost(shell, False, old_ex)
    out = []
    for idx, (_el, name, _rc) in enumerate(btns):
        m = _match_exe_for_label(name, notify_entries)
        bn = (m["bn"] if m else f"uia:{re.sub(r'[^a-z0-9]+', '_', name.lower()).strip('_') or idx}")
        iid = _item_id("tb", f"{bn}:{idx}")
        # Sin imagen inventada: Windows no deja leer los píxeles de su barra oculta, así que se usa
        # el icono real del programa y el texto de estado que publica la propia app (tooltip vivo).
        has_live = False
        label = (m["name"] if m and bn in _TRAY_FRIENDLY else "") or name.split(":")[0].strip() or (m["name"] if m else "App")
        out.append({
            "id": iid, "name": label[:60], "tip": name[:120], "exe": m["exe"] if m else "", "bn": bn,
            "systemTarget": (m.get("systemTarget") or "") if m else "", "native": True, "src": "tb",
            "hasLiveIcon": has_live,
        })
    return out


def _interact_promoted(bn: str, name: str, btn: str) -> tuple[bool, bool]:
    shell = _explorer_tray()
    if not shell:
        return False, False
    try:
        uia, U = _get_uia()
    except Exception:
        return False, False
    want_bn = (bn or "").lower()
    low_name = (name or "").strip().lower()
    was_vis = bool(u32.IsWindowVisible(wt.HWND(shell)))
    old_ex = 0
    opened = False
    try:
        if not was_vis:
            old_ex = _show_shell_ghost(shell, 0)
        btns = _promoted_buttons(uia, U, shell)
        notify_all = read_notify_icon_settings(show_all=True) if want_bn else []
        target = None
        for el, nm, rc in btns:
            m = _match_exe_for_label(nm, notify_all) if want_bn else None
            if (m and (m.get("bn") or "").lower() == want_bn) or (low_name and nm.lower().startswith(low_name)):
                target = (el, rc)
                break
        if target is None:
            _log(f"promoted target not found bn={bn!r} name={name!r}")
            return False, False
        el, rc = target
        if btn != "right":
            el.GetCurrentPattern(U.UIA_InvokePatternId).QueryInterface(U.IUIAutomationInvokePattern).Invoke()
            _log(f"promoted left invoked bn={bn!r}")
            return True, False
        # clic derecho real sobre el icono (la barra se hace "visible" con opacidad 1/255 solo un instante)
        from . import winput
        pt = wt.POINT()
        u32.GetCursorPos(ctypes.byref(pt))
        u32.SetLayeredWindowAttributes(wt.HWND(shell), 0, 1, LWA_ALPHA)
        u32.SetWindowPos(wt.HWND(shell), wt.HWND(-1), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW | SWP_NOACTIVATE)
        _force_foreground(shell)
        time.sleep(0.04)
        winput.move_to((rc[0] + rc[2]) // 2, (rc[1] + rc[3]) // 2)
        winput.click("right")
        time.sleep(0.12)
        winput.move_to(int(pt.x), int(pt.y))
        opened = True
        _log(f"promoted right sent bn={bn!r} at={rc}")
        return True, True
    except Exception as exc:
        _log(f"promoted interact err={exc!r}")
        return False, False
    finally:
        if not was_vis:
            if opened:
                # dejamos que la app abra su menú antes de volver a ocultar la barra de Windows
                def _later(sh=shell, ex=old_ex):
                    time.sleep(0.35)
                    _hide_shell_ghost(sh, False, ex)
                threading.Thread(target=_later, daemon=True).start()
            else:
                _hide_shell_ghost(shell, False, old_ex)


# ---------- ¿sigue abierto el menú nativo de una app de la bandeja? ----------
class _GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("flags", wt.DWORD), ("hwndActive", wt.HWND), ("hwndFocus", wt.HWND),
                ("hwndCapture", wt.HWND), ("hwndMenuOwner", wt.HWND), ("hwndMoveSize", wt.HWND),
                ("hwndCaret", wt.HWND), ("rcCaret", wt.RECT)]


def menu_state() -> dict:
    """fg: ventana en primer plano; menu: hay un menú emergente abierto (Win32 #32768 o modo menú del hilo)."""
    fg = u32.GetForegroundWindow()
    menu = False
    try:
        gti = _GUITHREADINFO()
        gti.cbSize = ctypes.sizeof(gti)
        tid = u32.GetWindowThreadProcessId(wt.HWND(fg), None) if fg else 0
        if tid and u32.GetGUIThreadInfo(tid, ctypes.byref(gti)):
            menu = bool(gti.flags & (0x4 | 0x10)) or bool(gti.hwndMenuOwner)
    except Exception:
        pass
    if not menu:
        h = u32.FindWindowW("#32768", None)
        menu = bool(h and u32.IsWindowVisible(wt.HWND(h)))
    return {"fg": int(fg or 0), "menu": menu}



def _list_light(show_all, hidden, extras) -> list[dict]:
    """Lectura ligera para refrescar la barra cada pocos segundos: NUNCA abre el desplegable de iconos ocultos
    (abrirlo roba el foco y el teclado). Usa la última lectura completa y solo relee los iconos fijados en la
    barra de Windows, que se leen sin activar nada."""
    ex = bool(show_all) if extras is None else bool(extras)
    with _CACHE_LOCK:
        entry = _SNAPSHOT_CACHE.get((bool(show_all), ex))
        if not entry and _SNAPSHOT_CACHE:
            entry = max(_SNAPSHOT_CACHE.values(), key=lambda e: e[0])  # cualquier lectura completa reciente
        base = list(entry[1]) if entry else []
    try:
        with _UIA_LOCK:
            promoted = _read_promoted(read_notify_icon_settings(show_all=True), allow_ghost=False)
    except Exception:
        promoted = []
    have = {(p.get("bn") or "").lower() for p in promoted}
    if promoted:
        items = promoted + [it for it in base if it.get("src") != "tb" and (it.get("bn") or "").lower() not in have]
    else:
        # La lectura UIA de los iconos fijados puede fallar con la barra de Windows oculta.
        # En ese caso se conserva la última lista buena: perder «tb» aquí hacía desaparecer
        # el icono fijado (EarTrumpet) hasta la siguiente lectura completa.
        items = list(base)
    items = _apply_tap(items)
    hidden_set = {str(x).lower() for x in (hidden or ())}
    if show_all:
        return items
    return [it for it in items if (it.get("bn") or "").lower() not in hidden_set and (it.get("name") or "").lower() not in hidden_set]

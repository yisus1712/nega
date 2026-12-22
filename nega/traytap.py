"""Receptor de iconos de bandeja: los iconos REALES que cada app registra en Windows.

Windows no ofrece ninguna API pública para leer el icono que otra aplicación pone en la
bandeja (UI Automation solo da nombre y posición; ITrayNotify dejó de entregar iconos en
Windows 10 1709). Las apps registran su icono con Shell_NotifyIcon, que lo entrega como
WM_COPYDATA a la primera ventana de clase "Shell_TrayWnd". Este proceso crea una ventana
invisible de esa clase por encima de la de Explorer (la misma técnica que shells como
RetroBar o Cairo), copia el icono real (CopyIcon del HICON que manda la app), su tooltip,
su mensaje de retorno y su versión, y **reenvía cada mensaje intacto a Explorer**, cuya
respuesta devuelve a la app. Explorer sigue teniendo su bandeja completa.

Seguridad y estabilidad:
- Proceso aparte y mínimo: si NEGA se cuelga, este bucle sigue reenviando.
- Reenvío con SendMessageTimeout (SMTO_ABORTIFHUNG): un Explorer colgado no lo bloquea.
- Si este proceso termina, la ventana desaparece y Windows vuelve a usar la de Explorer.
- Termina solo si muere el proceso de NEGA que lo lanzó.
- No lee memoria de otros procesos ni se inyecta en ninguno.

Uso: python -m nega.traytap --port 8765 --parent <pid>
"""
import base64
import ctypes
import ctypes.wintypes as wt
import json
import os
import sys
import threading
import time
import urllib.request

u32 = ctypes.WinDLL("user32", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
g32 = ctypes.WinDLL("gdi32", use_last_error=True)

LRESULT = ctypes.c_ssize_t
WNDPROC = ctypes.WINFUNCTYPE(LRESULT, wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
u32.DefWindowProcW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
u32.DefWindowProcW.restype = LRESULT
u32.SendMessageTimeoutW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t))
u32.SendMessageTimeoutW.restype = LRESULT
u32.CreateWindowExW.restype = wt.HWND
u32.CreateWindowExW.argtypes = (wt.DWORD, wt.LPCWSTR, wt.LPCWSTR, wt.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                ctypes.c_int, wt.HWND, wt.HMENU, wt.HINSTANCE, wt.LPVOID)
u32.FindWindowExW.argtypes = (wt.HWND, wt.HWND, wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowExW.restype = wt.HWND
u32.CopyIcon.argtypes = (wt.HICON,)
u32.CopyIcon.restype = wt.HICON
u32.DestroyIcon.argtypes = (wt.HICON,)
u32.GetWindowThreadProcessId.argtypes = (wt.HWND, ctypes.POINTER(wt.DWORD))
u32.IsWindow.argtypes = (wt.HWND,)
u32.SetWindowPos.argtypes = (wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT)
u32.GetWindowRect.argtypes = (wt.HWND, ctypes.POINTER(wt.RECT))
u32.SendNotifyMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
u32.PostMessageW.argtypes = (wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM)
# Firmas explícitas: en 64 bits los handles no caben en el int por defecto de ctypes.
u32.GetDC.argtypes = (wt.HWND,)
u32.GetDC.restype = wt.HDC
u32.ReleaseDC.argtypes = (wt.HWND, wt.HDC)
u32.DrawIconEx.argtypes = (wt.HDC, ctypes.c_int, ctypes.c_int, wt.HICON, ctypes.c_int, ctypes.c_int, wt.UINT, wt.HBRUSH, wt.UINT)
u32.FindWindowW.argtypes = (wt.LPCWSTR, wt.LPCWSTR)
u32.FindWindowW.restype = wt.HWND
g32.CreateCompatibleDC.argtypes = (wt.HDC,)
g32.CreateCompatibleDC.restype = wt.HDC
g32.DeleteDC.argtypes = (wt.HDC,)
g32.DeleteObject.argtypes = (wt.HGDIOBJ,)
g32.SelectObject.argtypes = (wt.HDC, wt.HGDIOBJ)
g32.SelectObject.restype = wt.HGDIOBJ
g32.GetObjectW.argtypes = (wt.HANDLE, ctypes.c_int, ctypes.c_void_p)
g32.CreateDIBSection.restype = wt.HBITMAP
g32.CreateDIBSection.argtypes = (wt.HDC, ctypes.c_void_p, wt.UINT, ctypes.POINTER(ctypes.c_void_p), wt.HANDLE, wt.DWORD)
k32.OpenProcess.argtypes = (wt.DWORD, wt.BOOL, wt.DWORD)
k32.OpenProcess.restype = wt.HANDLE
k32.CloseHandle.argtypes = (wt.HANDLE,)
k32.WaitForSingleObject.argtypes = (wt.HANDLE, wt.DWORD)
k32.QueryFullProcessImageNameW.argtypes = (wt.HANDLE, wt.DWORD, wt.LPWSTR, ctypes.POINTER(wt.DWORD))
k32.GetModuleHandleW.argtypes = (wt.LPCWSTR,)
k32.GetModuleHandleW.restype = wt.HMODULE

WM_COPYDATA = 0x004A
NIM_ADD, NIM_MODIFY, NIM_DELETE, NIM_SETFOCUS, NIM_SETVERSION = 0, 1, 2, 3, 4
NIF_MESSAGE, NIF_ICON, NIF_TIP, NIF_STATE, NIF_GUID = 0x1, 0x2, 0x4, 0x8, 0x20
NIS_HIDDEN = 0x1
u32.GetPropW.argtypes, u32.GetPropW.restype = (wt.HWND, wt.LPCWSTR), ctypes.c_void_p
u32.SetPropW.argtypes, u32.SetPropW.restype = (wt.HWND, wt.LPCWSTR, ctypes.c_void_p), wt.BOOL

CLASS = "Shell_TrayWnd"
# Mensajes de sistema (< WM_USER) que las apps envían a la barra y deben llegar a Explorer.
# El resto (difusiones como WM_SETTINGCHANGE, o la gestión de esta propia ventana) NO se reenvía:
# Explorer ya los recibe directamente y duplicarlos no tendría sentido.
FORWARD_EXACT = {0x004A, 0x0111, 0x0112, 0x0312}  # WM_COPYDATA, WM_COMMAND, WM_SYSCOMMAND, WM_HOTKEY


class WNDCLASSW(ctypes.Structure):
    _fields_ = [("style", wt.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int), ("cbWndExtra", ctypes.c_int),
                ("hInstance", wt.HINSTANCE), ("hIcon", wt.HICON), ("hCursor", wt.HANDLE), ("hbrBackground", wt.HBRUSH),
                ("lpszMenuName", wt.LPCWSTR), ("lpszClassName", wt.LPCWSTR)]


class COPYDATASTRUCT(ctypes.Structure):
    _fields_ = [("dwData", ctypes.c_size_t), ("cbData", wt.DWORD), ("lpData", ctypes.c_void_p)]


class NID32(ctypes.Structure):
    """NOTIFYICONDATAW tal como viaja en WM_COPYDATA: los handles van en 32 bits."""
    _fields_ = [("cbSize", wt.DWORD), ("hWnd", wt.DWORD), ("uID", wt.UINT), ("uFlags", wt.UINT),
                ("uCallbackMessage", wt.UINT), ("hIcon", wt.DWORD), ("szTip", ctypes.c_wchar * 128),
                ("dwState", wt.DWORD), ("dwStateMask", wt.DWORD), ("szInfo", ctypes.c_wchar * 256),
                ("uVersion", wt.UINT), ("szInfoTitle", ctypes.c_wchar * 64), ("dwInfoFlags", wt.DWORD),
                ("guidItem", ctypes.c_ubyte * 16), ("hBalloonIcon", wt.DWORD)]


class TRAYDATA(ctypes.Structure):
    _fields_ = [("dwSignature", wt.DWORD), ("dwMessage", wt.DWORD), ("nid", NID32)]


# ---------------------------------------------------------------- estado (puro, probado sin Windows)
class TrayModel:
    """Iconos registrados, clave por GUID si la app lo usa o por (ventana, uID)."""

    def __init__(self):
        self.items = {}
        self.rev = 0

    @staticmethod
    def key(hwnd, uid, guid_hex, flags):
        if flags & NIF_GUID and guid_hex.strip("0"):
            return "g:" + guid_hex
        return f"w:{hwnd}:{uid}"

    def apply(self, msg, hwnd, uid, flags, cb_msg, tip, state, state_mask, version, guid_hex, icon_png=None, icon_size=0):
        """Devuelve True si algo visible cambió. icon_png=None significa 'sin icono en este mensaje'."""
        k = self.key(hwnd, uid, guid_hex, flags)
        if msg == NIM_DELETE:
            if self.items.pop(k, None) is not None:
                self.rev += 1
                return True
            return False
        if msg not in (NIM_ADD, NIM_MODIFY, NIM_SETVERSION):
            return False
        it = self.items.get(k)
        if it is None:
            if msg == NIM_MODIFY and not (flags & (NIF_ICON | NIF_TIP)):
                return False
            it = {"key": k, "hwnd": hwnd, "uid": uid, "guid": guid_hex if flags & NIF_GUID else "",
                  "cb": 0, "version": 0, "tip": "", "hidden": False, "png": None, "size": 0, "irev": 0}
            self.items[k] = it
        changed = False
        if msg == NIM_SETVERSION:
            it["version"] = int(version)
            return False
        if hwnd:   # los mensajes por GUID pueden llegar sin ventana (hWnd 0): no perder la que ya se conoce
            it["hwnd"] = hwnd
        if flags & NIF_MESSAGE and it["cb"] != cb_msg:
            it["cb"] = cb_msg
        if flags & NIF_TIP and it["tip"] != tip:
            it["tip"] = tip
            changed = True
        if flags & NIF_STATE and state_mask & NIS_HIDDEN:
            hid = bool(state & NIS_HIDDEN)
            if hid != it["hidden"]:
                it["hidden"] = hid
                changed = True
        if flags & NIF_ICON and icon_png is not None and icon_png != it["png"]:
            it["png"] = icon_png
            it["size"] = icon_size
            it["irev"] += 1
            changed = True
        if changed:
            self.rev += 1
        return changed

    def prune(self, alive):
        """Borra los iconos de ventanas muertas. alive(hwnd) -> bool. Devuelve True si borró alguno."""
        dead = [k for k, it in self.items.items() if it["hwnd"] and not alive(it["hwnd"])]
        for k in dead:
            del self.items[k]
        if dead:
            self.rev += 1
        return bool(dead)


# ---------------------------------------------------------------- iconos
def hicon_to_png(hicon):
    """PNG con alfa del HICON a su tamaño nativo (el que Windows pide a la app para este DPI)."""
    import io
    from PIL import Image

    class ICONINFO(ctypes.Structure):
        _fields_ = [("fIcon", wt.BOOL), ("xHotspot", wt.DWORD), ("yHotspot", wt.DWORD),
                    ("hbmMask", wt.HBITMAP), ("hbmColor", wt.HBITMAP)]

    class BITMAP(ctypes.Structure):
        _fields_ = [("bmType", wt.LONG), ("bmWidth", wt.LONG), ("bmHeight", wt.LONG), ("bmWidthBytes", wt.LONG),
                    ("bmPlanes", wt.WORD), ("bmBitsPixel", wt.WORD), ("bmBits", ctypes.c_void_p)]

    class BIH(ctypes.Structure):
        _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG), ("biPlanes", wt.WORD),
                    ("biBitCount", wt.WORD), ("biCompression", wt.DWORD), ("biSizeImage", wt.DWORD),
                    ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                    ("biClrImportant", wt.DWORD)]
    ii = ICONINFO()
    u32.GetIconInfo.argtypes = (wt.HICON, ctypes.POINTER(ICONINFO))
    if not u32.GetIconInfo(hicon, ctypes.byref(ii)):
        return None, 0
    try:
        bm = BITMAP()
        g32.GetObjectW.argtypes = (wt.HANDLE, ctypes.c_int, ctypes.c_void_p)
        src = ii.hbmColor or ii.hbmMask
        g32.GetObjectW(src, ctypes.sizeof(bm), ctypes.byref(bm))
        w = max(1, bm.bmWidth)
        h = max(1, bm.bmHeight if ii.hbmColor else bm.bmHeight // 2)
    finally:
        if ii.hbmColor:
            g32.DeleteObject(ii.hbmColor)
        if ii.hbmMask:
            g32.DeleteObject(ii.hbmMask)
    w = h = max(w, h)
    hdc = u32.GetDC(None)
    mem = g32.CreateCompatibleDC(hdc)
    bih = BIH(ctypes.sizeof(BIH), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    bits = ctypes.c_void_p()
    g32.CreateDIBSection.restype = wt.HBITMAP
    g32.CreateDIBSection.argtypes = (wt.HDC, ctypes.c_void_p, wt.UINT, ctypes.POINTER(ctypes.c_void_p), wt.HANDLE, wt.DWORD)
    hb = g32.CreateDIBSection(mem, ctypes.byref(bih), 0, ctypes.byref(bits), None, 0)
    try:
        if not hb or not bits.value:
            return None, 0
        old = g32.SelectObject(mem, hb)
        u32.DrawIconEx.argtypes = (wt.HDC, ctypes.c_int, ctypes.c_int, wt.HICON, ctypes.c_int, ctypes.c_int, wt.UINT, wt.HBRUSH, wt.UINT)
        u32.DrawIconEx(mem, 0, 0, hicon, w, h, 0, None, 3)  # DI_NORMAL
        buf = ctypes.string_at(bits, w * h * 4)
        g32.SelectObject(mem, old)
        img = Image.frombuffer("RGBA", (w, h), buf, "raw", "BGRA", 0, 1)
        if img.getextrema()[3][1] == 0:
            # icono antiguo sin alfa: transparencia desde la máscara
            mimg = _mask_alpha(hicon, w, h, mem)
            img = Image.frombuffer("RGBX", (w, h), buf, "raw", "BGRX", 0, 1).convert("RGBA")
            if mimg is not None:
                img.putalpha(mimg)
        out = io.BytesIO()
        img.save(out, "PNG")
        return out.getvalue(), w
    finally:
        if hb:
            g32.DeleteObject(hb)
        g32.DeleteDC(mem)
        u32.ReleaseDC(None, hdc)


def _mask_alpha(hicon, w, h, mem):
    """Canal alfa a partir de la máscara AND del icono (iconos de 24 bits sin alfa)."""
    from PIL import Image

    class BIH(ctypes.Structure):
        _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG), ("biPlanes", wt.WORD),
                    ("biBitCount", wt.WORD), ("biCompression", wt.DWORD), ("biSizeImage", wt.DWORD),
                    ("biXPelsPerMeter", wt.LONG), ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                    ("biClrImportant", wt.DWORD)]
    bih = BIH(ctypes.sizeof(BIH), w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
    bits = ctypes.c_void_p()
    hb = g32.CreateDIBSection(mem, ctypes.byref(bih), 0, ctypes.byref(bits), None, 0)
    if not hb:
        return None
    try:
        old = g32.SelectObject(mem, hb)
        ctypes.memset(bits, 0, w * h * 4)
        u32.DrawIconEx(mem, 0, 0, hicon, w, h, 0, None, 1)  # DI_MASK: negro = opaco
        g32.SelectObject(mem, old)
        m = Image.frombuffer("RGBA", (w, h), ctypes.string_at(bits, w * h * 4), "raw", "BGRA", 0, 1).convert("L")
        return m.point(lambda v: 0 if v > 127 else 255)
    finally:
        g32.DeleteObject(hb)


def _exe_of_hwnd(hwnd):
    pid = wt.DWORD()
    u32.GetWindowThreadProcessId(wt.HWND(hwnd), ctypes.byref(pid))
    path = ""
    h = k32.OpenProcess(0x1000, False, pid.value)  # PROCESS_QUERY_LIMITED_INFORMATION
    if h:
        try:
            buf = ctypes.create_unicode_buffer(1024)
            n = wt.DWORD(1024)
            if k32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(n)):
                path = buf.value
        finally:
            k32.CloseHandle(h)
    return pid.value, path


def find_explorer_tray(exclude_pid=None):
    """La Shell_TrayWnd de Explorer (nunca una propia ni de otro proceso que no sea explorer.exe)."""
    h = None
    while True:
        h = u32.FindWindowExW(None, h, CLASS, None)
        if not h:
            return None
        pid, exe = _exe_of_hwnd(h)
        if exclude_pid and pid == exclude_pid:
            continue
        if exe.lower().endswith("\\explorer.exe"):
            return h


def other_taps(own_pid):
    """Ventanas Shell_TrayWnd que no son de Explorer ni de este proceso (p. ej. el receptor del
    Nega anterior, que tarda unos segundos en cerrarse tras un reinicio o una actualización)."""
    out, h = [], None
    while True:
        h = u32.FindWindowExW(None, h, CLASS, None)
        if not h:
            return out
        pid, exe = _exe_of_hwnd(h)
        if pid != own_pid and not exe.lower().endswith("\\explorer.exe"):
            out.append(h)


# ---------------------------------------------------------------- proceso receptor
class TrayTap:
    def __init__(self, port, parent_pid):
        self.port = int(port)
        self.parent = int(parent_pid)
        self.pid = k32.GetCurrentProcessId()
        self.model = TrayModel()
        self.explorer = find_explorer_tray(self.pid)
        self.hwnd = None
        self._dirty = threading.Event()
        self._lock = threading.Lock()
        self._proc = WNDPROC(self._wndproc)
        self._wm_taskbar_created = u32.RegisterWindowMessageW("TaskbarCreated")
        self._own_icons = {}

    # --- reenvío fiel a Explorer
    def _forward(self, msg, wp, lp):
        tgt = self.explorer
        if not tgt or not u32.IsWindow(tgt):
            tgt = self.explorer = find_explorer_tray(self.pid)
        if not tgt:
            return 0
        res = ctypes.c_size_t(0)
        ok = u32.SendMessageTimeoutW(tgt, msg, wp, lp, 0x0002 | 0x0008, 2000, ctypes.byref(res))  # ABORTIFHUNG|NOTIMEOUTIFNOTHUNG
        return res.value if ok else 0

    def _should_forward(self, msg):
        """Solo lo que otras apps mandan a propósito a la barra; nunca la gestión de esta ventana."""
        if msg in FORWARD_EXACT:
            return True
        if 0x0400 <= msg <= 0x7FFF:            # WM_USER..WM_APP-1: mensajes privados de la barra
            return True
        if 0xC000 <= msg <= 0xFFFF:            # mensajes registrados dirigidos a la barra
            return msg != self._wm_taskbar_created   # TaskbarCreated es una difusión: Explorer ya la recibe
        return False

    def _wndproc(self, h, msg, wp, lp):
        if msg == WM_COPYDATA and lp:
            try:
                self._observe(lp)
            except Exception:
                pass
        if msg == 0x0002:  # WM_DESTROY
            u32.PostQuitMessage(0)
            return 0
        if self._should_forward(msg):
            return self._forward(msg, wp, lp)
        return u32.DefWindowProcW(h, msg, wp, lp)

    def _observe(self, lp):
        cds = ctypes.cast(lp, ctypes.POINTER(COPYDATASTRUCT)).contents
        if cds.dwData != 1 or not cds.lpData or cds.cbData < 8 + 24:
            return
        n_bytes = min(cds.cbData, ctypes.sizeof(TRAYDATA))
        td = TRAYDATA()
        ctypes.memmove(ctypes.byref(td), cds.lpData, n_bytes)
        if td.dwSignature != 0x34753423:
            return
        n = td.nid
        flags = n.uFlags if n_bytes >= 8 + 16 else 0
        guid_hex = bytes(n.guidItem).hex() if n_bytes >= 8 + ctypes.sizeof(NID32) - 4 else ""
        png, size = None, 0
        if td.dwMessage in (NIM_ADD, NIM_MODIFY) and flags & NIF_ICON and n.hIcon:
            hc = u32.CopyIcon(wt.HICON(n.hIcon))
            if hc:
                try:
                    png, size = hicon_to_png(hc)
                finally:
                    u32.DestroyIcon(hc)
        tip = n.szTip if flags & NIF_TIP else ""
        with self._lock:
            changed = self.model.apply(td.dwMessage, int(n.hWnd), int(n.uID), flags, int(n.uCallbackMessage), tip,
                                       int(n.dwState), int(n.dwStateMask), int(n.uVersion), guid_hex, png, size)
            if td.dwMessage == NIM_SETVERSION or changed or td.dwMessage == NIM_ADD:
                self._dirty.set()

    # --- publicación a NEGA
    def snapshot(self):
        with self._lock:
            items = []
            for it in self.model.items.values():
                pid, exe = _exe_of_hwnd(it["hwnd"])
                items.append({"key": it["key"], "hwnd": it["hwnd"], "uid": it["uid"], "guid": it["guid"],
                              "cb": it["cb"], "version": it["version"], "tip": it["tip"], "hidden": it["hidden"],
                              "pid": pid, "exe": exe, "size": it["size"], "irev": it["irev"],
                              "png": base64.b64encode(it["png"]).decode() if it["png"] else ""})
            return {"rev": self.model.rev, "items": items, "tap": self.hwnd or 0}

    def _publisher(self):
        while True:
            self._dirty.wait(5.0)
            time.sleep(0.12)   # agrupar ráfagas
            self._dirty.clear()
            try:
                body = json.dumps(self.snapshot()).encode()
                req = urllib.request.Request(f"http://127.0.0.1:{self.port}/api/local/traytap", data=body,
                                             headers={"Content-Type": "application/json",
                                                      "X-Nega-Tap": os.environ.get("NEGA_TAP_TOKEN", "")},
                                             method="POST")
                urllib.request.urlopen(req, timeout=4).read()
            except Exception:
                pass

    def _prune(self):
        """Quita iconos cuya ventana ya no existe (app cerrada de golpe o Explorer reiniciado sin NIM_DELETE)."""
        with self._lock:
            if self.model.prune(lambda h: bool(u32.IsWindow(wt.HWND(h)))):
                self._dirty.set()

    # --- mantenerse delante de la de Explorer (FindWindow usa el orden Z) y con su geometría
    def _keep_first(self):
        last_explorer = self.explorer
        while True:
            time.sleep(1.5)
            if not self._parent_alive():
                u32.PostMessageW(self.hwnd, 0x0010, 0, 0)  # WM_CLOSE -> DefWindowProc la destruye (no se reenvía)
                time.sleep(5)
                os._exit(0)   # red de seguridad: si el bucle no terminó, la ventana no puede quedarse huérfana
            self._prune()
            ex = find_explorer_tray(self.pid)
            if ex and ex != last_explorer:
                # Explorer se reinició: volver delante y pedir a las apps que registren sus iconos otra vez
                self.explorer = last_explorer = ex
                self._to_front()
                time.sleep(0.5)
                self._broadcast_taskbar_created()
                continue
            if u32.FindWindowW(CLASS, None) != self.hwnd:
                self._to_front()
            self._mirror_rect()

    def _to_front(self):
        u32.SetWindowPos(self.hwnd, wt.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010)  # TOPMOST, NOSIZE|NOMOVE|NOACTIVATE

    def _mirror_rect(self):
        # Hay apps que leen GetWindowRect(FindWindow("Shell_TrayWnd")): que vean el rectángulo de la barra real
        if not self.explorer:
            return
        # Windows busca la lista de tareas en la primera «Shell_TrayWnd», que ahora es esta. Sin este dato
        # ninguna app podía poner sus botones de miniatura, su barra de progreso ni su aviso en el icono.
        lista = u32.GetPropW(self.explorer, "TaskbandHWND")
        if lista and u32.GetPropW(self.hwnd, "TaskbandHWND") != lista:
            u32.SetPropW(self.hwnd, "TaskbandHWND", lista)
        rc = wt.RECT()
        if u32.GetWindowRect(self.explorer, ctypes.byref(rc)):
            u32.SetWindowPos(self.hwnd, None, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top,
                             0x0004 | 0x0010 | 0x0200)  # NOZORDER|NOACTIVATE|NOOWNERZORDER

    def _announce(self):
        """Pide a las apps que vuelvan a registrar sus iconos, pero solo cuando el receptor del
        Nega anterior ya se ha ido: si no, apps como EarTrumpet (que solo registran su icono al
        arrancar o con TaskbarCreated) se lo mandaban al receptor que se cerraba y en el Dock
        salía su logo en vez del altavoz hasta cambiar el volumen."""
        self._broadcast_taskbar_created()
        if not other_taps(self.pid):
            return
        end = time.monotonic() + 15
        while other_taps(self.pid) and time.monotonic() < end:
            time.sleep(0.25)
        self._to_front()
        time.sleep(0.3)
        self._broadcast_taskbar_created()

    def _broadcast_taskbar_created(self):
        # Igual que hace Explorer al arrancar: aviso sin esperar respuesta (SendNotifyMessage no bloquea
        # este hilo aunque alguna ventana del sistema esté colgada).
        u32.SendNotifyMessageW(wt.HWND(0xFFFF), self._wm_taskbar_created, 0, 0)

    def _parent_alive(self):
        h = k32.OpenProcess(0x00100000, False, self.parent)  # SYNCHRONIZE
        if not h:
            return False
        try:
            return k32.WaitForSingleObject(h, 0) == 0x102
        finally:
            k32.CloseHandle(h)

    def run(self):
        if not self.explorer:
            return 2
        hinst = k32.GetModuleHandleW(None)
        wc = WNDCLASSW()
        wc.lpfnWndProc = self._proc
        wc.hInstance = hinst
        wc.lpszClassName = CLASS
        if not u32.RegisterClassW(ctypes.byref(wc)):
            return 3
        # WS_POPUP sin WS_VISIBLE; TOOLWINDOW|TOPMOST|NOACTIVATE: nunca se ve ni toma el foco
        self.hwnd = u32.CreateWindowExW(0x08000088, CLASS, None, 0x80000000, 0, 0, 0, 0, None, None, hinst, None)
        if not self.hwnd:
            return 4
        self._to_front()
        self._mirror_rect()
        threading.Thread(target=self._publisher, daemon=True).start()
        threading.Thread(target=self._keep_first, daemon=True).start()
        threading.Thread(target=self._announce, daemon=True).start()
        self._dirty.set()
        msg = wt.MSG()
        while u32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            u32.TranslateMessage(ctypes.byref(msg))
            u32.DispatchMessageW(ctypes.byref(msg))
        try:
            u32.DestroyWindow(self.hwnd)
        except Exception:
            pass
        return 0


def main():
    args = sys.argv[1:]
    port, parent = 8765, 0
    for i, a in enumerate(args):
        if a == "--port" and i + 1 < len(args):
            port = int(args[i + 1])
        elif a == "--parent" and i + 1 < len(args):
            parent = int(args[i + 1])
    if not parent:
        return 1
    return TrayTap(port, parent).run()


if __name__ == "__main__":
    sys.exit(main() or 0)

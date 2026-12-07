"""Entrada de ratón y teclado en Windows con SendInput (sin dependencias)."""
import ctypes
import ctypes.wintypes as wt

user32 = ctypes.WinDLL("user32", use_last_error=True)
ULONG_PTR = ctypes.c_size_t


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wt.LONG), ("dy", wt.LONG), ("mouseData", wt.DWORD),
                ("dwFlags", wt.DWORD), ("time", wt.DWORD), ("dwExtraInfo", ULONG_PTR)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wt.WORD), ("wScan", wt.WORD), ("dwFlags", wt.DWORD),
                ("time", wt.DWORD), ("dwExtraInfo", ULONG_PTR)]


class HARDWAREINPUT(ctypes.Structure):
    _fields_ = [("uMsg", wt.DWORD), ("wParamL", wt.WORD), ("wParamH", wt.WORD)]


class _U(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT), ("hi", HARDWAREINPUT)]


class INPUT(ctypes.Structure):
    _anonymous_ = ("u",)
    _fields_ = [("type", wt.DWORD), ("u", _U)]


user32.SendInput.argtypes = (wt.UINT, ctypes.POINTER(INPUT), ctypes.c_int)
user32.SendInput.restype = wt.UINT
user32.SetCursorPos.argtypes = (ctypes.c_int, ctypes.c_int)
user32.GetSystemMetrics.argtypes = (ctypes.c_int,)

INPUT_MOUSE, INPUT_KEYBOARD = 0, 1
M_MOVE, M_LDOWN, M_LUP, M_RDOWN, M_RUP, M_MDOWN, M_MUP = 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40
M_WHEEL, M_HWHEEL = 0x800, 0x1000
K_EXT, K_UP, K_UNICODE = 0x1, 0x2, 0x4

BUTTONS = {"left": (M_LDOWN, M_LUP), "right": (M_RDOWN, M_RUP), "middle": (M_MDOWN, M_MUP)}

VK = {
    "enter": 0x0D, "esc": 0x1B, "escape": 0x1B, "tab": 0x09, "backspace": 0x08, "space": 0x20,
    "delete": 0x2E, "del": 0x2E, "insert": 0x2D, "up": 0x26, "down": 0x28, "left": 0x25,
    "right": 0x27, "home": 0x24, "end": 0x23, "pgup": 0x21, "pgdn": 0x22, "ctrl": 0x11,
    "control": 0x11, "shift": 0x10, "alt": 0x12, "win": 0x5B, "prtsc": 0x2C, "capslock": 0x14,
    "menu": 0x5D, "volup": 0xAF, "voldown": 0xAE, "mute": 0xAD, "next": 0xB0, "prev": 0xB1,
    "stop": 0xB2, "playpause": 0xB3,
}
for i in range(1, 25):
    VK[f"f{i}"] = 0x6F + i
EXTENDED = {0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E, 0x5B, 0x5C, 0x5D,
            0xAD, 0xAE, 0xAF, 0xB0, 0xB1, 0xB2, 0xB3}


def _send(*inputs):
    arr = (INPUT * len(inputs))(*inputs)
    user32.SendInput(len(inputs), arr, ctypes.sizeof(INPUT))


def _mouse(flags, dx=0, dy=0, data=0):
    i = INPUT(type=INPUT_MOUSE)
    i.mi = MOUSEINPUT(dx, dy, data & 0xFFFFFFFF, flags, 0, 0)
    return i


def _key(vk=0, scan=0, flags=0):
    if vk in EXTENDED:
        flags |= K_EXT
    i = INPUT(type=INPUT_KEYBOARD)
    i.ki = KEYBDINPUT(vk, scan, flags, 0, 0)
    return i


# ---- ventanas de administrador (UIPI) ----
# Windows no deja que un programa normal mande clics ni teclas a una ventana abierta como
# administrador (Administrador de tareas, instaladores…). SendInput no da error: simplemente
# no pasa nada. Se detecta para mover el cursor por otra vía y avisar al móvil.
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
advapi32 = ctypes.WinDLL("advapi32", use_last_error=True)
user32.GetForegroundWindow.restype = wt.HWND
user32.GetWindowThreadProcessId.argtypes = (wt.HWND, ctypes.POINTER(wt.DWORD))
user32.GetCursorPos.argtypes = (ctypes.POINTER(wt.POINT),)
kernel32.OpenProcess.argtypes = (wt.DWORD, wt.BOOL, wt.DWORD)
kernel32.OpenProcess.restype = wt.HANDLE
kernel32.GetCurrentProcess.restype = wt.HANDLE
kernel32.CloseHandle.argtypes = (wt.HANDLE,)
advapi32.OpenProcessToken.argtypes = (wt.HANDLE, wt.DWORD, ctypes.POINTER(wt.HANDLE))
advapi32.GetTokenInformation.argtypes = (wt.HANDLE, ctypes.c_int, ctypes.c_void_p, wt.DWORD, ctypes.POINTER(wt.DWORD))
advapi32.GetSidSubAuthorityCount.argtypes = (ctypes.c_void_p,)
advapi32.GetSidSubAuthorityCount.restype = ctypes.POINTER(ctypes.c_ubyte)
advapi32.GetSidSubAuthority.argtypes = (ctypes.c_void_p, wt.DWORD)
advapi32.GetSidSubAuthority.restype = ctypes.POINTER(wt.DWORD)

_TOKEN_QUERY, _QUERY_LIMITED = 0x0008, 0x1000
_TokenIntegrityLevel = 25


def _integrity(hproc):
    """Nivel de integridad del proceso (0x2000 normal, 0x3000 administrador, 0x4000 sistema) o None."""
    tok = wt.HANDLE()
    if not advapi32.OpenProcessToken(hproc, _TOKEN_QUERY, ctypes.byref(tok)):
        return None
    try:
        need = wt.DWORD()
        advapi32.GetTokenInformation(tok, _TokenIntegrityLevel, None, 0, ctypes.byref(need))
        if not need.value:
            return None
        buf = ctypes.create_string_buffer(need.value)
        if not advapi32.GetTokenInformation(tok, _TokenIntegrityLevel, buf, need, ctypes.byref(need)):
            return None
        sid = ctypes.c_void_p.from_buffer(buf).value  # TOKEN_MANDATORY_LABEL.Label.Sid
        n = advapi32.GetSidSubAuthorityCount(sid)[0]
        return advapi32.GetSidSubAuthority(sid, n - 1)[0]
    finally:
        kernel32.CloseHandle(tok)


_own_il = [None]
_fg_cache = [0, 0.0, False]  # hwnd, instante, bloqueada


def _own_integrity():
    if _own_il[0] is None:
        try:
            _own_il[0] = _integrity(kernel32.GetCurrentProcess()) or 0x2000
        except Exception:
            _own_il[0] = 0x2000
    return _own_il[0]


def foreground_blocked() -> bool:
    """True si la ventana de delante está por encima de Nega (administrador o sistema)."""
    import time
    try:
        h = user32.GetForegroundWindow()
        if not h:
            return False
        now = time.monotonic()
        if _fg_cache[0] == h and now - _fg_cache[1] < 1.0:
            return _fg_cache[2]
        pid = wt.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        blocked = False
        hp = kernel32.OpenProcess(_QUERY_LIMITED, False, pid.value) if pid.value else None
        if hp:
            try:
                il = _integrity(hp)
                # Token ilegible (p. ej. procesos aislados de navegador): no se supone nada
                blocked = il is not None and il > _own_integrity()
            finally:
                kernel32.CloseHandle(hp)
        _fg_cache[:] = [h, now, blocked]
        return blocked
    except Exception:
        return False


def move(dx, dy):
    if foreground_blocked():
        # SetCursorPos no pasa por el filtro de Windows: el cursor se sigue moviendo
        p = wt.POINT()
        if user32.GetCursorPos(ctypes.byref(p)):
            user32.SetCursorPos(p.x + int(dx), p.y + int(dy))
            return
    _send(_mouse(M_MOVE, int(dx), int(dy)))


def move_to(x, y):
    user32.SetCursorPos(int(x), int(y))


def screen_size():
    return user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)


def cursor_norm():
    """Posición del ratón en la pantalla principal, de 0 a 1 (la que ve el móvil). None si no se puede."""
    p = wt.POINT()
    if not user32.GetCursorPos(ctypes.byref(p)):
        return None
    w, h = screen_size()
    if not w or not h:
        return None
    return round(p.x / w, 4), round(p.y / h, 4)


def click(button="left", count=1):
    down, up = BUTTONS.get(button, BUTTONS["left"])
    seq = []
    for _ in range(max(1, min(int(count), 3))):
        seq += [_mouse(down), _mouse(up)]
    _send(*seq)


def button(button="left", pressed=True):
    down, up = BUTTONS.get(button, BUTTONS["left"])
    _send(_mouse(down if pressed else up))


def scroll(dy=0, dx=0):
    seq = []
    if dy:
        seq.append(_mouse(M_WHEEL, data=int(dy)))
    if dx:
        seq.append(_mouse(M_HWHEEL, data=int(dx)))
    if seq:
        _send(*seq)


def _vk_for(name):
    name = name.strip().lower()
    if name in VK:
        return VK[name]
    if len(name) == 1 and name.isalnum():
        return ord(name.upper())
    raise ValueError(f"tecla desconocida: {name}")


def combo(spec):
    """Pulsa una combinación como 'ctrl+shift+esc' o 'win+d'."""
    keys = [_vk_for(k) for k in str(spec).split("+") if k.strip()]
    if not keys:
        return
    seq = [_key(k) for k in keys] + [_key(k, flags=K_UP) for k in reversed(keys)]
    _send(*seq)


def key_state(name, pressed):
    vk = _vk_for(name)
    _send(_key(vk, flags=0 if pressed else K_UP))


def type_text(text):
    seq = []
    for ch in str(text).replace("\r\n", "\n"):
        if ch == "\n":
            seq += [_key(0x0D), _key(0x0D, flags=K_UP)]
            continue
        data = ch.encode("utf-16-le")
        for j in range(0, len(data), 2):
            unit = int.from_bytes(data[j:j + 2], "little")
            seq += [_key(0, unit, K_UNICODE), _key(0, unit, K_UNICODE | K_UP)]
    for j in range(0, len(seq), 200):
        _send(*seq[j:j + 200])

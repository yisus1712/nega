"""Atajos globales de teclado (RegisterHotKey), con su propio bucle de mensajes."""
import ctypes
import ctypes.wintypes as wt
import threading

MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, MOD_NOREPEAT = 0x1, 0x2, 0x4, 0x8, 0x4000
WM_HOTKEY = 0x0312

_MODS = {"ctrl": MOD_CONTROL, "alt": MOD_ALT, "shift": MOD_SHIFT, "win": MOD_WIN}
_SPECIAL = {
    "space": 0x20, "espacio": 0x20, "tab": 0x09, "enter": 0x0D, "esc": 0x1B, "escape": 0x1B,
    "backspace": 0x08, "del": 0x2E, "delete": 0x2E, "insert": 0x2D, "home": 0x24, "end": 0x23,
    "pgup": 0x21, "pgdn": 0x22, "prtsc": 0x2C,
    "up": 0x26, "down": 0x28, "left": 0x25, "right": 0x27,
}
_STATE = {"tid": 0, "lock": threading.Lock()}


def _parse(spec):
    mods, vk = MOD_NOREPEAT, None
    for part in spec.lower().split("+"):
        part = part.strip()
        if part in _MODS:
            mods |= _MODS[part]
        elif part in _SPECIAL:
            vk = _SPECIAL[part]
        elif len(part) == 1 and part.isalnum():
            vk = ord(part.upper())
        elif part.startswith("f") and part[1:].isdigit():
            n = int(part[1:])
            if 1 <= n <= 24:
                vk = 0x6F + n
    if vk is None:
        raise ValueError(spec)
    return mods, vk


def stop():
    u32 = ctypes.windll.user32
    with _STATE["lock"]:
        tid = _STATE["tid"]
        _STATE["tid"] = 0
    if tid:
        u32.PostThreadMessageW(tid, 0x0012, 0, 0)  # WM_QUIT


def start(bindings, on_error=print):
    """bindings: {'ctrl+alt+m': callback}. Los atajos ya usados por otra app se avisan y se saltan."""
    stop()

    def loop():
        user32 = ctypes.windll.user32
        k32 = ctypes.windll.kernel32
        tid = k32.GetCurrentThreadId()
        with _STATE["lock"]:
            _STATE["tid"] = tid
        actions = {}
        for i, (spec, cb) in enumerate(bindings.items(), start=1):
            try:
                mods, vk = _parse(spec)
                if user32.RegisterHotKey(None, i, mods, vk):
                    actions[i] = cb
                else:
                    on_error(f"El atajo {spec} ya lo usa otra app")
            except ValueError:
                on_error(f"Atajo no válido: {spec}")
        msg = wt.MSG()
        try:
            while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
                if msg.message == WM_HOTKEY and msg.wParam in actions:
                    try:
                        actions[msg.wParam]()
                    except Exception as e:
                        on_error(f"Atajo: {e}")
        finally:
            for i in list(actions):
                try:
                    user32.UnregisterHotKey(None, i)
                except Exception:
                    pass
            with _STATE["lock"]:
                if _STATE["tid"] == tid:
                    _STATE["tid"] = 0

    threading.Thread(target=loop, daemon=True, name="hotkeys").start()

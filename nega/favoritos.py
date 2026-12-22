"""El corazón de la isla: guarda en «Canciones que te gustan» lo que suena en Spotify.

Se usa el atajo del propio Spotify (Alt+Mayús+B), que solo atiende con su ventana delante: se trae un
instante, se manda y se devuelve el foco. Sin cuentas: su API solo admite cinco personas por aplicación
y exige Premium. El atajo también quita la canción si ya estaba, y Spotify no deja saberlo."""
import ctypes
import time
from ctypes import wintypes as wt
from pathlib import Path

from . import taskbar, winput

u32 = taskbar.u32
SW_MINIMIZE = 6


def _ventana(exe):
    """La ventana principal de la app (la visible con título), o None si está cerrada o en la bandeja."""
    hallada = []

    def mira(h, _):
        if u32.IsWindowVisible(h) and u32.GetWindowTextLengthW(h):
            pid = wt.DWORD()
            u32.GetWindowThreadProcessId(h, ctypes.byref(pid))
            if Path(taskbar._exe(pid.value) or "").name.lower() == exe:
                hallada.append(h)
                return False
        return True

    u32.EnumWindows(taskbar.WNDENUMPROC(mira), 0)
    return hallada[0] if hallada else None


def _delante(h, seg):
    fin = time.monotonic() + seg
    while u32.GetForegroundWindow() != h:
        if time.monotonic() >= fin:
            return False
        time.sleep(0.01)
    return True


def guardar(exe="spotify.exe"):
    """True si el atajo ha llegado a la app. Sin ella delante no se manda ninguna tecla."""
    h = _ventana(exe)
    if not h:
        return False
    antes = u32.GetForegroundWindow()
    minimizada = bool(u32.IsIconic(h))
    if antes != h:
        taskbar.focus(h, toggle=False)
    try:
        if not _delante(h, 0.8):
            return False
        time.sleep(0.35 if minimizada else 0.12)  # que la página recupere el teclado
        if u32.GetForegroundWindow() != h:
            return False
        alt, may, b = winput.VK["alt"], winput.VK["shift"], ord("B")
        arriba = winput.K_UP
        winput._send(winput._key(alt), winput._key(may), winput._key(b),
                     winput._key(b, flags=arriba), winput._key(may, flags=arriba), winput._key(alt, flags=arriba))
        time.sleep(0.15)
        return True
    finally:
        if minimizada:
            u32.ShowWindowAsync(h, SW_MINIMIZE)
        if antes and antes != h and u32.GetForegroundWindow() in (h, 0, None):
            taskbar.focus(antes, toggle=False)

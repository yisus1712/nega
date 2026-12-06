"""Vigilante aparte: si Nega se cierra de golpe (Administrador de tareas, cuelgue…), devuelve la barra de Windows.

Se lanza como proceso independiente: python -m nega.watchdog <pid>

Además de esperar a que el proceso muera, comprueba cada pocos segundos que el
servidor local sigue respondiendo. Si NEGA sigue vivo pero colgado más de un
minuto con la barra de Windows escondida, la devuelve (el vigilante interno de
NEGA deja de esconderla en cuanto su bucle deja de latir, así que no se pelean).
"""
import ctypes
import json
import os
import sys
import time
from pathlib import Path

CFG = Path(__file__).resolve().parent.parent / "datos" / "config.json"


def _wait_pid_exit(pid, timeout_s=None, sleep=None):
    """Espera sin consumo de CPU a que termine `pid`. True si sigue vivo al agotar `timeout_s`."""
    if sleep is not None:          # pruebas: sin procesos reales
        sleep(timeout_s or 0)
        return True
    try:
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        h = k32.OpenProcess(0x00100000, False, int(pid))  # SYNCHRONIZE
        if h:
            try:
                ms = 0xFFFFFFFF if timeout_s is None else int(timeout_s * 1000)
                return k32.WaitForSingleObject(h, ms) == 0x102   # WAIT_TIMEOUT
            finally:
                k32.CloseHandle(h)
    except Exception:
        pass
    import psutil
    t_end = None if timeout_s is None else time.monotonic() + timeout_s
    while psutil.pid_exists(pid):
        try:
            if psutil.Process(pid).status() == psutil.STATUS_ZOMBIE:
                return False
        except psutil.Error:
            return False
        if t_end is not None and time.monotonic() >= t_end:
            return True
        time.sleep(1.5)
    return False


HANG_LIMIT_S = 60.0
POLL_S = 5.0


def _port():
    try:
        p = int(json.loads(CFG.read_text(encoding="utf-8-sig")).get("port") or 8765)
        return p if 1024 <= p <= 65535 else 8765
    except Exception:
        return 8765


def _alive_http(port, timeout=4.0):
    import urllib.request
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/local/perfstats", timeout=timeout) as r:
            return r.status == 200
    except Exception:
        return False


def _hidden_by_nega():
    try:
        return bool(json.loads(CFG.read_text(encoding="utf-8-sig")).get("taskbar_hidden_by_nega"))
    except Exception:
        return False


def watch(pid, alive=None, hidden=None, restore=None, sleep=None, clock=None, max_loops=None):
    """Espera a que muera `pid`; mientras vive, devuelve la barra si NEGA se cuelga.

    Las funciones son inyectables para poder probar la lógica sin procesos reales."""
    alive = alive or (lambda: _alive_http(_port()))
    hidden = hidden or _hidden_by_nega
    restore = restore or (lambda: restore_now(force=False))
    clock = clock or time.monotonic
    seen_ok = False
    bad_since = None
    restored = False
    loops = 0
    while max_loops is None or loops < max_loops:
        loops += 1
        if not _wait_pid_exit(pid, timeout_s=POLL_S, sleep=sleep):
            return "exit"
        if alive():
            seen_ok, bad_since, restored = True, None, False
            continue
        if not seen_ok:
            continue          # todavía arrancando: nunca se ha visto responder
        now = clock()
        bad_since = bad_since or now
        if not restored and now - bad_since >= HANG_LIMIT_S and hidden():
            restore()
            restored = True
    return "loops"


def restore_now(force: bool = False):
    """Devuelve la barra de Windows si Nega la ocultó, o si se pide expresamente."""
    try:
        cfg = json.loads(CFG.read_text(encoding="utf-8-sig"))
    except Exception:
        cfg = {}
    if force or cfg.get("taskbar_hidden_by_nega") or cfg.get("dock") or cfg.get("hide_taskbar_only"):
        from . import taskbar
        ah = cfg.get("taskbar_autohide_before")
        taskbar.show_windows_taskbar(True if ah is None else bool(ah))
        if cfg:
            cfg["taskbar_hidden_by_nega"] = False
            try:
                tmp = CFG.with_suffix(".tmp")
                tmp.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf-8")
                os.replace(tmp, CFG)
            except Exception:
                pass


def main():
    args = sys.argv[1:]
    if "--restore-now" in args:
        restore_now(force="--force" in args)
        return
    if not args:
        return
    watch(int(args[0]))
    restore_now(force=False)


if __name__ == "__main__":
    main()

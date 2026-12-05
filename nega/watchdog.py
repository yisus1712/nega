"""Vigilante aparte: si Nega se cierra de golpe (Administrador de tareas, cuelgue…), devuelve la barra de Windows.

Se lanza como proceso independiente: python -m nega.watchdog <pid>
"""
import ctypes
import json
import sys
import time
from pathlib import Path

CFG = Path(__file__).resolve().parent.parent / "datos" / "config.json"


def _wait_pid_exit(pid):
    """Espera sin consumo de CPU usando el evento del kernel sobre el proceso padre."""
    try:
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        h = k32.OpenProcess(0x00100000, False, int(pid))  # SYNCHRONIZE
        if h:
            try:
                k32.WaitForSingleObject(h, 0xFFFFFFFF)
                return
            finally:
                k32.CloseHandle(h)
    except Exception:
        pass
    import psutil
    while psutil.pid_exists(pid):
        try:
            if psutil.Process(pid).status() == psutil.STATUS_ZOMBIE:
                break
        except psutil.Error:
            break
        time.sleep(1.5)


def main():
    _wait_pid_exit(int(sys.argv[1]))
    try:
        cfg = json.loads(CFG.read_text(encoding="utf-8-sig"))
    except Exception:
        cfg = {}
    if cfg.get("taskbar_hidden_by_nega") or cfg.get("dock") or cfg.get("hide_taskbar_only"):
        from . import taskbar
        ah = cfg.get("taskbar_autohide_before")
        taskbar.show_windows_taskbar(True if ah is None else bool(ah))
        cfg["taskbar_hidden_by_nega"] = False
        try:
            CFG.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf-8")
        except Exception:
            pass


if __name__ == "__main__":
    main()

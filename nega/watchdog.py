"""Vigilante aparte: si Nega se cierra de golpe (Administrador de tareas, cuelgue…), devuelve la barra de Windows.

Se lanza como proceso independiente: python -m nega.watchdog <pid>
"""
import ctypes
import json
import os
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
    _wait_pid_exit(int(args[0]))
    restore_now(force=False)


if __name__ == "__main__":
    main()

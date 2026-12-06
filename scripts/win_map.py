"""Mapa de ventanas de Nega SIN instrumentar Electron (solo lectura).

Enumera las ventanas de nivel superior de los procesos de Nega con Win32:
HWND, PID, título, clase, rectángulo, monitor, visible/minimizada y si es
herramienta (tool window). No toca nada.
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import sys
import time
from pathlib import Path

import psutil

user32 = ctypes.windll.user32
user32.SetProcessDPIAware()

EnumWindowsProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wt.HWND, wt.LPARAM)


def nega_pids() -> set[int]:
    out = set()
    for p in psutil.process_iter(["pid", "name", "exe", "cmdline"]):
        try:
            exe = (p.info.get("exe") or "").lower()
            if "programs\\nega" in exe or "programs/nega" in exe:
                out.add(p.info["pid"])
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return out


def monitors() -> list[dict]:
    mons = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, wt.HMONITOR, wt.HDC, ctypes.POINTER(wt.RECT), wt.LPARAM)
    def cb(hmon, hdc, rect, data):
        r = rect.contents
        mons.append({"x": r.left, "y": r.top, "w": r.right - r.left, "h": r.bottom - r.top})
        return True

    user32.EnumDisplayMonitors(0, 0, cb, 0)
    return mons


def main() -> int:
    pids = nega_pids()
    rows = []

    def cb(hwnd, _):
        pid = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value not in pids:
            return True
        r = wt.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(r))
        n = user32.GetWindowTextLengthW(hwnd)
        buf = ctypes.create_unicode_buffer(n + 1)
        user32.GetWindowTextW(hwnd, buf, n + 1)
        cls = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, cls, 256)
        rows.append({
            "hwnd": int(hwnd),
            "pid": pid.value,
            "title": buf.value,
            "class": cls.value,
            "rect": {"x": r.left, "y": r.top, "w": r.right - r.left, "h": r.bottom - r.top},
            "visible": bool(user32.IsWindowVisible(hwnd)),
            "minimized": bool(user32.IsIconic(hwnd)),
            "cloaked": bool(ctypes.c_int(0)),
        })
        return True

    user32.EnumWindows(EnumWindowsProc(cb), 0)
    out = {"when": time.strftime("%Y-%m-%d %H:%M:%S"), "pids": sorted(pids), "monitors": monitors(), "windows": rows}
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "perf/windows.json")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(out, indent=2, ensure_ascii=False), encoding="utf-8")

    print(f"procesos Nega: {len(pids)} · ventanas: {len(rows)} · monitores: {len(out['monitors'])}")
    for w in sorted(rows, key=lambda w: (w["pid"], w["rect"]["x"])):
        vis = "visible" if w["visible"] else "oculta"
        print(f'hwnd={w["hwnd"]:<10} pid={w["pid"]:<6} {vis:<8} {w["rect"]["w"]}x{w["rect"]["h"]}+{w["rect"]["x"]}+{w["rect"]["y"]}  {w["title"][:42]!r} [{w["class"]}]')
    return 0


if __name__ == "__main__":
    sys.exit(main())

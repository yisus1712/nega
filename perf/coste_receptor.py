"""Coste y estabilidad del receptor de bandeja que está usando Nega.

Mide 20 s el proceso del receptor (CPU y memoria privada), y comprueba al principio y al final
que el Dock sigue viendo iconos vivos. Compara con el receptor de Python si se le pasa su PID.

Uso: .venv\\Scripts\\python.exe perf\\coste_receptor.py [segundos]
"""
import json
import sys
import time
import urllib.request
from pathlib import Path

import psutil

RAIZ = Path(__file__).resolve().parent.parent
SEGUNDOS = float(sys.argv[1]) if len(sys.argv) > 1 else 20.0


def procesos_receptor():
    out = []
    for p in psutil.process_iter(["pid", "name", "cmdline"]):
        try:
            nombre = (p.info["name"] or "").lower()
            cmd = " ".join(p.info["cmdline"] or [])
            if nombre == "nega-nucleo.exe" and "--bandeja" in cmd:
                out.append(("rust", p))
            elif nombre in ("pythonw.exe", "python.exe") and "nega.traytap" in cmd:
                out.append(("python", p))
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
    return out


def iconos_vivos():
    try:
        with urllib.request.urlopen("http://127.0.0.1:8765/api/local/trayapps?all=1", timeout=25) as r:
            apps = json.loads(r.read().decode())
        return sum(1 for a in apps if a.get("hasLiveIcon")), len(apps)
    except Exception as exc:
        return None, str(exc)


def medir(kind, proc, segundos):
    t0 = time.time()
    c0 = sum(proc.cpu_times()[:2])
    picos = []
    while time.time() - t0 < segundos:
        time.sleep(0.5)
        try:
            picos.append(proc.memory_info().private / (1024 * 1024))
        except psutil.Error:
            break
    cpu = sum(proc.cpu_times()[:2]) - c0
    real = time.time() - t0
    try:
        mem = proc.memory_info().private / (1024 * 1024)
        hilos = proc.num_threads()
        handles = proc.num_handles() if hasattr(proc, "num_handles") else None
    except psutil.Error:
        mem, hilos, handles = 0, 0, None
    return {"receptor": kind, "pid": proc.pid, "segundos": round(real, 1),
            "cpu_ms": round(cpu * 1000, 1),
            "cpu_pct_de_un_nucleo": round(100 * cpu / real, 2),
            "mem_privada_mb": round(mem, 1),
            "mem_max_mb": round(max(picos), 1) if picos else None,
            "hilos": hilos, "handles": handles}


def main():
    vivos0, total0 = iconos_vivos()
    procs = procesos_receptor()
    if not procs:
        print("No hay receptor de bandeja en marcha.")
        return 1
    salida = {"iconos_al_principio": vivos0, "items": total0,
              "receptores": [medir(k, p, SEGUNDOS) for k, p in procs]}
    vivos1, total1 = iconos_vivos()
    salida["iconos_al_final"] = vivos1
    salida["items_al_final"] = total1
    print(json.dumps(salida, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

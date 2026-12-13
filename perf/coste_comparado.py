"""Coste de los dos receptores de bandeja, medido igual y seguido: Rust contra Python.

Deja el interruptor como estaba al empezar. Uso:
.venv\\Scripts\\python.exe perf\\coste_comparado.py [segundos_por_receptor]
"""
import json
import sys
import time
import urllib.request
from pathlib import Path

import psutil

RAIZ = Path(__file__).resolve().parent.parent
BASE = "http://127.0.0.1:8765"
SEGUNDOS = float(sys.argv[1]) if len(sys.argv) > 1 else 30.0


def api(ruta, datos=None):
    cuerpo = json.dumps(datos).encode() if datos is not None else None
    req = urllib.request.Request(BASE + ruta, data=cuerpo, method="POST" if cuerpo else "GET",
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=25) as r:
        return json.loads(r.read().decode() or "null")


def interruptor(valor):
    api("/api/local/action", {"a": "set", "key": "bandeja_rust", "value": bool(valor)})


def receptor(kind):
    for p in psutil.process_iter(["pid", "name", "cmdline"]):
        try:
            nombre = (p.info["name"] or "").lower()
            cmd = " ".join(p.info["cmdline"] or [])
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
        if kind == "rust" and nombre == "nega-nucleo.exe" and "--bandeja" in cmd:
            return p
        if kind == "python" and nombre in ("pythonw.exe", "python.exe") and "nega.traytap" in cmd:
            return p
    return None


def medir(kind, segundos):
    p = receptor(kind)
    if p is None:
        return {"receptor": kind, "error": "no está en marcha"}
    try:
        p.cpu_percent(None)   # reinicia el contador interno
        time.sleep(0.2)
        c0 = sum(p.cpu_times()[:2])
        t0 = time.time()
        mem = []
        while time.time() - t0 < segundos:
            time.sleep(0.5)
            mem.append(p.memory_info().private / (1024 * 1024))
        cpu = sum(p.cpu_times()[:2]) - c0
        real = time.time() - t0
        vivos, total = iconos()
        return {"receptor": kind, "pid": p.pid, "segundos": round(real, 1),
                "cpu_ms": round(cpu * 1000, 1), "cpu_pct_de_un_nucleo": round(100 * cpu / real, 2),
                "mem_privada_mb": round(mem[-1], 1) if mem else None,
                "hilos": p.num_threads(), "handles": p.num_handles(),
                "iconos_vivos": vivos, "items": total}
    except psutil.Error as exc:
        return {"receptor": kind, "error": str(exc)}


def iconos():
    try:
        with urllib.request.urlopen(BASE + "/api/local/trayapps?all=1", timeout=25) as r:
            a = json.loads(r.read().decode())
        return sum(1 for x in a if x.get("hasLiveIcon")), len(a)
    except Exception:
        return None, None


def main():
    estado = api("/api/local/state")
    original = bool(estado.get("bandejaRust"))
    print(f"Empezando con {'Rust' if original else 'Python'}")

    interruptor(True)
    time.sleep(12)
    rust = medir("rust", SEGUNDOS)

    interruptor(False)
    time.sleep(12)
    py = medir("python", SEGUNDOS)

    interruptor(original)
    salida = {"cuando": time.strftime("%Y-%m-%d %H:%M:%S"), "segundos": SEGUNDOS,
              "rust": rust, "python": py, "interruptor_final": original}
    (RAIZ / "perf" / "coste_comparado.json").write_text(
        json.dumps(salida, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(salida, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

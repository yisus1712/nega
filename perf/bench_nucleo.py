"""Compara el coste de medir el estado de la pantalla: núcleo en Rust contra el código actual.

Mide lo mismo que el Dock pregunta sin parar (`has_maximized_window` y `foreground_fullscreen`)
a 25 Hz, y el mismo muestreo con `nega-nucleo.exe --grabar`.

Uso: .venv\\Scripts\\python.exe perf\\bench_nucleo.py [segundos]
Deja el resultado en perf/bench_nucleo.json.
"""
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(RAIZ))

HZ = 25
SEGUNDOS = float(sys.argv[1]) if len(sys.argv) > 1 else 10.0


def bench_rust():
    exe = RAIZ / "nucleo" / "target" / "release" / "nega-nucleo.exe"
    if not exe.is_file():
        return None
    with tempfile.TemporaryDirectory() as tmp:
        ruta = Path(tmp) / "m.jsonl"
        t0 = time.perf_counter()
        r = subprocess.run([str(exe), "--grabar", str(ruta), "--hz", str(HZ),
                            "--segundos", str(SEGUNDOS)], capture_output=True, timeout=SEGUNDOS + 20)
        real = time.perf_counter() - t0
        if r.returncode != 0:
            return None
        lineas = [json.loads(x) for x in ruta.read_text(encoding="utf-8").splitlines() if x.strip()]
        if not lineas:
            return None
        cpu_ms = lineas[-1]["proceso"]["cpu_ms"] - lineas[0]["proceso"]["cpu_ms"]
        mem_mb = lineas[-1]["proceso"]["mem_mb"]
        ancho = sum(1 for _ in lineas)
        return {
            "muestras": ancho,
            "segundos": round(real, 2),
            "cpu_ms": cpu_ms,
            "cpu_pct_de_un_nucleo": round(100.0 * cpu_ms / (real * 1000.0), 2),
            "ms_por_muestra": round(cpu_ms / ancho, 3),
            "mem_mb": mem_mb,
        }


def bench_python():
    from nega import taskbar
    # Calentar cachés (la primera llamada abre procesos y enumera la bandeja).
    taskbar.has_maximized_window()
    taskbar.foreground_fullscreen()
    total = int(SEGUNDOS * HZ)
    intervalo = 1.0 / HZ
    t0 = time.process_time()
    w0 = time.perf_counter()
    for i in range(total):
        taskbar.has_maximized_window()
        taskbar.foreground_fullscreen()
        objetivo = w0 + intervalo * (i + 1)
        retraso = objetivo - time.perf_counter()
        if retraso > 0:
            time.sleep(retraso)
    real = time.perf_counter() - w0
    cpu = time.process_time() - t0
    return {
        "muestras": total,
        "segundos": round(real, 2),
        "cpu_ms": round(cpu * 1000.0, 1),
        "cpu_pct_de_un_nucleo": round(100.0 * cpu / real, 2),
        "ms_por_muestra": round(cpu * 1000.0 / total, 3),
    }


def bench_cliente(n=20):
    """Coste de una consulta desde Python: proceso vivo contra arrancar uno cada vez."""
    from nega import nucleo
    nucleo.estado(ttl=0)          # arranca el proceso y se queda vivo
    t0 = time.perf_counter()
    for _ in range(n):
        nucleo.estado(ttl=0)
    vivo_ms = (time.perf_counter() - t0) * 1000.0 / n
    nucleo.cerrar()
    os.environ["NEGA_NUCLEO_UNICO"] = "1"   # un exe nuevo por consulta
    m = 5
    t0 = time.perf_counter()
    for _ in range(m):
        nucleo.estado(ttl=0)
    unico_ms = (time.perf_counter() - t0) * 1000.0 / m
    del os.environ["NEGA_NUCLEO_UNICO"]
    return {"proceso_vivo_ms": round(vivo_ms, 2), "uno_por_consulta_ms": round(unico_ms, 2),
            "factor": round(unico_ms / vivo_ms, 1) if vivo_ms else None}


def main():
    print(f"Midiendo {SEGUNDOS:.0f} s a {HZ} Hz...")
    rust = bench_rust()
    py = bench_python()
    cliente = bench_cliente()
    out = {"hz": HZ, "segundos": SEGUNDOS, "rust": rust, "python": py, "cliente": cliente,
           "cuando": time.strftime("%Y-%m-%d %H:%M:%S")}
    if rust:
        out["factor"] = round(py["cpu_ms"] / rust["cpu_ms"], 1) if rust["cpu_ms"] else None
    destino = RAIZ / "perf" / "bench_nucleo.json"
    destino.write_text(json.dumps(out, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(out, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()

"""Cliente del núcleo en Rust (`nucleo/`).

Lee el estado de la pantalla desde `nega-nucleo.exe`: monitores, ventana de delante, si está a
pantalla completa, la barra de Windows y las ventanas de Nega. **Solo lectura**: no oculta nada,
no mueve ventanas y no cambia ajustes.

El proceso se arranca una vez (`nega-nucleo.exe --servir`) y se queda vivo: cada consulta es una
línea por stdin y otra de vuelta, sin crear procesos. `NEGA_NUCLEO_UNICO=1` fuerza el modo de un
solo disparo (arranca y muere en cada consulta), útil para comparar.

Mientras el exe no esté compilado, `estado()` devuelve `None` y Nega sigue funcionando con su
código de siempre (`nega/taskbar.py`), que es lo que se usa hoy.

Compilar: `cargo build --release --manifest-path nucleo/Cargo.toml`
Ver una medida: `python -m nega.nucleo --ver`
Grabar 20 s: `python -m nega.nucleo --grabar 20`
"""
from __future__ import annotations

import atexit
import json
import os
import queue
import subprocess
import threading
import time
from pathlib import Path

_RAIZ = Path(__file__).resolve().parent.parent
_NOMBRE = "nega-nucleo.exe" if os.name == "nt" else "nega-nucleo"
_CACHE = {"t": 0.0, "estado": None}
_PROCESO = {"proc": None, "cola": None, "hilo": None}
_CANDADO = threading.Lock()


def ruta_exe():
    """Ruta del exe del núcleo, o None si no está compilado. `NEGA_NUCLEO` la fuerza."""
    env = str(os.environ.get("NEGA_NUCLEO") or "").strip().strip('"')
    candidatas = [Path(env)] if env else []
    candidatas += [
        _RAIZ / "nucleo" / "target" / "release" / _NOMBRE,
        _RAIZ / "nega" / "bin" / _NOMBRE,   # el que llevan el instalador y la actualización
        _RAIZ / "runtime" / _NOMBRE,
    ]
    for c in candidatas:
        try:
            if c.is_file():
                return c
        except OSError:
            continue
    return None


def disponible() -> bool:
    return ruta_exe() is not None


def _banderas():
    return getattr(subprocess, "CREATE_NO_WINDOW", 0)


def _arrancar():
    """Arranca el proceso vivo y el hilo que lee sus respuestas. Se llama con el candado puesto."""
    exe = ruta_exe()
    if exe is None:
        return None
    try:
        p = subprocess.Popen(
            [str(exe), "--servir"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            bufsize=1,
            creationflags=_banderas(),
        )
    except (OSError, ValueError):
        return None
    cola = queue.Queue()

    def leer():
        # Un hilo aparte para poder esperar con límite de tiempo sin bloquear a quien pregunta.
        try:
            for linea in p.stdout:
                cola.put(linea)
        except (OSError, ValueError):
            pass
        finally:
            cola.put(None)

    hilo = threading.Thread(target=leer, daemon=True, name="nucleo-lector")
    hilo.start()
    _PROCESO.update(proc=p, cola=cola, hilo=hilo)
    return p


def _matar():
    """Cierra el proceso y olvida su cola. Se llama con el candado puesto."""
    p = _PROCESO.get("proc")
    _PROCESO.update(proc=None, cola=None, hilo=None)
    if p is None:
        return
    try:
        if p.poll() is None:
            try:
                if p.stdin:
                    p.stdin.write("cerrar\n")
                    p.stdin.flush()
            except (OSError, ValueError):
                pass
            try:
                p.wait(timeout=0.8)
            except subprocess.TimeoutExpired:
                p.terminate()
                try:
                    p.wait(timeout=0.7)
                except subprocess.TimeoutExpired:
                    p.kill()
    except OSError:
        pass
    for flujo in (p.stdin, p.stdout):
        try:
            if flujo:
                flujo.close()
        except (OSError, ValueError):
            pass


def vivo() -> bool:
    """True si el proceso vivo está arrancado y responde (no lo arranca)."""
    p = _PROCESO.get("proc")
    return bool(p is not None and p.poll() is None)


def pid_proceso():
    """PID del proceso vivo, o None. Sirve para comprobar que no se arranca uno por consulta."""
    p = _PROCESO.get("proc")
    return p.pid if p is not None and p.poll() is None else None


def _pedir(cmd, timeout=2.0):
    """Una línea al proceso vivo; devuelve su respuesta ya leída, o None."""
    if str(os.environ.get("NEGA_NUCLEO_UNICO") or "").strip() in ("1", "si", "sí", "true"):
        return None
    with _CANDADO:
        for _ in range(2):
            p = _PROCESO.get("proc")
            if p is None or p.poll() is not None:
                _matar()
                p = _arrancar()
                if p is None:
                    return None
            cola = _PROCESO.get("cola")
            try:
                p.stdin.write(cmd + "\n")
                p.stdin.flush()
                linea = cola.get(timeout=timeout)
            except (OSError, ValueError, AttributeError):
                _matar()
                continue
            except queue.Empty:
                _matar()
                continue
            if not linea:
                _matar()
                continue
            try:
                return json.loads(linea.strip())
            except ValueError:
                _matar()
                continue
    return None


def _un_disparo(args, timeout=4.0):
    exe = ruta_exe()
    if exe is None:
        return None
    try:
        r = subprocess.run([str(exe), *args], capture_output=True, timeout=timeout,
                           creationflags=_banderas(), check=False)
    except (OSError, subprocess.SubprocessError):
        return None
    if r.returncode != 0:
        return None
    return r.stdout.decode("utf-8", "replace")


def _ultimo_json(texto, tipo):
    if not texto:
        return None
    for linea in reversed(texto.splitlines()):
        linea = linea.strip()
        if not linea.startswith("{"):
            continue
        try:
            d = json.loads(linea)
        except ValueError:
            continue
        if d.get("t") == tipo:
            return d
    return None


def estado(ttl=0.12):
    """Una medida del estado de la pantalla (dict) o None si el núcleo no está.

    Se guarda 120 ms: varias llamadas seguidas (el Dock pregunta por cada monitor) cuestan una.
    """
    ahora = time.monotonic()
    if _CACHE["estado"] is not None and ahora - _CACHE["t"] < ttl:
        return _CACHE["estado"]
    d = _pedir("estado")
    if not isinstance(d, dict) or "monitores" not in d:
        d = _ultimo_json(_un_disparo(["--snapshot"], timeout=3.0), "instantanea")
    if isinstance(d, dict):
        _CACHE["t"] = ahora
        _CACHE["estado"] = d
    return d


def pantalla_completa():
    """True/False si la ventana de delante ocupa su monitor entero, o None si no hay núcleo.

    Usa la misma memoria que `taskbar.foreground_fullscreen()`: mientras el foco pasa un momento
    por algo de paso, la ventana que estaba a pantalla completa sigue contando.
    """
    d = _pedir("juicio", timeout=1.5)
    if isinstance(d, dict) and "pantalla_completa" in d:
        return bool(d["pantalla_completa"])
    d = estado(ttl=0)
    if not isinstance(d, dict):
        return None
    primera = d.get("primero")
    return bool(primera.get("pantalla_completa")) if primera else False


def juicio_hwnd(hwnd):
    """Juicio del núcleo sobre una ventana concreta: {'estado': 'ok|saltar|parar', 'completa': bool}."""
    d = _pedir(f"juicio-hwnd {int(hwnd)}", timeout=1.5)
    return d if isinstance(d, dict) and d.get("estado") else None


def grabar(segundos=20, hz=25, ruta=None):
    """Graba el estado a un `.jsonl` (una línea por muestra). Devuelve la ruta o None.

    Es la grabadora de solo lectura del método de trabajo: cruzada por la hora con
    `datos\\taskbar.log` dice qué pasaba justo en el instante del fallo.
    """
    exe = ruta_exe()
    if exe is None:
        return None
    if ruta is None:
        from .paths import DATA_DIR
        sello = time.strftime("%Y%m%d-%H%M%S")
        ruta = DATA_DIR / "registro" / f"nucleo-{sello}.jsonl"
    ruta = Path(ruta)
    ruta.parent.mkdir(parents=True, exist_ok=True)
    try:
        r = subprocess.run([str(exe), "--grabar", str(ruta), "--hz", str(int(hz)),
                            "--segundos", str(float(segundos))],
                           capture_output=True, timeout=float(segundos) + 15.0,
                           creationflags=_banderas(), check=False)
    except (OSError, subprocess.SubprocessError):
        return None
    if r.returncode != 0:
        return None
    try:
        return ruta if ruta.is_file() and ruta.stat().st_size > 0 else None
    except OSError:
        return None


def version():
    d = _pedir("ping", timeout=1.5)
    if isinstance(d, dict) and d.get("version"):
        return f"nega-nucleo {d['version']}"
    texto = _un_disparo(["--version"], timeout=3.0)
    return texto.strip() if texto else None


def cerrar():
    """Cierra el proceso vivo (se llama sola al salir de Python)."""
    with _CANDADO:
        _matar()


atexit.register(cerrar)


def _main():
    import argparse
    ap = argparse.ArgumentParser(prog="nega.nucleo", description="Núcleo de Nega en Rust (solo lectura)")
    ap.add_argument("--ver", action="store_true", help="imprime una medida del estado y sale")
    ap.add_argument("--grabar", type=float, metavar="SEGUNDOS", help="graba a datos\\registro y sale")
    ap.add_argument("--hz", type=int, default=25, help="muestras por segundo (1-60)")
    ap.add_argument("--salida", help="ruta del .jsonl al grabar")
    a = ap.parse_args()
    if ruta_exe() is None:
        print("El núcleo no está compilado: cargo build --release --manifest-path nucleo/Cargo.toml")
        return
    print(version() or "nega-nucleo")
    if a.grabar:
        p = grabar(segundos=a.grabar, hz=a.hz, ruta=a.salida)
        print(f"Grabación: {p}" if p else "No pude grabar.")
        return
    d = estado(ttl=0)
    if not d:
        print("No pude leer el estado.")
        return
    pr = d.get("primero") or {}
    print(f"Proceso:   pid {pid_proceso() if pid_proceso() else 'de un solo disparo'}")
    print(f"Monitores: {len(d.get('monitores') or [])}")
    print(f"Delante:   {pr.get('exe') or '-'} · {pr.get('titulo') or '-'}")
    print(f"Pantalla completa: {pantalla_completa()}")
    b = d.get("barra") or {}
    print(f"Barra Windows: visible={bool(b.get('visible'))} autocultar={bool(b.get('autocultar'))} "
          f"visibles={b.get('visibles')} secundarias={b.get('secundarias')}")
    print(f"Ventanas Nega: {len(d.get('nega') or [])}")
    p = d.get("proceso") or {}
    print(f"Coste del núcleo: {p.get('cpu_ms')} ms de CPU, {p.get('mem_mb')} MB")


if __name__ == "__main__":
    _main()

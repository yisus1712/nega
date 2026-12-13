"""Compara el juicio del núcleo en Rust con el de `nega/taskbar.py`, muestra a muestra.

Mira lo mismo a la vez y apunta cada desacuerdo con su contexto (ventana de delante, si la barra
se ve, estado de notificaciones de Windows). Cuando los dos juicios coinciden se puede usar el
núcleo; mientras no coincidan, manda `taskbar.py`, que es el que está probado en la calle.

Uso: .venv\\Scripts\\python.exe perf\\comparar_nucleo.py [segundos] [hz]
Deja el resultado en perf/comparar_nucleo.json.
"""
import ctypes
import json
import sys
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(RAIZ))

from nega import nucleo  # noqa: E402

SEGUNDOS = float(sys.argv[1]) if len(sys.argv) > 1 else 30.0
HZ = float(sys.argv[2]) if len(sys.argv) > 2 else 8.0
MAX_EJEMPLOS = 8


def pasada_ventanas():
    """Compara el juicio sobre TODAS las ventanas abiertas, no solo la de delante.

    Es lo que ejercita las reglas de verdad: maximizadas, ventanas sin título, de la barra,
    ocluidas por DWM, de un juego a pantalla completa. No toca el foco ni abre nada.
    """
    from nega import taskbar

    u32 = ctypes.windll.user32
    u32.GetForegroundWindow.restype = ctypes.c_void_p
    WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    hwnds = []

    def cb(h, _):
        hwnds.append(int(h or 0))
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    h_fg = int(u32.GetForegroundWindow() or 0)
    total = 0
    distintas = 0
    ejemplos = []
    sin_respuesta = 0
    for h in hwnds:
        r = nucleo.juicio_hwnd(h)
        if not r:
            sin_respuesta += 1
            continue
        hmon = u32.MonitorFromWindow(ctypes.c_void_p(h), 2)
        st, _is_max, is_full, exe = taskbar._inspect_window_candidate(
            h, hmon, taskbar._mon_rect(hmon), h_fg)
        total += 1
        # El núcleo nombra en español lo mismo que `taskbar` en inglés.
        estado_rust = {"saltar": "skip", "parar": "stop", "ok": "ok"}.get(r.get("estado"), r.get("estado"))
        if estado_rust != st or bool(r.get("completa")) != bool(is_full):
            distintas += 1
            if len(ejemplos) < 12:
                cls = ctypes.create_unicode_buffer(64)
                u32.GetClassNameW(ctypes.c_void_p(h), cls, 64)
                ejemplos.append({
                    "hwnd": h, "clase": cls.value, "exe": exe,
                    "rust": [estado_rust, bool(r.get("completa"))],
                    "taskbar": [st, bool(is_full)],
                })
    return {"ventanas": total, "distintas": distintas, "sin_respuesta": sin_respuesta,
            "ejemplos": ejemplos}


def main():
    if not nucleo.disponible():
        print("El núcleo no está compilado: cargo build --release --manifest-path nucleo/Cargo.toml")
        return 1
    from nega import taskbar

    u32 = ctypes.windll.user32
    u32.GetForegroundWindow.restype = ctypes.c_void_p

    total = 0
    fallos_juicio = []
    fallos_barra = []
    fallos_hwnd = 0
    iguales = 0
    sin_datos = 0
    t0 = time.time()
    while time.time() - t0 < SEGUNDOS:
        hwnd_antes = int(u32.GetForegroundWindow() or 0)
        rust = nucleo.pantalla_completa()
        py = bool(taskbar.foreground_fullscreen())
        e = nucleo.estado(ttl=0)
        py_barra = not taskbar.taskbar_hidden()
        hwnd_despues = int(u32.GetForegroundWindow() or 0)
        total += 1
        if rust is None or not e:
            sin_datos += 1
            continue
        ctx = {
            "hora": time.strftime("%H:%M:%S"),
            "rust": rust,
            "taskbar": py,
            "hwnd_antes": hwnd_antes,
            "hwnd_despues": hwnd_despues,
            "primero": ((e.get("primero") or {}).get("exe"),
                        (e.get("primero") or {}).get("clase"),
                        (e.get("primero") or {}).get("titulo")),
            "quns": e.get("quns"),
        }
        if rust == py:
            iguales += 1
        else:
            # La ventana de delante puede cambiar entre las dos preguntas: si el foco se movió,
            # no es un desacuerdo de criterio. Se repite la medida una vez más para confirmar.
            if hwnd_antes != hwnd_despues:
                rust2 = nucleo.pantalla_completa()
                py2 = bool(taskbar.foreground_fullscreen())
                if rust2 == py2:
                    iguales += 1
                    continue
            fallos_juicio.append(ctx)

        if bool(((e.get("barra") or {}).get("visibles"))) != py_barra:
            fallos_barra.append({"hora": ctx["hora"], "rust_visibles": (e.get("barra") or {}).get("visibles"),
                                 "taskbar_hidden": not py_barra})

        if (e.get("primero") or {}).get("hwnd") not in (None, hwnd_antes, hwnd_despues):
            fallos_hwnd += 1

        resto = (t0 + total / HZ) - time.time()
        if resto > 0:
            time.sleep(resto)

    ventanas = pasada_ventanas()
    salida = {
        "cuando": time.strftime("%Y-%m-%d %H:%M:%S"),
        "segundos": round(time.time() - t0, 1),
        "hz": HZ,
        "muestras": total,
        "juicio_igual": iguales,
        "juicio_distinto": len(fallos_juicio),
        "barra_distinta": len(fallos_barra),
        "hwnd_distinto": fallos_hwnd,
        "sin_datos": sin_datos,
        "ejemplos_juicio": fallos_juicio[:MAX_EJEMPLOS],
        "ejemplos_barra": fallos_barra[:MAX_EJEMPLOS],
        "ventanas": ventanas,
    }
    (RAIZ / "perf" / "comparar_nucleo.json").write_text(
        json.dumps(salida, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(salida, indent=2, ensure_ascii=False))
    print()
    if (salida["juicio_distinto"] == 0 and salida["barra_distinta"] == 0
            and ventanas["distintas"] == 0):
        print(f"Sin diferencias en {total} muestras y {ventanas['ventanas']} ventanas.")
    else:
        print(f"Diferencias: juicio {salida['juicio_distinto']}, barra {salida['barra_distinta']} "
              f"de {total} muestras; ventanas {ventanas['distintas']} de {ventanas['ventanas']}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

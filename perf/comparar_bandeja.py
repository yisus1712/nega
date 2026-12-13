"""Compara el retrato del receptor de Python con el del receptor de Rust, icono por icono.

Usa el camino real del Dock: cambia el interruptor «Receptor de iconos en Rust», espera a que el
receptor nuevo publique y lee lo mismo que lee la barra (`/api/local/trayapps` y
`/api/local/trayicon`). Así compara lo que se ve, no lo que dicen los dos procesos.

Uso: .venv\\Scripts\\python.exe perf\\comparar_bandeja.py
Deja el resultado en perf/comparar_bandeja.json.
"""
import ctypes
import hashlib
import json
import sys
import time
import urllib.request
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
BASE = "http://127.0.0.1:8765"


def _json(ruta, datos=None):
    cuerpo = json.dumps(datos).encode() if datos is not None else None
    req = urllib.request.Request(BASE + ruta, data=cuerpo, method="POST" if cuerpo else "GET",
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=25) as r:
        return json.loads(r.read().decode() or "null")


def _bytes(ruta):
    with urllib.request.urlopen(BASE + ruta, timeout=15) as r:
        return r.read()


def difundir():
    """TaskbarCreated: las apps vuelven a registrar su icono en la ventana que esté delante."""
    u32 = ctypes.windll.user32
    u32.SendNotifyMessageW.argtypes = (ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p)
    msg = u32.RegisterWindowMessageW("TaskbarCreated")
    u32.SendNotifyMessageW(ctypes.c_void_p(0xFFFF), msg, None, None)


def huella_png(datos):
    """Tamaño y píxeles del icono. Se compara el dibujo, no el archivo: cada receptor comprime
    el PNG a su manera y eso no es una diferencia para el usuario."""
    import io
    from PIL import Image
    img = Image.open(io.BytesIO(datos))
    img.load()
    rgba = img.convert("RGBA")
    return {"w": rgba.size[0], "h": rgba.size[1],
            "hash": hashlib.sha256(rgba.tobytes()).hexdigest()[:16],
            "alfa_max": rgba.getextrema()[3][1]}


def retrato(etiqueta):
    """Lo que ve el Dock: cada elemento con su icono vivo, su nombre y el icono en PNG."""
    apps = _json("/api/local/trayapps?all=1")
    salida = {}
    for it in apps:
        iid = str(it.get("id") or "")
        if not iid:
            continue
        clave = (it.get("tap") or {}).get("hwnd"), (it.get("tap") or {}).get("uid")
        fila = {
            "id": iid,
            "bn": it.get("bn") or "",
            "name": it.get("name") or "",
            "tip": it.get("tip") or "",
            "vivo": bool(it.get("hasLiveIcon")),
            "iconRev": it.get("iconRev"),
            "tap": it.get("tap") or {},
            "clave": clave,
        }
        if fila["vivo"]:
            try:
                png = _bytes("/api/local/trayicon?id=" + urllib.parse.quote(iid))
                fila["png"] = len(png)
                try:
                    fila.update(huella_png(png))
                except Exception as exc:
                    fila["hash"] = ""
                    fila["error"] = str(exc)
            except Exception:
                fila["png"] = 0
                fila["hash"] = ""
        salida[iid] = fila
    return {"etiqueta": etiqueta, "cuando": time.strftime("%H:%M:%S"), "items": salida}


def main():
    import urllib.parse  # noqa: F401  (se usa dentro de retrato)
    globals()["urllib"] = urllib
    try:
        estado = _json("/api/local/state")
    except Exception as exc:
        print("Nega no responde:", exc)
        return 1
    if "bandejaRust" not in estado:
        print("El servidor en marcha no conoce el interruptor: hay que reiniciar Nega.")
        return 1
    original = bool(estado.get("bandejaRust"))
    print(f"Interruptor ahora: {'Rust' if original else 'Python'}")

    print("1/3  Retrato con el receptor de Python…")
    _json("/api/local/action", {"a": "set", "key": "bandeja_rust", "value": False})
    time.sleep(3.0)
    difundir()
    time.sleep(3.5)
    a = retrato("python")

    print("2/3  Cambio al receptor de Rust…")
    _json("/api/local/action", {"a": "set", "key": "bandeja_rust", "value": True})
    time.sleep(7.0)   # el receptor nuevo espera a que la ventana del otro desaparezca
    difundir()
    time.sleep(3.5)
    b = retrato("rust")

    print("3/3  Comparando icono por icono…")

    def por_programa(ret):
        """Agrupa por ejecutable: el id interno de Windows cambia entre capturas."""
        out = {}
        for v in ret["items"].values():
            if not v["vivo"]:
                continue
            base = (v["bn"] or v["name"] or v["id"]).lower()
            n = 1
            clave = base
            while clave in out:
                n += 1
                clave = f"{base}#{n}"
            out[clave] = v
        return out

    vivos_a = por_programa(a)
    vivos_b = por_programa(b)
    filas = []
    solo_a = sorted(set(vivos_a) - set(vivos_b))
    solo_b = sorted(set(vivos_b) - set(vivos_a))
    iguales = 0
    distintos = []
    for k in sorted(set(vivos_a) & set(vivos_b)):
        va, vb = vivos_a[k], vivos_b[k]
        ok_icono = bool(va.get("hash")) and va.get("hash") == vb.get("hash") \
            and (va.get("w"), va.get("h")) == (vb.get("w"), vb.get("h"))
        ok_tip = (va["tip"] or "").strip() == (vb["tip"] or "").strip()
        if ok_icono and ok_tip:
            iguales += 1
        else:
            distintos.append({"bn": va["bn"], "tip_python": va["tip"], "tip_rust": vb["tip"],
                              "icono_igual": ok_icono, "tip_igual": ok_tip,
                              "python": [va.get("w"), va.get("h"), va.get("png"), va.get("alfa_max")],
                              "rust": [vb.get("w"), vb.get("h"), vb.get("png"), vb.get("alfa_max")],
                              "error_rust": vb.get("error")})
        filas.append({"bn": va["bn"], "tip": va["tip"], "icono_igual": ok_icono,
                      "tip_igual": ok_tip, "lado_python": va.get("w"), "lado_rust": vb.get("w"),
                      "png_python": va.get("png"), "png_rust": vb.get("png")})

    salida = {
        "cuando": time.strftime("%Y-%m-%d %H:%M:%S"),
        "interruptor_antes": original,
        "python": {"total": len(a["items"]), "con_icono_vivo": len(vivos_a), "hora": a["cuando"]},
        "rust": {"total": len(b["items"]), "con_icono_vivo": len(vivos_b), "hora": b["cuando"]},
        "iguales": iguales,
        "distintos": distintos,
        "solo_en_python": [{"id": k, "bn": vivos_a[k]["bn"], "tip": vivos_a[k]["tip"]} for k in solo_a],
        "solo_en_rust": [{"id": k, "bn": vivos_b[k]["bn"], "tip": vivos_b[k]["tip"]} for k in solo_b],
        "filas": filas,
    }
    limpio = (not distintos and not solo_a and not solo_b and len(vivos_a) > 0
              and len(vivos_b) > 0)
    if not limpio:
        _json("/api/local/action", {"a": "set", "key": "bandeja_rust", "value": original})
        salida["interruptor_final"] = original
    else:
        salida["interruptor_final"] = True
    (RAIZ / "perf" / "comparar_bandeja.json").write_text(
        json.dumps(salida, indent=2, ensure_ascii=False), encoding="utf-8")

    print(json.dumps({k: salida[k] for k in ("python", "rust", "iguales", "solo_en_python",
                                             "solo_en_rust", "interruptor_final")}, indent=2,
                     ensure_ascii=False))
    if distintos:
        print(f"Iconos distintos: {len(distintos)}")
        for d in distintos[:10]:
            print(f"   {d['bn']:<18} icono_igual={d['icono_igual']} tip [{d['tip_python']!r}] vs [{d['tip_rust']!r}]")
    print("Comparación limpia." if limpio else "Hay diferencias: el interruptor se quedó como estaba.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

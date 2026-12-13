"""Prueba de punta a punta del receptor de bandeja en Rust (`nega-nucleo --bandeja`).

1. Arranca el receptor.
2. Pide los iconos que tenga.
3. Difunde `TaskbarCreated`: es lo que hace Windows al reiniciar Explorer y lo que hace que cada
   app vuelva a registrar su icono. Sin esto, un receptor recién abierto no ve nada, porque los
   iconos se registran al arrancar cada app, no todo el rato.
4. Pide otra vez los iconos, pide los píxeles de uno y comprueba que son una imagen de verdad.
5. Cierra y repite: si la segunda vuelta también ve iconos, el reenvío a Explorer no se rompió.

Uso: .venv\\Scripts\\python.exe perf\\prueba_bandeja.py
"""
import base64
import ctypes
import io
import json
import subprocess
import sys
import time
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
EXE = RAIZ / "nucleo" / "target" / "release" / "nega-nucleo.exe"


class Receptor:
    def __init__(self):
        self.p = subprocess.Popen([str(EXE), "--bandeja"], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True, encoding="utf-8", bufsize=1,
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def pedir(self, cmd):
        self.p.stdin.write(cmd + "\n")
        self.p.stdin.flush()
        linea = self.p.stdout.readline()
        return json.loads(linea) if linea.strip().startswith("{") else None

    def cerrar(self):
        try:
            self.pedir("cerrar")
        except Exception:
            pass
        try:
            self.p.wait(timeout=3)
        except Exception:
            self.p.kill()


def difundir_taskbar_created():
    """SendNotifyMessage(HWND_BROADCAST, RegisterWindowMessage("TaskbarCreated"), 0, 0).

    Es lo que hace Windows al reiniciar Explorer: cada app vuelve a registrar su icono. Se usa
    después de cerrar el receptor para que el receptor de Python de Nega reciba los iconos otra vez.
    """
    u32 = ctypes.windll.user32
    u32.SendNotifyMessageW.argtypes = (ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p)
    u32.SendNotifyMessageW.restype = ctypes.c_int
    msg = u32.RegisterWindowMessageW("TaskbarCreated")
    u32.SendNotifyMessageW(ctypes.c_void_p(0xFFFF), msg, None, None)
    return msg


def vuelta(n):
    r = Receptor()
    time.sleep(0.3)
    antes = r.pedir("ping") or {}
    msg = difundir_taskbar_created()
    r.pedir("anunciar")
    time.sleep(1.8)
    lista = r.pedir("iconos") or {}
    despues = r.pedir("ping") or {}
    items = lista.get("items") or []
    detalle = []
    for it in items[:40]:
        detalle.append({"tips": it.get("tip"), "clave": it.get("clave"), "oculto": it.get("oculto")})
    pixels = None
    if items:
        ic = r.pedir(f"icono {items[0]['clave']}") or {}
        if ic.get("bgra"):
            from PIL import Image
            w, h = ic["ancho"], ic["alto"]
            img = Image.frombytes("RGBA", (w, h), base64.b64decode(ic["bgra"]), "raw", "BGRA")
            ext = img.getextrema()[3]
            buf = io.BytesIO()
            img.save(buf, "PNG")
            pixels = {"ancho": w, "alto": h, "alfa_min": ext[0], "alfa_max": ext[1],
                      "png_bytes": len(buf.getvalue())}
    r.cerrar()
    # Dar el sitio otra vez al receptor de Nega y pedir los iconos: sin esto el Dock se queda sin
    # los iconos que se registraron mientras este proceso estaba delante.
    time.sleep(0.4)
    difundir_taskbar_created()
    return {"vuelta": n, "ventana": antes.get("ventana"), "msg_taskbar_created": msg,
            "copydata": despues.get("copydata"), "reenvios": despues.get("reenvios"),
            "iconos": len(items), "detalle": detalle, "pixeles": pixels}


def main():
    if not EXE.is_file():
        print("Falta el exe: cargo build --release --manifest-path nucleo/Cargo.toml")
        return 1
    salida = [vuelta(1), vuelta(2)]
    (RAIZ / "perf" / "prueba_bandeja.json").write_text(
        json.dumps(salida, indent=2, ensure_ascii=False), encoding="utf-8")
    for v in salida:
        print(f"Vuelta {v['vuelta']}: ventana={v['ventana']} copydata={v['copydata']} "
              f"reenvios={v['reenvios']} iconos={v['iconos']} pixeles={v['pixeles']}")
        for d in v["detalle"][:8]:
            print(f"   {d['tips'][:40]!r} {d['clave']} oculto={d['oculto']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

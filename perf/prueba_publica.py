"""Prueba del publicador del receptor en Rust, sin Nega: servidor de pruebas + retrato recibido.

Arranca un servidor HTTP que hace de ruta `/api/local/traytap`, lanza `nega-nucleo --bandeja`
apuntando a él y comprueba lo que manda: cabecera del secreto, lista de iconos, tooltips y que
cada icono es un PNG que se puede abrir.

Uso: .venv\\Scripts\\python.exe perf\\prueba_publica.py
"""
import base64
import json
import os
import socket
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
EXE = RAIZ / "nucleo" / "target" / "release" / "nega-nucleo.exe"
TOKEN = "prueba1234"
RECIBIDO = {"veces": 0, "ultimo": None, "token_ok": 0, "errores": []}


class Ruta(BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path != "/api/local/traytap":
            self.send_error(404)
            return
        largo = int(self.headers.get("Content-Length") or 0)
        cuerpo = self.rfile.read(largo)
        if self.headers.get("X-Nega-Tap") == TOKEN:
            RECIBIDO["token_ok"] += 1
        try:
            RECIBIDO["ultimo"] = json.loads(cuerpo)
            RECIBIDO["veces"] += 1
        except ValueError as exc:
            RECIBIDO["errores"].append(str(exc))
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"ok":true,"n":1}')

    def log_message(self, *a):
        pass


def puerto_libre():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def main():
    if not EXE.is_file():
        print("Falta el exe: cargo build --release --manifest-path nucleo/Cargo.toml")
        return 1
    puerto = puerto_libre()
    servidor = ThreadingHTTPServer(("127.0.0.1", puerto), Ruta)
    threading.Thread(target=servidor.serve_forever, daemon=True).start()

    env = dict(os.environ, NEGA_TAP_TOKEN=TOKEN)
    tap = subprocess.Popen([str(EXE), "--bandeja", "--port", str(puerto)], stdin=subprocess.PIPE,
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, text=True,
                           encoding="utf-8", bufsize=1,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))

    def pedir(cmd):
        tap.stdin.write(cmd + "\n")
        tap.stdin.flush()
        return json.loads(tap.stdout.readline() or "{}")

    time.sleep(0.4)
    pedir("anunciar")
    limite = time.time() + 6
    while time.time() < limite and not RECIBIDO["ultimo"]:
        time.sleep(0.2)
    pedir("cerrar")
    try:
        tap.wait(timeout=3)
    except Exception:
        tap.kill()
    servidor.shutdown()

    info = {"puerto": puerto, "veces": RECIBIDO["veces"], "token_ok": RECIBIDO["token_ok"],
            "errores": RECIBIDO["errores"]}
    ultimo = RECIBIDO["ultimo"] or {}
    items = ultimo.get("items") or []
    info["rev"] = ultimo.get("rev")
    info["tap"] = ultimo.get("tap")
    info["iconos"] = len(items)
    iconos = []
    for it in items:
        png = base64.b64decode(it.get("png") or "")
        abrible = False
        lado = 0
        try:
            from PIL import Image
            import io
            img = Image.open(io.BytesIO(png))
            img.load()
            lado = img.size[0]
            abrible = img.size[0] > 0
        except Exception as exc:
            info["errores"].append(f"png {it.get('key')}: {exc}")
        iconos.append({"key": it.get("key"), "tip": it.get("tip"), "bn": (it.get("exe") or "").split("\\")[-1],
                       "irev": it.get("irev"), "png_bytes": len(png), "lado": lado, "abrible": abrible,
                       "hidden": it.get("hidden")})
    info["detalle"] = iconos
    (RAIZ / "perf" / "prueba_publica.json").write_text(json.dumps(info, indent=2, ensure_ascii=False),
                                                      encoding="utf-8")
    print(json.dumps({k: v for k, v in info.items() if k != "detalle"}, indent=2, ensure_ascii=False))
    for d in iconos[:12]:
        print(f"   {d['bn']:<18} {str(d['tip'])[:34]:<34} png={d['png_bytes']:>5}B lado={d['lado']} "
              f"ok={d['abrible']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

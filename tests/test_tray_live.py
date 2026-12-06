"""Pruebas en vivo del receptor de iconos de bandeja (nega.traytap) en este PC.

Desactivadas por defecto: crean la ventana receptora de verdad, silencian el sonido un
momento y lo recuperan. Ejecutar con:

    set NEGA_TRAY_LIVE=1
    python -m unittest tests.test_tray_live -v

Requisitos: EarTrumpet abierto (para la prueba de silencio).
"""
import base64
import ctypes
import json
import os
import socket
import subprocess
import sys
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ENABLED = os.environ.get("NEGA_TRAY_LIVE") == "1"
u32 = ctypes.windll.user32 if os.name == "nt" else None


class _Sink(BaseHTTPRequestHandler):
    """Hace de servidor de NEGA: recibe las instantáneas del receptor."""
    token = ""
    snaps = []

    def do_POST(self):
        ok = self.headers.get("X-Nega-Tap") == _Sink.token
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if ok:
            _Sink.snaps.append((time.time(), json.loads(body)))
        self.send_response(200 if ok else 403)
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *a):
        pass


def _free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


@unittest.skipUnless(ENABLED, "define NEGA_TRAY_LIVE=1 para probar el receptor en vivo")
class TrayLiveTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        sys.path.insert(0, str(ROOT))
        from nega import taskbar
        cls.taskbar = taskbar
        cls.port = _free_port()
        _Sink.token = "prueba-" + os.urandom(6).hex()
        _Sink.snaps = []
        cls.http = HTTPServer(("127.0.0.1", cls.port), _Sink)
        threading.Thread(target=cls.http.serve_forever, daemon=True).start()
        env = dict(os.environ, NEGA_TAP_TOKEN=_Sink.token)
        cls.proc = subprocess.Popen([sys.executable, "-m", "nega.traytap", "--port", str(cls.port), "--parent", str(os.getpid())],
                                    cwd=str(ROOT), env=env, creationflags=0x08000000)
        cls._wait(lambda s: len(s["items"]) >= 3, 15)

    @classmethod
    def tearDownClass(cls):
        if cls.proc.poll() is None:
            cls.proc.kill()
        cls.http.shutdown()

    @staticmethod
    def _last():
        return _Sink.snaps[-1][1] if _Sink.snaps else {"items": [], "rev": -1}

    @classmethod
    def _wait(cls, cond, secs):
        end = time.time() + secs
        while time.time() < end:
            if _Sink.snaps and cond(cls._last()):
                return cls._last()
            time.sleep(0.2)
        return None

    @staticmethod
    def _ear(snap):
        return next((i for i in snap["items"] if i["exe"].lower().endswith("eartrumpet.exe")), None)

    @staticmethod
    def _mute_key():
        u32.keybd_event(0xAD, 0, 0, 0)
        u32.keybd_event(0xAD, 0, 2, 0)

    def test_1_receiver_is_first_and_explorer_is_found(self):
        u32.FindWindowW.restype = ctypes.c_void_p
        first = u32.FindWindowW("Shell_TrayWnd", None)
        self.assertNotEqual(first, self.taskbar.explorer_tray_wnd(), "el receptor debe estar delante")
        self.assertTrue(self.taskbar.explorer_tray_wnd())

    def test_2_eartrumpet_mute_and_unmute_icon_and_tooltip(self):
        snap = self._wait(lambda s: self._ear(s) and self._ear(s)["png"], 20)
        if not snap:
            self.skipTest("EarTrumpet no está abierto o no ha enviado su icono")
        before = self._ear(snap)
        self.assertNotIn("Silenciado", before["tip"], "empezar con sonido")
        self._mute_key()
        try:
            muted = self._wait(lambda s: "Silenciado" in (self._ear(s) or {}).get("tip", ""), 10)
            self.assertIsNotNone(muted, "el texto debe decir Silenciado")
            self.assertNotEqual(self._ear(muted)["png"], before["png"], "el icono debe cambiar al silenciar")
        finally:
            self._mute_key()
        back = self._wait(lambda s: "Silenciado" not in (self._ear(s) or {}).get("tip", "x"), 10)
        self.assertIsNotNone(back, "el texto debe volver al recuperar el sonido")
        self.assertEqual(base64.b64decode(self._ear(back)["png"]), base64.b64decode(before["png"]),
                         "el icono debe volver a ser el de antes")

    def test_3_unexpected_exit_gives_tray_back_to_windows(self):
        self.proc.kill()
        self.proc.wait(10)
        time.sleep(0.5)
        u32.FindWindowW.restype = ctypes.c_void_p
        self.assertEqual(u32.FindWindowW("Shell_TrayWnd", None), self.taskbar.explorer_tray_wnd(),
                         "sin receptor, las apps vuelven a hablar directamente con Explorer")


if __name__ == "__main__":
    unittest.main()

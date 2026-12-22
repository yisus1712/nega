"""Play, pausa y volumen de la app que suena, con un reproductor de mentira."""
import asyncio
import time
import types
import unittest
from unittest.mock import patch

from nega import media


class Sesion:
    def __init__(self, app, estado, tarda=0.0, responde=True, obedece=True):
        self.source_app_user_model_id = app
        self.estado, self.tarda, self.responde, self.obedece = estado, tarda, responde, obedece
        self.ordenes, self._cambio = [], None

    def get_playback_info(self):
        if self._cambio and time.time() >= self._cambio[0]:
            self.estado, self._cambio = self._cambio[1], None
        return types.SimpleNamespace(playback_status=self.estado)

    async def _orden(self, nombre, estado):
        self.ordenes.append(nombre)
        if self.obedece:
            self._cambio = (time.time() + self.tarda, estado)
        return self.responde

    async def try_play_async(self):
        return await self._orden("play", 4)

    async def try_pause_async(self):
        return await self._orden("pause", 5)


class Gestor:
    def __init__(self, sesiones, delante=0):
        self.sesiones, self.delante = sesiones, delante

    def get_current_session(self):
        return self.sesiones[self.delante]

    def get_sessions(self):
        return self.sesiones


class PlayPausa(unittest.TestCase):
    def con(self, gestor, *ordenes):
        teclas = []
        with patch.object(media, "HAVE_WINRT", True), patch.object(media, "_mgr", gestor), \
             patch.dict(media._ultima, {"src": ""}), patch.object(media.winput, "combo", teclas.append):
            async def todo():
                for o in ordenes:
                    await media.command(*o[:1], app=o[1] if len(o) > 1 else "")
            asyncio.run(todo())
        return teclas

    def test_pide_el_estado_exacto_y_repetirlo_no_lo_deshace(self):
        s = Sesion("Spotify.exe", 4)
        self.assertEqual(self.con(Gestor([s]), ("pause",), ("pause",)), [])
        self.assertEqual((s.ordenes, s.estado), (["pause"], 5))

    def test_si_obedece_tarde_y_contesta_no_la_tecla_no_lo_deshace(self):
        s = Sesion("Spotify.exe", 4, tarda=0.2, responde=False)
        self.assertEqual(self.con(Gestor([s]), ("toggle",)), [])
        self.assertEqual(s.estado, 5)

    def test_si_no_obedece_se_usa_la_tecla(self):
        s = Sesion("Spotify.exe", 5, responde=False, obedece=False)
        self.assertEqual(self.con(Gestor([s]), ("play",)), ["playpause"])

    def test_en_pausa_sigue_mandando_la_que_sonaba(self):
        otra, s = Sesion("chrome.exe", 5), Sesion("Spotify.exe", 4)
        self.con(Gestor([otra, s]), ("pause",), ("toggle",))
        self.assertEqual((s.ordenes, otra.ordenes), (["pause", "play"], []))

    def test_va_a_la_app_que_ensena_la_isla(self):
        otra, s = Sesion("chrome.exe", 4), Sesion("Spotify.exe", 5)
        self.con(Gestor([otra, s]), ("play", "Spotify"))
        self.assertEqual((s.ordenes, otra.ordenes), (["play"], []))


if __name__ == "__main__":
    unittest.main()

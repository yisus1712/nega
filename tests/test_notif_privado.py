"""Los avisos que llegan jugando a pantalla completa no se pierden: salen en la lista al terminar."""
import asyncio
import datetime
import unittest
from types import SimpleNamespace as NS
from unittest import mock

from nega import notif


def _aviso(nid, app, *textos):
    enlace = NS(get_text_elements=lambda: [NS(text=t) for t in textos])
    return NS(id=nid, app_info=NS(display_info=NS(display_name=app), app_user_model_id=app),
              notification=NS(visual=NS(get_binding=lambda _: enlace)),
              creation_time=datetime.datetime.now(datetime.timezone.utc))


class AvisosEnPrivado(unittest.TestCase):
    def _lee(self, w, privado):
        with mock.patch.object(notif, "HAVE", True), mock.patch.object(notif, "_is_private_mode", lambda: privado), \
                mock.patch.object(notif, "NotificationKinds", NS(TOAST=1), create=True), \
                mock.patch.object(notif, "_logo", mock.AsyncMock(return_value=None)):
            asyncio.run(w.poll())

    def test_no_se_pierden(self):
        saltan = []

        async def salta(it):
            saltan.append(it["title"])
        lista = [_aviso(1, "WhatsApp", "Laura", "hola")]

        async def dame(_):
            return lista
        w = notif.Watcher(salta)
        w.listener = NS(get_notifications_async=dame)
        self._lee(w, True)
        self.assertEqual(w.items, [])
        self._lee(w, False)
        self.assertEqual([i["title"] for i in w.items], ["Laura"])
        lista.append(_aviso(2, "Discord", "Alex", "ven"))
        self._lee(w, True)
        self._lee(w, False)
        self.assertEqual([i["title"] for i in w.items], ["Alex", "Laura"])
        self.assertEqual(saltan, [])
        lista.append(_aviso(3, "Discord", "Marta", "ya"))
        self._lee(w, False)
        self.assertEqual(saltan, ["Marta"])


if __name__ == "__main__":
    unittest.main()

"""Lógica pura del receptor de bandeja (no crea ventanas ni intercepta nada)."""
import unittest

from nega import traytap as tt


class TrayModelTests(unittest.TestCase):
    def setUp(self):
        self.m = tt.TrayModel()

    def _add(self, png=b"a", tip="EarTrumpet", uid=1, hwnd=100, flags=None, guid="0" * 32):
        f = flags if flags is not None else (tt.NIF_ICON | tt.NIF_TIP | tt.NIF_MESSAGE)
        return self.m.apply(tt.NIM_ADD, hwnd, uid, f, 0x8001, tip, 0, 0, 0, guid, png, 16)

    def test_add_then_icon_change_bumps_irev(self):
        self.assertTrue(self._add(b"a"))
        k = tt.TrayModel.key(100, 1, "0" * 32, 0)
        self.assertEqual(self.m.items[k]["irev"], 1)
        # silenciar en EarTrumpet = NIM_MODIFY con otro icono
        self.assertTrue(self.m.apply(tt.NIM_MODIFY, 100, 1, tt.NIF_ICON, 0, "", 0, 0, 0, "0" * 32, b"b", 16))
        self.assertEqual(self.m.items[k]["irev"], 2)
        self.assertEqual(self.m.items[k]["png"], b"b")

    def test_same_icon_is_not_a_change(self):
        self._add(b"a")
        rev = self.m.rev
        self.assertFalse(self.m.apply(tt.NIM_MODIFY, 100, 1, tt.NIF_ICON, 0, "", 0, 0, 0, "0" * 32, b"a", 16))
        self.assertEqual(self.m.rev, rev)

    def test_tooltip_change(self):
        self._add()
        self.assertTrue(self.m.apply(tt.NIM_MODIFY, 100, 1, tt.NIF_TIP, 0, "Volumen 40%", 0, 0, 0, "0" * 32))
        self.assertEqual(next(iter(self.m.items.values()))["tip"], "Volumen 40%")

    def test_hidden_state(self):
        self._add()
        self.assertTrue(self.m.apply(tt.NIM_MODIFY, 100, 1, tt.NIF_STATE, 0, "", tt.NIS_HIDDEN, tt.NIS_HIDDEN, 0, "0" * 32))
        self.assertTrue(next(iter(self.m.items.values()))["hidden"])

    def test_delete(self):
        self._add()
        self.assertTrue(self.m.apply(tt.NIM_DELETE, 100, 1, 0, 0, "", 0, 0, 0, "0" * 32))
        self.assertEqual(self.m.items, {})
        self.assertFalse(self.m.apply(tt.NIM_DELETE, 100, 1, 0, 0, "", 0, 0, 0, "0" * 32))

    def test_guid_key_survives_window_change(self):
        g = "1234" + "0" * 28
        self._add(flags=tt.NIF_ICON | tt.NIF_GUID, guid=g)
        # la app se reinicia con otra ventana pero el mismo GUID: mismo elemento
        self.m.apply(tt.NIM_MODIFY, 999, 7, tt.NIF_ICON | tt.NIF_GUID, 0, "", 0, 0, 0, g, b"z", 16)
        self.assertEqual(len(self.m.items), 1)
        self.assertEqual(self.m.items["g:" + g]["hwnd"], 999)

    def test_setversion_recorded(self):
        self._add()
        self.m.apply(tt.NIM_SETVERSION, 100, 1, 0, 0, "", 0, 0, 4, "0" * 32)
        self.assertEqual(next(iter(self.m.items.values()))["version"], 4)

    def test_modify_unknown_without_icon_ignored(self):
        self.assertFalse(self.m.apply(tt.NIM_MODIFY, 5, 5, tt.NIF_STATE, 0, "", 0, 0, 0, "0" * 32))
        self.assertEqual(self.m.items, {})


if __name__ == "__main__":
    unittest.main()

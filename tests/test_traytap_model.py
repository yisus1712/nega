"""Lógica pura del receptor de bandeja (no crea ventanas ni intercepta nada)."""
import unittest

from nega import traytap as tt


_icons_tmp = None


def setUpModule():
    """Los iconos de mentira no deben pisar los que Nega guarda de verdad en datos/."""
    global _icons_tmp
    import tempfile
    from pathlib import Path
    from nega import tray_native
    _icons_tmp = (tempfile.TemporaryDirectory(), tray_native._LAST_ICON_DIR)
    tray_native._LAST_ICON_DIR = Path(_icons_tmp[0].name)


def tearDownModule():
    from nega import tray_native
    tray_native._LAST_ICON_DIR = _icons_tmp[1]
    _icons_tmp[0].cleanup()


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

    def test_guid_message_without_window_keeps_window(self):
        # WhatsApp: NIM_ADD con ventana y GUID, después NIM_MODIFY solo por GUID con hWnd 0
        g = "ab" * 16
        self._add(hwnd=555, flags=tt.NIF_ICON | tt.NIF_GUID | tt.NIF_MESSAGE, guid=g)
        self.m.apply(tt.NIM_MODIFY, 0, 0, tt.NIF_GUID | tt.NIF_STATE, 0, "", 0, 1, 0, g)
        self.assertEqual(self.m.items["g:" + g]["hwnd"], 555)

    def test_prune_removes_icons_of_dead_windows(self):
        # app cerrada de golpe o Explorer reiniciado: su ventana ya no existe y no hubo NIM_DELETE
        self._add(hwnd=100, uid=1)
        self._add(hwnd=200, uid=2)
        rev = self.m.rev
        self.assertTrue(self.m.prune(lambda h: h == 200))
        self.assertEqual([it["hwnd"] for it in self.m.items.values()], [200])
        self.assertGreater(self.m.rev, rev)
        self.assertFalse(self.m.prune(lambda h: True))

    def test_setversion_recorded(self):
        self._add()
        self.m.apply(tt.NIM_SETVERSION, 100, 1, 0, 0, "", 0, 0, 4, "0" * 32)
        self.assertEqual(next(iter(self.m.items.values()))["version"], 4)

    def test_modify_unknown_without_icon_ignored(self):
        self.assertFalse(self.m.apply(tt.NIM_MODIFY, 5, 5, tt.NIF_STATE, 0, "", 0, 0, 0, "0" * 32))
        self.assertEqual(self.m.items, {})


def _png(color=(255, 0, 0, 255)):
    import io
    from PIL import Image
    b = io.BytesIO()
    Image.new("RGBA", (16, 16), color).save(b, "PNG")
    return b.getvalue()


class TapMatchTests(unittest.TestCase):
    """Emparejado de los iconos del receptor con lo que enumeran UIA y el registro."""

    def setUp(self):
        import base64
        from nega import tray_native as tn
        self.tn = tn
        self.b64 = lambda c: base64.b64encode(_png(c)).decode()

    def tearDown(self):
        with self.tn._TAP_LOCK:
            self.tn._TAP.update(t=0.0, rev=-1, items=[])

    def _snap(self, items, rev=1):
        return self.tn.set_tap_snapshot({"rev": rev, "items": items})

    def test_eartrumpet_gets_real_icon_and_live_tip(self):
        self._snap([{"key": "w:1:0", "hwnd": 1, "uid": 0, "cb": 0x401, "version": 4, "pid": 9,
                     "exe": r"C:\Program Files\EarTrumpet\EarTrumpet.exe", "tip": "EarTrumpet: 12% - Altavoces",
                     "irev": 3, "png": self.b64((0, 0, 255, 255))}])
        out = self.tn._apply_tap([{"id": "tb_x", "name": "EarTrumpet", "bn": "eartrumpet.exe"}])
        self.assertTrue(out[0]["hasLiveIcon"])
        self.assertEqual(out[0]["iconRev"], 3)
        self.assertEqual(out[0]["tip"], "EarTrumpet: 12% - Altavoces")
        self.assertEqual(self.tn.get_tray_icon_png("tb_x")[:8], self.tn.PNG_SIG)
        self.assertEqual(out[0]["tap"]["cb"], 0x401)

    def test_no_tap_means_program_icon_not_crop(self):
        out = self.tn._apply_tap([{"id": "uia_1", "name": "WhatsApp", "bn": "whatsapp.root.exe"}])
        self.assertFalse(out[0]["hasLiveIcon"])
        self.assertIsNone(self.tn.get_tray_icon_png("uia_1"))

    def test_two_icons_same_exe_matched_by_tooltip(self):
        self._snap([
            {"key": "a", "hwnd": 1, "uid": 1, "cb": 1, "exe": r"C:\x\batteryhub.exe", "tip": "Ratón 80%", "irev": 1, "png": self.b64((1, 1, 1, 255))},
            {"key": "b", "hwnd": 1, "uid": 2, "cb": 1, "exe": r"C:\x\batteryhub.exe", "tip": "Teclado 40%", "irev": 1, "png": self.b64((2, 2, 2, 255))},
        ])
        self.assertEqual(self.tn.tap_match("batteryhub.exe", "Teclado 40%")["uid"], 2)

    def test_unknown_exe_matched_by_tooltip_only(self):
        self._snap([{"key": "g:1", "hwnd": 5, "uid": 0, "cb": 1, "exe": "", "tip": "Seguridad de Windows", "irev": 1, "png": self.b64((3, 3, 3, 255))}])
        self.assertIsNotNone(self.tn.tap_match("uia:seguridad", "Seguridad de Windows - sin acciones"))
        self.assertIsNone(self.tn.tap_match("uia:otra", "Otra cosa"))

    def test_stale_snapshot_is_ignored(self):
        self._snap([{"key": "a", "hwnd": 1, "uid": 1, "cb": 1, "exe": r"C:\a.exe", "tip": "A", "irev": 1, "png": self.b64((1, 1, 1, 255))}])
        with self.tn._TAP_LOCK:
            self.tn._TAP["t"] -= self.tn.TAP_STALE_S + 1
        self.assertIsNone(self.tn.tap_match("a.exe", "A"))

    def test_rejects_non_png_and_bad_payload(self):
        import base64
        self._snap([{"key": "a", "exe": r"C:\a.exe", "tip": "A", "png": base64.b64encode(b"GIF89a....").decode()}])
        with self.tn._TAP_LOCK:
            self.assertEqual(self.tn._TAP["items"][0]["png"], b"")
        with self.assertRaises(ValueError):
            self.tn.set_tap_snapshot({"items": "nope"})

    def test_tap_click_messages_match_explorer(self):
        from unittest.mock import patch
        sent = []

        class FakeU32:
            def IsWindow(self, h):
                return 1

            def AllowSetForegroundWindow(self, pid):
                return 1

            def PostMessageW(self, h, msg, wp, lp):
                sent.append((msg, wp, lp))
                return 1

        with patch.object(self.tn, "u32", FakeU32()):
            # versión 4: wParam = x,y ; lParam = (uID << 16) | evento ; NIN_SELECT tras soltar
            self.assertTrue(self.tn.tap_click({"hwnd": 7, "uid": 3, "cb": 0x8001, "version": 4, "pid": 1}, "left", 100, 200))
            self.assertEqual([lp & 0xFFFF for _, _, lp in sent], [0x201, 0x202, 0x400])
            self.assertTrue(all(lp >> 16 == 3 and wp == (200 << 16 | 100) and m == 0x8001 for m, wp, lp in sent))
            sent.clear()
            self.tn.tap_click({"hwnd": 7, "uid": 3, "cb": 0x8001, "version": 4, "pid": 1}, "right", 100, 200)
            self.assertEqual([lp & 0xFFFF for _, _, lp in sent], [0x204, 0x205, 0x7B])
            sent.clear()
            # versión antigua: wParam = uID ; lParam = evento ; sin NIN_SELECT
            self.tn.tap_click({"hwnd": 7, "uid": 3, "cb": 0x500, "version": 0, "pid": 1}, "left", 100, 200)
            self.assertEqual(sent, [(0x500, 3, 0x201), (0x500, 3, 0x202)])
            sent.clear()
            # sin mensaje de retorno registrado no se inventa nada
            self.assertFalse(self.tn.tap_click({"hwnd": 7, "uid": 3, "cb": 0, "version": 4}, "left", 1, 1))
            self.assertEqual(sent, [])


if __name__ == "__main__":
    unittest.main()

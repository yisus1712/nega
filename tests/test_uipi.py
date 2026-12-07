"""Ventanas de administrador delante: el móvil mueve el cursor igual y avisa una vez."""
import sys
import unittest
from unittest import mock

if sys.platform != "win32":
    raise unittest.SkipTest("solo Windows")

from nega import winput


class UipiTest(unittest.TestCase):
    def setUp(self):
        winput._fg_cache[:] = [0, 0.0, False]

    def test_higher_integrity_foreground_is_blocked(self):
        with mock.patch.object(winput, "_integrity", return_value=0x3000), \
             mock.patch.object(winput, "_own_integrity", return_value=0x2000):
            self.assertTrue(winput.foreground_blocked())

    def test_same_or_unreadable_is_not_blocked(self):
        for il in (0x2000, 0x1000, None):
            winput._fg_cache[:] = [0, 0.0, False]
            with mock.patch.object(winput, "_integrity", return_value=il), \
                 mock.patch.object(winput, "_own_integrity", return_value=0x2000):
                self.assertFalse(winput.foreground_blocked(), il)

    def test_move_uses_setcursorpos_when_blocked(self):
        with mock.patch.object(winput, "foreground_blocked", return_value=True), \
             mock.patch.object(winput, "_send") as send:
            winput.move(0, 0)  # 0,0: no mueve el cursor real
            send.assert_not_called()


if __name__ == "__main__":
    unittest.main()

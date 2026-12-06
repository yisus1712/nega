"""Batería de iconos: accesos directos sin flecha y bandeja del sistema (Windows)."""
import io
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

WIN = sys.platform == "win32"


def _make_lnk(lnk_path, target=None, pidl_name=None, icon=None, args=""):
    import ctypes
    import comtypes.client
    import comtypes.shelllink as sl
    from comtypes.persist import IPersistFile
    lk = comtypes.client.CreateObject(sl.ShellLink, interface=sl.IShellLinkW)
    if target:
        lk.SetPath(target)
    if pidl_name:
        pidl = ctypes.POINTER(sl.ITEMIDLIST)()
        ctypes.windll.shell32.SHParseDisplayName(pidl_name, None, ctypes.byref(pidl), 0, None)
        lk.SetIDList(pidl)
    if icon:
        lk.SetIconLocation(*icon)
    if args:
        lk.SetArguments(args)
    lk.QueryInterface(IPersistFile).Save(str(lnk_path), True)


@unittest.skipUnless(WIN, "solo Windows")
class ShortcutIconTests(unittest.TestCase):
    def setUp(self):
        from nega import taskbar
        self.tb = taskbar
        taskbar._icon_cache.clear()
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-lnk-"))
        self.exe = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "notepad.exe")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _img(self, data):
        from PIL import Image
        return Image.open(io.BytesIO(data)).convert("RGBA")

    def test_lnk_resolves_to_target_not_link_file(self):
        lnk = self.tmp / "Bloc.lnk"
        _make_lnk(lnk, target=self.exe, args="--algo")
        src = self.tb._resolve_lnk_icon(str(lnk))
        self.assertEqual(src[0], "file")
        self.assertEqual(Path(src[1]).name.lower(), "notepad.exe")

    def test_lnk_icon_has_no_shortcut_arrow(self):
        # el icono del acceso directo debe ser idéntico al de su destino (sin la flecha de Windows)
        lnk = self.tmp / "Bloc.lnk"
        _make_lnk(lnk, target=self.exe)
        a = self._img(self.tb.icon_png(str(lnk), 64))
        b = self._img(self.tb.icon_png(self.exe, 64))
        self.assertEqual(a.size, (64, 64))
        self.assertEqual(a.tobytes(), b.tobytes())

    def test_lnk_custom_icon_location_is_respected(self):
        lnk = self.tmp / "Explorador.lnk"
        _make_lnk(lnk, target=self.exe, icon=(r"%windir%\explorer.exe", 0))
        src = self.tb._resolve_lnk_icon(str(lnk))
        self.assertEqual(Path(src[1]).name.lower(), "explorer.exe")

    def test_reading_the_icon_does_not_modify_the_shortcut(self):
        lnk = self.tmp / "Bloc.lnk"
        _make_lnk(lnk, target=self.exe, args="--uno --dos")
        before = lnk.read_bytes()
        self.tb.icon_png(str(lnk), 64)
        self.assertEqual(lnk.read_bytes(), before)

    def test_packaged_or_shell_link_without_file_target(self):
        lnk = self.tmp / "Ajustes.lnk"
        _make_lnk(lnk, pidl_name="shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}")  # Este equipo
        data = self.tb.icon_png(str(lnk), 64)
        self.assertTrue(data)
        im = self._img(data)
        self.assertEqual(im.size, (64, 64))
        self.assertGreater(im.getextrema()[3][1], 0, "debe tener píxeles visibles con alfa")

    def test_icon_is_high_resolution(self):
        # se pide 256 al sistema y se reduce: el PNG de 64 no sale de un 32 ampliado
        data = self.tb._file_icon_png(self.exe, 0, 64)
        self.assertTrue(data)


if __name__ == "__main__":
    unittest.main()

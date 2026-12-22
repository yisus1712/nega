"""Pruebas de contratos e invariantes de módulos Windows en Nega."""
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from nega import clip, hotkeys, store, system, taskbar, tray_native

_MOD_TMP = None
_MOD_PATCHES = []


def setUpModule():
    from unittest.mock import patch
    global _MOD_TMP, _MOD_PATCHES
    _MOD_TMP = tempfile.TemporaryDirectory()
    tp = Path(_MOD_TMP.name)
    _MOD_PATCHES = [
        patch.object(tray_native, "_LOG_PATH", tp / "tray_native.log"),
        patch.object(taskbar, "_LOG", tp / "taskbar.log"),
        patch.object(store, "APPDATA", tp),
        patch.object(store, "CONFIG_FILE", tp / "config.json"),
        patch.object(store, "DEVICES_FILE", tp / "devices.json"),
    ]
    for p in _MOD_PATCHES:
        p.start()


def tearDownModule():
    for p in reversed(_MOD_PATCHES):
        p.stop()
    if _MOD_TMP is not None:
        _MOD_TMP.cleanup()


class WindowsModulesTests(unittest.TestCase):
    def test_system_color_cursor_contract(self):
        c = system.color_under_cursor()
        self.assertTrue(c is None or (
            isinstance(c, dict)
            and c.get("hex", "").startswith("#")
            and len(c.get("hex", "")) == 7
            and 0 <= c["r"] <= 255
            and 0 <= c["g"] <= 255
            and 0 <= c["b"] <= 255
        ))

    def test_system_brightness_and_network_contract(self):
        br = system.brightness()
        self.assertTrue(br is None or (isinstance(br, int) and 0 <= br <= 100))
        net = taskbar.net_label()
        self.assertIsInstance(net, str)
        self.assertGreater(len(net), 0)
        ips = system.local_ips()
        self.assertIsInstance(ips, list)

    def test_clip_history_isolated_configure_and_limits(self):
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "clip.json"
            h = clip.History(limit=3, hours=24, persist_path=p)
            h._add("text", "uno")
            h._add("text", "dos")
            h._add("text", "tres")
            h._add("text", "cuatro")
            items = h.list()
            self.assertLessEqual(len(items), 3)
            self.assertEqual(items[0]["value"], "cuatro")
            self.assertTrue(p.is_file())

            # Sentinel: configure(limit=5) sin pasar persist_path NO desactiva persist_path
            h.configure(limit=5)
            self.assertIsNotNone(h.persist_path)

            self.assertIsInstance(clip._is_sensitive_clipboard(), bool)

    def test_hotkeys_parse_bounds(self):
        self.assertEqual(hotkeys._parse("ctrl+alt+f12"), (0x0002 | 0x0001 | 0x4000, 0x70 + 11))
        with self.assertRaises(ValueError):
            hotkeys._parse("ctrl+alt+f99")
        with self.assertRaises(ValueError):
            hotkeys._parse("ctrl+alt+noexiste")
        self.assertIsNotNone(hotkeys._parse("ctrl+alt+esc"))

    def test_taskbar_tray_apps_and_gdi_types(self):
        apps = taskbar.tray_apps()
        self.assertIsInstance(apps, list)
        gdi = taskbar._gdi()
        self.assertIsNotNone(gdi)
        self.assertIsInstance(taskbar.get_autohide(), bool)
        self.assertGreaterEqual(taskbar.dock_px(), 36)
        disps = system.displays()
        self.assertIsInstance(disps, list)
        self.assertGreaterEqual(len(disps), 1)
        sys_cfg = Path(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe")
        if sys_cfg.is_file():
            import io
            from PIL import Image
            taskbar._icon_cache.pop(str(sys_cfg), None)
            png = taskbar.icon_png(str(sys_cfg))
            self.assertIsNotNone(png)
            im = Image.open(io.BytesIO(png)).convert("RGBA")
            self.assertEqual(im.getpixel((0, 0))[3], 0)

    def test_foreground_info_per_monitor_isolation(self):
        from unittest.mock import patch
        taskbar._fg_info_cache.clear()
        taskbar._max_win_cache.clear()

        class FakeU32:
            def MonitorFromPoint(self, pt, _flags):
                return 1001 if pt.x < 1920 else 2002
            def GetForegroundWindow(self):
                return 11
            def MonitorFromWindow(self, hwnd, _flags):
                return 1001 if hwnd in (11, 12) else 2002
            def EnumWindows(self, cb, _lparam):
                for h in (11, 22):
                    if not cb(h, 0):
                        break

        fake_states = {
            (11, 1001): ("ok", True, False, "brave.exe"),
            (11, 2002): ("skip", False, False, ""),
            (22, 1001): ("skip", False, False, ""),
            (22, 2002): ("ok", False, False, "explorer.exe"),
        }
        with patch.object(taskbar, "u32", FakeU32()), \
             patch.object(taskbar, "_mon_rect", side_effect=lambda hm: (0, 0, 1920, 1080) if hm == 1001 else (1920, 0, 3840, 1080)), \
             patch.object(taskbar, "_quns_fullscreen", return_value=False), \
             patch.object(taskbar, "_inspect_window_candidate", side_effect=lambda hwnd, hm, mr, fg: fake_states[(hwnd, hm)]):
            m1 = taskbar.foreground_info((960, 540))
            m2 = taskbar.foreground_info((2880, 540))
            self.assertEqual(m1, (True, False, "brave.exe"))
            self.assertEqual(m2, (False, False, "explorer.exe"))
        taskbar._fg_info_cache.clear()
        taskbar._max_win_cache.clear()

    def test_startmenu_disk_cache_and_fast_net_label(self):
        import time
        from unittest.mock import patch
        from nega import startmenu, store
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            sample = [{"name": "Bloc", "id": "notepad", "icon": "", "store": False}]
            with patch.object(store, "APPDATA", tp):
                startmenu._write_disk_cache(time.time(), sample)
                startmenu._cache.update(t=0.0, apps=[], loading=False)
                with patch.object(startmenu, "_build", side_effect=AssertionError("should not spawn ps when cache fresh")):
                    got = startmenu.apps()
                self.assertEqual(got, sample)
        taskbar._net_cache.update(t=0.0, label="", details=None)
        lbl = taskbar.net_label()
        self.assertIsInstance(lbl, str)
        self.assertGreater(len(lbl), 0)

    def test_open_notif_prioritizes_matching_window_and_aumid(self):
        from unittest.mock import patch
        wins = [
            {"hwnd": 101, "title": "Noticias - Brave", "exe": r"C:\Program Files\Brave\brave.exe"},
            {"hwnd": 202, "title": "Alex - Discord", "exe": r"C:\Users\u\Discord.exe"},
            {"hwnd": 303, "title": "#general - Discord", "exe": r"C:\Users\u\Discord.exe"},
        ]
        focused = []
        with patch.object(taskbar, "windows", return_value=wins), \
             patch.object(taskbar, "focus", side_effect=lambda h, toggle=True: focused.append((h, toggle))):
            ok = taskbar.open_notif(app="Discord", aumid="com.squirrel.Discord.Discord", title="#general", body="hola")
        self.assertTrue(ok)
        self.assertEqual(focused, [(303, False)])

        popens = []
        with patch.object(taskbar, "windows", return_value=[]), \
             patch("subprocess.Popen", side_effect=lambda args, **_kw: popens.append(args)):
            ok2 = taskbar.open_notif(app="WhatsApp", aumid="5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", title="Elena")
        self.assertTrue(ok2)
        self.assertEqual(popens, [["explorer.exe", r"shell:AppsFolder\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"]])

    def test_tray_native_cell_extraction_preserves_dark_icon_interior(self):
        import io
        from PIL import Image, ImageDraw
        from nega import tray_native
        # Fondo oscuro uniforme del flyout Win11 (#1e2024) con un círculo negro rodeado de aro claro
        im = Image.new("RGBA", (120, 80), (30, 32, 36, 255))
        draw = ImageDraw.Draw(im)
        draw.ellipse((20, 20, 44, 44), fill=(245, 245, 245, 255))
        draw.ellipse((25, 25, 39, 39), fill=(28, 30, 34, 255))
        png = tray_native.extract_live_cell_png(im, (10, 10, 54, 54), size=40)
        self.assertIsNotNone(png)
        out = Image.open(io.BytesIO(png)).convert("RGBA")
        # Esquina exterior transparente, sin reescalar borroso hacia arriba y centro oscuro opaco (no agujereado)
        self.assertLessEqual(out.width, 28)
        self.assertEqual(out.getpixel((0, 0))[3], 0)
        self.assertGreater(out.getpixel((out.width // 2, out.height // 2))[3], 200)

    def test_tray_native_includes_apps_without_tooltip_and_prefers_uia(self):
        from unittest.mock import patch
        from nega import tray_native
        tray_native._SNAPSHOT_CACHE.clear()
        reg_items = [
            {"id": "reg_amd", "name": "AMD Software", "exe": r"C:\AMD\RadeonSoftware.exe", "bn": "radeonsoftware.exe", "native": False},
            {"id": "reg_sec", "name": "Seguridad de Windows", "exe": r"C:\Windows\System32\SecurityHealthSystray.exe", "bn": "securityhealthsystray.exe", "native": False},
        ]
        uia_items = [
            {"id": "uia_1", "name": "Discord", "exe": r"C:\Users\u\Discord.exe", "bn": "discord.exe", "native": True, "hasLiveIcon": True},
            {"id": "uia_2", "name": "Bluetooth", "exe": "", "bn": "uia:bluetooth", "native": True, "hasLiveIcon": True},
        ]
        # _read_promoted lee la bandeja REAL de la máquina: sin aislarlo, el test
        # depende de las apps instaladas (en CI aparecía "Azure Arc").
        with patch.object(tray_native, "read_notify_icon_settings", return_value=reg_items), \
             patch.object(tray_native, "_read_promoted", return_value=[]), \
             patch.object(tray_native, "_read_win11_overflow_uia", return_value=uia_items):
            got = tray_native.list_tray_items(show_all=False)
        self.assertEqual([x["name"] for x in got], ["Discord", "Bluetooth"])
        tray_native._SNAPSHOT_CACHE.clear()
        with patch.object(tray_native, "read_notify_icon_settings", return_value=reg_items), \
             patch.object(tray_native, "_read_promoted", return_value=[]), \
             patch.object(tray_native, "_read_win11_overflow_uia", return_value=[]):
            got_fb = tray_native.list_tray_items(show_all=False, hidden=["securityhealthsystray.exe"])
        self.assertEqual([x["bn"] for x in got_fb], ["radeonsoftware.exe"])

    def test_blank_icons_are_detected(self):
        import io
        from PIL import Image
        from nega import taskbar
        im = Image.new("RGBA", (16, 16), (0, 0, 255, 255))
        def png(x):
            b = io.BytesIO(); x.save(b, "PNG"); return b.getvalue()
        self.assertTrue(taskbar.icon_is_blank(png(im)))
        im.putpixel((3, 3), (255, 255, 255, 255))
        self.assertFalse(taskbar.icon_is_blank(png(im)))
        self.assertFalse(taskbar.icon_is_blank(b"no es una imagen"))

    def test_pinned_app_survives_versioned_folder_update(self):
        """Discord borra app-1.0.X al actualizarse: el anclado viejo salía como una «D»."""
        import tempfile
        from pathlib import Path
        from nega import taskbar
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "Discord"
            for v in ("app-1.0.9275", "app-1.0.10001"):
                (root / v).mkdir(parents=True)
                (root / v / "Discord.exe").write_bytes(b"x")
            vieja = str(root / "app-1.0.9271" / "Discord.exe")
            self.assertEqual(taskbar.current_exe(vieja), str(root / "app-1.0.10001" / "Discord.exe"))
            viva = str(root / "app-1.0.9275" / "Discord.exe")
            self.assertEqual(taskbar.current_exe(viva), viva)
            otra = str(root / "app-1.0.9271" / "Otra.exe")
            self.assertEqual(taskbar.current_exe(otra), otra)
            # acceso de Squirrel: Update.exe --processStart Discord.exe
            upd = str(root / "Update.exe")
            self.assertEqual(taskbar._squirrel_exe(upd, "--processStart Discord.exe"),
                             str(root / "app-1.0.10001" / "Discord.exe"))
            self.assertEqual(taskbar._squirrel_exe(upd, ""), upd)
            (root / "Discord.exe").write_bytes(b"x")
            self.assertEqual(taskbar._squirrel_exe(upd, '--processStart "Discord.exe"'), str(root / "Discord.exe"))
        self.assertEqual(taskbar.current_exe(r"\\srv\x\app-1.0\a.exe"), r"\\srv\x\app-1.0\a.exe")

    def test_periph_battery_parsing_dedup_and_mv_curve(self):
        from unittest.mock import patch
        from nega import periph_battery
        self.assertEqual(periph_battery._mv_to_pct(4160), 100)
        self.assertGreaterEqual(periph_battery._mv_to_pct(3980), 75)
        self.assertEqual(periph_battery._mv_to_pct(1520), 100)
        self.assertEqual(periph_battery._parse_battery_text("Logitech G435\n78%"), ("Logitech G435", 78))
        self.assertIsNone(periph_battery._parse_battery_text("BatteryHub\nNo se encontraron"))
        periph_battery._LAST_READINGS.clear()
        with patch.object(periph_battery, "logitech_hidpp_batteries", return_value=[{"name": "G305", "pct": 90, "bus": "hid"}]), \
             patch.object(periph_battery, "g435_holtek_battery", return_value={"name": "Logitech G435", "pct": 78, "bus": "hid"}), \
             patch.object(periph_battery, "pnp_bluetooth_batteries", return_value=[{"name": "Teclado BT", "pct": 65, "bus": "bt"}]), \
             patch.object(periph_battery, "tray_tooltip_batteries", return_value=[{"name": "G305", "pct": 50, "bus": "tray"}]):
            got = periph_battery.read_all()
        self.assertEqual([x["name"] for x in got], ["G305", "Logitech G435", "Teclado BT"])
        self.assertEqual([x["pct"] for x in got], [90, 78, 65])
        # Si G305 entra en reposo pero el dongle USB sigue conectado, mantiene última lectura sin desaparecer
        with patch.object(periph_battery, "logitech_hidpp_batteries", return_value=[]), \
             patch.object(periph_battery, "g435_holtek_battery", return_value=None), \
             patch.object(periph_battery, "pnp_bluetooth_batteries", return_value=[]), \
             patch.object(periph_battery, "tray_tooltip_batteries", return_value=[]), \
             patch.object(periph_battery, "_iter_vid046d_paths", return_value=[r"\\?\hid#vid_046d&pid_c53f"]):
            sleeping = periph_battery.read_all()
        self.assertEqual([(x["name"], x["pct"], x["idle"]) for x in sleeping[:2]], [("G305", 90, True), ("Logitech G435", 78, True)])
        periph_battery._LAST_READINGS.clear()

    def test_tray_native_wake_runs_winb_even_with_cached_ov_and_right_clicks(self):
        from unittest.mock import MagicMock, patch
        from nega import tray_native, winput
        fake_uia, fake_U = MagicMock(), MagicMock()
        combos = []
        moves = []
        clicks = []
        pos_calls = []

        class _FakeU32:
            def FindWindowW(self, cls, _title):
                if cls == "TopLevelWindowForOverflowXamlIsland":
                    return 2222
                if cls == "Shell_TrayWnd":
                    return 1111
                return 0
            def IsWindowVisible(self, h):
                hv = getattr(h, "value", h) or 0
                return int(hv) == 2222 and bool(combos)
            def GetWindowLongW(self, *_a):
                return 0x80
            def SetWindowLongW(self, *_a):
                return 0
            def SetLayeredWindowAttributes(self, *_a):
                return 1
            def ShowWindow(self, *_a):
                return 1
            def GetWindowRect(self, _h, rc_ptr):
                rc = rc_ptr._obj
                rc.left, rc.top, rc.right, rc.bottom = 100, 100, 300, 260
                return 1
            def SetWindowPos(self, _h, ins, x, y, *_a):
                pos_calls.append((ins, x, y))
                return 1
            def GetForegroundWindow(self):
                return 3333
            def BringWindowToTop(self, *_a):
                return 1
            def SetForegroundWindow(self, *_a):
                return 1
            def GetWindowThreadProcessId(self, *_a):
                return 1
            def AttachThreadInput(self, *_a):
                return 0
            def GetCursorPos(self, pt_ptr):
                pt = pt_ptr._obj
                pt.x, pt.y = 950, 820
                return 1
            def GetSystemMetrics(self, idx):
                return 0

        fake_u32 = _FakeU32()
        with patch.object(tray_native, "u32", fake_u32), \
             patch.object(tray_native, "_explorer_tray", return_value=1111), \
             patch.object(tray_native, "_find_chevron_button", return_value=(None, "", "")), \
             patch.object(tray_native, "_guard_peek_tray"), \
             patch.object(tray_native, "_uia_overflow_buttons", side_effect=lambda *_: [(MagicMock(), "RecompLauncher", "NotifyItemIcon", (140, 140, 180, 180))] if combos else []), \
             patch.object(tray_native, "time") as m_time, \
             patch.object(winput, "combo", side_effect=lambda k: combos.append(k)), \
             patch.object(winput, "move_to", side_effect=lambda x, y: moves.append((x, y))), \
             patch.object(winput, "click", side_effect=lambda b="left": clicks.append(b)):
            m_time.monotonic.return_value = 999999.0
            ov, state = tray_native._wake_overflow(fake_uia, fake_U, force=True)
            self.assertEqual(ov, 2222)
            self.assertIsNotNone(state)
            self.assertIn("win+b", combos)
            self.assertIn("space", combos)
            tray_native._restore_shell_state(state)

        with patch.object(tray_native, "u32", fake_u32), \
             patch.object(tray_native, "_explorer_tray", return_value=1111), \
             patch.object(tray_native, "_get_uia", return_value=(fake_uia, fake_U)), \
             patch.object(tray_native, "_uia_overflow_buttons", return_value=[(MagicMock(), "RecompLauncher", "NotifyItemIcon", (140, 140, 180, 180))]), \
             patch.object(winput, "combo", side_effect=lambda k: combos.append(k)), \
             patch.object(winput, "move_to", side_effect=lambda x, y: moves.append((x, y))), \
             patch.object(winput, "click", side_effect=lambda b="left": clicks.append(b)), \
             patch.object(tray_native, "_guard_peek_tray"):
            combos.append("open")
            ok, opened = tray_native.interact_tray_item(name="RecompLauncher", button="right", screen_x=950, screen_y=820)
        self.assertTrue(ok)
        self.assertTrue(opened)
        self.assertEqual(moves[-1], (950, 820))
        self.assertEqual(clicks[-1], "right")
        # Align check: ov left=100, target center=(160,160) -> rel=(60,60) -> moved to (950-60=890, 820-60=760)
        self.assertTrue(any(x == 890 and y == 760 for _, x, y in pos_calls))

    def test_audio_match_media_session_and_set_media_volume(self):
        from unittest.mock import patch
        from nega import audio
        entries = [
            {"pid": 101, "name": "Brave", "exe": r"C:\Brave\brave.exe", "bn": "brave.exe", "volume": 80, "muted": False, "_active": True},
            {"pid": 202, "name": "Spotify", "exe": r"C:\Spotify\Spotify.exe", "bn": "spotify.exe", "volume": 45, "muted": False, "_active": False},
        ]
        m_spot = audio._match_media_session(entries, hint_app="Spotify", hint_exe=r"C:\Spotify\Spotify.exe")
        self.assertIsNotNone(m_spot)
        self.assertEqual(m_spot["pid"], 202)
        m_any_active = audio._match_media_session(entries, hint_app="", hint_exe="")
        self.assertIsNotNone(m_any_active)
        self.assertEqual(m_any_active["pid"], 101)

        calls = []
        with patch.object(audio, "_session_entries", return_value=entries), \
             patch.object(audio, "_set_app_volume", side_effect=lambda pid, v: calls.append((pid, v))), \
             patch.object(audio, "_set_volume", side_effect=AssertionError("must not touch master PC volume")):
            res = audio.set_media_volume(30, hint_app="Spotify", hint_exe="")
        self.assertEqual(calls, [(202, 30)])
        self.assertEqual(res["volume"], 30)

    def test_watchdog_restore_now_isolated(self):
        import json
        from unittest.mock import patch
        from nega import taskbar, watchdog
        with tempfile.TemporaryDirectory() as td:
            cfg_p = Path(td) / "config.json"
            cfg_p.write_text(json.dumps({
                "taskbar_hidden_by_nega": True,
                "taskbar_autohide_before": False,
                "dock": True,
            }), encoding="utf-8")
            shown = []
            with patch.object(watchdog, "CFG", cfg_p), \
                 patch.object(taskbar, "_LOG", Path(td) / "taskbar.log"), \
                 patch.object(taskbar, "show_windows_taskbar", side_effect=lambda ah: shown.append(ah)):
                watchdog.restore_now(force=False)
            self.assertEqual(shown, [False])
            saved = json.loads(cfg_p.read_text("utf-8"))
            self.assertFalse(saved["taskbar_hidden_by_nega"])


if __name__ == "__main__":
    unittest.main()

"""Pruebas de contratos backend, concurrencia y lógica de negocio en Nega."""
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from aiohttp.test_utils import AioHTTPTestCase

from nega import activity, local_agent, lyrics, server, store, taskbar, tray_native, watchdog, widgets_data


class BackendLogicTests(unittest.TestCase):
    def test_widgets_city_parts_handles_all_formats(self):
        self.assertEqual(widgets_data._city_parts(None), ("", None, None))
        self.assertEqual(widgets_data._city_parts({"name": "Madrid", "lat": 40.4, "lon": -3.7}), ("Madrid", 40.4, -3.7))
        self.assertEqual(widgets_data._city_parts("Bilbao"), ("Bilbao", None, None))

    def test_widgets_ping_rejects_flag_injection(self):
        res = widgets_data.ping_host("1.1.1.1 -n 100")
        self.assertFalse(res["ok"])
        self.assertIsNone(res["ms"])
        res_flag = widgets_data.ping_host("-t")
        self.assertFalse(res_flag["ok"])
        self.assertIsNone(res_flag["ms"])

    def test_data_dir_env_override(self):
        with tempfile.TemporaryDirectory() as td:
            target = Path(td) / "datos-rc" / "config.json"
            env = dict(os.environ, NEGA_DATA_DIR=str(target.parent))
            out = subprocess.check_output(
                [sys.executable, "-c", "from nega import store; print(store.CONFIG_FILE)"],
                cwd=str(ROOT), env=env, text=True, timeout=30,
            ).strip()
            self.assertEqual(Path(out), target)

    def test_maximized_window_gap_from_windows_taskbar(self):
        mon = (0, 0, 1920, 1080)
        self.assertEqual(taskbar._falta_abajo((-8, -8, 1928, 1040), mon), 40)
        self.assertEqual(taskbar._falta_abajo((-8, -8, 1928, 1088), mon), 0)
        self.assertEqual(taskbar._falta_abajo((200, 0, 1920, 1040), mon), 0)
        self.assertEqual(taskbar._falta_abajo((-8, -8, 1928, 700), mon), 0)

    def test_taskbar_trace_is_off_by_default(self):
        taskbar.set_trace(False)
        self.assertFalse(taskbar._trace_on())
        before = taskbar._TRACE_LOG.stat().st_size if taskbar._TRACE_LOG.exists() else None
        taskbar._trace("no debe aparecer")
        after = taskbar._TRACE_LOG.stat().st_size if taskbar._TRACE_LOG.exists() else None
        self.assertEqual(before, after)

    def test_dock_uses_own_panels_with_native_fallback(self):
        dock = (ROOT / "web" / "dock" / "index.html").read_text(encoding="utf-8")
        server_src = (ROOT / "nega" / "server.py").read_text(encoding="utf-8")
        taskbar_src = (ROOT / "nega" / "taskbar.py").read_text(encoding="utf-8")
        self.assertIn('id="vp-win"', dock)
        self.assertIn('id="np-win"', dock)
        self.assertIn("openVolPop();", dock)
        self.assertIn("openNetPop();", dock)
        self.assertIn('a == "win_panel"', server_src)
        self.assertIn("ms-availablenetworks:", server_src)
        self.assertIn("def lower_nega_windows", taskbar_src)

    def test_lrc_multitimestamp_parser(self):
        lrc = "[00:10.50][00:40.00]Coro principal\n[00:15.2]Segunda linea"
        parsed = lyrics.parse(lrc)
        self.assertEqual(len(parsed), 3)
        self.assertAlmostEqual(parsed[0][0], 10.5, places=1)
        self.assertAlmostEqual(parsed[1][0], 15.2, places=1)
        self.assertAlmostEqual(parsed[2][0], 40.0, places=1)
        self.assertEqual(parsed[0][1], "Coro principal")
        self.assertEqual(parsed[2][1], "Coro principal")

    def test_store_device_lifecycle_isolated(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", tp / "config.json"), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st = store.Store()
                st.config["shelf_dir"] = str(tp / "Estante")
                st.config["received_dir"] = str(tp / "Recibidos")
                tok = st.add_device("iPhone Test")
                self.assertTrue(isinstance(tok, str) and len(tok) >= 20)
                raw_dev_json = (tp / "devices.json").read_text("utf-8")
                self.assertNotIn(tok, raw_dev_json)
                self.assertIn("sha256:", raw_dev_json)
                dev = st.check(tok)
                self.assertIsNotNone(dev)
                self.assertEqual(dev["name"], "iPhone Test")
                # Al vincular, todo activado (lo pidió Don) y sin caducidad
                self.assertTrue(dev["perms"]["clipboard"])
                self.assertTrue(dev["perms"]["power"])
                self.assertTrue(dev["perms"]["macros_edit"])
                self.assertNotIn("expires", dev)
                # Volver a vincular el mismo móvil no lo duplica
                st.add_device("iPhone Test")
                self.assertEqual(sum(1 for d in st.devices.values() if d["name"] == "iPhone Test"), 1)
                tok = st.add_device("iPhone Test")
                # Expiración real de token (si alguien la configura expresamente)
                st.config["token_ttl_days"] = 1
                for v in st.devices.values():
                    v["expires"] = 1.0
                self.assertIsNone(st.check(tok))
                st2 = store.Store()
                tok2 = st2.add_device("iPhone 2")
                dev2 = st2.check(tok2)
                st2.revoke(dev2["id"])
                self.assertIsNone(st2.check(tok2))

    def test_pair_url_is_https_even_if_bootstrap_is_ready(self):
        srv = object.__new__(server.Server)
        srv.ips = ["192.168.1.5"]
        srv.bootstrap_port = 8768
        srv.lan_port = 8766
        srv.code = "123456"
        srv.code_exp = time.time() + 60
        srv._bootstrap_ready = True
        srv._boot_site = object()
        url = srv.pair_url()
        self.assertTrue(url.startswith("https://192.168.1.5:8766/#pair=123456"))
        self.assertNotIn("fp=", url)

    def test_pair_url_falls_back_to_https_without_bootstrap(self):
        srv = object.__new__(server.Server)
        srv.ips = ["192.168.1.5"]
        srv.bootstrap_port = 8768
        srv.lan_port = 8766
        srv.code = "123456"
        srv.code_exp = time.time() + 60
        srv._bootstrap_ready = False
        srv._boot_site = None
        url = srv.pair_url()
        self.assertTrue(url.startswith("https://192.168.1.5:8766/#pair=123456"))
        self.assertNotIn("fp=", url)

    def test_activity_pop_done_exports(self):
        with activity._EXPORT_LOCK:
            activity._PENDING_EXPORTS.clear()
            activity._PENDING_EXPORTS.extend(["video1.mp4", "video2.mp4"])
        got = activity.pop_done_exports()
        self.assertEqual(got, ["video1.mp4", "video2.mp4"])
        self.assertEqual(activity.pop_done_exports(), [])

    def test_store_migrates_legacy_always_autohide_once(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            cfg_p.write_text(json.dumps({
                "dock_autohide": True, "dock_autohide_mode": "always",
                "received_dir": str(tp / "Recibidos"), "shelf_dir": str(tp / "Estante"),
            }), encoding="utf-8")
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", cfg_p), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st1 = store.Store()
                # Una config vieja se migra al esquema 2 y al nuevo defecto ("max").
                self.assertEqual(st1.config["dock_autohide_mode"], "max")
                self.assertEqual(st1.config["config_schema"], store.CONFIG_SCHEMA)
                self.assertNotIn("dock_autohide_migrated_max", st1.config)
                st1.config["dock_autohide_mode"] = "always"
                st1.save_config()
                st2 = store.Store()
                self.assertEqual(st2.config["dock_autohide_mode"], "always")

    def test_defaults_1_3_8_only_untouched_options_and_once(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            cfg_p.write_text(json.dumps({
                "config_schema": store.CONFIG_SCHEMA,
                "lyrics": False, "dock_style": "isla",      # valores de serie antiguos: se actualizan
                "accent": "#ff0000", "island_scale": 120,   # personalizados: se respetan
                "font": "nunito",
                "received_dir": str(tp / "Recibidos"), "shelf_dir": str(tp / "Estante"),
            }), encoding="utf-8")
            with patch.object(store, "APPDATA", tp),                  patch.object(store, "CONFIG_FILE", cfg_p),                  patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st1 = store.Store()
                self.assertTrue(st1.config["lyrics"])
                self.assertEqual(st1.config["dock_style"], "muesca")
                self.assertEqual(st1.config["accent"], "#ff0000")
                self.assertEqual(st1.config["island_scale"], 120)
                # el usuario vuelve a elegir el valor antiguo: ya no se le cambia nunca más
                self.assertEqual(st1.config["font"], "instrument")   # la tipografía nueva, una sola vez
                st1.config["lyrics"] = False
                st1.config["font"] = "nunito"
                st1.save_config()
                st2 = store.Store()
                self.assertFalse(st2.config["lyrics"])
                self.assertEqual(st2.config["font"], "nunito")
        # instalación nueva: la configuración de serie nueva
        self.assertEqual(store.DEFAULTS["dock_style"], "muesca")
        self.assertEqual(store.DEFAULTS["accent"], "#eef3f8")

    def test_config_migration_v2_preserves_personal_and_backs_up(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            devices_p = tp / "devices.json"
            old = {
                "config_schema": 1,
                "port": 9999,
                "received_dir": str(tp / "Recibidos"),
                "shelf_dir": str(tp / "Estante"),
                "custom_agents": ["Mine"],
                "obs_pw": "secreto",
                "theme": "medianoche",
                "lyrics": True,
                "dock_tray_all": True,
                "local_llm_autostart": True,
                "hud_volume": True,
                "hud_bg": True,
                "sensor_ignore": "x",
                "dock_autohide_migrated_max": True,
                "taskbar_hidden_by_nega": True,
                "taskbar_autohide_before": None,
            }
            cfg_p.write_text(json.dumps(old), encoding="utf-8")
            devices_p.write_text('{"sha256:x": {"id": "d1", "name": "Móvil"}}', encoding="utf-8")
            devices_before = devices_p.read_bytes()
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", cfg_p), \
                 patch.object(store, "DEVICES_FILE", devices_p):
                st = store.Store()
                # Personales intactas
                self.assertEqual(st.config["port"], 9999)
                self.assertEqual(st.config["custom_agents"], ["Mine"])
                self.assertEqual(st.config["obs_pw"], "secreto")
                # Las preferencias del usuario se conservan al migrar.
                self.assertEqual(st.config["theme"], "medianoche")
                self.assertTrue(st.config["lyrics"])
                self.assertTrue(st.config["dock_tray_all"])
                self.assertTrue(st.config["local_llm_autostart"])
                # Muertas y banderas viejas fuera
                for k in ("hud_volume", "hud_bg", "sensor_ignore", "dock_autohide_migrated_max"):
                    self.assertNotIn(k, st.config)
                self.assertEqual(st.config["config_schema"], store.CONFIG_SCHEMA)
                # El estado de la barra no puede dejar Windows en auto-ocultar
                self.assertFalse(st.config["taskbar_hidden_by_nega"])
                self.assertFalse(st.config["taskbar_autohide_before"])
                self.assertEqual(st.config["token_ttl_days"], 0)
                self.assertTrue(st.config["pairing_forever_migrated"])
                self.assertTrue(st.config["lan_enabled"])
                self.assertTrue(st.config["lan_default_migrated"])
                backup = tp / store.CONFIG_BACKUP
                self.assertTrue(backup.exists())
                self.assertEqual(json.loads(backup.read_text(encoding="utf-8"))["theme"], "medianoche")
                # devices.json no se toca en la migración
                self.assertEqual(devices_p.read_bytes(), devices_before)

    def test_corrupt_config_is_preserved_before_defaults(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            cfg_p.write_text("{esto no es json", encoding="utf-8")
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", cfg_p), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st = store.Store()
                self.assertTrue(st.config_recovered)
                copies = list(tp.glob("config.corrupt-*.json"))
                self.assertEqual(len(copies), 1)
                self.assertEqual(copies[0].read_text(encoding="utf-8"), "{esto no es json")
                self.assertTrue((tp / "config.json.bak").exists())
                self.assertEqual(st.config["config_schema"], store.CONFIG_SCHEMA)

    def test_lan_defaults_on_but_respects_explicit_off(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            cfg = {"config_schema": 2, "lan_enabled": False,
                   "received_dir": str(tp / "Recibidos"), "shelf_dir": str(tp / "Estante")}
            cfg_p.write_text(json.dumps(cfg), encoding="utf-8")
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", cfg_p), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st = store.Store()
                self.assertTrue(st.config["lan_enabled"])
                self.assertTrue(st.config["lan_default_migrated"])
                # El interruptor apagado por el usuario se recuerda y no se re-activa.
                st.config["lan_enabled"] = False
                st.config["lan_user_off"] = True
                st.save_config()
                self.assertFalse(store.Store().config["lan_enabled"])
                st2 = store.Store()
                st2.config["lan_enabled"] = False
                st2.config["lan_user_off"] = False
                st2.save_config()
                self.assertFalse(store.Store().config["lan_enabled"])

    def test_pairing_forever_keeps_device_with_old_expiry(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            cfg_p = tp / "config.json"
            devices_p = tp / "devices.json"
            key = store.Store._hash_token("tok")
            cfg = {
                "config_schema": 2, "token_ttl_days": 7,
                "received_dir": str(tp / "Recibidos"), "shelf_dir": str(tp / "Estante"),
            }
            cfg_p.write_text(json.dumps(cfg), encoding="utf-8")
            devices_p.write_text(json.dumps({key: {
                "id": "d1", "name": "Móvil", "added": 1, "last": 1,
                "expires": time.time() - 60,
            }}), encoding="utf-8")
            before = devices_p.read_bytes()
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", cfg_p), \
                 patch.object(store, "DEVICES_FILE", devices_p):
                st = store.Store()
                # La migración no reescribe devices.json: solo se limpia al validar el token.
                self.assertEqual(devices_p.read_bytes(), before)
                self.assertEqual(st.config["token_ttl_days"], 0)
                self.assertTrue(st.config["pairing_forever_migrated"])
                self.assertEqual(len(st.devices), 1)
                dev = st.check("tok")
                self.assertIsNotNone(dev)
                self.assertNotIn("expires", dev)
                saved = json.loads(devices_p.read_text(encoding="utf-8"))
                self.assertNotIn("expires", next(iter(saved.values())))

    def test_fresh_config_never_starts_with_taskbar_hidden(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", tp / "config.json"), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"):
                st = store.Store()
                self.assertEqual(st.config["config_schema"], store.CONFIG_SCHEMA)
                self.assertTrue(st.config["lan_enabled"])
                self.assertTrue(st.config["autostart_enabled"])
                self.assertFalse(st.config["taskbar_hidden_by_nega"])
                self.assertFalse(st.config["taskbar_autohide_before"])
                self.assertFalse((tp / store.CONFIG_BACKUP).exists())

    def test_watchdog_restore_without_known_autohide_keeps_taskbar_visible(self):
        with tempfile.TemporaryDirectory() as td:
            cfg_p = Path(td) / "config.json"
            cfg_p.write_text(json.dumps({"dock": True, "taskbar_hidden_by_nega": True,
                                         "taskbar_autohide_before": None}), encoding="utf-8")
            with patch.object(watchdog, "CFG", cfg_p), \
                 patch.object(taskbar, "show_windows_taskbar") as show:
                watchdog.restore_now()
                show.assert_called_once_with(False)

    def test_list_light_keeps_pinned_when_uia_read_fails(self):
        base = [{"id": "tb_ear", "bn": "eartrumpet.exe", "name": "EarTrumpet",
                 "src": "tb", "exe": "", "tip": "EarTrumpet", "systemTarget": ""}]
        with patch.object(tray_native, "_read_promoted", return_value=[]), \
             patch.object(tray_native, "read_notify_icon_settings", return_value=[]), \
             patch.object(tray_native, "_TAP", {"t": 0.0, "rev": -1, "items": []}):
            tray_native._SNAPSHOT_CACHE.clear()
            tray_native._SNAPSHOT_CACHE[(False, False)] = (time.monotonic(), list(base))
            try:
                out = tray_native._list_light(False, [], None)
            finally:
                tray_native._SNAPSHOT_CACHE.clear()
        self.assertTrue(any((x.get("bn") or "") == "eartrumpet.exe" for x in out))

    def test_tap_match_by_guid_and_tooltip(self):
        items = [
            {"key": "g:abc", "guid": "abc", "bn": "", "tip": "", "hidden": False, "png": b"1"},
            {"key": "w:1:2", "guid": "", "bn": "other.exe",
             "tip": "EarTrumpet: 100% - Auriculares", "hidden": False, "png": b"2"},
        ]
        with patch.object(tray_native, "_TAP", {"t": time.monotonic(), "rev": 1, "items": items}):
            self.assertEqual(tray_native.tap_match("", "", "", "abc")["key"], "g:abc")
            self.assertEqual(tray_native.tap_match("eartrumpet.exe", "EarTrumpet", "EarTrumpet", "")["key"], "w:1:2")


class AgentLockAndApproveTests(unittest.IsolatedAsyncioTestCase):
    async def test_write_confirmation_and_lock(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            with patch.object(store, "APPDATA", tp), \
                 patch.object(store, "CONFIG_FILE", tp / "config.json"), \
                 patch.object(store, "DEVICES_FILE", tp / "devices.json"), \
                 patch.object(local_agent, "DATA_DIR", tp), \
                 patch.object(local_agent, "HISTORY_FILE", tp / "mascot_history.json"):
                st = store.Store()
                st.config["shelf_dir"] = str(tp / "Estante")
                st.shelf = Path(st.config["shelf_dir"])
                st.shelf.mkdir(parents=True, exist_ok=True)
                mgr = local_agent.LocalAgentManager(st)
                target = st.shelf / "script.bat"
                res, pend = mgr._run_tool("fs_write", {"path": str(target), "content": "@echo off\n"})
                self.assertTrue(res.get("pending_confirm"))
                mgr.pending = pend
                self.assertFalse(target.exists())

                out = await mgr.approve(True)
                self.assertIn("guardado", out["reply"].lower())
                self.assertTrue(target.exists())
                self.assertEqual(target.read_text("utf-8"), "@echo off\n")


class ServerContractsTests(AioHTTPTestCase):
    async def get_application(self):
        from nega import tray_native
        self._tmp = tempfile.TemporaryDirectory()
        tp = Path(self._tmp.name)
        self._patches = [
            # el Estante y Recibidos por defecto cuelgan de la raíz real: se aislan también
            patch.dict(store.DEFAULTS, {
                "shelf_dir": str(tp / "Estante"),
                "received_dir": str(tp / "Recibidos"),
            }),
            patch.object(store, "APPDATA", tp),
            patch.object(store, "CONFIG_FILE", tp / "config.json"),
            patch.object(store, "DEVICES_FILE", tp / "devices.json"),
            patch.object(local_agent, "DATA_DIR", tp),
            patch.object(local_agent, "HISTORY_FILE", tp / "mascot_history.json"),
            patch.object(tray_native, "_LOG_PATH", tp / "tray_native.log"),
            patch.object(server.taskbar, "_LOG", tp / "taskbar.log"),
            patch("nega.clip.History.start"),
        ]
        for p in self._patches:
            p.start()
        self.srv = server.Server()
        return self.srv.app()

    async def tearDownAsync(self):
        try:
            await super().tearDownAsync()
        finally:
            for p in reversed(self._patches):
                p.stop()
            self._tmp.cleanup()

    async def test_bootstrap_listener_only_serves_the_guide(self):
        import aiohttp
        self.srv.store.config["lan_enabled"] = True
        self.srv.bootstrap_port = 0
        with patch.object(server.localca, "fingerprint", return_value="a" * 64):
            await self.srv._start_bootstrap_site()
            self.assertIsNotNone(self.srv._boot_site)
            port = self.srv._boot_site._server.sockets[0].getsockname()[1]
            async with aiohttp.ClientSession() as s:
                async with s.get(f"http://127.0.0.1:{port}/") as r:
                    self.assertEqual(r.status, 200)
                    text = await r.text()
                    self.assertIn("Instala el certificado", text)
                async with s.get(f"http://127.0.0.1:{port}/api/info") as r:
                    self.assertEqual(r.status, 404)
        await self.srv.stop_lan_listeners()

    async def test_bootstrap_port_busy_falls_back_to_https_qr(self):
        self.srv.store.config["lan_enabled"] = True
        self.srv.bootstrap_port = 18768
        with patch.object(server.web, "TCPSite", side_effect=OSError(10048, "ocupado")):
            await self.srv._start_bootstrap_site()
        self.assertIsNone(self.srv._boot_site)
        self.assertFalse(self.srv._bootstrap_ready)
        self.assertTrue(self.srv.pair_url().startswith("https://"))
        await self.srv.stop_lan_listeners()

    async def test_letra_encima_de_los_juegos_enciende_la_letra(self):
        async def estado():
            return await (await self.client.get("/api/local/state?lite=1")).json()
        self.srv.store.config["lyrics"] = False
        self.assertIs((await estado())["gameLyrics"], False)
        for v in (True, False):
            r = await self.client.post("/api/local/action", json={"a": "set", "key": "game_lyrics", "value": v})
            self.assertEqual(r.status, 200)
            d = await estado()
            self.assertIs(d["gameLyrics"], v)
            self.assertIs(d["lyrics"], True)  # apagar el modo no apaga la letra

    async def test_corazon_solo_con_spotify(self):
        from nega import favoritos
        async def pulsa(exe):
            self.srv.state["media"] = {"title": "T", "exe": exe}
            return (await (await self.client.post("/api/local/action", json={"a": "like"})).json())["ok"]
        with patch.object(favoritos, "guardar", return_value=True) as g:
            self.assertFalse(await pulsa(r"C:\\Brave\\brave.exe"))
            self.assertEqual((g.call_count, self.srv.like["n"]), (0, 0))
            self.assertTrue(await pulsa(r"C:\\Spotify\\Spotify.exe"))
        self.assertEqual(self.srv.like, {"n": 1, "ok": True})
        with patch.object(favoritos, "guardar", return_value=False):
            self.assertFalse(await pulsa(r"C:\\Spotify\\Spotify.exe"))
        self.assertEqual(self.srv.like, {"n": 2, "ok": False})

    async def test_corazon_no_teclea_sin_la_app_delante(self):
        from nega import favoritos
        with patch.object(favoritos, "_ventana", return_value=1), patch.object(favoritos, "_delante", return_value=False), \
             patch.object(favoritos.taskbar, "focus"), patch.object(favoritos.winput, "_send") as teclas:
            self.assertFalse(favoritos.guardar())
        teclas.assert_not_called()

    async def test_bootstrap_page_replaces_port_and_fingerprint(self):
        with patch.object(server.localca, "fingerprint", return_value="f" * 64):
            r = await self.srv.page_bootstrap(None)
        text = r.text
        self.assertIn(f"https://${{location.hostname}}:{self.srv.lan_port}/", text)
        self.assertIn("f" * 64, text)
        self.assertIn("/nega.mobileconfig", text)

    async def test_api_info_cookie_persists_without_expiry(self):
        from nega import server as srvmod
        self.srv.store.config["lan_enabled"] = True
        self.srv.store.config["token_ttl_days"] = 0
        tok = self.srv.store.add_device("CookiePhone")
        with patch.object(srvmod, "_is_local", return_value=False):
            r = await self.client.get("/api/info", headers={"X-Token": tok})
        self.assertEqual(r.status, 200)
        cookie = r.headers.get("Set-Cookie", "")
        self.assertIn("Max-Age=315360000", cookie)

    async def test_quit_keeps_lan_preference(self):
        from unittest.mock import AsyncMock
        self.srv.store.config["lan_enabled"] = True
        self.srv.stop_lan_listeners = AsyncMock()
        r = await self.client.post("/api/local/action", json={"a": "quit"})
        self.assertEqual(r.status, 200)
        self.assertTrue(self.srv.store.config["lan_enabled"])
        self.srv.stop_lan_listeners.assert_awaited_once()
        self.assertTrue(self.srv.quit_requested)

    async def test_reset_section_only_touches_selected_keys(self):
        self.srv.store.config["theme"] = "medianoche"
        self.srv.store.config["lyrics"] = True
        r = await self.client.post("/api/local/action", json={"a": "reset_section", "keys": ["theme"]})
        self.assertEqual(r.status, 200)
        data = await r.json()
        self.assertTrue(data.get("ok"))
        self.assertIn("theme", data.get("keys", []))
        self.assertEqual(self.srv.store.config["theme"], store.DEFAULTS["theme"])
        self.assertTrue(self.srv.store.config["lyrics"])

    async def test_timer_persistence_and_untimer(self):
        r1 = await self.client.post("/api/local/action", json={"a": "timer", "min": 5, "text": "Café"})
        self.assertEqual(r1.status, 200)
        d1 = await r1.json()
        self.assertTrue(d1.get("ok"))
        self.assertEqual(len(self.srv.store.config["timers"]), 1)
        tid = self.srv.timers[0]["id"]

        r2 = await self.client.post("/api/local/action", json={"a": "untimer", "id": tid})
        self.assertEqual(r2.status, 200)
        self.assertEqual(len(self.srv.timers), 0)
        self.assertEqual(len(self.srv.store.config["timers"]), 0)

    async def test_config_set_and_api_info(self):
        r_info = await self.client.get("/api/info")
        self.assertEqual(r_info.status, 200)
        info = await r_info.json()
        self.assertIn("version", info)
        self.assertIn("macros", info)
        self.assertIn("wol", info)

        r_set = await self.client.post("/api/local/action", json={"a": "set", "key": "shape_idle", "value": "muesca"})
        self.assertEqual(r_set.status, 200)
        r_dop = await self.client.post("/api/local/action", json={"a": "set", "key": "dock_opacity", "value": 65})
        self.assertEqual(r_dop.status, 200)
        r_st = await self.client.get("/api/local/state?lite=1")
        data = await r_st.json()
        self.assertEqual(data["shapeIdle"], "muesca")
        self.assertEqual(data["dockOpacity"], 65)

        r_dock = await self.client.get("/api/local/dock")
        self.assertEqual(r_dock.status, 200)
        dd = await r_dock.json()
        self.assertEqual(dd["dockOpacity"], 65)
        self.assertIn("theme", dd)

    async def test_ws_revoked_closes_remote_client(self):
        import asyncio
        self.srv.store.config["lan_enabled"] = True
        tok = self.srv.store.add_device("PhoneWS")
        dev = self.srv.store.check(tok)
        orig_is_local = server._is_local
        with patch.object(server, "_is_local", side_effect=lambda req: False if req.path == "/ws" else orig_is_local(req)):
            async with self.client.ws_connect(f"/ws?t={tok}") as ws:
                msg = await asyncio.wait_for(ws.receive_json(), timeout=2.0)
                self.assertEqual(msg["t"], "state")
                r = await self.client.post("/api/local/action", json={"a": "revoke", "id": dev["id"]})
                self.assertEqual(r.status, 200)
                msg2 = await asyncio.wait_for(ws.receive_json(), timeout=2.0)
                self.assertEqual(msg2["t"], "revoked")

    async def test_apagar_la_wifi_no_desvincula_el_movil(self):
        import asyncio
        self.srv.store.config["lan_enabled"] = True
        tok = self.srv.store.add_device("PhoneLan")
        orig_is_local = server._is_local
        with patch.object(server, "_is_local", side_effect=lambda req: False if req.path == "/ws" else orig_is_local(req)):
            async with self.client.ws_connect(f"/ws?t={tok}") as ws:
                await asyncio.wait_for(ws.receive_json(), timeout=2.0)
                self.srv.store.config["lan_enabled"] = False
                await ws.send_json({"t": "view", "tab": "mouse"})
                msg = await asyncio.wait_for(ws.receive(), timeout=2.0)
                self.assertNotIn("revoked", str(msg.data))
                self.assertTrue(ws.closed)
        self.assertTrue(self.srv.store.check(tok))

    async def test_un_movil_colgado_no_para_a_los_demas(self):
        import asyncio

        class Falso:
            def __init__(self, cuelga):
                self.cuelga, self.recibido, self.cerrado = cuelga, [], False

            async def send_json(self, m):
                if self.cuelga:
                    await asyncio.sleep(60)
                self.recibido.append(m)

            async def close(self):
                self.cerrado = True

        muerto, vivo, isla = Falso(True), Falso(False), Falso(False)
        self.srv.clients.update({muerto, vivo})
        self.srv.local_clients.add(isla)
        try:
            tarea = asyncio.ensure_future(self.srv.broadcast({"t": "x"}))
            await asyncio.sleep(0.3)
            self.assertEqual((len(vivo.recibido), len(isla.recibido)), (1, 1))
            await asyncio.wait_for(tarea, 6)
            await asyncio.sleep(0.05)
            self.assertNotIn(muerto, self.srv.clients)
            self.assertIn(vivo, self.srv.clients)
            self.assertTrue(muerto.cerrado)
        finally:
            self.srv.clients.difference_update({muerto, vivo})
            self.srv.local_clients.discard(isla)

    async def test_ordenes_absurdas_no_dejan_la_isla_sin_datos(self):
        def estricto(t):
            return json.loads(t, parse_constant=lambda c: self.fail("JSON con " + c))
        for m in ("1e308", "Infinity", "NaN", '"x"', "null", "[]"):
            r = await self.client.post("/api/local/action", data='{"a":"timer","min":%s}' % m,
                                       headers={"Content-Type": "application/json"})
            self.assertLess(r.status, 500, m)
        for d in ({"a": "set", "key": "dock_size", "value": "x"}, {"a": "set", "key": "port", "value": []},
                  {"a": "startapp"}, {"a": "set", "key": []}):
            r = await self.client.post("/api/local/action", json=d)
            self.assertEqual(r.status, 400, d)
        for d in ({"pin": "x"}, {"remove": None}, []):
            r = await self.client.post("/api/clip", json=d)
            self.assertLess(r.status, 500, d)
        t = estricto(await (await self.client.get("/api/local/state")).text())
        self.assertTrue(all(x["at"] < time.time() + 366 * 86400 for x in t["timers"]))

    async def test_silenciar_una_app_un_rato(self):
        async def pide(**d):
            return (await self.client.post("/api/local/action", json={"a": "mute_app", **d})).status

        async def callados():
            return (await (await self.client.get("/api/local/state")).json())["notifMuted"]
        self.assertEqual(await pide(app="WhatsApp", min=15), 200)
        self.assertAlmostEqual((await callados())["WhatsApp"], time.time() + 900, delta=30)
        self.assertEqual(await pide(app="WhatsApp", min=0), 200)
        self.assertEqual(await callados(), {})
        self.assertEqual(await pide(app="", min=5), 400)
        self.assertEqual(await pide(app="X", min="y"), 400)
        self.assertEqual(server._silencios({"a": 5, "b": "x", "c": float("inf")}), {})

    def test_recordatorios_guardados_rotos_se_ignoran(self):
        ahora = time.time()
        bueno = {"id": "a", "at": ahora + 60}
        malos = [None, {}, {"id": "b"}, {"id": "b", "at": "x"}, {"id": "b", "at": float("inf")},
                 {"id": "b", "at": float("nan")}, {"at": ahora + 60}, {"id": "b", "at": ahora - 5}]
        self.assertEqual([t for t in malos + [bueno] if server._recordatorio_vale(t, ahora)], [bueno])

    async def test_reset_config_restores_defaults(self):
        self.srv.store.config["theme"] = "medianoche"
        self.srv.store.config["dock_autohide_mode"] = "always"
        self.srv.store.config["island_scale"] = 75
        self.srv.store.config["custom_agents"] = ["Custom"]
        with patch.object(self.srv, "set_dock", return_value=None):
            r = await self.client.post("/api/local/action", json={"a": "reset_config"})
        self.assertEqual(r.status, 200)
        d = await r.json()
        self.assertTrue(d.get("ok"))
        self.assertEqual(self.srv.store.config["theme"], store.DEFAULTS["theme"])
        self.assertEqual(self.srv.store.config["dock_autohide_mode"], store.DEFAULTS["dock_autohide_mode"])
        # se compara con los valores de fábrica, no con números fijos: los defaults
        # son los de la instalación del autor y cambian con ella.
        self.assertEqual(self.srv.store.config["island_scale"], store.DEFAULTS["island_scale"])
        self.assertNotEqual(self.srv.store.config["island_scale"], 75)
        self.assertEqual(self.srv.store.config["custom_agents"], store.DEFAULTS["custom_agents"])

    async def test_focuswin_passes_minimize_flag(self):
        with patch.object(server.taskbar, "focus") as m_focus:
            r1 = await self.client.post("/api/local/action", json={"a": "focuswin", "hwnd": 12345, "minimize": True})
            self.assertEqual(r1.status, 200)
            r2 = await self.client.post("/api/local/action", json={"a": "focuswin", "hwnd": 54321})
            self.assertEqual(r2.status, 200)
        self.assertEqual(m_focus.call_args_list[0][0], (12345, True, True))
        self.assertEqual(m_focus.call_args_list[1][0], (54321, True, False))

    async def test_dock_clickable_and_shadow_clean(self):
        root = Path(__file__).resolve().parents[1]
        main_js = (root / "isla" / "main.js").read_text(encoding="utf-8")
        self.assertNotIn('title: "Nega · barra", focusable: false', main_js)
        dock_html = (root / "web" / "dock" / "index.html").read_text(encoding="utf-8")
        self.assertIn("#dock:not(.autohide) ~ #dock-edge { pointer-events: none; }", dock_html)
        self.assertIn("z-index: 20", dock_html)
        self.assertIn(".traypop { --tcols: 5; width: calc(var(--tcols) * 36px", dock_html)
        self.assertNotIn("trayicon?v=3", dock_html)  # el icono se recarga solo cuando cambia su revisión
        self.assertNotIn("0 14px 36px", dock_html)
        self.assertNotIn("0 16px 42px", dock_html)
        self.assertNotIn("tray-cfg", dock_html)

    async def test_local_trayapps_trayicon_and_tray_click(self):
        from nega import tray_native
        sample_png = b"\x89PNG\r\n\x1a\n" + b"0" * 24
        tray_native._ICON_PNG_CACHE["uia_disc"] = sample_png
        self.srv.unread = {"Discord": 3}
        try:
            with patch.object(server.taskbar, "tray_apps", return_value=[
                {"id": "uia_disc", "name": "Discord", "exe": r"C:\Discord.exe", "bn": "discord.exe", "native": True, "hasLiveIcon": False},
                {"id": "sys_nega", "name": "Nega", "exe": "", "bn": "nega.exe", "native": False, "systemTarget": "nega"},
            ]):
                r = await self.client.get("/api/local/trayapps")
                self.assertEqual(r.status, 200)
                items = await r.json()
            self.assertEqual(items[0]["badge"], 3)
            r_ic = await self.client.get("/api/local/trayicon?id=uia_disc")
            self.assertEqual(r_ic.status, 200)
            self.assertEqual(await r_ic.read(), sample_png)
            r_pic = await self.client.get("/api/local/trayicon?bn=nega.exe&sys=nega")
            self.assertEqual(r_pic.status, 200)
            self.assertTrue((await r_pic.read()).startswith(b"\x89PNG"))
            with patch.object(tray_native, "interact_tray_item", return_value=(True, True)) as m_int:
                r_clk = await self.client.post("/api/local/action", json={
                    "a": "tray_click", "id": "uia_disc", "name": "Discord", "native": True, "button": "right", "sx": 900, "sy": 800
                })
                self.assertEqual(r_clk.status, 200)
                res_clk = await r_clk.json()
            self.assertTrue(res_clk["ok"])
            self.assertTrue(res_clk["nativeMenu"])
            m_int.assert_called_once_with("uia_disc", "Discord", "right", 900, 800, "", None, False)
        finally:
            tray_native._ICON_PNG_CACHE.pop("uia_disc", None)

    async def test_traytap_endpoint_requires_session_secret(self):
        from nega import tray_native
        body = {"rev": 1, "items": [{"key": "w:1:0", "exe": r"C:\EarTrumpet.exe", "tip": "EarTrumpet: 12%", "png": ""}]}
        self.srv._traytap_token = ""
        r = await self.client.post("/api/local/traytap", json=body)
        self.assertEqual(r.status, 403)
        self.srv._traytap_token = "s3cret"
        r = await self.client.post("/api/local/traytap", json=body, headers={"X-Nega-Tap": "otro"})
        self.assertEqual(r.status, 403)
        try:
            r = await self.client.post("/api/local/traytap", json=body, headers={"X-Nega-Tap": "s3cret"})
            self.assertEqual(r.status, 200)
            self.assertEqual((await r.json())["n"], 1)
            r = await self.client.post("/api/local/traytap", json={"items": "x"}, headers={"X-Nega-Tap": "s3cret"})
            self.assertEqual(r.status, 400)
        finally:
            self.srv._traytap_token = ""
            with tray_native._TAP_LOCK:
                tray_native._TAP.update(t=0.0, rev=-1, items=[])

    async def test_bt_hud_ignores_hid_dongle_sleep_and_debounces_bt(self):
        msgs = []
        self.srv._last_bt = None
        with patch.object(self.srv, "notify", side_effect=lambda txt, *_a: msgs.append(txt)):
            self.srv._update_bt_hud([
                {"name": "Logitech G305", "pct": 90, "bus": "hid"},
                {"name": "Teclado BT", "pct": 80, "bus": "bt"},
            ], now=10.0)
            self.assertEqual(msgs, [])
            # G305 entra en reposo (desaparece del HID) -> 0 notificaciones Bluetooth
            self.srv._update_bt_hud([{"name": "Teclado BT", "pct": 80, "bus": "bt"}], now=20.0)
            self.srv._update_bt_hud([{"name": "Logitech G305", "pct": 90, "bus": "hid"}, {"name": "Teclado BT", "pct": 80, "bus": "bt"}], now=30.0)
            self.assertEqual(msgs, [])
            # Bluetooth real ausente 1-2 ciclos no avisa; al 3er ciclo sí
            self.srv._update_bt_hud([], now=40.0)
            self.srv._update_bt_hud([], now=50.0)
            self.assertEqual(msgs, [])
            self.srv._update_bt_hud([], now=60.0)
            self.assertEqual(msgs, ["Bluetooth desconectado · Teclado BT"])

    async def test_http_self_heal_and_dock_did_fail_load_retry(self):
        from types import SimpleNamespace
        from unittest.mock import AsyncMock
        root = Path(__file__).resolve().parents[1]
        main_js = (root / "isla" / "main.js").read_text(encoding="utf-8")
        self.assertIn('d.webContents.on("did-fail-load"', main_js)
        self.assertIn('SelectorEventLoop', (root / "nega" / "__main__.py").read_text(encoding="utf-8"))
        # Simular site con sockets cerrados y verificar que _ensure_http_listening reabre
        new_site = SimpleNamespace(_server=SimpleNamespace(sockets=[1], is_serving=lambda: True), start=AsyncMock())
        dead_site = SimpleNamespace(_server=SimpleNamespace(sockets=[], is_serving=lambda: False), stop=AsyncMock())
        self.srv._runner = SimpleNamespace(setup=AsyncMock())
        self.srv._site = dead_site
        self.srv.port = 18777
        self.srv.store.config["lan_enabled"] = False
        with patch("nega.server.web.TCPSite", return_value=new_site) as m_tcp:
            await self.srv._ensure_http_listening()
        m_tcp.assert_called_once_with(self.srv._runner, "127.0.0.1", 18777)
        new_site.start.assert_awaited_once()
        self.assertIs(self.srv._site, new_site)

    async def test_mediavol_and_monochrome_album_palette(self):
        root = Path(__file__).resolve().parents[1]
        island_js = (root / "web" / "island" / "island.js").read_text(encoding="utf-8")
        island_css = (root / "web" / "island" / "island.css").read_text(encoding="utf-8")
        self.assertNotIn("#e88a5a", island_js)
        self.assertIn('a: "mediavol"', island_js)
        self.assertIn("m.position = curPos();\n    mediaAt = performance.now();", island_js)
        self.assertIn(".m-lyrics .l.browse { color: #ffffff;", island_css)
        self.srv.state["media"] = {"title": "MSG", "app": "Spotify", "exe": r"C:\Spotify\Spotify.exe"}
        with patch.object(server.audio, "set_media_volume", return_value={"pid": 202, "name": "Spotify", "volume": 35}) as m_smv, \
             patch.object(server.audio, "state", return_value={"volume": 90, "appAudio": {"pid": 202, "name": "Spotify", "volume": 35}}):
            r = await self.client.post("/api/local/action", json={"a": "mediavol", "v": 35, "app": "Spotify"})
            self.assertEqual(r.status, 200)
            body = await r.json()
        self.assertTrue(body["ok"])
        self.assertEqual(body["appAudio"]["volume"], 35)
        m_smv.assert_called_once_with(35.0, "Spotify", r"C:\Spotify\Spotify.exe")


class ThumbButtonTests(unittest.TestCase):
    """Botones que las apps ponen bajo su miniatura (cámara, micrófono, auriculares y colgar en Discord)."""

    def test_only_visible_known_buttons_can_be_pressed(self):
        from unittest import mock
        from nega import taskbar
        png = "iVBORw0KGgo="
        taskbar.set_thumb_buttons([
            {"hwnd": 5, "id": 40001, "flags": 0, "tip": "Silenciar", "irev": 3, "png": png},
            {"hwnd": 5, "id": 40002, "flags": 1, "tip": "Apagado", "irev": 1, "png": png},
            {"hwnd": 5, "id": 40005, "flags": 8, "tip": "", "irev": 0, "png": ""}, {"hwnd": "x"}, None])
        try:
            self.assertEqual([(b["id"], b["rev"], b["off"]) for b in taskbar.thumb_buttons(5)], [(40001, 3, False), (40002, 1, True)])
            self.assertTrue(taskbar.thumb_icon(5, 40001).startswith(b"\x89PNG"))
            with mock.patch.object(taskbar.u32, "PostMessageW", return_value=1) as envia:
                for hwnd, bid, llega in ((5, 40001, True), (5, 40002, False), (5, 40005, False), (5, 99, False), (6, 40001, False)):
                    envia.reset_mock()
                    self.assertEqual(taskbar.press_thumb(hwnd, bid), llega)
                    self.assertEqual(envia.called, llega)
        finally:
            taskbar.set_thumb_buttons(None)
        self.assertEqual(taskbar.thumb_buttons(5), [])


if __name__ == "__main__":
    unittest.main()

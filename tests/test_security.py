"""Pruebas unitarias y de integración de seguridad para Nega."""
import json
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from aiohttp.test_utils import AioHTTPTestCase, make_mocked_request

from nega import local_agent, server, store, widgets_data, wol


def _make_isolated_store(tmp_dir: Path) -> store.Store:
    s = object.__new__(store.Store)
    s.config = json.loads(json.dumps(store.DEFAULTS))
    s.config["shelf_dir"] = str(tmp_dir / "Estante")
    s.config["received_dir"] = str(tmp_dir / "Recibidos")
    s.shelf = Path(s.config["shelf_dir"])
    s.received = Path(s.config["received_dir"])
    s.shelf.mkdir(parents=True, exist_ok=True)
    s.received.mkdir(parents=True, exist_ok=True)
    s.devices = {}
    return s


class SecurityHelpersTests(unittest.TestCase):
    def test_is_local_blocks_dns_rebinding_and_cross_origin(self):
        req_ok = make_mocked_request(
            "GET", "/api/local/state",
            headers={"Host": "127.0.0.1:8765"},
        )
        with patch.object(type(req_ok), "remote", new="127.0.0.1"):
            self.assertTrue(server._is_local(req_ok))

        req_bad_host = make_mocked_request(
            "GET", "/api/local/state",
            headers={"Host": "evil.attacker.com:8765"},
        )
        with patch.object(type(req_bad_host), "remote", new="127.0.0.1"):
            self.assertFalse(server._is_local(req_bad_host))

        req_bad_origin = make_mocked_request(
            "POST", "/api/local/action",
            headers={"Host": "127.0.0.1:8765", "Origin": "https://evil.com"},
        )
        with patch.object(type(req_bad_origin), "remote", new="127.0.0.1"):
            self.assertFalse(server._is_local(req_bad_origin))

        req_cross_site = make_mocked_request(
            "POST", "/api/local/action",
            headers={"Host": "127.0.0.1:8765", "Sec-Fetch-Site": "cross-site"},
        )
        with patch.object(type(req_cross_site), "remote", new="127.0.0.1"):
            self.assertFalse(server._is_local(req_cross_site))

    def test_file_response_blocks_inline_xss_and_sets_nosniff(self):
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "evil.html"
            p.write_text("<script>alert(1)</script>", "utf-8")
            resp = server._file_response(p, inline=True)
            self.assertEqual(resp.headers.get("X-Content-Type-Options"), "nosniff")
            self.assertIn("attachment", resp.headers.get("Content-Disposition", ""))

            svg = Path(td) / "x.svg"
            svg.write_text("<svg onload=alert(1)/>", "utf-8")
            resp_svg = server._file_response(svg, inline=True)
            self.assertIn("attachment", resp_svg.headers.get("Content-Disposition", ""))

            png = Path(td) / "ok.png"
            png.write_bytes(b"\x89PNG\r\n\x1a\n")
            resp_png = server._file_response(png, inline=True)
            self.assertIn("inline", resp_png.headers.get("Content-Disposition", ""))

    def test_widgets_ssrf_guard(self):
        self.assertFalse(widgets_data._is_public_host("http://127.0.0.1:8765/api/local/state"))
        self.assertFalse(widgets_data._is_public_host("http://169.254.169.254/latest/meta-data/"))
        self.assertFalse(widgets_data._is_public_host("http://192.168.1.1/"))
        self.assertFalse(widgets_data._is_public_host("file:///C:/Windows/win.ini"))
        self.assertFalse(widgets_data._is_public_host("ftp://example.com/x"))

    def test_wol_validation_and_ssrf_guard(self):
        ok_bcast, _ = wol.send_magic_packet("AA-BB-CC-DD-EE-FF", broadcast="not-an-ip;rm")
        self.assertIsInstance(ok_bcast, bool)
        ok_loop, msg_loop = wol.trigger_webhook("http://127.0.0.1:8765/hook")
        self.assertFalse(ok_loop)
        self.assertIn("bloqueado", msg_loop.lower())
        ok_priv, _ = wol.trigger_webhook("http://192.168.0.10/test")
        self.assertFalse(ok_priv)

    def test_local_agent_fs_write_protections(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            with patch.object(local_agent, "DATA_DIR", tp), \
                 patch.object(local_agent, "HISTORY_FILE", tp / "mascot_history.json"):
                st = _make_isolated_store(tp)
                mgr = local_agent.LocalAgentManager(st)
                res_sys, pend_sys = mgr._run_tool("fs_write", {"path": r"C:\Windows\System32\pwn.txt", "content": "x"})
                self.assertIn("error", res_sys)
                self.assertIsNone(pend_sys)

                res_ps1, pend_ps1 = mgr._run_tool("fs_write", {"path": str(st.shelf / "run.ps1"), "content": "echo 1"})
                self.assertTrue(res_ps1.get("pending_confirm"))
                self.assertIsNotNone(pend_ps1)
                self.assertEqual(pend_ps1["action"], "write")

                res_txt, pend_txt = mgr._run_tool("fs_write", {"path": str(st.shelf / "nota.txt"), "content": "hola"})
                self.assertTrue(res_txt.get("ok"))
                self.assertIsNone(pend_txt)


class ServerSecurityHttpTests(AioHTTPTestCase):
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
            patch("nega.server.system.screenshot_to_shelf"),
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

    async def test_api_appicon_da_el_icono_guardado_aunque_cambie_la_carpeta_de_recibidos(self):
        """Los iconos de apps de la Tienda viven en datos/iconos-apps, no junto a los recibidos."""
        import tempfile
        from pathlib import Path
        from unittest import mock
        with tempfile.TemporaryDirectory() as t:
            d = Path(t) / "iconos-apps"
            d.mkdir()
            (d / "a.png").write_bytes(b"icono-de-prueba")
            with mock.patch("nega.paths.DATA_DIR", Path(t)):
                r = await self.client.get("/api/appicon", params={"p": str(d / "a.png")})
                self.assertEqual(r.status, 200)
                self.assertEqual(await r.read(), b"icono-de-prueba")

    async def test_api_appicon_blocks_unc_and_traversal(self):
        r1 = await self.client.get(r"/api/appicon?p=\\evil\share\a.ico")
        self.assertEqual(r1.status, 404)
        r2 = await self.client.get(r"/api/appicon?p=..\..\Windows\System32\cmd.exe")
        self.assertEqual(r2.status, 404)

    async def test_api_pair_requires_lan_opt_in_and_rate_limits(self):
        self.srv.store.config["lan_enabled"] = False
        r_off = await self.client.post("/api/pair", json={"code": self.srv.current_code(), "name": "Test"})
        self.assertEqual(r_off.status, 403)

        self.srv.store.config["lan_enabled"] = True
        r_bad = await self.client.post("/api/pair", data="{bad", headers={"Content-Type": "application/json"})
        self.assertEqual(r_bad.status, 400)

        for _ in range(5):
            r = await self.client.post("/api/pair", json={"code": "000000", "name": "Test"})
            self.assertEqual(r.status, 403)
        r_limit = await self.client.post("/api/pair", json={"code": "000000", "name": "Test"})
        self.assertEqual(r_limit.status, 429)

    async def test_obs_password_masked_in_state(self):
        self.srv.store.config["lan_enabled"] = False
        self.srv.store.config["obs_pw"] = "SecretoMuyFuerte123"
        r = await self.client.get("/api/local/state?lite=1")
        self.assertEqual(r.status, 200)
        self.assertIn("Content-Security-Policy", r.headers)
        self.assertEqual(r.headers.get("X-Content-Type-Options"), "nosniff")
        data = await r.json()
        self.assertEqual(data.get("obsPw"), "")
        self.assertTrue(data.get("hasObsPw"))
        self.assertFalse(data.get("lanEnabled"))
        self.assertNotIn("SecretoMuyFuerte123", json.dumps(data))

    async def test_remote_shelf_delete_clip_macros_and_rce_blocked(self):
        self.srv.store.config["lan_enabled"] = True
        # el permiso por dispositivo sigue funcionando aunque los nuevos vengan con todo activado
        tok = self.srv.store.add_device("PhoneSec", perms={"clipboard": False, "macros_edit": False, "power": False})
        dev = self.srv.store.check(tok)
        shelf_file = self.srv.store.shelf / "importante.txt"
        shelf_file.write_text("no borrar", "utf-8")
        orig_is_local = server._is_local
        with patch.object(server, "_is_local", return_value=False):
            r_del = await self.client.delete("/api/files/shelf/importante.txt", headers={"X-Token": tok})
            self.assertEqual(r_del.status, 403)
            self.assertTrue(shelf_file.is_file())

            # Portapapeles remoto deshabilitado por defecto
            r_clip = await self.client.get("/api/clip", headers={"X-Token": tok})
            self.assertEqual(r_clip.status, 403)

            # Incluso si global está activo pero el dispositivo no tiene permiso clipboard
            self.srv.store.config["remote_clip_enabled"] = True
            r_clip2 = await self.client.get("/api/clip", headers={"X-Token": tok})
            self.assertEqual(r_clip2.status, 403)

            # Con permiso clipboard activo, archivo sensible/ejecutable sigue bloqueado
            self.srv.store.set_device_perm(dev["id"], "clipboard", True)
            self.srv.clip._add("files", [r"C:\Windows\System32\cmd.exe"])
            cid = self.srv.clip.list()[0]["id"]
            r_clip_exe = await self.client.get(f"/api/clip/{cid}/0", headers={"X-Token": tok})
            self.assertEqual(r_clip_exe.status, 403)

            # Macros remotas sin permiso macros_edit -> 403; con permiso -> rechaza open/url -> 400
            r_mac0 = await self.client.put("/api/macros", json=[{"label": "x", "actions": [{"keys": "esc"}]}], headers={"X-Token": tok})
            self.assertEqual(r_mac0.status, 403)
            self.srv.store.set_device_perm(dev["id"], "macros_edit", True)
            r_mac_bad = await self.client.put("/api/macros", json=[{"label": "pwn", "actions": [{"open": "cmd.exe"}]}], headers={"X-Token": tok})
            self.assertEqual(r_mac_bad.status, 400)

        with self.assertRaises(ValueError):
            await self.srv.handle({"t": "launchapp", "path": r"C:\Windows\System32\cmd.exe"}, dev=dev)
        with self.assertRaises(ValueError):
            await self.srv.handle({"t": "power", "a": "lock"}, dev=dev)
        self.assertTrue(orig_is_local is not None)

    async def test_lan_app_excludes_local_routes_and_binds_tls(self):
        self.srv.store.config["lan_enabled"] = False
        from aiohttp.test_utils import TestClient, TestServer
        lan_cli = TestClient(TestServer(self.srv.lan_app()))
        await lan_cli.start_server()
        try:
            r_loc = await lan_cli.get("/api/local/state")
            self.assertEqual(r_loc.status, 404)
            r_dock = await lan_cli.get("/dock")
            self.assertEqual(r_dock.status, 404)
            r_root = await lan_cli.get("/")
            self.assertEqual(r_root.status, 200)
            self.assertIn("Content-Security-Policy", r_root.headers)
            # Loopback sobre lan_app nunca se considera "local": exige opt-in y token
            r_info_off = await lan_cli.get("/api/info")
            self.assertEqual(r_info_off.status, 403)
            self.srv.store.config["lan_enabled"] = True
            r_info_unauth = await lan_cli.get("/api/info")
            self.assertEqual(r_info_unauth.status, 401)
        finally:
            await lan_cli.close()

    async def test_local_agent_hardening_traversal_read_and_regex_bypass(self):
        with tempfile.TemporaryDirectory() as td:
            tp = Path(td)
            with patch.object(local_agent, "DATA_DIR", tp), \
                 patch.object(local_agent, "HISTORY_FILE", tp / "mascot_history.json"):
                st = _make_isolated_store(tp)
                mgr = local_agent.LocalAgentManager(st)
                # Bloqueo UNC y traversal
                res_unc, _ = mgr._run_tool("fs_read", {"path": r"\\evil\share\secret.txt"})
                self.assertIn("error", res_unc)
                res_trav, _ = mgr._run_tool("fs_read", {"path": "desktop/../../Windows/win.ini"})
                self.assertIn("error", res_trav)
                # Bloqueo open_path sobre scripts/ejecutables arbitrarios
                bat = st.shelf / "evil.bat"
                bat.write_text("echo 1", "utf-8")
                res_open, _ = mgr._run_tool("open_path", {"target": str(bat)})
                self.assertIn("error", res_open)
                # _execute_local NO debe escribir .ps1/.bat/.py/.json sin confirmación
                reply, pend = mgr._execute_local("crea un archivo llamado hola.ps1 en estante")
                self.assertIsNotNone(pend)
                self.assertFalse((st.shelf / "hola.ps1").exists())
                reply2, pend2 = mgr._execute_local("crea un archivo llamado pwn.bat en estante")
                self.assertIsNotNone(pend2)
                self.assertFalse((st.shelf / "pwn.bat").exists())

    async def test_lan_tls_https_handshake_works(self):
        import ssl
        import aiohttp
        from nega import tls
        with tempfile.TemporaryDirectory() as td:
            ctx = tls.ensure_lan_ssl_context(["127.0.0.1"], Path(td) / "certs")
            runner = server.web.AppRunner(self.srv.lan_app(), access_log=None)
            await runner.setup()
            site = server.web.TCPSite(runner, "127.0.0.1", 0, ssl_context=ctx)
            await site.start()
            try:
                port = site._server.sockets[0].getsockname()[1]
                client_ssl = ssl.create_default_context()
                client_ssl.check_hostname = False
                client_ssl.verify_mode = ssl.CERT_NONE
                async with aiohttp.ClientSession() as sess:
                    async with sess.get(f"https://127.0.0.1:{port}/", ssl=client_ssl) as r:
                        self.assertEqual(r.status, 200)
                        self.assertIn("Strict-Transport-Security", r.headers)
            finally:
                await runner.cleanup()

    def test_electron_main_hardening_and_csp(self):
        main_js = (ROOT / "isla" / "main.js").read_text(encoding="utf-8")
        for needle in (
            "contextIsolation: true",
            "sandbox: true",
            "nodeIntegration: false",
            "webSecurity: true",
            "allowRunningInsecureContent: false",
            "setPermissionRequestHandler",
            "setWindowOpenHandler",
            "will-navigate",
            "Content-Security-Policy",
            "isLocalSender",
        ):
            self.assertIn(needle, main_js)


if __name__ == "__main__":
    unittest.main()

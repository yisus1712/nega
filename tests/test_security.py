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
        self._tmp = tempfile.TemporaryDirectory()
        tp = Path(self._tmp.name)
        self._patches = [
            patch.object(store, "APPDATA", tp),
            patch.object(store, "CONFIG_FILE", tp / "config.json"),
            patch.object(store, "DEVICES_FILE", tp / "devices.json"),
            patch.object(local_agent, "DATA_DIR", tp),
            patch.object(local_agent, "HISTORY_FILE", tp / "mascot_history.json"),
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

    async def test_api_appicon_blocks_unc_and_traversal(self):
        r1 = await self.client.get(r"/api/appicon?p=\\evil\share\a.ico")
        self.assertEqual(r1.status, 404)
        r2 = await self.client.get(r"/api/appicon?p=..\..\Windows\System32\cmd.exe")
        self.assertEqual(r2.status, 404)

    async def test_api_pair_invalid_json_and_cooldown(self):
        r_bad = await self.client.post("/api/pair", data="{bad", headers={"Content-Type": "application/json"})
        self.assertEqual(r_bad.status, 400)

        for _ in range(8):
            r = await self.client.post("/api/pair", json={"code": "000000", "name": "Test"})
            self.assertEqual(r.status, 403)
        r_limit = await self.client.post("/api/pair", json={"code": "000000", "name": "Test"})
        self.assertEqual(r_limit.status, 429)

    async def test_obs_password_masked_in_state(self):
        self.srv.store.config["obs_pw"] = "SecretoMuyFuerte123"
        r = await self.client.get("/api/local/state?lite=1")
        self.assertEqual(r.status, 200)
        data = await r.json()
        self.assertEqual(data.get("obsPw"), "")
        self.assertTrue(data.get("hasObsPw"))
        self.assertNotIn("SecretoMuyFuerte123", json.dumps(data))


if __name__ == "__main__":
    unittest.main()

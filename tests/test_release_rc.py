"""Regresiones de la auditoría integral (rama rc/auditoria-integral).

Cubren el actualizador por Releases, la barra de Windows al arrancar y las
funciones retiradas (OSD de volumen, Consumo/Diagnóstico, responder WhatsApp).
"""
import hashlib
import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from nega import updater  # noqa: E402


def _rel(tag, prerelease=False, draft=False, assets=None, body="Notas"):
    return {"tag_name": tag, "name": tag, "prerelease": prerelease, "draft": draft,
            "body": body, "html_url": f"https://github.com/x/y/releases/tag/{tag}",
            "published_at": "2026-12-06T10:00:00Z", "assets": assets or []}


def _asset(data=b"setup", digest=True, name="Nega-Setup.exe"):
    return {"name": name, "browser_download_url": "https://example.invalid/" + name,
            "size": len(data),
            "digest": ("sha256:" + hashlib.sha256(data).hexdigest()) if digest else None}


class VersionCompareTests(unittest.TestCase):
    def test_semver_order_with_prereleases(self):
        v = updater._ver
        self.assertLess(v("1.2.0"), v("v1.2.1"))
        self.assertLess(v("1.3.0-beta.1"), v("1.3.0-beta.2"))
        self.assertLess(v("1.3.0-beta.2"), v("1.3.0-rc.1"))
        self.assertLess(v("1.3.0-rc.1"), v("1.3.0"))
        self.assertLess(v("1.2.9"), v("1.3.0-beta"))
        self.assertEqual(v("v1.3"), v("1.3.0"))
        self.assertEqual(v("basura"), (0, 0, 0, 0, 0, 0))
        self.assertLess(v("1.3.0-alpha"), v("1.3.0-beta"))


class ReleaseCheckTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-upd-"))
        self.p_state = patch.object(updater, "STATE_FILE", self.tmp / "update.json")
        self.p_err = patch.object(updater, "ERROR_FILE", self.tmp / "update-error.json")
        self.p_ver = patch.object(updater, "VERSION", "1.3.0")
        for p in (self.p_state, self.p_err, self.p_ver):
            p.start()

    def tearDown(self):
        for p in (self.p_state, self.p_err, self.p_ver):
            p.stop()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _check(self, releases, cfg=None):
        with patch.object(updater, "_api", return_value=releases):
            return updater.check({"update_repo": "x/y", **(cfg or {})}, force=True)

    def test_same_version_is_not_an_update(self):
        st = self._check([_rel("v1.3.0")])
        self.assertFalse(st["available"])
        self.assertEqual(st["latest"], "v1.3.0")

    def test_newer_stable_release_is_an_update_with_notes(self):
        st = self._check([_rel("v1.2.0"), _rel("v1.3.1", assets=[_asset()], body="Arreglos")])
        self.assertTrue(st["available"])
        self.assertEqual(st["latest"], "v1.3.1")
        self.assertEqual(st["kind"], "release")
        self.assertIn("Arreglos", st["notes"])
        self.assertTrue(st["verifiable"])

    def test_beta_only_on_beta_channel(self):
        rels = [_rel("v1.4.0-beta.1", prerelease=True), _rel("v1.3.0")]
        self.assertFalse(self._check(rels)["available"])
        st = self._check(rels, {"update_channel": "beta"})
        self.assertTrue(st["available"])
        self.assertTrue(st["prerelease"])

    def test_drafts_are_ignored(self):
        self.assertFalse(self._check([_rel("v9.0.0", draft=True)])["available"])

    def test_no_commit_based_detection(self):
        src = (ROOT / "nega" / "updater.py").read_text(encoding="utf-8")
        self.assertNotIn("/commits", src)
        self.assertNotIn("new_by_sha", src)

    def test_api_failure_is_reported_not_announced(self):
        st = self._check(None)
        self.assertFalse(st["available"])
        self.assertTrue(st["lastError"])

    def test_manual_install_is_default(self):
        st = self._check([_rel("v1.3.1")])
        self.assertFalse(st["auto"])

    def test_notify_once_per_version(self):
        st = self._check([_rel("v1.3.1")])
        self.assertTrue(updater.should_notify(st))
        self.assertFalse(updater.should_notify(st))
        st2 = self._check([_rel("v1.3.2")])
        self.assertTrue(updater.should_notify(st2))


class InstallerIntegrityTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-inst-"))
        self.p_tmp = patch.object(updater, "TMP_DIR", self.tmp)
        self.p_tmp.start()

    def tearDown(self):
        self.p_tmp.stop()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _fake_download(self, payload):
        def dl(url, dest, timeout=120):
            Path(dest).write_bytes(payload)
        return dl

    def test_digest_is_parsed(self):
        a = updater._installer_asset(_rel("v2", assets=[_asset(b"abc")]))
        self.assertEqual(a["sha256"], hashlib.sha256(b"abc").hexdigest())
        self.assertIsNone(updater._installer_asset(_rel("v2", assets=[_asset(name="otra-cosa.zip")])))

    def test_mismatched_hash_is_refused_and_nothing_runs(self):
        asset = updater._installer_asset(_rel("v2", assets=[_asset(b"original")]))
        with patch.object(updater, "_download", self._fake_download(b"manipula")), \
                patch.object(updater, "_spawn_detached") as spawn, patch.object(updater.time, "sleep"):
            with self.assertRaises(RuntimeError) as cm:
                updater._apply_installer(asset, "v2")
        self.assertIn("SHA-256", str(cm.exception))
        spawn.assert_not_called()
        self.assertFalse(any(self.tmp.glob("*.exe")), "el instalador no verificado debe borrarse")

    def test_missing_digest_is_refused(self):
        asset = updater._installer_asset(_rel("v2", assets=[_asset(digest=False)]))
        with patch.object(updater, "_spawn_detached") as spawn:
            with self.assertRaises(RuntimeError):
                updater._apply_installer(asset, "v2")
        spawn.assert_not_called()

    def test_verified_installer_runs_silently_in_same_folder(self):
        data = b"instalador-bueno"
        asset = updater._installer_asset(_rel("v2", assets=[_asset(data)]))
        with patch.object(updater, "_download", self._fake_download(data)), \
                patch.object(updater, "_spawn_detached") as spawn:
            updater._apply_installer(asset, "v2")
        cmd = spawn.call_args[0][0]
        self.assertIn("/SILENT", cmd)
        self.assertIn("/NEGAUPDATE=1", cmd)
        self.assertIn(f"/DIR={updater.APP_ROOT}", cmd)

    def test_download_retries(self):
        calls = []

        def flaky(url, dest, timeout=120):
            calls.append(1)
            if len(calls) < 3:
                raise OSError("red caída")
            Path(dest).write_bytes(b"x")
        with patch.object(updater, "_download", flaky), patch.object(updater.time, "sleep"):
            err = updater._download_retry("u", self.tmp / "f")
        self.assertEqual(err, "")
        self.assertEqual(len(calls), 3)


class InstallerScriptTests(unittest.TestCase):
    def test_silent_update_relaunches_nega(self):
        iss = (ROOT / "scripts" / "Nega.iss").read_text(encoding="utf-8-sig")
        self.assertIn("IsNegaUpdate", iss)
        self.assertRegex(iss, r"skipifnotsilent; Check: IsNegaUpdate")


class StartupTaskbarTests(unittest.TestCase):
    def setUp(self):
        self.src = (ROOT / "nega" / "__main__.py").read_text(encoding="utf-8")

    def test_electron_is_launched_once(self):
        # un segundo bloque reasignaba `procs` y dejaba un Electron huérfano al salir
        self.assertEqual(len(re.findall(r"^\s*def launch\(", self.src, re.M)), 1)

    def test_no_short_give_up_timeout(self):
        # antes: a los 20 s se rendía y dejaba la barra nativa y el Dock a la vez
        self.assertNotRegex(self.src, r"windows_ready\.wait\(\s*20")


class RemovedFeaturesTests(unittest.TestCase):
    def test_no_volume_osd_in_island(self):
        js = (ROOT / "web" / "island" / "island.js").read_text(encoding="utf-8")
        self.assertNotIn("lastVolHud", js)
        self.assertNotRegex(js, r"Volumen\s*·")

    def test_about_has_no_consumption_or_diagnostics(self):
        html = (ROOT / "web" / "ajustes" / "index.html").read_text(encoding="utf-8")
        about = html[html.index('<section data-s="about">'):]
        about = about[:about.index("</section>")]
        self.assertNotIn("Consumo actual", about)
        self.assertNotIn("Diagnóstico", about)

    def test_updates_section_exists(self):
        html = (ROOT / "web" / "ajustes" / "index.html").read_text(encoding="utf-8")
        self.assertIn('<section data-s="update">', html)
        self.assertIn('id="updnotes"', html)


if __name__ == "__main__":
    unittest.main()


class WatchdogHangTests(unittest.TestCase):
    """El vigilante aparte devuelve la barra si NEGA se cuelga (sin procesos reales)."""

    def _run(self, alive_seq, hidden=True):
        from nega import watchdog
        t = [0.0]
        seq = list(alive_seq)
        restored = []

        def sleep(s):
            t[0] += s
        res = watchdog.watch(1, alive=lambda: seq.pop(0) if seq else False, hidden=lambda: hidden,
                             restore=lambda: restored.append(t[0]), sleep=sleep, clock=lambda: t[0],
                             max_loops=len(alive_seq))
        return restored, res

    def test_hang_after_running_restores_once(self):
        restored, _ = self._run([True] + [False] * 30)
        self.assertEqual(len(restored), 1)

    def test_short_hiccup_does_not_restore(self):
        restored, _ = self._run([True, False, False, True, False, True] * 4)
        self.assertEqual(restored, [])

    def test_never_answered_yet_is_startup_not_hang(self):
        restored, _ = self._run([False] * 40)
        self.assertEqual(restored, [])

    def test_nothing_to_restore_if_taskbar_not_hidden(self):
        restored, _ = self._run([True] + [False] * 30, hidden=False)
        self.assertEqual(restored, [])


class GuardHeartbeatTests(unittest.TestCase):
    def test_guard_pauses_when_main_loop_stops_beating(self):
        from nega import taskbar
        old = dict(taskbar._guard)
        try:
            taskbar.guard_set(True)
            now = taskbar._guard["beat"]
            self.assertTrue(taskbar._guard_active(now + 1))
            self.assertFalse(taskbar._guard_active(now + taskbar.BEAT_STALE_S + 1))
            taskbar.guard_set(False)
            self.assertFalse(taskbar._guard_active(now))
        finally:
            taskbar._guard.clear()
            taskbar._guard.update(old)

    def test_restore_taskbar_turns_guard_off_first(self):
        src = (ROOT / "nega" / "server.py").read_text(encoding="utf-8")
        body = src[src.index("    def restore_taskbar(self):"):]
        body = body[:body.index("\n    async def ")]
        self.assertIn("taskbar.guard_set(False)", body)

    def test_island_crash_gives_taskbar_back(self):
        src = (ROOT / "nega" / "__main__.py").read_text(encoding="utf-8")
        loop = src[src.index("proc_now.wait()"):]
        loop = loop[:loop.index("time.sleep(2)")]
        self.assertIn("srv.windows_ready.clear()", loop)
        self.assertIn("srv.restore_taskbar()", loop)


class LocalOriginTests(unittest.TestCase):
    def _req(self, origin):
        from types import SimpleNamespace
        h = {"Host": "127.0.0.1:8765"}
        if origin:
            h["Origin"] = origin
        return SimpleNamespace(remote="127.0.0.1", headers=h)

    def test_other_local_port_is_refused(self):
        from nega import server
        old = set(server._LOCAL_PORTS)
        try:
            server._LOCAL_PORTS.clear()
            server._LOCAL_PORTS.add(8765)
            self.assertTrue(server._is_local(self._req("http://127.0.0.1:8765")))
            self.assertTrue(server._is_local(self._req(None)))
            self.assertFalse(server._is_local(self._req("http://localhost:3000")))
            self.assertFalse(server._is_local(self._req("https://evil.com")))
        finally:
            server._LOCAL_PORTS.clear()
            server._LOCAL_PORTS.update(old)

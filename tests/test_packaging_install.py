"""Instalacion real de los candidatos, solo en carpetas temporales.

Estas pruebas estan desactivadas por defecto porque compilan/instalan ~270 MB y
solo tienen sentido con los instaladores ya generados:

    set NEGA_PACKAGING_E2E=1
    python -m unittest tests.test_packaging_install -v

Los instaladores de prueba usan un AppId propio (dist\\tests\\*), de modo que no
tocan la entrada de "Aplicaciones instaladas" del Nega real. Todo se instala en
%TEMP% y se desinstala al terminar.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SETUP = Path(os.environ.get("NEGA_TEST_SETUP") or ROOT / "dist" / "tests" / "Nega-TestInstall.exe")
SETUP_PERF = Path(os.environ.get("NEGA_TEST_SETUP_PERF") or ROOT / "dist" / "tests" / "Nega-TestInstall-perf.exe")
TEST_APPID = os.environ.get("NEGA_TEST_APPID") or "4A1B7E22-1111-4C3D-9A55-0000000003D1"
UNINSTALL_KEY = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{" + TEST_APPID + "}_is1"

ENABLED = os.environ.get("NEGA_PACKAGING_E2E") == "1"

PERSONAL_FILES = {"config.json", "devices.json", "lan-key.pem", "lan-cert.pem",
                  "mascot_history.json", "nega_stderr.txt", "taskbar.log"}


def run(cmd, timeout=600):
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)


def reg_query():
    out = run(["reg", "query", UNINSTALL_KEY], timeout=30)
    return out.returncode == 0, out.stdout or ""


def reg_delete():
    run(["reg", "delete", UNINSTALL_KEY, "/f"], timeout=30)


def real_nega_pids():
    """PIDs del Nega instalado del usuario (no debe tocarlos ninguna prueba)."""
    ps = ("Get-CimInstance Win32_Process -EA 0 | Where-Object { $_.ExecutablePath -like "
          "'*\\Programs\\Nega\\*' } | Select-Object -ExpandProperty ProcessId")
    out = run(["powershell.exe", "-NoProfile", "-Command", ps], timeout=60)
    return sorted((out.stdout or "").split())


class InstallCase(unittest.TestCase):
    setup = SETUP
    label = "estandar"

    def setUp(self):
        if not ENABLED:
            self.skipTest("define NEGA_PACKAGING_E2E=1 para instalar de verdad")
        if not self.setup.is_file():
            self.skipTest(f"falta el instalador de prueba: {self.setup}")
        self.before = real_nega_pids()
        self.tmp = Path(tempfile.mkdtemp(prefix=f"nega-e2e-{self.label}-"))
        self.dir = self.tmp / "instalado"
        self.installed = False

    def tearDown(self):
        if self.installed and (self.dir / "unins000.exe").is_file():
            self._uninstall(expect_gone=False)
        shutil.rmtree(self.tmp, ignore_errors=True)
        reg_delete()
        self.assertEqual(real_nega_pids(), self.before,
                         "las pruebas no deben tocar el Nega instalado del usuario")

    # ------------------------------------------------------------ utilidades
    def _install(self, *extra):
        out = run([str(self.setup), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART",
                   "/NOICONS", "/SP-", '/TASKS=""', f"/DIR={self.dir}"] + list(extra), timeout=900)
        self.assertEqual(out.returncode, 0, f"instalacion fallida: {out.stdout} {out.stderr}")
        self.installed = True
        return out

    def _uninstall(self, expect_gone=True):
        out = run([str(self.dir / "unins000.exe"), "/VERYSILENT", "/SUPPRESSMSGBOXES",
                   "/NORESTART"], timeout=600)
        if expect_gone:
            self.assertEqual(out.returncode, 0, f"desinstalacion fallida: {out.stdout}")
            deadline = time.time() + 30
            while time.time() < deadline and (self.dir / "Nega.exe").exists():
                time.sleep(0.5)
        reg_delete()

    def _runtime_python(self):
        return self.dir / "runtime" / "python.exe"

    def _in_runtime(self, code):
        out = run([str(self._runtime_python()), "-c", code], timeout=180)
        return out

    def _assert_install_ok(self):
        self.assertTrue((self.dir / "Nega.exe").is_file(), "falta Nega.exe")
        self.assertTrue((self.dir / "runtime" / "pythonw.exe").is_file(), "falta runtime\\pythonw.exe")
        self.assertTrue((self.dir / "runtime" / "runtime-manifest.json").is_file(),
                        "falta el manifiesto del runtime")
        self.assertFalse((self.dir / ".venv").exists(), "el instalador no debe crear .venv")
        # datos personales del desarrollador: nada fuera de datos\ (que es del usuario)
        offenders = [str(p.relative_to(self.dir)) for p in self.dir.rglob("*")
                     if p.is_file() and p.name in PERSONAL_FILES
                     and "datos" not in p.relative_to(self.dir).parts]
        self.assertEqual(offenders, [], f"datos personales en la instalacion: {offenders}")
        # el runtime funciona solo (sin Python del sistema ni .venv)
        code = (
            "import json,sys;"
            "sys.path.insert(0, r'{root}');"
            "from nega.runtime_env import verify, installed_layout;"
            "r = verify();"
            "print(json.dumps({{'layout': installed_layout(), 'ok': r['ok'], 'errors': r['errors'],"
            "'prefix': sys.prefix}}))"
        ).format(root=self.dir)
        out = self._in_runtime(code)
        self.assertEqual(out.returncode, 0, out.stderr)
        info = json.loads(out.stdout.strip().splitlines()[-1])
        self.assertEqual(info["layout"], "runtime")
        self.assertTrue(info["ok"], info["errors"])
        self.assertNotIn(".venv", info["prefix"].lower())
        # actualizador importable y sin dependencia del entorno de desarrollo
        out = self._in_runtime(
            "import sys; sys.path.insert(0, r'" + str(self.dir) + "');"
            "from nega import updater; print(updater.runtime_env.installed_layout())")
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertEqual(out.stdout.strip().splitlines()[-1], "runtime")


class StandardInstallTests(InstallCase):
    setup = SETUP
    label = "estandar"

    def test_standard_install_and_uninstall(self):
        self._install()
        self._assert_install_ok()
        ok, text = reg_query()
        self.assertTrue(ok, "el instalador debe registrar la entrada de desinstalacion")
        self.assertIn("Nega", text)
        # datos del usuario antes de desinstalar
        (self.dir / "datos").mkdir(exist_ok=True, parents=True)
        (self.dir / "datos" / "config.json").write_text('{"port": 8899, "tema": "oscuro"}',
                                                       encoding="utf-8")
        self._uninstall()
        self.assertFalse((self.dir / "Nega.exe").exists(), "la desinstalacion debe quitar el programa")
        self.assertTrue((self.dir / "datos" / "config.json").is_file(),
                        "la desinstalacion NO debe borrar los datos del usuario")
        ok, _ = reg_query()
        self.assertFalse(ok, "la desinstalacion debe quitar la entrada de Aplicaciones")

    def test_upgrade_in_place_keeps_data_stops_receiver_and_migrates(self):
        """Actualización sobre una instalación existente (mismo AppId y carpeta), como 1.2.0 -> 1.3.1."""
        self._install()
        datos = self.dir / "datos"
        datos.mkdir(exist_ok=True)
        # datos con el formato de 1.2.0: token del móvil en claro, auto_update antiguo en true.
        # "dock": false para que la restauración de barra del instalador no toque la barra de este PC.
        cfg_old = {"port": 8899, "dock": False, "auto_update": True, "island_theme": "mio", "tray_hidden": ["x.exe"]}
        (datos / "config.json").write_text(json.dumps(cfg_old), encoding="utf-8")
        (datos / "devices.json").write_text(json.dumps({"tokenviejo123": {"id": "ab12", "name": "Mi móvil", "added": 1, "last": 1}}),
                                             encoding="utf-8")
        (datos / "Recibidos").mkdir(exist_ok=True)
        (datos / "Recibidos" / "foto.jpg").write_bytes(b"\xff\xd8datos-del-usuario")
        before = {p.relative_to(datos): p.read_bytes() for p in datos.rglob("*") if p.is_file()}
        # un receptor de bandeja "antiguo" en marcha con el python del runtime: el instalador debe pararlo
        fake = subprocess.Popen([str(self.dir / "runtime" / "pythonw.exe"), "-c", "import time; time.sleep(300)",
                                 "-m", "nega.traytap"], creationflags=0x08000000)
        try:
            self._install()
            self.assertIsNotNone(fake.poll(), "el instalador debe cerrar el receptor de bandeja antes de copiar")
        finally:
            if fake.poll() is None:
                fake.kill()
        self._assert_install_ok()
        after = {p.relative_to(datos): p.read_bytes() for p in datos.rglob("*") if p.is_file()}
        self.assertEqual(before, after, "la actualización no debe tocar datos\\")
        self.assertTrue((self.dir / "nega" / "traytap.py").is_file())
        # la configuración antigua se carga y migra con el runtime instalado (sin arrancar NEGA)
        code = ("import json,sys; sys.path.insert(0, r'" + str(self.dir) + "');"
                "from nega.store import Store; s = Store();"
                "print(json.dumps({'port': s.config['port'], 'auto': s.config['auto_update'], 'theme': s.config.get('island_theme'),"
                "'hidden': s.config.get('tray_hidden'), 'tray_real': s.config.get('tray_real_icons', True),"
                "'dev': s.check('tokenviejo123') is not None}))")
        out = self._in_runtime(code)
        self.assertEqual(out.returncode, 0, out.stderr)
        info = json.loads(out.stdout.strip().splitlines()[-1])
        self.assertEqual(info["port"], 8899)
        self.assertEqual(info["theme"], "mio")
        self.assertEqual(info["hidden"], ["x.exe"])
        self.assertFalse(info["auto"], "desde 1.3 las actualizaciones se instalan cuando el usuario lo pide")
        self.assertTrue(info["tray_real"])
        self.assertTrue(info["dev"], "el móvil vinculado sigue valiendo (su token se pasa a hash)")
        dev_txt = (datos / "devices.json").read_text(encoding="utf-8")
        self.assertNotIn("tokenviejo123", dev_txt, "el token en claro se sustituye por su hash")
        # desinstalar y reinstalar conserva los datos
        self._uninstall()
        self.assertTrue((datos / "config.json").is_file())
        self._install()
        self.assertEqual((datos / "Recibidos" / "foto.jpg").read_bytes(), b"\xff\xd8datos-del-usuario")
        self.assertEqual(json.loads((datos / "config.json").read_text(encoding="utf-8"))["port"], 8899)


class PerfInstallTests(InstallCase):
    setup = SETUP_PERF
    label = "perf"

    def test_perf_install_and_uninstall(self):
        self._install()
        self._assert_install_ok()
        # misma estrategia de runtime que la estandar: sin .venv, mismo manifiesto
        manifest = json.loads((self.dir / "runtime" / "runtime-manifest.json").read_text(encoding="utf-8-sig"))
        self.assertTrue(manifest.get("requirements_sha256"))
        self.assertTrue(manifest.get("packages"))
        self._uninstall()


class LegacyMigrationTests(InstallCase):
    setup = SETUP
    label = "migracion"

    def test_migration_from_previous_install(self):
        old = self.tmp / "Nega-vieja"
        (old / "datos").mkdir(parents=True)
        (old / "datos" / "config.json").write_text('{"port": 8765, "nombre": "mi pc"}', encoding="utf-8")
        (old / "datos" / "devices.json").write_text('[{"id": "movil-viejo"}]', encoding="utf-8")
        (old / "Nega.exe").write_bytes(b"MZ")
        (old / "nega").mkdir()
        (old / "nega" / "__init__.py").write_text("", encoding="utf-8")

        self._install(f"/MIGRARDE={old}")
        self._assert_install_ok()
        config = self.dir / "datos" / "config.json"
        self.assertTrue(config.is_file(), "la migracion debe traer los datos de la version anterior")
        self.assertIn("mi pc", config.read_text(encoding="utf-8"))
        self.assertTrue((self.dir / "datos" / "devices.json").is_file())
        self.assertFalse((old / "Nega.exe").exists(), "los archivos del producto anterior se retiran")
        self.assertTrue((old / "datos" / "config.json").is_file(),
                        "los datos originales se conservan como red de seguridad")
        backups = list((Path(os.environ["LOCALAPPDATA"]) / "Nega" / "backups").glob("datos-anterior-*.zip"))
        self.assertTrue(backups, "la migracion debe dejar una copia de seguridad en zip")
        self._uninstall()


if __name__ == "__main__":
    unittest.main()

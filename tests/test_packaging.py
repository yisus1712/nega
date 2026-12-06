"""Empaquetado de Nega: instaladores, runtime autonomo y actualizador.

Cubre los puntos de la fase 3D que se pueden comprobar sin compilar instaladores:
configuracion comun, ausencia de `.venv` y de datos personales en el paquete,
deteccion y verificacion del runtime autonomo, compatibilidad de dependencias en
las actualizaciones y el script de migracion desde una instalacion anterior
temporales (nunca sobre la instalacion real).
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPTS = ROOT / "scripts"
CFG = json.loads((SCRIPTS / "packaging.json").read_text(encoding="utf-8"))
ISCC = SCRIPTS / "Nega.iss"
PERF_ISS = SCRIPTS / "Nega-perf.iss"

if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from nega import runtime_env, updater  # noqa: E402  (despues de ajustar sys.path)


def _make_pth(path, lines):
    path.write_text("\r\n".join(lines) + "\r\n", encoding="ascii")


def fake_install(base, runtime=True, venv=True, manifest=True, modules=None, pth_lines=None):
    """Instalacion falsa en una carpeta temporal (nunca datos reales)."""
    base = Path(base)
    (base / "nega").mkdir(parents=True, exist_ok=True)
    (base / "nega" / "__init__.py").write_text('__version__ = "1.2.0"\n', encoding="utf-8")
    if venv:
        (base / ".venv" / "Scripts").mkdir(parents=True, exist_ok=True)
        (base / ".venv" / "Scripts" / "python.exe").write_bytes(b"")
        (base / ".venv" / "Scripts" / "pythonw.exe").write_bytes(b"")
    if not runtime:
        return base
    rt = base / "runtime"
    rt.mkdir(parents=True, exist_ok=True)
    (rt / "python.exe").write_bytes(b"")
    (rt / "pythonw.exe").write_bytes(b"")
    lines = pth_lines if pth_lines is not None else [
        ".", "..", "Lib", "DLLs", "Lib\\site-packages", "import site"]
    _make_pth(rt / "3.14t._pth", lines)
    sp = rt / "Lib" / "site-packages"
    sp.mkdir(parents=True, exist_ok=True)
    for mod in (modules if modules is not None else runtime_env.REQUIRED_MODULES):
        (sp / mod).mkdir(exist_ok=True)
        (sp / mod / "__init__.py").write_text("", encoding="utf-8")
    req = base / "requirements.txt"
    if not req.exists():
        req.write_text("aiohttp\npsutil\n", encoding="utf-8")
    if manifest:
        data = {
            "schema": 1,
            "python": "3.14.0",
            "pythonTag": "python314",
            "requirements_sha256": runtime_env._sha256(req),
            "packages": sorted(runtime_env.REQUIRED_MODULES),
            "modules": list(runtime_env.REQUIRED_MODULES),
            "built": "2026-12-06T00:00:00",
        }
        (rt / runtime_env.MANIFEST_NAME).write_text(json.dumps(data), encoding="utf-8")
    return base


class PackagingConfigTests(unittest.TestCase):
    """Punto 4 y 5: una sola fuente de configuracion para las dos variantes."""

    def test_required_app_files_exist(self):
        # node_modules no está en el repositorio: lo crea «npm install» al compilar, y
        # build-setup.ps1 ya comprueba que exista antes de empaquetar. En una copia recién
        # clonada (GitHub Actions) se omite.
        have_nm = (ROOT / "isla" / "node_modules").is_dir()
        missing = [f for f in CFG["requiredFiles"]
                   if (have_nm or "/node_modules/" not in f)
                   and not (ROOT / f.replace("/", os.sep)).is_file()]
        self.assertEqual(missing, [], f"faltan archivos obligatorios: {missing}")

    def test_variants_share_appid_and_runtime(self):
        self.assertIn("appId", CFG)
        self.assertTrue(CFG["appId"].strip())
        for name in ("standard", "perf", "release-candidate", "release-candidate-perf"):
            self.assertIn(name, CFG["variants"])
            self.assertTrue(CFG["variants"][name]["outputBaseName"])

    def test_perf_iss_reuses_common_installer(self):
        perf = PERF_ISS.read_text(encoding="utf-8-sig")
        self.assertIn('#include "Nega.iss"', perf)
        self.assertNotIn("[Files]", perf, "la variante perf no debe tener su propia lista de archivos")
        self.assertNotIn("[Setup]", perf)

    def test_no_venv_is_packaged(self):
        for iss in (ISCC, PERF_ISS):
            text = iss.read_text(encoding="utf-8-sig")
            for line in text.splitlines():
                if line.strip().lower().startswith("source:"):
                    self.assertNotIn(".venv", line.lower(), f"{iss.name} empaqueta .venv: {line}")

    def test_installer_uses_bundled_runtime(self):
        text = ISCC.read_text(encoding="utf-8-sig")
        self.assertIn(r"runtime\*", text)
        self.assertIn('DestDir: "{app}\\runtime"', text)
        self.assertIn("UsePreviousAppDir=no", text)

    def test_installer_has_no_personal_paths(self):
        for name in ("Nega.iss", "Nega-perf.iss", "packaging.json"):
            text = (SCRIPTS / name).read_text(encoding="utf-8-sig")
            self.assertNotIn("D:\\APP", text, f"{name} contiene una ruta personal")
            self.assertNotIn("C:\\Users", text, f"{name} contiene una ruta personal")

    def test_updater_and_launcher_do_not_need_venv(self):
        upd = (ROOT / "nega" / "updater.py").read_text(encoding="utf-8")
        self.assertNotIn("pip install", upd, "el actualizador no debe instalar dependencias")
        self.assertNotIn(".venv", upd, "el actualizador no debe depender de .venv")
        self.assertIn("from nega.runtime_env import verify", upd)

    def test_package_has_no_personal_data(self):
        # Inventario de lo que empaqueta el .iss (mismas carpetas y exclusiones)
        forbidden_names = {"config.json", "devices.json", "lan-key.pem", "lan-cert.pem",
                          "mascot_history.json", "nega_stderr.txt", "taskbar.log"}
        offenders = []
        for d in ("nega", "web", "scripts", "isla"):
            base = ROOT / d
            if not base.is_dir():
                continue
            for p in base.rglob("*"):
                if "__pycache__" in p.parts or p.suffix in (".pyc", ".pyo"):
                    continue
                if p.is_file() and p.name in forbidden_names:
                    offenders.append(str(p.relative_to(ROOT)))
        self.assertEqual(offenders, [], f"datos personales dentro del paquete: {offenders}")

    def test_install_deletes_old_venv_and_legacy_leftovers(self):
        text = ISCC.read_text(encoding="utf-8-sig")
        self.assertIn(r'Name: "{app}\.venv"', text)
        self.assertIn(r'Name: "{app}\puente"', text)
        self.assertIn('Puente.exe', text)

    def test_installer_stops_tray_receiver(self):
        # el receptor de bandeja usa el pythonw del runtime: hay que pararlo antes de copiar archivos
        text = ISCC.read_text(encoding="utf-8-sig")
        self.assertIn(r"-m\s+nega\.traytap", text)

    def test_build_script_refuses_to_overwrite(self):
        script = (SCRIPTS / "build-setup.ps1").read_text(encoding="utf-8-sig")
        self.assertIn("-Force", script)
        self.assertIn("no se sobrescribe", script)
        self.assertIn("packaging.json", script)
        self.assertIn("requiredRuntimeModules", script)


class RuntimeEnvTests(unittest.TestCase):
    """Puntos 1, 2 y 3: runtime autonomo, sin .venv y sin el Python del sistema."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-rt-"))

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_detects_bundled_runtime(self):
        base = fake_install(self.tmp / "inst", venv=False)
        info = runtime_env.verify(base)
        self.assertTrue(info["ok"], info["errors"])
        self.assertEqual(info["layout"], "runtime")
        self.assertTrue(info["python"].lower().endswith("pythonw.exe"))

    def test_no_runtime_and_no_venv_is_refused(self):
        base = fake_install(self.tmp / "inst", runtime=False, venv=False)
        self.assertEqual(runtime_env.installed_layout(base), "none")
        old_root = updater.APP_ROOT
        try:
            updater.APP_ROOT = base
            out = updater.apply(port=8765, cfg={})
        finally:
            updater.APP_ROOT = old_root
        self.assertFalse(out["ok"])
        self.assertIn("runtime", out["error"].lower())

    def test_venv_only_is_detected_as_development(self):
        base = fake_install(self.tmp / "inst", runtime=False, venv=True)
        self.assertEqual(runtime_env.installed_layout(base), "venv")
        info = runtime_env.verify(base)
        self.assertFalse(info["ok"])
        self.assertTrue(any(".venv" in w for w in info["warnings"]))

    def test_missing_dependency_fails_verify(self):
        base = fake_install(self.tmp / "inst", venv=False,
                            modules=[m for m in runtime_env.REQUIRED_MODULES if m != "aiohttp"])
        info = runtime_env.verify(base)
        self.assertFalse(info["ok"])
        self.assertTrue(any("aiohttp" in e for e in info["errors"]))

    def test_absolute_pth_is_rejected(self):
        base = fake_install(self.tmp / "inst", venv=False,
                            pth_lines=[".", "C:\\Python314", "Lib\\site-packages"])
        info = runtime_env.verify(base)
        self.assertFalse(info["ok"])
        self.assertTrue(any("absoluta" in e for e in info["errors"]))

    def test_developer_pth_is_rejected(self):
        base = fake_install(self.tmp / "inst", venv=False,
                            pth_lines=[".", ".venv\\Lib\\site-packages", "Lib\\site-packages"])
        info = runtime_env.verify(base)
        self.assertFalse(info["ok"])
        self.assertTrue(any("desarrollador" in e for e in info["errors"]))

    def test_developer_path_helper(self):
        self.assertTrue(runtime_env.developer_path(r"D:\APP\.venv\Scripts\python.exe"))
        self.assertTrue(runtime_env.developer_path(
            r"C:\Users\jesus\AppData\Local\Python\pythoncore-3.14-64\python.exe"))
        self.assertFalse(runtime_env.developer_path(r"runtime\Lib\site-packages"))

    def test_requirements_change_blocks_update(self):
        base = fake_install(self.tmp / "inst", venv=False)
        same = self.tmp / "req-same.txt"
        same.write_text((base / "requirements.txt").read_text(encoding="utf-8"), encoding="utf-8")
        ok, why = runtime_env.update_compatible(same, base)
        self.assertTrue(ok, why)

        other = self.tmp / "req-new.txt"
        other.write_text("aiohttp\npsutil\nnueva-dependencia==1.0\n", encoding="utf-8")
        ok, why = runtime_env.update_compatible(other, base)
        self.assertFalse(ok)
        self.assertIn("instalador", why.lower())

    def test_manifest_missing_blocks_dependency_check(self):
        base = fake_install(self.tmp / "inst", venv=False, manifest=False)
        ok, why = runtime_env.update_compatible(base / "requirements.txt", base)
        self.assertFalse(ok)
        self.assertIn("paquete completo", why.lower())

    def test_update_error_is_reported(self):
        base = fake_install(self.tmp / "inst", venv=False)
        err = base / "datos" / "update-error.json"
        err.parent.mkdir(parents=True, exist_ok=True)
        # el asistente escribe el JSON con BOM (Set-Content de PowerShell 5.1)
        err.write_text(json.dumps({"when": "2026-12-06T10:00:00", "message": "runtime incompleto"}),
                       encoding="utf-8-sig")
        old_root, old_err = updater.APP_ROOT, updater.ERROR_FILE
        try:
            updater.APP_ROOT = base
            updater.ERROR_FILE = err
            st = updater._status()
        finally:
            updater.APP_ROOT, updater.ERROR_FILE = old_root, old_err
        self.assertIn("runtime incompleto", st["lastUpdateError"])
        self.assertIn("2026-12-06", st["lastUpdateError"])


class UpdaterScriptTests(unittest.TestCase):
    """El asistente de actualizacion comprueba el runtime antes de copiar nada."""

    def setUp(self):
        self.script = updater._PS_SCRIPT

    def test_checks_runtime_before_copying(self):
        check = self.script.index("runtime_env import verify")
        copy = self.script.index("# 4. Copiar el código nuevo")
        self.assertLess(check, copy, "la comprobacion del runtime debe ir antes de copiar")

    def test_aborts_with_clear_message(self):
        self.assertIn("Fail-Update", self.script)
        self.assertIn("runtime autonomo de Nega", self.script)
        self.assertIn("update-error.json", self.script)
        self.assertIn("paquete completo de Nega", self.script)

    def test_never_writes_data_folder(self):
        # datos\ solo se toca para update.json / update-error.json / la migracion
        for line in self.script.splitlines():
            low = line.lower()
            if "datos" in low and ("remove-item" in low or "robocopy" in low or "copy-item" in low):
                self.assertTrue(
                    "update.json" in low or "update-error.json" in low,
                    f"el actualizador no debe escribir en datos: {line}")


@unittest.skipUnless(os.name == "nt", "requiere Windows/PowerShell")
class ApplyScriptFailureTests(unittest.TestCase):
    """El asistente de actualizacion avisa y no toca nada si el runtime no vale."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-apply-"))

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_broken_runtime_reports_error_and_copies_nothing(self):
        base = fake_install(self.tmp / "inst", venv=False)  # python.exe vacio: no ejecuta
        stage = self.tmp / "stage"
        (stage / "nega").mkdir(parents=True)
        (stage / "nega" / "__init__.py").write_text('__version__ = "9.9.9"\n', encoding="utf-8")
        (stage / "web" / "phone").mkdir(parents=True)
        (stage / "web" / "phone" / "index.html").write_text("x", encoding="utf-8")
        (stage / "requirements.txt").write_text("aiohttp\npsutil\n", encoding="utf-8")
        ps = self.tmp / "apply.ps1"
        ps.write_text(updater._PS_SCRIPT, encoding="utf-8")

        out = subprocess.run(
            ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ps),
             "-Stage", str(stage), "-AppRoot", str(base), "-MainPid", "999999",
             "-Port", "59999", "-Sha", "deadbeef", "-Tag", "", "-ReopenSettings", "0"],
            capture_output=True, text=True, timeout=180)

        err_file = base / "datos" / "update-error.json"
        self.assertTrue(err_file.is_file(), f"no dejo rastro del fallo: {out.stdout} {out.stderr}")
        msg = json.loads(err_file.read_text(encoding="utf-8-sig"))["message"].lower()
        self.assertTrue("runtime" in msg or "integridad" in msg, msg)
        # el codigo instalado no se toco
        self.assertIn("1.2.0", (base / "nega" / "__init__.py").read_text(encoding="utf-8"))
        self.assertFalse((base / "nega" / "server.py").exists())


@unittest.skipUnless(os.name == "nt", "requiere Windows/PowerShell")
class MigrationTests(unittest.TestCase):
    """Punto 6: actualizacion simulada desde una instalacion anterior."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="nega-mig-"))
        self.old = self.tmp / "Nega-vieja"
        self.new = self.tmp / "Nega"
        (self.old / "datos").mkdir(parents=True)
        (self.old / "datos" / "config.json").write_text('{"port": 8765, "mascota": true}', encoding="utf-8")
        (self.old / "datos" / "devices.json").write_text('[{"id": "movil"}]', encoding="utf-8")
        (self.old / "Nega.exe").write_bytes(b"MZ")
        (self.old / "nega").mkdir()
        (self.old / "nega" / "__init__.py").write_text("", encoding="utf-8")
        (self.old / "unins000.exe").write_bytes(b"MZ")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _run(self, *extra):
        cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass",
               "-File", str(SCRIPTS / "migrate-legacy.ps1"),
               "-From", str(self.old), "-To", str(self.new)] + list(extra)
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        data = {}
        for line in (out.stdout or "").splitlines():
            line = line.strip()
            if line.startswith("{") and line.endswith("}"):
                try:
                    data = json.loads(line)
                except Exception:
                    pass
        return out.returncode, data

    def test_migrates_data_and_removes_old_program_files(self):
        code, data = self._run()
        self.assertEqual(code, 0, data)
        self.assertTrue(data.get("migrated"), data)
        self.assertTrue((self.new / "datos" / "config.json").is_file())
        self.assertEqual((self.new / "datos" / "config.json").read_text(encoding="utf-8"),
                         '{"port": 8765, "mascota": true}')
        self.assertTrue((self.new / "datos" / "devices.json").is_file())
        self.assertFalse((self.old / "Nega.exe").exists())
        self.assertFalse((self.old / "nega").exists())
        # los datos originales no se destruyen
        self.assertTrue((self.old / "datos" / "config.json").is_file())
        backup = data.get("backup") or ""
        self.assertTrue(backup.lower().endswith(".zip") and Path(backup).is_file(), backup)

    def test_keeps_new_data_when_target_already_has_it(self):
        (self.new / "datos").mkdir(parents=True)
        (self.new / "datos" / "config.json").write_text('{"port": 9000}', encoding="utf-8")
        code, data = self._run()
        self.assertEqual(code, 0, data)
        self.assertFalse(data.get("migrated"))
        self.assertEqual((self.new / "datos" / "config.json").read_text(encoding="utf-8"),
                         '{"port": 9000}')
        self.assertTrue((self.old / "Nega.exe").exists(), "sin migrar no se borra nada")

    def test_dry_run_changes_nothing(self):
        code, data = self._run("-DryRun")
        self.assertEqual(code, 0, data)
        self.assertTrue(data.get("dryRun"))
        self.assertFalse(self.new.exists())
        self.assertTrue((self.old / "Nega.exe").exists())
        self.assertTrue((self.old / "datos" / "config.json").is_file())

    def test_same_folder_is_noop(self):
        cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass",
               "-File", str(SCRIPTS / "migrate-legacy.ps1"),
               "-From", str(self.old), "-To", str(self.old)]
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        data = {}
        for line in (out.stdout or "").splitlines():
            if line.strip().startswith("{"):
                data = json.loads(line.strip())
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("misma carpeta", " ".join(data.get("skipped") or []))


if __name__ == "__main__":
    unittest.main()

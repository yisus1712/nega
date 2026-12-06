"""Runtime autónomo de Nega: dónde está, qué contiene y si es fiable.

La instalación de Nega lleva dentro su propio intérprete en `runtime/` y no
necesita ni el Python de Windows ni el `.venv` del desarrollador. Este módulo es
la única fuente de verdad sobre ese runtime: lo usan el actualizador (para
comprobar que una actualización sigue siendo instalable) y las pruebas de
empaquetado.

No importa nada que no sea la biblioteca estándar: debe poder ejecutarse con el
runtime recién instalado, incluso si algún paquete de terceros falta.
"""
import json
import re
from pathlib import Path

MANIFEST_NAME = "runtime-manifest.json"

# Paquetes que Nega importa en tiempo de ejecución (los mismos que verifica
# scripts/prepare-runtime.ps1 al construir el runtime).
REQUIRED_MODULES = (
    "aiohttp",
    "psutil",
    "PIL",
    "segno",
    "comtypes",
    "pycaw",
    "cryptography",
    "numpy",
    "winrt",
)

# Señales de una ruta de desarrollo: nunca deben aparecer dentro del runtime
# empaquetado ni en su fichero ._pth.
_DEV_MARKERS = (
    ".venv",
    "\\appdata\\local\\python",
    "/appdata/local/python",
    "\\appdata\\roaming\\python",
    "site-packages\"\"",
)


def app_root(root=None):
    """Carpeta de la instalación (la que contiene `runtime/`, `nega/` y `datos/`)."""
    if root is not None:
        return Path(root)
    return Path(__file__).resolve().parent.parent


def runtime_dir(root=None):
    return app_root(root) / "runtime"


def manifest(root=None):
    """Contenido de `runtime/runtime-manifest.json`, o None si no existe."""
    try:
        raw = (runtime_dir(root) / MANIFEST_NAME).read_text(encoding="utf-8-sig")
        return json.loads(raw)
    except Exception:
        return None


def runtime_python(root=None, windowed=True):
    """Intérprete del runtime autónomo (no cae al `.venv`)."""
    rt = runtime_dir(root)
    for name in (("pythonw.exe", "python.exe") if windowed else ("python.exe", "pythonw.exe")):
        p = rt / name
        if p.is_file():
            return p
    return None


def installed_layout(root=None):
    """'runtime' si hay runtime autónomo, 'venv' si solo hay entorno de desarrollo."""
    if runtime_python(root) is not None:
        return "runtime"
    if (app_root(root) / ".venv" / "Scripts" / "python.exe").is_file():
        return "venv"
    return "none"


def developer_path(path):
    """True si la ruta delata la máquina del desarrollador."""
    low = str(path).replace("/", "\\").lower()
    return any(m.replace("/", "\\") in low for m in _DEV_MARKERS)


def _pth_files(root=None):
    return sorted(runtime_dir(root).glob("*._pth"))


def _pth_problems(root=None):
    problems = []
    files = _pth_files(root)
    if not files:
        return ["el runtime no tiene fichero ._pth (modo aislado) y podría usar el Python del sistema"]
    for pth in files:
        try:
            lines = pth.read_text(encoding="utf-8", errors="replace").splitlines()
        except Exception as e:  # pragma: no cover - defensivo
            problems.append(f"no se pudo leer {pth.name}: {e}")
            continue
        if "Lib\\site-packages" not in lines and "Lib/site-packages" not in lines:
            problems.append(f"{pth.name} no incluye Lib\\site-packages")
        for line in lines:
            if line.strip().startswith("#") or not line.strip():
                continue
            if Path(line.strip()).is_absolute() or re.match(r"^[a-zA-Z]:", line.strip()):
                problems.append(f"{pth.name} contiene una ruta absoluta: {line.strip()}")
            if developer_path(line):
                problems.append(f"{pth.name} apunta al entorno del desarrollador: {line.strip()}")
    return problems


def missing_modules(root=None):
    """Paquetes requeridos que no están en el site-packages del runtime."""
    sp = runtime_dir(root) / "Lib" / "site-packages"
    if not sp.is_dir():
        return list(REQUIRED_MODULES)
    missing = []
    for mod in REQUIRED_MODULES:
        if (sp / mod).is_dir() or any(sp.glob(f"{mod}-*")):
            continue
        missing.append(mod)
    return missing


def requirements_hash(root=None, requirements_file=None):
    """SHA-256 que el runtime grabó para el requirements.txt con el que se construyó."""
    mt = manifest(root) or {}
    value = mt.get("requirements_sha256")
    if value:
        return str(value)
    if requirements_file and Path(requirements_file).is_file():
        return _sha256(Path(requirements_file))
    return ""


def _sha256(path):
    import hashlib

    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 256), b""):
            h.update(chunk)
    return h.hexdigest()


def verify(root=None, require_manifest=True):
    """Comprueba el runtime autónomo.

    Devuelve {ok, layout, python, errors[], warnings[], manifest}. `ok` es False
    si falta cualquier pieza que Nega necesita para arrancar: el actualizador se
    niega a aplicar nada en ese caso.
    """
    root = app_root(root)
    errors, warnings = [], []
    layout = installed_layout(root)
    py = runtime_python(root)
    if layout == "venv":
        warnings.append(
            "No hay runtime autónomo: se está usando el .venv de desarrollo. "
            "Una instalación normal no debe depender de él."
        )
    if py is None:
        errors.append("falta runtime\\pythonw.exe y runtime\\python.exe")
    mt = manifest(root)
    if mt is None:
        msg = f"falta {MANIFEST_NAME}"
        (errors if require_manifest else warnings).append(msg)
    else:
        if not mt.get("python"):
            warnings.append("el manifiesto del runtime no indica la versión de Python")
        if not mt.get("requirements_sha256"):
            warnings.append("el manifiesto del runtime no trae el hash de requirements.txt")
        if not mt.get("packages"):
            warnings.append("el manifiesto del runtime no lista los paquetes incluidos")
    if py is not None:
        errors.extend(_pth_problems(root))
        missing = missing_modules(root)
        if missing:
            errors.append("faltan paquetes en runtime\\Lib\\site-packages: " + ", ".join(missing))
    if not (root / "nega" / "__init__.py").is_file():
        errors.append("falta nega\\__init__.py")
    return {
        "ok": not errors,
        "layout": layout,
        "python": str(py) if py else "",
        "errors": errors,
        "warnings": warnings,
        "manifest": mt or {},
    }


def update_compatible(staged_requirements, root=None):
    """¿Se puede aplicar una actualización que trae ese requirements.txt?

    Las dependencias van dentro del instalador, no se instalan al actualizar. Si
    el paquete nuevo pide dependencias distintas de las que tiene el runtime, la
    actualización se rechaza y se pide el instalador completo.
    """
    mt = manifest(root) or {}
    expected = str(mt.get("requirements_sha256") or "")
    staged = Path(staged_requirements)
    if not staged.is_file():
        return True, ""
    if not expected:
        return False, (
            "El runtime instalado no tiene manifiesto de dependencias, así que no "
            "puedo comprobar si la actualización encaja. Instala el paquete completo de Nega."
        )
    actual = _sha256(staged)
    if actual != expected:
        return False, (
            "La actualización trae dependencias distintas a las instaladas "
            "(requirements.txt cambió). Las dependencias viajan dentro del instalador: "
            "descarga e instala el paquete completo de Nega."
        )
    return True, ""

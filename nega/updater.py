"""Actualizaciones automáticas desde GitHub.

Nega mira las Releases publicadas de su repositorio en GitHub (canal estable y,
si se elige, beta). Solo una release con versión mayor que la instalada cuenta
como actualización: un commit suelto en `main` ya no avisa a nadie. Al aplicarla
se descarga el instalador de la release, se comprueba su SHA-256 con el que
publica GitHub y se ejecuta en silencio sobre la misma carpeta; si la release no
trae instalador se usa el código fuente como último recurso. La carpeta `datos/`
no se toca nunca.

El repositorio se deduce del remoto `origin` del propio proyecto, así que basta
con subirlo a GitHub: no hay que configurar nada.
"""
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

from . import __version__ as VERSION
from . import runtime_env
from .paths import DATA_DIR

APP_ROOT = Path(__file__).resolve().parent.parent
STATE_FILE = DATA_DIR / "update.json"
ERROR_FILE = DATA_DIR / "update-error.json"
TMP_DIR = Path(tempfile.gettempdir()) / "nega-update"

API = "https://api.github.com"
UA = "Nega-Updater"
_TRACKED_DIRS = ("nega", "web", "scripts")
_ISLA_FILES = ("main.js", "preload.js", "index.html", "island.js", "island.css", "package.json")
_ROOT_FILES = ("Nega.exe", "nega.ico", "LEEME.md", "README.md", "requirements.txt")

_lock = threading.Lock()
_cache = None
_cache_ts = 0.0
_cache_repo = None
_applying = False
_last_error = ""


# ---------------------------------------------------------------- utilidades
def _now():
    return time.time()


def _api(path, timeout=8):
    req = urllib.request.Request(API + path, headers={
        "User-Agent": UA, "Accept": "application/vnd.github+json"})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read().decode("utf-8", "replace"))
    except urllib.error.HTTPError as e:
        if e.code in (403, 404, 409):   # sin permiso, no existe o límite de peticiones
            return None
        raise
    except Exception:
        return None


def _ver(text):
    """Clave de orden semver: 'v1.2.3' -> (1, 2, 3, 1, 0, 0); '1.3.0-beta.2' -> (1, 3, 0, 0, 1, 2).

    Una prerelease va antes que la estable del mismo número y entre ellas
    alpha < beta < rc (1.3.0-beta.2 < 1.3.0-rc.1 < 1.3.0)."""
    t = str(text or "").strip().lower()[:40]
    m = re.match(r"v?(\d+)(?:\.(\d+))?(?:\.(\d+))?(.*)$", t)
    if not m:
        return (0, 0, 0, 0, 0, 0)
    major, minor, patch = (int(x or 0) for x in m.group(1, 2, 3))
    pre = re.match(r"[-.+]?(alpha|a|beta|b|pre|rc)\.?(\d*)", m.group(4) or "")
    if not pre:
        return (major, minor, patch, 1, 0, 0)
    kind = {"alpha": 0, "a": 0, "beta": 1, "b": 1, "pre": 1, "rc": 2}[pre.group(1)]
    return (major, minor, patch, 0, kind, int(pre.group(2) or 0))


def _load_state():
    try:
        return json.loads(STATE_FILE.read_text(encoding="utf-8"))
    except Exception:
        return {}


def _last_update_error():
    """Último fallo de actualización que dejó el asistente (si quedó alguno)."""
    try:
        data = json.loads(ERROR_FILE.read_text(encoding="utf-8-sig"))
    except Exception:
        return ""
    msg = str(data.get("message") or "").strip()
    when = str(data.get("when") or "").strip()
    if not msg:
        return ""
    return f"{msg} ({when})" if when else msg


def clear_update_error():
    try:
        ERROR_FILE.unlink()
    except Exception:
        pass


def _save_state(**kw):
    st = _load_state()
    st.update(kw)
    try:
        STATE_FILE.parent.mkdir(parents=True, exist_ok=True)
        STATE_FILE.write_text(json.dumps(st, ensure_ascii=False, indent=2), encoding="utf-8")
    except Exception:
        pass


def repo_slug(cfg=None):
    """'usuario/repo' desde la config o desde el remoto git del proyecto."""
    global _cache_repo
    custom = str((cfg or {}).get("update_repo") or "").strip()
    if re.fullmatch(r"[\w.-]+/[\w.-]+", custom):
        return custom
    if _cache_repo:
        return _cache_repo
    try:
        out = subprocess.run(
            ["git", "-C", str(APP_ROOT), "remote", "get-url", "origin"],
            capture_output=True, text=True, timeout=5,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        url = (out.stdout or "").strip()
        m = re.search(r"github\.com[:/]+([\w.-]+/[\w.-]+?)(?:\.git)?$", url)
        if m:
            _cache_repo = m.group(1)
    except Exception:
        pass
    return _cache_repo


def _status(**kw):
    base = {
        "configured": bool(kw.pop("configured", True)),
        "available": False, "count": 0, "files": [], "kind": "", "latest": "",
        "notes": "", "sha": "", "url": "", "repo": repo_slug(),
        "appRoot": str(APP_ROOT), "sameRoot": False,
        "auto": False, "autoDelay": 60, "version": VERSION, "channel": "stable", "phase": "",
        "checkedAt": _now(), "applying": _applying, "lastError": _last_error,
        "lastUpdateError": _last_update_error(),
        "runtime": runtime_env.installed_layout(APP_ROOT),
    }
    base.update(kw)
    return base


def cached_status():
    with _lock:
        if _cache is not None:
            out = dict(_cache)
            out["applying"] = _applying
            return out
    return _status(configured=False, checkedAt=0)


def init(cfg=None):
    """Primera comprobación del arranque (en segundo plano)."""
    return check(cfg, force=True)


# ---------------------------------------------------------------- comprobar
def _channel(cfg):
    return "beta" if str((cfg or {}).get("update_channel") or "").strip().lower() == "beta" else "stable"


def _installer_asset(rel):
    """El instalador de la release (Nega-Setup*.exe) con su SHA-256 publicado."""
    for a in (rel or {}).get("assets") or []:
        name = str(a.get("name") or "")
        if re.fullmatch(r"Nega-Setup[\w.-]*\.exe", name, re.I) and a.get("browser_download_url"):
            dig = str(a.get("digest") or "")
            sha = dig.split(":", 1)[1].lower() if dig.lower().startswith("sha256:") else ""
            return {"name": name, "url": a["browser_download_url"], "size": int(a.get("size") or 0),
                    "sha256": sha if re.fullmatch(r"[0-9a-f]{64}", sha) else ""}
    return None


def latest_release(repo, channel="stable"):
    """La release publicada más alta del canal (las beta solo si el canal es beta)."""
    data = _api(f"/repos/{repo}/releases?per_page=20")
    if not isinstance(data, list):
        return None
    best = None
    for rel in data:
        if not isinstance(rel, dict) or rel.get("draft"):
            continue
        if rel.get("prerelease") and channel != "beta":
            continue
        tag = str(rel.get("tag_name") or "")
        if not tag:
            continue
        if best is None or _ver(tag) > _ver(best.get("tag_name")):
            best = rel
    return best


def check(cfg=None, force=False, max_age=900):
    """Mira si hay una release nueva en GitHub. Cachea el resultado 15 minutos."""
    global _cache, _cache_ts, _last_error
    now = _now()
    with _lock:
        if not force and _cache is not None and (now - _cache_ts) < max_age:
            out = dict(_cache)
            out["applying"] = _applying
            return out

    cfg = cfg or {}
    auto = bool(cfg.get("auto_update", False))
    delay = int(cfg.get("auto_update_delay", 60) or 60)
    channel = _channel(cfg)
    repo = repo_slug(cfg)
    if not repo:
        st = _status(configured=False, available=False, auto=auto, autoDelay=delay, channel=channel,
                     lastError="Todavía no hay un repositorio de actualizaciones configurado.")
        st["files"] = ["Configura 'update_repo' en los ajustes"]
    else:
        st = _status(repo=repo, auto=auto, autoDelay=delay, channel=channel)
        try:
            rel = latest_release(repo, channel)
            if rel is None:
                st["lastError"] = _last_error = "No pude consultar las versiones publicadas en GitHub."
            else:
                tag = str(rel.get("tag_name") or "")
                asset = _installer_asset(rel)
                st["latest"] = tag
                if _ver(tag) > _ver(VERSION):
                    notes = str(rel.get("body") or "").strip()
                    st.update({
                        "available": True, "count": 1, "kind": "release",
                        "prerelease": bool(rel.get("prerelease")),
                        "name": str(rel.get("name") or tag)[:120],
                        "published": str(rel.get("published_at") or ""),
                        "notes": notes[:4000],
                        "url": str(rel.get("html_url") or f"https://github.com/{repo}/releases/tag/{tag}"),
                        "asset": asset or {},
                        "verifiable": bool(asset and asset.get("sha256")),
                    })
                    st["files"] = [notes[:400] or st["url"]]
                _last_error = ""
                st["lastError"] = ""
        except Exception as e:
            _last_error = str(e)[:200]
            st["lastError"] = _last_error

    with _lock:
        _cache = st
        _cache_ts = now
    return dict(st)


def should_notify(st):
    """True una sola vez por versión: no se repite el aviso al reiniciar Nega."""
    if not st.get("available"):
        return False
    tag = str(st.get("latest") or "")
    if not tag or _load_state().get("notified") == tag:
        return False
    _save_state(notified=tag)
    return True


# ---------------------------------------------------------------- descargar y aplicar
_PS_SCRIPT = r'''param(
  [Parameter(Mandatory=$true)][string]$Stage,
  [Parameter(Mandatory=$true)][string]$AppRoot,
  [Parameter(Mandatory=$true)][int]$MainPid,
  [Parameter(Mandatory=$true)][int]$Port,
  [string]$Sha = '',
  [string]$Tag = '',
  [int]$ReopenSettings = 1
)
$ErrorActionPreference = "Continue"
$log = Join-Path $env:TEMP "nega-update.log"
"$(Get-Date -Format o) | inicio stage=$Stage app=$AppRoot sha=$Sha" | Set-Content -Path $log -Encoding UTF8

function Log($m) { "$(Get-Date -Format o) | $m" | Add-Content -Path $log -Encoding UTF8 }

# Deja el motivo del fallo donde Nega lo pueda leer y volver a abrir la app.
function Fail-Update($msg) {
  Log ("ERROR: " + $msg)
  try {
    $dir = Join-Path $AppRoot "datos"
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    @{ when = (Get-Date -Format o); message = $msg; sha = $Sha } | ConvertTo-Json |
      Set-Content -Path (Join-Path $dir "update-error.json") -Encoding UTF8
  } catch { Log "no pude escribir update-error.json" }
  Relanzar
  exit 1
}

$script:relanzado = $false
function Relanzar {
  if ($script:relanzado) { return }
  $script:relanzado = $true
  $exePath = Join-Path $AppRoot "Nega.exe"
  $argsList = @("--sin-panel")
  if ($ReopenSettings -eq 1) { $argsList += "--abrir-ajustes" }
  if (Test-Path $exePath) {
    try { Start-Process -FilePath $exePath -ArgumentList $argsList -WorkingDirectory $AppRoot; Log "relanzado exe" }
    catch { Log ("no pude relanzar el exe: " + $_) }
  } else {
    $pyw = Join-Path $AppRoot "runtime\pythonw.exe"
    if (Test-Path $pyw) {
      Start-Process -FilePath $pyw -ArgumentList (@("-m", "nega") + $argsList) -WorkingDirectory $AppRoot -WindowStyle Hidden
      Log "relanzado python"
    } else { Log "no hay ejecutable que relanzar" }
  }
}

# 1. Esperar a que el proceso principal termine (así devuelve la barra de Windows)
for ($i = 0; $i -lt 40; $i++) {
  if (-not (Get-Process -Id $MainPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}

# 2. Cerrar solo procesos propios de Nega dentro de AppRoot (nunca procesos ajenos)
$prefix = ($AppRoot.TrimEnd('\') + '\').ToLowerInvariant()
Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | ForEach-Object {
  $exe = if ($_.ExecutablePath) { $_.ExecutablePath.ToLowerInvariant() } else { "" }
  $cl = if ($_.CommandLine) { $_.CommandLine.ToLowerInvariant() } else { "" }
  $isOwn = $false
  if ($exe -eq ($prefix + "nega.exe")) { $isOwn = $true }
  elseif ($exe -eq ($prefix + "isla\node_modules\electron\dist\electron.exe") -and $cl -match "--port=") { $isOwn = $true }
  elseif (($exe -eq ($prefix + "runtime\python.exe") -or $exe -eq ($prefix + "runtime\pythonw.exe")) -and $cl -match "-m\s+nega") { $isOwn = $true }
  if ($isOwn -and $_.ProcessId -ne $PID) {
    try { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue } catch {}
  }
}
$pyRestore = Join-Path $AppRoot "runtime\pythonw.exe"
if (Test-Path $pyRestore) {
  try { Start-Process -FilePath $pyRestore -ArgumentList @("-m","nega.watchdog","--restore-now") -WorkingDirectory $AppRoot -WindowStyle Hidden -Wait } catch {}
}

# 3. Esperar a que el puerto quede libre
for ($i = 0; $i -lt 40; $i++) {
  $busy = $false
  try {
    $c = New-Object System.Net.Sockets.TcpClient
    $ar = $c.BeginConnect("127.0.0.1", $Port, $null, $null)
    if ($ar.AsyncWaitHandle.WaitOne(120, $false)) { $busy = $c.Connected }
    $c.Close()
  } catch {}
  if (-not $busy) { break }
  Start-Sleep -Milliseconds 250
}
Start-Sleep -Milliseconds 400

# 3b. Comprobar el runtime instalado y que el paquete encaja con él, ANTES de
#     tocar nada. Las dependencias viajan dentro del instalador: si cambian, la
#     actualización se rechaza y se pide el instalador completo (nunca se
#     instalan paquetes a mano en la máquina del usuario).
$rtPy = Join-Path $AppRoot "runtime\python.exe"
if (-not (Test-Path $rtPy)) {
  Fail-Update ("No encuentro el runtime autonomo de Nega en " + (Join-Path $AppRoot "runtime") + ". Instala el paquete completo de Nega.")
}
$env:NEGA_APP_ROOT = $AppRoot
$env:NEGA_STAGE_REQ = (Join-Path $Stage "requirements.txt")
$checkJson = & $rtPy -c "import json,os,sys; sys.path.insert(0, os.environ['NEGA_APP_ROOT']); from nega.runtime_env import verify, update_compatible; r = verify(); ok, msg = update_compatible(os.environ['NEGA_STAGE_REQ']); print(json.dumps({'ok': r['ok'], 'errors': r['errors'], 'warnings': r['warnings'], 'compat': ok, 'reason': msg}))" 2>&1
$code = $LASTEXITCODE
Log ("comprobacion runtime: " + ($checkJson -join ' '))
if ($code -ne 0) {
  Fail-Update ("El runtime instalado no supera la comprobacion de integridad: " + ($checkJson -join ' '))
}
try { $check = ($checkJson -join '') | ConvertFrom-Json } catch { Fail-Update "No pude interpretar la comprobacion del runtime." }
if (-not $check.ok) { Fail-Update ("Runtime incompleto: " + ($check.errors -join '; ')) }
if (-not $check.compat) { Fail-Update $check.reason }
foreach ($w in @($check.warnings)) { if ($w) { Log ("aviso: " + $w) } }

try {
# 4. Copiar el código nuevo (datos\ se queda como está)
foreach ($dir in @("nega", "web", "scripts")) {
  $s = Join-Path $Stage $dir
  $d = Join-Path $AppRoot $dir
  if (Test-Path $s) {
    robocopy $s $d /MIR /NFL /NDL /NJH /NJS /NP /R:4 /W:1 /XD __pycache__ /XF *.pyc *.pyo | Out-Null
    Log "copiado $dir ($LASTEXITCODE)"
  }
}
$pyCache = Join-Path $AppRoot "nega\__pycache__"
if (Test-Path $pyCache) { Remove-Item -Recurse -Force $pyCache -ErrorAction SilentlyContinue }

$islaDst = Join-Path $AppRoot "isla"
New-Item -ItemType Directory -Force -Path $islaDst | Out-Null
Get-ChildItem -Path (Join-Path $Stage "isla") -File -ErrorAction SilentlyContinue | ForEach-Object {
  Copy-Item -Force $_.FullName (Join-Path $islaDst $_.Name)
}
foreach ($f in @("Nega.exe", "nega.ico", "LEEME.md", "README.md", "requirements.txt")) {
  $sf = Join-Path $Stage $f
  if (Test-Path $sf) { Copy-Item -Force $sf (Join-Path $AppRoot $f) }
}

# 5. Verificar que lo copiado es Nega completo y que el runtime sigue entero
$faltan = @()
foreach ($rel in @("nega\__init__.py", "nega\server.py", "web\phone\index.html", "isla\main.js")) {
  if (-not (Test-Path (Join-Path $AppRoot $rel))) { $faltan += $rel }
}
if ($faltan.Count -gt 0) { throw ("la actualizacion dejo archivos sin copiar: " + ($faltan -join ', ')) }
$post = & $rtPy -c "import json,os,sys; sys.path.insert(0, os.environ['NEGA_APP_ROOT']); from nega.runtime_env import verify; print(json.dumps(verify()))" 2>&1
Log ("comprobacion posterior: " + ($post -join ' '))
if ($LASTEXITCODE -ne 0) { throw "el runtime dejo de responder tras la actualizacion" }

# 6. Guardar la versión aplicada (si no, volvería a actualizarse en bucle)
$stateFile = Join-Path $AppRoot "datos\update.json"
try {
  New-Item -ItemType Directory -Force -Path (Split-Path $stateFile) | Out-Null
  @{ sha = $Sha; tag = $Tag; applied = (Get-Date -Format o) } | ConvertTo-Json | Set-Content -Path $stateFile -Encoding UTF8
  Remove-Item -Force (Join-Path $AppRoot "datos\update-error.json") -EA 0
} catch { Log "no pude guardar update.json" }

} catch {
  Log ("fallo durante la actualización: " + $_)
  $msg = "La actualización no se completó: " + $_.Exception.Message
  try {
    $dir = Join-Path $AppRoot "datos"
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    @{ when = (Get-Date -Format o); message = $msg; sha = $Sha } | ConvertTo-Json |
      Set-Content -Path (Join-Path $dir "update-error.json") -Encoding UTF8
  } catch {}
} finally {
  # pase lo que pase, Nega vuelve a abrirse sola
  Relanzar
}

# 8. Limpieza
Remove-Item -Recurse -Force $Stage -ErrorAction SilentlyContinue
Remove-Item -Force $PSCommandPath -ErrorAction SilentlyContinue
'''


def _log_note(msg):
    """Deja una línea en %TEMP%\nega-update\apply.log para diagnosticar fallos."""
    try:
        TMP_DIR.mkdir(parents=True, exist_ok=True)
        with open(TMP_DIR / "apply.log", "a", encoding="utf-8") as f:
            f.write(f"{time.strftime('%Y-%m-%dT%H:%M:%S')} | {msg}\n")
    except Exception:
        pass


def _download(url, dest, timeout=120):
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=timeout) as r, open(dest, "wb") as f:
        shutil.copyfileobj(r, f)


def _stage(zip_path):
    """Extrae el zip y devuelve la carpeta raíz del proyecto dentro de él."""
    out = TMP_DIR / "stage"
    if out.exists():
        shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(zip_path) as z:
        for member in z.namelist():
            if member.startswith("/") or ".." in member.replace("\\", "/").split("/"):
                raise RuntimeError("Zip no válido")
        z.extractall(out)
    roots = [p for p in out.iterdir() if p.is_dir()]
    root = roots[0] if len(roots) == 1 else out
    if not (root / "nega" / "__init__.py").is_file() or not (root / "web" / "phone" / "index.html").is_file():
        raise RuntimeError("El zip no parece Nega (falta nega/ o web/)")
    return root


def _sha256(path):
    import hashlib
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def _download_retry(url, dest, tries=3, progress=None):
    """Descarga con reintentos (espera creciente). Devuelve el error final o ''."""
    err = ""
    for i in range(tries):
        try:
            if progress:
                progress(f"Descargando (intento {i + 1} de {tries})…")
            _download(url, dest, timeout=300)
            return ""
        except Exception as e:
            err = str(e)[:200]
            _log_note(f"descarga fallida ({i + 1}/{tries}): {err}")
            time.sleep(2 * (i + 1))
    return err or "la descarga falló"


def _set_phase(msg):
    with _lock:
        if _cache is not None:
            _cache["phase"] = msg


def _spawn_detached(cmd, cwd):
    flags = 0x08000000 | 0x00000200 | 0x01000000  # NO_WINDOW | NEW_GROUP | BREAKAWAY
    try:
        fo = open(TMP_DIR / "apply.out.log", "w", encoding="utf-8", errors="replace")
        fe = open(TMP_DIR / "apply.err.log", "w", encoding="utf-8", errors="replace")
    except OSError:
        fo = fe = subprocess.DEVNULL
    streams = {"stdin": subprocess.DEVNULL, "stdout": fo, "stderr": fe}
    try:
        subprocess.Popen(cmd, cwd=str(cwd), creationflags=flags, close_fds=True, **streams)
    except OSError as e:
        _log_note(f"breakaway no permitido ({e}); reintento sin él")
        subprocess.Popen(cmd, cwd=str(cwd), creationflags=0x08000000 | 0x00000200,
                         close_fds=True, **streams)


def _apply_installer(asset, tag):
    """Baja el instalador, comprueba su SHA-256 y lo lanza en silencio sobre APP_ROOT."""
    if not asset.get("sha256"):
        raise RuntimeError("La release no publica la huella SHA-256 del instalador: no se instala nada sin verificar.")
    name = re.sub(r"[^\w.-]", "_", asset["name"])
    dest = TMP_DIR / name
    err = _download_retry(asset["url"], dest, progress=_set_phase)
    if err:
        raise RuntimeError(f"No se pudo descargar el instalador: {err}")
    if asset.get("size") and dest.stat().st_size != asset["size"]:
        dest.unlink(missing_ok=True)
        raise RuntimeError("El instalador descargado no tiene el tamaño publicado.")
    _set_phase("Comprobando la integridad (SHA-256)…")
    got = _sha256(dest)
    if got != asset["sha256"]:
        dest.unlink(missing_ok=True)
        raise RuntimeError("La huella SHA-256 del instalador no coincide con la publicada: descarga descartada.")
    _log_note(f"instalador {name} verificado ({got})")
    _set_phase("Instalando…")
    cmd = [str(dest), "/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-",
           f"/DIR={APP_ROOT}", "/NEGAUPDATE=1", f"/LOG={TMP_DIR / 'install.log'}"]
    _spawn_detached(cmd, TMP_DIR)


def apply(port, cfg=None, reopen_settings=True):
    """Descarga la versión nueva y la instala (instalador verificado; zip como último recurso)."""
    global _applying, _last_error
    with _lock:
        if _applying:
            return {"ok": True, "updating": True}
    layout = runtime_env.installed_layout(APP_ROOT)
    if layout == "none":
        return {"ok": False, "error": (
            "No encuentro el runtime autonomo de Nega (runtime\\python.exe). "
            "Esta copia no se puede actualizar: instala el paquete completo de Nega.")}
    cfg = cfg or {}
    st = check(cfg, force=True)
    if not st.get("available"):
        return {"ok": False, "error": st.get("lastError") or "No hay ninguna actualización disponible"}
    repo = st.get("repo")
    tag = str(st.get("latest") or "")
    asset = st.get("asset") or {}
    with _lock:
        _applying = True
    try:
        TMP_DIR.mkdir(parents=True, exist_ok=True)
        if asset.get("url"):
            _apply_installer(asset, tag)
            with _lock:
                _last_error = ""
            return {"ok": True, "updating": True, "kind": "installer", "tag": tag}

        # Último recurso: la release no trae instalador -> código fuente de esa etiqueta.
        # GitHub no publica huella del zip de código, así que solo se usa si se activa a mano.
        if not cfg.get("update_allow_source"):
            raise RuntimeError("Esta versión no incluye instalador verificable. Descárgala desde su página de GitHub.")
        url = f"https://codeload.github.com/{repo}/zip/refs/tags/{tag}"
        zip_path = TMP_DIR / "nega.zip"
        err = _download_retry(url, zip_path, progress=_set_phase)
        if err:
            raise RuntimeError(f"No se pudo descargar la actualización: {err}")
        stage = _stage(zip_path)
        ps_path = TMP_DIR / "apply.ps1"
        ps_path.write_text(_PS_SCRIPT, encoding="utf-8")
        cmd = [
            "powershell.exe", "-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass",
            "-File", str(ps_path),
            "-Stage", str(stage),
            "-AppRoot", str(APP_ROOT),
            "-MainPid", str(os.getpid()),
            "-Port", str(int(port)),
            "-Sha", "",
            "-Tag", tag,
            "-ReopenSettings", "1" if reopen_settings else "0",
        ]
        _spawn_detached(cmd, TMP_DIR)
        with _lock:
            _last_error = ""
        return {"ok": True, "updating": True, "kind": "source", "tag": tag}
    except Exception as e:
        _last_error = str(e)[:300]
        _log_note(f"apply: {_last_error}")
        with _lock:
            _applying = False
            if _cache is not None:
                _cache["phase"] = ""
                _cache["lastError"] = _last_error
        return {"ok": False, "error": _last_error}

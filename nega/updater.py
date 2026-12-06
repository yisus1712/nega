"""Actualizaciones automáticas desde GitHub.

Nega mira su propio repositorio: si en `main` hay un commit nuevo (o una release
con etiqueta mayor), avisa en la isla y —si `auto_update` está activo— descarga
el código, lo cambia en caliente y se reinicia sola. La carpeta `datos/` no se
toca nunca.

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

APP_ROOT = Path(__file__).resolve().parent.parent
STATE_FILE = APP_ROOT / "datos" / "update.json"
ERROR_FILE = APP_ROOT / "datos" / "update-error.json"
TMP_DIR = Path(tempfile.gettempdir()) / "nega-update"

API = "https://api.github.com"
UA = "Nega-Updater"
BRANCH = "main"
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
    """'v1.2.3' o '1.2.3-beta' -> (1, 2, 3)."""
    nums = re.findall(r"\d+", str(text or "")[:24])
    return tuple(int(n) for n in nums[:3]) or (0,)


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


def _git_head(root=None):
    """SHA del checkout local, si el proyecto se abrió como repositorio git."""
    try:
        out = subprocess.run(
            ["git", "-C", str(root or APP_ROOT), "rev-parse", "HEAD"],
            capture_output=True, text=True, timeout=4,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        return (out.stdout or "").strip() if out.returncode == 0 else ""
    except Exception:
        return ""


def _head(repo, cfg=None):
    # sin ?sha=, GitHub devuelve la rama por defecto (main, master o la que sea)
    branch = str((cfg or {}).get("update_branch") or "").strip()
    q = f"?sha={branch}&per_page=1" if branch else "?per_page=1"
    data = _api(f"/repos/{repo}/commits{q}")
    if isinstance(data, list) and data:
        c = data[0]
        return {
            "sha": c.get("sha") or "",
            "message": ((c.get("commit") or {}).get("message") or "").splitlines()[0][:120],
            "date": ((c.get("commit") or {}).get("committer") or {}).get("date") or "",
        }
    return {}


def _status(**kw):
    base = {
        "configured": bool(kw.pop("configured", True)),
        "available": False, "count": 0, "files": [], "kind": "", "latest": "",
        "notes": "", "sha": "", "url": "", "repo": repo_slug(),
        "appRoot": str(APP_ROOT), "sameRoot": False,
        "auto": True, "autoDelay": 60, "version": VERSION,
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
def check(cfg=None, force=False, max_age=900):
    """Mira si hay algo nuevo en GitHub. Cachea el resultado 15 minutos."""
    global _cache, _cache_ts, _last_error
    now = _now()
    with _lock:
        if not force and _cache is not None and (now - _cache_ts) < max_age:
            out = dict(_cache)
            out["applying"] = _applying
            return out

    cfg = cfg or {}
    auto = bool(cfg.get("auto_update", True))
    delay = int(cfg.get("auto_update_delay", 60) or 60)
    repo = repo_slug(cfg)
    if not repo:
        st = _status(configured=False, available=False, auto=auto, autoDelay=delay,
                     lastError="Todavía no hay un repositorio de actualizaciones configurado.")
        st["files"] = ["Configura el remoto 'origin' de git o 'update_repo' en los ajustes"]
    else:
        st = _status(repo=repo, auto=auto, autoDelay=delay)
        try:
            rel = _api(f"/repos/{repo}/releases/latest")
            tag = (rel or {}).get("tag_name") if isinstance(rel, dict) else ""
            head = _head(repo, cfg)
            saved = _load_state()
            new_by_tag = bool(tag) and _ver(tag) > _ver(VERSION)
            new_by_sha = bool(head.get("sha")) and head["sha"] != (saved.get("sha") or "")
            local = _git_head()
            if local and head.get("sha") and head["sha"] == local:
                # ya estamos en ese mismo commit (una copia de trabajo del repo)
                new_by_sha = False
                _save_state(sha=local)
            if head.get("sha") and not saved.get("sha"):
                # primera vez: lo instalado es la referencia, no hay nada que bajar
                _save_state(sha=head["sha"], tag=tag or "", checked=_now())
                new_by_sha = False
            if new_by_tag or new_by_sha:
                st.update({
                    "available": True, "count": 1,
                    "kind": "release" if new_by_tag else "commit",
                    "latest": tag if new_by_tag else (head.get("message") or head["sha"][:7]),
                    "sha": head.get("sha") or "",
                    "notes": ((rel or {}).get("body") or "")[:400] if new_by_tag else (head.get("message") or ""),
                    "url": (f"https://github.com/{repo}/releases/tag/{tag}" if new_by_tag
                            else f"https://github.com/{repo}/commit/{head['sha'][:12]}"),
                })
                st["files"] = [st["notes"] or st["url"]]
            else:
                st["latest"] = tag or (head.get("message") or "")
            _last_error = ""
        except Exception as e:
            _last_error = str(e)[:200]
            st["lastError"] = _last_error

    with _lock:
        _cache = st
        _cache_ts = now
    return dict(st)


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


def apply(port, cfg=None, reopen_settings=True):
    """Descarga la versión nueva y lanza el asistente que la instala y reinicia."""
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
    sha = st.get("sha") or ""
    if st.get("kind") == "release":
        rel = _api(f"/repos/{repo}/releases/latest") or {}
        url = rel.get("zipball_url") or f"https://codeload.github.com/{repo}/zip/{sha or 'refs/heads/' + BRANCH}"
    else:
        url = f"https://codeload.github.com/{repo}/zip/{sha}" if sha else ""
    if not url:
        return {"ok": False, "error": "No sé de dónde descargar la actualización"}

    try:
        TMP_DIR.mkdir(parents=True, exist_ok=True)
        zip_path = TMP_DIR / "nega.zip"
        _download(url, zip_path)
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
            "-Sha", sha,
            "-Tag", st.get("latest") if st.get("kind") == "release" else "",
            "-ReopenSettings", "1" if reopen_settings else "0",
        ]
        flags = 0x08000000 | 0x00000200 | 0x01000000  # NO_WINDOW | NEW_GROUP | BREAKAWAY
        # stdout/stderr a fichero: si el asistente no arranca, queda el motivo en
        # %TEMP%\nega-update\apply.err.log en vez de desaparecer sin rastro.
        try:
            fo = open(TMP_DIR / "apply.out.log", "w", encoding="utf-8", errors="replace")
            fe = open(TMP_DIR / "apply.err.log", "w", encoding="utf-8", errors="replace")
        except OSError:
            fo = fe = subprocess.DEVNULL
        streams = {"stdin": subprocess.DEVNULL, "stdout": fo, "stderr": fe}
        try:
            subprocess.Popen(cmd, cwd=str(TMP_DIR), creationflags=flags, close_fds=True, **streams)
        except OSError as e:
            _log_note(f"breakaway no permitido ({e}); reintento sin él")
            subprocess.Popen(cmd, cwd=str(TMP_DIR), creationflags=0x08000000 | 0x00000200,
                             close_fds=True, **streams)
        with _lock:
            _applying = True
            _last_error = ""
        return {"ok": True, "updating": True, "sha": sha, "kind": st.get("kind")}
    except Exception as e:
        _last_error = str(e)[:200]
        with _lock:
            _applying = False
        return {"ok": False, "error": _last_error}

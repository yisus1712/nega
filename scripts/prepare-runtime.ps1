# Prepara un runtime Python autonomo y portable en .\runtime
# El interprete sale del Python base del .venv; los paquetes, filtrados del .venv.
param(
  [string]$Root = (Split-Path -Parent $PSScriptRoot)
)
$ErrorActionPreference = "Stop"

$pyCfg = Join-Path $Root ".venv\pyvenv.cfg"
$basePy = $null
if (Test-Path $pyCfg) {
  $homeLine = Get-Content $pyCfg | Where-Object { $_ -match '^\s*home\s*=' } | Select-Object -First 1
  if ($homeLine) { $basePy = ($homeLine -split '=', 2)[1].Trim() }
}
if (-not $basePy -or -not (Test-Path (Join-Path $basePy "python.exe"))) {
  $basePy = & (Join-Path $Root ".venv\Scripts\python.exe") -c "import sys; print(sys.base_prefix)"
}
if (-not $basePy -or -not (Test-Path (Join-Path $basePy "python.exe"))) {
  throw "No se encontro Python base para empaquetar runtime portable."
}

$verTag = & (Join-Path $basePy "python.exe") -c "import sys; print('python%d%d' % (sys.version_info[0], sys.version_info[1]))"
if (-not $verTag) { throw "No se pudo detectar la version de Python base." }

$dst = Join-Path $Root "runtime"
Write-Host "Construyendo runtime portable en $dst desde $basePy ..."
if (Test-Path $dst) { Remove-Item -Recurse -Force $dst }
New-Item -ItemType Directory -Force -Path $dst | Out-Null

# 1. Binarios y DLLs base del interprete
Get-ChildItem -Path $basePy -File | Where-Object {
  $_.Name -match '^(pythonw?|python3|python3\d+|vcruntime\d+(_\d+)?|concrt\d+|msvcp\d+)\.(exe|dll)$' -or $_.Name -eq 'LICENSE.txt'
} | Copy-Item -Destination $dst -Force

# 2. DLLs nativas (.pyd, OpenSSL, libffi, tcl/tk)
if (Test-Path (Join-Path $basePy "DLLs")) {
  & robocopy (Join-Path $basePy "DLLs") (Join-Path $dst "DLLs") /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 | Out-Null
  if ($LASTEXITCODE -ge 8) { throw "Error copiando DLLs: $LASTEXITCODE" }
}
if (Test-Path (Join-Path $basePy "tcl")) {
  & robocopy (Join-Path $basePy "tcl") (Join-Path $dst "tcl") /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 /XD __pycache__ | Out-Null
  if ($LASTEXITCODE -ge 8) { throw "Error copiando tcl: $LASTEXITCODE" }
}

# 3. Biblioteca estandar sin site-packages del host ni paquetes de test/dev
$dstLib = Join-Path $dst "Lib"
& robocopy (Join-Path $basePy "Lib") $dstLib /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 /XD site-packages test tests idlelib ensurepip turtledemo venv __pycache__ | Out-Null
if ($LASTEXITCODE -ge 8) { throw "Error copiando Lib: $LASTEXITCODE" }

# 4. Paquetes de ejecucion filtrados desde .venv (sin herramientas de desarrollo)
$srcSp = Join-Path $Root ".venv\Lib\site-packages"
$dstSp = Join-Path $dstLib "site-packages"
New-Item -ItemType Directory -Force -Path $dstSp | Out-Null

$allowPrefixes = @(
  "aiohappyeyeballs", "aiohttp", "aiosignal", "attrs", "attr",
  "cffi", "_cffi_backend", "comtypes", "frozenlist", "idna",
  "multidict", "pillow", "PIL", "propcache", "psutil",
  "pycaw", "pycparser", "segno", "typing_extensions", "winrt", "yarl",
  "cryptography", "numpy", "pyvirtualcam"
)

Get-ChildItem -Path $srcSp | ForEach-Object {
  $nm = $_.Name
  if ($nm -eq "__pycache__") { return }
  $keep = $false
  foreach ($pref in $allowPrefixes) {
    if ($nm -ieq $pref -or $nm -like "$pref-*" -or $nm -like "$pref.*" -or $nm -like "$pref_*") {
      $keep = $true
      break
    }
  }
  if (-not $keep) { return }
  if ($_.PSIsContainer) {
    & robocopy $_.FullName (Join-Path $dstSp $nm) /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 /XD __pycache__ | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Error copiando paquete $nm : $LASTEXITCODE" }
  } else {
    Copy-Item -LiteralPath $_.FullName -Destination $dstSp -Force
  }
}

# 5. ._pth: modo aislado, sin registro, PYTHONPATH ni rutas de usuario externas
$pthContent = @(
  ".",
  "..",
  "Lib",
  "DLLs",
  "Lib\site-packages",
  "import site"
) -join "`r`n"
Set-Content -Path (Join-Path $dst "$verTag._pth") -Value $pthContent -Encoding Ascii

# 6. Verificar que el runtime es autonomo y trae todo lo que usa Nega
$rtPy = Join-Path $dst "python.exe"
$env:PYTHONPATH = ""
$env:PYTHONHOME = ""
$check = @"
import sys, ssl, aiohttp, psutil, PIL, segno, comtypes, pycaw, cryptography, numpy
import winrt.windows.media.control, winrt.windows.ui.notifications.management
from pathlib import Path
root = Path(sys.prefix).resolve()
assert root.name.lower() == 'runtime', f'Prefijo inesperado: {root}'
bad = [p for p in sys.path if '.venv' in p.lower() or 'appdata\\\\local\\\\python' in p.lower()]
assert not bad, f'Rutas del host filtradas: {bad}'
print('RUNTIME_OK', sys.prefix, ssl.OPENSSL_VERSION)
"@
& $rtPy -c $check
if ($LASTEXITCODE -ne 0) { throw "Fallo la verificacion del runtime portable." }

# 7. Paquetes obligatorios declarados en scripts\packaging.json
$cfgPath = Join-Path $Root "scripts\packaging.json"
if (Test-Path $cfgPath) {
  $cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
  $faltan = @()
  foreach ($mod in $cfg.requiredRuntimeModules) {
    $ok = (Test-Path (Join-Path $dstSp $mod)) -or (@(Get-ChildItem $dstSp -EA 0 -Filter "$mod-*").Count -gt 0)
    if (-not $ok) { $faltan += $mod }
  }
  if ($faltan.Count -gt 0) { throw ("El runtime no trae paquetes obligatorios: " + ($faltan -join ', ')) }
  Write-Host ("Paquetes obligatorios presentes: {0}" -f $cfg.requiredRuntimeModules.Count)
}

# 8. Sin rutas absolutas en el ._pth (el runtime es relativo a su carpeta)
$pthFile = Join-Path $dst "$verTag._pth"
$abs = Select-String -Path $pthFile -Pattern '^[A-Za-z]:\\|^\\' -EA 0
if ($abs) { throw "El ._pth del runtime contiene rutas absolutas: $($abs.Line -join ', ')" }

# 9. Manifiesto: lo que el actualizador usa para saber que el runtime sigue integro
$reqPath = Join-Path $Root "requirements.txt"
$reqHash = ""
if (Test-Path $reqPath) { $reqHash = (Get-FileHash $reqPath -Algorithm SHA256).Hash.ToLower() }
$pyVer = & $rtPy -c "import sys; print('%d.%d.%d' % sys.version_info[:3])"
$packages = @()
if (Test-Path $dstSp) {
  $packages = @(Get-ChildItem $dstSp -Directory -EA 0 | Where-Object { $_.Name -ne '__pycache__' } | Select-Object -ExpandProperty Name | Sort-Object)
}
$manifest = [ordered]@{
  schema                = 1
  python                = "$pyVer"
  pythonTag             = $verTag
  baseBitness           = 64
  requirements_sha256   = $reqHash
  packages              = $packages
  modules               = $cfg.requiredRuntimeModules
  built                 = (Get-Date -Format o)
  builder               = "scripts/prepare-runtime.ps1"
}
$manifestPath = Join-Path $dst "runtime-manifest.json"
$manifest | ConvertTo-Json -Depth 5 | Set-Content -Path $manifestPath -Encoding UTF8

Write-Host "Runtime portable verificado en $dst ($verTag, $($packages.Count) paquetes)"
Write-Host "Manifiesto: $manifestPath"

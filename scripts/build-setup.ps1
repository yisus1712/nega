# Compila Nega.exe y genera el instalador de una variante.
#
# Fuente unica de empaquetado: lee scripts\packaging.json (AppId, variantes,
# archivos obligatorios, cosas prohibidas) y se lo pasa a Inno Setup. Las dos
# variantes usan exactamente el mismo contenido y el mismo runtime autonomo;
# solo cambian carpeta y nombre del ejecutable.
#
#   .\build-setup.ps1                                  -> dist\Nega-Setup.exe
#   .\build-setup.ps1 -Variant perf                    -> dist\perf\Nega-Setup-perf.exe
#   .\build-setup.ps1 -Variant release-candidate       -> dist\release-candidate\Nega-Setup-RC.exe
#   .\build-setup.ps1 -Variant release-candidate-perf  -> dist\release-candidate\Nega-Setup-Perf-RC.exe
#
# No sobrescribe un instalador existente salvo con -Force: los ejecutables ya
# publicados se conservan.
[CmdletBinding()]
param(
  [ValidateSet('standard', 'perf', 'release-candidate', 'release-candidate-perf')]
  [string]$Variant = 'standard',
  [string]$MyAppId = '',
  [string]$OutputDir = '',
  [string]$OutputBaseName = '',
  [switch]$SkipRuntime,
  [switch]$SkipLauncher,
  [switch]$ValidateOnly,
  [switch]$Force
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$cfgPath = Join-Path $PSScriptRoot "packaging.json"
if (-not (Test-Path $cfgPath)) { throw "Falta scripts\packaging.json (fuente de configuracion del empaquetado)." }
$cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json

$variantCfg = $cfg.variants.$Variant
if (-not $variantCfg) { throw "Variante desconocida: $Variant" }

$appId = if ($MyAppId) { $MyAppId } else { $cfg.appId }
$outDir = if ($OutputDir) { $OutputDir } else { $variantCfg.outputDir }
$outBase = if ($OutputBaseName) { $OutputBaseName } else { $variantCfg.outputBaseName }
$label = $variantCfg.label

# ---------------------------------------------------------------- utilidades
function Fail($msg) { throw "EMPAQUETADO: $msg" }

function Assert-Files($list, $kind) {
  $missing = @()
  foreach ($rel in $list) {
    $p = Join-Path $root ($rel -replace '/', '\')
    if (-not (Test-Path -LiteralPath $p)) { $missing += $rel }
  }
  if ($missing.Count -gt 0) {
    Fail ("faltan archivos obligatorios de $kind`:`n  - " + ($missing -join "`n  - "))
  }
  Write-Host ("  {0}: {1} archivos obligatorios presentes" -f $kind, $list.Count)
}

function Test-DevPaths($targets) {
  $hits = @()
  foreach ($t in $targets) {
    if (-not (Test-Path -LiteralPath $t)) { continue }
    $m = Select-String -LiteralPath $t -Pattern 'D:\\APP|D:/APP|C:\\Users\\' -AllMatches -EA 0
    if ($m) { $hits += ("{0}:{1}" -f $t, ($m | ForEach-Object { $_.LineNumber } | Select-Object -First 5 -join ",")) }
  }
  if ($hits.Count -gt 0) {
    Fail ("hay rutas de la maquina del desarrollador en archivos empaquetados:`n  " + ($hits -join "`n  "))
  }
}

# ---------------------------------------------------------------- validaciones
Write-Host "== Validando empaquetado ($Variant) =="

# Nucleo Rust (menu de Inicio, isla). Va dentro de nega\bin para que lo lleven tanto el instalador
# como la actualizacion automatica, que solo copia nega, web, scripts e isla.
$cargo = Get-Command cargo -EA 0
if ($cargo) {
  Write-Host "  compilando nucleo Rust..."
  # sin esto el exe pide vcruntime140.dll, que no todos los PC tienen
  $env:RUSTFLAGS = "-C target-feature=+crt-static"
  & $cargo.Source build --release --quiet --manifest-path (Join-Path $root "nucleo\Cargo.toml") --target-dir (Join-Path $root "nucleo\target\paquete")
  if ($LASTEXITCODE -ne 0) { Fail "cargo build fallo con codigo $LASTEXITCODE" }
  New-Item -ItemType Directory -Force (Join-Path $root "nega\bin") | Out-Null
  Copy-Item -Force (Join-Path $root "nucleo\target\paquete\release\nega-nucleo.exe") (Join-Path $root "nega\bin\nega-nucleo.exe")
}
Assert-Files $cfg.requiredFiles "aplicacion"

if (-not $SkipRuntime) {
  Write-Host "  construyendo runtime autonomo..."
  & (Join-Path $PSScriptRoot "prepare-runtime.ps1") -Root $root
  if ($LASTEXITCODE -ne 0) { Fail "prepare-runtime.ps1 fallo con codigo $LASTEXITCODE" }
}
Assert-Files $cfg.runtimeRequiredFiles "runtime"

$rtSp = Join-Path $root "runtime\Lib\site-packages"
foreach ($mod in $cfg.requiredRuntimeModules) {
  $found = (Test-Path (Join-Path $rtSp $mod)) -or (@(Get-ChildItem $rtSp -EA 0 -Filter "$mod-*").Count -gt 0)
  if (-not $found) { Fail "el runtime no trae el paquete '$mod'" }
}
Write-Host ("  runtime: {0} paquetes requeridos presentes" -f $cfg.requiredRuntimeModules.Count)

$pth = @(Get-ChildItem (Join-Path $root "runtime") -Filter "*._pth" -EA 0)
if ($pth.Count -eq 0) { Fail "el runtime no tiene fichero ._pth (no seria autonomo)" }
Test-DevPaths @($pth.FullName + @($cfgPath) + (Join-Path $PSScriptRoot "Nega.iss"))

# Nada que el producto nunca debe llevar dentro. Solo se miran las carpetas que
# el .iss empaqueta de verdad: datos\, dist\ y .git\ se quedan fuera del instalador.
$pkgScanDirs = @("nega", "web", "scripts", "isla", "runtime")
$forbiddenHits = @()
foreach ($d in $pkgScanDirs) {
  $base = Join-Path $root $d
  if (-not (Test-Path $base)) { continue }
  foreach ($f in (Get-ChildItem $base -Recurse -File -Force -EA 0)) {
    $rel = $f.FullName.Substring($root.Length + 1)
    $low = $rel.ToLowerInvariant()
    $bad = $false
    # __pycache__ y .pyc quedan fuera en el propio .iss (Excludes), no son un problema
    if ($low -notmatch '__pycache__|\\.py[co]$' -and $low -match '\\.venv\\') { $bad = $true }
    foreach ($name in @("config.json", "devices.json", ".env", "lan-key.pem", "lan-cert.pem",
                        "mascot_history.json", "nega_stderr.txt", "taskbar.log")) {
      if ($f.Name -ieq $name) { $bad = $true }
    }
    if ($bad) { $forbiddenHits += $rel }
  }
}
if ($forbiddenHits.Count -gt 0) { Fail ("hay datos personales, claves o restos de desarrollo en el arbol empaquetable:`n  " + (($forbiddenHits | Select-Object -First 20) -join "`n  ")) }

$ver = (Select-String -Path (Join-Path $root "nega\__init__.py") -Pattern '__version__\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
if (-not $ver) { Fail "no se pudo leer __version__ de nega\__init__.py" }

Write-Host "  version $ver"

if ($ValidateOnly) {
  Write-Host "== Validacion correcta (sin compilar) =="
  return
}

# ---------------------------------------------------------------- lanzador
$exePath = Join-Path $root $cfg.exeName
if (-not $SkipLauncher) {
  $csc = Get-ChildItem "C:\Windows\Microsoft.NET\Framework64\v4*\csc.exe" -EA 0 | Select-Object -First 1 -ExpandProperty FullName
  if (-not $csc) { Fail "no se encontro csc.exe (.NET Framework 4)" }
  Write-Host "  compilando $($cfg.exeName)..."
  & $csc /nologo /target:winexe /platform:x64 /optimize+ `
    "/win32icon:$root\nega.ico" `
    "/win32manifest:$root\scripts\nega.manifest" `
    "/reference:System.Windows.Forms.dll" `
    "/out:$exePath" `
    "$root\scripts\NegaLauncher.cs"
  if ($LASTEXITCODE -ne 0) { Fail "csc.exe fallo con codigo $LASTEXITCODE" }
}

# ---------------------------------------------------------------- inno setup
$iscc = @(
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
  "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
  "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { Fail "no se encontro Inno Setup 6 (ISCC.exe)" }

$fullOut = Join-Path $root ($outDir -replace '/', '\')
New-Item -ItemType Directory -Force -Path $fullOut | Out-Null
$setup = Join-Path $fullOut ("{0}.exe" -f $outBase)
if ((Test-Path $setup) -and -not $Force) {
  Fail ("ya existe {0}; no se sobrescribe sin -Force (los instaladores publicados se conservan)" -f $setup)
}

$issFile = if ($Variant -like '*perf*') { "Nega-perf.iss" } else { "Nega.iss" }

# ---------------------------------------------------------------- recursos incrustados
# Descripcion e icono de los .exe se preparan UNA vez al empaquetar, no en el
# primer arranque del usuario (antes costaba segundos modificar electron.exe).
$pyForRes = Join-Path $root "runtime\python.exe"
$icoRes = Join-Path $root "nega.ico"
if ((Test-Path $pyForRes) -and (Test-Path $icoRes)) {
  Write-Host "  preparando recursos de ejecutables (descripcion/icono)..."
  Push-Location $root
  try {
    foreach ($t in @((Join-Path $root "runtime\pythonw.exe"),
                     (Join-Path $root "runtime\python.exe"),
                     (Join-Path $root "isla\node_modules\electron\dist\electron.exe"))) {
      if (Test-Path $t) { & $pyForRes "-m" "nega.winres" "--icon" $icoRes $t | Out-Null }
    }
  } finally { Pop-Location }
}

Write-Host "== Compilando $setup =="
& $iscc /Q `
  "/DMyAppVersion=$ver" `
  "/DMyAppId=$appId" `
  "/DOutputDir=$outDir" `
  "/DOutputBaseName=$outBase" `
  "/DVariantLabel=$label" `
  (Join-Path $PSScriptRoot $issFile)
if ($LASTEXITCODE -ne 0) { Fail "ISCC fallo con codigo $LASTEXITCODE" }
if (-not (Test-Path $setup)) { Fail "ISCC termino pero no genero $setup" }

# ---------------------------------------------------------------- registro del paquete
$pkgDirs = @("nega", "web", "scripts", "isla", "runtime")
$files = @()
foreach ($d in $pkgDirs) {
  $p = Join-Path $root $d
  if (-not (Test-Path $p)) { continue }
  $files += Get-ChildItem $p -Recurse -File -Force -EA 0 | Where-Object {
    $_.FullName -notmatch '\\__pycache__\\|\\\.git\\' -and
    $_.Extension -notin @('.pyc', '.pyo')
  }
}
$totalBytes = ($files | Measure-Object -Property Length -Sum).Sum
$h = Get-FileHash $setup -Algorithm SHA256
$len = (Get-Item $setup).Length
$rtManifest = $null
$rtPath = Join-Path $root "runtime\runtime-manifest.json"
if (Test-Path $rtPath) { $rtManifest = Get-Content $rtPath -Raw | ConvertFrom-Json }

$report = [ordered]@{
  variant         = $Variant
  label           = $label
  appId           = $appId
  version         = $ver
  setup           = $setup
  sizeBytes       = $len
  sha256          = $h.Hash.ToLower()
  builtAt         = (Get-Date -Format o)
  runtimeStrategy = "runtime autonomo incluido (sin .venv, sin Python del sistema)"
  package         = [ordered]@{
    files = $files.Count
    bytes = [int64]$totalBytes
    dirs  = $pkgDirs
  }
  runtime         = $rtManifest
  checks          = [ordered]@{
    requiredAppFiles  = "ok ($($cfg.requiredFiles.Count))"
    requiredRuntime   = "ok ($($cfg.runtimeRequiredFiles.Count))"
    runtimeModules    = "ok ($($cfg.requiredRuntimeModules.Count))"
    isolatedPth       = "ok"
    noDeveloperPaths  = "ok"
    noPersonalData    = "ok"
  }
}
$reportPath = Join-Path $fullOut ("{0}.build.json" -f $outBase)
$report | ConvertTo-Json -Depth 6 | Set-Content -Path $reportPath -Encoding UTF8

Write-Host ("Listo: {0} ({1:N1} MB) SHA256={2}" -f $setup, ($len / 1MB), $h.Hash)
Write-Host ("Registro: {0}" -f $reportPath)

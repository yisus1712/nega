# Migracion desde una instalacion anterior de Nega.
#
# Nega conserva el AppId de su version anterior, asi que el instalador actualiza
# la MISMA entrada de "Aplicaciones instaladas". Pero cuando la carpeta de
# instalacion cambia de nombre, Inno deja atras los archivos del producto
# anterior y, con ellos, la carpeta datos\ del usuario (ajustes, moviles
# vinculados, Estante, Recibidos, certificados).
#
# Este script hace la unica parte que el instalador no puede hacer solo:
#   1. copia de seguridad del datos\ anterior (zip con fecha),
#   2. copia de datos\ a la instalacion nueva,
#   3. retira los archivos de programa anteriores (nunca datos\),
#   4. comprueba que la copia quedo bien antes de borrar nada.
#
# Uso:
#   powershell -File migrate-legacy.ps1 -From "C:\...\Anterior" -To "C:\...\Nega"
#   powershell -File migrate-legacy.ps1 -From ... -To ... -DryRun
#   powershell -File migrate-legacy.ps1 -From ... -To ... -KeepProgramFiles
#
# Salida: JSON por stdout con {ok, migrated, backup, removed[], skipped[], errors[]}
# Codigo de salida: 0 exito, 1 error de migracion, 2 error de uso.

[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)][string]$From,
  [Parameter(Mandatory=$true)][string]$To,
  [switch]$DryRun,
  [switch]$KeepProgramFiles,
  [switch]$Quiet
)

$ErrorActionPreference = "Stop"
$result = [ordered]@{
  ok = $false; migrated = $false; dryRun = [bool]$DryRun
  from = $From; to = $To; backup = ""; removed = @(); skipped = @(); errors = @()
}

function Fail($msg) {
  $result.errors += $msg
  if (-not $Quiet) { Write-Output ($result | ConvertTo-Json -Depth 4 -Compress) }
  exit 1
}

function Emit([int]$code) {
  $result.ok = ($code -eq 0)
  if (-not $Quiet) { Write-Output ($result | ConvertTo-Json -Depth 4 -Compress) }
  exit $code
}

$old = $null
try { $old = (Resolve-Path -LiteralPath $From -EA Stop).Path } catch {}
if (-not $old -or -not (Test-Path -LiteralPath $old -PathType Container)) {
  $result.skipped += "no existe la instalacion anterior"
  Emit 0
}
$new = [System.IO.Path]::GetFullPath($To)
$oldFull = [System.IO.Path]::GetFullPath($old)
if ($oldFull.TrimEnd('\') -ieq $new.TrimEnd('\')) {
  # misma carpeta: no hay nada que migrar (actualizacion normal)
  $result.skipped += "misma carpeta de instalacion"
  Emit 0
}

# Marcadores de que la carpeta es de verdad una instalacion del producto y no
# una carpeta cualquiera (incluye los nombres de la version anterior, que es la
# que hay que reconocer para poder migrarla).
$markers = @("Nega.exe", "nega", "Puente.exe", "puente", "unins000.exe")
$looksLikeProduct = $false
foreach ($m in $markers) { if (Test-Path -LiteralPath (Join-Path $oldFull $m)) { $looksLikeProduct = $true; break } }
if (-not $looksLikeProduct) {
  $result.skipped += "la carpeta anterior no parece una instalacion de Nega"
  Emit 0
}

$oldData = Join-Path $oldFull "datos"
$newData = Join-Path $new "datos"
$newHasData = Test-Path -LiteralPath (Join-Path $newData "config.json")

if (Test-Path -LiteralPath $oldData) {
  if ($newHasData) {
    # La instalacion nueva ya tiene datos propios: no se pisa nada, se avisa.
    $result.skipped += "la instalacion nueva ya tiene datos\config.json; no se sobrescribe"
    $migratedData = $false
  } else {
    if ($DryRun) {
      $result.migrated = $true
      $result.backup = "<dry-run>"
      $migratedData = $true
    } else {
      # 1. copia de seguridad del datos antiguo
      $stamp = Get-Date -Format "yyyyMMdd-HHmmss"
      $backupDir = Join-Path $env:LOCALAPPDATA "Nega\backups"
      New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
      $zip = Join-Path $backupDir ("datos-anterior-" + $stamp + ".zip")
      try {
        Compress-Archive -Path (Join-Path $oldData '*') -DestinationPath $zip -Force
        $result.backup = $zip
      } catch {
        Fail ("no pude crear la copia de seguridad de datos: " + $_)
      }
      # 2. copia de datos a la instalacion nueva
      try {
        New-Item -ItemType Directory -Force -Path $newData | Out-Null
        & robocopy $oldData $newData /E /NFL /NDL /NJH /NJS /NP /R:2 /W:1 | Out-Null
        if ($LASTEXITCODE -ge 8) { Fail "robocopy fallo al copiar datos (codigo $LASTEXITCODE)" }
      } catch {
        Fail ("no pude copiar datos: " + $_)
      }
      # 3. verificar antes de tocar nada mas
      if (-not (Test-Path -LiteralPath (Join-Path $newData "config.json"))) {
        # sin config.json puede ser una instalacion sin ajustes guardados: basta con que exista datos\
        if (-not (Test-Path -LiteralPath $newData)) { Fail "la copia de datos no creo la carpeta destino" }
      }
      $result.migrated = $true
      $migratedData = $true
    }
  }
} else {
  $result.skipped += "la instalacion anterior no tenia datos"
  $migratedData = $true
}

if ($DryRun) { Emit 0 }

# 4. retirar los archivos de programa antiguos, nunca datos\
if (-not $KeepProgramFiles) {
  $programItems = @("Nega.exe", "nega.ico", "nega", "web", "isla", "runtime", ".venv",
                    "scripts", "LEEME.md", "README.md", "requirements.txt", "requirements-dev.txt",
                    "iniciar.bat", "iniciar-con-consola.bat",
                    "Puente.exe", "puente.ico", "puente",
                    "unins000.exe", "unins000.dat", ".nega-recursos", ".playwright-mcp")
  foreach ($item in $programItems) {
    $p = Join-Path $oldFull $item
    if (-not (Test-Path -LiteralPath $p)) { continue }
    if (-not $migratedData) {
      $result.skipped += "no se borra $item (los datos no se migraron)"
      continue
    }
    try {
      Remove-Item -LiteralPath $p -Recurse -Force -EA Stop
      $result.removed += $item
    } catch {
      $result.skipped += ("no pude borrar " + $item + ": " + $_.Exception.Message)
    }
  }
  # la carpeta solo se elimina si quedo vacia (si conserva datos\, se queda)
  try {
    $left = @(Get-ChildItem -LiteralPath $oldFull -Force -EA 0)
    if ($left.Count -eq 0) { Remove-Item -LiteralPath $oldFull -Force -EA Stop; $result.removed += "<carpeta vacia>" }
    elseif ($left.Count -eq 1 -and $left[0].Name -eq "datos") {
      $result.skipped += "la carpeta anterior conserva datos\ (copia de seguridad disponible)"
    }
  } catch {}
}

Emit 0

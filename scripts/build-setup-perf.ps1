# Instalador CANDIDATO de la rama de optimización.
# No toca dist\Nega-Setup.exe (instalador de referencia) ni deja cambios en Nega.exe.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "dist\perf"
New-Item -ItemType Directory -Force -Path $out | Out-Null

$csc = Get-ChildItem "C:\Windows\Microsoft.NET\Framework64\v4*\csc.exe" | Select-Object -First 1 -ExpandProperty FullName
if (-not $csc) { throw "No se encontró csc.exe (.NET Framework 4)." }

# Referencia del lanzador: se guarda y se restaura al terminar
$refExe = Join-Path $root "Nega.exe"
$bakExe = Join-Path $root "Nega.exe.perf-bak"
if (Test-Path $refExe) { Copy-Item $refExe $bakExe -Force }

try {
  Write-Host "Compilando Nega.exe (candidato)..."
  & $csc /nologo /target:winexe /platform:x64 /optimize+ `
    "/win32icon:$root\nega.ico" `
    "/win32manifest:$root\scripts\nega.manifest" `
    "/reference:System.Windows.Forms.dll" `
    "/out:$refExe" `
    "$root\scripts\NegaLauncher.cs"

  # .iss del candidato: misma configuración, otra carpeta y otro nombre
  $iss = Join-Path $root "scripts\Nega-perf.iss"
  (Get-Content (Join-Path $root "scripts\Nega.iss") -Raw) `
    -replace 'OutputDir=\{#SourceRoot\}\\dist', "OutputDir=$out" `
    -replace 'OutputBaseFilename=Nega-Setup', 'OutputBaseFilename=Nega-Setup-perf' |
    Set-Content $iss -Encoding UTF8

  $iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe"
  ) | Where-Object { Test-Path $_ } | Select-Object -First 1
  if (-not $iscc) { throw "No se encontró Inno Setup 6 (ISCC.exe)." }

  $ver = (Select-String -Path "$root\nega\__init__.py" -Pattern '__version__\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
  Write-Host "Generando Nega-Setup-perf.exe ($ver)..."
  & $iscc /Q "/DMyAppVersion=$ver" $iss
  if ($LASTEXITCODE -ne 0) { throw "ISCC falló con código $LASTEXITCODE" }
}
finally {
  if (Test-Path $bakExe) { Move-Item $bakExe $refExe -Force }
}

$setup = Join-Path $out "Nega-Setup-perf.exe"
$h = Get-FileHash $setup -Algorithm SHA256
$len = (Get-Item $setup).Length
Write-Host ("Listo: {0} ({1:N1} MB) SHA256={2}" -f $setup, ($len / 1MB), $h.Hash)

# Compila Nega.exe y genera dist\Nega-Setup.exe
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

# runtime Python autonomo (lo que empaqueta el instalador)
& "$PSScriptRoot\prepare-runtime.ps1" -Root $root

$csc = Get-ChildItem "C:\Windows\Microsoft.NET\Framework64\v4*\csc.exe" | Select-Object -First 1 -ExpandProperty FullName
if (-not $csc) { throw "No se encontró csc.exe (.NET Framework 4)." }

Write-Host "Compilando Nega.exe..."
& $csc /nologo /target:winexe /platform:x64 /optimize+ `
  "/win32icon:$root\nega.ico" `
  "/win32manifest:$root\scripts\nega.manifest" `
  "/reference:System.Windows.Forms.dll" `
  "/out:$root\Nega.exe" `
  "$root\scripts\NegaLauncher.cs"
if ($LASTEXITCODE -ne 0) { throw "csc.exe falló con código $LASTEXITCODE" }

$iscc = @(
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
  "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
  "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "No se encontró Inno Setup 6 (ISCC.exe)." }

$ver = (Select-String -Path "$root\nega\__init__.py" -Pattern '__version__\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
if (-not $ver) { throw "No se pudo leer __version__ de nega\__init__.py" }

Write-Host "Generando Nega-Setup.exe ($ver)..."
& $iscc /Q "/DMyAppVersion=$ver" "$root\scripts\Nega.iss"
if ($LASTEXITCODE -ne 0) { throw "ISCC falló con código $LASTEXITCODE" }
Write-Host "Listo: $root\dist\Nega-Setup.exe"

# Compila Nega.exe y genera dist\Nega-Setup.exe
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$csc = Get-ChildItem "C:\Windows\Microsoft.NET\Framework64\v4*\csc.exe" | Select-Object -First 1 -ExpandProperty FullName
if (-not $csc) { throw "No se encontró csc.exe (.NET Framework 4)." }

Write-Host "Compilando Nega.exe..."
& $csc /nologo /target:winexe /platform:x64 /optimize+ `
  "/win32icon:$root\nega.ico" `
  "/win32manifest:$root\scripts\nega.manifest" `
  "/reference:System.Windows.Forms.dll" `
  "/out:$root\Nega.exe" `
  "$root\scripts\NegaLauncher.cs"

$iscc = @(
  "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
  "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
  "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "No se encontró Inno Setup 6 (ISCC.exe)." }

Write-Host "Generando Nega-Setup.exe..."
& $iscc /Q "$root\scripts\Nega.iss"
if ($LASTEXITCODE -ne 0) { throw "ISCC falló con código $LASTEXITCODE" }
Write-Host "Listo: $root\dist\Nega-Setup.exe"

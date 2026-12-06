# Variante "perf" del instalador.
#
# Ya no tiene contenido propio: delega en build-setup.ps1, que lee
# scripts\packaging.json y compila Nega-perf.iss (que a su vez incluye Nega.iss).
# Las dos variantes usan el mismo runtime autonomo y la misma lista de archivos.
[CmdletBinding()]
param(
  [string]$MyAppId = '',
  [string]$OutputDir = '',
  [string]$OutputBaseName = '',
  [switch]$SkipRuntime,
  [switch]$SkipLauncher,
  [switch]$ValidateOnly,
  [switch]$Force
)

$ErrorActionPreference = "Stop"
$common = Join-Path $PSScriptRoot "build-setup.ps1"
$params = @{ Variant = 'perf' }
foreach ($kv in @{
    MyAppId        = $MyAppId
    OutputDir      = $OutputDir
    OutputBaseName = $OutputBaseName
  }.GetEnumerator()) {
  if ($kv.Value) { $params[$kv.Key] = $kv.Value }
}
if ($SkipRuntime) { $params['SkipRuntime'] = $true }
if ($SkipLauncher) { $params['SkipLauncher'] = $true }
if ($ValidateOnly) { $params['ValidateOnly'] = $true }
if ($Force) { $params['Force'] = $true }

& $common @params

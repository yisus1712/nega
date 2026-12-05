# "Enviar a > Nega (móvil)": copia los archivos al Estante para descargarlos desde el móvil.
$root = Split-Path -Parent $PSScriptRoot
$cfg = Join-Path $root "datos\config.json"
$shelf = Join-Path $root "datos\Estante"
if (Test-Path $cfg) { try { $sd = (Get-Content $cfg -Raw -Encoding UTF8 | ConvertFrom-Json).shelf_dir; if ($sd) { $shelf = $sd } } catch {} }
New-Item -ItemType Directory -Force $shelf | Out-Null
foreach ($f in $args) { if (Test-Path -LiteralPath $f -PathType Leaf) { Copy-Item -LiteralPath $f -Destination (Join-Path $shelf (Split-Path -Leaf $f)) -Force } }

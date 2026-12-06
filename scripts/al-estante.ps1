# "Enviar a > Nega (móvil)": copia los archivos al Estante para descargarlos desde el móvil.
$root = Split-Path -Parent $PSScriptRoot
$cfg = Join-Path $root "datos\config.json"
$shelf = Join-Path $root "datos\Estante"
if (Test-Path $cfg) { try { $sd = (Get-Content $cfg -Raw -Encoding UTF8 | ConvertFrom-Json).shelf_dir; if ($sd) { $shelf = $sd } } catch {} }
New-Item -ItemType Directory -Force $shelf | Out-Null
foreach ($f in $args) {
  if (Test-Path -LiteralPath $f -PathType Leaf) {
    $leaf = Split-Path -Leaf $f
    $dst = Join-Path $shelf $leaf
    # no sobrescribe lo que el usuario ya tenga en el Estante: añade " (n)"
    if (Test-Path -LiteralPath $dst) {
      $stem = [System.IO.Path]::GetFileNameWithoutExtension($leaf)
      $ext = [System.IO.Path]::GetExtension($leaf)
      $i = 1
      while (Test-Path -LiteralPath $dst) { $dst = Join-Path $shelf "$stem ($i)$ext"; $i++ }
    }
    Copy-Item -LiteralPath $f -Destination $dst
  }
}

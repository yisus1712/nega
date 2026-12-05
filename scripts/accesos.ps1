# Crea: acceso en el escritorio, en el menú Inicio, y "Enviar a > Nega (móvil)".
$root = Split-Path -Parent $PSScriptRoot
$sh = New-Object -ComObject WScript.Shell
# limpia los accesos de la version anterior (Nega)
$oldDirs = @([Environment]::GetFolderPath("Desktop"), (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"))
foreach ($d in $oldDirs) { Remove-Item (Join-Path $d "Nega.lnk") -ErrorAction SilentlyContinue }
Remove-Item (Join-Path $env:APPDATA "Microsoft\Windows\SendTo\Nega (móvil).lnk") -ErrorAction SilentlyContinue
$exe = Join-Path $root "Nega.exe"
$ico = Join-Path $root "nega.ico"
foreach ($dir in @([Environment]::GetFolderPath("Desktop"), (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"))) {
  $lnk = $sh.CreateShortcut((Join-Path $dir "Nega.lnk"))
  if (Test-Path $exe) {
    $lnk.TargetPath = $exe; $lnk.Arguments = "--sin-panel"
  } else {
    $lnk.TargetPath = (Join-Path $root ".venv\Scripts\pythonw.exe"); $lnk.Arguments = "-m nega"
  }
  $lnk.WorkingDirectory = $root
  $lnk.IconLocation = $ico; $lnk.Description = "Nega · Isla dinámica y barra de tareas"; $lnk.Save()
}
$send = $sh.CreateShortcut((Join-Path $env:APPDATA "Microsoft\Windows\SendTo\Nega (móvil).lnk"))
$send.TargetPath = "powershell.exe"
$send.Arguments = "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$root\scripts\al-estante.ps1`""
$send.IconLocation = $ico; $send.Save()
Write-Host "Accesos directos creados."

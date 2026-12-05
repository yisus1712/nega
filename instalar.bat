@echo off
chcp 65001 >nul
title Instalar Nega
cd /d "%~dp0"
echo.
echo  === Instalando Nega ===
echo.
where python >nul 2>nul || (echo Falta Python. Instalalo desde https://www.python.org/downloads/ marcando "Add to PATH". & pause & exit /b 1)
:: Si habia una instancia previa abierta, le pedimos salir limpiamente para devolver la barra y cerrar Electron
powershell -NoProfile -Command "try { Invoke-RestMethod -Uri 'http://127.0.0.1:8765/api/local/action' -Method Post -ContentType 'application/json' -Body '{\"a\":\"quit\"}' -TimeoutSec 2 | Out-Null; Start-Sleep -Seconds 2 } catch {}" >nul 2>nul
if not exist ".venv\Scripts\python.exe" python -m venv .venv
".venv\Scripts\python.exe" -m pip install --disable-pip-version-check -q -r requirements.txt || (echo Error instalando dependencias. & pause & exit /b 1)
where npm >nul 2>nul
if %errorlevel%==0 (
  echo  Instalando la isla ^(Electron^)...
  pushd isla
  call npm install --no-audit --no-fund >nul
  popd
) else (
  echo  Sin Node.js: se usara la isla sencilla. Instala Node.js para la isla completa.
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\accesos.ps1"
echo.
echo  Listo. Abre Nega con el acceso directo del escritorio o con iniciar.bat
echo  La primera vez Windows preguntara por el firewall: marca "Redes privadas" y pulsa Permitir.
echo.
pause

@echo off
:: Solo si el móvil no conecta. Pide permisos de administrador.
net session >nul 2>&1 || (powershell -Command "Start-Process '%~f0' -Verb RunAs" & exit /b)
netsh advfirewall firewall delete rule name="Nega (8765)" >nul 2>&1
netsh advfirewall firewall add rule name="Nega (8765)" dir=in action=allow protocol=TCP localport=8765 profile=private
echo Regla creada: puerto 8765 abierto solo en redes privadas.
pause

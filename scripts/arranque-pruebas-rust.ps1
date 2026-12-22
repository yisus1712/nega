# Pone en el arranque de Windows la copia de pruebas de D:\APP (con la isla Rust, island_rust en su config)
# en lugar del Nega instalado. También hay que desactivar la tarea de inicio de sesión del instalado:
#   schtasks /Change /TN Nega /DISABLE
# Para volver al instalado: schtasks /Change /TN Nega /ENABLE y
#   Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run Nega '"C:\Users\jesus\AppData\Local\Programs\Nega\Nega.exe" --sin-panel'
$valor = '"D:\APP\.venv\Scripts\pythonw.exe" "D:\APP\scripts\nega-arranque.pyw" --sin-panel'
Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Nega' -Value $valor
Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'Nega' | Select-Object -ExpandProperty Nega

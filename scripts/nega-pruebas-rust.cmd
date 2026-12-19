@echo off
rem Abre la copia de pruebas de D:\APP con la isla compacta en Rust.
rem Se lanza desde el Explorador para que no dependa de ninguna consola ni sesion.
cd /d D:\APP
set NEGA_ISLA_RUST=1
start "" "D:\APP\.venv\Scripts\pythonw.exe" -m nega --sin-panel

"""Abre Nega desde cualquier carpeta.

Windows lanza lo que hay en la clave Run sin fijar la carpeta de trabajo, y «python -m nega»
solo encuentra el módulo si se ejecuta desde la raíz: así la copia de desarrollo no arrancaba
al encender el PC. Uso: pythonw.exe scripts\\nega-arranque.pyw --sin-panel
"""
import os
import runpy
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
os.chdir(RAIZ)
sys.path[0] = str(RAIZ)

if __name__ == "__main__":
    runpy.run_module("nega", run_name="__main__", alter_sys=True)

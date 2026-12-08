"""Rutas compartidas de Nega.

`NEGA_DATA_DIR` permite usar una carpeta de datos aparte (pruebas, RC) sin tocar la
carpeta `datos\\` de la instalación. La leen también los procesos hijos (watchdog,
receptor de bandeja), que heredan el entorno.
"""
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
_env = str(os.environ.get("NEGA_DATA_DIR") or "").strip().strip('"')
DATA_DIR = Path(_env).expanduser() if _env else (ROOT / "datos")

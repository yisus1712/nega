"""Núcleo en Rust: medida del estado de la pantalla y grabadora (solo lectura).

Si el exe no está compilado, las pruebas se saltan: Nega sigue con el código de Python.
"""
import json
import tempfile
import time
import unittest
from pathlib import Path

from nega import nucleo


@unittest.skipUnless(nucleo.disponible(), "núcleo sin compilar (cargo build --release --manifest-path nucleo/Cargo.toml)")
class NucleoTests(unittest.TestCase):
    def test_instantanea_trae_lo_que_hace_falta(self):
        d = nucleo.estado(ttl=0)
        self.assertIsNotNone(d)
        # «estado» llega del proceso vivo; «instantanea» del modo de un solo disparo.
        self.assertIn(d.get("t"), ("estado", "instantanea"))
        self.assertIsInstance(d.get("monitores"), list)
        self.assertGreaterEqual(len(d["monitores"]), 1)
        m = d["monitores"][0]
        for k in ("x", "y", "w", "h", "primario"):
            self.assertIn(k, m)
        self.assertGreater(m["w"], 0)
        self.assertIn("primero", d)
        b = d["barra"]
        self.assertIsInstance(b["visible"], bool)
        self.assertIsInstance(b["autocultar"], bool)
        self.assertIsInstance(d["nega"], list)
        self.assertIn("mem_mb", d["proceso"])

    def test_pantalla_completa_es_booleano(self):
        self.assertIn(nucleo.pantalla_completa(), (True, False))

    def test_grabacion_escribe_json_por_muestra(self):
        with tempfile.TemporaryDirectory() as tmp:
            ruta = Path(tmp) / "grabacion.jsonl"
            p = nucleo.grabar(segundos=1, hz=10, ruta=ruta)
            self.assertIsNotNone(p)
            lineas = [ln for ln in ruta.read_text(encoding="utf-8").splitlines() if ln.strip()]
            self.assertGreaterEqual(len(lineas), 5)
            d = json.loads(lineas[0])
            self.assertEqual(d.get("t"), "muestra")
            self.assertIn("ts", d)
            self.assertIn("barra", d)

    def test_version(self):
        self.assertTrue(nucleo.version())

    def test_el_proceso_se_queda_vivo_y_no_se_arranca_por_consulta(self):
        """Cada consulta no puede costar un proceso nuevo: se usa el mismo y responde rápido."""
        self.assertIsNotNone(nucleo.estado(ttl=0))
        primero = nucleo.pid_proceso()
        self.assertIsNotNone(primero)
        nucleo.estado(ttl=0)
        nucleo.pantalla_completa()
        self.assertEqual(nucleo.pid_proceso(), primero)
        self.assertTrue(nucleo.vivo())
        t0 = time.perf_counter()
        for _ in range(20):
            nucleo.pantalla_completa()
        por_consulta = (time.perf_counter() - t0) / 20
        self.assertLess(por_consulta, 0.05, f"{por_consulta * 1000:.1f} ms por consulta")

    def test_juicio_de_una_ventana(self):
        d = nucleo.juicio_hwnd(0)
        self.assertIsNotNone(d)
        self.assertEqual(d.get("estado"), "saltar")


if __name__ == "__main__":
    unittest.main()

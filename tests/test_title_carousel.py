"""Títulos largos de la isla y del Dock: carrusel en un solo sentido, 3 vueltas y quietos.

La prueba en navegador se hizo aparte; aquí se fija el contrato para que no vuelva el vaivén.
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class TitleCarouselTests(unittest.TestCase):
    def setUp(self):
        self.island = (ROOT / "web" / "island" / "island.js").read_text(encoding="utf-8")
        self.dock = (ROOT / "web" / "dock" / "index.html").read_text(encoding="utf-8")

    def test_island_titles_loop_three_times_in_one_direction(self):
        self.assertIn("const MARQ_LOOPS = 3;", self.island)
        fit = self.island[self.island.index("function fitCompactLine"):self.island.index("function lyricPingPong")]
        self.assertIn("carouselFrames(MARQ_LOOPS", fit)   # 3 vueltas en una sola animación
        self.assertIn("c-copy", fit)                  # la copia que entra por la derecha
        self.assertNotIn("Infinity", fit)             # los títulos no se mueven para siempre
        self.assertIn("_marqDone = true", fit)         # al acabar se queda quieto

    def test_island_lyrics_keep_their_ping_pong(self):
        self.assertIn("if (el._lyric) return lyricPingPong(", self.island)
        self.assertIn("isLyricLine = !!(S.closedTitle && S.line && m.playing);", self.island)
        self.assertIn("setCompactText(text, txt, isLyricLine)", self.island)

    def test_dock_title_loops_three_times_without_going_back(self):
        self.assertIn("DMARQ_LOOPS = 3", self.dock)
        self.assertIn("i < DMARQ_LOOPS", self.dock)          # una copia por vuelta
        self.assertIn("cubic-bezier(.25,.4,.4,1)", self.dock)  # la última vuelta frena suave
        self.assertNotIn("@keyframes dmarq", self.dock)   # el vaivén de antes
        self.assertTrue(re.search(r'className = "mcopy"', self.dock))

    def test_music_bubble_restores_album_art_after_an_activity(self):
        music = self.island[self.island.index('mode = S.closedTitle ? "wide" : "wide-sm"'):]
        music = music[:music.index("else if (S.hudStripOn")]
        self.assertIn('$("#c-art").classList.toggle("on", !!(m.hasArt && artKey))', music)


if __name__ == "__main__":
    unittest.main()

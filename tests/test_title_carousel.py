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
        # letra: con la letra sincronizada sigue lo que se canta; sin ella, ida y vuelta de siempre
        self.assertIn("return lyricPingPong(el, tx, tw - bw);", self.island)
        self.assertIn("if (compactLyrics()) { el._follow = tw - bw;", self.island)
        self.assertIn("isLyricLine = !!(S.closedTitle && line && m.playing);", self.island)
        self.assertIn("const line = rows ? compactLineText(rows, compactLyricAt(rows, compactPos())) : S.line;", self.island)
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


class LyricsViewContract(unittest.TestCase):
    def setUp(self):
        self.js = (ROOT / "web" / "island" / "island.js").read_text(encoding="utf-8")
        self.css = (ROOT / "web" / "island" / "island.css").read_text(encoding="utf-8")

    def test_open_island_shows_the_whole_synced_track(self):
        self.assertIn('class="lyr-track"', self.js)
        self.assertIn("function placeLyricsTrack(", self.js)
        self.assertIn('island.classList.toggle("lyr-synced", synced && open && tab === "music");', self.js)
        self.assertIn("#island.open.music-open.has-lyrics.lyr-synced { height: 336px; }", self.css)
        # sin letra sincronizada la isla conserva su alto de siempre
        self.assertIn("#island.open.music-open.has-lyrics { height: 268px; }", self.css)
        self.assertIn(".m-lyrics.synced .l.gap.cur", self.css)

    def test_bubble_words_do_not_use_the_widget_class(self):
        self.assertIn('class="cw"', self.js)
        self.assertIn("#compact .c-text .cw", self.css)

    def test_backing_vocals_go_on_their_own_smaller_line(self):
        self.assertIn("function renderLyricRow(raw, wt)", self.js)
        self.assertIn("function wordTimes(L, idx)", self.js)
        self.assertIn('<span class="lbg">', self.js)
        self.assertIn(".m-lyrics.synced .l .lbg", self.css)



class DockFullscreenEdgeContract(unittest.TestCase):
    """Con un juego a pantalla completa delante, el borde no despliega la barra. Un vídeo sí."""

    def test_edge_reveal_respects_fullscreen_front(self):
        dock = (ROOT / "web" / "dock" / "index.html").read_text(encoding="utf-8")
        server = (ROOT / "nega" / "server.py").read_text(encoding="utf-8")
        self.assertIn('fetch("/api/local/dock_edge")', dock)
        self.assertIn("if (!j || !j.block) {", dock)
        self.assertIn("function syncFsHide()", dock)
        self.assertIn('"/api/local/dock_edge", self.local_dock_edge', server)

    def test_hidden_dock_takes_no_clicks_over_fullscreen_game(self):
        dock = (ROOT / "web" / "dock" / "index.html").read_text(encoding="utf-8")
        self.assertIn('classList.contains("autohide") && D.fgFullFront && !softFull() && !shellOpen && host.onDockEdge) return { x: 0, y: 0, width: 1, height: 1 }', dock)

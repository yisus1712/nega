import unittest

from nega import lyrics


DOC = """version: '1.0'
lines:
- text: Voices inside my head
  start_ms: 1000
  end_ms: 3500
  words:
  - text: Voices
    start_ms: 1000
  - text: ' inside'
    start_ms: 1600
  - text: ' my head'
    start_ms: 2200
- text: (Echo)
  start_ms: 4000
  end_ms: 5000
  words:
  - text: (Echo)
    start_ms: 4000
"""


class WordSyncTests(unittest.TestCase):
    def test_parse_wordsync_lines_and_words(self):
        rows = lyrics.parse_wordsync(DOC)
        self.assertEqual(len(rows), 2)
        self.assertEqual(rows[0]["text"], "Voices inside my head")
        self.assertAlmostEqual(rows[0]["t"], 1.0)
        self.assertAlmostEqual(rows[0]["end"], 3.5)
        self.assertEqual(len(rows[0]["words"]), 3)
        self.assertAlmostEqual(rows[0]["words"][1][0], 1.6)

    def test_bad_document_gives_nothing(self):
        self.assertFalse(lyrics.parse_wordsync("no: [valid"))

    def test_elige_la_misma_grabacion_al_mismo_compas(self):
        def h(nombre, dur, mueve=0, **k):
            doc = "\n".join(["lines:"] + [f"- text: linea {n}\n  start_ms: {1000 * n + mueve}\n  words:\n  - text: linea\n    start_ms: {1000 * n + mueve}" for n in range(1, 6)])
            return {"trackName": nombre, "artistName": "Nora", "duration": dur, "hasWordSync": True, "lyricsfile": doc, **k}
        data = {"syncedLyrics": "\n".join(f"[00:0{n}.00]linea {n}" for n in range(1, 6))}
        elige = lambda *hits: (lyrics._elige_wordsync(list(hits), "Faro", "Nora", 200, data)[0] or {}).get("trackName")
        self.assertEqual(elige(h("Faro (Live)", 200), h("Nora - Faro", 201), h("Faro", 230)), "Nora - Faro")
        self.assertEqual(elige(h("Faro", 200, 4000), h("Nora - Faro", 202)), "Nora - Faro")
        self.assertIsNone(elige(h("Otra cosa", 200)))


if __name__ == "__main__":
    unittest.main()

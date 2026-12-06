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


if __name__ == "__main__":
    unittest.main()

"""Run from the repository root after installing the wheel."""
import pathlib
import unittest

import mojifolia

SAMPLE = pathlib.Path("bindings/tests/sample.pdf").read_bytes()


class Bindings(unittest.TestCase):
    def test_stored_text_needs_no_models(self):
        page = mojifolia.read_stored(SAMPLE)["pages"][0]
        self.assertEqual(page["source"], "stored")
        self.assertEqual(page["text"], "1. Identification\nCAS 64-17-5")
        sds = mojifolia.read_stored_sds(SAMPLE)
        self.assertEqual(sds["cas_numbers"][0]["number"], "64-17-5")

    def test_errors(self):
        with self.assertRaises(ValueError):
            mojifolia.read_stored(b"%PDF-broken")
        with self.assertRaises(OSError):
            mojifolia.Engine("no-such.toml")

    def test_recognition(self):
        engine = mojifolia.Engine("models/local-v6.toml")
        data = pathlib.Path("tests/fixtures/pages/ja.png").read_bytes()
        page = engine.read(data, language="ja")["pages"][0]
        self.assertEqual(page["source"], "ocr")
        self.assertEqual(len(page["page"]["lines"]), 6)
        with self.assertRaises(ValueError):
            engine.read(data, language="xx")


if __name__ == "__main__":
    unittest.main()

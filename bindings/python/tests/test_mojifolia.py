"""Run from the repository root after installing the wheel."""
import pathlib
import sys
import unittest

import mojifolia

sys.path.insert(0, "bindings/tests")
from sample_pdf import pdf  # noqa: E402


class Bindings(unittest.TestCase):
    def test_stored_text_needs_no_models(self):
        page = mojifolia.read_stored(pdf())["pages"][0]
        self.assertEqual(page["source"], "stored")
        self.assertEqual(page["text"], "1. Identification\nCAS 64-17-5")
        sds = mojifolia.read_stored_sds(pdf())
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

    def test_detection(self):
        engine = mojifolia.Engine("models/local-detect.toml")
        data = pathlib.Path("tests/fixtures/pages/ja.png").read_bytes()
        self.assertEqual(len(engine.detect(data)["regions"]), 6)
        blank = engine.detect_rgb(32, 32, bytes([255]) * (32 * 32 * 3), max_side=640)
        self.assertEqual(blank["regions"], [])
        with self.assertRaises(ValueError):
            engine.detect(data, region=(0, 0, 0, 0))

    @unittest.skipIf(sys.platform in ("win32", "darwin"), "searches real windows there")
    def test_desktop_search_needs_windows_or_macos(self):
        with self.assertRaises(RuntimeError):
            mojifolia.windows()
        with self.assertRaises(RuntimeError):
            mojifolia.TextFinder("models/local-v6.toml")


if __name__ == "__main__":
    unittest.main()

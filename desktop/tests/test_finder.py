"""Search logic with a fake window. The OCR test needs the mojifolia module and
the models, and runs from the repository root."""
import pathlib
import time
import unittest

from desktop_text import Element, Frame, Rect, Status, TextFinder
from desktop_text.backends import Window
from desktop_text.match import matches
from desktop_text.types import PermissionDenied, TargetLost


class Backend:
    def __init__(self, elements=(), frame=None, rect=Rect(-800, 100, 800, 600)):
        self.rect, self._elements, self.frame = rect, list(elements), frame
        self.captures, self.walks, self.error, self.dirty = 0, 0, None, False
        self.passwords = []

    def window(self):
        if self.error:
            raise self.error
        return Window(7, self.rect)

    def elements(self, deadline):
        self.walks += 1
        yield from self._elements

    def capture(self):
        self.captures += 1
        return self.frame

    def secrets(self):
        return self.passwords

    def changed(self):
        return self.dirty

    def close(self):
        pass


class Ocr:
    """Boxes and texts by position, at 2 pixels per point."""

    def __init__(self, lines):
        # The detector gives boxes from the top down.
        self.lines = sorted(lines, key=lambda line: (line[1], line[0]))
        self.detections, self.seen = 0, None

    def prepare(self):
        pass

    def detect(self, frame, region=None):
        self.detections += 1
        self.seen = frame
        boxes = [(x, y, x + 100, y + 40, None, 0.9) for x, y, _ in self.lines]
        if region:
            left, top, width, height = region
            boxes = [b for b in boxes if left <= b[0] < left + width and top <= b[1] < top + height]
        return boxes

    regions = detect

    def read(self, frame, boxes):
        texts = {(x, y): text for x, y, text in self.lines}
        return [(texts[b[0], b[1]], 0.8) for b in boxes]


def frame(fill=0, rect=Rect(-800, 100, 800, 600)):
    return Frame(1600, 1200, bytes([fill]) * (1600 * 1200 * 3), rect)


def button(text, x, y):
    return Element(text, Rect(x, y, 60, 20))


class Matching(unittest.TestCase):
    def test_exact_contains_and_widths(self):
        self.assertTrue(matches("保存", " 保存 "))
        self.assertFalse(matches("保存", "保存先"))
        self.assertTrue(matches("保存", "保存先", "contains"))
        self.assertFalse(matches("OK", "ＯＫ"))
        self.assertTrue(matches("OK", "ＯＫ", nfkc=True))
        self.assertTrue(matches("\u30d0", "\u30cf\u3099"))  # NFC


class Search(unittest.TestCase):
    def test_accessibility_hit_needs_no_picture(self):
        backend = Backend([button("保存先", -700, 200), button("保存", -600, 200)])
        ocr = Ocr([])
        result = TextFinder(backend, ocr).find("保存")
        self.assertEqual((result.status, result.completed), (Status.OK, ("ax",)))
        self.assertEqual((result.hits[0].rect.x, result.hits[0].source), (-600, "ax"))
        self.assertIsNone(result.hits[0].confidence)
        self.assertEqual((backend.captures, ocr.detections), (0, 0))

    def test_ocr_places_text_on_the_screen(self):
        backend = Backend(frame=frame())
        finder = TextFinder(backend, Ocr([(400, 200, "承認"), (200, 100, "承認")]))
        first = finder.find("承認")
        self.assertEqual(first.hits[0].rect, Rect(-700, 150, 50, 20))
        self.assertEqual((first.hits[0].source, first.hits[0].kind), ("ocr", "line"))
        self.assertEqual(len(finder.find_all("承認").hits), 2)

    def test_find_all_merges_both_and_keeps_namesakes(self):
        # The first button is in both; the second only in the picture.
        backend = Backend([button("保存", -700, 150)], frame())
        result = TextFinder(backend, Ocr([(200, 100, "保存"), (600, 100, "保存")])).find_all("保存")
        self.assertEqual([h.source for h in result.hits], ["ax", "ocr"])

    def test_one_capture_for_many_queries(self):
        backend = Backend(frame=frame())
        ocr = Ocr([(0, 0, "開く"), (200, 0, "閉じる")])
        results = TextFinder(backend, ocr).find_many(["開く", "閉じる", "無い"])
        self.assertEqual((backend.captures, ocr.detections), (1, 1))
        self.assertEqual(results["無い"].status, Status.NOT_FOUND)
        self.assertEqual(len(results["閉じる"].hits), 1)

    def test_region(self):
        backend = Backend([button("保存", -100, 600)], frame())
        finder = TextFinder(backend, Ocr([(0, 0, "保存"), (800, 800, "保存")]))
        result = finder.find_all("保存", roi=Rect(350, 350, 200, 200))
        self.assertEqual([h.rect.x for h in result.hits], [-400])

    def test_a_result_is_not_returned_after_the_window_changed(self):
        backend = Backend(frame=frame())
        ocr = Ocr([(0, 0, "保存")])
        finder = TextFinder(backend, ocr, ttl_ms=60_000)
        finder.find("保存")
        finder.find("保存")
        self.assertEqual(backend.captures, 1)  # still valid
        ocr.lines = []
        backend.frame, backend.dirty = frame(1), True
        self.assertEqual(finder.find("保存").status, Status.NOT_FOUND)

    def test_after_the_time_limit_the_window_is_captured_again(self):
        backend = Backend(frame=frame())
        ocr = Ocr([(0, 0, "保存")])
        finder = TextFinder(backend, ocr, ttl_ms=1)
        finder.find("保存")
        time.sleep(0.01)
        finder.find("保存")
        self.assertEqual((backend.captures, ocr.detections), (2, 1))  # same pixels
        time.sleep(0.01)
        ocr.lines, backend.frame = [], frame(1)
        self.assertEqual(finder.find("保存").hits, [])

    def test_failures_are_told_apart(self):
        backend = Backend(frame=frame())
        finder = TextFinder(backend, Ocr([(0, 0, "保存")]))
        self.assertEqual(finder.find("保存", timeout_ms=0).status, Status.TIMEOUT)
        backend.error = TargetLost("gone")
        self.assertEqual(finder.find("保存").status, Status.TARGET_GONE)
        backend.error = PermissionDenied("no")
        self.assertEqual(finder.find("保存").status, Status.ACCESS_DENIED)

    def test_password_fields_are_painted_over_before_ocr(self):
        backend = Backend(frame=frame(255))
        backend.passwords = [Rect(-800, 100, 10, 10)]
        ocr = Ocr([])
        TextFinder(backend, ocr).find("保存")
        self.assertEqual(ocr.seen.rgb[:3], bytes(3))
        self.assertEqual(ocr.seen.rgb[-3:], bytes([255]) * 3)

    def test_whole_pixel_rects_cover_the_text(self):
        hit = TextFinder(Backend([Element("保存", Rect(-100.5, 200.2, 10.2, 5.0))]),
                         None).find("保存").hits[0]
        self.assertEqual(hit.rect_px, (-101, 200, 11, 6))

    def test_negative_origin_offset_and_scale(self):
        # The example of the Windows instructions: client (-1600, 120), region
        # from (100, 50), a hit at (100, 50) of a picture scaled by 2.
        area = Rect(-1600, 120, 800, 600)
        backend = Backend(frame=frame(rect=area), rect=area)
        result = TextFinder(backend, Ocr([(200, 100, "保存")])).find(
            "保存", roi_px=(100, 50, 400, 300))
        self.assertEqual(result.hits[0].rect_px[:2], (-1500, 170))

    def test_empty_query_and_visible_scope(self):
        finder = TextFinder(Backend(), None)
        with self.assertRaises(ValueError):
            finder.find(" ")
        self.assertEqual(finder.find("a", scope="visible").status, Status.BACKEND_UNAVAILABLE)

    def test_without_ocr(self):
        finder = TextFinder(Backend())
        self.assertIn("no OCR", finder.find("保存").reason)
        self.assertEqual(finder.detect_regions().status, Status.BACKEND_UNAVAILABLE)


class RealOcr(unittest.TestCase):
    PAGE = pathlib.Path("tests/fixtures/pages/ja.png")

    def test_mojifolia_finds_a_line_and_reads_it_once(self):
        try:
            import mojifolia  # noqa: F401
            from PIL import Image
        except ImportError:
            self.skipTest("needs the mojifolia module and Pillow")
        import json

        from desktop_text.ocr import MojifoliaOcr

        image = Image.open(self.PAGE).convert("RGB")
        want = json.loads(self.PAGE.with_suffix(".json").read_text("utf-8"))["lines"][0]
        picture = Frame(*image.size, image.tobytes(), Rect(0, 0, *image.size))
        ocr = MojifoliaOcr("models/local-v6.toml", detector="models/local-detect.toml")
        finder = TextFinder(Backend(frame=picture, rect=picture.rect), ocr, ttl_ms=0)
        result = finder.find_all(want["text"], timeout_ms=60_000)
        self.assertEqual(result.status, Status.OK)
        left, top, right, bottom = want["box"]
        self.assertTrue(result.hits[0].rect.holds(((left + right) / 2, (top + bottom) / 2)))
        read = ocr.lines_read
        finder.find_all(want["text"], timeout_ms=60_000)
        self.assertEqual(ocr.lines_read, read)
        self.assertEqual(len(finder.detect_regions().hits), 6)


if __name__ == "__main__":
    unittest.main()

"""Text of a capture through the mojifolia binding.

Lines are read a few at a time, and a line whose pixels were read before is
not read again, so a screen that changed in one place costs one detection and
the lines that changed.
"""
from __future__ import annotations

import collections
import hashlib

from .types import BackendError

BATCH = 8
CACHED_LINES = 4096


class MojifoliaOcr:
    def __init__(self, manifest: str, language: str = "ja", detector: str | None = None,
                 max_side: int = 960):
        self.manifest = manifest
        self.detector_manifest = detector
        self._reader = self._detector = None
        self.language = language
        self.max_side = max_side
        self.lines_read = 0
        self._cache: collections.OrderedDict[bytes, tuple[str, float]] = collections.OrderedDict()

    def prepare(self):
        """Load the models. Recognizers load on the first line they read."""
        return self.reader, self.detector

    def _load(self, manifest):
        try:
            import mojifolia

            return mojifolia.Engine(manifest)
        except (ImportError, OSError, ValueError) as e:
            raise BackendError(
                f"OCR is not available: {e}. Install the mojifolia module and "
                "run scripts/fetch-models.sh") from e

    @property
    def detector(self):
        if self._detector is None:
            self._detector = (self._load(self.detector_manifest)
                              if self.detector_manifest else self.reader)
        return self._detector

    @property
    def reader(self):
        if self._reader is None:
            self._reader = self._load(self.manifest)
        return self._reader

    def regions(self, frame, region=None):
        """Boxes for their position alone, from the detector manifest."""
        return self._boxes(self.detector, frame, region)

    def detect(self, frame, region=None):
        """Boxes to be read, as (left, top, right, bottom, quad, score), top to bottom.

        They come from the reading manifest: the tighter boxes of
        local-detect.toml lose characters when read.
        """
        return self._boxes(self.reader, frame, region)

    def _boxes(self, engine, frame, region):
        found = engine.detect_rgb(frame.width, frame.height, frame.rgb,
                                         max_side=self.max_side, region=region)
        boxes = []
        for r in found["regions"]:
            quad = [(p["x"], p["y"]) for p in r["quad"]]
            xs, ys = [x for x, _ in quad], [y for _, y in quad]
            boxes.append((min(xs), min(ys), max(xs), max(ys), quad, r["score"]))
        return boxes

    def _key(self, frame, box) -> bytes:
        left, top = max(0, int(box[0])), max(0, int(box[1]))
        right, bottom = min(frame.width, int(box[2]) + 1), min(frame.height, int(box[3]) + 1)
        pixels = memoryview(frame.rgb)
        digest = hashlib.blake2b(f"{right - left}x{bottom - top}".encode(), digest_size=16)
        for y in range(top, bottom):
            start = (y * frame.width + left) * 3
            digest.update(pixels[start:start + (right - left) * 3])
        return digest.digest()

    def read(self, frame, boxes):
        """(text, confidence) for each box."""
        keys = [self._key(frame, box) for box in boxes]
        missing = [i for i, key in enumerate(keys) if key not in self._cache]
        if missing:
            page = self.reader.read_regions(frame.width, frame.height, frame.rgb,
                                            [boxes[i][4] for i in missing],
                                            language=self.language)
            self.lines_read += len(missing)
            for i in missing:
                center = ((boxes[i][0] + boxes[i][2]) / 2, (boxes[i][1] + boxes[i][3]) / 2)
                texts, scores = [], []
                # A box can come back as several lines (ruby).
                for line in page["lines"]:
                    xs = [p["x"] for p in line["quad"]]
                    ys = [p["y"] for p in line["quad"]]
                    middle = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2)
                    if (abs(middle[0] - center[0]) <= (boxes[i][2] - boxes[i][0]) / 2
                            and abs(middle[1] - center[1]) <= (boxes[i][3] - boxes[i][1]) / 2):
                        texts.append(line["text"])
                        if line["score"]:
                            scores.append(line["score"]["value"])
                self._cache[keys[i]] = ("".join(texts), min(scores) if scores else 0.0)
        out = []
        for key in keys:
            self._cache.move_to_end(key)
            out.append(self._cache[key])
        while len(self._cache) > CACHED_LINES:
            self._cache.popitem(last=False)
        return out

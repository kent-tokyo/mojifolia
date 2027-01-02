"""Search one window: the accessibility interface first, then its picture."""
from __future__ import annotations

import time

from .match import matches
from .ocr import BATCH
from .types import BackendError, Frame, Hit, Rect, Result, Status

MODES = ("auto", "ax", "uia", "ocr")


def _without(frame, secrets):
    """The frame with password fields painted over, so that they are never read."""
    if not secrets:
        return frame
    sx, sy = frame.width / frame.rect.width, frame.height / frame.rect.height
    rgb = bytearray(frame.rgb)
    for secret in secrets:
        left = max(0, int((secret.x - frame.rect.x) * sx))
        top = max(0, int((secret.y - frame.rect.y) * sy))
        right = min(frame.width, int((secret.x + secret.width - frame.rect.x) * sx + 1))
        bottom = min(frame.height, int((secret.y + secret.height - frame.rect.y) * sy + 1))
        if right > left:
            for y in range(top, bottom):
                start = (y * frame.width + left) * 3
                rgb[start:start + (right - left) * 3] = bytes((right - left) * 3)
    return Frame(frame.width, frame.height, bytes(rgb), frame.rect)


class TextFinder:
    """`backend` gives one fixed window; `ocr` reads its picture.

    A result is used again only for `ttl_ms` and while the backend reports no
    change. After that the window is captured again, and the earlier result is
    returned only if every pixel is the same.
    """

    def __init__(self, backend, ocr=None, ttl_ms: float = 100.0):
        self.backend = backend
        self.ocr = ocr
        self.ttl = ttl_ms / 1000
        self.generation = 0
        self._frame = None
        self._boxes = {}
        self._cache = {}

    @classmethod
    def frontmost(cls, ocr=None, **kwargs):
        from .backends import frontmost

        return cls(frontmost(), ocr, **kwargs)

    @classmethod
    def from_hwnd(cls, hwnd: int, ocr=None, **kwargs):
        """Windows: the window with this handle, whoever owns it now."""
        from .backends import from_hwnd

        return cls(from_hwnd(hwnd), ocr, **kwargs)

    def prepare_ocr(self):
        """Load the models now instead of at the first search that needs them."""
        if self.ocr is not None:
            self.ocr.prepare()

    @classmethod
    def for_window(cls, pid: int, window_id: int, ocr=None, **kwargs):
        from .backends import for_window

        return cls(for_window(pid, window_id), ocr, **kwargs)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def close(self):
        self._frame, self._boxes, self._cache = None, {}, {}
        self.backend.close()

    def find(self, query: str, **kwargs) -> Result:
        """The first match: from the accessibility interface, else the topmost in the picture."""
        return self._search([query], first=True, **kwargs)[query]

    def find_all(self, query: str, **kwargs) -> Result:
        return self._search([query], first=False, **kwargs)[query]

    def find_many(self, queries, **kwargs) -> dict[str, Result]:
        """All matches of several queries from one capture."""
        return self._search(list(queries), first=False, **kwargs)

    def detect_regions(self, roi: Rect | None = None, timeout_ms: float = 1000) -> Result:
        """Where text is, without reading it. Hits have an empty text."""
        start = time.monotonic()
        result = Result()
        try:
            if self.ocr is None:
                raise BackendError("no OCR was given, so regions cannot be detected")
            frame, region, result.area = self._capture(roi)
            if region is not False:
                for box in self.ocr.regions(frame, region):
                    result.hits.append(self._hit("", frame, box, box[5]))
            result.completed = ("ocr",)
            result.status = Status.OK if result.hits else Status.NOT_FOUND
            if time.monotonic() - start > timeout_ms / 1000:
                result.status = Status.TIMEOUT
        except BackendError as e:
            result.status, result.reason = e.status, str(e)
        result.elapsed_ms = (time.monotonic() - start) * 1000
        return result

    def _search(self, queries, first, match="exact", mode="auto", roi=None,
                timeout_ms=1000, ax_budget_ms=100, nfkc=False, scope="window",
                roi_px=None):
        start = time.monotonic()
        deadline = start + timeout_ms / 1000
        if mode not in MODES:
            raise ValueError("mode is 'auto', 'ax' (also 'uia') or 'ocr'")
        mode = "ax" if mode == "uia" else mode
        if scope not in ("window", "visible"):
            raise ValueError("scope is 'window' or 'visible'")
        if roi_px is not None:
            roi = Rect(*roi_px)
        if not all(queries) or not all(q.strip() for q in queries):
            raise ValueError("the query is empty")
        matches("", "", match)  # rejects an unknown match
        results = {q: Result() for q in queries}
        done = []
        timed_out = False
        try:
            if scope == "visible":
                raise BackendError("scope='visible' is not implemented")
            window = self.backend.window()  # raises TargetLost
            area = window.rect if roi is None else window.rect.intersect(
                Rect(window.rect.x + roi.x, window.rect.y + roi.y, roi.width, roi.height))
            for r in results.values():
                r.area = area
            key = (tuple(queries), first, match, mode, roi, nfkc)
            cached = self._cache.get(key)
            if cached and start - cached[0] < self.ttl and not self.backend.changed():
                return self._copy(cached[1], start)
            if area is None:
                return self._finish(results, (), False, start)
            if mode != "ocr":
                limit = deadline if mode == "ax" else min(deadline, start + ax_budget_ms / 1000)
                complete = self._search_ax(results, queries, area, match, nfkc, first, limit)
                if complete:
                    done.append("ax")
                elif mode == "ax":
                    timed_out = True
            wanted = [q for q in queries if not (first and results[q].hits)]
            if mode != "ax" and wanted and self.ocr is not None:
                if time.monotonic() >= deadline:
                    timed_out = True
                else:
                    timed_out = self._search_ocr(results, wanted, roi, match, nfkc, first, deadline)
                    if not timed_out:
                        done.append("ocr")
            done = tuple(done)
            if mode == "auto" and self.ocr is None and wanted:
                for r in results.values():
                    r.reason = "no OCR was given, so only the accessibility interface was searched"
            out = self._finish(results, done, timed_out, start)
            if not timed_out:
                self._cache[key] = (time.monotonic(), out)
            return out
        except BackendError as e:
            self._cache.clear()
            for r in results.values():
                r.status = Status.PARTIAL if r.hits else e.status
                r.reason = str(e)
                r.elapsed_ms = (time.monotonic() - start) * 1000
            return results

    def _finish(self, results, done, timed_out, start):
        for r in results.values():
            r.completed = done
            r.hits.sort(key=lambda h: (h.source != "ax", h.rect.y, h.rect.x))
            if timed_out and not r.hits:
                r.status = Status.TIMEOUT
            elif timed_out:
                r.status = Status.PARTIAL
            else:
                r.status = Status.OK if r.hits else Status.NOT_FOUND
            r.elapsed_ms = (time.monotonic() - start) * 1000
        return results

    def _copy(self, results, start):
        elapsed = (time.monotonic() - start) * 1000
        return {q: Result(list(r.hits), r.status, elapsed, r.area, r.completed, r.reason)
                for q, r in results.items()}

    def _search_ax(self, results, queries, area, match, nfkc, first, deadline):
        """True if every element was looked at, or every query has its first match."""
        window_id = self.backend.window().id
        for element in self.backend.elements(deadline):
            rect = element.rect.intersect(area)
            if rect is None:
                continue  # scrolled out or outside the region
            for q in queries:
                if first and results[q].hits:
                    continue
                if matches(q, element.text, match, nfkc):
                    results[q].hits.append(Hit(element.text, rect, element.kind, "ax", None,
                                               window_id, time.monotonic(), self.generation))
            if first and all(r.hits for r in results.values()):
                return True
        return time.monotonic() < deadline

    def _capture(self, roi):
        """The frame, the region in its pixels (None: all of it, False: nothing) and the area."""
        frame = _without(self.backend.capture(), self.backend.secrets())
        last = self._frame
        if last is None or (frame.width, frame.height, frame.rect) != (
                last.width, last.height, last.rect) or frame.rgb != last.rgb:
            self.generation += 1
            self._boxes = {}
            self._cache = {}
        self._frame = frame
        if roi is None:
            return frame, None, frame.rect
        sx, sy = frame.width / frame.rect.width, frame.height / frame.rect.height
        left, top = max(0, int(roi.x * sx)), max(0, int(roi.y * sy))
        right = min(frame.width, int((roi.x + roi.width) * sx + 0.5))
        bottom = min(frame.height, int((roi.y + roi.height) * sy + 0.5))
        area = Rect(frame.rect.x + left / sx, frame.rect.y + top / sy,
                    max(0, right - left) / sx, max(0, bottom - top) / sy)
        if right <= left or bottom <= top:
            return frame, False, area
        return frame, (left, top, right - left, bottom - top), area

    def _detect(self, frame, region):
        if region not in self._boxes:
            self._boxes[region] = self.ocr.detect(frame, region)
        return self._boxes[region]

    def _hit(self, text, frame, box, confidence):
        sx, sy = frame.rect.width / frame.width, frame.rect.height / frame.height
        rect = Rect(frame.rect.x + box[0] * sx, frame.rect.y + box[1] * sy,
                    (box[2] - box[0]) * sx, (box[3] - box[1]) * sy)
        return Hit(text, rect, "line", "ocr", confidence, self.backend.window().id,
                   time.monotonic(), self.generation)

    def _search_ocr(self, results, queries, roi, match, nfkc, first, deadline):
        """True if the deadline passed before every line was read."""
        frame, region, _ = self._capture(roi)
        if region is False:
            return False
        boxes = self._detect(frame, region)
        for at in range(0, len(boxes), BATCH):
            if time.monotonic() >= deadline:
                return True
            batch = boxes[at:at + BATCH]
            for box, (text, confidence) in zip(batch, self.ocr.read(frame, batch)):
                for q in queries:
                    if first and results[q].hits:
                        continue
                    if not matches(q, text, match, nfkc):
                        continue
                    hit = self._hit(text, frame, box, confidence)
                    # The same text at the same place is the same thing.
                    if not any(h.rect.holds(hit.rect.center) and matches(q, h.text, match, nfkc)
                               for h in results[q].hits):
                        results[q].hits.append(hit)
            if first and all(results[q].hits for q in queries):
                return False
        return False

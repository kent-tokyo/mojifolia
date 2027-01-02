"""Values shared by the finder and the platform backends.

A screen rectangle is in the units the input functions of the system take:
points on macOS, physical pixels on Windows. The origin is the top left of the
main screen, so coordinates can be negative.
"""
from __future__ import annotations

import enum
import math
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Rect:
    x: float
    y: float
    width: float
    height: float

    @property
    def center(self) -> tuple[float, float]:
        return self.x + self.width / 2, self.y + self.height / 2

    def intersect(self, other: "Rect") -> "Rect | None":
        x, y = max(self.x, other.x), max(self.y, other.y)
        right = min(self.x + self.width, other.x + other.width)
        bottom = min(self.y + self.height, other.y + other.height)
        return Rect(x, y, right - x, bottom - y) if right > x and bottom > y else None

    def holds(self, point: tuple[float, float]) -> bool:
        return (self.x <= point[0] <= self.x + self.width
                and self.y <= point[1] <= self.y + self.height)


@dataclass(frozen=True)
class Element:
    """A visible element as the accessibility interface of the system reports it."""

    text: str
    rect: Rect
    #: "element" for the frame of the whole element, "text_range" for the text alone.
    kind: str = "element"


@dataclass(frozen=True)
class Frame:
    """A capture of the window: RGB pixels, row major, and where they are."""

    width: int
    height: int
    rgb: bytes
    rect: Rect


@dataclass(frozen=True)
class Hit:
    text: str
    rect: Rect
    kind: str  # "text_range", "line" or "element"
    source: str  # "ax" or "ocr"
    confidence: float | None  # None for the accessibility interface
    window_id: int
    captured_at: float  # time.monotonic()
    generation: int

    @property
    def rect_px(self) -> tuple[int, int, int, int]:
        """Whole (x, y, width, height) around the rect. Physical pixels on Windows."""
        x, y = math.floor(self.rect.x), math.floor(self.rect.y)
        return (x, y, math.ceil(self.rect.x + self.rect.width) - x,
                math.ceil(self.rect.y + self.rect.height) - y)


class Status(str, enum.Enum):
    OK = "ok"
    NOT_FOUND = "not_found"
    TIMEOUT = "timeout"
    PARTIAL = "partial"
    ACCESS_DENIED = "access_denied"
    TARGET_GONE = "target_gone"
    MINIMIZED = "minimized"
    CAPTURE_FAILED = "capture_failed"
    BACKEND_UNAVAILABLE = "backend_unavailable"


@dataclass
class Result:
    hits: list[Hit] = field(default_factory=list)
    status: Status = Status.NOT_FOUND
    elapsed_ms: float = 0.0
    #: The area that was searched, and which of "ax" and "ocr" were completed.
    area: Rect | None = None
    completed: tuple[str, ...] = ()
    reason: str = ""


class BackendError(Exception):
    status = Status.BACKEND_UNAVAILABLE


class PermissionDenied(BackendError):
    status = Status.ACCESS_DENIED


class TargetLost(BackendError):
    status = Status.TARGET_GONE


class Minimized(BackendError):
    status = Status.MINIMIZED


class CaptureFailed(BackendError):
    status = Status.CAPTURE_FAILED

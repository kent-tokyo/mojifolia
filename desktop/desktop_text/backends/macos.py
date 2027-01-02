"""macOS: AXUIElement for elements, ScreenCaptureKit (macOS 14+) for pictures.

Needs the Accessibility and the Screen Recording permission for the program
that runs Python. Not yet run on a Mac.
"""
import threading
import time

import ApplicationServices as AX
import Quartz
import ScreenCaptureKit as SCK

from ..types import BackendError, CaptureFailed, Element, Frame, PermissionDenied, Rect, TargetLost
from . import Window

MAX_NODES = 5000


def _windows():
    options = Quartz.kCGWindowListOptionOnScreenOnly | Quartz.kCGWindowListExcludeDesktopElements
    return Quartz.CGWindowListCopyWindowInfo(options, Quartz.kCGNullWindowID) or []


def _rect(info):
    b = info[Quartz.kCGWindowBounds]
    return Rect(b["X"], b["Y"], b["Width"], b["Height"])


def _attribute(element, name):
    error, value = AX.AXUIElementCopyAttributeValue(element, name, None)
    if error == AX.kAXErrorAPIDisabled:
        raise PermissionDenied("allow this program under Privacy & Security > Accessibility")
    return value if error == AX.kAXErrorSuccess else None


def _frame_of(element):
    position, size = _attribute(element, "AXPosition"), _attribute(element, "AXSize")
    if position is None or size is None:
        return None
    ok1, point = AX.AXValueGetValue(position, AX.kAXValueCGPointType, None)
    ok2, extent = AX.AXValueGetValue(size, AX.kAXValueCGSizeType, None)
    return Rect(point.x, point.y, extent.width, extent.height) if ok1 and ok2 else None


class Backend:
    def __init__(self, pid: int, window_id: int):
        if not AX.AXIsProcessTrusted():
            raise PermissionDenied("allow this program under Privacy & Security > Accessibility")
        self.pid, self.id = pid, window_id
        self.app = AX.AXUIElementCreateApplication(pid)
        AX.AXUIElementSetMessagingTimeout(self.app, 0.1)

    def window(self):
        for info in _windows():
            if info[Quartz.kCGWindowNumber] == self.id and info[Quartz.kCGWindowOwnerPID] == self.pid:
                return Window(self.id, _rect(info))
        raise TargetLost("the window is closed, minimized or on another space")

    def _ax_window(self):
        """The accessibility window with the same frame. Two such windows are an error."""
        rect = self.window().rect
        same = []
        for candidate in _attribute(self.app, "AXWindows") or []:
            frame = _frame_of(candidate)
            if frame and all(abs(a - b) <= 2 for a, b in zip(
                    (frame.x, frame.y, frame.width, frame.height),
                    (rect.x, rect.y, rect.width, rect.height))):
                same.append(candidate)
        if len(same) != 1:
            raise BackendError(f"{len(same)} accessibility windows match the window")
        return same[0]

    def elements(self, deadline: float):
        queue = [self._ax_window()]
        seen = 0
        while queue and seen < MAX_NODES and time.monotonic() < deadline:
            element = queue.pop(0)
            seen += 1
            if _attribute(element, "AXHidden"):
                continue
            if _attribute(element, "AXSubrole") != "AXSecureTextField":
                texts = [_attribute(element, "AXTitle")]
                role = _attribute(element, "AXRole")
                if role in ("AXStaticText", "AXTextField", "AXTextArea", "AXComboBox", "AXCell"):
                    texts.append(_attribute(element, "AXValue"))
                rect = _frame_of(element)
                for text in texts:
                    if isinstance(text, str) and text.strip() and rect:
                        yield Element(str(text), rect)
            children = (_attribute(element, "AXVisibleChildren")
                        or _attribute(element, "AXChildren") or [])
            queue.extend(children)

    def secrets(self):
        queue, found, seen = [self._ax_window()], [], 0
        deadline = time.monotonic() + 0.2
        while queue and seen < MAX_NODES:
            if time.monotonic() >= deadline:
                raise BackendError("password fields could not be ruled out in time")
            element = queue.pop(0)
            seen += 1
            if _attribute(element, "AXSubrole") == "AXSecureTextField":
                rect = _frame_of(element)
                if rect:
                    found.append(rect)
            queue.extend(_attribute(element, "AXChildren") or [])
        return found

    def capture(self) -> Frame:
        if not Quartz.CGPreflightScreenCaptureAccess():
            raise PermissionDenied("allow this program under Privacy & Security > Screen Recording")
        rect = self.window().rect
        content = _wait(lambda done: SCK.SCShareableContent.getShareableContentWithCompletionHandler_(done))
        window = next((w for w in content.windows() if w.windowID() == self.id), None)
        if window is None:
            raise TargetLost("the window cannot be captured")
        only = SCK.SCContentFilter.alloc().initWithDesktopIndependentWindow_(window)
        config = SCK.SCStreamConfiguration.alloc().init()
        scale = only.pointPixelScale()
        config.setWidth_(int(rect.width * scale))
        config.setHeight_(int(rect.height * scale))
        config.setShowsCursor_(False)
        config.setIgnoreShadowsSingleWindow_(True)
        image = _wait(lambda done: SCK.SCScreenshotManager.captureImageWithFilter_configuration_completionHandler_(
            only, config, done))
        return Frame(*_rgb(image), rect)

    def changed(self) -> bool:
        # No AXObserver yet: only the time limit of the finder keeps a result.
        return False

    def close(self):
        pass


def _wait(call):
    finished, out = threading.Event(), []

    def done(value, error):
        out.append((value, error))
        finished.set()

    call(done)
    if not finished.wait(2.0):
        raise CaptureFailed("screen capture did not answer")
    value, error = out[0]
    if error is not None:
        raise CaptureFailed(f"screen capture failed: {error}")
    return value


def _rgb(image):
    """Width, height and RGB bytes of a CGImage."""
    width, height = Quartz.CGImageGetWidth(image), Quartz.CGImageGetHeight(image)
    data = bytearray(width * height * 4)
    context = Quartz.CGBitmapContextCreate(
        data, width, height, 8, width * 4, Quartz.CGColorSpaceCreateDeviceRGB(),
        Quartz.kCGImageAlphaNoneSkipLast | Quartz.kCGBitmapByteOrder32Big)
    Quartz.CGContextDrawImage(context, Quartz.CGRectMake(0, 0, width, height), image)
    rgb = bytearray(width * height * 3)
    for channel in range(3):
        rgb[channel::3] = data[channel::4]
    return width, height, bytes(rgb)


def for_window(pid: int, window_id: int) -> Backend:
    return Backend(pid, window_id)


def frontmost() -> Backend:
    # The list is front to back; layer 0 holds ordinary application windows.
    for info in _windows():
        if info.get(Quartz.kCGWindowLayer) == 0:
            return Backend(info[Quartz.kCGWindowOwnerPID], info[Quartz.kCGWindowNumber])
    raise TargetLost("no application window is on screen")

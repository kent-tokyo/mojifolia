"""Windows: UI Automation through comtypes for elements, PrintWindow for pictures.

UI Automation runs on one thread of its own, in the multithreaded apartment, so
that a provider that hangs cannot hold the caller past the deadline. Rectangles
are physical pixels: every thread that asks for one is made per-monitor DPI
aware for the call, and the setting of the host program is left alone. Only the
client area of the window is searched.
"""
import contextlib
import ctypes
import ctypes.wintypes as wt
import queue
import sys
import threading
import time

from ..types import BackendError, CaptureFailed, Element, Frame, Minimized, Rect, TargetLost
from . import Window

MAX_NODES = 5000
PER_MONITOR_V2 = ctypes.c_void_p(-4)

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

for function, result, arguments in [
        (user32.SetThreadDpiAwarenessContext, ctypes.c_void_p, [ctypes.c_void_p]),
        (user32.GetForegroundWindow, wt.HWND, []),
        (user32.GetDC, wt.HDC, [wt.HWND]),
        (user32.ReleaseDC, ctypes.c_int, [wt.HWND, wt.HDC]),
        (user32.PrintWindow, wt.BOOL, [wt.HWND, wt.HDC, wt.UINT]),
        (user32.GetClientRect, wt.BOOL, [wt.HWND, ctypes.POINTER(wt.RECT)]),
        (user32.ClientToScreen, wt.BOOL, [wt.HWND, ctypes.POINTER(wt.POINT)]),
        (user32.GetWindowThreadProcessId, wt.DWORD, [wt.HWND, ctypes.POINTER(wt.DWORD)]),
        (user32.IsWindow, wt.BOOL, [wt.HWND]),
        (user32.IsIconic, wt.BOOL, [wt.HWND]),
        (kernel32.OpenProcess, wt.HANDLE, [wt.DWORD, wt.BOOL, wt.DWORD]),
        (kernel32.CloseHandle, wt.BOOL, [wt.HANDLE]),
        (kernel32.GetProcessTimes, wt.BOOL, [wt.HANDLE] + [ctypes.POINTER(wt.FILETIME)] * 4),
        (gdi32.CreateCompatibleDC, wt.HDC, [wt.HDC]),
        (gdi32.CreateCompatibleBitmap, wt.HBITMAP, [wt.HDC, ctypes.c_int, ctypes.c_int]),
        (gdi32.SelectObject, wt.HGDIOBJ, [wt.HDC, wt.HGDIOBJ]),
        (gdi32.DeleteObject, wt.BOOL, [wt.HGDIOBJ]),
        (gdi32.DeleteDC, wt.BOOL, [wt.HDC]),
        (gdi32.GetDIBits, ctypes.c_int, [wt.HDC, wt.HBITMAP, wt.UINT, wt.UINT,
                                         ctypes.c_void_p, ctypes.c_void_p, wt.UINT])]:
    function.restype, function.argtypes = result, arguments


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wt.DWORD), ("biWidth", wt.LONG), ("biHeight", wt.LONG),
                ("biPlanes", wt.WORD), ("biBitCount", wt.WORD), ("biCompression", wt.DWORD),
                ("biSizeImage", wt.DWORD), ("biXPelsPerMeter", wt.LONG),
                ("biYPelsPerMeter", wt.LONG), ("biClrUsed", wt.DWORD),
                ("biClrImportant", wt.DWORD)]


@contextlib.contextmanager
def _physical_pixels():
    old = user32.SetThreadDpiAwarenessContext(PER_MONITOR_V2)
    try:
        yield
    finally:
        if old:
            user32.SetThreadDpiAwarenessContext(old)


def _owner(hwnd):
    owner = wt.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    return owner.value


def _started(pid):
    """When the process started, so that a reused pid is not taken for it."""
    handle = kernel32.OpenProcess(0x1000, False, pid)  # query limited information
    if not handle:
        return None
    try:
        times = [wt.FILETIME() for _ in range(4)]
        if not kernel32.GetProcessTimes(handle, *map(ctypes.byref, times)):
            return None
        return times[0].dwHighDateTime, times[0].dwLowDateTime
    finally:
        kernel32.CloseHandle(handle)


class _Automation:
    """The UI Automation thread. One request runs at a time."""

    def __init__(self):
        self.requests = queue.Queue()
        self.busy = threading.Lock()
        threading.Thread(target=self._run, daemon=True).start()

    def _run(self):
        sys.coinit_flags = 0  # multithreaded apartment
        try:
            import comtypes
            import comtypes.client

            user32.SetThreadDpiAwarenessContext(PER_MONITOR_V2)
            with contextlib.suppress(OSError):
                comtypes.CoInitializeEx(0)
            comtypes.client.GetModule("UIAutomationCore.dll")
            from comtypes.gen import UIAutomationClient as uia

            automation = comtypes.client.CreateObject(
                uia.CUIAutomation, interface=uia.IUIAutomation)
            error = None
        except Exception as e:  # reported to whoever asks
            error = e
        while True:
            work, answers = self.requests.get()
            try:
                if error:
                    raise BackendError(f"UI Automation is not available: {error}")
                work(uia, automation, answers)
                answers.put(("done", None))
            except Exception as e:
                answers.put(("error", e))
            finally:
                self.busy.release()

    def stream(self, work, deadline):
        """What `work` puts into its queue, until it ends or the deadline passes."""
        if not self.busy.acquire(timeout=max(0.0, deadline - time.monotonic())):
            raise BackendError("UI Automation is still busy with an earlier request")
        answers = queue.Queue()
        self.requests.put((work, answers))
        while True:
            try:
                kind, value = answers.get(timeout=max(0.0, deadline - time.monotonic()))
            except queue.Empty:
                return  # late answers are dropped with the queue
            if kind == "done":
                return
            if kind == "error":
                if isinstance(value, BackendError):
                    raise value
                raise BackendError(f"UI Automation failed: {value}")
            yield value


_automation = None


def _uia():
    global _automation
    if _automation is None:
        _automation = _Automation()
    return _automation


def _rect(r):
    return Rect(r.left, r.top, r.right - r.left, r.bottom - r.top)


def _find(uia, automation, hwnd, passwords_only):
    """Every wanted element of the window with its properties in one call."""
    cache = automation.CreateCacheRequest()
    for name in ("Name", "BoundingRectangle", "IsOffscreen", "IsPassword", "ControlType"):
        cache.AddProperty(getattr(uia, f"UIA_{name}PropertyId"))
    cache.AddPattern(uia.UIA_ValuePatternId)
    cache.AddProperty(uia.UIA_ValueValuePropertyId)
    condition = (automation.CreatePropertyCondition(uia.UIA_IsPasswordPropertyId, True)
                 if passwords_only else automation.ControlViewCondition)
    root = automation.ElementFromHandle(hwnd)
    found = root.FindAllBuildCache(uia.TreeScope_Subtree, condition, cache)
    for i in range(min(found.Length, MAX_NODES)):
        yield found.GetElement(i)


class Backend:
    def __init__(self, hwnd: int, pid: int | None = None):
        if not user32.IsWindow(hwnd):
            raise TargetLost("no such window")
        self.id = hwnd
        self.pid = _owner(hwnd)
        if pid is not None and pid != self.pid:
            raise TargetLost("the window belongs to another process")
        self.started = _started(self.pid)

    def window(self):
        if not user32.IsWindow(self.id) or _owner(self.id) != self.pid \
                or _started(self.pid) != self.started:
            raise TargetLost("the window is closed or belongs to another process now")
        if user32.IsIconic(self.id):
            raise Minimized("the window is minimized")
        with _physical_pixels():
            client, origin = wt.RECT(), wt.POINT(0, 0)
            user32.GetClientRect(self.id, ctypes.byref(client))
            user32.ClientToScreen(self.id, ctypes.byref(origin))
        return Window(self.id, Rect(origin.x, origin.y, client.right, client.bottom))

    def elements(self, deadline: float):
        self.window()
        hwnd = self.id

        def work(uia, automation, answers):
            for element in _find(uia, automation, hwnd, False):
                if element.CachedIsOffscreen or element.CachedIsPassword:
                    continue
                rect = element.CachedBoundingRectangle
                if rect.right <= rect.left or rect.bottom <= rect.top:
                    continue
                value = element.GetCachedPropertyValue(uia.UIA_ValueValuePropertyId)
                for text in dict.fromkeys((element.CachedName, value)):
                    if isinstance(text, str) and text.strip():
                        answers.put(("item", Element(text, _rect(rect))))

        yield from _uia().stream(work, deadline)

    def secrets(self):
        hwnd = self.id

        def work(uia, automation, answers):
            for element in _find(uia, automation, hwnd, True):
                answers.put(("item", _rect(element.CachedBoundingRectangle)))
            answers.put(("item", None))  # every password field was reported

        found = list(_uia().stream(work, time.monotonic() + 1.0))
        if not found or found[-1] is not None:
            raise BackendError("password fields could not be ruled out in time")
        return found[:-1]

    def capture(self) -> Frame:
        rect = self.window().rect
        width, height = int(rect.width), int(rect.height)
        if width <= 0 or height <= 0:
            raise CaptureFailed("the window has no client area")
        with _physical_pixels():
            screen = user32.GetDC(self.id)
            memory = gdi32.CreateCompatibleDC(screen)
            bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
            old = gdi32.SelectObject(memory, bitmap)
            try:
                # Client area only, also what the GPU composes.
                printed = user32.PrintWindow(self.id, memory, 1 | 2)
                gdi32.SelectObject(memory, old)
                header = BITMAPINFOHEADER(
                    ctypes.sizeof(BITMAPINFOHEADER), width, -height, 1, 32)
                data = (ctypes.c_ubyte * (width * height * 4))()
                if not printed or gdi32.GetDIBits(
                        memory, bitmap, 0, height, data, ctypes.byref(header), 0) != height:
                    raise CaptureFailed("the window could not be captured")
            finally:
                gdi32.DeleteObject(bitmap)
                gdi32.DeleteDC(memory)
                user32.ReleaseDC(self.id, screen)
        bgra = bytes(data)
        rgb = bytearray(width * height * 3)
        rgb[0::3], rgb[1::3], rgb[2::3] = bgra[2::4], bgra[1::4], bgra[0::4]
        return Frame(width, height, bytes(rgb), rect)

    def changed(self) -> bool:
        # No event hook yet: only the time limit of the finder keeps a result.
        return False

    def close(self):
        pass


def for_window(pid: int, window_id: int) -> Backend:
    return Backend(window_id, pid)


def from_hwnd(hwnd: int) -> Backend:
    return Backend(hwnd)


def frontmost() -> Backend:
    handle = user32.GetForegroundWindow()
    if not handle:
        raise TargetLost("no window is in front")
    return Backend(handle)

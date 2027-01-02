"""One backend per system. Each is fixed to one window for its whole life.

A backend has:
  window()            an object with `id` and `rect`; raises TargetLost
  elements(deadline)  visible Elements with text, until time.monotonic() passes
  capture()           a Frame of the window
  secrets()           screen rects of password fields, painted over before OCR
  changed()           whether the window may have changed since the last call
  close()
Password fields are never read.
"""
import sys
from collections import namedtuple

Window = namedtuple("Window", "id rect")


def _module():
    if sys.platform == "darwin":
        from . import macos

        return macos
    if sys.platform == "win32":
        from . import windows

        return windows
    raise NotImplementedError("desktop_text supports macOS and Windows")


def frontmost():
    return _module().frontmost()


def for_window(pid: int, window_id: int):
    return _module().for_window(pid, window_id)


def from_hwnd(hwnd: int):
    if sys.platform != "win32":
        raise NotImplementedError("from_hwnd is for Windows")
    return _module().from_hwnd(hwnd)

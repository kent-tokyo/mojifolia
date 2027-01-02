"""python -m desktop_text: find text in a window from the command line.

  python -m desktop_text list
  python -m desktop_text find 保存 --hwnd 0x2045c        (Windows)
  python -m desktop_text find 保存 --window 123:456      (pid:window id)
"""
import argparse
import sys

from . import TextFinder


def windows():
    """(id, pid, title) of the application windows on screen."""
    if sys.platform == "darwin":
        from .backends.macos import _windows

        import Quartz

        for info in _windows():
            if info.get(Quartz.kCGWindowLayer) == 0:
                yield (f"{info[Quartz.kCGWindowOwnerPID]}:{info[Quartz.kCGWindowNumber]}",
                       info[Quartz.kCGWindowOwnerPID],
                       f"{info.get(Quartz.kCGWindowOwnerName, '')} "
                       f"{info.get(Quartz.kCGWindowName, '')}")
        return
    import ctypes
    import ctypes.wintypes as wt

    user32 = ctypes.WinDLL("user32")
    found = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def each(hwnd, _):
        title = ctypes.create_unicode_buffer(256)
        if user32.IsWindowVisible(hwnd) and user32.GetWindowTextW(hwnd, title, 256):
            owner = wt.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            found.append((hex(hwnd), owner.value, title.value))
        return True

    user32.EnumWindows(each, 0)
    yield from found


def main(argv=None):
    p = argparse.ArgumentParser(prog="desktop_text")
    sub = p.add_subparsers(dest="command", required=True)
    sub.add_parser("list", help="list windows")
    find = sub.add_parser("find", help="print where a text is")
    find.add_argument("query")
    target = find.add_mutually_exclusive_group(required=True)
    target.add_argument("--hwnd", type=lambda s: int(s, 0), help="Windows handle")
    target.add_argument("--window", help="pid:window id")
    find.add_argument("--mode", choices=["auto", "ax", "uia", "ocr"], default="auto")
    find.add_argument("--match", choices=["exact", "contains"], default="exact")
    find.add_argument("--all", action="store_true")
    find.add_argument("--models", help="mojifolia manifest, to read pictures too")
    find.add_argument("--timeout-ms", type=int, default=2000)
    args = p.parse_args(argv)
    if args.command == "list":
        for window, pid, title in windows():
            print(window, pid, title, sep="\t")
        return 0
    ocr = None
    if args.models:
        from .ocr import MojifoliaOcr

        ocr = MojifoliaOcr(args.models)
    if args.hwnd is not None:
        finder = TextFinder.from_hwnd(args.hwnd, ocr)
    else:
        pid, window = args.window.split(":")
        finder = TextFinder.for_window(int(pid), int(window, 0), ocr)
    with finder:
        search = finder.find_all if args.all else finder.find
        result = search(args.query, mode=args.mode, match=args.match, timeout_ms=args.timeout_ms)
    for hit in result.hits:
        print(*hit.rect_px, hit.kind, hit.source, hit.text, sep="\t")
    print(f"{result.status.value} {result.elapsed_ms:.0f} ms {result.reason}", file=sys.stderr)
    return 0 if result.hits else 1


if __name__ == "__main__":
    sys.exit(main())

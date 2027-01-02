#!/usr/bin/env python3
"""Time searches of one window: python bench.py <query> --hwnd 0x2045c --models <toml>

Each condition runs 10 times to warm up and then --runs times. `cached` searches
the same unchanged window within the time limit of a result; the others look
again every time. Run from the desktop folder.
"""
import argparse
import platform
import statistics
import time

from desktop_text import TextFinder

p = argparse.ArgumentParser()
p.add_argument("query")
p.add_argument("--hwnd", type=lambda s: int(s, 0))
p.add_argument("--window", help="pid:window id")
p.add_argument("--models")
p.add_argument("--runs", type=int, default=100)
args = p.parse_args()

ocr = None
if args.models:
    from desktop_text.ocr import MojifoliaOcr

    ocr = MojifoliaOcr(args.models)


def finder(ttl_ms):
    if args.hwnd is not None:
        return TextFinder.from_hwnd(args.hwnd, ocr, ttl_ms=ttl_ms)
    pid, window = args.window.split(":")
    return TextFinder.for_window(int(pid), int(window, 0), ocr, ttl_ms=ttl_ms)


print(platform.platform(), platform.processor())
print("| condition | status | p50 ms | p95 ms | max ms | timeouts | lines read |")
print("|---|---|---|---|---|---|---|")
conditions = [("ax", "ax", 0), ("auto", "auto", 0), ("cached", "auto", 60_000)]
if ocr:
    conditions += [("ocr, unchanged picture", "ocr", 0), ("ocr, every line", "ocr", 0)]
for name, mode, ttl in conditions:
    target = finder(ttl)
    times, statuses, timeouts = [], set(), 0
    for run in range(args.runs + 10):
        if name == "ocr, every line":
            ocr._cache.clear()
        before = ocr.lines_read if ocr else 0
        if run == 10:
            lines = before
        start = time.perf_counter()
        result = target.find(args.query, mode=mode, timeout_ms=5000)
        if run >= 10:
            times.append((time.perf_counter() - start) * 1000)
            statuses.add(result.status.value)
            timeouts += result.status.value == "timeout"
    times.sort()
    print(f"| {name} | {', '.join(sorted(statuses))} | {statistics.median(times):.1f} | "
          f"{times[int(len(times) * 0.95) - 1]:.1f} | {times[-1]:.1f} | {timeouts} | "
          f"{ocr.lines_read - lines if ocr else 0} |")

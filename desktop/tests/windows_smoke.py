"""Search a real window on Windows. Run from the repository root."""
import pathlib
import subprocess
import sys
import time

from desktop_text import TextFinder
from desktop_text.__main__ import windows
from desktop_text.ocr import MojifoliaOcr

app = subprocess.Popen(["powershell", "-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File",
                        str(pathlib.Path(__file__).with_name("windows_app.ps1"))])
try:
    handle = None
    for _ in range(100):
        handle = next((int(w, 16) for w, _, title in windows()
                       if title == "desktop_text test"), None)
        if handle:
            break
        time.sleep(0.2)
    assert handle, "the test window did not open"
    time.sleep(1)
    with TextFinder.from_hwnd(handle, MojifoliaOcr("models/local-v6.toml")) as finder:
        area = finder.backend.window().rect

        saved = finder.find("保存", mode="uia", timeout_ms=5000)
        print(saved)
        assert saved.status == "ok" and saved.completed == ("ax",)
        assert len(finder.find_all("保存", mode="uia", timeout_ms=5000).hits) == 1
        assert finder.find("himitsu", match="contains", mode="uia",
                           timeout_ms=5000).hits == []
        x, y = saved.hits[0].rect.center
        assert area.holds((x, y)), (area, saved.hits[0].rect)

        drawn = finder.find("承認", timeout_ms=30_000)
        print(drawn)
        assert drawn.status == "ok" and drawn.hits[0].source == "ocr"
        x, y = drawn.hits[0].rect.center
        # Drawn at (240, 40) of a 420 x 240 client area, whatever the scale.
        assert 0.55 < (x - area.x) / area.width < 0.85, (area, drawn.hits[0].rect)
        assert 0.12 < (y - area.y) / area.height < 0.38, (area, drawn.hits[0].rect)

        both = finder.find_all("保存", timeout_ms=30_000)
        print(both)
        assert len(both.hits) == 1, both.hits
    print("windows smoke: ok")
    subprocess.run([sys.executable, "bench.py", "保存", "--hwnd", hex(handle),
                    "--models", str(pathlib.Path("models/local-v6.toml").resolve()),
                    "--runs", "20"], cwd="desktop", check=True)
finally:
    app.kill()

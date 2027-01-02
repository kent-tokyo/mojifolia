# desktop_text

Find a text such as 保存 in the window of a desktop application and get where it
is on the screen. The accessibility interface of the system is asked first; if it
has no match, a picture of the window is read with mojifolia. Tesseract is not
used anywhere.

Nothing is clicked, typed, saved or sent. Password fields are not read and are
painted over before a picture is read.

## State

| | Windows | macOS |
|---|---|---|
| Elements | UI Automation (comtypes) | AXUIElement |
| Picture | PrintWindow, client area | ScreenCaptureKit, macOS 14+ |
| Checked | A test window on a GitHub Actions runner | **Not run on a Mac** |

The search logic is tested with a fake window on Linux.

Not checked on either: real applications, several monitors, scale factors other
than the runner's, Apple Silicon speed, permissions, and the targets for
precision, recall and speed.

Not implemented: `scope="visible"`, change notifications (a result is used again
only for `ttl_ms`), Windows Graphics Capture, `rects_px`, character boxes for
`contains` (the box of the whole line is returned) and `TextPattern` ranges in
documents.

## Install

Python 3.11 or later. The mojifolia module is built from this repository and
needs Rust.

```sh
pip install "maturin>=1.9,<2"
maturin build --release -m bindings/python/Cargo.toml -o wheels
pip install wheels/mojifolia-*.whl ./desktop
scripts/fetch-models.sh        # only to read pictures; about 70 MB
```

On macOS, allow the program that runs Python under Privacy & Security >
Accessibility and Screen Recording.

## Use

```python
from desktop_text import TextFinder
from desktop_text.ocr import MojifoliaOcr

ocr = MojifoliaOcr("models/local-v6.toml")   # leave out to use elements only
with TextFinder.from_hwnd(hwnd, ocr) as finder:      # macOS: for_window(pid, window_id, ocr)
    finder.prepare_ocr()                             # load the models now
    result = finder.find("保存", timeout_ms=1000)
    for hit in result.hits:
        print(hit.rect_px, hit.kind, hit.source)
    print(result.status.value, result.reason)
```

```sh
python -m desktop_text list
python -m desktop_text find 保存 --hwnd 0x2045c --models models/local-v6.toml
```

`find` gives the first match, `find_all` all of them, `find_many` several words
from one picture, and `detect_regions` where text is without reading it (give
`MojifoliaOcr` `detector="models/local-detect.toml"` for tighter boxes).
`match` is `exact` or `contains`, `mode` is `auto`, `uia` (`ax`) or `ocr`, and
`roi_px` is `(left, top, width, height)` from the top left of the window.

`rect` is in points on macOS and physical pixels on Windows, from the top left of
the main screen, and can be negative.

## Measure

```sh
cd desktop
python bench.py 保存 --hwnd 0x2045c --models ../models/local-v6.toml
```

## Test

```sh
python desktop/tests/test_finder.py          # from the repository root
python desktop/tests/windows_smoke.py        # Windows
```

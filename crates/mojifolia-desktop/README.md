# mojifolia-desktop

**Experimental.** Find a text such as 保存 in the window of a desktop application
and get its coordinates on the screen. Written in pure Rust, on Windows and macOS: it calls
the libraries of the system, and no C or C++ is compiled.

The accessibility interface of the system is asked first (UI Automation or
AXUIElement). If it has no match, a picture of the window is read with
mojifolia, which is needed for text that an application draws itself. Nothing
is clicked, typed, saved or sent, password fields are never read and are
painted over in the picture, and no administrator rights are needed.

## Command line

```sh
cargo install mojifolia mojifolia-desktop
mojifolia fetch-models models/local-v6.toml
mojifolia-desktop list
mojifolia-desktop find 保存 --window 0x30b2c
```

Without `--window`, the window in front is searched. Each line of output is
`x,y,width,height`, the kind (`Element` or `Line`), the source (`Ax` or `Ocr`)
and the text. `--repeat 100` prints p50 and p95 of the time taken.

## Rust

```rust,no_run
use mojifolia_desktop::{MojifoliaOcr, Search, TextFinder};

let ocr = MojifoliaOcr::new("models/local-v6.toml");
let mut finder = TextFinder::frontmost(Some(Box::new(ocr)))?;
let result = finder.find("保存", &Search::default())?;
for hit in &result.hits {
    println!("{:?} {:?}", hit.rect.center(), hit.source);
}
# Ok::<(), mojifolia_desktop::Error>(())
```

## Python

The [Python binding](../../docs/bindings.md) has the same search:

```python
import mojifolia

finder = mojifolia.TextFinder("models/local-v6.toml")  # the window in front
result = finder.find("保存")
if result["status"] == "ok":
    print(result["hits"][0]["rect"])
```

## Coordinates and results

- Points on macOS and physical pixels on Windows, as the input functions of the
  system take them. The origin is the top left of the main screen, so a screen
  to the left of it has negative coordinates.
- `match` is exact by default, so 保存 does not find 保存先.
- A hit of kind `element` surrounds the whole control; `line` surrounds the text.
- `status` tells `not_found` apart from `timeout`, `partial`, `access_denied`,
  `target_gone`, `minimized`, `capture_failed` and `backend_unavailable`.

## Permissions and limits

- macOS 14 or later, with the Accessibility and Screen Recording permissions for
  the program that runs the search.
- Only the client area of a window on Windows is searched. Minimized windows are
  not.
- On macOS, two windows of one application that lie exactly on each other
  cannot be told apart by the accessibility interface: `auto` then reads the
  picture, and `ax` reports `backend_unavailable`.
- Checked on one Mac, an Apple M4 with its built-in Retina display. OCR boxes
  were within about 4 points of the text, and their centres about 1 point off.
  External displays have not been checked.
- Time on that Mac, p95: less than 1 ms for a repeated search, 1 to 17 ms for a
  small window through the accessibility interface (24 to 74 ms the first time)
  and about 50 ms with 1,200 controls. Reading a part of a window of 1000×732
  points takes about 165 ms for 640×360 pixels with two lines and 290 ms for
  640×360 points with seven lines, of which macOS needs about 46 ms to take the
  picture. The first search after the start takes 0.4 to 0.6 s.
- The boxes of a region are found again only if a pixel of it changed, so a
  window that did not change, changed elsewhere or only moved is looked at
  through OCR in about 60 to 100 ms. After a change in the region, a blinking
  caret included, it is read again as a whole.
- The Windows side is tested in CI against a window with standard controls.

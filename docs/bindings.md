# Bindings and document reading

mojifolia can be called from Rust, the command line, C, Python, an MCP client
and a browser. Except for the browser package, they all read a document the same
way: an image or a PDF goes in, one result per page comes out.

- A PDF page with reliable stored text is not recognized.
- A page without it is recognized if it consists of one upright image. CCITT and
  JBIG2 scans are not supported.
- A page that cannot be read stays in the result with a `warning`.

The interfaces are built from a clone of the repository. None of them is
published to a package registry. Get the models first with
`cargo run --release -- fetch-models models/local-v6.toml`.

## Rust

```rust,ignore
let engine = Engine::from_manifest("models/local-v6.toml")?;
let document = read_document(Some(&engine), &std::fs::read("sds.pdf")?, &Options::default())?;
println!("{}", document.plain_text());
```

`read_document` needs the `pdf` feature. Pass `None` for the engine to read only
stored PDF text.

## Document JSON

`mojifolia read --format json`, C and Python give this. `jsonl` is one page
object per line, each with its own `version`, for tools that load records.

| Field | Content |
|---|---|
| `version` | `1.0` |
| `pages` | Every page, in order |
| `pages[].page_number` | Starts at 1 |
| `pages[].source` | `stored` (text from the PDF), `ocr`, or `none` (nothing could be read) |
| `pages[].text` | The text of the page |
| `pages[].warning` | Why text is missing or should be checked, or `null` |
| `pages[].page` | For `ocr`: the [page JSON](json.md) with lines and positions. Otherwise `null` |

Stored text is put into lines by where it is drawn, so it can differ from
`pdf-text`, which keeps the order of the PDF. Columns that share a height are
joined into one line. Codes that the PDF gives no meaning for come out as
U+FFFD; a page with many of them has a `warning`.

## Safety data sheets

`mojifolia read --sds`, `mojifolia_read_sds`, `read_sds` and `Sds::from_pages`
split the text of a sheet:

| Field | Content |
|---|---|
| `preamble` | Lines before the first section |
| `sections[]` | `number` (1 to 16), `heading`, `first_page`, `last_page`, `text` |
| `missing` | Section numbers for which no heading was found |
| `cas_numbers[]` | `number`, `valid` (check digit), `page_number`, `section` |

A heading is recognized from its number and a word that belongs to it, in
Japanese, Chinese, Korean or English. A title without a number counts if it
follows the section before it. Some sheets number the composition 2 and the
hazards 3: `number` is then that of the content (3 and 2), and `heading` keeps
what is written. A CAS number with spaces around its hyphens is listed if its
check digit is right. Nothing is corrected or interpreted. Check
the numbers with `valid: false` and the sections in `missing` by hand, and do not
rely on the split alone for safety decisions.

On 41 published sheets with stored text, 35 split into all 16 sections. The rules
were written while looking at these files, so expect less on others. Two-column
layouts and sheets without numbered headings split badly.

## Python

Needs Python 3.9 or later and [maturin](https://www.maturin.rs/).

```sh
cd bindings/python
maturin build --release -o dist
pip install dist/*.whl
```

```python
import mojifolia

engine = mojifolia.Engine("models/local-v6.toml")
with open("sds.pdf", "rb") as f:
    data = f.read()
document = engine.read(data, language="ja")   # also orient, deskew, tables, review
sds = engine.read_sds(data, language="ja")
stored = mojifolia.read_stored(data)          # no models, also read_stored_sds
```

Results are dictionaries. Bad input raises `ValueError`, a missing file
`OSError`. Other Python threads keep running during recognition.

## C

```sh
cargo build --release --manifest-path bindings/Cargo.toml -p mojifolia-capi
```

This gives a shared and a static `mojifolia_c` library in
`bindings/target/release`. The functions are described in
[mojifolia.h](../bindings/c/include/mojifolia.h), and
[test.c](../bindings/c/tests/test.c) shows their use.

## Detection

To find where text is without reading it, for example to work with a desktop
application, load `models/local-detect.toml` once and hand it screen captures as
raw RGB pixels, which skips image encoding.

| Language | Functions |
|---|---|
| Rust | `Engine::detect_rgb`, `Engine::detect_bytes` |
| Python | `engine.detect_rgb(width, height, rgb)`, `engine.detect(data)`, both with `orient`, `max_side` and `region` |
| C | `mojifolia_detect_rgb`, `mojifolia_detect` |

The result is the [detection JSON](json.md#detection). The interfaces return
positions only: to find a button by its text, recognize the image.

## Desktop search

On Windows and macOS the Python binding also finds a text in the window of an
application and returns where it is, as the
[mojifolia-desktop](../crates/mojifolia-desktop/README.md) crate does.

```python
for window in mojifolia.windows():
    print(window["id"], window["title"])

finder = mojifolia.TextFinder("models/local-v6.toml", window=None)  # in front
result = finder.find("保存")               # also contains, mode, roi, timeout_ms, nfkc
results = finder.find_many(["開く", "閉じる"])
positions = finder.detect_regions()        # without reading
```

Without a manifest only the accessibility interface is searched. A missing
permission raises `PermissionError`, and a window that cannot be opened
`RuntimeError`; failures during a search are the `status` of its result.

## MCP server

AI assistants such as Claude Desktop and Claude Code can read documents through
the server in `bindings/mcp`. See [mcp.md](mcp.md).

## Browser

[`web/`](../web/README.md) builds an npm package with its own interface. It reads
the pixels of one page and returns the [page JSON](json.md). It does not open
PDFs or split safety data sheets.

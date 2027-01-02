# Design

## How a page is processed

1. **Decode.** The size is checked before memory is allocated. Transparency is
   placed on white.
2. **Orient** (`--orient`). A classifier picks a quarter turn. When it is unsure
   the page is kept.
3. **Detect.** A text detector gives one box per line.
4. **Recognize.** Lines are read in parallel. Vertical lines are turned first.
   Spaces may be restored, and Japanese character forms are preferred for `ja`
   unless the page uses the old forms. A line that mixes Hangul and Han may be
   read twice and merged.
5. **Order.** Opened books, columns, headings, margin notes, vertical text and
   ruby are worked out from box geometry alone. With `--deskew` this is done along the text angle.
6. **Tables and review**, only on request.
7. **Write** text, JSON, CSV, hOCR, ALTO, TSV, PAGE XML or PDF from the same `Page`.

## Source layout

The `mojifolia` crate only re-exports the other crates and holds the command.
Files named without a directory are in `crates/mojifolia-core/src/`.

| File | Responsibility |
|---|---|
| `document.rs`, `geometry.rs`, `error.rs`, `language.rs` | Public data types, coordinates, errors |
| `source.rs` | Builds a `Page` from recognized lines, without any model |
| `layout.rs`, `table.rs`, `review.rs`, `cjk.rs` | Reading order and ruby, tables, checks, scripts |
| `models.rs`, `backend/` | Manifest; image preparation, inference with RTen, CTC decoding |
| `backend/net.rs`, `conv.rs`, `ops.rs` | Cuts a model around its slow operators and runs those itself |
| `engine.rs` | Runs the steps above |
| `export.rs` | hOCR, ALTO, TSV and PAGE XML |
| `pdf.rs`, `pdf/` | Text layer, scanned PDF input, stored text |
| `intake.rs`, `sds.rs` | One entry point for images and PDFs; safety data sheet sections |
| `crates/mojifolia-forms`, `crates/mojifolia-invoice`, `form_input.rs` | Templates, checks and qualified invoices, from text with positions |
| `src/` | Re-exports of the `mojifolia` crate; `main.rs` and the manifests it holds |
| `bindings/` | C, Python and MCP interfaces, in a workspace of their own |
| `crates/mojifolia-cli` | Arguments, files and exit codes; the download of models |
| `web/` | JavaScript interface and npm package, a crate of its own |
| `tools/xtask` | Builds the npm package and the MCP bundles |

## Decisions

- **Nothing is dropped silently.** A detected line stays in the output even if it
  was not recognized. A blank page and a failed page are different states.
- **Recognized text is not corrected.** Suggestions go to `candidates` and
  `flags`. Numbers and units are never rewritten. The exceptions are listed in
  [json.md](json.md#line).
- **Estimates are marked.** Character positions come from the time axis of the
  recognizer, so they carry `estimated: true`.
- **Coordinates refer to the input image**, whatever was done to the page.
- **Output is deterministic.** Ties in the reading order are broken by position.
- **No hidden fallback.** A language without a model is an error.
- **No recognized text in errors**, so that logs stay free of document content.
- **No engine types in the public API.** RTen can be replaced without breaking
  users.

## Pure Rust

Everything a user runs is Rust, and new features are written in Rust. Other
languages call it through `bindings/`.

| Part | State |
|---|---|
| Library and command, all features | Rust only, with all dependencies. SIMD uses the intrinsics of Rust |
| `crates/mojifolia-desktop` | Rust. Calls the libraries of Windows and macOS through declarations in Rust. Its test on Windows opens a window with PowerShell |
| C, Python and MCP interfaces | Rust, with a C header. The Python module uses PyO3 and links to Python itself |
| Browser package | Rust compiled to WebAssembly. The JavaScript around it loads the module and shares work between workers |
| Models | Data. ONNX files are read and run by Rust code |
| `mojifolia fetch-models` | Runs the `curl` of the system. The usual TLS crates for Rust contain C and assembly, and recognition needs no network |
| `tools/xtask` | Rust. Runs `wasm-bindgen`, and `lipo` on a Mac |
| `scripts/`, `bench/` | Python and shell, for drawing test pages, measuring and comparing. Needed by nobody who uses mojifolia |
| `bench/rust` | Runs ONNX Runtime to compare with it. Not a dependency of anything |

`tests/pure_rust.rs` reads the lock files of the library with the desktop search, the
bindings and the browser package, for all systems and features. It fails on a crate that compiles
or looks for C, C++ or assembly code. A few `-sys` crates are allowed because they
only declare functions of Windows or the browser.

## Why not upstream ocrs

[ocrs](https://github.com/robertknight/ocrs) was checked first, at commit
`8ac950d` (0.14.0). Its public API cannot run PaddleOCR models:

- detection and recognition expect one grey channel, the models need three
- detection expects a fixed input size
- the alphabet is a string with one `char` per label, while PaddleOCR
  dictionaries have labels of several code points
- box post-processing is made for words and has no DB unclip step

`tools/compare` reproduces this. mojifolia therefore connects to RTen directly.
The box extraction follows the approach of ocrs, see [NOTICE](../NOTICE).

# mojifolia

[![codecov](https://codecov.io/gh/kent-tokyo/mojifolia/graph/badge.svg)](https://codecov.io/gh/kent-tokyo/mojifolia)

Local OCR for printed Japanese, Simplified Chinese, Traditional Chinese and
Korean documents, in pure Rust. Recognition runs on your machine and never uses
the network.

[Japanese README](https://github.com/kent-tokyo/mojifolia/blob/HEAD/README.ja.md) |
[Documentation](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/README.md) |
[Changelog](https://github.com/kent-tokyo/mojifolia/blob/HEAD/CHANGELOG.md)

- [Pure Rust](#pure-rust): no C or C++ library, no ONNX Runtime, no Tesseract, no
  Python
- Reads images to text, JSON with positions and reading order, or CSV tables
- Writes hOCR, ALTO, TSV and PAGE XML for tools that expect them
- Finds where text is without reading it, also on screenshots (`mojifolia detect`)
- Finds a text in a desktop application window on Windows and macOS ([mojifolia-desktop](https://github.com/kent-tokyo/mojifolia/tree/HEAD/crates/mojifolia-desktop))
- Handles columns, vertical text and ruby
- Makes scanned PDFs searchable
- Reads the fields of [invoices, trade documents, financial statements and safety
  data sheets](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/supported-forms.md)
- Keeps lines it could not read and marks them, instead of hiding them
- Works as a command line tool and as a Rust library

This is an early version. Modern printed pages work best. Tables, newspapers and
old print are still weak, so check the [accuracy](#accuracy) first. The API and
the JSON format may change before 1.0.

## Install

You need Rust 1.94 or later.

```sh
cargo install mojifolia
```

The models are separate. This downloads them (about 70 MB) to `models/` in the
current directory. It needs `curl` and `python3`, and is the only step that uses
the network.

```sh
base=https://raw.githubusercontent.com/kent-tokyo/mojifolia/v0.2.0
mkdir -p models
curl -fL -o fetch-models.sh "$base/scripts/fetch-models.sh"
curl -fL -o models/local.toml "$base/models/local.toml"
curl -fL -o models/local-v6.toml "$base/models/local-v6.toml"
bash fetch-models.sh models
```

The main branch, and the next release, do this without `python3` and a shell
script, also on Windows:

```sh
mojifolia fetch-models models/local-v6.toml
```

For machines without network access, see
[offline install](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/models.md#offline-install).

## Command line

```sh
# Text
mojifolia recognize page.png --models models/local-v6.toml --lang ja

# Only where the text is, for example on a screenshot (not in 0.2.0)
mojifolia detect screen.png --models models/local-detect.toml

# JSON with positions, reading order, status and scores
mojifolia recognize page.png --models models/local-v6.toml --lang ja --format json

# Tables as CSV (experimental)
mojifolia recognize form.png --models models/local-v6.toml --lang ko --format csv

# hOCR, ALTO, TSV or PAGE XML
mojifolia recognize page.png --models models/local-v6.toml --lang ja --format hocr

# Searchable PDF from images or a scanned PDF (experimental)
mojifolia pdf scan1.jpg scan2.jpg --models models/local-v6.toml --lang ja --output out.pdf

# Text already stored in a PDF, without any model
mojifolia pdf-text document.pdf

# Any image or PDF, page by page, using OCR only where needed
mojifolia read document.pdf --models models/local-v6.toml --lang ja --format json

# Sections and CAS numbers of a safety data sheet
mojifolia read sds.pdf --models models/local-v6.toml --sds

# A Japanese qualified invoice or receipt, with its sums checked
mojifolia read invoice.pdf --invoice
# A commercial invoice, packing list or customs declaration
mojifolia read shipment.pdf --trade
# A tax invoice of Korea, China, Taiwan, the UK or the EU
mojifolia read invoice.pdf --tax-invoice
```

`--lang` is `ja`, `zh-Hans`, `zh-Hant`, `ko` or `auto` (default). Input images are
PNG, JPEG or WebP. Useful extras are `--orient` for turned pages, `--deskew` for
tilted pages and `--review` to mark unsure characters. All options and exit codes
are in the
[command reference](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/cli.md),
and the output is described in the
[JSON reference](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/json.md).
See also [other formats](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/formats.md)
and [moving from Tesseract](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/tesseract.md).

[Supported forms](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/supported-forms.md)
lists the kinds of document and how far each has been tested.
[Forms and invoices](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/forms.md)
describes `--invoice`, `--tax-invoice`, `--trade` and `--form`, which reads your own form from a TOML
template. Both are on the main branch and not in the 0.2.0 release.

## Library

```sh
cargo add mojifolia --no-default-features --features inference
```

```rust,no_run
use mojifolia::{Engine, Language, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load once and reuse: the engine keeps its models.
    let engine = Engine::from_manifest("models/local-v6.toml")?;
    let options = Options::default().with_language(Language::Ja);
    let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
    println!("{}", page.plain_text());
    for line in &page.lines {
        println!("{} {:?} {}", line.id, line.quad.bounds(), line.text);
    }
    Ok(())
}
```

| Feature | Adds |
|---|---|
| none | Document model, layout, tables and JSON, without inference |
| `inference` | `Engine` |
| `pdf` | Searchable PDF and stored text. Implies `inference` |
| `cli` (default) | The `mojifolia` command. Implies `pdf` |

## Pure Rust

The library, the command line tool, `mojifolia-desktop` and everything they depend
on, with every feature turned on, are Rust. Inference runs on
[RTen](https://github.com/robertknight/rten) and on mojifolia's own operators, not
on ONNX Runtime. Images and PDFs are decoded in Rust too. No C, C++ or assembly
file is compiled, and a test fails when a dependency would need one. As in every
Rust program, the standard library uses the C library of the system.
`mojifolia-desktop` also calls the libraries of Windows and macOS.

What is not Rust:

- The models are data: PaddleOCR weights in ONNX files.
- `fetch-models` runs the `curl` of your system. Nothing else does.
- The C, Python and MCP interfaces are written in Rust. The C header and, in the
  npm package, a little JavaScript are what the other side needs.
- Scripts that draw test pages, measure accuracy and compare with other OCR
  programs are Python. They are not part of the library.

Details are in the
[design notes](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/design.md#pure-rust).

## Other languages and tools

From a clone of the repository, [`bindings/`](https://github.com/kent-tokyo/mojifolia/tree/HEAD/bindings)
provides a C library, a Python module and an MCP server for AI assistants. See
[bindings](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/bindings.md).
They are not published to a package registry.
[MCP server](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/mcp.md) describes
the setup for Claude Desktop and Claude Code.

## Models

| Manifest | Use it for |
|---|---|
| `models/local-v6.toml` | Recommended. PP-OCRv6 small, more accurate on real documents |
| `models/local.toml` | PP-OCRv5 mobile. Slightly less memory |

Both use the same PP-OCRv5 model for Korean. Files are checked against the
SHA-256 in the manifest before loading. More in the
[model guide](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/models.md).

## Accuracy

Real scans of books, newspapers, forms and similar, with `local-v6.toml`:

| | ja (69 pages) | zh-Hans (83) | zh-Hant (23) | ko (41) |
|---|---|---|---|---|
| Characters found, any order (higher is better) | 88.4% | 90.5% | 94.9% | 97.9% |
| Character errors, including reading order (lower is better) | 41.4% | 31.6% | 15.4% | 29.2% |

On 100 clean synthetic pages the average character error rate is 4.05% with
`local.toml` and 3.12% with `local-v6.toml`. A small page takes about 0.3 s on
four cores, a real scan about 2 s. On the same synthetic pages Tesseract 5.3.4 has 6.4% with its `fast` models, and
it is faster on small pages. Methods, comparisons and memory use are in
the
[benchmarks](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/benchmarks.md).

## Known limits

- Bopomofo is not supported. Handwriting is experimental and needs
  `models/local-handwriting.toml`, see [handwriting](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/models.md#handwriting).
- The Korean model cannot output Han characters. Lines that mix them with
  Hangul are read by both models with `--lang auto` or `ko`, which can still
  lose characters.
- Spaces between CJK and Latin text are not always restored.
- Vertical text is tested only on small synthetic samples and gives a warning.
- In a PDF, only pages that are a single upright JPEG, Flate or uncompressed image
  get a text layer. CCITT and JBIG2 scans are not supported.
- Highlighting inside a line of a searchable PDF is approximate.

## WebAssembly

| Target | Features | Checked |
|---|---|---|
| `wasm32-wasip1` | none | Document, layout and table tests run under Node |
| `wasm32-wasip1` | `inference` | One sample page under Node, same text as native, about 4.6 s |
| `wasm32-unknown-unknown` | none | Compiles only |
| `wasm32-unknown-unknown` | `inference` | Reads pages in Chromium and Node |

`Engine::from_files` loads models from memory. For JavaScript,
[`web/`](https://github.com/kent-tokyo/mojifolia/tree/HEAD/web) builds an npm
package with the module and the models.

## Contributing

See
[CONTRIBUTING.md](https://github.com/kent-tokyo/mojifolia/blob/HEAD/CONTRIBUTING.md).

## License

MIT OR Apache-2.0. See
[NOTICE](https://github.com/kent-tokyo/mojifolia/blob/HEAD/NOTICE). Models and
fonts are not included. The PaddleOCR models fetched by the script are Apache-2.0.

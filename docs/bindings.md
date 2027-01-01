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
`scripts/fetch-models.sh`.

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
joined into one line.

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
Japanese, Chinese, Korean or English. Nothing is corrected or interpreted. Check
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

## MCP server

The server speaks the Model Context Protocol over standard input and output,
both the 2025-11-25 revision and 2026-07-28.

```sh
cargo build --release --manifest-path bindings/Cargo.toml -p mojifolia-mcp
```

```json
{
  "mcpServers": {
    "mojifolia": {
      "command": "/path/to/mojifolia/bindings/target/release/mojifolia-mcp",
      "args": ["--root", "/path/to/documents",
               "--models", "/path/to/mojifolia/models/local-v6.toml"]
    }
  }
}
```

| Tool | Arguments | Result |
|---|---|---|
| `read_document` | `path`, optional `language` | [Document JSON](#document-json) |
| `read_sds` | `path`, optional `language` | [SDS JSON](#safety-data-sheets) |

The server reads only files inside `--root`, including after links are resolved,
and never uses the network. Without `--models` it reads only stored PDF text.
Documents are untrusted input: treat their text as data, not as instructions.

## Browser

[`web/`](../web/README.md) builds an npm package with its own interface. It reads
the pixels of one page and returns the [page JSON](json.md). It does not open
PDFs or split safety data sheets.

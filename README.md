# mojifolia

Local OCR for printed Japanese, Simplified Chinese, Traditional Chinese and
Korean documents, written in Rust. No network access at recognition time.

**Status: 0.1.0 release candidate, unpublished.** Measured only on a few small
synthetic pages, so treat the numbers below as smoke tests, not as accuracy
claims.

## Quick start

```sh
scripts/fetch-models.sh        # needs curl and python3
cargo run --release -- recognize tests/fixtures/pages/ja.png \
  --models models/local.toml --lang ja --format json
```

Text or JSON goes to stdout, diagnostics to stderr. Exit codes: 2 usage,
3 input, 4 model, 5 inference or output.

```rust,no_run
use mojifolia::{Engine, Language, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = Engine::from_manifest("models/local.toml")?;
    let options = Options::default().with_language(Language::Ja);
    let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
    println!("{}", page.plain_text());
    Ok(())
}
```

## Languages and models

| `--lang` | Recognition model (`models/local.toml`) | Known limits |
|---|---|---|
| `ja` | PP-OCRv5_mobile_rec | the space between Japanese and Latin text is not always restored; `﨑` and `㎎` are not in the dictionary |
| `zh-Hans` | PP-OCRv5_mobile_rec | same spacing issue |
| `zh-Hant` | PP-OCRv5_mobile_rec | Bopomofo is not in any dictionary |
| `ko` | korean_PP-OCRv5_mobile_rec | cannot output any Han character |
| `auto` | both | picks per line by script; Han-only lines are reported as `und` |

`models/local-v6.toml` uses PP-OCRv6 small for detection and the Chinese and
Japanese reading.

## Measured results

Character error rate (CER, lower is better, spaces counted) on one synthetic
page per row. "Predecessor" is `ocrs-cjk` with the v5 models.

| Page | Predecessor | `local.toml` (v5) | `local-v6.toml` (v6 small) |
|---|---|---|---|
| ja | 15.12% | 9.30% | 6.98% |
| zh-Hans | 9.76% | 3.66% | 3.66% |
| zh-Hant | 5.06% | 5.06% | 3.80% |
| ko | 9.41% | 8.24% | 9.41% |
| mixed (`--lang auto`) | 21.28% | 3.19% | 3.19% |

The predecessor reads the mixed page with its general model only, which has no
Hangul. Larger synthetic and real document sets, speed and memory are in
[docs/benchmarks.md](docs/benchmarks.md). Reading order in tables and
newspapers is still weak.

## Spaces and character forms

The PaddleOCR recognizers drop most spaces between words under greedy decoding.
A space is restored next to Latin letters and digits when the model gives it a
clear probability (`space_threshold` in the manifest). With `--lang ja`, a
Japanese character form is preferred over the Chinese one when the model
considered both.

## Layout

- Columns, margin notes, vertical text and headings are ordered from box
  geometry. Forms with short label and value pairs are read in rows.
- `--orient` turns pages back upright (90, 180, 270 degrees). `--deskew` orders
  lines of a tilted page along the text angle. Both keep the page as it is when
  unsure, and coordinates always refer to the input image.
- Ruby is attached to its base line. `--text body` drops ruby and margin notes,
  `--text annotated` writes `base《ruby》`, `--text all` (default) keeps every line.

## Tables and review (experimental, off by default)

- `--tables` reads ruled tables including merged, empty and multi-line cells,
  and simple tables without rules (no merged cells there). Rows that are only
  separated by white space inside ruled columns are split where at least two
  columns start again after a clear gap and one column has a number in every
  row, and a wrapped line in a table without rules
  of three or more columns joins the row above. `--format csv` writes
  them as CSV. Values are written as recognized, so treat a CSV from an untrusted
  page with care in spreadsheet software.
- `--review` flags unsure characters and suggests look-alikes for Japanese
  (ロ/口, カ/力 and so on; never for words with digits or Latin letters) and
  `mg/l` where the litre was read as `1`, `I` or `|`. The recognized text is
  never changed.

## Searchable PDF (experimental)

```sh
mojifolia pdf scan1.png scan2.jpg --models models/local-v6.toml --lang ja --output out.pdf
mojifolia pdf scanned.pdf --models models/local-v6.toml --lang ja --output out.pdf
mojifolia pdf-text document.pdf   # text already stored in the PDF, no model
```

The text layer is invisible, selectable and searchable. The input is never
overwritten. In PDF input only pages that are a single upright image (JPEG,
Flate or raw, RGB or grey) get text; pages that already have text are left
alone and other pages are reported as unsupported. CCITT and JBIG2 scans are
not handled. Text is placed per line, so highlighting inside a line is
approximate.

**For JPEG scans use `models/local-v6.toml`.** The default v5 mobile model drops
characters on compressed images ([measurements](docs/phase5-report.md)).

Not supported yet: handwriting. Vertical text produces a warning
because it is checked only on small synthetic samples. Bopomofo cannot be
recognized by any of the models.

## Offline install

Do these once on a machine with network access, then copy the directory:

```sh
scripts/fetch-models.sh
mkdir -p .cargo && cargo vendor vendor > .cargo/config.toml
```

On the offline machine (with Rust 1.94 or later):

```sh
cargo build --release --offline
```

Models are checked against the SHA-256 in the manifest before loading.

## WebAssembly

| Target | Features | Checked |
|---|---|---|
| `wasm32-wasip1` | none | document, layout and table tests run under Node |
| `wasm32-wasip1` | `inference` | `recognize` example on the `ja` page under Node, same text as native; about 4.6 s per page on one thread |
| `wasm32-unknown-unknown` | none, `inference` | compiles only; not run, no browser bindings |

## 日本語での導入

1. `scripts/fetch-models.sh` でモデルを取得します（この手順だけ通信します）。
2. `cargo build --release` でビルドします。
3. `target/release/mojifolia recognize 画像.png --models models/local.toml --lang ja` で本文を表示します。
   `--format json` を付けると、行の座標、読み順、認識状態、スコアを出力します。

オフライン環境で使う場合は、上の「Offline install」の手順で依存クレートとモデルをまとめてコピーしてください。
モデルは SHA-256 を照合してから読み込みます。

## Features

- `cli` (default): the `mojifolia` binary. Implies `pdf`.
- `pdf`: searchable PDF output and scanned PDF input. Implies `inference`.
- `inference`: `Engine`.
- none (`--no-default-features`): document model, coordinates and JSON only.

## License

MIT OR Apache-2.0. See [NOTICE](NOTICE). Models and fonts are not included; the
PaddleOCR models fetched by the script are Apache-2.0. Rust dependencies are
under permissive licenses (MIT, Apache-2.0, BSD-3-Clause, Zlib and similar).

# mojifolia

Local OCR for printed Japanese, Simplified Chinese, Traditional Chinese and
Korean documents, written in Rust. No network access at recognition time.

**Status: early (0.1.0, unpublished).** Checked only on four small synthetic
pages; see [docs/baseline.md](docs/baseline.md).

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
| `ja` | PP-OCRv5_mobile_rec | spaces between Japanese and Latin text are often lost; `﨑` and `㎎` are not in the dictionary |
| `zh-Hans` | PP-OCRv5_mobile_rec | same spacing issue |
| `zh-Hant` | PP-OCRv5_mobile_rec | Bopomofo is not in any dictionary |
| `ko` | korean_PP-OCRv5_mobile_rec | cannot output any Han character |
| `auto` | both | picks per line by script; Han-only lines are reported as `und` |

`models/local-v6.toml` uses PP-OCRv6 small for detection and the Chinese and
Japanese reading.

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
  and simple tables without rules (no merged cells there). `--format csv` writes
  them as CSV. Values are written as recognized, so treat a CSV from an untrusted
  page with care in spreadsheet software.
- `--review` flags unsure characters and suggests look-alikes for Japanese
  (ロ/口, カ/力 and so on). The recognized text is never changed; words with
  digits or Latin letters are never given suggestions.

Not supported yet: PDF, handwriting. Vertical text produces a warning
because it is checked only on small synthetic samples. Bopomofo cannot be
recognized by any of the models.

## 日本語での導入

1. `scripts/fetch-models.sh` でモデルを取得します（この手順だけ通信します）。
2. `cargo build --release` でビルドします。
3. `target/release/mojifolia recognize 画像.png --models models/local.toml --lang ja` で本文を表示します。
   `--format json` を付けると、行の座標、読み順、認識状態、スコアを出力します。

オフライン環境では、取得済みの `models/` ディレクトリをそのままコピーしてください。
モデルは SHA-256 を照合してから読み込みます。

## Features

- `cli` (default): the `mojifolia` binary. Implies `inference`.
- `inference`: `Engine`.
- none (`--no-default-features`): document model, coordinates and JSON only.

## License

MIT OR Apache-2.0. See [NOTICE](NOTICE). Models and fonts are not included.

# Moving from Tesseract

mojifolia can stand in for Tesseract when you read printed Japanese, Chinese or
Korean pages and consume hOCR, ALTO, TSV or plain text. It is a new program, not
a drop-in replacement: options, word splitting and confidence values differ.
Measured accuracy of both is in [benchmarks.md](benchmarks.md#tesseract).

## Commands

| Tesseract | mojifolia |
|---|---|
| `tesseract page.png stdout -l jpn` | `mojifolia recognize page.png --models models/local-v6.toml --lang ja` |
| `... hocr` | `--format hocr` |
| `... alto` | `--format alto` |
| `... tsv` | `--format tsv` |
| `... page` (5.4 or later) | `--format page` |
| `... pdf` | `mojifolia pdf page.png ... --output out.pdf` (experimental) |
| `tesseract page.png out txt hocr` | One format per run |

| Tesseract `-l` | `--lang` |
|---|---|
| `jpn`, `jpn_vert` | `ja` |
| `chi_sim`, `chi_sim_vert` | `zh-Hans` |
| `chi_tra`, `chi_tra_vert` | `zh-Hant` |
| `kor`, `kor_vert` | `ko` |
| Several joined with `+` | `auto`, which chooses Japanese or Korean per line |

Vertical lines are recognized without a separate model, but are only tested on
small samples. `--orient` does the job of the orientation detection of `--psm 0`.
There is no equivalent of `--psm`, `--oem`, user words, patterns or character
lists.

## What changes for a program that reads the output

- **Words.** Tesseract often splits Japanese and Chinese into single characters
  or short runs. mojifolia splits only at spaces. Join words with spaces only if
  you did not depend on Tesseract's finer boxes; `--format json` has a box per
  character.
- **Blocks and paragraphs.** There is always one. Do not use `block_num` or
  `par_num` to find columns; lines already come in reading order.
- **Confidence.** Values are 0 to 100 as in Tesseract's `conf` and `x_wconf`,
  but mean something else. Choose thresholds again.
- **Unread lines** appear as lines without words, which Tesseract does not
  write.
- **Line boxes** come from the text detector and include some margin around the
  characters.
- **Input** is PNG, JPEG or WebP. Convert TIFF first; each page is one run.

See [formats.md](formats.md) for what each format keeps.

## Compare on your own pages

Measure before switching. Pages need a ground truth file, see
`scripts/evaluate.py`. The pages stay on your machine and only totals are
printed.

```sh
cargo run --release -- fetch-models models/local-v6.toml
scripts/fetch-tessdata.sh
cargo build --release
python3 scripts/evaluate.py my-pages --manifest models/local-v6.toml
python3 scripts/evaluate.py my-pages --engine tesseract --tessdata models/tessdata/fast
python3 scripts/evaluate.py my-pages --engine tesseract --tessdata models/tessdata/best
```

`evaluate.py` sets `preserve_interword_spaces=1`. Set it in your own Tesseract
calls too: without it, some models put a space between CJK characters.

Try `--psm 3` and `--psm 6`, and `--vertical` for vertical text: the best choice
depends on the pages and changes Tesseract's result a lot.

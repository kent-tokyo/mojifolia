# Models

Models are not part of the crate or the repository. `mojifolia fetch-models`
downloads PaddleOCR models (Apache-2.0) from fixed revisions of the official
[PaddlePaddle repositories](https://huggingface.co/PaddlePaddle) on Hugging Face
and checks their SHA-256. It needs `curl`.

```sh
mojifolia fetch-models models/local-v6.toml     # into models/
mojifolia fetch-models some/dir/local-v6.toml   # elsewhere
```

## Which manifest

| | `models/local.toml` | `models/local-v6.toml` |
|---|---|---|
| Detection | PP-OCRv5_mobile_det | PP-OCRv6_small_det |
| `ja`, `zh-Hans`, `zh-Hant` | PP-OCRv5_mobile_rec | PP-OCRv6_small_rec |
| `ko` | korean_PP-OCRv5_mobile_rec | korean_PP-OCRv5_mobile_rec |
| `--orient` | PP-LCNet_x1_0_doc_ori | PP-LCNet_x1_0_doc_ori |

Use `local-v6.toml` unless memory is tight. It reads real documents better in all
four languages, most clearly Japanese, and is not slower on them. `local.toml`
needs slightly less memory. See [benchmarks.md](benchmarks.md).

## What the models cannot read

- The Korean model has no Han characters and no kana. The general models have
  almost no Hangul. Lines that mix them are read by both and put together by
  position with `--lang auto` and `ko`. This is only as good as both readings:
  characters can still be lost or a space dropped.
- No model has Bopomofo (zhuyin).
- Two characters common in Japanese documents, U+FA11 (a variant of *saki*, used
  in names) and U+338E (the square `mg` sign), are in no dictionary.
- Handwriting is read poorly by the default manifests. See [Handwriting](#handwriting).

With `--lang auto`, every line is read by the general model. Lines without kana,
and lines the general model leaves partly unread, are also read by the Korean
model. With `--lang ko`, a line that the Korean model leaves partly unread is
also read by the general model. A line with only Han characters is reported as
`und` with `auto`.

## Character forms

With `--lang ja`, where the general model reads a Chinese form but also considers
the Japanese one, the Japanese form is taken. This applies to Han characters and
the middle dot only. On a page that has more old forms (kyujitai) than new ones,
old forms are kept as read. Names written with unusual variants on a modern page
can still come out in the common form.

## Higher accuracy

`models/local-v6-accurate.toml` uses the larger PP-OCRv6 models and reads pages
at up to 2560 px. It finds more text (see
[benchmarks](benchmarks.md#after-020-small-print-and-the-accurate-configuration))
and takes about five times as long as `local-v6.toml`, with about 2 GB of memory.

```sh
mojifolia fetch-models models/local-v6-accurate.toml
mojifolia recognize page.png --models models/local-v6-accurate.toml --lang ja
```

## Larger detector only where needed

`models/local-v6-auto.toml` reads like `local-v6.toml`. A page that is larger
than 1600 px and whose text is then smaller than `small_text`, typically a
newspaper, is detected again at up to 2560 px with PP-OCRv6_medium_det, in bands
to limit memory. Lines are still read by the small recognizers. Other pages are
not affected. It finds more characters, but on some of these pages their order
is worse; see [benchmarks](benchmarks.md#larger-detector-only-where-needed).

```sh
mojifolia fetch-models models/local-v6-auto.toml
mojifolia recognize newspaper.jpg --models models/local-v6-auto.toml --lang zh-Hant
```

## Detection only

`models/local-detect.toml` is for `mojifolia detect` on screenshots. It lists no
recognizer, shrinks images to 960 px and draws tighter boxes
(`unclip_ratio = 0.7`) than the other manifests. It uses the files that
`local-v6.toml` uses.

## Handwriting

Handwriting support is experimental. Use `models/local-handwriting.toml`:

```sh
mojifolia fetch-models models/local-handwriting.toml   # about 120 MB
mojifolia recognize memo.jpg --models models/local-handwriting.toml --lang ja
```

It keeps the detector of `local-v6.toml` and changes the recognizers:

| Language | Recognizer |
|---|---|
| Japanese, and `auto` | PP-OCRv6_small_rec, trained further for mojifolia on lines drawn with handwriting-like fonts |
| Chinese | PP-OCRv6_medium_rec. Thin pen strokes are thickened (`thicken_below`) |
| Korean | [korean-handwriting-rec](https://huggingface.co/Rebeccaaaaaaaa/korean-handwriting-rec), a Korean model trained further on handwriting |

All are marked Apache-2.0. The Korean model is a personal project trained on
AI Hub data, which has its own terms, so check them before you use it. Name the
language of Chinese pages with `--lang`: `auto` reads them with the Japanese
recognizer.

Character error rate on pages that were not used to choose the settings, spaces
ignored, lower is better:

| Pages | `local-v6` | `local-handwriting` |
|---|---|---|
| Japanese, real: one short memo by 28 writers | 35.4% | 10.5% |
| Korean, real: lines drawn from the pen strokes of one writer | 37.7% | 20.8% |
| Simplified Chinese, real: CASIA-HWDB lines stacked into pages | 23.3% | 23.6% |

The Japanese rate was 20.7% before the recognizer was trained further. It is
measured with `scripts/eval-handwriting.py`. All writers copied the same two
sentences, so it says little about other words. Only 3 of the 28 memos are read
without an error. The Chinese rate includes reading order errors from the uneven
stacked lines. Ignoring order, 94.4% of the characters were found with `local-v6`
and 95.9% with `local-handwriting`. Traditional Chinese was not measured on real
handwriting. Free notes, filled-in forms, tables and cursive writing were not
measured enough to say anything. The test sets are small and narrow.

Use the default manifests for print. The Japanese recognizer reads it about as well
(synthetic pages 1.1% against 1.4%, 46 pages of old books 34.3% against 33.2%,
spaces ignored), but the Korean handwriting model reads print worse.
`scripts/make-handwriting.py` makes pages in handwriting-like fonts to notice
regressions. Fonts are far easier than real handwriting.

### Training the Japanese recognizer

`scripts/train-handwriting.py` draws lines with eight handwriting-like Japanese
fonts, and some Latin and Chinese ones, from Google Fonts, all under the SIL Open Font License: each letter is
reduced to its centre line, redrawn with a pen of random width, bent, and placed
unevenly. The text is sentences from Aozora Bunko
([aozorabunko-clean](https://huggingface.co/datasets/globis-university/aozorabunko-clean),
CC BY 4.0), made-up names, addresses, dates, amounts and orders, and rare
characters. An hour on four CPU cores was enough. A learning rate three times
higher made real handwriting worse. No real handwriting was used for training. The
fonts and the text are not part of the model file or of this repository.

Simplified Chinese in brush-like fonts is read worse after this training (20.9%
against 14.7%), which is why Chinese keeps its own recognizer.

## Manifest

A manifest is a TOML file with `schema_version = 1`. Paths are relative to the
manifest. Every file must exist, and its SHA-256 is checked when it is loaded.
Unknown keys are errors. Take `models/local.toml` as a template.

| Section | Keys |
|---|---|
| all | `id`, `path`, `sha256`, `license`, `source`, `revision` |
| `[fine_detection]` | optional, the keys of `[detection]`; see [above](#larger-detector-only-where-needed) |
| `[detection]` | `channel_order` (`bgr` or `rgb`), `mean`, `std`, `max_side`, `threshold`, `box_threshold`, `unclip_ratio`, `band_pixels` (optional), `small_text` (optional), `stitch_bands` (optional) |
| `[orientation]` | optional, only needed for `--orient` |
| `[recognizers.<name>]` | `channel_order`, `dict_path`, `dict_sha256`, `height`, `min_width`, `append_space`, `space_threshold` (optional), `thicken_below` (optional), `dict_source` (optional), `languages` |

- `max_side` is the longest image side in pixels given to the detector. A larger
  value finds more small text and needs more time and memory.
- `thicken_below` thickens a line whose strokes are thinner than this many
  pixels at twice the input height. Without the key nothing is changed.
- `space_threshold` restores a space when the model gives it at least this
  probability. Without the key nothing is restored.
- `fetch-models` downloads `inference.onnx` of `revision` from `source`. The
  dictionary is taken from `inference.yml` there, or is the file `dict_source`.
- Each language may be listed by one recognizer only. A language without a
  recognizer is an error. There is no silent fallback to another one.
- The dictionary has one label per line. Its length must match the model output,
  so a wrong dictionary is rejected.

## Offline install

On a machine with network access, in a clone of the repository:

```sh
cargo run --release -- fetch-models models/local-v6.toml
mkdir -p .cargo && cargo vendor vendor > .cargo/config.toml
```

Copy the directory to the offline machine, which needs Rust 1.94 or later:

```sh
cargo build --release --offline
```

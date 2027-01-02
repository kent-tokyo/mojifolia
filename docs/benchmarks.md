# Benchmarks

Measured on 2027-01-01 on a 4-core Linux container with Rust 1.100.1, RTen 0.28.0
and a release build. "v5" is `models/local.toml`, "v6" is `models/local-v6.toml`.
"Predecessor" is `ocrs-cjk` at `bf18a1d` with the same v5 models.

CER is the character error rate: lower is better, and spaces count unless noted.

## Real documents

Public scans of books, newspapers, forms and similar, in a private test set. The
set is not in the repository because many sources do not allow redistribution.
Settings were chosen on other pages.

Share of characters found, ignoring order (higher is better):

| | ja (69 pages) | zh-Hans (83) | zh-Hant (23) | ko (41) |
|---|---|---|---|---|
| Predecessor | 38.3% | 85.5% | 81.3% | 85.3% |
| v5 | 78.2% | 87.7% | 91.7% | 97.3% |
| v6 | 88.4% | 90.5% | 94.9% | 97.9% |

CER including reading order, without spaces (lower is better):

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| v5 | 52.6% | 37.5% | 18.5% | 29.8% |
| v6 | 41.4% | 31.6% | 15.4% | 29.2% |

The second table is much worse because tables and newspapers are often read in
another order than the reference, which is mostly written by paragraph.

After 0.1.0 the reading order changed. On the same pages, with the same v6
recognition output and only the layout rebuilt, CER without spaces went from
41.4% to 40.6% (ja), 31.6% to 30.4% (zh-Hans), 15.4% to 13.0% (zh-Hant) and
28.8% to 25.7% (ko). Of the 216 pages, 30 got better, 14 worse and 172 stayed
the same. This was scored with a newer script, so the last figure can differ a
little from the table above.

Japanese print from the 1870s to the 1940s (21 tuning pages, old character forms
counted as equal to the new ones): CER 41.0% with v5, 24.5% with v6. These pages
were used for tuning, so expect worse results elsewhere.

`pdf-text` on 199 pages of Japanese safety data sheets returned the same
characters as `pdftotext` (over 99.9%, order not compared), with no warning.
Version 0.2.0 returned 99.1%, with a warning on 5 pages.

## Synthetic pages

100 generated test pages, 25 per language:

| | ja | zh-Hans | zh-Hant | ko | Mean |
|---|---|---|---|---|---|
| Predecessor | 8.58% | 9.03% | 8.09% | 7.59% | 8.32% |
| RapidOCR, same v5 models | 9.12% | 8.24% | 7.41% | 7.11% | 7.97% |
| v5 | 6.66% | 4.21% | 3.30% | 2.03% | 4.05% |
| v6 | 3.66% | 3.46% | 3.30% | 2.06% | 3.12% |

## Tesseract

Tesseract 5.3.4 from Ubuntu 24.04 with the `tessdata_fast` and `tessdata_best`
models pinned in `scripts/fetch-tessdata.sh`, on the same machine and pages as
above. `preserve_interword_spaces=1` is set: without it the `best` models put a
space between CJK characters, and their CER with spaces rises to 43-47% in
Japanese and Chinese. Tesseract got the segmentation mode and vertical models
that did best on the tuning pages. mojifolia ran with its defaults.

100 synthetic pages (`--psm 6`):

| CER with spaces | ja | zh-Hans | zh-Hant | ko | Mean |
|---|---|---|---|---|---|
| Tesseract fast | 4.68% | 7.15% | 5.97% | 7.85% | 6.41% |
| Tesseract best | 4.54% | 7.41% | 5.97% | 8.14% | 6.52% |
| v5 | 6.66% | 4.21% | 3.30% | 2.03% | 4.05% |
| v6 | 3.66% | 3.46% | 3.30% | 2.06% | 3.12% |

| CER without spaces | ja | zh-Hans | zh-Hant | ko | Mean |
|---|---|---|---|---|---|
| Tesseract fast | 2.06% | 3.61% | 2.65% | 9.84% | 4.54% |
| Tesseract best | 1.87% | 3.76% | 2.86% | 10.01% | 4.63% |
| v5 | 3.93% | 2.11% | 1.64% | 0.22% | 1.98% |
| v6 | 1.60% | 1.80% | 1.22% | 0.22% | 1.21% |

Most of Tesseract's remaining errors on Japanese and Chinese are spaces. It is
also the faster program on these small pages: from start to output, p50 is 0.20
to 0.30 s with `fast` and 0.30 to 0.69 s with `best`, against 0.48 to 0.57 s for
mojifolia, and its peak memory is 42 to 136 MB against 135 to 165 MB.

Real documents (216 test pages). Tesseract's settings were `--psm 3` with the
vertical model for `ja` and `zh-Hant`, `--psm 3` for `zh-Hans` and `--psm 6` for
`ko`, chosen on 114 tuning pages.
The v5 and v6 rows are from 0.1.0, before the reading order change noted under
[Real documents](#real-documents).

| Characters found, any order | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| Tesseract fast | 64.0% | 55.8% | 73.0% | 80.4% |
| Tesseract best | 69.5% | 43.9% | 71.8% | 81.7% |
| v5 | 78.2% | 87.7% | 91.7% | 97.4% |
| v6 | 88.4% | 90.5% | 94.9% | 97.9% |

| CER including reading order, without spaces | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| Tesseract fast | 58.5% | 62.1% | 38.8% | 56.2% |
| Tesseract best | 53.5% | 70.3% | 38.9% | 56.3% |
| v5 | 52.6% | 37.5% | 18.5% | 29.8% |
| v6 | 41.4% | 31.6% | 15.4% | 29.2% |

Tesseract is used as installed. Preprocessing such as rescaling or binarizing
the scans was not tried and could improve its results.

## Text detection on screens

`scripts/make-screens.py` draws six mock application windows (light and dark, 1x
and 2x, 1280x760 and 1920x1080, 11 to 14 px text, 914 texts) in IPA P Gothic.
`scripts/eval-detection.py` ran `models/local-detect.toml` on them, one process
per image, on 4 cores:

| `--max-side` | Precision | Recall | Clickable | p50 |
|---|---|---|---|---|
| 640 | 43.5% | 31.0% | 69.6% | 0.14 s |
| 960 (default) | 54.1% | 53.4% | 97.4% | 0.22 s |
| 2560 | 96.8% | 95.5% | 97.4% | 0.71 s |

*Clickable* is the share of texts whose center lies in exactly one detected box
that holds no other text: a click on that box hits it. Precision and recall need
an overlap (IoU) of 0.5, which small text misses easily when the image is shrunk,
as a few pixels of margin count for much. On another set of five screens that has
fewer items, all 549 texts were clickable at 960. With a loaded engine, detection
took about 0.16 s at 960 and 0.08 s at 640 on a 1280x760 screen (measured with
the boxes of local-v6, before this manifest).

With `--region` on the 1280x760 light screen, p50 with a loaded engine was
155 ms for the whole image, 76 ms for a 640x360 part and 30 ms for a 400x120
part. The same parts of the 2x screen, twice as many pixels on each side, took
154 ms and 74 ms. This was measured on 4 x86 cores, not on Apple Silicon.

These are drawn screens, not real applications, and the box tightness was chosen
on them. Expect less on icons, images behind text and very low contrast.

## Comparison with other engines

mojifolia 0.2.0 (tag `v0.2.0`), PaddleOCR 3.8.0 (paddlepaddle 3.2.2), oar-ocr
0.12.1 (ONNX Runtime 1.31.1) and Tesseract 5.3.4, measured on 2027-01-02 on the
same 4-vCPU Linux container (Intel Xeon, 2.10 GHz). Pages, settings, metrics and
commands are in [bench/](../bench/README.md); totals and per-page counts are in
`bench/results/`.

Read these with three limits in mind. mojifolia's developers have looked at
results on the private pages and the `dev` pages before, while the other engines
were run as shipped. The table and CAS pages are synthetic and clean. Each
engine was told the language of each page.

`same` is PaddleOCR with the detection and recognition models of mojifolia v6;
oar-ocr ran the same ONNX files. `default` is PaddleOCR's own model choice.

### Synthetic text pages (100)

CER without spaces, lower is better:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia v6 | 1.60% | 1.80% | 1.22% | 0.22% |
| mojifolia v5 | 3.97% | 2.16% | 1.48% | 0.22% |
| Tesseract fast | 2.06% | 3.61% | 2.65% | 9.84% |
| Tesseract best | 1.87% | 3.76% | 2.86% | 10.01% |
| PaddleOCR same | 2.10% | 1.86% | 1.17% | 0.35% |
| PaddleOCR default | 1.91% | **1.44%** | **0.85%** | 0.31% |
| oar-ocr | 1.99% | 1.86% | 1.38% | 0.31% |

PaddleOCR's default models are better than mojifolia on the two Chinese scripts
(the 95% interval of the difference excludes zero).

### Public real pages

Downloaded with `bench/fetch-public.py`. `ja` is mostly vertical books of
1870-1940 (48 pages), `zh-Hans` government documents (17), `ko` public-sector
documents (59, scored only by whether reviewed sentences are found). The public
`zh-Hant` pages are one `test` page and 15 `dev` pages, nearly all from one
vertical book.

Characters found, ignoring order (`ko`: sentences found), higher is better:

| | ja | zh-Hans | zh-Hant dev | ko |
|---|---|---|---|---|
| mojifolia v6 | 82.4% | 97.2% | 84.9% | **84.5%** |
| mojifolia v5 | 63.0% | 96.7% | 82.4% | 84.4% |
| Tesseract fast | 41.6% | 93.7% | 64.6% | 54.9% |
| Tesseract best | 52.4% | 93.5% | 68.0% | 56.6% |
| PaddleOCR same | 82.8% | 97.0% | 84.4% | 78.9% |
| PaddleOCR default | 82.6% | 97.3% | 83.7% | 77.6% |
| oar-ocr | 73.8% | 97.1% | 84.8% | 74.8% |

CER without spaces, including reading order:

| | ja | zh-Hans | zh-Hant dev |
|---|---|---|---|
| mojifolia v6 | **37.7%** | 3.1% | **16.2%** |
| mojifolia v5 | 52.7% | 3.6% | 18.8% |
| Tesseract fast | 71.5% | 7.0% | 37.8% |
| Tesseract best | 62.2% | 7.1% | 33.5% |
| PaddleOCR same | 88.3% | 3.3% | 85.9% |
| PaddleOCR default | 88.6% | **3.0%** | 85.8% |
| oar-ocr | 87.6% | 3.2% | 85.9% |

On the vertical pages PaddleOCR and oar-ocr find about as many characters as
mojifolia but return the columns in another order, which is most of their CER.
On the single `zh-Hant` test page PaddleOCR default (1.9%) is well ahead of
mojifolia v6 (7.7%).

### Private real pages (150)

The `test` pages of a private set (books, newspapers, forms, reports); the pages
can not be redistributed, so only totals are given. PaddleOCR default was not
run on them.

| Characters found | ja (21) | zh-Hans (66) | zh-Hant (22) | ko (41) |
|---|---|---|---|---|
| mojifolia v6 | 94.5% | 90.0% | 94.6% | 98.0% |
| Tesseract fast | 84.8% | 52.8% | 71.9% | 80.4% |
| Tesseract best | 85.5% | 39.9% | 70.6% | 81.7% |
| PaddleOCR same | 94.3% | **95.7%** | 93.8% | 97.7% |
| oar-ocr | 91.1% | 79.4% | 93.7% | 94.6% |

| CER without spaces | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia v6 | 43.7% | **32.7%** | **12.6%** | **26.2%** |
| Tesseract fast | 46.4% | 66.5% | 40.0% | 56.2% |
| Tesseract best | 45.4% | 75.3% | 40.1% | 56.3% |
| PaddleOCR same | 72.8% | 49.2% | 23.4% | 43.7% |
| oar-ocr | 71.7% | 49.9% | 22.9% | 44.2% |

PaddleOCR with the same models finds more of the `zh-Hans` characters.

### Line detection

F1 of lines matched at IoU 0.5 was 1.00 or close for every engine on the
synthetic pages. On the historical Japanese pages, whose truth is line by line,
it was low for all: PaddleOCR same 0.47, default 0.45, mojifolia v6 0.37, v5
0.31, Tesseract 0.17-0.18, oar-ocr 0.12. The CER of the matched lines alone was
17% for oar-ocr (on far fewer lines), 22% for mojifolia v6, 24-25% for PaddleOCR
and 52-60% for Tesseract.

### Tables and CAS numbers (48 synthetic pages)

TEDS with cell text (higher is better) and CAS numbers found:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia v6 `--tables`, TEDS | **0.99** | **0.98** | **0.99** | **0.98** |
| PP-StructureV3 (PaddleOCR), TEDS | 0.83 | 0.83 | 0.83 | 0.50 |
| PP-StructureV3 parts (oar-ocr), TEDS | 0.83 | 0.84 | 0.80 | 0.59 |
| mojifolia v6, CAS recall | 100% | 100% | 100% | 100% |
| PaddleOCR same and oar-ocr, CAS recall (no tables) | 100% | 100% | 100% | 100% |
| PP-StructureV3 (PaddleOCR), CAS recall | 88% | 88% | 92% | 55% |
| PP-StructureV3 parts (oar-ocr), CAS recall | 93% | 93% | 96% | 69% |
| Tesseract fast `--psm 3`, CAS recall | 82% | 78% | 61% | 41% |

CAS precision was 100% everywhere: no engine produced a wrong number that passes
the check digit. The table pages come from `bench/make-sds.py`, which was
written for this comparison and draws simple grids; real data sheets are harder.
On them Tesseract with `--psm 6` found about half of the CAS numbers, so the
better mode is shown.

### Time and memory

Five pages per language. `one process` includes loading the models; `loaded` is
the time per page in a running process.

| Synthetic pages | one process p50 | peak MB | loaded p50 / p95 | peak MB |
|---|---|---|---|---|
| mojifolia v6 | 0.40 s | 203 | 0.37 / 0.54 s | 290 |
| mojifolia v5 | 0.37 s | 169 | 0.32 / 0.53 s | 232 |
| oar-ocr | 0.37 s | 322 | **0.23 / 0.28 s** | 353 |
| Tesseract fast | **0.24 s** | **73** | - | - |
| Tesseract best | 0.51 s | 132 | - | - |
| PaddleOCR same | 3.8 s | 787 | 0.33 / 0.64 s | 1155 |
| PaddleOCR default | 5.3 s | 1198 | 1.0 / 1.6 s | 1845 |

| Public real pages | one process p50 | peak MB | loaded p50 / p95 | peak MB |
|---|---|---|---|---|
| mojifolia v6 | 1.9 s | 340 | 2.2 / 4.7 s | 470 |
| mojifolia v5 | 2.4 s | 313 | 2.1 / 5.8 s | 417 |
| oar-ocr | **1.3 s** | 455 | **1.1 / 2.1 s** | 528 |
| Tesseract fast | 2.0 s | **177** | - | - |
| Tesseract best | 5.1 s | 272 | - | - |
| PaddleOCR same | 7.3 s | 2325 | 3.6 / 8.0 s | 3228 |
| PaddleOCR default | 16 s | 4845 | 14 / 25 s | 5632 |

oar-ocr is faster than mojifolia with the models loaded, by about a third on the
synthetic pages and half on the real ones. Engines ran with their default
settings, which differ in the detector's input size, so this is not a comparison
of the inference runtimes alone. PaddleOCR's other backends (ONNX Runtime,
high-performance inference) were not tried.

### Not measured

- YomiToku: its usage guideline forbids benchmarking aimed at developing
  competing products.
- Tables of real documents, and CAS numbers on real data sheets.
- A GPU, and any preprocessing of the scans.

### After 0.2.0: small print and the accurate configuration

Measured on 2027-01-02 on 216 real `test` pages (public and private) that were
not used to tune this change, and on the 100 synthetic pages above. "standard"
is `models/local-v6.toml` and "accurate" is `models/local-v6-accurate.toml`;
both are in 0.3.0.

Characters found, ignoring order, higher is better:

| | ja (69) | zh-Hans (83) | zh-Hant (23) | ko (41) |
|---|---|---|---|---|
| mojifolia standard | 88.73% | 94.13% | 94.90% | 97.97% |
| mojifolia accurate | **89.50%** | **97.36%** | **95.28%** | **98.14%** |
| PaddleOCR same | 88.72% | 95.80% | 94.09% | 97.66% |
| PaddleOCR default | 88.89% | 93.93% | 94.40% | 98.02% |

The accurate configuration is ahead of PaddleOCR same in all four languages.
Against PaddleOCR default the 95% interval over pages excludes zero for `ja` and
`zh-Hans`; for `zh-Hant` and `ko` the two are too close to tell apart. The
standard configuration is too close to either to tell apart in recall.

CER without spaces, including reading order, lower is better:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia standard | 38.5% | 22.6% | **12.3%** | 23.1% |
| mojifolia accurate | **34.0%** | **18.2%** | 13.7% | **21.3%** |
| PaddleOCR same | 80.2% | 45.8% | 22.4% | 43.7% |
| PaddleOCR default | 80.4% | 46.7% | 22.9% | 43.4% |

Synthetic pages, CER without spaces:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia standard | 1.44% | 1.80% | 1.22% | 0.22% |
| mojifolia accurate | 1.79% | 1.44% | 0.85% | 0.22% |
| PaddleOCR default | 1.91% | 1.44% | 0.85% | 0.31% |

On 19 of the real pages the standard configuration took 37 s in total (peak
0.4 GB), the accurate one 186 s (2 GB, one process per page) and PaddleOCR
default 233 s (models loaded once).

### Larger detector only where needed

Measured on 2027-01-02 on the same 216 `test` pages with
`models/local-v6-auto.toml`, which reads a shrunk page with small text again
with the larger detector. The rule was chosen on the `dev` pages. "standard" was
measured again in the same run.

| Characters found, any order | ja (69) | zh-Hans (83) | zh-Hant (23) | ko (41) |
|---|---|---|---|---|
| standard | 88.80% | 94.13% | 94.90% | 97.97% |
| auto | 89.17% | 97.19% | 94.90% | 98.03% |

| CER including reading order, without spaces | ja | zh-Hans | zh-Hant | ko | Mean |
|---|---|---|---|---|---|
| standard | 38.45% | 22.62% | 12.28% | 23.10% | 24.11% |
| auto | 42.72% | 20.18% | 12.28% | 23.97% | 24.79% |

It finds more characters, but the reading order of some of the pages it reads
again is worse, so CER rises in `ja` and `ko` and on average. Use it when finding
the text matters more than its order.

The 216 pages took 911 s in total against 757 s (two processes of two threads
each, running side by side), with a peak of 0.77 GB against 0.40 GB. On 19 `dev`
pages, two of them newspapers, one process at a time took 62 s against 42 s.

## Fixed sample pages

One small page per row, from `tests/fixtures`. This is a regression check, not
evidence of accuracy.

| Page | Predecessor | v5 | v6 |
|---|---|---|---|
| ja | 15.12% | 9.30% | 6.98% |
| zh-Hans | 9.76% | 3.66% | 3.66% |
| zh-Hant | 5.06% | 5.06% | 3.80% |
| ko | 9.41% | 8.24% | 9.41% |
| mixed (`--lang auto`) | 21.28% | 3.19% | 3.19% |

The predecessor reads the mixed page with its general model, which has no Hangul.

The same pages after JPEG compression:

| Quality | Models | ja | zh-Hans | zh-Hant | ko | Mean |
|---|---|---|---|---|---|---|
| 75 | v5 | 13.95% | 10.98% | 5.06% | 8.24% | 9.56% |
| 75 | v6 | 8.14% | 3.66% | 3.80% | 10.59% | 6.55% |
| 50 | v5 | 16.28% | 9.76% | 6.33% | 9.41% | 10.44% |
| 50 | v6 | 8.14% | 4.88% | 3.80% | 9.41% | 6.56% |

## Time and memory

Models loaded, four 900x620 pages, three rounds:

| Models | Threads | p50 / p95 | Detection p50 | Recognition p50 | Peak memory |
|---|---|---|---|---|---|
| v5 | 1 | 745 / 876 ms | 363 ms | 382 ms | 135 MB |
| v5 | 4 | 266 / 301 ms | 155 ms | 111 ms | 191 MB |
| v6 | 1 | 769 / 845 ms | 489 ms | 277 ms | 149 MB |
| v6 | 4 | 277 / 293 ms | 185 ms | 91 ms | 211 MB |

From start to output, including model loading, median of five runs in seconds:

| Page | Predecessor | v5 | v6 |
|---|---|---|---|
| ja | 0.35 | 0.35 | 0.35 |
| zh-Hans | 0.29 | 0.33 | 0.34 |
| zh-Hant | 0.29 | 0.32 | 0.34 |
| ko | 0.28 | 0.31 | 0.35 |
| mixed | 0.33 | 0.48 | 0.49 |

The median time per page of the real documents is 2.32 s with v5 and 2.0 s with
v6. The predecessor takes about 1.4 s on large scans. The detector input is
limited to 1600 px. On tuning pages, 2048 px found more text but needed about
500 MB, and 800 px or less lost much more text.

### Convolutions outside RTen

The tables above were measured before mojifolia began to run depthwise and small
dense convolutions itself. One run per page of the command line tool with the v6
models, model loading included, on a 4-core x86 machine with AVX-512:

| Real pages | Total before | Total after | Median before / after | Peak memory before / after |
|---|---|---|---|---|
| 216, not used for tuning | 383.9 s | 306.3 s (−20.2%) | 1.46 / 1.23 s | 423 / 467 MB |
| 114, used for tuning | 207.6 s | 165.1 s (−20.5%) | 1.45 / 1.21 s | 375 / 411 MB |

The recognized text was the same on every line. Korean pages gained most (−37%
of 216-page totals), other languages 12–16%. Arm and WebAssembly were not timed.

### Work that ran on one thread

Measured the same way against the version above (da675e4): the recognizers load
during detection, long lines are read first, and resizing, the search for ruled
lines and the detector's pooling, joins, sums and products use all threads.

| Real pages | Total before | Total after | Median before / after | Peak memory before / after |
|---|---|---|---|---|
| 216, not used for tuning | 326.6 s | 293.0 s (−10.3%) | 1.31 / 1.18 s | 466 / 411 MB |
| 114, used for tuning | 162.3 s | 144.8 s (−10.8%) | 1.19 / 1.06 s | 410 / 387 MB |

The recognized text was the same on every line.

## Repeat the measurements

Generated pages need Pillow and the Noto CJK fonts.

```sh
cargo run --release -- fetch-models models/local.toml models/local-v6.toml
cargo build --release
python3 scripts/make-eval.py out/eval
python3 scripts/evaluate.py out/eval/test --manifest models/local.toml
cargo run --release --example bench -- models/local.toml ja=tests/fixtures/pages/ja.png
```

Choose settings on `out/eval/dev` and report on `out/eval/test`. `evaluate.py`
also scores your own pages, prints only totals, and can run Tesseract, the
predecessor or RapidOCR with `--engine`.

```sh
scripts/fetch-tessdata.sh
python3 scripts/evaluate.py out/eval/test --engine tesseract --tessdata models/tessdata/fast
python3 scripts/evaluate.py out/eval/test --engine tesseract --tessdata models/tessdata/best
```

The Tesseract comparison is not part of CI.

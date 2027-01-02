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

mojifolia 0.3.0 (tag `v0.3.0`), PaddleOCR 3.8.0 (paddlepaddle 3.2.2), oar-ocr
0.12.1 (ONNX Runtime 1.31.1) and Tesseract 5.3.4, measured on 2027-01-02 on the
same 4-vCPU Linux container (Intel Xeon, 2.10 GHz). Pages, settings, metrics and
commands are in [bench/](../bench/README.md), and program versions and model
checksums in `bench/environment.json`; recognition totals are in `bench/results/`. Table figures are from the 0.2.0
measurement of the same day and are marked as such.

"standard" is `models/local-v6.toml` and "accurate" is
`models/local-v6-accurate.toml`. `same` is PaddleOCR with the detection and
recognition models of mojifolia standard; oar-ocr ran the same ONNX files.
`default` is PaddleOCR's own model choice. Each engine was told the language of
each page.

Read these with limits in mind. The real `test` pages have been scored many
times during development, while the other engines were run as shipped. The
synthetic pages are clean.

### Synthetic text pages (100)

CER without spaces, lower is better:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia standard | 1.44% | 1.80% | 1.22% | 0.22% |
| mojifolia accurate | 1.79% | 1.44% | 0.85% | 0.22% |
| Tesseract fast | 2.06% | 3.61% | 2.65% | 9.84% |
| Tesseract best | 1.87% | 3.76% | 2.86% | 10.01% |
| PaddleOCR same | 2.10% | 1.86% | 1.17% | 0.35% |
| PaddleOCR default | 1.91% | **1.44%** | **0.85%** | 0.31% |
| oar-ocr | 1.99% | 1.86% | 1.38% | 0.31% |

PaddleOCR default is better than mojifolia standard on the two Chinese scripts,
and standard is better than PaddleOCR on `ja` (95% intervals over pages exclude
zero).

### Real pages (216)

Books, newspapers, forms and reports, public and private. Some pages can not be
redistributed, so only totals are given. Characters found, ignoring order,
higher is better:

| | ja (69) | zh-Hans (83) | zh-Hant (23) | ko (41) |
|---|---|---|---|---|
| mojifolia standard | 88.80% | 94.13% | 94.90% | 97.97% |
| mojifolia accurate | **89.52%** | **97.38%** | **95.28%** | **98.17%** |
| Tesseract fast | 63.96% | 55.84% | 73.02% | 80.36% |
| Tesseract best | 69.54% | 43.87% | 71.83% | 81.66% |
| PaddleOCR same | 88.72% | 95.80% | 94.09% | 97.66% |
| PaddleOCR default | 88.89% | 93.93% | 94.40% | 98.02% |
| oar-ocr | 82.77% | 80.67% | 94.01% | 94.58% |

The accurate configuration is ahead of PaddleOCR same in all four languages.
Against PaddleOCR default the 95% interval over pages excludes zero for `ja` and
`zh-Hans`; for `zh-Hant` and `ko` the two are too close to tell apart. The
standard configuration is too close to either PaddleOCR to tell apart.

CER without spaces, including reading order, lower is better:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia standard | 38.5% | 22.6% | **12.3%** | 23.1% |
| mojifolia accurate | **33.9%** | **18.5%** | 13.7% | **21.2%** |
| Tesseract fast | 58.5% | 62.1% | 38.8% | 56.2% |
| Tesseract best | 53.5% | 70.3% | 38.9% | 56.3% |
| PaddleOCR same | 80.2% | 45.8% | 22.4% | 43.7% |
| PaddleOCR default | 80.4% | 46.7% | 22.9% | 43.4% |
| oar-ocr | 79.3% | 46.5% | 21.9% | 44.2% |

On vertical pages PaddleOCR and oar-ocr find many of the same characters but
return the columns in another order, which is much of their CER.

On 59 Korean public-sector pages scored only by whether reviewed sentences are
found: standard 84.8%, accurate **85.7%**, PaddleOCR same 78.9%, default 77.6%,
oar-ocr 74.8%, Tesseract fast 54.9%, best 56.6%.

### Line detection

F1 of lines matched at IoU 0.5 was 1.00 or close for every engine on the
synthetic pages. On the historical Japanese pages, whose truth is line by line,
it was low for all: PaddleOCR same 0.47, mojifolia accurate 0.45, PaddleOCR
default 0.45, mojifolia standard 0.37, Tesseract 0.17-0.18, oar-ocr 0.12.

### Tables and CAS numbers (48 synthetic pages, 0.2.0)

TEDS with cell text (higher is better) and CAS numbers found:

| | ja | zh-Hans | zh-Hant | ko |
|---|---|---|---|---|
| mojifolia 0.2.0 `--tables`, TEDS | **0.99** | **0.98** | **0.99** | **0.98** |
| PP-StructureV3 (PaddleOCR), TEDS | 0.83 | 0.83 | 0.83 | 0.50 |
| PP-StructureV3 parts (oar-ocr), TEDS | 0.83 | 0.84 | 0.80 | 0.59 |
| mojifolia 0.2.0, CAS recall | 100% | 100% | 100% | 100% |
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

`one process` includes loading the models; `loaded` is the time per page in a
running process.

| Synthetic pages | one process p50 / p95 | peak MB | loaded p50 / p95 | peak MB |
|---|---|---|---|---|
| mojifolia standard | 0.33 / 0.51 s | 198 | 0.27 / 0.40 s | 240 |
| mojifolia accurate | 1.3 / 1.8 s | 653 | 1.1 / 1.8 s | 609 |
| oar-ocr | 0.40 / 0.51 s | 324 | **0.22 / 0.30 s** | 352 |
| Tesseract fast | **0.24 / 0.29 s** | **73** | - | - |
| Tesseract best | 0.51 / 0.80 s | 132 | - | - |
| PaddleOCR same | 3.8 / 4.5 s | 805 | 0.39 / 0.57 s | 1136 |
| PaddleOCR default | 5.5 / 6.9 s | 1216 | 1.2 / 1.8 s | 1848 |

The real pages below are 66 redistributable `test` pages (48 `ja`, 17
`zh-Hans`, 1 `zh-Hant`), not the set timed for 0.2.0.

| Real pages | one process p50 / p95 | peak MB | loaded p50 / p95 | peak MB |
|---|---|---|---|---|
| mojifolia standard | 1.5 / 2.5 s | 348 | 1.3 / 1.7 s | 376 |
| mojifolia accurate | 10 / 13 s | 1523 | 9.1 / 13 s | 1594 |
| oar-ocr | **1.3 / 1.7 s** | 456 | **0.90 / 1.1 s** | 534 |
| Tesseract fast | 1.9 / 8.1 s | **177** | - | - |
| Tesseract best | 4.5 / 25 s | 271 | - | - |
| PaddleOCR same | 7.3 / 12 s | 2323 | 3.7 / 6.9 s | 3249 |
| PaddleOCR default | 18 / 31 s | 4200 | 10 / 23 s | 5591 |

oar-ocr is faster than mojifolia with the models loaded. The accurate
configuration costs several times the time and memory of standard. Engines ran
with their default settings, which differ in the detector's input size, so this
is not a comparison of the inference runtimes alone. PaddleOCR's other backends
(ONNX Runtime, high-performance inference) were not tried.

### Fields on documents not used for tuning

mojifolia 0.3.0 with `models/local-v6.toml`, on the `final` set of
[bench/](../bench/README.md#unseen-material-dev-check-and-final). Only mojifolia
was scored here. "Unnoticed" means wrong with no warning from the reader.
Intervals are 95% bootstrap over publishers.

| | EDINET statements | Receipts |
|---|---|---|
| Documents | 107 reports | 584 receipts |
| Fields correct | 93.2% (92.1-94.4) | 50.7% (49.0-52.4) |
| Documents with every field right | 13.1% (14) | 1.0% (6) |
| Fields missing | 6.3% | 17.8% |
| Fields wrong | 0.5% | 31.5% |
| Share of wrong fields unnoticed | 14.8% (8 of 54) | 72.6% (643 of 886) |
| Returned values that are silently wrong | 0.1% | 27.8% |
| Documents with a silent error | 5.6% | 92.0% |

- EDINET: pages of annual securities reports rendered at 200 dpi (not paper
  scans), compared with the XBRL of the same filing. Only accounts that mojifolia
  knows are scored. The 99 Japanese GAAP filers had 93.2% of fields correct, the
  8 IFRS filers 95.5%.
- Receipts: [JaWildText](https://huggingface.co/datasets/llm-jp/jawildtext)
  `receipt_kie` (Apache-2.0), whose annotations can contain errors. Correct
  fields by kind: shop name 38 of 584 (203 of 568 contain part of it), date 549
  of 573, total 335 of 571, tax 277 of 509, item amounts 226 of 576. Changes made
  after 0.3.0 are not in these figures.

### Not measured

- YomiToku: its usage guideline forbids benchmarking aimed at developing
  competing products.
- Tables of real documents, CAS numbers on real data sheets, and the table pages
  again with 0.3.0.
- Field accuracy of the other engines.
- Paper scans of financial statements.
- A GPU, and any preprocessing of the scans.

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

# Comparison benchmark

mojifolia 0.3.0 (tag `v0.3.0`) against PaddleOCR 3.8.0, oar-ocr 0.12.1 and
Tesseract 5.3.4, with one scorer. Results: [docs/benchmarks.md](../docs/benchmarks.md#comparison-with-other-engines).
Nothing here runs in CI.

## Setup (Linux, x86-64)

```sh
git worktree add ../v030 v0.3.0
(cd ../v030 && cargo build --release && cargo run --release -- fetch-models models/local.toml models/local-v6.toml models/local-v6-accurate.toml && scripts/fetch-tessdata.sh)
sudo apt-get install tesseract-ocr fonts-noto-cjk poppler-utils
python3 -m venv paddle
paddle/bin/pip install 'paddleocr[doc-parser]==3.8.0' paddlepaddle==3.2.2 onnxruntime==1.31.1
pip install Pillow apted==1.0.3 rapidfuzz
(cd bench/rust && cargo build --release)
bench/fetch-table-models.sh table-models

export MOJIFOLIA_BIN=$PWD/../v030/target/release/mojifolia MODELS=$PWD/../v030/models
export PADDLE_PYTHON=$PWD/paddle/bin/python TABLE_MODELS=$PWD/table-models
export ORT_DYLIB_PATH=$(ls $PWD/paddle/lib/python*/site-packages/onnxruntime/capi/libonnxruntime.so*)
```

paddlepaddle 3.3.1 fails on CPU with oneDNN ("ConvertPirAttribute2RuntimeAttribute
not support"), so 3.2.2 is used. PaddleOCR downloads its models from Hugging Face.

## Pages

| Set | Command | Notes |
|---|---|---|
| Synthetic text pages | `python3 scripts/make-eval.py out/synth` | `out/synth/test`, 100 pages |
| Synthetic composition tables | `python3 bench/make-sds.py out/sds` | 48 pages with tables and CAS numbers |
| Public real pages | `python3 bench/fetch-public.py out/public` | downloaded from the publishers |

`run.py` reads one flat folder, so put the pages to score together (copies or
symbolic links of the images and their `.json` files). The results separate the
`test` pages from the Traditional Chinese `dev` pages, because the only public
Traditional Chinese pages are ones that were used for tuning (almost all from
one book).

A page that fails (Wikimedia often answers 429) is fetched by running the same
command again.

Sources and terms of the public pages:

| Set | Source | Terms |
|---|---|---|
| ndl-pdm | [National Diet Library dataset](https://github.com/ndl-lab/pdmocrdataset-part1) | Public Domain Mark; the publisher asks that processing be stated (zones marked "do not care" are painted white, long side limited to 4000 px) |
| wikisource | [zh.wikisource.org](https://zh.wikisource.org/), proofread pages | works not under copyright; transcription CC BY-SA 4.0 |
| cjk-ocr-benchmark | [paulexi/cjk-ocr-benchmark](https://github.com/paulexi/cjk-ocr-benchmark) | CC0 |
| kdoc | [ONTHEIT/KDoc-OCRBench-V2](https://huggingface.co/datasets/ONTHEIT/KDoc-OCRBench-V2) | annotations CC BY 4.0; originals unrestricted or KOGL type 1 |

## Run and score

```sh
python3 bench/run.py mojifolia-v6 out/synth/test results/mojifolia-v6
python3 bench/run.py paddle-same  out/synth/test results/paddle-same
python3 bench/score.py out/synth/test mojifolia-v6=results/mojifolia-v6 paddle-same=results/paddle-same --base mojifolia-v6
python3 bench/run.py mojifolia-v6 out/sds results/tables --tables
python3 bench/speed.py out/synth/test
```

Set `TESSERACT_MODE=real` for scans (the page segmentation chosen in
[docs/tesseract.md](../docs/tesseract.md)). The metrics are described at the top
of `score.py`.

## Settings

| Engine | Models | Settings |
|---|---|---|
| mojifolia-v5, -v6, -accurate | `models/local.toml`, `models/local-v6.toml`, `models/local-v6-accurate.toml` | defaults |
| tesseract-fast, -best | pinned by `scripts/fetch-tessdata.sh` | `preserve_interword_spaces=1`; synthetic `--psm 6`; scans `--psm 3` (`ko`: 6), vertical models for `ja`, `zh-Hant` |
| paddle-same | PP-OCRv6 small (`ko`: korean_PP-OCRv5_mobile_rec) | no orientation or unwarping |
| paddle-default | PaddleOCR's own choice per language | no orientation or unwarping |
| paddle-structure | PP-StructureV3 | tables only |
| oar | the ONNX files of paddle-same | library defaults |
| oar-table | PP-DocLayout_plus-L, SLANeXt_wired, SLANet_plus, RT-DETR cells | end-to-end structure model for ruled tables too |

The engines get no language detection: each is told the language of the page.

YomiToku is not included: its
[usage guideline](https://kotaro-kinoshita.github.io/yomitoku/en/commercial_use_guideline)
forbids benchmarking aimed at developing competing products.

## Unseen material: dev, check and final

`split.py` puts every publisher in one of three sets by a hash of its key: dev
(about 30 %, free to look at and tune on), check (20 %, totals only) and final
(50 %, scored once per release). Material that had been used before is dev.
The documents themselves are not in the repository.

| Script | What it does |
|---|---|
| `fields.py` | Scores records of fields: item accuracy, exact documents, missing, wrong, and wrong values that nothing flagged |
| `edinet.py` | Fetches annual securities reports from EDINET, reads the statement pages and compares the amounts with the XBRL of the same filing (`EDINET_API_KEY` needed) |
| `documents.py` | Reads invoices and receipts with `read --invoice` and compares them with a truth file next to each |
| `lock.py` | Records programs and model checksums in `environment.json` and stops when they differ |

```sh
python3 bench/lock.py check bench/environment.json
python3 bench/edinet.py fetch data --count 220
python3 bench/edinet.py pages data/final
python3 bench/edinet.py read data/final out/final      # examples/financial_check must be built
python3 bench/edinet.py records data/final out/final final.jsonl
python3 bench/fields.py final.jsonl --group standard
```

# Moving from ocrs-cjk

Compared with `ocrs-cjk` at commit `bf18a1d`. mojifolia is a new implementation,
not a drop-in replacement: the API, options and JSON are different.

| ocrs-cjk | mojifolia |
|---|---|
| Detection model, recognition model and alphabet file given separately | One [manifest](models.md) with checksums |
| `OcrEngine` | `Engine::from_manifest`, then `recognize_bytes` or `recognize_rgb` |
| `deskew` | `--deskew`. Only the reading order changes, the image is not resampled |
| `auto_rotate` | `--orient`, with a classifier model |
| `detect_tables` | `--tables`, which also keeps merged and empty cells and the source lines |
| `detect_ruby` | Always on. Ruby points to a range of its base line; see `--text` |
| Japanese post-correction, which overwrites the text | `--review`, which only suggests |
| JSON | [New format](json.md) with reading order, status and schema version |
| TSV, hOCR, ALTO | `--format tsv`, `hocr`, `alto` or `page`; see [formats.md](formats.md) |
| Searchable PDF | `mojifolia pdf` |

`mojifolia::from_ocrs_cjk_json` converts old JSON files to a `Page`. They hold
only text and boxes, so scores and character positions stay empty.

Differences in accuracy and speed are in [benchmarks.md](benchmarks.md).

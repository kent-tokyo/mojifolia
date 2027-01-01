# Changelog

Versions follow [Semantic Versioning](https://semver.org/). Before 1.0, a minor
version may contain breaking changes.

## Unreleased

### Added

- hOCR, ALTO, TSV and PAGE XML output: `--format hocr|alto|tsv|page` and
  `Page::to_hocr`, `to_alto`, `to_tsv`, `to_page_xml`.
- A comparison with Tesseract `fast` and `best` models in `scripts/evaluate.py`,
  and a guide for moving from Tesseract.
- `build_page_with_rules`, which also takes the drawn rules of the page.
- Experimental handwriting support: `models/local-handwriting.toml`,
  `scripts/fetch-models.sh --handwriting` and the manifest key `thicken_below`.
- `Engine::from_files` loads a manifest and its models from memory, for places
  without a file system.
- `web/` and `scripts/build-web.sh` build an npm package for browsers and Node
  with the WebAssembly module and the PP-OCRv6 small models.

### Changed

- Reading order: ruled tables are read cell by cell and tables set side by side
  one after the other. Dense vertical pages, such as newspapers, are ordered by
  paragraph. Recognized text is unchanged.
- The documentation now recommends `models/local-v6.toml`, which reads real
  documents better in all four languages.

## 0.1.0 - 2027-01-01

First release.

### Added

- Local OCR for printed Japanese, Simplified Chinese, Traditional Chinese and
  Korean, with PaddleOCR PP-OCRv5 or PP-OCRv6 models on the RTen engine. `auto`
  chooses the model per line.
- Model manifests with SHA-256 checks, and a script that downloads the models.
- Reading order for columns, headings, margin notes, forms and vertical text.
  Ruby is linked to its base text.
- Correction of turned pages (`--orient`) and tilted pages (`--deskew`).
- Text, JSON (schema 1.2) and CSV output. Lines that fail stay in the output.
- `--review`, which flags unsure characters and suggests other readings without
  changing the text.
- `mojifolia pdf-text` and `pdf::extract_text`, which read text already stored in
  a PDF.
- Experimental: tables (`--tables`) and searchable PDF (`mojifolia pdf`).
- Conversion of `ocrs-cjk` JSON files.

### Known limits

- Reading order in tables and newspapers is weak, and old Japanese print is often
  misread.
- No handwriting, no Bopomofo, and no Han characters in Korean text.
- Vertical text is tested only on small synthetic samples.

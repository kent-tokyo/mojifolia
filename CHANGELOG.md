# Changelog

Versions follow [Semantic Versioning](https://semver.org/). Before 1.0, a minor
version may contain breaking changes.

## Unreleased

`mojifolia` is now an umbrella crate: the library is in `mojifolia-core` and the
command in `mojifolia-cli`. Nothing changes for users of `mojifolia`.

### Performance

- The bias and softmax at the end of each recognizer are run in place, one time
  step at a time. Pages are read about 3% faster on an AVX-512 machine, with the
  same text.

### Added

- `models/local-v6-auto.toml`: `local-v6.toml`, and reads a page with small
  text that had to be shrunk, such as a newspaper, again with the larger
  detector (`[fine_detection]` in the manifest).
- `stitch_bands` in a detector section: joins boxes that a band of `band_pixels`
  cut in two, so that pages with long vertical lines can be read in bands too.
- Financial statements: totals are checked against the rows listed above them,
  and `financial::check_between` compares the amounts that the income statement
  and the cash flows share. The MCP server returns the latter as `between`.
- Financial statements: statements of changes in equity
  (`Kind::ChangesInEquity`) and IFRS account names and rules
  (`Statement::ifrs`). IFRS is experimental: checks can fail on correct
  amounts, and the MCP server adds a `warning`.
- Invoices: returns and discounts stated per rate are read into `returns` and
  taken off the total, `jp_return_invoice` for 適格返還請求書, and `review`, the
  list of what to compare with the original.
- Invoices: `accounts` with the parts of the bank account lines, and
  `check_account` to compare them with the accounts on file.
- Invoices in dollars, euros and pounds with the tax in yen, and `lookup_url`
  and `registration_on` for the registration number Web-API (nothing is sent).
- `mojifolia lookup` asks the Web-API about one registration number. It sends
  nothing unless `MOJIFOLIA_NTA_ID` holds your application ID.
- `to_jp_pint` and `read --jp-pint` write an invoice in yen as a JP PINT XML
  invoice.
- Invoices: English total labels, totals written as `JPY`, company names ending
  in Ltd, Inc, G.K. or K.K. or set one character at a time.
- Receipts: `issuer.name` is the shop and branch and `issuer.company` the
  company; totals set apart from their label; taxes printed without a rate; and
  `items_not_confirmed` and `issuer_not_confirmed` in `review`.
- Form templates: `continue_with` lets a table go on to a page without a
  heading row. Invoice items now do.
- `mojifolia_desktop::Backend::matching`, which has a default.
- A `desktop` feature, off by default: `mojifolia::desktop` is
  `mojifolia-desktop`.

### Changed

- `models/local-handwriting.toml` reads Japanese with a recognizer trained further
  on handwriting-like fonts (`scripts/train-handwriting.py`). Character errors on
  28 real memos went from 20.7% to 10.5%. Run `fetch-models` again to get it.
- Invoices: `arithmetic` is `passed` only when the total was compared with other
  figures. The amount to pay of a payment notice (支払金額合計 and the like) is
  preferred over the sum before returns.
- `mojifolia-desktop` finds text boxes again only if a pixel of the searched
  region changed: a search after the window moved or changed elsewhere takes
  about half as long or less.
- `mojifolia-desktop` on macOS: a search through the accessibility interface
  takes about a fifth of the time in a window with 1,200 controls, and one
  through OCR about two thirds. Texts and coordinates are the same.
- On Macs with Apple silicon, recognition uses efficiency cores beside the
  performance cores (8 threads instead of 4 on an M4). `RTEN_NUM_THREADS=4`
  gives the former number.

### Fixed

- Financial statements: an account name that continues below its amounts is
  read whole, an amount of one digit after a note mark is no longer dropped,
  and a unit written as "百万円" alone over the columns is found.

## 0.3.0 - 2027-01-02

### Added

- `mojifolia fetch-models`: downloads the models of a manifest and checks them.
  It replaces `scripts/fetch-models.sh` and needs neither Python nor a shell. The
  manifest key `dict_source` names a dictionary that is a file of its own.
- A test that the library, the desktop search, the bindings and the browser package
  depend on no crate that builds or links C, C++ or assembly code.
- `models/local-v6-accurate.toml`: the larger PP-OCRv6 models, which find
  more text at about five times the time.
- `local-v6.toml` detects a low-resolution page with small text a second time,
  enlarged (`small_text` in the manifest).
- Japanese and Chinese lines keep ordinary digits, letters and `%` where the
  recognizer read their wide forms by a hair, and Traditional Chinese keeps the
  usual form of a character.
- `mojifolia-desktop`: a Rust crate and command that finds a text in the window
  of a Windows or macOS application, through the accessibility interface and
  else through OCR. In Python, `mojifolia.TextFinder`. Experimental. Its
  README lists the known limits on macOS.
- Text detection on its own: `mojifolia detect`, `Engine::detect_bytes` and
  `detect_rgb`, and the same from Python and C, with
  `models/local-detect.toml` for screenshots. `--max-side` sets the size given to
  the detector and `--region` limits detection to a part of the image.
- Receipts: `mojifolia::invoice` reads items listed without a heading row (with
  counts, discounts and the reduced-rate mark), subtotal, payment method, money
  handed over, change, item count, time and telephone number, and checks them.
  `mojifolia-forms` has `[[item_lines]]` for such lists. **Breaking** for code
  that builds `Invoice` or `Template` by hand.
- Import declarations: tax lines and totals are read and checked
  (`[[rate_lines]]`, `position = "left"`). **Breaking** for code that matches
  `Position` exhaustively or builds `Template` by hand.
- The manifest key `band_pixels` of `[detection]` detects a large page in
  horizontal bands, which bounds the memory of detection.
- `Engine::detection_parts`, `detect_part`, `read_lines` and `assemble`, so that
  several engines can share the work on one page.
- The npm package has `mojifolia-pool.js`, which reads one page on several Web
  Workers, and a relaxed SIMD build of the module.
- `scripts/order.py`: reading-order scores (order, continuity) from two texts.
- `mojifolia::forms` (crate `mojifolia-forms`): document kinds described in
  TOML, with fields, tables, numbered sections and sum checks. `read --form`.
- `mojifolia::invoice` (crate `mojifolia-invoice`, feature `invoice`):
  Japanese qualified and simplified invoices with tax checks. `read --invoice`.
- MCP server: `list_files`, `read_invoice`, `read_tax_invoice`, `read_trade`,
  `read_financial_statement` and `read_form`, and
  `orient` for turned pages. `tools/xtask` packs it with the models for Claude Desktop.
- `financial::find_statements` finds the statements in a longer report.
- `forms::Template::fill` and `forms::Filled`.
- `Page::form_document` and `Intake::form_document`.
- Experimental `mojifolia::financial`: Japanese account names, amounts and the
  arithmetic checks of financial statements, measured on annual securities
  reports from EDINET. See `docs/financial.md`.
- `mojifolia::tax_invoice` and `read --tax-invoice`: tax invoices of Korea,
  China and Taiwan and VAT invoices in English, German and French, with tax,
  total and registration number checks.
- `mojifolia-forms`: `[format]`, code patterns and check digits, `nth`,
  `[[tax_checks]]`, the `number_words` type, and radicals in PDF text read as
  ideographs. **Breaking** for code that matches `ValueType` exhaustively.
- `mojifolia::trade` and `read --trade`: commercial invoices, packing lists and
  Japanese export (C-5010) and import (C-5020, header only) declarations.
- `mojifolia-forms`: `money` and `thousands` value types, values of several
  rows (`lines`) and beside a label (`position = "beside"`), `require` for
  table rows, `row_products`, `column_sums` and `at_least` checks, and English
  dates. Labels in Latin letters no longer match inside a longer word.
  **Breaking** for code that matches `Parsed`, `ValueType` or `Position`
  exhaustively or builds `Field`, `TableSpec` or `Template` by hand.

### Changed

- The npm package and the MCP bundles are built by a Rust program, `tools/xtask`,
  instead of Python scripts. Their content is the same.
- `read --sds` finds more headings: `セクション1`, `項目 1.`, `章节： 1.`,
  `部分 1`, titles without a number that follow the section before, and sheets
  with a summary before the sections. Sheets that number the composition 2 and
  the hazards 3 are read by content. 90 of 101 published sheets now split into
  all 16 sections, 70 before. `mojifolia-forms`: `titles` and `also_numbered` of
  a section. **Breaking** for code that builds `Section` by hand.
- CAS numbers with spaces around the hyphens are found if the check digit is
  right.
- Recognition takes the litre of "mg/l" over "I" or "1", and "<" before a number
  over "く", where the model considered them.
- Stored text that has no meaning comes out as U+FFFD instead of unrelated
  characters.
- Reading is faster again: the recognizers load during detection on every page,
  long lines are read first, and the resizing of large pages, the search for
  ruled lines and some operators of the detector use all threads. On 216 real
  pages the total time fell by 10% with the same text, and peak memory fell.
- The MCP tool `read_document` returns positions only with `positions`. They made
  a page too long for most assistants.
- Reading is faster: depthwise and small dense convolutions, which RTen 0.28
  runs without SIMD or slowly, are computed by mojifolia. On 216 real pages on
  a 4-core x86 machine the total time fell by 20% with the same text, and peak
  memory rose by about 10%.
- The two pages of an opened book set vertically are read one after the other,
  right page first.
- On dense vertical pages such as newspapers, reading continues with the
  paragraph to the left before going elsewhere.
- On dense horizontal pages, drawn rules across most of the page separate
  articles and columns.
- `IntakePage` has a new field, `stored`, with the positions of stored text.
- The npm package stores the model weights as float16 and uses `band_pixels`:
  about 14 MB to download instead of 27 MB, and about 150 MB of memory per
  worker for most pages instead of 320 MB. A few characters can differ from
  before.

### Fixed

- The stored text of a PDF is read with the `ToUnicode` map of each font. Some
  PDFs gave unrelated characters with no warning, and others a warning although
  their text was fine.
- Text drawn twice or more to look bold is read once. Columns written by one
  text operator are kept apart, so a CAS number no longer joins the amount
  beside it, and line breaks follow the widths of the glyphs.
- A PDF with zeros or a web page after its end opens.
- Close lines that the detector put into one box, as in page headers, are split
  and read.
- Vertical columns that stand side by side on a mostly horizontal page are read
  right to left. They were read left to right.
- Stored PDF text in fonts that use a predefined UTF-16 or UCS-2 map, such as
  `UniJIS-UTF16-H` in the PDFs of EDINET, is read. Before, these pages had no text.
- A note mark without a number (`※ 19,939`) or with two (`※1,2`) is left out of
  the amount in financial statements. Small note marks in stored PDF text are
  kept apart from the larger text after them.
- `read` takes the stored text of a PDF page that is drawn by a form XObject.
  A little text in forms, such as a watermark, is left out as before.
- Stored PDF text in Type 3 fonts, as browsers write for synthesized bold, is
  read correctly by `read`.

## 0.2.0 - 2027-01-01

### Added

- `mojifolia read` and `read_document`: one result for an image or a PDF, using
  stored PDF text where possible and OCR for the other pages.
- Safety data sheet sections and CAS numbers: `read --sds` and `mojifolia::sds`.
- C, Python and MCP interfaces in `bindings/`.
- hOCR, ALTO, TSV and PAGE XML output: `--format hocr|alto|tsv|page` and
  `Page::to_hocr`, `to_alto`, `to_tsv`, `to_page_xml`.
- A comparison with Tesseract `fast` and `best` models in `scripts/evaluate.py`,
  and a guide for moving from Tesseract.
- `build_page_with_rules`, which also takes the drawn rules of the page.
- Experimental handwriting support: `models/local-handwriting.toml`,
  `scripts/fetch-models.sh --handwriting` and the manifest key `thicken_below`.
- Lines that mix Hangul with Han characters or kana are read by both
  recognizers and put together by position, with `--lang auto` and `ko`. The
  first reading is kept in `candidates`.
- `scripts/make-cjk.py` draws pages with old character forms, units, mixed
  scripts and ruby.
- `Engine::from_files` loads a manifest and its models from memory, for places
  without a file system.
- `web/` and `scripts/build-web.sh` build an npm package for browsers and Node
  with the WebAssembly module and the PP-OCRv6 small models.

### Fixed

- `--lang ja` no longer rewrites signs such as "²" or "—" while preferring
  Japanese character forms, and keeps the old forms (kyujitai) of a page that
  is printed with them.
- Ruby of neighbouring words in one detected box is split, and ruby whose box
  is nearly as thick as its base line is attached.

### Changed

- Reading order: ruled tables are read cell by cell and tables set side by side
  one after the other. Dense vertical pages, such as newspapers, are ordered by
  paragraph. Recognized text is unchanged.
- Forms with a column of names and a column of values are read in rows again
  (columns are read one after another from a wider line on).
- The documentation now recommends `models/local-v6.toml`, which reads real
  documents better in all four languages.
- Reading a page is faster, with the same output: about 6% less time in total
  over real pages and up to about 15% on a small page, measured on four cores. A program that
  reads many small pages in one process may keep more memory than before;
  setting `MALLOC_ARENA_MAX=1` on Linux avoids it.
- The manifests pad short Japanese and Chinese lines less (`min_width = 48`),
  which saves about 6% more time on real pages. The text of some lines differs
  from before, with about the same accuracy.

### Known limits

- Handwriting support is experimental. Bopomofo is not read.
- Tables, newspapers and old Japanese print are still weak.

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

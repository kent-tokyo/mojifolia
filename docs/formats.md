# hOCR, ALTO, TSV and PAGE XML

`--format hocr|alto|tsv|page` and `Page::to_hocr`, `to_alto`, `to_tsv` and
`to_page_xml` write one page. [JSON](json.md) is the only format that keeps
everything.

```sh
mojifolia recognize page.png --models models/local-v6.toml --lang ja --format hocr > page.hocr
```

| `--format` | Format | Checked against |
|---|---|---|
| `hocr` | hOCR 1.2 | The reader in `scripts/check-formats.py`, which also reads Tesseract's |
| `alto` | ALTO 4.4 | The official schema, and the same reader as Tesseract's |
| `tsv` | Columns and levels of `tesseract ... tsv` | The same reader as Tesseract's |
| `page` | PAGE XML 2019-07-15 | The official schema. Tesseract 5.3 has no PAGE output to compare with |

## Common to all four

- Boxes are whole pixels of the input image, clipped to it. ALTO and PAGE also
  keep the four corners of each line, so a tilted line can be recovered. hOCR and
  TSV keep only the upright box.
- Lines are in reading order. Lines that could not be read are kept without words.
- Everything is put in one block (one paragraph in hOCR and TSV). mojifolia does
  not find blocks or paragraphs.
- A "word" is a part of a line between spaces. Japanese and Chinese lines often
  have no space and become one word. Tesseract splits them much finer.
- A word covers the positions of its characters, which are
  [estimates](json.md#line). A word without positions gets the box of its line.
- The confidence of a word is the mean of its character scores, or the line
  score. It is not calibrated and not comparable with Tesseract's or between
  models.
- Only the file name of the image is recorded, not its path.

## What each format loses

Compared with JSON, all four drop `status`, `warnings`, `models`, `transforms`,
`candidates`, `flags`, tables (cells and merged cells), the role of a line (ruby,
zhuyin, margin note) and the link of ruby to its base text. Ruby lines are
written as ordinary lines. Byte ranges and the per-character boxes are dropped.

| | hOCR | ALTO | TSV | PAGE XML |
|---|---|---|---|---|
| Line text as one string | Words only | Words only | Words only | Yes |
| Line confidence | No | No | No | Yes |
| Vertical direction | `x_direction vertical` | No | No | `readingDirection` |
| Language | `lang` | `LANG` | No | Language name, not the script: both Chinese scripts are `Chinese` |
| Four corners | No | Yes | No | Yes |
| Repeated spaces | Lost | Lost | Lost | Kept |

Characters that XML does not allow become U+FFFD. Tabs and line breaks in TSV
text become spaces.

PAGE requires a creation date. It is always `1970-01-01T00:00:00`, so that the
same input gives the same output.

## Check the output

```sh
scripts/check-formats.py page.png --lang ja --tessdata models/tessdata/fast
```

The script writes every format with mojifolia, reads it back and compares the
boxes with the JSON. With `--tessdata` it reads Tesseract's TSV, hOCR and ALTO
for the same image with the same code. `--schemas <dir>` also validates ALTO and
PAGE with `xmllint`; put `alto.xsd` and `page.xsd` there.

# JSON output

`--format json` and `Page::to_json` write one object per page. This describes
`schema_version` `1.2`. `Page::from_json` reads it back.

Coordinates are pixels of the **input image**: origin at the top left, x to the
right, y downwards. This holds even when the page was turned or deskewed. A
`quad` is four points, clockwise from the top left corner of the text.

Positions inside a text (`start`, `end`) are half-open UTF-8 **byte** ranges.

## Page

| Field | Content |
|---|---|
| `schema_version` | Version of this format |
| `page_number` | Starts at 1 |
| `width`, `height` | Size of the input image |
| `status` | `ok`; `blank` (no text found); `partial` (some lines were not recognized); `failed` (no line was recognized) |
| `models` | `role` (`orientation`, `detection`, `recognition`), `id` and `sha256` of each model used |
| `warnings` | `code`, `message` and, if it concerns one line, `line_id` |
| `transforms` | Steps applied before inference, in order. Each is `[a, b, c, d, e, f]` for `x' = a*x + b*y + c`, `y' = d*x + e*y + f` |
| `lines` | Every detected line in reading order |
| `tables` | Filled only with `--tables` |

Warning codes:

| Code | Meaning |
|---|---|
| `vertical_experimental` | Vertical text, which is tested only on small synthetic samples |
| `line_squeezed` | The line was too long for the recognizer and was narrowed |
| `orientation_uncertain` | `--orient` could not decide, the page was kept as is |
| `deskew_skipped` | `--deskew` could not find a text angle, the page was kept as is |
| `tables_skipped` | Tables are not analyzed on pages that were turned |

## Line

| Field | Content |
|---|---|
| `id` | Unique within the page, for example `p1-l0001` |
| `quad`, `direction` | Position; `horizontal` or `vertical` |
| `reading_order` | Starts at 0 |
| `role` | `body`, `ruby`, `zhuyin` or `margin_note` |
| `parent` | For ruby and zhuyin: `line_id`, `start` and `end` of the base text. The range is estimated |
| `text` | Recognized text. Not normalized or converted |
| `language` | The requested language. With `auto`: `ja`, `ko`, or `und` if undecided |
| `status` | `{"kind": "recognized"}`, `{"kind": "empty"}` or `{"kind": "failed", "reason": "..."}` |
| `score` | `value` and `model`, or `null`. Do not compare scores of different models |
| `chars` | One entry per character: `start`, `end`, `quad`, `score`, and `estimated`, which is true when the position is inferred |
| `candidates` | Other readings: `text`, `range` (`null` for the whole line), `language`, `reason`, `score` |
| `flags` | Places to check, filled by `--review`: `start`, `end`, `reason`, `score` |

Lines that could not be read stay in the output with an empty `text`.

`text` is what the recognizer read. With `--lang ja` a Japanese character form
may be preferred (see [models.md](models.md#character-forms)), and a line that
mixes scripts may be put together from two readings. In addition, two exceptions
are applied during recognition: lost spaces may be restored next to Latin letters and digits, and a
line that is a single flat stroke is written as `-`. In the second case the first
reading is kept in `candidates`.

## Table

| Field | Content |
|---|---|
| `id` | For example `p1-t01` |
| `quad` | Position |
| `rows`, `cols` | Grid size |
| `ruled` | True if the grid comes from drawn rules, false if it was inferred from alignment |
| `cells` | `row`, `col` (both start at 0), `row_span`, `col_span`, `line_ids`, `text` |
| `unassigned` | IDs of lines inside the table that fit no cell |

Every grid position is covered by exactly one cell, so empty cells are listed too.

## Detection

`mojifolia detect` and `Detections::to_json` write one object per image. This
describes `schema_version` `1.0`. Coordinates are as above.

| Field | Content |
|---|---|
| `schema_version` | Version of this format |
| `width`, `height` | Size of the input image, also with a region |
| `models` | As for a page, without recognizers |
| `warnings` | `orientation_uncertain` with `--orient` |
| `regions` | One per text line, top to bottom and then left to right. This is not a reading order |
| `regions[].quad`, `direction` | As for a line |
| `regions[].score` | Mean text probability inside the box, 0 to 1. Not a measured accuracy |

A box is a line or a run of text, not a word or a character. With the same
manifest the boxes are the ones `recognize` starts from; `recognize` may still
split a line of ruby.

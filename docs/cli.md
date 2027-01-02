# Command line

Results go to stdout, warnings and status to stderr. Only
`fetch-models` and `lookup` use the network.

## `mojifolia recognize`

Read one PNG, JPEG or WebP image.

```sh
mojifolia recognize page.png --models models/local-v6.toml --lang ja
```

| Option | Values | Default | Effect |
|---|---|---|---|
| `--models` | path | required | [Model manifest](models.md) |
| `--lang` | `ja`, `zh-Hans`, `zh-Hant`, `ko`, `auto` | `auto` | Language of the page. Name it if you know it |
| `--format` | `text`, `json`, `csv`, `hocr`, `alto`, `tsv`, `page` | `text` | `json` is described in [json.md](json.md), `hocr`, `alto`, `tsv` and `page` (PAGE XML) in [formats.md](formats.md). `csv` writes only tables and turns on `--tables` |
| `--text` | `all`, `body`, `annotated` | `all` | For `--format text`: every line; without ruby and margin notes; or with ruby in double angle brackets after its base text |
| `--orient` | | off | Turn pages that are rotated by 90, 180 or 270 degrees |
| `--deskew` | | off | Order the lines of a tilted page along the text angle |
| `--tables` | | off | Find tables (experimental) |
| `--review` | | off | Flag unsure characters and suggest look-alikes. Visible in JSON only |
| `--max-side` | pixels | manifest | Longest side given to the detector, see `detect` below |

Several tables in one CSV output are separated by an empty line. Cell text is
written as recognized. A spreadsheet may run a value that starts with `=`, `+`,
`-` or `@` as a formula, so be careful with pages you do not trust.

## `mojifolia detect`

Find where the text lines of a PNG, JPEG or WebP image are, without reading
them. It is made for screenshots, and `models/local-detect.toml` is the manifest
for that.

```sh
mojifolia detect screen.png --models models/local-detect.toml
mojifolia detect screen.png --models models/local-detect.toml --format tsv
```

| Option | Values | Default | Effect |
|---|---|---|---|
| `--models` | path | required | [Model manifest](models.md). Only its detector is used |
| `--format` | `json`, `tsv` | `json` | See [json.md](json.md#detection). `tsv` has one upright box and its center per line |
| `--orient` | | off | Find the lines of a turned image as on the upright one |
| `--region` | `left,top,width,height` | whole image | Look only at this part, which is faster. Boxes keep the coordinates of the image |
| `--max-side` | pixels | manifest (960 in `local-detect.toml`) | Longest side given to the detector. Smaller is faster, larger keeps small text |

Each run loads the model. A program that looks at many screens should load it
once through the [library or a binding](bindings.md#detection).


Make a searchable PDF (experimental) from images, or add text to a scanned PDF.

```sh
mojifolia pdf scan1.png scan2.jpg --models models/local-v6.toml --lang ja --output out.pdf
mojifolia pdf scanned.pdf --models models/local-v6.toml --lang ja --output out.pdf
```

| Option | Default | Effect |
|---|---|---|
| `--output` | required | New file. An existing file is never overwritten |
| `--dpi` | `150` | Resolution of the input images, which sets the page size. Not used for PDF input |

`--models`, `--lang`, `--orient` and `--deskew` work as above. Pass either images
or one PDF, not both.

In a PDF, only pages that consist of a single upright image get text. The image
must be JPEG, Flate or uncompressed, in RGB or grey. Pages that already have text
are kept as they are. Other pages, including CCITT and JBIG2 scans, are kept and
reported as `unsupported` on stderr. That does not change the exit code.

## `mojifolia pdf-text`

Print the text already stored in a PDF. It needs no model.

```sh
mojifolia pdf-text document.pdf
```

- Pages are separated by a form feed (U+000C).
- Text comes in the order in which the PDF draws it, which is not always the
  reading order. Line breaks depend on how the PDF was made: a PDF written by
  `mojifolia pdf` comes out as one line per page.
- A warning on stderr names pages with no text, and pages whose characters
  cannot be mapped reliably. Use `recognize` on an image of those.

## `mojifolia read`

Read an image or a PDF into one result, page by page. Stored PDF text is used
where it can be trusted; other pages are recognized.

```sh
mojifolia read sds.pdf --models models/local-v6.toml --lang ja --format json
mojifolia read sds.pdf --sds
```

| Option | Default | Effect |
|---|---|---|
| `--models` | none | Without it, only stored PDF text is read. An image needs it |
| `--format` | `text` | `json` or `jsonl` (one line per page), see [bindings.md](bindings.md#document-json). `text` separates pages with a form feed |
| `--invoice` | off | Write a [qualified invoice](forms.md#qualified-invoices) as JSON instead |
| `--tax-invoice` | off | Write a [tax invoice of another country](forms.md#tax-invoices-of-other-countries) as JSON instead |
| `--trade` | off | Write a [trade document](forms.md#trade-documents) as JSON instead |
| `--form <toml>` | off | Write the fields and tables of a [template](forms.md#templates) as JSON instead |
| `--jp-pint <json>` | off | Write the invoice as [JP PINT](forms.md#jp-pint) XML; the file states what the invoice does not show |
| `--sds` | off | Write the [sections of a safety data sheet](bindings.md#safety-data-sheets) as JSON instead |

`--lang`, `--orient`, `--deskew`, `--tables` and `--review` work as for
`recognize`. A page that cannot be read stays in the result with a warning, also
printed to stderr, and does not change the exit code.

## `mojifolia fetch-models`

Download the models that one or more [manifests](models.md) name.

```sh
mojifolia fetch-models models/local-v6.toml
```

Files go where the manifest expects them, next to it, and their SHA-256 is
checked. Files that are already there are not downloaded again. One with other
content is an error and is not replaced. If the manifest does not exist and is
named `local-v6.toml`, `local.toml`, `local-v6-accurate.toml`, `local-v6-auto.toml`,
`local-detect.toml` or `local-handwriting.toml`, it is written first. The command needs `curl`, which Windows, macOS and most Linux systems have.

## `mojifolia lookup`

Ask the National Tax Agency's Web-API whether a registration number was
registered on a day (today in Japan if `--day` is not given).

```sh
MOJIFOLIA_NTA_ID=... mojifolia lookup T7000012050002 --day 2027-01-31
```

It is off until `MOJIFOLIA_NTA_ID` holds an application ID, which you
[request from the agency](https://www.invoice-kohyo.nta.go.jp/web-api/index.html).
The number, the day and the ID are sent to the agency, and nothing of the
document. The result is JSON whose `registration` is `registered`,
`not_registered` or `not_found`. The notice that the terms of the API ask for is
printed to stderr; a service built on this command has to show it too. It needs
`curl`. Failure to get an answer is exit code 3. The request has not been tried
with a real application ID yet.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success. This includes blank pages and pages where some or all lines failed: check the `status` line on stderr or `status` in the JSON |
| 2 | Wrong usage |
| 3 | Input cannot be read or decoded, is over a limit, or is an unsupported PDF; or a file cannot be written |
| 4 | Problem with the manifest, a model, a dictionary, or a language without a model |
| 5 | Inference failed, or a PDF is damaged |

## Limits

| Limit | Value |
|---|---|
| Input file | 50 MiB |
| Image side | 10,000 px |
| Image area | 40 million px |
| Lines per page | 2,000 |
| Pages per PDF | 500 |

Library users can change all but the page count with `Options::with_limits`.

# Forms and invoices

`mojifolia::forms` reads a kind of document from a TOML template: whether a
document is of that kind, its fields and tables, and whether the numbers agree.
`mojifolia::invoice` (feature `invoice`) reads Japanese qualified invoices.
Neither rewrites the text, and what was read is kept apart from what was
checked. Both work on text with positions, from OCR or from the stored text of
a PDF, and need no model of their own.

```sh
mojifolia read invoice.pdf --invoice
mojifolia read scan.png --models models/local-v6.toml --lang ja --invoice
mojifolia read form.pdf --form template.toml
```

In Rust, take the input from `Intake::form_document` or `Page::form_document`:

```rust,ignore
let document = read_document(None, &std::fs::read("invoice.pdf")?, &Options::default())?;
let invoice = mojifolia::invoice::read(&document.form_document());
println!("{}", invoice.to_json());
```

The crates `mojifolia-forms` and `mojifolia-invoice` can be used without
mojifolia: build a `Document` from your own pieces of text.

## Templates

```toml
[document]
id = "example.order"
title = "注文書"

[detect]
keywords = ["注文書", "注文番号"]
minimum_matches = 2          # default 1
exclude = ["見積"]

[[fields]]
id = "order_number"
labels = ["注文番号"]        # tried in this order

[[fields]]
id = "total"
labels = ["合計金額", "合計"]
type = "amount"              # text (default), amount, decimal or date
position = "any"             # any (default), right or below
required = true

[[fields]]
id = "goods"
labels = ["小計"]
type = "amount"

[[fields]]
id = "tax"
labels = ["消費税"]
type = "amount"

[[checks]]
id = "total"
equals = "total"
sum = ["goods", "tax"]
tolerance = 0

[[tables]]
id = "items"
minimum_columns = 2          # headings needed to find the table
end = ["小計", "合計"]       # a row starting with one of these ends it
continue_with = "amount"     # go on to a page without a heading row

[[tables.columns]]
id = "name"
labels = ["品名"]

[[tables.columns]]
id = "amount"
labels = ["金額"]
type = "amount"
```

A template may also split numbered sections (`[sections]`), as
[the one for safety data sheets](../crates/mojifolia-core/src/sds.toml) does. An item
can list whole `titles` that are a heading without a number, and the numbers
that it is `also_numbered` with.

- A label matches regardless of spaces, width and letter case.
- A value stands after its label, to its right, or below it.
- A table has any number of rows and needs no ruling lines. It continues on the
  next page if its heading row is repeated there. `left` of a row keeps the
  indentation, and `unit` the multiplier of a note such as `（単位：千円）`.

## Items without headings

`[[item_lines]]` reads items listed as on receipts: a name and a price in a row,
with a count line such as `2コ × 単150` before or after it. The result is a table
with `description`, `amount` and, where stated, `quantity`, `unit` and
`unit_price`.

```toml
[[item_lines]]
id = "items"
end = ["小計", "合計"]          # a row with one of these ends the items
skip = ["お預り", "お釣り"]      # rows that are not items
discount = ["値引", "割引"]      # the amount is taken off
units = ["点", "コ", "個"]
```

A price needs a currency sign (`¥`, `円`) or must stand in the column of the
prices that have one.

## Values

Every value has `raw` (as written), `parsed`, `page`, `rect`, `line_id` and
`alternatives` (other readings of the line).

| `parsed.kind` | Meaning |
|---|---|
| `amount` | Whole number. `△`, `▲`, `(…)` and `-` make it negative |
| `decimal` | `digits / 10^scale` |
| `date` | `YYYY-MM-DD`, also from `令和9年4月1日` |
| `blank` | A dash. Not zero |
| `unreadable` | Not in the expected form, for example `1.000` as an amount. Nothing is guessed |

Positions are on the upright page: if the page was turned or deskewed they
differ from the input image. Use `line_id` to go back to the [page
JSON](json.md). For stored PDF text the widths are estimates.

## Checks

A check has a `rule`, a `status` (`passed`, `failed`, or `unknown` when
something needed is missing), the `difference`, the `fields` involved and, if
another reading of one line would make it pass, a `suggestion`.

## Trade documents

`--trade` picks one of four built-in templates
([`crates/mojifolia-core/src/trade/`](../crates/mojifolia-core/src/trade)): commercial invoices, packing lists, export
declarations (customs form C-5010) and import declarations (C-5020). It prints
the template, fields, item table and checks, or `null`.

```sh
mojifolia read invoice.pdf --trade
```

## Tax invoices of other countries

`--tax-invoice` picks one of six built-in templates
([`crates/mojifolia-core/src/tax_invoice/`](../crates/mojifolia-core/src/tax_invoice)) and prints the template, fields, item
table and checks, or `null`. In Rust it is `mojifolia::tax_invoice::read`.
Japanese invoices have their own command, [`--invoice`](#qualified-invoices).

```sh
mojifolia read invoice.pdf --tax-invoice
mojifolia read scan.png --tax-invoice --models models/local-v6.toml --lang ko
```

| Template | Document | Registration number checked |
|---|---|---|
| `kr.tax_invoice` | Korean 세금계산서 | Business registration number |
| `cn.fapiao` | Chinese 数电发票 and 增值税发票 | Unified social credit code |
| `tw.uniform_invoice` | Taiwanese 統一發票 | 統一編號 |
| `vat.en` | English VAT invoice (UK, EU) | GB, DE and FR VAT numbers |
| `vat.de` | German Rechnung | Same |
| `vat.fr` | French facture | Same |

Checks: the tax is a rate of its base, net plus tax makes the total, the items
add up, quantity × unit price is the amount, and on Chinese and Taiwanese
invoices the total in formal numerals agrees with the figures. A check digit is
reported as `<field>_check_digit`, and is `unknown` for a number with no rule
here, such as VAT numbers of other countries.

**Limits.** Nothing is looked up at a tax office and nothing says whether an
invoice is valid for tax purposes. The VAT checks accept any of the listed rates
of a country group, and a total taxed at several rates is `unknown`. In PDF text
that is stored with spaces inside words, such as `M ay`, a date written with a
month name is not read. Receipts without a heading row give no items. Measured
on sample documents
([`scripts/make-tax-invoices.py`](../scripts/make-tax-invoices.py)) only.

Templates also have these keys:

| Key | Meaning |
|---|---|
| `type = "money"` | Currency and decimals, such as `US$1,200.50` |
| `type = "thousands"` | A 千円 column: `2,500 000` is 2500000 |
| `lines = 4` | A text value of several rows under its label |
| `position = "beside"` | Right of the label, a little above or below it |
| `require = "column"` | Rows without it continue the text above, or are dropped |
| `[[row_products]]` | `equals` is the product of two `factors` in each row |
| `[[column_sums]]` | A field is the sum of a column |
| `[[at_least]]` | Field `large` is not below field `small` |
| `position = "left"` | Left of the label |
| `[format]` | `decimal_comma`, `day_first`, `currency` of `¥`, `元` and `$`, `roc_year`, `months` |
| `type = "number_words"` | An amount in Chinese formal numerals, such as `壹佰圆整` |
| `patterns` | A code of a fixed form: `#` digit, `@` letter, `*` either |
| `check_digit` | `kr_business`, `cn_credit_code`, `tw_business` or `vat` |
| `at_start`, `except` | The label starts its piece of text, or is not in a piece with these words |
| `nth = { nth = 2, of = 2 }` | The second of exactly two equal labels, as for a buyer |
| `value = 2` | The second value right of the label |
| `anywhere` | Without a label, the first value of this form |
| `outside_tables` | Not in the heading row of a table |
| `[[tax_checks]]` | A tax is a rate of its base, per field or per row |
| `[[rate_lines]]` | Lines of base, rate and tax found around each rate, with their totals |

**Limits.** Nothing is judged under customs law and no code is looked up. The
item names and codes of the import declaration are not read. Its tax lines are
found by their rates, so a rate that is not recognized leaves its line out, and
the totals then do not pass. A value without a
label, such as a seller printed at the top, is not found. In stored PDF text,
columns set close together can come out as one piece, which leaves a quantity
in the description. Measured on sample documents
([`scripts/make-trade-forms.py`](../scripts/make-trade-forms.py)) and the
customs examples of the two declarations, not on real ones.

## Qualified invoices

`--invoice` gives the kind (`jp_qualified_invoice`, or
`jp_simplified_invoice` when no recipient is named), number, dates, issuer and
registration number, recipient, items, the amount and tax of each rate, total,
bank account lines, their parts (`accounts`: bank, branch, kind, number,
holder) and `validation`:

`mojifolia::invoice::check_account` compares the accounts with ones you have on
file for the issuer (by registration number or name) and gives `matched`,
`changed`, `unknown_issuer` or `not_found`. Nothing is sent anywhere. A change is
a reason to ask the issuer through a contact you already had; a match does not
show that an invoice is genuine.

An invoice whose total cannot be read as yen but has amounts in dollars, euros
or pounds gets `currency`, its figures become `money` values with decimals,
and `tax_in_yen` of each rate is read. With an exchange rate on the page (TTM,
レート, `1USD=…`) the rule `tax_in_yen_10` checks it within one yen. Check
differences of such an invoice are in hundredths.

### JP PINT

`to_jp_pint` (`mojifolia read invoice.pdf --jp-pint parties.json`) writes an
invoice as a Peppol PINT invoice for Japan. The file states what a paper invoice
does not show; the electronic addresses of both parties are required:

```json
{
  "seller": { "endpoint": "0221:T7000012050002" },
  "buyer": { "endpoint": "0188:1234567890123" }
}
```

`seller` and `buyer` also take `name` and `country` (`JP` by default), and the
top level `number`, `issue_date`, `period_start` and `period_end`, which replace
what was read. Nothing is written, and the reasons are listed, when something
required is missing or the items, taxes and total do not add up. Only invoices
in yen with prices before tax at 10% and 8% are written: not receipts with tax
included, returns or other currencies. Every unit is `C62` (one), and the tax
category is `S`. Output from sample invoices passed the two rule sets of JP
PINT 1.1.3 and the UBL 2.1 schema; it has not been sent through a Peppol
network.

To look up a registration number, `lookup_url` builds the address of the
National Tax Agency's Web-API for a day and `registration_on` reads the
response. Neither sends anything. The command
[`mojifolia lookup`](cli.md#mojifolia-lookup) does the request, with your own
application ID.

Receipts have no heading row: their items come from `[[item_lines]]`
([above](#items-without-headings)). The result also has `subtotal`, `tendered`,
`change`, `item_count`, `payment_method` (`cash`, `credit_card`, `debit_card`,
`electronic_money`, `code` or `voucher`), `transaction_time` and `phone`.

| Rule | Passes when |
|---|---|
| `tax_10`, `tax_8`, `tax_1` | The tax is the rate of the amount, rounded down, up or to the nearest yen, once per rate |
| `rate_N_on_date` | The rate applied on the date of the sale |
| `item_N` | Quantity × unit price is the amount, within one yen |
| `items_sum`, `items_sum_N` | The items add up to the stated amounts |
| `total` | The amounts, plus tax where not included, make the total |
| `subtotal` | The items add up to the stated subtotal |
| `change` | Money handed over is the total plus the change |
| `item_count` | The counts add up to the stated number (does not affect `arithmetic`) |

`arithmetic` is `passed` only when the total agrees with other figures (the
`total` or `change` rule) and no sum failed. `review` lists what to compare with
the original: `total_not_confirmed`, `tax_10_not_checked`,
`conflicting_amounts_10` (two figures are stated for a rate),
`items_not_confirmed` (no sum agrees with the items), `issuer_not_confirmed`
(a shop's name read from the head of a receipt) and failed rules such as
`items_sum_failed`.
Dollars beside yen totals are not read and give `foreign_currency`. An empty list does not mean that every character was
read right.

On a receipt, `issuer.name` is the shop and branch at its head and
`issuer.company` the line naming a company. A total set apart from its label is
taken only when the payment or the change agrees with it. A tax printed without
its rate gets the rate the total shows.

Returns and discounts stated per rate beside the sales, as on a payment notice,
are in `returns` and are taken off the total. A document titled 返還請求書 is a
`jp_return_invoice`. Items go on to a following page without a repeated heading
row, and sums carried over (繰越) are not items.

Rates are 10% and 8%, and 1% for food and drink from 2027-04-01 to 2029-03-31.
`missing_qualified` and `missing_simplified` list required entries that were
not found.

**Limits.** This is not a ruling on whether an invoice qualifies for tax
purposes. `read` does not look up registration numbers (`registration` is
`not_checked`); a warning asks to compare a number whose digits are not a
corporate number, which is also normal for sole proprietors. It has been measured only
on sample invoices and receipts
([`scripts/make-invoices.py`](../scripts/make-invoices.py),
[`scripts/make-receipts.py`](../scripts/make-receipts.py) and 10 sample images of
[Japan OCR Mini Benchmark](https://huggingface.co/datasets/K10124/japan-ocr-mini-benchmark),
CC BY 4.0) and four receipt examples in National Tax Agency guidance. On
photographed receipts of the public JaWildText set, only a little over half of
the fields were read right.

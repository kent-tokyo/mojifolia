# Supported forms

Which kinds of document mojifolia turns into named fields, and how far each has
been tested. Any other document can still be [read as text, tables or
JSON](cli.md), and you can describe your own form in a [template](#other-forms).

| Document | Use | Tested on | In a release |
|---|---|---|---|
| [Qualified invoice](#japanese-invoices-and-receipts) (適格請求書) | `read --invoice` | Sample documents | 0.3.0 |
| [Simplified invoice, receipt](#japanese-invoices-and-receipts) (適格簡易請求書、領収書、レシート), with items | `read --invoice` | Sample documents | 0.3.0 |
| [Tax invoices of Korea, China and Taiwan](#tax-invoices-of-other-countries) | `read --tax-invoice` | Sample documents | 0.3.0 |
| [VAT invoices in English, German and French](#tax-invoices-of-other-countries) | `read --tax-invoice` | Sample documents | 0.3.0 |
| [Commercial invoice](#trade-documents) | `read --trade` | Sample documents | 0.3.0 |
| [Packing list](#trade-documents) | `read --trade` | Sample documents | 0.3.0 |
| [Japanese export declaration](#trade-documents) C-5010 (輸出申告書) | `read --trade` | One official example | 0.3.0 |
| [Japanese import declaration](#trade-documents) C-5020 (輸入(納税)申告書) | `read --trade` | Sample documents, one official example | 0.3.0 |
| [Japanese financial statements](#financial-statements) (財務諸表), experimental | Rust library, MCP server | 16 real annual reports, sample pages | 0.3.0 |
| [Safety data sheet](#safety-data-sheets) (SDS) | `read --sds` | 101 real sheets | 0.2.0 |
| [Your own form](#other-forms) | `read --form` | - | 0.3.0 |

"Sample documents" are drawn by a script and much easier than real ones, so try
your own documents before you rely on a result.

All of them take PDFs with stored text, which need no model, and images or
scans, which need `--models`. Scans give more errors. What was read is never
corrected: a sum that does not add up is reported next to it.

## Japanese invoices and receipts

- **Read:** number, dates, issuer, registration number (登録番号), recipient,
  items, amount and tax of each rate, total, bank account lines.
- **Checked:** tax of each rate, whether the rate applied on that date, quantity
  × unit price, sums, total, and which required entries were not found.
- **Not done:** looking up the registration number, or deciding whether an
  invoice qualifies for tax purposes.
- **Receipts:** items are read without a heading row, with the count and unit
  price, discounts and the reduced-rate mark, and so are the subtotal, payment
  method, money handed over, change, item count, time and telephone number.
  Checked: subtotal, change, item count. A shop name set only as a logo or at
  the foot may be missed. `--invoice` does not tell whether a document is an
  invoice at all: other documents give a result with most entries empty.

Details: [forms.md](forms.md#qualified-invoices)

## Tax invoices of other countries

`--tax-invoice` chooses the kind by itself and prints `null` if none fits.

- **Read:** number, date, seller and buyer names where labelled, registration
  numbers, net amount, tax, total, items.
- **Checked:** tax rate, sums, total, the total in formal numerals (China,
  Taiwan) and the check digit of registration numbers (Korea, China, Taiwan,
  British, German and French VAT numbers).
- **Not done:** looking up a number or deciding whether an invoice is valid for
  tax purposes. Other languages than those listed are not read.

Details: [forms.md](forms.md#tax-invoices-of-other-countries)

## Trade documents

`--trade` chooses the kind by itself and prints `null` if none fits. Commercial
invoices and packing lists need English headings.

| Kind | Read | Checked |
|---|---|---|
| Commercial invoice | Number, date, seller, buyer, Incoterms, payment terms, origin, ports, total; items with HS code, quantity, unit price and amount | Quantity × unit price, total |
| Packing list | Number, date, shipper, consignee, packages, weights, measurement, marks; items | Net and gross weight totals, gross not below net |
| Export declaration | Number, dates, exporter, consignee, port, vessel, destination; items with statistics code, quantity and FOB value | Nothing |
| Import declaration | Number, dates, importer, shipper, ports, vessel, origin, bill of lading number, storage place; tax lines and totals | Each tax line, consumption tax and local consumption tax totals |

- **Not done:** item names and codes of the import declaration, looking up codes,
  or any judgement under customs law.
- A seller printed without a label is not found. An address can run into the
  line below it, and narrow columns can run together.

Details: [forms.md](forms.md#trade-documents)

## Financial statements

There is no command for these yet. Use `mojifolia::financial` in Rust or the
[MCP server](mcp.md).

- **Read:** balance sheet (貸借対照表), income statement (損益計算書), cash flow
  statement (キャッシュ・フロー計算書), changes in equity (株主資本等変動計算書) and
  trial balance (試算表), consolidated or not, under Japanese GAAP or IFRS:
  account names, amounts of each period, unit.
- **Checked:** the relations between the main totals, each total against the
  rows above it, and debit against credit.
- **Measured:** In eight annual reports held out from development, 99.6% of the
  amounts of known accounts were right with the stored text of the PDF, and 94.0%
  with OCR. The pages were clean renderings, not
  scans. Trial balances were tested on sample pages only.
- **Experimental:** IFRS statements. On reports not used to build it, 91.7% of
  the amounts of known accounts were right and checks raised false alarms.
- **Not done:** trial balances with the account names in the middle.

Details: [financial.md](financial.md)

## Safety data sheets

- **Read:** the 16 numbered sections and the CAS numbers, in Japanese, Chinese,
  Korean or English.
- **Checked:** the check digit of each CAS number, and which sections are missing.
- **Measured:** 90 of 101 published sheets with stored text split into all 16
  sections. The rules were written while looking at 90 of the sheets; the other
  11 all split. Of the sheets that did not, two store text that cannot be read
  and three are not written in the 16 sections.
- **Not done:** splitting the text inside a section into values. Two-column
  layouts split badly.

Details: [bindings.md](bindings.md#safety-data-sheets)

## Other forms

For a form that is not listed, such as a purchase order, write a
[TOML template](forms.md#templates) with its labels, table headings and sums. It
needs no change to the program.

There is no built-in support for:

- invoices of other countries than those above
- bills of lading, air waybills, certificates of origin and customs permits

Handwritten entries are [experimental](models.md#handwriting) on any form.

## Outside the command line

C and Python return the sections of safety data sheets, but not yet the other
kinds. The MCP server reads
[all of them](mcp.md#tools). The browser package reads only
text and tables.

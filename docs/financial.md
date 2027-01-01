# Financial statements

`mojifolia::financial` reads the rows of a balance sheet, income statement or
cash flow statement and checks their totals. It is experimental.

```rust
use mojifolia::financial::{check, read_statement, Status};
use mojifolia::forms::{Document, Piece, Rect};

let row = |y: f64, name: &str, amount: &str| {
    [
        Piece::new(1, Rect::new(60.0, y, 200.0, y + 24.0), name),
        Piece::new(1, Rect::new(600.0, y, 700.0, y + 24.0), amount),
    ]
};
// `Page::form_document` gives the same from a recognized page.
let document = Document::from_pieces(
    [
        row(0.0, "資産合計", "35,000"),
        row(40.0, "負債合計", "14,000"),
        row(80.0, "純資産合計", "27,000"),
    ]
    .concat(),
);
let statement = read_statement(&document);
let checks = check(&statement.items, statement.unit);
assert!(checks.iter().any(|c| c.status == Status::Failed));
```

- A row is a name followed by amounts. Period columns are told apart by the
  right edges of the amounts; their headings are not read yet, nor is whether
  the statement is consolidated.
- Each value keeps its text, page, position and line id. `△`, `▲` and brackets
  are negative, a dash is blank and not zero, and anything unclear is
  `unreadable`.
- Account names are matched exactly against a list and mapped to EDINET element
  names, which were checked to exist in the EDINET account list (ESE140115).
- A failed rule means the numbers do not add up. The cause may be a misread or
  the document itself. Rows are never changed; other readings that would fix a
  rule are returned as suggestions.
- Only amounts that take part in a rule are checked. A misread detail line such
  as cash or receivables goes unnoticed.
- In thousands of yen and larger units a total may differ from its parts by up
  to one unit per added part.

## Measurement

Pages drawn by `scripts/make-financial.py` (IPA Gothic, invented companies, four
per statement and image type), read with `models/local-v6.toml --lang ja --tables`
and scored by `scripts/eval-financial.py`. Spaces are ignored. Drawn pages are
much easier than real filings.

| statement | image | rows read by position | rows read from tables | names exact | amounts exact |
|---|---|---|---|---|---|
| bs | clean | 68/72 | 56/72 | 68/72 | 144/144 |
| bs | scan | 36/72 | 32/72 | 36/72 | 144/144 |
| bs | small | 36/72 | 34/72 | 36/72 | 144/144 |
| pl | clean | 52/52 | 52/52 | 52/52 | 104/104 |
| pl | scan | 52/52 | 52/52 | 52/52 | 104/104 |
| pl | small | 52/52 | 52/52 | 52/52 | 104/104 |

The balance sheet misses are kanji read in the wrong form in Japanese text
(資產 for 資産, 利益剩余金 for 利益剰余金). Account matching folds these. Amounts
often come with a space after the comma (`888, 458`), which the parser accepts.

With `read_statement` (`examples/financial_check.rs`), every rule passed
on all 24 pages: no false alarms.

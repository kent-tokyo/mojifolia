# Financial statements

`mojifolia::financial` checks the amounts of a balance sheet, income statement
or cash flow statement. It is experimental. It does not find the rows on a page:
give it one `Item` per row.

```rust
use mojifolia::financial::{check, Item, Status, Unit};

let items = [
    Item::new("資産合計", &["35,000"]),
    Item::new("負債合計", &["14,000"]),
    Item::new("純資産合計", &["27,000"]),
];
let checks = check(&items, Some(Unit::MillionYen));
assert!(checks.iter().any(|c| c.status == Status::Fail));
```

- Amounts keep their text. `△`, `▲` and brackets are negative, a dash is blank
  and not zero, and anything unclear is `unreadable`.
- Account names are matched exactly against a list and mapped to EDINET element
  names. The element names are not yet verified against the published taxonomy.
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

With rows grouped by position (`examples/financial_check.rs`), every rule passed
on all 24 pages: no false alarms.

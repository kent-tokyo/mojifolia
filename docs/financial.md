# Financial statements

`mojifolia::financial` reads the rows of a balance sheet, income statement,
cash flow statement or statement of changes in equity and checks their totals,
under Japanese GAAP and IFRS. It is experimental.

**IFRS support is experimental.** On reports not used to build it, many amounts
were missed and checks failed on correct numbers. See
[IFRS and changes in equity](#ifrs-and-changes-in-equity).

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
// In a longer report, `find_statements` gives each statement as a document.
let statement = read_statement(&document);
let checks = check(&statement.items, statement.unit);
assert!(checks.iter().any(|c| c.status == Status::Failed));
```

- A row is a name followed by amounts. Columns are told apart by the right
  edges of the amounts. The text above a column is its heading; 前… and 当…,
  also on a line above the date, mark the previous and current period.
- Note marks such as ※1 and a column of note numbers are left out. A name
  wrapped over two lines with its amounts between them is one row.
- The title gives the kind of statement and whether it is consolidated (連結).
- Changes in equity (株主資本等変動計算書, 持分変動計算書) are split into one
  document for each year and part of the table, since their columns differ.
  Down each column the closing balance is checked against the opening one and
  the changes, and across the rows total columns are found from the amounts.
- A statement with names that only IFRS uses has `ifrs` set, and its known
  accounts get element names of the IFRS part of the taxonomy (`jpigp_cor`),
  such as `RevenueIFRS`.
- `check_trial_balance` checks the 合計 row of a trial balance whose account
  names come first and whose headings name 借方 and 貸方. Rows ending in 計 or
  利益 are taken as subtotals. Layouts with the account names in the middle are
  not read.
- Each value keeps its text, page, position and line id. `△`, `▲` and brackets
  are negative, a dash is blank and not zero, and anything unclear is
  `unreadable`. So is an amount whose box is too wide for its text, which
  often holds a note mark read as a digit.
- Account names are matched exactly against a list and mapped to EDINET element
  names, which were checked to exist in the EDINET account list (ESE140115).
- Rows between the increase in cash and the closing balance, such as cash of a
  new subsidiary, count towards the closing balance. The operating profit rule
  is not applied to statements with その他の収益 or その他の費用 (IFRS).
- A failed rule means the numbers do not add up. The cause may be a misread or
  the document itself. Rows are never changed; other readings that would fix a
  rule are returned as suggestions.
- A total (a name ending in 合計, 小計 and the three cash flow totals) is checked
  against the rows listed above it. Which rows it adds up is found from the
  amounts: the run that agrees in the most columns, so a column that disagrees
  with it is a failure. A total that no column agrees with is not reported,
  except 小計, which always adds up everything above it. A "（純額）" row is
  checked against the accumulated depreciation or impairment above it.
- `check_between` compares the amounts that the income statement and the cash
  flows of a report share, such as 税金等調整前当期純利益.
- A detail row that no total covers, or a total misread in every column, can
  still go unnoticed.
- In thousands of yen and larger units a total may differ from its parts by up
  to one unit per added part.

## Measurement

Pages drawn by `scripts/make-financial.py` (IPA Gothic, sample companies, four
per statement (balance sheet, income statement, trial balance) and image type), read with `models/local-v6.toml --lang ja --tables`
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
| tb | clean | 44/44 | 44/44 | 44/44 | 176/176 |
| tb | scan | 44/44 | 44/44 | 44/44 | 176/176 |
| tb | small | 44/44 | 44/44 | 44/44 | 176/176 |

The balance sheet misses are kanji read in the wrong form in Japanese text
(資產 for 資産, 利益剩余金 for 利益剰余金). Account matching folds these. Amounts
often come with a space after the comma (`888, 458`), which the parser accepts.

With `read_statement` (`examples/financial_check.rs`), every rule passed
on all 36 pages: no false alarms. The kind and the column headings were right on
all of them.

### Annual securities reports

Sixteen annual securities reports from EDINET (2026 filings of general
businesses, drawn at random), eight for development and eight held out. The
balance sheet, income statement and cash flow pages were drawn at 200 dpi from
the PDF, read as images, and compared with the XBRL values of the same filing.
The files are not part of the repository. These are clean renderings, not scans.

| set | amounts of known accounts, correct | amounts not in the XBRL | failed rules | with a correct-looking suggestion |
|---|---|---|---|---|
| development | 883/920 (96.0%) | 135/2531 | 3 | 3 |
| held out | 912/970 (94.0%) | 74/2447 | 6 | 3 |
| held out, before the fixes made on the development set | 858/970 (88.5%) | - | 19 | 0 |

The filings add up, so each failed rule is a misreading. The common one is a
note mark such as ※2 read as a digit and joined to the amount
(`※2 5,677,926` read as `25,677,926`). A box that is too wide for its text now
marks such an amount unreadable and offers the reading without the digit. This
turned 54 of 189 wrong amounts on the development set and 42 of 116 on the held
out set into unreadable ones. The others still pass unnoticed where no rule
covers them. The held-out set had been measured once before this change, so it
is no longer unseen. The kind of statement, the unit and the period columns
were right on every held-out statement.

The PDFs themselves store their text, which is exact. Read from it with
`find_statements`, without OCR:

| set | amounts of known accounts, correct | failed rules |
|---|---|---|
| development | 920/920 (100%) | 0 |
| held out | 968/970 (99.8%) | 0 |

Every statement of the sixteen reports was found except a consolidated balance
sheet under IFRS, and nothing else was taken for one. On the first run on the
held-out set 960 were correct; 8 of the other 10 had a note mark without a number
(`※ 19,939`) or with two (`※1,2` directly before `1,259`), which are handled
now. The remaining 2 were an account name that continues on a second line,
which is joined now.

Later, ten more annual reports under Japanese GAAP were read from their text:
1206/1212 amounts were correct on the first run, all misses being that same
kind of wrapped name, and 1212/1212 after the fix. To see what the checks
catch, each amount read from the text of the 26 reports was changed by one
digit, one at a time, and the failed rules counted: 96% to 97% of the changes
were noticed by a rule, against about 25% before the totals of the rows above
were checked. No rule failed on the unchanged statements. All of these reports
have now been looked at, so none of these figures is from unseen documents.

Ten further Japanese GAAP reports were then scored in totals only, without
looking at their errors: 1046/1048 amounts were correct, as with version 0.3.0,
and 97.7% of one digit changes were noticed (3613/3698). Two rules failed, the
same number as with 0.3.0.

### IFRS and changes in equity

Ten annual reports under IFRS were used to add IFRS and changes in equity. Read
from their text, 1089/1105 amounts of known accounts were correct and 8 rules
failed on the unchanged statements, all in changes in equity. Ten further IFRS
reports, scored in totals only, are much worse: 1050/1145 correct and 65 failed
rules, 28 of them in changes in equity. Since the text of these reports is
exact, such failures are mostly false alarms. Treat IFRS results with care.

On the Japanese GAAP reports the rules of changes in equity failed twice in 26
reports, where the stored text ran several cells together. With these rules,
98.0% of one digit changes were noticed (5100/5205) on the ten reports scored in
totals only.

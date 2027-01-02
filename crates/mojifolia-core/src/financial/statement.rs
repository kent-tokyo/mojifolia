//! Rows of account names and amounts from positioned text.

use mojifolia_forms::{narrow, parse_amount, unit_in, Document, Parsed, Piece, Value, ValueType};
use serde::Serialize;

use super::accounts::{ifrs_concept, is_ifrs_name};
use super::check::without_note_number;
use super::{concept, Item};

/// Which statement the title names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    BalanceSheet,
    IncomeStatement,
    CashFlows,
    ChangesInEquity,
    TrialBalance,
}

/// Which year or term a column belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Previous,
    Current,
}

/// One amount column.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Column {
    /// The text above the column, as written.
    pub heading: Option<String>,
    pub period: Option<Period>,
}

/// The rows of a statement that have amounts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Statement {
    pub kind: Option<Kind>,
    /// `true` when the title says 連結, `false` for a title without it.
    pub consolidated: Option<bool>,
    /// The account names are those of IFRS. Reading such statements is
    /// experimental: checks can fail on amounts that are correct.
    pub ifrs: bool,
    /// Multiplier of the first unit note, such as 1000 for 千円.
    pub unit: Option<i64>,
    pub columns: Vec<Column>,
    pub items: Vec<Item>,
}

/// The kind named by a title line, and whether it says 連結.
pub(super) fn title(text: &str) -> Option<(Kind, bool)> {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    // A sentence that mentions a statement is not its title.
    if s.chars().count() > 30 {
        return None;
    }
    let kind = [
        ("貸借対照表", Kind::BalanceSheet),
        ("財政状態計算書", Kind::BalanceSheet),
        ("持分変動計算書", Kind::ChangesInEquity),
        ("株主資本等変動計算書", Kind::ChangesInEquity),
        ("損益計算書", Kind::IncomeStatement),
        ("キャッシュ・フロー計算書", Kind::CashFlows),
        ("キャッシュフロー計算書", Kind::CashFlows),
        ("試算表", Kind::TrialBalance),
    ]
    .into_iter()
    .find(|(name, _)| s.contains(name))?
    .1;
    Some((kind, s.contains("連結")))
}

fn period(heading: &str) -> Option<Period> {
    let s: String = heading.chars().filter(|c| !c.is_whitespace()).collect();
    // "前月残高" is the opening balance of a trial balance, not a past year.
    let starts = |first: char| {
        s.strip_prefix(first).is_some_and(|rest| {
            ["連結", "事業", "会計", "年度", "期"]
                .iter()
                .any(|w| rest.starts_with(w))
        })
    };
    if starts('前') {
        Some(Period::Previous)
    } else if starts('当') {
        Some(Period::Current)
    } else {
        None
    }
}

/// A unit written on its own, without "単位".
fn bare_unit(text: &str) -> Option<i64> {
    match text.trim() {
        "千円" => Some(1_000),
        "百万円" => Some(1_000_000),
        _ => None,
    }
}

/// A reference to a note, such as "※1" or "*2,*4", that stands on its own.
fn is_note_mark(text: &str) -> bool {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut digits = 0;
    // "※6 7" is a note mark and an amount of one digit, set apart by a space.
    after_note_mark(text) == text
        && s.starts_with(['※', '*', '＊'])
        && s.chars().count() <= 12
        && s.chars().all(|c| {
            digits = if c.is_numeric() { digits + 1 } else { 0 };
            // Three digits in a row belong to an amount.
            digits < 3
        })
}

/// The amount of a cell whose line also holds a note mark, as in "※1 3,779".
/// The mark has to be set apart by a space; otherwise the text stays whole.
fn after_note_mark(text: &str) -> &str {
    let Some(mut rest) = text.trim().strip_prefix(['※', '*', '＊']) else {
        return text;
    };
    // A statement with a single note may leave its mark without a number.
    let bare = rest.trim_start();
    let first = bare.split_whitespace().next().unwrap_or("");
    if bare.len() < rest.len() && first.contains(',') && parse_amount(bare) != Parsed::Unreadable {
        return bare;
    }
    loop {
        rest = rest.trim_start();
        let digits = rest.find(|c: char| !c.is_numeric()).unwrap_or(rest.len());
        if digits == 0 || rest[..digits].chars().count() > 2 {
            return text;
        }
        let after = &rest[digits..];
        let next = after.trim_start();
        match next.strip_prefix([',', '，', '、']) {
            // Another mark follows the separator, as in "※1,※2" or "※1,2".
            Some(more)
                if more
                    .trim_start()
                    .starts_with(|c: char| matches!(c, '※' | '*' | '＊') || c.is_numeric()) =>
            {
                rest = more.trim_start().trim_start_matches(['※', '*', '＊']);
            }
            _ if next.len() < after.len() && parse_amount(next) != Parsed::Unreadable => {
                return next;
            }
            _ => return text,
        }
    }
}

/// Two numbers with only a space between them, such as a note number that lost
/// its mark. Reading them as one amount would be wrong.
fn two_numbers(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.windows(2).any(|w| {
        w[0].ends_with(|c: char| c.is_numeric()) && w[1].starts_with(|c: char| c.is_numeric())
    })
}

/// Marks the amounts whose box is too wide for their text as unreadable.
///
/// Recognition can join "※2" to an amount and lose the mark, which leaves
/// "25,677,926" for "※2 5,677,926". The amounts of a statement are set in one
/// size, so the width of a box follows from its characters, and what is left
/// over is ink that the text does not account for.
fn doubt_wide_amounts(items: &mut [Item]) {
    let characters = |text: &str| -> f64 {
        text.chars()
            .map(|c| match c {
                c if c.is_whitespace() => 0.0,
                ',' | '.' => 0.5,
                _ => 1.0,
            })
            .sum()
    };
    let cells: Vec<(f64, f64)> = items
        .iter()
        .flat_map(|i| i.values.iter().flatten())
        // Stored text may end in spaces, which widen the box.
        .filter(|v| v.amount().is_some() && v.raw.contains(',') && v.raw == v.raw.trim())
        .map(|v| (characters(&v.raw), v.rect.right - v.rect.left))
        .collect();
    let median = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied()
    };
    let slopes = cells.iter().flat_map(|a| {
        cells
            .iter()
            .filter(|b| b.0 > a.0)
            .map(|b| (b.1 - a.1) / (b.0 - a.0))
    });
    // With a few amounts the width of a character cannot be told.
    let Some(width) = median(slopes.collect()).filter(|w| *w > 0.0 && cells.len() >= 8) else {
        return;
    };
    let Some(padding) = median(cells.iter().map(|c| c.1 - width * c.0).collect()) else {
        return;
    };
    for value in items.iter_mut().flat_map(|i| i.values.iter_mut().flatten()) {
        let spare = (value.rect.right - value.rect.left - padding) / width - characters(&value.raw);
        // Only a bare number can hold a lost mark.
        let bare = value.raw == value.raw.trim();
        if spare > 1.2 && bare && value.raw.starts_with(|c: char| c.is_ascii_digit()) {
            let others = without_note_number(&value.raw);
            if !others.is_empty() {
                value.parsed = Parsed::Unreadable;
                value.alternatives.extend(others);
            }
        }
    }
}

/// A row is a name followed by amounts. Period columns are told apart by the
/// right edges of the amounts, which are right aligned on statements, so a row
/// with an empty cell keeps its other amounts in place.
///
/// Every page of the document is read as one statement. The heading of a column
/// is the text above the first row of amounts that sits over that column.
pub fn read_statement(document: &Document) -> Statement {
    let mut unit = None;
    let mut rows = Vec::new();
    let mut named = None;
    let mut above: Vec<&Piece> = Vec::new();
    // The last row of the statement that had a name and no amount.
    let mut wrapped: Vec<&Piece> = Vec::new();
    // The amounts of the last row that stood between the lines of its name.
    let mut split: Option<&Piece> = None;
    for row in document.rows() {
        named = named.or_else(|| title(&row.text()));
        unit = unit.or_else(|| unit_in(&row.text()));
        // Some statements write only "百万円", over each column.
        if rows.is_empty() {
            unit = unit.or_else(|| row.pieces.iter().find_map(|p| bare_unit(&p.text)));
        }
        let pieces: Vec<&Piece> = row
            .pieces
            .iter()
            .filter(|p| !is_note_mark(&p.text))
            .collect();
        let amounts = pieces
            .iter()
            .rev()
            .take_while(|p| parse_amount(after_note_mark(&p.text)) != Parsed::Unreadable)
            .count();
        let (name, values) = pieces.split_at(pieces.len() - amounts);
        let (mut name, values) = (name.to_vec(), values.to_vec());
        // The rest of such a name follows its amounts.
        if let Some(amount) = split.take() {
            let near = |p: &&Piece| {
                p.page == amount.page && p.rect.top - amount.rect.bottom < amount.rect.height()
            };
            if values.is_empty() && name.first().is_some_and(near) {
                if let Some((last, _)) = rows.last_mut() {
                    let last: &mut Vec<&Piece> = last;
                    last.append(&mut name);
                    wrapped.clear();
                    continue;
                }
            }
        }
        // The amounts of a name on two lines stand between the lines.
        if name.is_empty() && !values.is_empty() && !rows.is_empty() {
            let near = |p: &&Piece| {
                p.page == values[0].page
                    && values[0].rect.top - p.rect.bottom < values[0].rect.height()
            };
            if wrapped.first().is_some_and(near) {
                name = std::mem::take(&mut wrapped);
                split = values.first().copied();
            }
        }
        if !name.is_empty() && !values.is_empty() {
            rows.push((name, values));
            wrapped.clear();
        } else if rows.is_empty() {
            above.extend(pieces);
        } else {
            wrapped = name;
        }
    }

    // Right edges that are close belong to one column.
    let mut edges: Vec<(f64, f64)> = rows
        .iter()
        .flat_map(|(_, values)| values.iter())
        .map(|p| (p.rect.right, p.rect.height()))
        .collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f64, f64)> = Vec::new();
    for (right, height) in edges {
        match columns.last_mut() {
            Some(c) if right - c.1 <= 2.0 * height => c.1 = right,
            _ => columns.push((right, right)),
        }
    }
    // A column of note numbers stands left of the amounts.
    let holds = |c: &(f64, f64), p: &Piece| c.0 <= p.rect.right && p.rect.right <= c.1;
    let is_note_number = |p: &&Piece| {
        // "24", or a list such as "４，21".
        let s: String = p.text.trim().chars().map(narrow).collect();
        s.split([',', '、']).all(|n| {
            let n = n.trim();
            (1..=2).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
        })
    };
    while columns.len() > 1
        && rows
            .iter()
            .flat_map(|(_, values)| values.iter())
            .filter(|p| holds(&columns[0], p))
            .all(is_note_number)
    {
        let notes = columns.remove(0);
        for (_, values) in &mut rows {
            values.retain(|p| !holds(&notes, p));
        }
    }
    rows.retain(|(_, values)| !values.is_empty());
    let column = |p: &Piece| {
        columns
            .iter()
            .position(|c| p.rect.right <= c.1)
            .unwrap_or(0)
    };

    // Middle and width of the amounts of each column.
    let mut spans = vec![(f64::MAX, f64::MIN); columns.len()];
    for piece in rows.iter().flat_map(|(_, values)| values.iter()) {
        let span = &mut spans[column(piece)];
        *span = (span.0.min(piece.rect.left), span.1.max(piece.rect.right));
    }
    let headings: Vec<Column> = spans
        .iter()
        .enumerate()
        .map(|(c, _)| {
            // The lines above the column, the nearest one first.
            // Amounts are right aligned and headings centered, so a column
            // reaches left to the one before it, not only over its amounts.
            let (left, right) = spans[c];
            let from = match c {
                0 => left - 2.0 * (right - left),
                _ => spans[c - 1].1,
            };
            let over = |p: &&&Piece| {
                let middle = p.rect.center_x();
                let nearest = spans
                    .iter()
                    .map(|s| ((s.0 + s.1) / 2.0 - middle).abs())
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let overlaps = p.rect.left < right && left < p.rect.right;
                (overlaps && nearest.is_some_and(|n| n.0 == c))
                    || (from < middle && middle <= right)
            };
            let lines = || above.iter().rev().filter(over).map(|p| p.text.trim());
            // The columns of changes in equity are named over several lines.
            let heading = if named.is_some_and(|n| n.0 == Kind::ChangesInEquity) {
                let mut parts: Vec<&str> = lines()
                    .take_while(|h| unit_in(h).is_none() && bare_unit(h).is_none())
                    .take(3)
                    .collect();
                parts.reverse();
                (!parts.is_empty()).then(|| parts.concat())
            } else {
                lines()
                    .next()
                    .filter(|h| unit_in(h).is_none())
                    .map(str::to_owned)
            };
            Column {
                heading,
                // "前連結会計年度" often stands over a line with the date.
                period: lines().find_map(period),
            }
        })
        .collect();

    let ifrs = rows.iter().any(|(name, _)| {
        let label: String = name.iter().map(|p| p.text.trim()).collect();
        is_ifrs_name(&label)
    });
    let mut profit = false;
    let mut items: Vec<Item> = rows
        .into_iter()
        .map(|(name, pieces)| {
            let label: String = name.iter().map(|p| p.text.trim()).collect();
            let mut values = vec![None; columns.len()];
            for piece in pieces {
                let text = after_note_mark(&piece.text);
                let mut value = Value::from_piece(piece, text, ValueType::Amount);
                value.raw.clone_from(&piece.text);
                if two_numbers(text) {
                    value.parsed = Parsed::Unreadable;
                }
                values[column(piece)] = Some(value);
            }
            let mut found = if ifrs {
                ifrs_concept(&label)
            } else {
                concept(&label)
            };
            // IFRS repeats 当期利益 over its split between the owners.
            if found == Some("ProfitLossIFRS") && std::mem::replace(&mut profit, true) {
                found = None;
            }
            Item {
                concept: found,
                left: name[0].rect.left,
                label,
                values,
            }
        })
        .collect();
    doubt_wide_amounts(&mut items);
    Statement {
        kind: named.map(|n| n.0),
        consolidated: named.map(|n| n.1),
        ifrs,
        unit,
        columns: headings,
        items,
    }
}

#[cfg(test)]
mod tests {
    use mojifolia_forms::{Document, Piece, Rect, Status};

    use super::{read_statement, Kind, Period};
    use crate::financial::check;

    fn piece(left: f64, right: f64, row: f64, text: &str) -> Piece {
        let top = row * 40.0;
        Piece::new(1, Rect::new(left, top, right, top + 24.0), text)
    }

    #[test]
    fn columns_by_right_edge() {
        let document = Document::from_pieces(vec![
            piece(700.0, 950.0, 0.0, "（単位：百万円）"),
            piece(60.0, 160.0, 1.0, "資産合計"),
            piece(650.0, 740.0, 1.0, "30,000"),
            piece(860.0, 950.0, 1.0, "35, 000"),
            piece(60.0, 160.0, 2.0, "負債合計"),
            piece(860.0, 951.0, 2.0, "14,000"),
            piece(60.0, 160.0, 3.0, "純資産合計"),
            piece(650.0, 741.0, 3.0, "18,000"),
            piece(860.0, 949.0, 3.0, "21,000"),
        ]);
        let statement = read_statement(&document);
        assert_eq!(statement.unit, Some(1_000_000));
        assert!(statement.items[1].values[0].is_none());
        let checks = check(&statement.items, statement.unit);
        let status: Vec<Status> = checks.iter().map(|c| c.status).collect();
        // The rule with a missing amount is not a failure.
        assert_eq!(status, [Status::Unknown, Status::Passed]);
    }

    #[test]
    fn note_marks_and_two_line_headings() {
        let document = Document::from_pieces(vec![
            piece(500.0, 630.0, 0.0, "前連結会計年度"),
            piece(830.0, 970.0, 0.0, "当連結会計年度"),
            piece(620.0, 760.0, 1.0, "(2025年3月31日)"),
            piece(830.0, 970.0, 1.0, "(2026年3月31日)"),
            piece(60.0, 160.0, 2.0, "売上高"),
            piece(560.0, 590.0, 2.0, "*1"),
            piece(650.0, 740.0, 2.0, "1,201,762"),
            piece(800.0, 830.0, 2.0, "※2,※4"),
            piece(860.0, 950.0, 2.0, "1,307,560"),
            piece(60.0, 160.0, 3.0, "売上原価"),
            piece(620.0, 740.0, 3.0, "※ 1 3, 779, 982"),
            piece(860.0, 950.0, 3.0, "2 1,542,335"),
        ]);
        let statement = read_statement(&document);
        let periods: Vec<_> = statement.columns.iter().map(|c| c.period).collect();
        assert_eq!(periods, [Some(Period::Previous), Some(Period::Current)]);
        let labels: Vec<_> = statement.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["売上高", "売上原価"]);
        let cost = &statement.items[1].values;
        assert_eq!(cost[0].as_ref().unwrap().amount(), Some(3_779_982));
        assert_eq!(cost[0].as_ref().unwrap().raw, "※ 1 3, 779, 982");
        assert_eq!(cost[1].as_ref().unwrap().amount(), None);
    }

    #[test]
    fn note_mark_without_number() {
        use super::after_note_mark;
        assert_eq!(after_note_mark("※  19,939"), "19,939");
        assert_eq!(after_note_mark("※ 1 3,779"), "3,779");
        assert_eq!(after_note_mark("※1,2 1,259"), "1,259");
        assert_eq!(after_note_mark("※1,259"), "※1,259");
        // Could be note 19 or the amount.
        assert_eq!(after_note_mark("※19,939"), "※19,939");
        assert_eq!(after_note_mark("※ 19"), "※ 19");
        assert!(!super::is_note_mark("※6  7"));
        assert!(super::is_note_mark("※1,2"));
    }

    #[test]
    fn a_box_too_wide_for_its_amount() {
        // Ten pixels for a digit, five for a comma.
        let mut pieces = Vec::new();
        for (row, text) in ["1,000", "22,000", "333,000", "4,444,000"]
            .iter()
            .cycle()
            .take(12)
            .enumerate()
        {
            let digits = text.chars().filter(char::is_ascii_digit).count();
            let width = 10.0 * digits as f64 + 5.0 * (text.len() - digits) as f64;
            pieces.push(piece(60.0, 160.0, row as f64, "科目"));
            pieces.push(piece(900.0 - width, 900.0, row as f64, text));
        }
        pieces.push(piece(60.0, 160.0, 12.0, "売上原価"));
        pieces.push(piece(775.0, 900.0, 12.0, "25,677,926"));
        let statement = read_statement(&Document::from_pieces(pieces));
        let value = statement.items[12].values[0].as_ref().unwrap();
        assert_eq!(value.amount(), None);
        assert_eq!(value.raw, "25,677,926");
        assert!(value.alternatives.contains(&"5,677,926".to_owned()));
        assert_eq!(
            statement.items[2].values[0].as_ref().unwrap().amount(),
            Some(333_000)
        );
    }

    #[test]
    fn note_column_and_wrapped_name() {
        let document = Document::from_pieces(vec![
            piece(60.0, 160.0, 0.0, "売上高"),
            piece(450.0, 480.0, 0.0, "27"),
            piece(860.0, 950.0, 0.0, "928,828"),
            piece(60.0, 300.0, 1.0, "合併に伴う現金の"),
            piece(900.0, 950.0, 1.5, "467"),
            piece(60.0, 160.0, 2.0, "増加額"),
        ]);
        let statement = read_statement(&document);
        assert_eq!(statement.columns.len(), 1);
        let labels: Vec<_> = statement.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["売上高", "合併に伴う現金の増加額"]);
    }

    #[test]
    fn title_and_period_headings() {
        let document = Document::from_pieces(vec![
            piece(400.0, 600.0, 0.0, "連結貸借対照表"),
            piece(620.0, 760.0, 1.0, "前連結会計年度"),
            piece(830.0, 970.0, 1.0, "当連結会計年度"),
            piece(60.0, 160.0, 2.0, "資産合計"),
            piece(650.0, 740.0, 2.0, "30,000"),
            piece(860.0, 950.0, 2.0, "35,000"),
        ]);
        let statement = read_statement(&document);
        assert_eq!(statement.kind, Some(Kind::BalanceSheet));
        assert_eq!(statement.consolidated, Some(true));
        let periods: Vec<_> = statement.columns.iter().map(|c| c.period).collect();
        assert_eq!(periods, [Some(Period::Previous), Some(Period::Current)]);
    }
}

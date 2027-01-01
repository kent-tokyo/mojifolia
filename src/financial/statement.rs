//! Rows of account names and amounts from positioned text.

use mojifolia_forms::{parse_amount, unit_in, Document, Parsed, Piece, Value, ValueType};
use serde::Serialize;

use super::{concept, Item};

/// Which statement the title names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    BalanceSheet,
    IncomeStatement,
    CashFlows,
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
    /// Multiplier of the first unit note, such as 1000 for 千円.
    pub unit: Option<i64>,
    pub columns: Vec<Column>,
    pub items: Vec<Item>,
}

/// The kind named by a title line, and whether it says 連結.
fn title(text: &str) -> Option<(Kind, bool)> {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    // A sentence that mentions a statement is not its title.
    if s.chars().count() > 30 {
        return None;
    }
    let kind = [
        ("貸借対照表", Kind::BalanceSheet),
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

/// A reference to a note, such as "※1" or "*2,*4", that stands on its own.
fn is_note_mark(text: &str) -> bool {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let mut digits = 0;
    s.starts_with(['※', '*', '＊'])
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
    loop {
        rest = rest.trim_start();
        let digits = rest.find(|c: char| !c.is_numeric()).unwrap_or(rest.len());
        if digits == 0 || rest[..digits].chars().count() > 2 {
            return text;
        }
        let after = &rest[digits..];
        let next = after.trim_start();
        match next.strip_prefix([',', '，', '、']) {
            // Another mark follows the separator.
            Some(more) if more.trim_start().starts_with(['※', '*', '＊']) => {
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
    for row in document.rows() {
        named = named.or_else(|| title(&row.text()));
        unit = unit.or_else(|| unit_in(&row.text()));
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
        // The amounts of a name on two lines stand between the lines.
        if name.is_empty() && !values.is_empty() && !rows.is_empty() {
            let near = |p: &&Piece| {
                p.page == values[0].page
                    && values[0].rect.top - p.rect.bottom < values[0].rect.height()
            };
            if wrapped.first().is_some_and(near) {
                name = std::mem::take(&mut wrapped);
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
        let s = p.text.trim();
        s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit())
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
            Column {
                heading: lines()
                    .next()
                    .filter(|h| unit_in(h).is_none())
                    .map(str::to_owned),
                // "前連結会計年度" often stands over a line with the date.
                period: lines().find_map(period),
            }
        })
        .collect();

    let items = rows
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
            Item {
                concept: concept(&label),
                left: name[0].rect.left,
                label,
                values,
            }
        })
        .collect();
    Statement {
        kind: named.map(|n| n.0),
        consolidated: named.map(|n| n.1),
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
        assert_eq!(labels, ["売上高", "合併に伴う現金の"]);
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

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
    for row in document.rows() {
        named = named.or_else(|| title(&row.text()));
        unit = unit.or_else(|| unit_in(&row.text()));
        let amounts = row
            .pieces
            .iter()
            .rev()
            .take_while(|p| parse_amount(&p.text) != Parsed::Unreadable)
            .count();
        let (name, values) = row.pieces.split_at(row.pieces.len() - amounts);
        if !name.is_empty() && !values.is_empty() {
            rows.push((name, values));
        } else if rows.is_empty() {
            above.extend(&row.pieces);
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
            // The nearest heading line wins over titles further up.
            let heading = above
                .iter()
                .rev()
                .find(|p| {
                    let middle = p.rect.center_x();
                    let nearest = spans
                        .iter()
                        .map(|s| ((s.0 + s.1) / 2.0 - middle).abs())
                        .enumerate()
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    let (left, right) = spans[c];
                    nearest.is_some_and(|n| n.0 == c) && p.rect.left < right && left < p.rect.right
                })
                .map(|p| p.text.trim().to_owned())
                .filter(|h| unit_in(h).is_none());
            Column {
                period: heading.as_deref().and_then(period),
                heading,
            }
        })
        .collect();

    let items = rows
        .into_iter()
        .map(|(name, pieces)| {
            let label: String = name.iter().map(|p| p.text.trim()).collect();
            let mut values = vec![None; columns.len()];
            for piece in pieces {
                values[column(piece)] =
                    Some(Value::from_piece(piece, &piece.text, ValueType::Amount));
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

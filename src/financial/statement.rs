//! Rows of account names and amounts from positioned text.

use mojifolia_forms::{parse_amount, unit_in, Document, Parsed, Piece, Value, ValueType};
use serde::Serialize;

use super::{concept, Item};

/// The rows of a statement that have amounts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Statement {
    /// Multiplier of the first unit note, such as 1000 for 千円.
    pub unit: Option<i64>,
    pub items: Vec<Item>,
}

/// A row is a name followed by amounts. Period columns are told apart by the
/// right edges of the amounts, which are right aligned on statements, so a row
/// with an empty cell keeps its other amounts in place.
///
/// Every page of the document is read as one statement, and columns are not
/// matched to their headings.
pub fn read_statement(document: &Document) -> Statement {
    let mut unit = None;
    let mut rows = Vec::new();
    for row in document.rows() {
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
    Statement { unit, items }
}

#[cfg(test)]
mod tests {
    use mojifolia_forms::{Document, Piece, Rect, Status};

    use super::read_statement;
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
}

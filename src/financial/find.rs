//! Where the statements of a longer document are.

use mojifolia_forms::{unit_in, Document, Row};

use super::accounts::ifrs_concept;
use super::statement::{title, Kind};
use super::{concept, read_statement};

/// What a line says about the statements around it.
enum Heading {
    Statement(Kind),
    /// Another part of a report, such as `【注記事項】`.
    Other,
}

fn heading(row: &Row) -> Option<Heading> {
    let text: String = row.text().split_whitespace().collect();
    if let Some((kind, _)) = title(&text) {
        // "貸借対照表計上額" or "貸借対照表関係" is about a statement.
        let after = ["対照表", "計算書", "試算表"]
            .iter()
            .filter_map(|end| Some(text.find(end)? + end.len()))
            .min()
            .map_or("", |end| &text[end..]);
        let after = after.trim_start_matches('】');
        let named = after.is_empty()
            || ["及び", "(", "（", "令和", "平成", "20"]
                .iter()
                .any(|s| after.starts_with(s));
        if named {
            return Some(Heading::Statement(kind));
        }
    }
    (text.contains('【') && text.ends_with('】')).then_some(Heading::Other)
}

fn document<'a>(rows: impl IntoIterator<Item = &'a Row>) -> Document {
    let pieces = rows.into_iter().flat_map(|r| r.pieces.iter().cloned());
    Document::from_pieces(pieces.collect())
}

/// Rows with an account name that is known.
fn known(document: &Document) -> usize {
    let items = read_statement(document).items;
    let known = |label: &str| {
        concept(label).is_some() || ifrs_concept(label).is_some() || label.contains("残高")
    };
    items.iter().filter(|i| known(&i.label)).count()
}

/// The changes in equity of each year and each part of the table have columns
/// of their own. A part ends with 当期末残高, and at the end of a page.
fn equity_parts(rows: Vec<&Row>) -> Vec<Vec<&Row>> {
    // The title and the unit hold for every part.
    let head: Vec<&Row> = [
        rows.iter().find(|r| title(&r.text()).is_some()),
        rows.iter().find(|r| unit_in(&r.text()).is_some()),
    ]
    .into_iter()
    .flatten()
    .copied()
    .collect();
    let mut parts: Vec<Vec<&Row>> = vec![Vec::new()];
    let mut page = None;
    for row in rows {
        let text: String = row.text().split_whitespace().collect();
        if page.replace(row.page).is_some_and(|p| p != row.page) {
            parts.push(Vec::new());
        }
        let end = text.contains("末残高");
        if let Some(part) = parts.last_mut() {
            part.push(row);
        }
        if end {
            parts.push(Vec::new());
        }
    }
    for part in parts.iter_mut().filter(|p| !p.is_empty()) {
        for row in head.iter().rev() {
            if !part.iter().any(|r| std::ptr::eq(*r, *row)) {
                part.insert(0, row);
            }
        }
    }
    parts
}

/// The statements of a document, each for [`read_statement`], in their order.
///
/// A statement begins at its title and goes on over the next pages as long as
/// they hold known accounts. Without any title the result is empty; the whole
/// document may still be one statement.
pub fn find_statements(report: &Document) -> Vec<Document> {
    let mut found: Vec<(Kind, Vec<&Row>)> = Vec::new();
    let mut open = false;
    for page in report.rows().chunk_by(|a, b| a.page == b.page) {
        // The rows above the first heading belong to the page before, or are
        // the name of the company and the unit above the title.
        let first = page.iter().position(|r| heading(r).is_some());
        let (above, rest) = page.split_at(first.unwrap_or(page.len()));
        let mut lead: &[Row] = &[];
        if open && known(&document(above)) >= 1 {
            if let Some((_, rows)) = found.last_mut() {
                rows.extend(above);
            }
        } else {
            open = false;
            lead = above;
        }
        for row in rest {
            match heading(row) {
                Some(Heading::Statement(kind)) => {
                    let amounts = !read_statement(&document(lead)).items.is_empty();
                    found.push((
                        kind,
                        if amounts {
                            Vec::new()
                        } else {
                            lead.iter().collect()
                        },
                    ));
                    open = true;
                }
                Some(Heading::Other) => open = false,
                None => {}
            }
            lead = &[];
            if open {
                if let Some((_, rows)) = found.last_mut() {
                    rows.push(row);
                }
            }
        }
    }
    found
        .into_iter()
        .flat_map(|(kind, rows)| match kind {
            Kind::ChangesInEquity => equity_parts(rows)
                .into_iter()
                .map(|part| (kind, part))
                .collect(),
            _ => vec![(kind, rows)],
        })
        .map(|(kind, rows)| (kind, document(rows)))
        // A table in the notes can carry the same title.
        .filter(|(kind, rows)| match kind {
            Kind::TrialBalance => read_statement(rows).items.len() >= 2,
            Kind::ChangesInEquity => {
                let read = read_statement(rows);
                read.items.iter().any(|i| i.label.contains("残高")) && read.columns.len() >= 2
            }
            // Two periods, sometimes with notes or shares beside them.
            _ => known(rows) >= 2 && read_statement(rows).columns.len() <= 4,
        })
        .map(|(_, rows)| rows)
        .collect()
}

#[cfg(test)]
mod tests {
    use mojifolia_forms::{Document, Piece, Rect};

    use super::{find_statements, read_statement, Kind};

    #[test]
    fn statements_of_a_report() {
        let mut pieces = Vec::new();
        let mut page = |number: u32, rows: &[(&str, &str)]| {
            for (row, (name, amount)) in rows.iter().enumerate() {
                let top = 40.0 * row as f64;
                let mut add = |left, right, text: &str| {
                    let rect = Rect::new(left, top, right, top + 24.0);
                    pieces.push(Piece::new(number, rect, text));
                };
                add(60.0, 260.0, name);
                if !amount.is_empty() {
                    add(800.0, 900.0, amount);
                }
            }
        };
        page(1, &[("目次", ""), ("連結貸借対照表", "3")]);
        page(
            2,
            &[
                ("（単位：千円）", ""),
                ("①【連結貸借対照表】", ""),
                ("流動資産合計", "10"),
                ("資産合計", "30"),
            ],
        );
        page(
            3,
            &[
                ("負債合計", "10"),
                ("純資産合計", "20"),
                ("②【連結損益計算書】", ""),
                ("売上高", "9"),
                ("売上総利益", "5"),
            ],
        );
        page(
            4,
            &[("【注記事項】", ""), ("売上高", "9"), ("営業利益", "5")],
        );
        page(
            5,
            &[("貸借対照表計上額", ""), ("売上高", "9"), ("資産合計", "5")],
        );
        let found = find_statements(&Document::from_pieces(pieces));
        let read: Vec<_> = found.iter().map(read_statement).collect();
        let kinds: Vec<_> = read.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [Some(Kind::BalanceSheet), Some(Kind::IncomeStatement)]
        );
        assert_eq!(read[0].unit, Some(1000));
        assert_eq!(read[0].items.len(), 4);
        assert_eq!(read[1].items.len(), 2);
    }
}

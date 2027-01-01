//! Find the fields and tables of a template in a document.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    check_equals, unit_in, Check, Document, Field, Normalized, Parsed, Piece, Position, Rect, Row,
    TableSpec, Template, Term, Value, ValueType,
};

/// Values by column id. Missing cells are absent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TableRow {
    pub cells: BTreeMap<String, Value>,
    pub page: u32,
    /// Left edge of the row, which keeps the indentation of account names.
    pub left: f64,
    pub top: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Table {
    pub id: String,
    /// Multiplier of a unit note above the table, such as 1000 for 千円.
    pub unit: Option<i64>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Extraction {
    pub fields: BTreeMap<String, Value>,
    pub tables: Vec<Table>,
    /// Required fields that were not found.
    pub missing: Vec<String>,
    pub checks: Vec<Check>,
}

impl Extraction {
    pub fn amount(&self, field: &str) -> Option<i64> {
        self.fields.get(field).and_then(Value::amount)
    }
}

impl Template {
    pub fn extract(&self, document: &Document) -> Extraction {
        let mut out = Extraction::default();
        for field in &self.fields {
            match find_field(field, document) {
                Some(value) => {
                    out.fields.insert(field.id.clone(), value);
                }
                None if field.required => out.missing.push(field.id.clone()),
                None => {}
            }
        }
        out.tables = self
            .tables
            .iter()
            .filter_map(|t| find_table(t, document))
            .collect();
        out.checks = self
            .checks
            .iter()
            .map(|c| {
                let term = |id: &String| Term::new(id, out.fields.get(id));
                let parts: Vec<Term> = c.sum.iter().map(term).collect();
                check_equals(&c.id, term(&c.equals), &parts, c.tolerance)
            })
            .collect();
        out
    }
}

/// The text after a label, without the separators and notes that follow it.
fn after_label(text: &str, normalized: &Normalized, end: usize) -> String {
    let rest = &text[normalized.original_end(end)..];
    let mut rest = rest.trim_start_matches(|c: char| c.is_whitespace() || ":：】]".contains(c));
    // "(税込)" or "（税抜）" belongs to the label.
    for (open, close) in [('(', ')'), ('（', '）')] {
        if let Some(inner) = rest.strip_prefix(open) {
            if let Some((note, after)) = inner.split_once(close) {
                if note.contains('税') {
                    rest = after.trim_start_matches([':', '：', ' ']);
                }
            }
        }
    }
    rest.trim_end().to_owned()
}

fn readable(value: Value) -> Option<Value> {
    let ok = match &value.parsed {
        Parsed::Unreadable => false,
        Parsed::Text(t) => !t.is_empty(),
        _ => true,
    };
    ok.then_some(value)
}

fn find_field(field: &Field, document: &Document) -> Option<Value> {
    let rows = document.rows();
    field.labels.iter().find_map(|label| {
        let label = Normalized::new(label).text;
        rows.iter().enumerate().find_map(|(r, row)| {
            row.pieces.iter().enumerate().find_map(|(i, piece)| {
                let normalized = Normalized::new(&piece.text);
                let at = normalized.text.find(&label)?;
                if field.position != Position::Below {
                    let rest = after_label(&piece.text, &normalized, at + label.len());
                    let here = readable(Value::from_piece(piece, &rest, field.kind));
                    // A number written inside a sentence is not this field.
                    if here.is_some() {
                        return here;
                    }
                    // Free text after the label already belongs to something else.
                    if !rest.is_empty() && field.kind == ValueType::Text {
                        return None;
                    }
                    let right = row.pieces[i + 1..]
                        .iter()
                        .find_map(|p| readable(Value::from_piece(p, &p.text, field.kind)));
                    if right.is_some() {
                        return right;
                    }
                }
                if field.position == Position::Right {
                    return None;
                }
                below(rows, r, &piece.rect, field.kind)
            })
        })
    })
}

fn below(rows: &[Row], r: usize, label: &Rect, kind: ValueType) -> Option<Value> {
    rows[r + 1..]
        .iter()
        .take(2)
        .filter(|row| row.page == rows[r].page && row.top() - label.bottom < 2.0 * label.height())
        .flat_map(|row| &row.pieces)
        .filter(|p| p.rect.overlaps_x(label))
        .find_map(|p| readable(Value::from_piece(p, &p.text, kind)))
}

/// The pieces of a heading row that name columns, as `(column, rect)`, left to
/// right.
fn headings(spec: &TableSpec, row: &Row) -> Vec<(usize, Rect)> {
    let mut found: Vec<(usize, Rect)> = Vec::new();
    for piece in &row.pieces {
        let text = Normalized::new(&piece.text);
        // The longest label wins, so that "税率" is not taken for "率".
        let column = spec
            .columns
            .iter()
            .enumerate()
            .filter(|(c, _)| found.iter().all(|f| f.0 != *c))
            .flat_map(|(c, column)| column.labels.iter().map(move |l| (c, l)))
            .filter(|(_, label)| {
                let label = Normalized::new(label).text;
                // A heading cell says little more than its label.
                text.text.contains(&label) && text.text.chars().count() <= label.chars().count() + 6
            })
            .max_by_key(|(_, label)| label.chars().count());
        if let Some((c, _)) = column {
            found.push((c, piece.rect));
        }
    }
    found
}

/// The table being read.
struct Open {
    columns: Vec<(usize, Rect)>,
    page: u32,
    /// Bottom of its last row.
    bottom: f64,
}

fn find_table(spec: &TableSpec, document: &Document) -> Option<Table> {
    let mut table = Table {
        id: spec.id.clone(),
        unit: None,
        rows: Vec::new(),
    };
    let mut unit = None;
    let mut open: Option<Open> = None;
    let mut started = false;
    for row in document.rows() {
        let text = row.text();
        unit = unit_in(&text).or(unit);
        let found = headings(spec, row);
        if found.len() >= spec.minimum_columns.min(spec.columns.len()).max(1) {
            if !started {
                (table.unit, started) = (unit, true);
            }
            let bottom = row.top() + row.height();
            open = Some(Open {
                columns: found,
                page: row.page,
                bottom,
            });
            continue;
        }
        let Some(Open {
            columns,
            page,
            bottom,
        }) = &mut open
        else {
            continue;
        };
        let start = Normalized::new(&text).text;
        let ends = spec
            .end
            .iter()
            .any(|e| start.starts_with(&Normalized::new(e).text));
        if ends || row.page != *page || row.top() - *bottom > 5.0 * row.height() {
            open = None;
            continue;
        }
        let cells = cells(spec, columns, row);
        if !cells.is_empty() {
            *bottom = row.top() + row.height();
            table.rows.push(TableRow {
                left: row.pieces.first().map_or(0.0, |p| p.rect.left),
                top: row.top(),
                page: row.page,
                cells,
            });
        }
    }
    started.then_some(table)
}

/// Put each piece under a heading. Columns are divided halfway between the
/// headings. Text is placed by its start, numbers by their middle.
fn cells(spec: &TableSpec, columns: &[(usize, Rect)], row: &Row) -> BTreeMap<String, Value> {
    let borders: Vec<f64> = columns
        .windows(2)
        .map(|w| (w[0].1.right + w[1].1.left) / 2.0)
        .collect();
    let mut texts: BTreeMap<usize, (Piece, String)> = BTreeMap::new();
    for piece in &row.pieces {
        let column_at = |x: f64| columns[borders.iter().take_while(|&&b| x >= b).count()].0;
        let mut column = column_at(piece.rect.center_x());
        if spec.columns[column].kind == ValueType::Text {
            column = column_at(piece.rect.left + 0.5 * piece.rect.height());
        }
        match texts.get_mut(&column) {
            Some((_, text)) => {
                text.push(' ');
                text.push_str(&piece.text);
            }
            None => {
                texts.insert(column, (piece.clone(), piece.text.clone()));
            }
        }
    }
    texts
        .into_iter()
        .map(|(c, (piece, text))| {
            let column = &spec.columns[c];
            (
                column.id.clone(),
                Value::from_piece(&piece, &text, column.kind),
            )
        })
        .collect()
}

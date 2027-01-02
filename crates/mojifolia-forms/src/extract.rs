//! Find the fields and tables of a template in a document.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::arithmetic::decimal_sum;
use crate::item_lines::item_lines;
use crate::rate::rate_lines;
use crate::{
    check_equals, find_code, narrow, unit_in, Check, Document, Field, Format, Normalized, Parsed,
    Piece, Position, Rect, Row, Status, TableSpec, Template, Term, Value, ValueType,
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
            let tables: &[TableSpec] = if field.outside_tables {
                &self.tables
            } else {
                &[]
            };
            match find_field(field, document, &self.format, tables) {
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
            .filter_map(|t| find_table(t, document, &self.format))
            .collect();
        for lines in &self.item_lines {
            out.tables.push(item_lines(lines, document));
        }
        out.checks = self
            .checks
            .iter()
            .map(|c| {
                let values: Vec<Option<&Value>> =
                    c.sum.iter().map(|id| out.fields.get(id)).collect();
                let decimals = values
                    .iter()
                    .chain([&out.fields.get(&c.equals)])
                    .flatten()
                    .any(|v| matches!(v.parsed, Parsed::Money { .. } | Parsed::Decimal { .. }));
                let term = |id: &String| Term::new(id, out.fields.get(id));
                let parts: Vec<Term> = c.sum.iter().map(term).collect();
                let mut check = check_equals(&c.id, term(&c.equals), &parts, c.tolerance);
                if decimals {
                    let total = out.fields.get(&c.equals);
                    if let Some((passed, difference)) = decimal_sum(total, &values, c.tolerance) {
                        check.status = if passed {
                            Status::Passed
                        } else {
                            Status::Failed
                        };
                        check.difference = difference;
                    }
                }
                check
            })
            .collect();
        out.checks.extend(self.more_checks(&out));
        out.checks.extend(self.code_checks(&out));
        for lines in &self.rate_lines {
            rate_lines(lines, document, &mut out);
        }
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
                if note.contains(['税', '%']) {
                    rest = after.trim_start_matches([':', '：', ' ']);
                }
            }
        }
    }
    without_rate(rest).trim_end().to_owned()
}

/// The text without a rate at its start, as in `MwSt. 19 % 2,80` or
/// `VAT @ 20% £20`.
fn without_rate(text: &str) -> &str {
    let rest = text.trim_start_matches(['@', ' ']);
    let number = rest.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
    match number.trim_start().strip_prefix('%') {
        Some(after) if number.len() < rest.len() => after.trim_start_matches([':', ' ']),
        _ => text,
    }
}

fn readable(value: Value) -> Option<Value> {
    let ok = match &value.parsed {
        Parsed::Unreadable => false,
        Parsed::Text(t) => !t.is_empty(),
        _ => true,
    };
    ok.then_some(value)
}

/// Reads the value of a field from a piece of text, or nothing.
type Read<'a> = &'a dyn Fn(&Piece, &str) -> Option<Value>;

fn reader<'a>(field: &'a Field, format: &'a Format) -> impl Fn(&Piece, &str) -> Option<Value> + 'a {
    move |piece, raw| {
        if field.patterns.is_empty() {
            return readable(Value::from_piece_as(piece, raw, field.kind, format));
        }
        let (at, code) = field.patterns.iter().find_map(|p| find_code(raw, p))?;
        let mut value = Value::from_piece(piece, &raw[at], ValueType::Text);
        value.parsed = Parsed::Text(code);
        Some(value)
    }
}

/// Where the label of a field stands in a piece of text.
fn label_in(field: &Field, piece: &Piece, normalized: &Normalized, label: &str) -> Option<usize> {
    let at = find_label(&piece.text, normalized, label)?;
    if field.at_start && at > 0 {
        return None;
    }
    if field.except.iter().any(|w| normalized.contains(w)) {
        return None;
    }
    Some(at)
}

fn find_field(
    field: &Field,
    document: &Document,
    format: &Format,
    tables: &[TableSpec],
) -> Option<Value> {
    let rows = document.rows();
    // Labels spread over a box are stored or recognized a character at a time.
    let spread: Vec<Row>;
    let rows = if field.position == Position::Beside
        || field.at_start
        || field.value.is_some()
        || field.nth.is_some()
    {
        spread = rows
            .iter()
            .map(|r| Row {
                page: r.page,
                pieces: merge_spaced(r),
            })
            .collect();
        &spread[..]
    } else {
        rows
    };
    let read = reader(field, format);
    let found = field.labels.iter().find_map(|label| {
        let label = Normalized::new(label).text;
        let mut places = rows.iter().enumerate().flat_map(|(r, row)| {
            let label = &label;
            let heading = tables
                .iter()
                .any(|t| headings(t, row).len() >= t.minimum_columns.min(t.columns.len()).max(1));
            let pieces = if heading { &[][..] } else { &row.pieces[..] };
            pieces.iter().enumerate().filter_map(move |(i, piece)| {
                let normalized = Normalized::new(&piece.text);
                let at = label_in(field, piece, &normalized, label)?;
                Some((r, i, normalized, at + label.len()))
            })
        });
        let value = |(r, i, normalized, end): (usize, usize, Normalized, usize)| {
            value_at(field, rows, r, i, &normalized, end, &label, &read)
        };
        match field.nth {
            Some(wanted) => {
                let mut all: Vec<_> = places.collect();
                if all.len() != wanted.of || wanted.nth == 0 || wanted.nth > all.len() {
                    return None;
                }
                value(all.swap_remove(wanted.nth - 1))
            }
            None => places.find_map(value),
        }
    });
    found.or_else(|| {
        // Free text cannot be told apart without a label or a pattern.
        let anywhere =
            field.anywhere && (!field.patterns.is_empty() || field.kind != ValueType::Text);
        anywhere
            .then(|| document.pieces().find_map(|p| read(p, &p.text)))
            .flatten()
    })
}

/// The value that belongs to the label ending at `end` of a piece.
#[allow(clippy::too_many_arguments)]
fn value_at(
    field: &Field,
    rows: &[Row],
    r: usize,
    i: usize,
    normalized: &Normalized,
    end: usize,
    label: &str,
    read: Read,
) -> Option<Value> {
    let row = &rows[r];
    let piece = &row.pieces[i];
    if field.position == Position::Left {
        return left_of(rows, piece, read);
    }
    let rest = after_label(&piece.text, normalized, end);
    if field.position == Position::Beside {
        // A label of a printed form starts its box, not a sentence.
        let at = end - label.len();
        if at > 0
            || ["符号", "証明書", "住所と"]
                .iter()
                .any(|w| rest.starts_with(w))
        {
            return None;
        }
        return beside(field, rows, piece, &rest, read);
    }
    if field.lines > 1 {
        return block(field, rows, r, piece, &rest);
    }
    // The same label again starts the values of someone else.
    let next = row.pieces[i + 1..]
        .iter()
        .position(|p| field.nth.is_some() && Normalized::new(&p.text).text.starts_with(label))
        .map_or(row.pieces.len(), |n| i + 1 + n);
    if field.position != Position::Below {
        let mut skip = field.value.unwrap_or(1).saturating_sub(1);
        let here = read(piece, &rest);
        // A number written inside a sentence is not this field.
        if here.is_some() {
            if skip == 0 {
                return here;
            }
            skip -= 1;
        }
        // Free text after the label already belongs to something else.
        if !rest.is_empty() && field.kind == ValueType::Text && field.patterns.is_empty() {
            return None;
        }
        let right = row.pieces[i + 1..next]
            .iter()
            .filter_map(|p| read(p, &p.text))
            .nth(skip);
        if right.is_some() {
            return right;
        }
    }
    if field.position == Position::Right {
        return None;
    }
    below(rows, r, &piece.rect, read)
}

/// Where a label stands. A label in Latin letters must not be part of a longer
/// word: "date" is not found in "Update".
fn find_label(text: &str, normalized: &Normalized, label: &str) -> Option<usize> {
    let letter = |c: Option<char>| c.is_some_and(|c| narrow(c).is_ascii_alphabetic());
    let first = label.chars().next();
    let last = label.chars().last();
    normalized.text.match_indices(label).find_map(|(at, _)| {
        let start = normalized.original_start(at)?;
        let end = normalized.original_end(at + label.len());
        let inside = (letter(first) && letter(text[..start].chars().last()))
            || (letter(last) && letter(text[end..].chars().next()));
        (!inside).then_some(at)
    })
}

/// The nearest value to the left of a label, level with it.
fn left_of(rows: &[Row], label: &Piece, read: Read) -> Option<Value> {
    let height = label.rect.height();
    rows.iter()
        .flat_map(|row| &row.pieces)
        .filter(|p| {
            p.page == label.page
                && p.rect.right <= label.rect.left + 0.5 * height
                && label.rect.left - p.rect.right <= 16.0 * height
                && (p.rect.center_y() - label.rect.center_y()).abs() <= height
        })
        .filter_map(|p| {
            // Some Japanese fonts store the yen sign as a backslash.
            let text = match p.text.trim().strip_prefix('\\') {
                Some(rest) => format!("¥{rest}"),
                None => p.text.clone(),
            };
            Some((p.rect.right, read(p, &text)?))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, value)| value)
}

/// The value to the right of a label, its middle near that of the label.
fn beside(field: &Field, rows: &[Row], label: &Piece, rest: &str, read: Read) -> Option<Value> {
    if let Some(value) = read(label, rest) {
        return Some(value);
    }
    let height = label.rect.height();
    let middle = label.rect.center_y();
    // Several lines are centered on the label; one line is level with it.
    let slack = if field.lines > 1 { 2.5 } else { 0.8 };
    let mut found: Vec<&Piece> = rows
        .iter()
        .flat_map(|row| &row.pieces)
        .filter(|p| {
            p.page == label.page
                && p.rect.left >= label.rect.right - 0.5 * height
                && p.rect.left <= label.rect.right + 16.0 * height
                && (p.rect.center_y() - middle).abs() <= slack * height.max(p.rect.height())
        })
        .collect();
    if field.lines == 1 {
        found.sort_by(|a, b| a.rect.left.total_cmp(&b.rect.left));
        return found.iter().find_map(|p| read(p, &p.text));
    }
    let off = |p: &Piece| (p.rect.center_y() - middle).abs();
    found.sort_by(|a, b| off(a).total_cmp(&off(b)));
    found.truncate(field.lines);
    found.sort_by(|a, b| a.rect.top.total_cmp(&b.rect.top));
    let texts: Vec<&str> = found.iter().map(|p| p.text.trim()).collect();
    joined(found.first()?, texts.join("\n"))
}

fn joined(source: &Piece, text: String) -> Option<Value> {
    let mut value = Value::from_piece(source, "", ValueType::Text);
    value.raw = text;
    value.parsed = Parsed::Text(value.raw.clone());
    // The other readings are of one row only.
    value.alternatives.clear();
    readable(value)
}

/// A value of several rows: what follows the label, then the rows under it
/// that start near the label, until a gap or a row ending in a colon.
fn block(field: &Field, rows: &[Row], r: usize, label: &Piece, rest: &str) -> Option<Value> {
    let mut lines = Vec::new();
    let mut source = None;
    if !rest.is_empty() {
        lines.push(rest.to_owned());
        source = Some(label);
    }
    let mut bottom = label.rect.bottom;
    let height = label.rect.height();
    for row in &rows[r + 1..] {
        if lines.len() >= field.lines
            || row.page != rows[r].page
            || row.top() - bottom > 1.5 * height
        {
            break;
        }
        let Some(piece) = row.pieces.iter().find(|p| {
            p.rect.left < label.rect.right && p.rect.left > label.rect.left - 2.0 * height
        }) else {
            continue;
        };
        if piece.text.trim_end().ends_with([':', '：']) {
            break;
        }
        bottom = piece.rect.bottom;
        lines.push(piece.text.trim().to_owned());
        source.get_or_insert(piece);
    }
    joined(source?, lines.join("\n"))
}

fn below(rows: &[Row], r: usize, label: &Rect, read: Read) -> Option<Value> {
    rows[r + 1..]
        .iter()
        .take(2)
        .filter(|row| row.page == rows[r].page && row.top() - label.bottom < 2.0 * label.height())
        .flat_map(|row| &row.pieces)
        .filter(|p| p.rect.overlaps_x(label))
        .find_map(|p| read(p, &p.text))
}

/// The pieces of a heading row that name columns, as `(column, rect)`, left to
/// right.
fn headings(spec: &TableSpec, row: &Row) -> Vec<(usize, Rect)> {
    let mut found: Vec<(usize, Rect)> = Vec::new();
    for piece in &merge_spaced(row) {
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

fn required_rows(spec: &TableSpec, require: &str, rows: Vec<TableRow>) -> Vec<TableRow> {
    let mut out: Vec<TableRow> = Vec::new();
    for row in rows {
        let has = row
            .cells
            .get(require)
            .is_some_and(|v| !matches!(v.parsed, Parsed::Unreadable | Parsed::Blank));
        if has {
            out.push(row);
            continue;
        }
        // Only text goes on to a second line.
        let text = row.cells.keys().all(|id| {
            spec.columns
                .iter()
                .any(|c| &c.id == id && c.kind == ValueType::Text)
        });
        let Some(above) = out.last_mut().filter(|a| text && a.page == row.page) else {
            continue;
        };
        for (id, more) in row.cells {
            if let Some(value) = above.cells.get_mut(&id) {
                value.raw.push(' ');
                value.raw.push_str(&more.raw);
                value.parsed = Parsed::Text(value.raw.clone());
                value.alternatives.clear();
            } else {
                above.cells.insert(id, more);
            }
        }
    }
    out
}

/// Join single characters side by side, as a justified heading such as
/// "数　量" is stored.
fn merge_spaced(row: &Row) -> Vec<Piece> {
    let single = |p: &Piece| {
        let t = p.text.trim();
        t.chars().count() == 1 && !t.is_ascii()
    };
    let mut out: Vec<Piece> = Vec::new();
    let mut open = false;
    for piece in &row.pieces {
        match out.last_mut() {
            Some(last)
                if open
                    && single(piece)
                    && piece.rect.left - last.rect.right < 12.0 * piece.rect.height() =>
            {
                last.text.push_str(piece.text.trim());
                last.rect.right = piece.rect.right;
                open = true;
            }
            _ => {
                open = single(piece);
                out.push(piece.clone());
            }
        }
    }
    out
}

/// The table being read.
struct Open {
    columns: Vec<(usize, Rect)>,
    page: u32,
    /// Bottom of its last row.
    bottom: f64,
}

fn find_table(spec: &TableSpec, document: &Document, format: &Format) -> Option<Table> {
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
        // Without a repeated heading, a later page is read row by row: its
        // letterhead has no figure in the column that must be there.
        let carried = spec.continue_with.as_ref().filter(|_| row.page > *page);
        let gap = row.page == *page && row.top() - *bottom > 5.0 * row.height();
        if ends || gap || (row.page != *page && carried.is_none()) {
            open = None;
            continue;
        }
        let cells = cells(spec, columns, row, format);
        let readable = |id: &String| {
            cells
                .get(id)
                .is_some_and(|v| !matches!(v.parsed, Parsed::Unreadable | Parsed::Blank))
        };
        if carried.is_some_and(|id| !readable(id)) {
            continue;
        }
        if !cells.is_empty() {
            *page = row.page;
            *bottom = row.top() + row.height();
            table.rows.push(TableRow {
                left: row.pieces.first().map_or(0.0, |p| p.rect.left),
                top: row.top(),
                page: row.page,
                cells,
            });
        }
    }
    if let Some(require) = &spec.require {
        table.rows = required_rows(spec, require, std::mem::take(&mut table.rows));
    }
    started.then_some(table)
}

/// Put each piece under a heading. Columns are divided halfway between the
/// headings. Text is placed by its start, numbers by their middle.
fn cells(
    spec: &TableSpec,
    columns: &[(usize, Rect)],
    row: &Row,
    format: &Format,
) -> BTreeMap<String, Value> {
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
                Value::from_piece_as(&piece, &text, column.kind, format),
            )
        })
        .collect()
}

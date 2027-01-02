//! Tables from ruling lines, or from the alignment of text boxes.
//!
//! Experimental and off by default. Cell text is the recognized text of the
//! lines inside the cell, never rewritten.

use serde::{Deserialize, Serialize};

use crate::Quad;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub id: String,
    pub quad: Quad,
    pub rows: usize,
    pub cols: usize,
    /// True when the grid comes from drawn rules, false when inferred from
    /// text alignment.
    pub ruled: bool,
    /// Every grid position is covered by exactly one cell, row by row.
    pub cells: Vec<Cell>,
    /// Lines inside the table that could not be put in a cell.
    pub unassigned: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    /// Starts at 0.
    pub row: usize,
    /// Starts at 0.
    pub col: usize,
    pub row_span: usize,
    pub col_span: usize,
    /// Source lines in reading order.
    pub line_ids: Vec<String>,
    /// Text of the source lines, joined with newlines.
    pub text: String,
}

impl Table {
    /// RFC 4180 CSV. A merged cell keeps its text at its top left position.
    ///
    /// Values are written as recognized. A spreadsheet may treat a value that
    /// starts with `=`, `+`, `-` or `@` as a formula.
    pub fn to_csv(&self) -> String {
        let mut grid = vec![vec![""; self.cols]; self.rows];
        for c in &self.cells {
            if let Some(slot) = grid.get_mut(c.row).and_then(|r| r.get_mut(c.col)) {
                *slot = &c.text;
            }
        }
        let field = |v: &str| {
            if v.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v.to_owned()
            }
        };
        grid.iter()
            .map(|row| row.iter().map(|v| field(v)).collect::<Vec<_>>().join(",") + "\r\n")
            .collect()
    }
}

/// A recognized line as table input.
pub(crate) struct Source<'a> {
    pub id: &'a str,
    pub quad: Quad,
    pub text: &'a str,
}

/// A drawn rule: position across, and extent along, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

/// Horizontal and vertical rules of an image.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub horizontal: Vec<Rule>,
    pub vertical: Vec<Rule>,
}

const MIN_RULE: usize = 40;
const MAX_THICKNESS: usize = 6;
/// Ends closer than this are treated as touching.
const SLACK: f64 = 6.0;
/// Rules running this far past the last crossing rule leave that side open.
const OPEN: f64 = 3.0 * SLACK;

/// Find long thin dark runs in a `width` x `height` mask of dark pixels.
pub fn find_rules(dark: &[bool], width: usize, height: usize) -> Rules {
    if dark.len() != width * height {
        return Rules::default();
    }
    Rules {
        horizontal: horizontal(dark, width, height),
        vertical: vertical(dark, width, height),
    }
}

/// The horizontal half of [`find_rules`], for a mask of the right length.
pub(crate) fn horizontal(dark: &[bool], width: usize, height: usize) -> Vec<Rule> {
    runs(height, width, |line, pos| dark[line * width + pos])
}

/// The vertical half of [`find_rules`], for a mask of the right length.
pub(crate) fn vertical(dark: &[bool], width: usize, height: usize) -> Vec<Rule> {
    // Reading down the columns misses the cache, so the mask is turned first,
    // in bands of rows that stay in it.
    const BAND: usize = 16;
    let mut turned = vec![false; dark.len()];
    for (top, band) in dark.chunks(width.max(1) * BAND).enumerate() {
        for x in 0..width {
            for (y, row) in band.chunks_exact(width).enumerate() {
                turned[x * height + top * BAND + y] = row[x];
            }
        }
    }
    runs(width, height, |line, pos| turned[line * height + pos])
}

/// Runs of at least `MIN_RULE` along `length`, merged across adjacent lines.
pub(crate) fn runs(lines: usize, length: usize, dark: impl Fn(usize, usize) -> bool) -> Vec<Rule> {
    // (first line, last line, from, to)
    let mut open: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut done = Vec::new();
    for line in 0..lines {
        // Only runs reaching the previous line can still grow.
        open.retain(|&r| {
            let growing = r.1 + 1 >= line;
            if !growing {
                done.push(r);
            }
            growing
        });
        let mut pos = 0;
        while pos < length {
            if !dark(line, pos) {
                pos += 1;
                continue;
            }
            let from = pos;
            while pos < length && dark(line, pos) {
                pos += 1;
            }
            if pos - from < MIN_RULE {
                continue;
            }
            match open.iter_mut().find(|r| from < r.3 && pos > r.2) {
                Some(r) => {
                    r.1 = line;
                    r.2 = r.2.min(from);
                    r.3 = r.3.max(pos);
                }
                None => open.push((line, line, from, pos)),
            }
        }
    }
    done.extend(open);
    done.sort_unstable();
    done.into_iter()
        // A thick block is a picture or a filled area, not a rule.
        .filter(|r| r.1 - r.0 < MAX_THICKNESS)
        .map(|r| Rule {
            at: (r.0 + r.1) as f64 / 2.0 + 0.5,
            from: r.2 as f64,
            to: r.3 as f64,
        })
        .collect()
}

fn touches(h: &Rule, v: &Rule) -> bool {
    (h.from - SLACK..=h.to + SLACK).contains(&v.at)
        && (v.from - SLACK..=v.to + SLACK).contains(&h.at)
}

/// Sorted positions with near duplicates removed.
fn positions(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    values.dedup_by(|next, kept| (*next - *kept).abs() <= SLACK);
    values
}

/// Tables drawn with rules: each group of crossing rules is one grid.
pub(crate) fn ruled(rules: &Rules, lines: &[Source]) -> Vec<Table> {
    let h = &rules.horizontal;
    let v = &rules.vertical;
    // Union-find over horizontal (0..n) and vertical (n..) rules.
    let mut root: Vec<usize> = (0..h.len() + v.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for (i, a) in h.iter().enumerate() {
        for (j, b) in v.iter().enumerate() {
            if touches(a, b) {
                let (x, y) = (find(&mut root, i), find(&mut root, h.len() + j));
                root[x] = y;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, (Vec<Rule>, Vec<Rule>)> = Default::default();
    for (i, rule) in h.iter().enumerate() {
        groups.entry(find(&mut root, i)).or_default().0.push(*rule);
    }
    for (j, rule) in v.iter().enumerate() {
        groups
            .entry(find(&mut root, h.len() + j))
            .or_default()
            .1
            .push(*rule);
    }
    let mut tables: Vec<Table> = groups
        .into_values()
        .filter_map(|(h, v)| grid(&h, &v, lines))
        .collect();
    tables.sort_by(|a, b| {
        let (a, b) = (a.quad.bounds(), b.quad.bounds());
        a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0))
    });
    tables
}

/// Add the missing edge of a table that has no rule on one side (no left and
/// right borders, or a body with no bottom line). Two rules have to run past
/// the outermost position, so one long underline does not widen a table.
fn close(positions: &mut Vec<f64>, across: &[Rule]) {
    let (Some(&first), Some(&last)) = (positions.first(), positions.last()) else {
        return;
    };
    let mut from: Vec<f64> = across.iter().map(|r| r.from).collect();
    let mut to: Vec<f64> = across.iter().map(|r| r.to).collect();
    from.sort_by(f64::total_cmp);
    to.sort_by(|a, b| b.total_cmp(a));
    if let Some(&edge) = from.get(1).filter(|&&e| e < first - OPEN) {
        positions.insert(0, edge);
    }
    if let Some(&edge) = to.get(1).filter(|&&e| e > last + OPEN) {
        positions.push(edge);
    }
}

fn grid(h: &[Rule], v: &[Rule], lines: &[Source]) -> Option<Table> {
    let mut ys = positions(h.iter().map(|r| r.at).collect());
    let mut xs = positions(v.iter().map(|r| r.at).collect());
    close(&mut xs, h);
    close(&mut ys, v);
    // A single box is a frame, not a table.
    if ys.len() < 2 || xs.len() < 2 || (ys.len() - 1) * (xs.len() - 1) < 2 {
        return None;
    }
    let (rows, cols) = (ys.len() - 1, xs.len() - 1);
    // Is there a rule at position `at` covering the middle of `from..to`?
    let drawn = |set: &[Rule], at: f64, from: f64, to: f64| {
        let middle = (from + to) / 2.0;
        set.iter()
            .any(|r| (r.at - at).abs() <= SLACK && r.from <= middle && middle <= r.to)
    };
    let mut taken = vec![false; rows * cols];
    let mut cells = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            if taken[row * cols + col] {
                continue;
            }
            let mut col_span = 1;
            while col + col_span < cols
                && !taken[row * cols + col + col_span]
                && !drawn(v, xs[col + col_span], ys[row], ys[row + 1])
            {
                col_span += 1;
            }
            let mut row_span = 1;
            while row + row_span < rows
                && (col..col + col_span).all(|c| {
                    !taken[(row + row_span) * cols + c]
                        && !drawn(h, ys[row + row_span], xs[c], xs[c + 1])
                })
            {
                row_span += 1;
            }
            for r in row..row + row_span {
                for c in col..col + col_span {
                    taken[r * cols + c] = true;
                }
            }
            cells.push(Cell {
                row,
                col,
                row_span,
                col_span,
                line_ids: Vec::new(),
                text: String::new(),
            });
        }
    }

    let (left, right, top, bottom) = (xs[0], xs[cols], ys[0], ys[rows]);
    // The lines put in each cell, in the order of `cells`.
    let mut held: Vec<Vec<&Source>> = vec![Vec::new(); cells.len()];
    let mut unassigned = Vec::new();
    for line in lines {
        let (l, t, r, b) = line.quad.bounds();
        let (x, y) = ((l + r) / 2.0, (t + b) / 2.0);
        if !(left..=right).contains(&x) || !(top..=bottom).contains(&y) {
            continue;
        }
        let cell = cells.iter().position(|c| {
            // The whole line has to fit, apart from the margin of the box.
            let slack = (b - t) / 2.0;
            x >= xs[c.col]
                && x < xs[c.col + c.col_span]
                && y >= ys[c.row]
                && y < ys[c.row + c.row_span]
                && l >= xs[c.col] - slack
                && r <= xs[c.col + c.col_span] + slack
        });
        match cell {
            Some(c) => held[c].push(line),
            None => unassigned.push(line.id.to_owned()),
        }
    }
    let (rows, cells) = split_rows(rows, cells, held);
    Some(Table {
        id: String::new(),
        quad: Quad::from_rect(left, top, right - left, bottom - top),
        rows,
        cols,
        ruled: true,
        cells,
        unassigned,
    })
}

fn middle(s: &Source) -> f64 {
    let (_, t, _, b) = s.quad.bounds();
    (t + b) / 2.0
}

/// Fill the cells with their lines. A table ruled between columns but not
/// between rows has one grid row that holds several records: split it where
/// the white space is shared by its columns. A new row starts only after a
/// clear gap at text in two or more columns, so wrapped lines stay with the
/// row above, and some
/// column has to have a digit in every row (a CAS number, an amount).
fn split_rows(rows: usize, cells: Vec<Cell>, held: Vec<Vec<&Source>>) -> (usize, Vec<Cell>) {
    let mut out: Vec<Cell> = Vec::new();
    let mut total = 0;
    for row in 0..rows {
        let starting: Vec<usize> = (0..cells.len()).filter(|&i| cells[i].row == row).collect();
        let merged = cells
            .iter()
            .any(|c| c.row_span > 1 && (c.row..c.row + c.row_span).contains(&row));
        let groups = if merged {
            Vec::new()
        } else {
            records(&starting, &held)
        };
        let parts = groups.len().max(1);
        for part in 0..parts {
            for &i in &starting {
                let mut cell = cells[i].clone();
                cell.row = total + part;
                for line in &held[i] {
                    if groups.is_empty() || groups[part].iter().any(|g| g.id == line.id) {
                        push(&mut cell, line);
                    }
                }
                out.push(cell);
            }
        }
        total += parts;
    }
    (total, out)
}

/// The records of one grid row, top to bottom, or nothing when it is a single
/// record.
fn records<'a>(cells: &[usize], held: &[Vec<&'a Source<'a>>]) -> Vec<Vec<&'a Source<'a>>> {
    let mut lines: Vec<(usize, &Source)> = cells
        .iter()
        .flat_map(|&i| held[i].iter().map(move |&l| (i, l)))
        .collect();
    lines.sort_by(|a, b| middle(a.1).total_cmp(&middle(b.1)));
    // Lines at the same height.
    let mut bands: Vec<Vec<(usize, &Source)>> = Vec::new();
    for (i, line) in lines {
        match bands.last_mut() {
            Some(band) if middle(line) <= band[0].1.quad.bounds().3 => band.push((i, line)),
            _ => bands.push(vec![(i, line)]),
        }
    }
    let mut out: Vec<Vec<(usize, &Source)>> = Vec::new();
    // Wrapped lines sit close together; records are set apart.
    let mut floor = f64::MIN;
    for band in bands {
        let (_, top, _, bottom) = band[0].1.quad.bounds();
        let apart = top - floor >= 0.5 * (bottom - top);
        floor = band
            .iter()
            .map(|b| b.1.quad.bounds().3)
            .fold(floor, f64::max);
        let mut present: Vec<usize> = band.iter().map(|b| b.0).collect();
        present.sort_unstable();
        present.dedup();
        match out.last_mut() {
            // One column alone is a wrapped line. A record may still have
            // empty cells, so it does not need every column.
            Some(last) if present.len() < 2 || !apart => last.extend(band),
            None if present.len() < 2 => return Vec::new(),
            _ => out.push(band),
        }
    }
    let numbered = |i: usize| {
        out.iter().all(|record| {
            record
                .iter()
                .any(|(c, l)| *c == i && l.text.chars().any(|c| c.is_ascii_digit()))
        })
    };
    if out.len() < 2 || !cells.iter().any(|&i| numbered(i)) {
        return Vec::new();
    }
    out.into_iter()
        .map(|record| record.into_iter().map(|r| r.1).collect())
        .collect()
}

fn push(cell: &mut Cell, line: &Source) {
    if !cell.line_ids.is_empty() {
        cell.text.push('\n');
    }
    cell.text.push_str(line.text);
    cell.line_ids.push(line.id.to_owned());
}

/// Tables without rules: at least three consecutive rows whose boxes line up
/// in two or more columns. A wrapped line joins the row above it. Merged cells
/// are not detected.
pub(crate) fn aligned(lines: &[Source]) -> Vec<Table> {
    let mut sorted: Vec<&Source> = lines.iter().collect();
    sorted.sort_by(|a, b| {
        let (a, b) = (a.quad.bounds(), b.quad.bounds());
        (a.1 + a.3)
            .total_cmp(&(b.1 + b.3))
            .then(a.0.total_cmp(&b.0))
    });
    let mut rows: Vec<Vec<&Source>> = Vec::new();
    for line in sorted {
        let (_, t, _, b) = line.quad.bounds();
        let center = (t + b) / 2.0;
        match rows.last_mut() {
            Some(row)
                if {
                    let (_, rt, _, rb) = row[0].quad.bounds();
                    center >= rt && center <= rb
                } =>
            {
                row.push(line)
            }
            _ => rows.push(vec![line]),
        }
    }
    let mut tables = Vec::new();
    let mut run: Vec<Vec<&Source>> = Vec::new();
    for mut row in rows.into_iter().chain([Vec::new()]) {
        row.sort_by(|a, b| a.quad.bounds().0.total_cmp(&b.quad.bounds().0));
        if !row.is_empty() && wraps(&run, &row) {
            if let Some(prev) = run.last_mut() {
                prev.append(&mut row);
                continue;
            }
        }
        if row.len() >= 2 && run.last().is_none_or(|prev| fits(&run, prev, &row)) {
            run.push(row);
            continue;
        }
        if run.len() >= 3 {
            tables.extend(from_rows(&run));
        }
        run = if row.len() >= 2 {
            vec![row]
        } else {
            Vec::new()
        };
    }
    tables
}

/// Horizontal extents of the columns formed by all boxes.
fn columns<'a>(boxes: impl Iterator<Item = &'a &'a Source<'a>>) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = boxes
        .map(|s| {
            let (l, _, r, _) = s.quad.bounds();
            (l, r)
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (l, r) in spans {
        match out.last_mut() {
            Some(last) if l <= last.1 => last.1 = last.1.max(r),
            _ => out.push((l, r)),
        }
    }
    out
}

/// Lowest edge of the boxes of a row.
fn floor(row: &[&Source]) -> f64 {
    row.iter()
        .map(|s| s.quad.bounds().3)
        .fold(f64::MIN, f64::max)
}

/// The boxes continue wrapped cells of the last row: tightly below it, inside
/// the columns, and in no more than half of them.
fn wraps<'a>(run: &[Vec<&'a Source<'a>>], row: &[&'a Source<'a>]) -> bool {
    let Some(prev) = run.last() else {
        return false;
    };
    let (_, top, _, bottom) = row[0].quad.bounds();
    let cols = columns(run.iter().flatten());
    let inside = row.iter().all(|s| {
        let (l, _, r, _) = s.quad.bounds();
        cols.iter().filter(|&&(a, b)| l <= b && r >= a).count() == 1
    });
    // With two columns, a lone box is as likely a row of its own.
    inside
        && cols.len() >= 3
        && row.len() * 2 <= cols.len()
        && top - floor(prev) <= 0.4 * (bottom - top)
}

/// A row fits when it adds no column joining or bridging the existing ones.
fn fits<'a>(run: &[Vec<&'a Source<'a>>], prev: &[&Source], row: &[&'a Source<'a>]) -> bool {
    let prev_bottom = floor(prev);
    let (_, top, _, bottom) = row[0].quad.bounds();
    let before = columns(run.iter().flatten()).len();
    let after = columns(run.iter().flatten().chain(row)).len();
    top - prev_bottom <= 2.0 * (bottom - top) && before == after
}

fn from_rows(run: &[Vec<&Source>]) -> Option<Table> {
    let cols = columns(run.iter().flatten());
    if cols.len() < 2 {
        return None;
    }
    let mut cells = Vec::new();
    for (row, lines) in run.iter().enumerate() {
        for (col, &(left, right)) in cols.iter().enumerate() {
            let mut cell = Cell {
                row,
                col,
                row_span: 1,
                col_span: 1,
                line_ids: Vec::new(),
                text: String::new(),
            };
            for line in lines {
                let (l, _, r, _) = line.quad.bounds();
                if (left..=right).contains(&((l + r) / 2.0)) {
                    push(&mut cell, line);
                }
            }
            cells.push(cell);
        }
    }
    let bounds = run.iter().flatten().map(|s| s.quad.bounds());
    let (l, t, r, b) = bounds.fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, q| {
        (a.0.min(q.0), a.1.min(q.1), a.2.max(q.2), a.3.max(q.3))
    });
    Some(Table {
        id: String::new(),
        quad: Quad::from_rect(l, t, r - l, b - t),
        rows: run.len(),
        cols: cols.len(),
        ruled: false,
        cells,
        unassigned: Vec::new(),
    })
}

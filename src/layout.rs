//! Line direction, reading order and ruby attachment.
//!
//! Everything here works in the *layout frame*: pixel coordinates after page
//! rotation and deskew. Only geometry and script decide; recognizer scores are
//! not used.

use serde::{Deserialize, Serialize};

use crate::cjk::{is_bopomofo, is_han, is_kana};
use crate::table::{self, Rules};
use crate::Quad;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

impl Direction {
    pub fn of(quad: &Quad) -> Self {
        if quad.height() >= quad.width() * 1.5 {
            Self::Vertical
        } else {
            Self::Horizontal
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Body,
    /// Japanese reading aid next to a base line.
    Ruby,
    /// Bopomofo annotation next to a base line.
    Zhuyin,
    /// A narrow column beside the main text.
    MarginNote,
}

/// A narrow column is a margin note below this fraction of the widest column.
const MARGIN_WIDTH: f64 = 0.35;
/// Whitespace, in line heights, that can separate two columns. Newspaper and
/// two-language layouts leave less than one character between them.
const COLUMN_GAP: f64 = 0.3;
/// Columns are read one after another if their typical line is this many line
/// heights wide, or half of it in a column `MIN_COLUMN_EXTENT` wide. Narrower
/// ones (forms, label and value pairs) are read in rows.
const MIN_COLUMN_LINES_WIDE: f64 = 10.0;
const MIN_COLUMN_EXTENT: f64 = 22.0;
/// Long columns of about equal width are a page of prose even with narrower
/// lines; forms rarely split so evenly.
const BALANCE: f64 = 0.9;
const MIN_BALANCED_LINES: usize = 20;
const MIN_COLUMN_LINES: usize = 3;
/// A ruby line is at most this fraction of the thickness of its base line.
/// Detection boxes of half-size ruby measure up to about 0.7 of the base.
const RUBY_SIZE: f64 = 0.75;
/// Looser thickness limit for a box whose characters are clearly smaller.
const PADDED_RUBY_SIZE: f64 = 0.9;
const RUBY_PITCH: f64 = 0.75;

/// An opened book is at least this much wider than high, with a gutter of this
/// many line thicknesses near the middle.
const SPREAD_ASPECT: f64 = 1.2;
const SPREAD_GUTTER: f64 = 2.0;

/// A rule this long against the set cuts it, leaving this many lines a side.
const RULE_SPAN: f64 = 0.7;
const MIN_CUT_LINES: usize = 10;

/// A long line of a tier is at least this many times higher than wide.
const LONG_LINE: f64 = 4.0;

/// Vertical pages with this many lines are ordered by paragraph.
const DENSE_LINES: usize = 80;

/// Neighbouring vertical columns are at most this many line thicknesses apart.
const COLUMN_RUN_GAP: f64 = 1.5;

pub(crate) struct Item<'a> {
    pub quad: Quad,
    pub direction: Direction,
    pub text: &'a str,
}

pub(crate) struct Layout {
    /// Indices of all items in reading order. Ruby follows its base line.
    pub order: Vec<usize>,
    pub roles: Vec<Role>,
    /// Base line of each ruby or zhuyin item.
    pub parents: Vec<Option<usize>>,
}

#[derive(Clone, Copy)]
struct Rect {
    l: f64,
    t: f64,
    r: f64,
    b: f64,
}

impl Rect {
    fn w(&self) -> f64 {
        self.r - self.l
    }
    fn h(&self) -> f64 {
        self.b - self.t
    }
}

/// A ruled grid is read cell by cell only when its cells are short: a frame
/// around articles is not a table.
const MAX_LINES_PER_CELL: usize = 4;

/// Lines of ruled tables, row by row and cell by cell.
fn table_blocks(items: &[Item], rects: &[Rect], body: &[usize], rules: &Rules) -> Vec<Vec<usize>> {
    let mut sorted = body.to_vec();
    sorted.sort_by(|&a, &b| {
        (rects[a].t + rects[a].b)
            .total_cmp(&(rects[b].t + rects[b].b))
            .then(rects[a].l.total_cmp(&rects[b].l))
            .then(a.cmp(&b))
    });
    let ids: Vec<String> = sorted.iter().map(|i| i.to_string()).collect();
    let sources: Vec<table::Source> = sorted
        .iter()
        .zip(&ids)
        .map(|(&i, id)| table::Source {
            id,
            quad: items[i].quad,
            text: items[i].text,
        })
        .collect();
    table::ruled(rules, &sources)
        .into_iter()
        .filter_map(|t| {
            let filled = t.cells.iter().filter(|c| !c.line_ids.is_empty()).count();
            let lines: Vec<usize> = t
                .cells
                .iter()
                .flat_map(|c| &c.line_ids)
                .filter_map(|id| id.parse().ok())
                .collect();
            let horizontal = lines
                .iter()
                .filter(|&&i: &&usize| items[i].direction == Direction::Horizontal)
                .count();
            (t.rows >= 2
                && t.cols >= 2
                && filled >= 4
                && lines.len() <= filled * MAX_LINES_PER_CELL
                && horizontal * 2 > lines.len())
            .then_some(lines)
        })
        .collect()
}

fn is_number(text: &str) -> bool {
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    text.trim() == "-" || (digits > 0 && digits >= letters)
}

/// On a mostly horizontal page, vertical columns that stand side by side are
/// read together, right to left. Returns the groups of two or more, in that
/// order.
fn column_runs(items: &[Item], rects: &[Rect], body: &[usize], rules: &Rules) -> Vec<Vec<usize>> {
    // Mostly horizontal by characters, not by boxes: on a vertical page, single
    // characters and page furniture can make most boxes look horizontal.
    let (mut vertical, mut all) = (0, 0);
    for &i in body {
        let chars = items[i].text.chars().filter(|c| !c.is_whitespace()).count();
        all += chars;
        if items[i].direction == Direction::Vertical {
            vertical += chars;
        }
    }
    if vertical * 2 > all {
        return Vec::new();
    }
    let mut columns: Vec<usize> = body
        .iter()
        .copied()
        .filter(|&i| {
            items[i].direction == Direction::Vertical && rects[i].h() >= LONG_LINE * rects[i].w()
        })
        .collect();
    columns.sort_by(|&a, &b| {
        (rects[b].l + rects[b].r)
            .total_cmp(&(rects[a].l + rects[a].r))
            .then(rects[a].t.total_cmp(&rects[b].t))
            .then(a.cmp(&b))
    });
    let beside = |a: usize, b: usize| {
        let (a, b) = (rects[a], rects[b]);
        let overlap = a.b.min(b.b) - a.t.max(b.t);
        let gap = a.l.max(b.l) - a.r.min(b.r);
        let ruled = rules.vertical.iter().any(|rule| {
            rule.at > a.r.min(b.r)
                && rule.at < a.l.max(b.l)
                && rule.to.min(a.b.min(b.b)) > rule.from.max(a.t.max(b.t))
        });
        !ruled && gap <= COLUMN_RUN_GAP * a.w().max(b.w()) && overlap >= 0.5 * a.h().min(b.h())
    };
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for i in columns {
        match runs
            .iter_mut()
            .find(|run| run.iter().any(|&j| beside(i, j)))
        {
            Some(run) => run.push(i),
            None => runs.push(vec![i]),
        }
    }
    runs.retain(|run| run.len() > 1);
    runs
}

/// `size` is the width and height of the page in the layout frame.
pub(crate) fn analyze(items: &[Item], rules: &Rules, size: (f64, f64)) -> Layout {
    let rects: Vec<Rect> = items
        .iter()
        .map(|i| {
            let (l, t, r, b) = i.quad.bounds();
            Rect { l, t, r, b }
        })
        .collect();
    let mut roles = vec![Role::Body; items.len()];
    let parents = attach_ruby(items, &rects, &mut roles);

    let body: Vec<usize> = (0..items.len()).filter(|&i| parents[i].is_none()).collect();
    // A ruled table takes part in the page layout as one box, and so does a
    // run of vertical columns.
    let mut blocks = table_blocks(items, &rects, &body, rules);
    let free: Vec<usize> = body
        .iter()
        .copied()
        .filter(|i| !blocks.iter().any(|b| b.contains(i)))
        .collect();
    blocks.extend(column_runs(items, &rects, &free, rules));
    let mut all = rects.clone();
    let mut directions: Vec<Direction> = items.iter().map(|i| i.direction).collect();
    let mut inside = vec![false; items.len()];
    let mut units = Vec::new();
    for block in &blocks {
        let mut r = rects[block[0]];
        for &i in block {
            inside[i] = true;
            r.l = r.l.min(rects[i].l);
            r.t = r.t.min(rects[i].t);
            r.r = r.r.max(rects[i].r);
            r.b = r.b.max(rects[i].b);
        }
        units.push(all.len());
        all.push(r);
        directions.push(Direction::Horizontal);
    }
    units.extend(body.into_iter().filter(|&i| !inside[i]));
    let mut page = Page {
        rects: &all,
        directions,
        tables: items.len(),
        rules,
        vertical: false,
        tiered: false,
        texts: items
            .iter()
            .map(|i| i.text)
            .chain(blocks.iter().map(|_| ""))
            .collect(),
        numbers: items
            .iter()
            .map(|i| is_number(i.text))
            .chain(blocks.iter().map(|_| false))
            .collect(),
    };
    let mut main = Vec::new();
    let mut notes = Vec::new();
    match page.spread(&units, size) {
        // Both pages are set vertically, even where single characters,
        // whose boxes look horizontal, are the majority.
        Some(pages) => {
            page.vertical = true;
            for part in pages {
                page.tiered = page.is_tiered(&part);
                page.order(part, &mut main, &mut notes);
            }
        }
        None => page.order(units, &mut main, &mut notes),
    }
    let expand = |units: Vec<usize>| -> Vec<usize> {
        units
            .into_iter()
            .flat_map(|u| match u.checked_sub(items.len()) {
                Some(b) => blocks[b].clone(),
                None => vec![u],
            })
            .collect()
    };
    let (mut main, notes) = (expand(main), expand(notes));
    for &i in &notes {
        roles[i] = Role::MarginNote;
    }
    main.extend(notes);

    let mut order = Vec::with_capacity(items.len());
    for i in main {
        order.push(i);
        let mut children: Vec<usize> = (0..items.len())
            .filter(|&c| parents[c] == Some(i))
            .collect();
        children.sort_by(|&a, &b| {
            (rects[a].t + rects[a].l)
                .total_cmp(&(rects[b].t + rects[b].l))
                .then(a.cmp(&b))
        });
        order.extend(children);
    }
    Layout {
        order,
        roles,
        parents,
    }
}

/// A short detection box is padded, so ruby can look nearly as thick as its
/// base. Then its characters, which advance less than those of the base, tell.
/// `length` and `base_length` run along the lines, `size` across the base.
fn smaller_glyphs(
    text: &str,
    length: f64,
    thickness: f64,
    base: &str,
    base_length: f64,
    size: f64,
) -> bool {
    let count = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count().max(1) as f64;
    thickness <= PADDED_RUBY_SIZE * size
        && base.chars().any(is_han)
        && length / count(text) <= RUBY_PITCH * base_length / count(base)
}

/// Attach a small kana (or bopomofo) line to the single base line it sits on:
/// above a horizontal line, to the right of a vertical one. Ambiguous cases
/// stay independent lines.
fn attach_ruby(items: &[Item], rects: &[Rect], roles: &mut [Role]) -> Vec<Option<usize>> {
    let mut parents = vec![None; items.len()];
    for (i, item) in items.iter().enumerate() {
        // Neighbouring annotations can share one box, separated by spaces.
        let mut chars = item.text.chars().filter(|c| !c.is_whitespace()).peekable();
        if chars.peek().is_none() {
            continue;
        }
        let role = if chars.clone().all(is_kana) {
            Role::Ruby
        } else if chars.all(is_bopomofo) {
            Role::Zhuyin
        } else {
            continue;
        };
        let r = rects[i];
        let mut found = (0..items.len()).filter(|&j| {
            let b = rects[j];
            if j == i {
                return false;
            }
            match items[j].direction {
                Direction::Horizontal => {
                    let size = b.h();
                    let overlap = r.r.min(b.r) - r.l.max(b.l);
                    let gap = b.t - r.b;
                    (r.h() <= RUBY_SIZE * size
                        || smaller_glyphs(item.text, r.w(), r.h(), items[j].text, b.w(), size))
                        && overlap >= 0.8 * r.w()
                        && (-0.3 * size..=0.5 * size).contains(&gap)
                }
                Direction::Vertical => {
                    let size = b.w();
                    let overlap = r.b.min(b.b) - r.t.max(b.t);
                    let gap = r.l - b.r;
                    (r.w() <= RUBY_SIZE * size
                        || smaller_glyphs(item.text, r.h(), r.w(), items[j].text, b.h(), size))
                        && overlap >= 0.8 * r.h()
                        && (-0.3 * size..=0.5 * size).contains(&gap)
                }
            }
        });
        if let (Some(parent), None) = (found.next(), found.next()) {
            parents[i] = Some(parent);
            roles[i] = role;
        }
    }
    parents
}

struct Page<'a> {
    rules: &'a Rules,
    texts: Vec<&'a str>,
    rects: &'a [Rect],
    directions: Vec<Direction>,
    /// Lines that are a number, an amount or an empty-cell dash.
    numbers: Vec<bool>,
    /// Indices from here on are blocks: whole tables or runs of columns.
    tables: usize,
    /// The page is known to be set vertically.
    vertical: bool,
    /// The page of a spread is set in tiers, one column above another.
    tiered: bool,
}

impl Page<'_> {
    /// Recursive cuts along whitespace. Appends to `out`; margin columns go to
    /// `notes`.
    fn order(&self, set: Vec<usize>, out: &mut Vec<usize>, notes: &mut Vec<usize>) {
        if set.len() < 2 {
            out.extend(set);
            return;
        }
        let vertical = self.vertical
            || set
                .iter()
                .filter(|&&i| self.directions[i] == Direction::Vertical)
                .count()
                * 2
                > set.len();
        if vertical {
            self.order_vertical(set, out, notes);
        } else {
            self.order_horizontal(set, out, notes);
        }
    }

    /// The two pages of an opened book, right one first. Only for vertical
    /// text: on a horizontal page a wide gap in the middle is usually a form.
    fn spread(&self, set: &[usize], (width, height): (f64, f64)) -> Option<[Vec<usize>; 2]> {
        let vertical = set
            .iter()
            .filter(|&&i| self.directions[i] == Direction::Vertical)
            .count();
        if width < SPREAD_ASPECT * height || vertical * 2 <= set.len() {
            return None;
        }
        let thickness = self.median(set, Rect::w);
        let parts = self.split(set, SPREAD_GUTTER * thickness, |r| (r.l, r.r));
        // The gutter is the gap over the middle of the page.
        let k = (1..parts.len()).find(|&k| {
            let left = parts[k - 1].iter().map(|&i| self.rects[i].r);
            let right = parts[k].iter().map(|&i| self.rects[i].l);
            left.fold(f64::MIN, f64::max) <= width / 2.0
                && right.fold(f64::MAX, f64::min) >= width / 2.0
        })?;
        let left: Vec<usize> = parts[..k].concat();
        let right: Vec<usize> = parts[k..].concat();
        (left.len() >= MIN_COLUMN_LINES && right.len() >= MIN_COLUMN_LINES).then_some([right, left])
    }

    /// A drawn rule across most of a dense set separates articles.
    fn cut_at_rule(&self, set: &[usize]) -> Option<[Vec<usize>; 2]> {
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &i in set {
            let q = self.rects[i];
            (l, t, r, b) = (l.min(q.l), t.min(q.t), r.max(q.r), b.max(q.b));
        }
        for (rules, across, from, to) in [
            (&self.rules.vertical, false, t, b),
            (&self.rules.horizontal, true, l, r),
        ] {
            for rule in rules {
                if rule.to.min(to) - rule.from.max(from) < RULE_SPAN * (to - from) {
                    continue;
                }
                // Rows running through a rule make it a table's, not a
                // boundary between articles.
                let margin = self.median(set, Rect::h);
                let crossed = self
                    .rules
                    .horizontal
                    .iter()
                    .filter(|h| h.from < rule.at - margin && h.to > rule.at + margin)
                    .filter(|h| (t..=b).contains(&h.at))
                    .count();
                let figures = set.iter().filter(|&&i| self.numbers[i]).count();
                if !across && (crossed >= MIN_COLUMN_LINES || figures * 5 > set.len() * 3) {
                    continue;
                }
                let (first, second): (Vec<usize>, Vec<usize>) = set.iter().partition(|&&i| {
                    let q = self.rects[i];
                    if across {
                        q.t + q.b < 2.0 * rule.at
                    } else {
                        q.l + q.r < 2.0 * rule.at
                    }
                });
                if first.len() >= MIN_CUT_LINES && second.len() >= MIN_CUT_LINES {
                    return Some([first, second]);
                }
            }
        }
        None
    }

    /// Whether many long lines stand above another one, as in two tiers. Rows
    /// would then alternate between the tiers.
    fn is_tiered(&self, set: &[usize]) -> bool {
        let long: Vec<Rect> = set
            .iter()
            .map(|&i| self.rects[i])
            .filter(|r| r.h() >= LONG_LINE * r.w())
            .collect();
        let stacked = long
            .iter()
            .filter(|a| {
                long.iter()
                    .any(|b| b.t >= a.b - a.w() && a.r.min(b.r) - a.l.max(b.l) > a.w() / 2.0)
            })
            .count();
        stacked >= MIN_COLUMN_LINES && stacked * 4 >= long.len()
    }

    fn order_horizontal(&self, set: Vec<usize>, out: &mut Vec<usize>, notes: &mut Vec<usize>) {
        let height = self.median(&set, Rect::h);
        if set.len() >= DENSE_LINES {
            if let Some(parts) = self.cut_at_rule(&set) {
                for part in parts {
                    self.order(part, out, notes);
                }
                return;
            }
        }
        let columns = self.split(&set, COLUMN_GAP * height, |r| (r.l, r.r));
        if columns.len() > 1 {
            let widths: Vec<f64> = columns.iter().map(|c| self.extent(c)).collect();
            let widest = widths.iter().copied().fold(0.0, f64::max);
            let is_note: Vec<bool> = widths.iter().map(|w| *w < MARGIN_WIDTH * widest).collect();
            let main: Vec<usize> = (0..columns.len()).filter(|&i| !is_note[i]).collect();
            let balanced = main.len() > 1
                && main.iter().all(|&i| {
                    widths[i] >= BALANCE * widest
                        && columns[i].len() >= MIN_BALANCED_LINES
                        && self.median(&columns[i], Rect::w) >= MIN_COLUMN_LINES_WIDE / 2.0 * height
                });
            let text_columns = balanced
                || columns.iter().zip(&is_note).all(|(c, &note)| {
                    note || (c.len() >= MIN_COLUMN_LINES && {
                        let typical = self.median(c, Rect::w);
                        typical >= MIN_COLUMN_LINES_WIDE * height
                            || (typical >= MIN_COLUMN_LINES_WIDE / 2.0 * height
                                && self.extent(c) >= MIN_COLUMN_EXTENT * height)
                    })
                });
            if text_columns {
                for (column, note) in columns.into_iter().zip(is_note) {
                    if note {
                        let mut inner = Vec::new();
                        self.order(column, &mut inner, notes);
                        notes.extend(inner);
                    } else {
                        self.order(column, out, notes);
                    }
                }
                return;
            }
        }
        let figures = set.iter().filter(|&&i| self.numbers[i]).count();
        if figures * 5 >= set.len() * 2 {
            if let Some(parts) = self.side_by_side(&set, height) {
                for part in parts {
                    self.order(part, out, notes);
                }
                return;
            }
        }
        // A heading or footer across columns hides the gap: cut around it.
        // Not in a table: there a number out of its column is no heading.
        if let Some(crossing) = self.gutter_crossers(&set, COLUMN_GAP * height) {
            if let Some(parts) = self.cut_around(&set, &crossing) {
                for part in parts {
                    self.order(part, out, notes);
                }
                return;
            }
        }
        // Keep a tall table from absorbing the lines beside it into one row.
        let tables: Vec<usize> = set.iter().copied().filter(|&i| i >= self.tables).collect();
        if let Some(parts) = self.cut_around(&set, &tables) {
            for part in parts {
                self.order(part, out, notes);
            }
            return;
        }
        out.extend(self.rows(&set, |r| (r.t, r.b, r.l)));
    }

    /// Two tables set beside each other: a clear gap with numbers on its left
    /// and a column of names on its right. Titles may cross it. Returns the
    /// segments in reading order.
    fn side_by_side(&self, set: &[usize], height: f64) -> Option<Vec<Vec<usize>>> {
        let numbers = |c: &[usize]| c.iter().filter(|&&i| self.numbers[i]).count();
        let mut edges: Vec<f64> = set.iter().map(|&i| self.rects[i].l).collect();
        edges.sort_by(f64::total_cmp);
        for edge in edges {
            let from = edge - 0.2 * height;
            let (mut left, mut right, mut crossing) = (Vec::new(), Vec::new(), Vec::new());
            for &i in set {
                let r = self.rects[i];
                if r.r <= from + 0.1 * height {
                    left.push(i);
                } else if r.l >= from {
                    right.push(i);
                } else {
                    crossing.push(i);
                }
            }
            if left.len() < 4 * MIN_COLUMN_LINES
                || right.len() < 4 * MIN_COLUMN_LINES
                || crossing.len() * 20 > set.len()
            {
                continue;
            }
            // The names that start at the gap, and what ends just before it.
            let names: Vec<usize> = right
                .iter()
                .copied()
                .filter(|&i| self.rects[i].l <= edge + height)
                .collect();
            let end = left
                .iter()
                .map(|&i| self.rects[i].r)
                .fold(f64::MIN, f64::max);
            let last: Vec<usize> = left
                .iter()
                .copied()
                .filter(|&i| self.rects[i].r >= end - height)
                .collect();
            // One table has columns of repeated values; a second table
            // starts with a column of names.
            let mut seen: Vec<&str> = names.iter().map(|&i| self.texts[i]).collect();
            seen.sort_unstable();
            seen.dedup();
            if names.len() >= 2 * MIN_COLUMN_LINES
                && seen.len() * 5 >= names.len() * 4
                && numbers(&names) * 5 <= names.len()
                && last.len() >= 2 * MIN_COLUMN_LINES
                && numbers(&last) * 10 >= last.len() * 7
            {
                // Each side is read whole, between the titles that cross.
                let mut parts = Vec::new();
                let mut rest = set.to_vec();
                rest.sort_by(|&a, &b| self.rects[a].t.total_cmp(&self.rects[b].t));
                let (mut before, mut after) = (Vec::new(), Vec::new());
                for i in rest {
                    if crossing.contains(&i) {
                        for side in [&mut before, &mut after] {
                            if !side.is_empty() {
                                parts.push(std::mem::take(side));
                            }
                        }
                        parts.push(vec![i]);
                    } else if left.contains(&i) {
                        before.push(i);
                    } else {
                        after.push(i);
                    }
                }
                parts.extend([before, after].into_iter().filter(|p| !p.is_empty()));
                return Some(parts);
            }
        }
        None
    }

    fn order_vertical(&self, set: Vec<usize>, out: &mut Vec<usize>, notes: &mut Vec<usize>) {
        // Horizontal headings separate what is above from what is below.
        let headings: Vec<usize> = set
            .iter()
            .copied()
            .filter(|&i| self.rects[i].w() > 1.5 * self.rects[i].h())
            .collect();
        if let Some(parts) = self.cut_around(&set, &headings) {
            for part in parts {
                self.order(part, out, notes);
            }
            return;
        }
        // Tiers (dan) are read top to bottom.
        let thickness = self.median(&set, Rect::w);
        let tiers = self.split(&set, thickness, |r| (r.t, r.b));
        // Gaps between the large single characters of a title are no tiers.
        let tall = |t: &Vec<usize>| {
            !self.vertical
                || t.iter()
                    .any(|&i| self.texts[i].chars().filter(|c| !c.is_whitespace()).count() > 1)
        };
        if tiers.len() > 1 && tiers.iter().all(tall) {
            for tier in tiers {
                self.order(tier, out, notes);
            }
            return;
        }
        // A dense page set in columns, as a newspaper: tiers of different
        // articles do not line up, so order the paragraphs instead.
        if self.tiered || set.len() >= DENSE_LINES {
            out.extend(self.blocks_vertical(&set, thickness));
            return;
        }
        out.extend(self.rows(&set, |r| (-r.r, -r.l, r.t)));
    }

    /// Group vertical lines into paragraphs and read a paragraph before those
    /// below it and those to its left.
    fn blocks_vertical(&self, set: &[usize], thickness: f64) -> Vec<usize> {
        // Columns of one paragraph are close and start at about one height.
        let (gap, top) = (0.8 * thickness, 1.5 * thickness);
        let mut root: Vec<usize> = (0..set.len()).collect();
        fn find(root: &mut [usize], mut i: usize) -> usize {
            while root[i] != i {
                root[i] = root[root[i]];
                i = root[i];
            }
            i
        }
        for (i, &first) in set.iter().enumerate() {
            let a = self.rects[first];
            for (j, &second) in set.iter().enumerate().skip(i + 1) {
                let b = self.rects[second];
                let overlap = a.b.min(b.b) - a.t.max(b.t);
                let dx = a.l.max(b.l) - a.r.min(b.r);
                if dx <= gap && (a.t - b.t).abs() <= top && overlap >= 0.5 * a.h().min(b.h()) {
                    let (x, y) = (find(&mut root, i), find(&mut root, j));
                    root[x] = y;
                }
            }
        }
        let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for (i, &line) in set.iter().enumerate() {
            groups.entry(find(&mut root, i)).or_default().push(line);
        }
        let blocks: Vec<(Rect, Vec<usize>)> = groups
            .into_values()
            .map(|g| {
                let mut r = self.rects[g[0]];
                for &i in &g {
                    let q = self.rects[i];
                    r = Rect {
                        l: r.l.min(q.l),
                        t: r.t.min(q.t),
                        r: r.r.max(q.r),
                        b: r.b.max(q.b),
                    };
                }
                (r, g)
            })
            .collect();
        let n = blocks.len();
        let x_overlap = |a: &Rect, b: &Rect| a.r.min(b.r) - a.l.max(b.l) > 0.3 * thickness;
        let y_overlap = |a: &Rect, b: &Rect| a.b.min(b.b) - a.t.max(b.t) > 0.3 * thickness;
        let center = |r: &Rect| ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
        let mut before = vec![Vec::new(); n];
        let mut degree = vec![0usize; n];
        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                let (a, b) = (&blocks[i].0, &blocks[j].0);
                let first = if x_overlap(a, b) {
                    !y_overlap(a, b) && center(a).1 < center(b).1
                } else if center(a).0 > center(b).0 {
                    // Right of it, unless something below the other spans both.
                    !blocks.iter().any(|(c, _)| {
                        x_overlap(c, a)
                            && x_overlap(c, b)
                            && center(c).1 < center(a).1
                            && center(c).1 > center(b).1
                    }) && (y_overlap(a, b) || center(a).1 < center(b).1)
                } else {
                    false
                };
                if first {
                    before[i].push(j);
                    degree[j] += 1;
                }
            }
        }
        let mut done = vec![false; n];
        let mut out = Vec::new();
        let mut last: Option<usize> = None;
        for _ in 0..n {
            let key = |k: usize| (blocks[k].0.t - blocks[k].0.r, k);
            // Text goes on in the paragraph just to the left, if nothing
            // has to be read before it.
            let next = last.and_then(|l| {
                let a = &blocks[l].0;
                (0..n)
                    .filter(|&k| !done[k] && degree[k] == 0)
                    .filter(|&k| {
                        let b = &blocks[k].0;
                        let shared = a.b.min(b.b) - a.t.max(b.t);
                        a.l - b.r <= 1.5 * thickness
                            && center(b).0 < a.l
                            && shared >= 0.7 * a.h().min(b.h())
                    })
                    .max_by(|&x, &y| blocks[x].0.r.total_cmp(&blocks[y].0.r))
            });
            let pick = next.or_else(|| {
                (0..n).filter(|&k| !done[k]).min_by(|&a, &b| {
                    degree[a]
                        .min(1)
                        .cmp(&degree[b].min(1))
                        .then(key(a).0.total_cmp(&key(b).0))
                        .then(a.cmp(&b))
                })
            });
            let Some(k) = pick else { break };
            last = Some(k);
            done[k] = true;
            for &j in &before[k] {
                degree[j] = degree[j].saturating_sub(1);
            }
            out.extend(self.rows(&blocks[k].1, |r| (-r.r, -r.l, r.t)));
        }
        out
    }

    /// The few lines that cross an otherwise clear vertical band with text
    /// columns on both sides.
    fn gutter_crossers(&self, set: &[usize], min_gap: f64) -> Option<Vec<usize>> {
        set.iter()
            .filter_map(|&edge| {
                let from = self.rects[edge].r;
                let to = from + min_gap;
                let (mut left, mut right, mut crossing) = (0, 0, Vec::new());
                for &i in set {
                    let r = self.rects[i];
                    if r.r <= from {
                        left += 1;
                    } else if r.l >= to {
                        right += 1;
                    } else {
                        crossing.push(i);
                    }
                }
                let columns = left >= MIN_COLUMN_LINES && right >= MIN_COLUMN_LINES;
                // A number out of its column is no heading.
                let figures = crossing.iter().filter(|&&i| self.numbers[i]).count();
                let headings = figures * 2 <= crossing.len();
                (columns && headings && !crossing.is_empty() && crossing.len() * 5 <= set.len() * 2)
                    .then_some(crossing)
            })
            .min_by_key(Vec::len)
    }

    /// Split into segments above, at and below each line in `cuts`. `None` if
    /// that would not separate anything.
    fn cut_around(&self, set: &[usize], cuts: &[usize]) -> Option<Vec<Vec<usize>>> {
        if cuts.is_empty() || cuts.len() == set.len() {
            return None;
        }
        let center = |i: usize| (self.rects[i].t + self.rects[i].b) / 2.0;
        let mut sorted = set.to_vec();
        sorted.sort_by(|&a, &b| center(a).total_cmp(&center(b)).then(a.cmp(&b)));
        let mut parts: Vec<Vec<usize>> = vec![Vec::new()];
        for i in sorted {
            let heading = cuts.contains(&i);
            let after_heading = parts
                .last()
                .and_then(|p| p.last())
                .is_some_and(|l| cuts.contains(l));
            if heading != after_heading && !parts.last().is_some_and(Vec::is_empty) {
                parts.push(Vec::new());
            }
            if let Some(part) = parts.last_mut() {
                part.push(i);
            }
        }
        (parts.len() > 1).then_some(parts)
    }

    /// Groups separated by a whitespace band of at least `min_gap`, in order of
    /// increasing coordinate.
    fn split(
        &self,
        set: &[usize],
        min_gap: f64,
        span: impl Fn(&Rect) -> (f64, f64),
    ) -> Vec<Vec<usize>> {
        let mut sorted = set.to_vec();
        sorted.sort_by(|&a, &b| {
            span(&self.rects[a])
                .0
                .total_cmp(&span(&self.rects[b]).0)
                .then(a.cmp(&b))
        });
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut end = f64::MIN;
        for i in sorted {
            let (start, stop) = span(&self.rects[i]);
            match groups.last_mut() {
                Some(group) if start - end < min_gap => group.push(i),
                _ => groups.push(vec![i]),
            }
            end = end.max(stop);
        }
        groups
    }

    /// Lines that overlap along the main axis form a row (column). `key` gives
    /// `(main start, main end, cross start)`.
    fn rows(&self, set: &[usize], key: impl Fn(&Rect) -> (f64, f64, f64)) -> Vec<usize> {
        let spans = |i: usize| key(&self.rects[i]);
        let center = |i: usize| (spans(i).0 + spans(i).1) / 2.0;
        let mut sorted = set.to_vec();
        sorted.sort_by(|&a, &b| {
            center(a)
                .total_cmp(&center(b))
                .then(spans(a).2.total_cmp(&spans(b).2))
                .then(a.cmp(&b))
        });
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for i in sorted {
            let same_row = rows.last().is_some_and(|row| {
                let (start, end, _) = spans(row[0]);
                center(i) >= start && center(i) <= end
            });
            match rows.last_mut() {
                Some(row) if same_row => row.push(i),
                _ => rows.push(vec![i]),
            }
        }
        for row in &mut rows {
            row.sort_by(|&a, &b| spans(a).2.total_cmp(&spans(b).2).then(a.cmp(&b)));
        }
        rows.into_iter().flatten().collect()
    }

    /// Median over the text lines of `set`; tables count only if alone.
    fn median(&self, set: &[usize], value: impl Fn(&Rect) -> f64) -> f64 {
        let lines = set.iter().any(|&i| i < self.tables);
        let mut values: Vec<f64> = set
            .iter()
            .filter(|&&i| !lines || i < self.tables)
            .map(|&i| value(&self.rects[i]))
            .collect();
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied().unwrap_or(0.0)
    }

    fn extent(&self, set: &[usize]) -> f64 {
        let l = set
            .iter()
            .map(|&i| self.rects[i].l)
            .fold(f64::MAX, f64::min);
        let r = set
            .iter()
            .map(|&i| self.rects[i].r)
            .fold(f64::MIN, f64::max);
        r - l
    }
}

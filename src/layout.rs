//! Line direction, reading order and ruby attachment.
//!
//! Everything here works in the *layout frame*: pixel coordinates after page
//! rotation and deskew. Only geometry and script decide; recognizer scores are
//! not used.

use serde::{Deserialize, Serialize};

use crate::cjk::{is_bopomofo, is_kana};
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
/// Columns must be at least this many line heights wide to be read one after
/// another. Narrower ones (forms, label and value pairs) are read in rows.
const MIN_COLUMN_LINES_WIDE: f64 = 5.0;
const MIN_COLUMN_LINES: usize = 3;
/// A ruby line is at most this fraction of the thickness of its base line.
/// Detection boxes of half-size ruby measure up to about 0.7 of the base.
const RUBY_SIZE: f64 = 0.75;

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

pub(crate) fn analyze(items: &[Item]) -> Layout {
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
    let page = Page {
        rects: &rects,
        directions: items.iter().map(|i| i.direction).collect(),
    };
    let mut main = Vec::new();
    let mut notes = Vec::new();
    page.order(body, &mut main, &mut notes);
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
                    r.h() <= RUBY_SIZE * size
                        && overlap >= 0.8 * r.w()
                        && (-0.3 * size..=0.5 * size).contains(&gap)
                }
                Direction::Vertical => {
                    let size = b.w();
                    let overlap = r.b.min(b.b) - r.t.max(b.t);
                    let gap = r.l - b.r;
                    r.w() <= RUBY_SIZE * size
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
    rects: &'a [Rect],
    directions: Vec<Direction>,
}

impl Page<'_> {
    /// Recursive cuts along whitespace. Appends to `out`; margin columns go to
    /// `notes`.
    fn order(&self, set: Vec<usize>, out: &mut Vec<usize>, notes: &mut Vec<usize>) {
        if set.len() < 2 {
            out.extend(set);
            return;
        }
        let vertical = set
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

    fn order_horizontal(&self, set: Vec<usize>, out: &mut Vec<usize>, notes: &mut Vec<usize>) {
        let height = self.median(&set, Rect::h);
        let columns = self.split(&set, COLUMN_GAP * height, |r| (r.l, r.r));
        if columns.len() > 1 {
            let widths: Vec<f64> = columns.iter().map(|c| self.extent(c)).collect();
            let widest = widths.iter().copied().fold(0.0, f64::max);
            let is_note: Vec<bool> = widths.iter().map(|w| *w < MARGIN_WIDTH * widest).collect();
            let text_columns = columns.iter().zip(&is_note).all(|(c, &note)| {
                note || (c.len() >= MIN_COLUMN_LINES
                    && self.median(c, Rect::w) >= MIN_COLUMN_LINES_WIDE * height)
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
        // A heading or footer across columns hides the gap: cut around it.
        if let Some(crossing) = self.gutter_crossers(&set, COLUMN_GAP * height) {
            if let Some(parts) = self.cut_around(&set, &crossing) {
                for part in parts {
                    self.order(part, out, notes);
                }
                return;
            }
        }
        out.extend(self.rows(&set, |r| (r.t, r.b, r.l)));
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
        if tiers.len() > 1 {
            for tier in tiers {
                self.order(tier, out, notes);
            }
            return;
        }
        out.extend(self.rows(&set, |r| (-r.r, -r.l, r.t)));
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
                (columns && !crossing.is_empty() && crossing.len() * 5 <= set.len() * 2)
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

    fn median(&self, set: &[usize], value: impl Fn(&Rect) -> f64) -> f64 {
        let mut values: Vec<f64> = set.iter().map(|&i| value(&self.rects[i])).collect();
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

//! Line direction and a first reading-order heuristic. Columns and mixed
//! vertical/horizontal pages are not handled yet.

use serde::{Deserialize, Serialize};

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

/// Indices of `items` in reading order.
///
/// Mostly horizontal pages are read in rows, top to bottom and left to right.
/// Mostly vertical pages are read in columns, right to left and top to bottom.
/// Ties are broken by coordinates and then by input position.
pub(crate) fn reading_order(items: &[(Quad, Direction)]) -> Vec<usize> {
    let vertical = items
        .iter()
        .filter(|(_, d)| *d == Direction::Vertical)
        .count()
        * 2
        > items.len();
    // `main` grows between rows (columns), `cross` grows within one.
    let spans: Vec<(f64, f64, f64)> = items
        .iter()
        .map(|(q, _)| {
            let (l, t, r, b) = q.bounds();
            if vertical {
                (-r, -l, t)
            } else {
                (t, b, l)
            }
        })
        .collect();
    let center = |i: usize| (spans[i].0 + spans[i].1) / 2.0;

    let mut by_main: Vec<usize> = (0..items.len()).collect();
    by_main.sort_by(|&a, &b| {
        center(a)
            .total_cmp(&center(b))
            .then(spans[a].2.total_cmp(&spans[b].2))
            .then(a.cmp(&b))
    });

    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in by_main {
        let same_row = rows.last().is_some_and(|row| {
            let (start, end, _) = spans[row[0]];
            center(i) >= start && center(i) <= end
        });
        match rows.last_mut() {
            Some(row) if same_row => row.push(i),
            _ => rows.push(vec![i]),
        }
    }
    for row in &mut rows {
        row.sort_by(|&a, &b| spans[a].2.total_cmp(&spans[b].2).then(a.cmp(&b)));
    }
    rows.into_iter().flatten().collect()
}

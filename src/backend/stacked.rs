//! Split a detected box that holds several lines of text.
//!
//! Where lines stand close together, as in a page header, the detector may
//! join them. The recognizer reads one line, so such a box gives nothing or
//! a few wrong characters.

use super::RgbImage;
use crate::Quad;

/// Only a box at least this many times as high as the usual line is split.
const TALL: f64 = 1.9;
/// Only a box at least this many times as wide as high is split. Others may be
/// vertical text, a seal or a large character.
const WIDE: f64 = 3.0;
/// Lines in the box are between these heights, in usual lines. A box that
/// falls apart otherwise, such as a picture, stays whole.
const LINE: std::ops::RangeInclusive<f64> = 0.4..=1.5;

/// A row between two lines has at most this share of the ink of the fullest
/// row.
const GAP: f64 = 0.03;

/// Runs of `true` as `(start, end)`.
fn runs(filled: impl Iterator<Item = bool>) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for (i, filled) in filled.enumerate() {
        match out.last_mut() {
            Some(run) if open && filled => run.1 = i + 1,
            _ if filled => out.push((i, i + 1)),
            _ => {}
        }
        open = filled;
    }
    out
}

/// The boxes with their scores. The lines of a box take over its score.
pub(super) fn split_stacked(image: RgbImage, quads: Vec<(Quad, f32)>) -> Vec<(Quad, f32)> {
    let mut heights: Vec<f64> = quads
        .iter()
        .map(|q| &q.0)
        .filter(|q| q.width() > q.height())
        .map(Quad::height)
        .collect();
    heights.sort_by(f64::total_cmp);
    let Some(&usual) = heights.get(heights.len() / 2) else {
        return quads;
    };
    let tall = |q: &Quad| q.height() >= TALL * usual && q.width() >= WIDE * q.height();
    if !quads.iter().any(|q| tall(&q.0)) {
        return quads;
    }
    let mut held: Vec<Bounds> = quads
        .iter()
        .map(|q| &q.0)
        .filter(|q| !tall(q))
        .map(Quad::bounds)
        .collect();
    let mut out = Vec::with_capacity(quads.len());
    for (quad, score) in &quads {
        match tall(quad).then(|| lines(image, quad, usual)).flatten() {
            Some(lines) => {
                let new: Vec<Quad> = lines.iter().filter_map(|&l| uncovered(l, &held)).collect();
                // Tall boxes can overlap each other.
                held.extend(new.iter().map(Quad::bounds));
                out.extend(new.into_iter().map(|q| (q, *score)));
            }
            None => out.push((*quad, *score)),
        }
    }
    out
}

type Bounds = (f64, f64, f64, f64);

/// The lines in the box, or `None` if it does not clearly hold several.
fn lines(image: RgbImage, quad: &Quad, usual: f64) -> Option<Vec<Bounds>> {
    let (l, t, r, b) = quad.bounds();
    let clamp = |v: f64, max: usize| (v.max(0.0) as usize).min(max);
    let (x0, x1) = (clamp(l, image.width), clamp(r.ceil(), image.width));
    let (y0, y1) = (clamp(t, image.height), clamp(b.ceil(), image.height));
    let dark = |x: usize, y: usize| {
        let p = (y * image.width + x) * 3;
        let sum: u32 = image.data[p..p + 3].iter().map(|&v| u32::from(v)).sum();
        sum < 3 * 160
    };
    // Vertical ruling lines join all rows, so they do not count.
    let columns: Vec<usize> = (x0..x1)
        .filter(|&x| (y0..y1).filter(|&y| dark(x, y)).count() * 10 < (y1 - y0) * 9)
        .collect();
    let ink: Vec<usize> = (y0..y1)
        .map(|y| columns.iter().filter(|&&x| dark(x, y)).count())
        .collect();
    // Parentheses and letters such as "g" reach a little into the gaps.
    let gap = (GAP * ink.iter().max().copied()? as f64) as usize;
    let rows = runs(ink.into_iter().map(|n| n > gap));
    let high = |&(from, to): &(usize, usize)| (to - from) as f64 / usual;
    let last = rows.len().checked_sub(1)?;
    // Specks at the edges belong to the lines above and below the box.
    let rows: Vec<(usize, usize)> = rows
        .iter()
        .enumerate()
        .filter(|&(i, row)| (i != 0 && i != last) || high(row) >= *LINE.start())
        .map(|(_, &row)| row)
        .collect();
    if rows.len() < 2 || !rows.iter().all(|row| LINE.contains(&high(row))) {
        return None;
    }
    let found = rows.iter().filter_map(|&(from, to)| {
        let (top, bottom) = (y0 + from, y0 + to);
        let inked = |x: &&usize| (top..bottom).any(|y| dark(**x, y));
        let left = *columns.iter().find(inked)?;
        let right = *columns.iter().rev().find(inked)? + 1;
        let pad = 0.1 * (bottom - top) as f64;
        Some((
            (left as f64 - pad).max(0.0),
            (top as f64 - pad).max(0.0),
            (right as f64 + pad).min(image.width as f64),
            (bottom as f64 + pad).min(image.height as f64),
        ))
    });
    Some(found.collect())
}

/// The line without the ends that other boxes already hold.
fn uncovered(line: Bounds, held: &[Bounds]) -> Option<Quad> {
    let (mut l, t, mut r, b) = line;
    let height = b - t;
    for &(ol, ot, or, ob) in held {
        if b.min(ob) - t.max(ot) < 0.5 * height {
            continue;
        }
        if ol <= l + height && or > l {
            l = or;
        } else if or >= r - height && ol < r {
            r = ol;
        }
    }
    (r - l > height).then(|| Quad::from_rect(l, t, r - l, height))
}

#[cfg(test)]
mod tests {
    use super::{split_stacked, RgbImage};
    use crate::Quad;

    /// A white page with black rectangles `(left, top, width, height)`.
    fn page(blocks: &[(usize, usize, usize, usize)]) -> Vec<u8> {
        let mut data = vec![255; 400 * 200 * 3];
        for &(l, t, w, h) in blocks {
            for y in t..t + h {
                data[(y * 400 + l) * 3..][..w * 3].fill(0);
            }
        }
        data
    }

    fn split(blocks: &[(usize, usize, usize, usize)], quads: &[Quad]) -> Vec<Quad> {
        let data = page(blocks);
        let image = RgbImage {
            data: &data,
            width: 400,
            height: 200,
        };
        let quads = quads.iter().map(|&q| (q, 0.5)).collect();
        let out = split_stacked(image, quads);
        assert!(out.iter().all(|q| q.1 == 0.5));
        out.into_iter().map(|q| q.0).collect()
    }

    #[test]
    fn joined_lines_are_split_and_lines_found_twice_are_dropped() {
        let normal = [120.0, 140.0, 160.0].map(|y| Quad::from_rect(10.0, y, 200.0, 20.0));
        let tall = Quad::from_rect(10.0, 5.0, 300.0, 75.0);
        // The first line has a box of its own, for its start only.
        let own = Quad::from_rect(10.0, 8.0, 100.0, 18.0);
        let blocks = [
            (12, 10, 280, 14),
            (12, 34, 280, 14),
            (12, 58, 280, 14),
            // A ruling line along the box.
            (305, 0, 1, 90),
        ];
        let mut quads = vec![tall, own];
        quads.extend(normal);
        let out = split(&blocks, &quads);
        assert_eq!(out.len(), 7);
        let (l, t, r, b) = out[0].bounds();
        assert!(l == 110.0 && t < 10.0 && r > 290.0 && b < 34.0);

        // The same lines in a second tall box are not read twice.
        quads.push(Quad::from_rect(8.0, 4.0, 306.0, 77.0));
        assert_eq!(split(&blocks, &quads).len(), 7);

        // Large text without a gap stays whole, as does a page without it.
        let title = [(12, 10, 280, 60)];
        assert_eq!(split(&title, &quads), quads);
        assert_eq!(split(&title, &normal), normal);
        assert_eq!(split(&title, &[]), []);
    }
}

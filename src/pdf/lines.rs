//! Stored text put back into lines by where it is drawn. Many PDFs draw one
//! glyph or word at a time, which the plain extraction splits apart.

use lopdf::content::Content;
use lopdf::{Document, Object, ObjectId};

/// 2x3 matrix `[a, b, c, d, e, f]` of PDF content streams.
type Matrix = [f64; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` applied first, then `n`.
fn then(m: Matrix, n: Matrix) -> Matrix {
    let [a, b, c, d, e, f] = m;
    let [p, q, r, s, t, u] = n;
    [
        a * p + b * r,
        a * q + b * s,
        c * p + d * r,
        c * q + d * s,
        e * p + f * r + t,
        e * q + f * s + u,
    ]
}

fn numbers(operands: &[Object]) -> Vec<f64> {
    operands.iter().filter_map(super::number).collect()
}

/// Rough width in ems: glyph widths are not read from the font.
fn ems(text: &str) -> f64 {
    text.chars()
        .map(|c| if c.is_ascii() { 0.5 } else { 1.0 })
        .sum()
}

#[derive(Default)]
struct Lines {
    text: String,
    /// Baseline height, end of the last run and its size.
    last: Option<(f64, f64, f64)>,
}

impl Lines {
    fn add(&mut self, run: &str, x: f64, y: f64, size: f64) {
        if let Some((last_y, end, last_size)) = self.last {
            let unit = size.min(last_size);
            if (y - last_y).abs() > 0.5 * unit || x < end - 2.0 * unit {
                self.text.push('\n');
            } else if x > end + 0.6 * unit && !self.text.ends_with(' ') {
                self.text.push(' ');
            }
        }
        self.text.push_str(run);
        self.last = Some((y, x + ems(run) * size, size));
    }
}

/// `None` if the page cannot be decoded.
pub(super) fn page_lines(doc: &Document, page: ObjectId) -> Option<String> {
    let encodings: std::collections::BTreeMap<Vec<u8>, lopdf::Encoding> = doc
        .get_page_fonts(page)
        .ok()?
        .into_iter()
        .filter_map(|(name, font)| Some((name, font.get_font_encoding(doc).ok()?)))
        .collect();
    let content = Content::decode(&doc.get_page_content(page).ok()?).ok()?;
    let mut out = Lines::default();
    let mut runs: Vec<(f64, f64, f64, String)> = Vec::new();
    let (mut ctm, mut stack) = (IDENTITY, Vec::new());
    let (mut line_start, mut position) = (IDENTITY, IDENTITY);
    let (mut encoding, mut font_size, mut leading) = (None, 1.0, 0.0);
    for op in &content.operations {
        let n = numbers(&op.operands);
        match (op.operator.as_str(), n.as_slice()) {
            ("q", _) => stack.push(ctm),
            ("Q", _) => ctm = stack.pop().unwrap_or(ctm),
            ("cm", &[a, b, c, d, e, f]) => ctm = then([a, b, c, d, e, f], ctm),
            ("BT", _) => (line_start, position) = (IDENTITY, IDENTITY),
            ("Tf", &[size]) => {
                font_size = size;
                encoding = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|name| encodings.get(name));
            }
            ("TL", &[l]) => leading = l,
            ("Tm", &[a, b, c, d, e, f]) => {
                line_start = [a, b, c, d, e, f];
                position = line_start;
            }
            ("Td" | "TD", &[x, y]) => {
                if op.operator == "TD" {
                    leading = -y;
                }
                line_start = then([1.0, 0.0, 0.0, 1.0, x, y], line_start);
                position = line_start;
            }
            ("T*", _) => {
                line_start = then([1.0, 0.0, 0.0, 1.0, 0.0, -leading], line_start);
                position = line_start;
            }
            ("Tj" | "TJ" | "'" | "\"", _) => {
                if matches!(op.operator.as_str(), "'" | "\"") {
                    line_start = then([1.0, 0.0, 0.0, 1.0, 0.0, -leading], line_start);
                    position = line_start;
                }
                let Some(encoding) = encoding else { continue };
                let mut run = String::new();
                for operand in &op.operands {
                    let parts = match operand {
                        Object::Array(a) => a.as_slice(),
                        one => std::slice::from_ref(one),
                    };
                    for part in parts {
                        if let Object::String(bytes, _) = part {
                            run.push_str(&Document::decode_text(encoding, bytes).ok()?);
                        }
                    }
                }
                let at = then(position, ctm);
                let size = (font_size * at[2].hypot(at[3])).abs().max(1.0);
                if !run.is_empty() {
                    runs.push((at[5], at[4], size, run.clone()));
                }
                // Advance, so that runs without a new position stay in order.
                position = then([1.0, 0.0, 0.0, 1.0, ems(&run) * font_size, 0.0], position);
            }
            _ => {}
        }
    }
    runs.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Runs on one baseline, within half a size, are read left to right.
    let mut i = 0;
    while i < runs.len() {
        let mut j = i + 1;
        while j < runs.len() && runs[i].0 - runs[j].0 <= 0.5 * runs[i].2 {
            j += 1;
        }
        runs[i..j].sort_by(|a, b| a.1.total_cmp(&b.1));
        for (y, x, size, run) in &runs[i..j] {
            out.add(run, *x, *y, *size);
        }
        i = j;
    }
    let lines: Vec<&str> = out
        .text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    Some(lines.join("\n"))
}

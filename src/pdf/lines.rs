//! Stored text put back into lines by where it is drawn. Many PDFs draw one
//! glyph or word at a time, which the plain extraction splits apart.

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use mojifolia_forms::{Piece, Rect};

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

/// Whether `text` ends with a small note mark such as "※1,2" and what follows
/// is larger. Without a space "※1,2" and "1,259" would become one number.
fn note_mark(text: &str, size: f64, next: f64) -> bool {
    let number = |c: char| c.is_numeric() || matches!(c, ',' | '，' | '、');
    next > 1.2 * size && text.trim_end_matches(number).ends_with('※')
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
            } else if (x > end + 0.6 * unit || note_mark(&self.text, last_size, size))
                && !self.text.ends_with(' ')
            {
                self.text.push(' ');
            }
        }
        self.text.push_str(run);
        self.last = Some((y, x + ems(run) * size, size));
    }
}

/// Runs on one baseline that are close enough to be one piece of text. `top`
/// is the height of the page, so that y points downwards.
fn pieces(runs: &[(f64, f64, f64, String)], page: u32, top: f64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    // Baseline and size of the last piece.
    let mut last = (0.0, 0.0);
    for (y, x, size, run) in runs {
        let right = x + ems(run) * size;
        let rect = Rect::new(*x, top - y - 0.85 * size, right, top - y + 0.15 * size);
        match out.last_mut() {
            Some(piece)
                if (y - last.0).abs() <= 0.5 * f64::min(*size, last.1)
                    && *x - piece.rect.right < 0.8 * size
                    && *x > piece.rect.right - 2.0 * size =>
            {
                if *x - piece.rect.right > 0.3 * size || note_mark(&piece.text, last.1, *size) {
                    piece.text.push(' ');
                }
                piece.text.push_str(run);
                piece.rect.right = piece.rect.right.max(right);
            }
            _ => out.push(Piece::new(page, rect, run.clone())),
        }
        last = (*y, *size);
    }
    out
}

/// A run of text as `(baseline, x, size, text)`.
type Run = (f64, f64, f64, String);

/// Forms may draw forms. Deeper than this is not followed, and neither are
/// more forms than this on one page.
const FORM_DEPTH: u8 = 8;
const FORMS: u32 = 1000;

/// Fonts by name, ready for decoding.
fn prepared(fonts: Vec<(Vec<u8>, &Dictionary)>) -> BTreeMap<Vec<u8>, Dictionary> {
    // The glyph names of a Type 3 font, as browsers write for bold text they
    // make themselves, say nothing: only `ToUnicode` does. The PDF library
    // reads the encoding first, so it is taken away.
    fonts
        .into_iter()
        .map(|(name, font)| {
            let mut font = font.clone();
            let type3 = font
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|name| name == b"Type3");
            if type3 && font.has(b"ToUnicode") {
                font.remove(b"Encoding");
            }
            (name, font)
        })
        .collect()
}

fn dictionary<'a>(doc: &'a Document, from: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    let value = from.get(key).ok()?;
    doc.dereference(value).ok()?.1.as_dict().ok()
}

/// The text found so far, that of the page apart from that of its forms.
#[derive(Default)]
struct Found {
    own: Vec<Run>,
    drawn: Vec<Run>,
    forms: u32,
}

/// What one content stream is drawn with.
struct Canvas<'a> {
    fonts: BTreeMap<Vec<u8>, Dictionary>,
    resources: Option<&'a Dictionary>,
}

/// The text runs of a content stream and of the forms it draws.
fn walk(
    doc: &Document,
    content: &[u8],
    canvas: &Canvas,
    mut ctm: Matrix,
    depth: u8,
    found: &mut Found,
) -> Option<()> {
    let encodings: BTreeMap<&[u8], lopdf::Encoding> = canvas
        .fonts
        .iter()
        .filter_map(|(name, font)| Some((name.as_slice(), font.get_font_encoding(doc).ok()?)))
        .collect();
    let content = Content::decode(content).ok()?;
    let mut stack = Vec::new();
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
            ("Do", _) => {
                let name = op.operands.first().and_then(|o| o.as_name().ok());
                if depth < FORM_DEPTH && found.forms < FORMS {
                    found.forms += 1;
                    // A form that cannot be read is left out, not the page.
                    let _ = name.and_then(|name| draw_form(doc, canvas, name, ctm, depth, found));
                }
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
                    let runs = if depth == 0 {
                        &mut found.own
                    } else {
                        &mut found.drawn
                    };
                    runs.push((at[5], at[4], size, run.clone()));
                }
                // Advance, so that runs without a new position stay in order.
                position = then([1.0, 0.0, 0.0, 1.0, ems(&run) * font_size, 0.0], position);
            }
            _ => {}
        }
    }
    Some(())
}

/// The text of the form XObject `name`. Images have none.
fn draw_form(
    doc: &Document,
    canvas: &Canvas,
    name: &[u8],
    ctm: Matrix,
    depth: u8,
    found: &mut Found,
) -> Option<()> {
    let xobjects = dictionary(doc, canvas.resources?, b"XObject")?;
    let form = doc
        .dereference(xobjects.get(name).ok()?)
        .ok()?
        .1
        .as_stream()
        .ok()?;
    if form.dict.get(b"Subtype").and_then(Object::as_name).ok()? != b"Form" {
        return None;
    }
    let matrix = form
        .dict
        .get(b"Matrix")
        .and_then(Object::as_array)
        .map(|a| numbers(a));
    let ctm = match matrix.as_deref() {
        Ok(&[a, b, c, d, e, f]) => then([a, b, c, d, e, f], ctm),
        _ => ctm,
    };
    // A form without resources of its own uses those around it.
    let resources = dictionary(doc, &form.dict, b"Resources").or(canvas.resources);
    let fonts = resources
        .and_then(|r| dictionary(doc, r, b"Font"))
        .map_or_else(Vec::new, |fonts| {
            fonts
                .iter()
                .filter_map(|(name, font)| {
                    let font = doc.dereference(font).ok()?.1.as_dict().ok()?;
                    Some((name.clone(), font))
                })
                .collect()
        });
    let canvas = Canvas {
        fonts: prepared(fonts),
        resources,
    };
    let content = form
        .decompressed_content()
        .unwrap_or_else(|_| form.content.clone());
    walk(doc, &content, &canvas, ctm, depth + 1, found)
}

/// The text of a page as lines, and as runs with positions. `None` if the page
/// cannot be decoded.
pub(super) fn page_lines(
    doc: &Document,
    page: ObjectId,
    number: u32,
    height: f64,
) -> Option<(String, Vec<Piece>)> {
    // Resources may come from a parent of the page.
    let resources = super::inherited(doc, page, b"Resources").and_then(|r| r.as_dict().ok());
    let canvas = Canvas {
        fonts: prepared(doc.get_page_fonts(page).ok()?.into_iter().collect()),
        resources,
    };
    let content = doc.get_page_content(page).ok()?;
    let mut found = Found::default();
    walk(doc, &content, &canvas, IDENTITY, 0, &mut found)?;
    let Found {
        own: mut runs,
        mut drawn,
        ..
    } = found;
    // Text in forms is read when it is most of the page, as on a page that is
    // one form. A little of it is a stamp or watermark, which would break the
    // lines of the page apart.
    let length = |runs: &[Run]| runs.iter().map(|r| r.3.chars().count()).sum::<usize>();
    if length(&drawn) > length(&runs) {
        runs.append(&mut drawn);
    }
    let mut out = Lines::default();
    runs.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Runs on one baseline, within half a size, are read left to right.
    let mut ordered = Vec::with_capacity(runs.len());
    let mut i = 0;
    while i < runs.len() {
        let mut j = i + 1;
        while j < runs.len() && runs[i].0 - runs[j].0 <= 0.5 * runs[i].2 {
            j += 1;
        }
        runs[i..j].sort_by(|a, b| a.1.total_cmp(&b.1));
        for (y, x, size, run) in &runs[i..j] {
            out.add(run, *x, *y, *size);
            ordered.push((*y, *x, *size, run.clone()));
        }
        i = j;
    }
    let lines: Vec<&str> = out
        .text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    Some((lines.join("\n"), pieces(&ordered, number, height)))
}

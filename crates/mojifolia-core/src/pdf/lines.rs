//! Stored text put back into lines by where it is drawn. Many PDFs draw one
//! glyph or word at a time, which the plain extraction splits apart.

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};
use mojifolia_forms::{Piece, Rect};

use super::cmap::CMap;
use super::dictionary;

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

/// Rough width in ems, for a font that does not state the widths of its glyphs.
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
    fn add(&mut self, run: &Run) {
        let &Run { x, y, size, .. } = run;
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
        self.text.push_str(&run.text);
        self.last = Some((y, x + run.width, size));
    }
}

/// Runs on one baseline that are close enough to be one piece of text. `top`
/// is the height of the page, so that y points downwards.
fn pieces(runs: &[Run], page: u32, top: f64) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    // Baseline and size of the last piece.
    let mut last = (0.0, 0.0);
    for run in runs {
        let Run { y, x, size, .. } = run;
        let right = x + run.width;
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
                piece.text.push_str(&run.text);
                piece.rect.right = piece.rect.right.max(right);
            }
            _ => out.push(Piece::new(page, rect, run.text.clone())),
        }
        last = (*y, *size);
    }
    out
}

/// A run of text. `y` is its baseline.
#[derive(Clone)]
struct Run {
    y: f64,
    x: f64,
    size: f64,
    width: f64,
    text: String,
}

/// A gap in ems inside one string operator that parts two columns. Smaller
/// ones are kerning and justified text.
const COLUMN_GAP: f64 = 0.6;

/// Forms may draw forms. Deeper than this is not followed, and neither are
/// more forms than this on one page.
const FORM_DEPTH: u8 = 8;
const FORMS: u32 = 1000;

/// Widths of glyphs in thousandths of an em, by code.
enum Widths {
    /// One byte per code: the first code and the widths from there.
    Simple(i64, Vec<f64>),
    /// Two bytes per code, and the width of the codes not listed.
    Composite(BTreeMap<i64, f64>, f64),
    Unknown,
}

impl Widths {
    fn of(doc: &Document, font: &Dictionary) -> Self {
        let get = |from: &Dictionary, key: &[u8]| -> Option<Object> {
            super::resolve(doc, from.get(key).ok()?).cloned()
        };
        let is = |font: &Dictionary, key: &[u8], value: &[u8]| {
            font.get(key)
                .and_then(Object::as_name)
                .is_ok_and(|n| n == value)
        };
        if !super::is_composite(font) {
            // The glyphs of a Type 3 font have a scale of their own.
            let widths = get(font, b"Widths").filter(|_| !is(font, b"Subtype", b"Type3"));
            return match (get(font, b"FirstChar"), widths) {
                (Some(Object::Integer(first)), Some(Object::Array(widths))) => {
                    let width = |o| super::resolve(doc, o).and_then(super::number);
                    let widths = widths.iter().map(|o| width(o).unwrap_or(0.0));
                    Self::Simple(first, widths.collect())
                }
                _ => Self::Unknown,
            };
        }
        // Elsewhere the codes are not the numbers that the widths are for.
        let identity = is(font, b"Encoding", b"Identity-H") || !font.has(b"Encoding");
        let Some(descendant) = get(font, b"DescendantFonts")
            .filter(|_| identity)
            .and_then(|o| {
                super::resolve(doc, o.as_array().ok()?.first()?)?
                    .as_dict()
                    .ok()
                    .cloned()
            })
        else {
            return Self::Unknown;
        };
        let default = get(&descendant, b"DW").and_then(|o| super::number(&o));
        let mut widths = BTreeMap::new();
        let listed = get(&descendant, b"W");
        let listed = listed.as_ref().and_then(|o| o.as_array().ok());
        let mut items = listed
            .into_iter()
            .flatten()
            .filter_map(|o| super::resolve(doc, o));
        while let (Some(&Object::Integer(first)), Some(next)) = (items.next(), items.next()) {
            match next {
                Object::Array(each) => {
                    let each = each
                        .iter()
                        .filter_map(|o| super::number(super::resolve(doc, o)?));
                    widths.extend((first..).zip(each));
                }
                &Object::Integer(last) => {
                    let Some(width) = items.next().and_then(super::number) else {
                        break;
                    };
                    let last = last.min(0xffff);
                    widths.extend((first.max(0)..=last).map(|code| (code, width)));
                }
                _ => break,
            }
        }
        Self::Composite(widths, default.unwrap_or(1000.0))
    }

    /// Number of codes in a string and their width in ems together.
    fn measure(&self, bytes: &[u8], text: &str) -> (f64, f64) {
        let (codes, width) = match self {
            Self::Simple(first, widths) => {
                let width = |&b: &u8| {
                    let at = usize::try_from(i64::from(b) - first).ok()?;
                    widths.get(at).copied()
                };
                (bytes.len(), bytes.iter().filter_map(width).sum::<f64>())
            }
            Self::Composite(widths, default) => {
                let codes = bytes
                    .chunks(2)
                    .map(|c| c.iter().fold(0, |v, &b| v << 8 | i64::from(b)));
                let width = codes
                    .map(|c| widths.get(&c).copied().unwrap_or(*default))
                    .sum();
                (bytes.len().div_ceil(2), width)
            }
            Self::Unknown => (text.chars().count(), 0.0),
        };
        if width > 0.0 {
            (codes as f64, width / 1000.0)
        } else {
            (codes as f64, ems(text))
        }
    }
}

/// How the strings of a font are decoded.
enum Decoder<'a> {
    Map(CMap),
    Library(lopdf::Encoding<'a>),
    /// The font does not say what its codes, of so many bytes, mean.
    Unknown {
        code: usize,
    },
}

impl<'a> Decoder<'a> {
    fn of(doc: &'a Document, font: &'a Dictionary) -> Self {
        // Left only where the map decides. See `load_to_read`.
        let map = font
            .get(b"ToUnicode")
            .ok()
            .filter(|_| !font.has(b"Encoding"))
            .and_then(|o| super::resolve(doc, o))
            .and_then(|o| o.as_stream().ok())
            .map(|s| CMap::parse(&s.content));
        match map {
            Some(map) => Self::Map(map),
            None => super::font_encoding(doc, font).map_or(
                Self::Unknown {
                    code: 1 + usize::from(super::is_composite(font)),
                },
                Self::Library,
            ),
        }
    }

    fn text(&self, bytes: &[u8]) -> Option<String> {
        match self {
            Self::Map(map) => Some(map.decode(bytes)),
            Self::Library(encoding) => Document::decode_text(encoding, bytes).ok(),
            Self::Unknown { code } => Some("\u{fffd}".repeat(bytes.len().div_ceil(*code))),
        }
    }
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
    fonts: BTreeMap<Vec<u8>, &'a Dictionary>,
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
    let encodings: BTreeMap<&[u8], (Decoder, Widths)> = canvas
        .fonts
        .iter()
        .map(|(name, font)| {
            (
                name.as_slice(),
                (Decoder::of(doc, font), Widths::of(doc, font)),
            )
        })
        .collect();
    let content = Content::decode(content).ok()?;
    let mut stack = Vec::new();
    let (mut line_start, mut position) = (IDENTITY, IDENTITY);
    let (mut encoding, mut font_size, mut leading) = (None, 1.0, 0.0);
    // Extra space after each glyph, and horizontal scale.
    let (mut spacing, mut stretch) = (0.0, 1.0);
    for op in &content.operations {
        let n = numbers(&op.operands);
        match (op.operator.as_str(), n.as_slice()) {
            ("q", _) => stack.push((ctm, encoding, font_size, leading, spacing, stretch)),
            ("Q", _) => {
                if let Some(state) = stack.pop() {
                    (ctm, encoding, font_size, leading, spacing, stretch) = state;
                }
            }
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
            ("Tc", &[space]) => spacing = space,
            ("Tz", &[percent]) if percent > 0.0 => stretch = percent / 100.0,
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
                let Some((decoder, widths)) = encoding else {
                    continue;
                };
                let runs = if depth == 0 {
                    &mut found.own
                } else {
                    &mut found.drawn
                };
                let mut text = String::new();
                // Width up to here, and up to the end of the last glyph.
                let (mut width, mut end) = (0.0, 0.0);
                // Put the text so far on the page and move behind it.
                let mut place = |text: &mut String, end: f64, next: f64| {
                    let at = then(position, ctm);
                    let size = (font_size * at[2].hypot(at[3])).abs().max(1.0);
                    if !text.is_empty() {
                        runs.push(Run {
                            y: at[5],
                            x: at[4],
                            size,
                            width: end * at[0].hypot(at[1]),
                            text: std::mem::take(text),
                        });
                    }
                    position = then([1.0, 0.0, 0.0, 1.0, next, 0.0], position);
                };
                for operand in &op.operands {
                    let parts = match operand {
                        Object::Array(a) => a.as_slice(),
                        one => std::slice::from_ref(one),
                    };
                    for part in parts {
                        if let Object::String(bytes, _) = part {
                            let read = decoder.text(bytes)?;
                            let (codes, ems) = widths.measure(bytes, &read);
                            width += (ems * font_size + codes * spacing) * stretch;
                            text.push_str(&read);
                            end = width;
                        } else if let (Some(back), "TJ") =
                            (super::number(part), op.operator.as_str())
                        {
                            let gap = -back / 1000.0 * font_size * stretch;
                            if -back / 1000.0 >= COLUMN_GAP {
                                place(&mut text, end, width + gap);
                                (width, end) = (0.0, 0.0);
                            } else {
                                width += gap;
                            }
                        }
                    }
                }
                place(&mut text, end, width);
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
        .map_or_else(BTreeMap::new, |fonts| {
            fonts
                .iter()
                .filter_map(|(name, font)| {
                    let font = doc.dereference(font).ok()?.1.as_dict().ok()?;
                    Some((name.clone(), font))
                })
                .collect()
        });
    let canvas = Canvas { fonts, resources };
    let content = form
        .decompressed_content()
        .unwrap_or_else(|_| form.content.clone());
    walk(doc, &content, &canvas, ctm, depth + 1, found)
}

/// The stored text of a page.
pub(crate) struct PageLines {
    /// Lines from top to bottom.
    pub text: String,
    /// Runs with their positions.
    pub pieces: Vec<Piece>,
    /// Lines in the order of the content stream.
    pub as_stored: String,
}

fn joined(runs: impl Iterator<Item = Run>) -> String {
    let mut out = Lines::default();
    runs.for_each(|run| out.add(&run));
    let lines = out.text.lines().map(str::trim);
    lines
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text of a page, or `None` if it cannot be decoded.
pub(super) fn page_lines(
    doc: &Document,
    page: ObjectId,
    number: u32,
    height: f64,
) -> Option<PageLines> {
    // Resources may come from a parent of the page.
    let resources = super::inherited(doc, page, b"Resources").and_then(|r| r.as_dict().ok());
    let canvas = Canvas {
        fonts: doc.get_page_fonts(page).ok()?,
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
    let length = |runs: &[Run]| runs.iter().map(|r| r.text.chars().count()).sum::<usize>();
    if length(&drawn) > length(&runs) {
        runs.append(&mut drawn);
    }
    let as_stored = joined(runs.iter().cloned());
    runs.sort_by(|a, b| b.y.total_cmp(&a.y));
    // Runs on one baseline, within half a size, are read left to right.
    let mut ordered = Vec::with_capacity(runs.len());
    let mut i = 0;
    while i < runs.len() {
        let mut j = i + 1;
        while j < runs.len() && runs[i].y - runs[j].y <= 0.5 * runs[i].size {
            j += 1;
        }
        runs[i..j].sort_by(|a, b| a.x.total_cmp(&b.x));
        for k in i..j {
            let run = &runs[k];
            // Bold made by drawing a run again with a small shift.
            let again = |r: &Run| r.text == run.text && (run.x - r.x).abs() < 0.15 * run.size;
            if runs[i..k].iter().rev().take(8).any(again) {
                continue;
            }
            ordered.push(run.clone());
        }
        i = j;
    }
    Some(PageLines {
        pieces: pieces(&ordered, number, height),
        text: joined(ordered.into_iter()),
        as_stored,
    })
}

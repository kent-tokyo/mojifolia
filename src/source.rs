//! Engine-neutral recognition results and the only path that builds a [`Page`].

use serde::Deserialize;

use crate::layout::{analyze, Item};
use crate::table::{self, Rules};
use crate::{
    Attachment, Candidate, CharSpan, Direction, Error, Language, Line, LineStatus, Page,
    PageStatus, Point, Quad, Score, Transform, SCHEMA_VERSION,
};

/// One detected line as reported by a recognizer.
#[derive(Clone, Debug)]
pub struct RecognizedLine {
    pub quad: Quad,
    pub direction: Direction,
    pub text: String,
    pub language: Language,
    pub status: LineStatus,
    pub score: Option<Score>,
    pub chars: Vec<CharSpan>,
    pub candidates: Vec<Candidate>,
}

impl RecognizedLine {
    /// A line with text only. Empty text gives [`LineStatus::Empty`].
    pub fn text(quad: Quad, text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            quad,
            direction: Direction::of(&quad),
            status: if text.is_empty() {
                LineStatus::Empty
            } else {
                LineStatus::Recognized
            },
            text,
            language: Language::Undetermined,
            score: None,
            chars: Vec::new(),
            candidates: Vec::new(),
        }
    }
}

/// Assign reading order, roles and stable ids. No line is dropped.
pub fn build_page(width: u32, height: u32, lines: Vec<RecognizedLine>) -> Page {
    build_page_in(width, height, lines, Transform::IDENTITY)
}

/// Like [`build_page`], analyzing the layout after `to_layout` (page rotation
/// or skew correction). Line coordinates are kept as given.
pub fn build_page_in(
    width: u32,
    height: u32,
    lines: Vec<RecognizedLine>,
    to_layout: Transform,
) -> Page {
    build_page_with_rules(width, height, lines, to_layout, &Rules::default())
}

/// Like [`build_page_in`], also reading ruled tables cell by cell. `rules`
/// come from [`crate::table::find_rules`] and are in the coordinates of the
/// lines; they are ignored on a turned or deskewed layout.
pub fn build_page_with_rules(
    width: u32,
    height: u32,
    lines: Vec<RecognizedLine>,
    to_layout: Transform,
    rules: &Rules,
) -> Page {
    let items: Vec<Item> = lines
        .iter()
        .map(|l| Item {
            quad: to_layout.apply_quad(l.quad),
            direction: l.direction,
            text: &l.text,
        })
        .collect();
    let none = Rules::default();
    let rules = if to_layout == Transform::IDENTITY {
        rules
    } else {
        &none
    };
    let layout = analyze(&items, rules);
    let mut ids = vec![String::new(); lines.len()];
    for (rank, &i) in layout.order.iter().enumerate() {
        ids[i] = format!("p1-l{:04}", rank + 1);
    }
    let attachments: Vec<Option<Attachment>> = (0..lines.len())
        .map(|i| {
            let parent = layout.parents[i]?;
            let (start, end) = base_range(&lines[parent], &items[i], &items[parent], to_layout);
            Some(Attachment {
                line_id: ids[parent].clone(),
                start,
                end,
            })
        })
        .collect();

    let mut slots: Vec<Option<(RecognizedLine, Option<Attachment>)>> =
        lines.into_iter().zip(attachments).map(Some).collect();
    let lines: Vec<Line> = layout
        .order
        .iter()
        .enumerate()
        .filter_map(|(rank, &i)| slots[i].take().map(|slot| (rank, i, slot)))
        .map(|(rank, i, (l, parent))| Line {
            id: ids[i].clone(),
            quad: l.quad,
            direction: l.direction,
            reading_order: rank,
            role: layout.roles[i],
            parent,
            text: l.text,
            language: l.language,
            status: l.status,
            score: l.score,
            chars: l.chars,
            candidates: l.candidates,
            flags: Vec::new(),
        })
        .collect();

    let recognized = lines
        .iter()
        .filter(|l| l.status == LineStatus::Recognized)
        .count();
    let status = match (lines.len(), recognized) {
        (0, _) => PageStatus::Blank,
        (_, 0) => PageStatus::Failed,
        (n, r) if n == r => PageStatus::Ok,
        _ => PageStatus::Partial,
    };
    Page {
        schema_version: SCHEMA_VERSION.into(),
        page_number: 1,
        width,
        height,
        status,
        models: Vec::new(),
        warnings: Vec::new(),
        transforms: Vec::new(),
        lines,
        tables: Vec::new(),
    }
}

#[derive(Deserialize)]
struct LegacyPage {
    image_width: u32,
    image_height: u32,
    paragraphs: Vec<LegacyParagraph>,
}

#[derive(Deserialize)]
struct LegacyParagraph {
    lines: Vec<LegacyLine>,
}

#[derive(Deserialize)]
struct LegacyLine {
    text: String,
    vertices: [[f64; 2]; 4],
}

/// Byte range of the base characters under an annotation. Without character
/// positions, or if none fall under it, the whole line.
fn base_range(
    base: &RecognizedLine,
    ruby: &Item,
    base_item: &Item,
    to_layout: Transform,
) -> (usize, usize) {
    let along = |q: Quad| {
        let (l, t, r, b) = q.bounds();
        match base_item.direction {
            Direction::Horizontal => (l, r),
            Direction::Vertical => (t, b),
        }
    };
    let (from, to) = along(ruby.quad);
    let mut covered = base.chars.iter().filter(|c| {
        // The span starts where the recognizer emitted the character, which is
        // close to the middle of the glyph.
        let (emitted, _) = along(to_layout.apply_quad(c.quad));
        (from..=to).contains(&emitted)
    });
    match covered.next() {
        Some(first) => (
            first.start,
            covered.next_back().map_or(first.end, |c| c.end),
        ),
        None => (0, base.text.len()),
    }
}

/// Convert the JSON written by `ocrs-cjk --json`, for comparison.
pub fn from_ocrs_cjk_json(json: &str) -> Result<Page, Error> {
    let legacy: LegacyPage =
        serde_json::from_str(json).map_err(|e| Error::InvalidDocument(e.to_string()))?;
    let lines = legacy
        .paragraphs
        .into_iter()
        .flat_map(|p| p.lines)
        .map(|l| {
            // The old corner order depends on the detector, so use the bounds.
            let q = Quad(l.vertices.map(|[x, y]| Point { x, y }));
            let (left, top, right, bottom) = q.bounds();
            RecognizedLine::text(
                Quad::from_rect(left, top, right - left, bottom - top),
                l.text,
            )
        })
        .collect();
    Ok(build_page(legacy.image_width, legacy.image_height, lines))
}

/// Find tables and add them to the page. `rules` come from [`crate::table::find_rules`]; with
/// none, tables are inferred from the alignment of the boxes.
pub fn add_tables(page: &mut Page, rules: &Rules) {
    let mut ordered: Vec<&Line> = page.lines.iter().filter(|l| l.parent.is_none()).collect();
    ordered.sort_by_key(|l| l.reading_order);
    let sources: Vec<table::Source> = ordered
        .iter()
        .map(|l| table::Source {
            id: &l.id,
            quad: l.quad,
            text: &l.text,
        })
        .collect();
    let mut tables = table::ruled(rules, &sources);
    if tables.is_empty() {
        tables = table::aligned(&sources);
    }
    for (i, t) in tables.iter_mut().enumerate() {
        t.id = format!("p1-t{:02}", i + 1);
    }
    page.tables = tables;
}

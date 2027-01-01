//! Engine-neutral recognition results and the only path that builds a [`Page`].

use serde::Deserialize;

use crate::layout::reading_order;
use crate::{
    Candidate, CharSpan, Direction, Error, Language, Line, LineStatus, Page, PageStatus, Point,
    Quad, Score, SCHEMA_VERSION,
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

/// Assign reading order and stable ids. No line is dropped.
pub fn build_page(width: u32, height: u32, lines: Vec<RecognizedLine>) -> Page {
    let keys: Vec<_> = lines.iter().map(|l| (l.quad, l.direction)).collect();
    let order = reading_order(&keys);
    let mut slots: Vec<Option<RecognizedLine>> = lines.into_iter().map(Some).collect();
    let lines: Vec<Line> = order
        .into_iter()
        .enumerate()
        .filter_map(|(rank, i)| slots[i].take().map(|l| (rank, l)))
        .map(|(rank, l)| Line {
            id: format!("p1-l{:04}", rank + 1),
            quad: l.quad,
            direction: l.direction,
            reading_order: rank,
            text: l.text,
            language: l.language,
            status: l.status,
            score: l.score,
            chars: l.chars,
            candidates: l.candidates,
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

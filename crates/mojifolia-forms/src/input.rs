//! Positioned text, from OCR lines or from the stored text of a PDF.

use serde::Serialize;

/// Bounds in any unit, with y downwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    pub fn center_x(&self) -> f64 {
        (self.left + self.right) / 2.0
    }

    pub fn center_y(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }

    /// Whether the two share some horizontal range.
    pub fn overlaps_x(&self, other: &Rect) -> bool {
        self.left < other.right && other.left < self.right
    }
}

/// One run of text: an OCR line or a run of stored PDF text.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Piece {
    /// Starts at 1.
    pub page: u32,
    pub rect: Rect,
    pub text: String,
    /// Id of the source line, if there is one.
    pub line_id: Option<String>,
    /// Other readings of the whole text.
    pub alternatives: Vec<String>,
}

impl Piece {
    pub fn new(page: u32, rect: Rect, text: impl Into<String>) -> Self {
        Self {
            page,
            rect,
            text: text.into(),
            line_id: None,
            alternatives: Vec::new(),
        }
    }
}

/// Pieces side by side, left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub page: u32,
    pub pieces: Vec<Piece>,
}

impl Row {
    /// The texts joined with spaces.
    pub fn text(&self) -> String {
        let texts: Vec<&str> = self.pieces.iter().map(|p| p.text.as_str()).collect();
        texts.join(" ")
    }

    pub fn top(&self) -> f64 {
        self.pieces
            .iter()
            .map(|p| p.rect.top)
            .fold(f64::MAX, f64::min)
    }

    pub fn height(&self) -> f64 {
        self.pieces
            .iter()
            .map(|p| p.rect.height())
            .fold(0.0, f64::max)
    }
}

/// A document as rows, page by page, from top to bottom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    rows: Vec<Row>,
}

impl Document {
    /// Group pieces into rows. A piece joins a row when its middle is within
    /// half a height of the row's middle.
    pub fn from_pieces(mut pieces: Vec<Piece>) -> Self {
        pieces.retain(|p| !p.text.trim().is_empty());
        pieces.sort_by(|a, b| {
            a.page
                .cmp(&b.page)
                .then(a.rect.center_y().total_cmp(&b.rect.center_y()))
                .then(a.rect.left.total_cmp(&b.rect.left))
        });
        let mut rows: Vec<Row> = Vec::new();
        // Middle and height of the first piece of the last row.
        let mut anchor = (0.0, 0.0);
        for piece in pieces {
            let (middle, height) = (piece.rect.center_y(), piece.rect.height());
            match rows.last_mut() {
                Some(row)
                    if row.page == piece.page
                        && (middle - anchor.0).abs() <= 0.5 * f64::min(height, anchor.1) =>
                {
                    row.pieces.push(piece);
                }
                _ => {
                    anchor = (middle, height);
                    rows.push(Row {
                        page: piece.page,
                        pieces: vec![piece],
                    });
                }
            }
        }
        for row in &mut rows {
            row.pieces
                .sort_by(|a, b| a.rect.left.total_cmp(&b.rect.left));
        }
        Self { rows }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn pieces(&self) -> impl Iterator<Item = &Piece> {
        self.rows.iter().flat_map(|r| &r.pieces)
    }
}

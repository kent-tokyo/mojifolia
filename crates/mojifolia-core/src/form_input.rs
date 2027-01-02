//! Recognized lines as input for [`mojifolia_forms`].

use mojifolia_forms::{Document, Piece, Rect};

use crate::{Page, Transform};

impl Page {
    /// The lines with their positions, annotations left out.
    pub(crate) fn form_pieces(&self) -> Vec<Piece> {
        // Rows are found on the upright page.
        let upright = self
            .transforms
            .iter()
            .fold(Transform::IDENTITY, |all, t| all.then(t));
        self.lines
            .iter()
            .filter(|l| l.parent.is_none())
            .map(|line| {
                let (left, top, right, bottom) = upright.apply_quad(line.quad).bounds();
                let mut piece = Piece::new(
                    self.page_number,
                    Rect::new(left, top, right, bottom),
                    line.text.clone(),
                );
                piece.line_id = Some(line.id.clone());
                // Other readings of the whole line, also where a candidate
                // replaces only part of it.
                piece.alternatives = line
                    .candidates
                    .iter()
                    .filter_map(|c| match c.range {
                        None => Some(c.text.clone()),
                        Some((start, end)) => {
                            let mut text = line.text.clone();
                            text.get(start..end)?;
                            text.replace_range(start..end, &c.text);
                            Some(text)
                        }
                    })
                    .collect();
                piece
            })
            .collect()
    }

    /// The page as input for [`mojifolia_forms`] templates and invoices. Join the
    /// pieces of several pages with [`Document::from_pieces`].
    ///
    /// ```
    /// # extern crate mojifolia_core as mojifolia;
    /// use mojifolia::{build_page, Quad, RecognizedLine};
    ///
    /// let line = RecognizedLine::text(Quad::from_rect(10.0, 10.0, 100.0, 20.0), "請求書");
    /// let document = build_page(200, 100, vec![line]).form_document();
    /// assert_eq!(document.rows().len(), 1);
    /// ```
    pub fn form_document(&self) -> Document {
        Document::from_pieces(self.form_pieces())
    }
}

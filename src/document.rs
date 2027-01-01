use serde::{Deserialize, Serialize};

use crate::{Direction, Error, Language, Quad, Transform};

/// Version of the JSON produced by [`Page::to_json`].
pub const SCHEMA_VERSION: &str = "1.0";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub schema_version: String,
    /// Starts at 1.
    pub page_number: u32,
    pub width: u32,
    pub height: u32,
    pub status: PageStatus,
    pub models: Vec<ModelRef>,
    pub warnings: Vec<Warning>,
    /// Preprocessing steps applied before inference, in order. Line
    /// coordinates are always given in the original image.
    pub transforms: Vec<Transform>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageStatus {
    /// Every detected line was recognized.
    Ok,
    /// No text was detected.
    Blank,
    /// Some detected lines were not recognized.
    Partial,
    /// Text was detected but no line was recognized.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub role: String,
    pub id: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
    pub line_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub quad: Quad,
    pub direction: Direction,
    /// Starts at 0.
    pub reading_order: usize,
    /// Text exactly as decoded. No Unicode normalization or conversion.
    pub text: String,
    pub language: Language,
    pub status: LineStatus,
    pub score: Option<Score>,
    pub chars: Vec<CharSpan>,
    /// Other readings. These never replace `text`.
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineStatus {
    Recognized,
    /// The recognizer returned no characters.
    Empty,
    Failed {
        reason: String,
    },
}

/// Scores of different models are not comparable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub value: f32,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharSpan {
    /// Half-open UTF-8 byte range in the line text.
    pub start: usize,
    pub end: usize,
    pub quad: Quad,
    /// True when the position is inferred and not measured.
    pub estimated: bool,
    pub score: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub text: String,
    /// Half-open UTF-8 byte range of the original text that this replaces.
    /// `None` for the whole line.
    pub range: Option<(usize, usize)>,
    pub language: Language,
    pub reason: String,
    pub score: Option<Score>,
}

impl Page {
    /// Line texts in reading order. Unrecognized lines stay as empty lines.
    pub fn plain_text(&self) -> String {
        let mut lines: Vec<&Line> = self.lines.iter().collect();
        lines.sort_by_key(|l| l.reading_order);
        lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn to_json(&self) -> Result<String, Error> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| Error::InvalidDocument(e.to_string()))
    }

    /// Parse and validate a page.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let page: Self =
            serde_json::from_str(json).map_err(|e| Error::InvalidDocument(e.to_string()))?;
        page.validate()?;
        Ok(page)
    }

    pub fn validate(&self) -> Result<(), Error> {
        let invalid = |m: String| Err(Error::InvalidDocument(m));
        if self.schema_version != SCHEMA_VERSION {
            return invalid("unknown schema_version".into());
        }
        if self.page_number == 0 {
            return invalid("page_number starts at 1".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        for line in &self.lines {
            let id = &line.id;
            if !ids.insert(id) {
                return invalid(format!("duplicate line id {id}"));
            }
            if !line.quad.is_finite() || !line.chars.iter().all(|c| c.quad.is_finite()) {
                return invalid(format!("non-finite coordinate in {id}"));
            }
            let in_text =
                |start: usize, end: usize| start <= end && line.text.get(start..end).is_some();
            if !line.chars.iter().all(|c| in_text(c.start, c.end))
                || !line
                    .candidates
                    .iter()
                    .all(|c| c.range.is_none_or(|(s, e)| in_text(s, e)))
            {
                return invalid(format!("byte range outside the text of {id}"));
            }
        }
        Ok(())
    }
}

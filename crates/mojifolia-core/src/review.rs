//! Places a person should check. Nothing here changes recognized text.

use serde::{Deserialize, Serialize};

use crate::cjk::{is_han, is_kana};
use crate::{Candidate, Language, Line, Page};

/// A byte range of a line that deserves a look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub start: usize,
    pub end: usize,
    pub reason: String,
    pub score: Option<f32>,
}

/// Characters below this recognizer probability are flagged.
const LOW_SCORE: f32 = 0.8;

impl Page {
    /// Add flags for unsure characters, candidates for a litre unit read as a
    /// digit or bar and, for Japanese lines, candidates for look-alike
    /// characters. `text` is never modified.
    pub fn review(&mut self) {
        for line in &mut self.lines {
            line.flags = low_score_flags(line);
            line.candidates
                .retain(|c| c.reason != LOOKALIKE && c.reason != LITRE);
            if line.language == Language::Ja {
                line.candidates.extend(japanese_lookalikes(&line.text));
            }
            line.candidates
                .extend(litre_units(&line.text, line.language));
        }
    }

    /// The text of a line with its ranged candidates applied. The line itself
    /// keeps the original.
    pub fn corrected_text(line: &Line) -> String {
        let mut edits: Vec<(usize, usize, &str)> = line
            .candidates
            .iter()
            .filter_map(|c| c.range.map(|(s, e)| (s, e, c.text.as_str())))
            .collect();
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        let mut text = line.text.clone();
        let mut limit = text.len();
        for (start, end, new) in edits {
            // Overlapping edits: the later one in the line wins.
            if end <= limit && text.get(start..end).is_some() {
                text.replace_range(start..end, new);
                limit = start;
            }
        }
        text
    }
}

fn low_score_flags(line: &Line) -> Vec<Flag> {
    line.chars
        .iter()
        .filter_map(|c| {
            let score = c.score.filter(|s| *s < LOW_SCORE)?;
            Some(Flag {
                start: c.start,
                end: c.end,
                reason: "low_score".into(),
                score: Some(score),
            })
        })
        .collect()
}

const LOOKALIKE: &str = "look-alike character for this context";

const LITRE: &str = "litre unit read as a similar sign";

/// "mg/1", "g/|" and the like are almost always a misread "mg/l". It is only
/// suggested: a unit is never rewritten.
fn litre_units(text: &str, language: Language) -> Vec<Candidate> {
    text.match_indices("g/")
        .filter_map(|(at, unit)| {
            let start = at + unit.len();
            let mut rest = text[start..].chars();
            let read = rest.next().filter(|c| matches!(c, '1' | '|' | 'I'))?;
            // "g/100 mL" and "g/Im" are something else.
            if rest.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            Some(Candidate {
                text: "l".into(),
                range: Some((start, start + read.len_utf8())),
                language,
                reason: LITRE.into(),
                score: None,
            })
        })
        .collect()
}

/// Pairs that print almost the same: (katakana or mark, kanji or symbol).
const PAIRS: [(char, char); 7] = [
    ('ロ', '口'),
    ('ー', '一'),
    ('カ', '力'),
    ('エ', '工'),
    ('ニ', '二'),
    ('タ', '夕'),
    ('ト', '卜'),
];

/// Suggest the other member of a pair when the neighbours disagree with the
/// one that was read. Words that contain digits or Latin letters are skipped,
/// so numbers, units and identifiers are never touched.
fn japanese_lookalikes(text: &str) -> Vec<Candidate> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let protected = |c: char| c.is_ascii_alphanumeric() || ('０'..='ｚ').contains(&c);
    let katakana = |c: char| matches!(c, '\u{30A1}'..='\u{30FA}');
    let kanji = |c: char| is_han(c) && !PAIRS.iter().any(|p| p.1 == c);
    let mut out = Vec::new();
    for (i, &(at, c)) in chars.iter().enumerate() {
        let previous = i.checked_sub(1).map(|j| chars[j].1);
        let next = chars.get(i + 1).map(|n| n.1);
        let neighbours = [previous, next];
        if neighbours.iter().flatten().any(|&n| protected(n)) {
            continue;
        }
        let replacement = PAIRS.iter().find_map(|&(kana, other)| {
            if c == other && previous.is_some_and(katakana) && !next.is_some_and(kanji) {
                Some(kana)
            } else if c == kana
                && kana != 'ー'
                && neighbours.iter().flatten().any(|&n| kanji(n))
                && !neighbours
                    .iter()
                    .flatten()
                    .any(|&n| is_kana(n) && katakana(n))
            {
                Some(other)
            } else {
                None
            }
        });
        if let Some(new) = replacement {
            out.push(Candidate {
                text: new.to_string(),
                range: Some((at, at + c.len_utf8())),
                language: Language::Ja,
                reason: LOOKALIKE.into(),
                score: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{japanese_lookalikes, litre_units};
    use crate::Language;

    fn suggested(text: &str) -> Vec<(String, String)> {
        japanese_lookalikes(text)
            .into_iter()
            .filter_map(|c| {
                let (s, e) = c.range?;
                Some((text[s..e].to_owned(), c.text))
            })
            .collect()
    }

    #[test]
    fn suggests_by_neighbours() {
        assert_eq!(suggested("サーバー一覧"), []);
        assert_eq!(suggested("コンピュータ一の"), [("一".into(), "ー".into())]);
        assert_eq!(suggested("入ロ"), [("ロ".into(), "口".into())]);
        assert_eq!(suggested("協カ"), [("カ".into(), "力".into())]);
    }

    #[test]
    fn suggests_a_litre_for_a_unit_that_cannot_be_right() {
        let found = |t| litre_units(t, Language::ZhHans).len();
        assert_eq!(found("32.5 mg/1"), 1);
        assert_eq!(found("2 mg/|, 3 µg/I"), 2);
        for text in ["5 g/100 mL", "5 mg/l", "5 mg/L", "g/Im", "1/1"] {
            assert_eq!(found(text), 0, "{text}");
        }
    }

    #[test]
    fn leaves_numbers_units_and_identifiers_alone() {
        for text in ["AB-012", "LOT O01I", "0.05 %", "−20 °C", "型番ロ1", "A一"] {
            assert_eq!(suggested(text), [], "{text}");
        }
    }
}

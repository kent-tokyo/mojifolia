//! One line read by two recognizers. The Korean model has no Han characters
//! or kana and the general model has no Hangul, so a line that mixes them is
//! put together by the position of each character.

use super::Reading;
use crate::cjk::{is_han, is_hangul, is_kana};
use crate::{CharSpan, Quad};

/// A character taken from a reading, placed along the line.
#[derive(Clone)]
struct Token<'a> {
    text: &'a str,
    /// Distance from the start of the line, in line heights.
    at: f64,
    score: Option<f32>,
}

impl Token<'_> {
    fn is(&self, test: fn(char) -> bool) -> bool {
        self.text.chars().next().is_some_and(test)
    }

    fn space(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn score(&self) -> f32 {
        self.score.unwrap_or(0.0)
    }
}

fn hangul(t: &Token) -> bool {
    t.is(is_hangul)
}

fn han_or_kana(t: &Token) -> bool {
    t.is(is_han) || t.is(is_kana)
}

/// A character below this makes the reading worth a second look.
const UNSURE: f32 = 0.5;
/// Readings below this are not used at all.
const READ: f32 = 0.5;
/// A character the other model adds to the line must be at least this sure.
const ADD: f32 = 0.8;
/// Distances, in line heights, below which two readings are of the same glyph.
const SAME_WIDE: f64 = 0.5;
const SAME_NARROW: f64 = 0.3;

fn tokens<'a>(reading: &'a Reading, line: &Quad) -> Vec<Token<'a>> {
    let [start, end, ..] = line.0;
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let length = dx.hypot(dy).max(1.0);
    let height = line.height().max(1.0);
    reading
        .chars
        .iter()
        .filter_map(|c| {
            let p = c.quad.0[0];
            Some(Token {
                text: reading.text.get(c.start..c.end)?,
                at: ((p.x - start.x) * dx + (p.y - start.y) * dy) / length / height,
                score: c.score,
            })
        })
        .collect()
}

/// Whether a reading leaves a part of the line unread or is unsure of it, so
/// that it is worth asking the other model.
pub(crate) fn incomplete(reading: &Reading, line: &Quad) -> bool {
    let read: Vec<Token> = tokens(reading, line)
        .into_iter()
        .filter(|t| !t.space())
        .collect();
    let length = line.width() / line.height().max(1.0);
    let (Some(first), Some(last)) = (read.first(), read.last()) else {
        return length > 1.0;
    };
    first.at > 1.3
        || length - last.at > 1.8
        || read.windows(2).any(|w| w[1].at - w[0].at > 1.7)
        || read.iter().any(|t| t.score() < UNSURE)
}

fn spaces<'a>(list: &[Token<'a>]) -> Vec<Token<'a>> {
    list.iter().filter(|t| t.space()).cloned().collect()
}

/// Put the Hangul of `korean` and the Han characters and kana of `general`
/// into one reading. Returns `None` when neither has anything to add to the
/// other.
pub(crate) fn merge(korean: &Reading, general: &Reading, line: &Quad) -> Option<Reading> {
    let k = tokens(korean, line);
    let g = tokens(general, line);
    let sure = |t: &&Token| t.score() >= READ;
    let korean_leads = k.iter().filter(sure).filter(|t| hangul(t)).count()
        >= g.iter().filter(sure).filter(|t| han_or_kana(t)).count();
    let (base, other, other_is_korean) = if korean_leads {
        (&k, &g, false)
    } else {
        (&g, &k, true)
    };
    let owned_by_other: fn(&Token) -> bool = if other_is_korean { hangul } else { han_or_kana };
    let added: Vec<&Token> = other
        .iter()
        .filter(|t| owned_by_other(t) && t.score() >= ADD)
        .filter(|t| {
            // Where the leading model read the same glyph, the other one needs
            // to be clearly right: the leading model is then reading a script
            // that it does not have.
            base.iter()
                .filter(|b| !b.space() && (b.at - t.at).abs() < SAME_WIDE)
                .all(|b| {
                    let own = if other_is_korean {
                        hangul(b)
                    } else {
                        han_or_kana(b)
                    };
                    own || b.score() < 0.95 || !(hangul(b) || han_or_kana(b))
                })
        })
        .collect();
    // A line of Han characters only: the Korean model reads next to nothing.
    let han: Vec<&Token> = g.iter().filter(|t| t.is(is_han)).collect();
    if !korean_leads
        && han.len() >= 2
        && han.iter().all(|t| t.score() >= ADD)
        && !k.iter().any(hangul)
    {
        let all: Vec<(Token, bool)> = g.iter().map(|t| (t.clone(), true)).collect();
        return Some(assemble(&all, line));
    }
    // A single stray Hangul in Chinese or Japanese text is noise.
    if added.is_empty() || (other_is_korean && added.len() < 2) {
        return None;
    }

    let near =
        |t: &Token, list: &[&Token], limit: f64| list.iter().any(|a| (a.at - t.at).abs() < limit);
    let mut all: Vec<(Token, bool)> = added.iter().map(|&t| (t.clone(), true)).collect();
    for t in base.iter().filter(|t| !t.space()) {
        let limit = if hangul(t) || han_or_kana(t) {
            SAME_WIDE
        } else {
            SAME_NARROW
        };
        if !near(t, &added, limit) {
            all.push((t.clone(), false));
        }
    }
    // Marks around the added characters, such as the comma of a list.
    for t in other.iter().filter(|t| !t.space() && !owned_by_other(t)) {
        let taken: Vec<&Token> = all.iter().map(|a| &a.0).collect();
        let letters = hangul(t) || han_or_kana(t);
        if !letters && t.score() >= ADD && !near(t, &taken, SAME_WIDE) {
            all.push((t.clone(), true));
        }
    }
    all.sort_by(|a, b| a.0.at.total_cmp(&b.0.at));
    for (space, from_other) in spaces(base)
        .into_iter()
        .map(|s| (s, false))
        .chain(spaces(other).into_iter().map(|s| (s, true)))
    {
        let after = all.partition_point(|a| a.0.at < space.at);
        let (Some(left), Some(right)) = (
            after.checked_sub(1).and_then(|i| all.get(i)),
            all.get(after),
        ) else {
            continue;
        };
        // A space of the other model counts only inside what it added.
        let wanted = !from_other || (left.1 && right.1);
        if wanted && !left.0.space() && !right.0.space() {
            all.insert(after, (space, from_other));
        }
    }

    Some(assemble(&all, line))
}

fn assemble(all: &[(Token, bool)], line: &Quad) -> Reading {
    let length = line.width() / line.height().max(1.0);
    let x = |at: f64| (at / length.max(f64::EPSILON)).clamp(0.0, 1.0);
    let mut text = String::new();
    let mut chars = Vec::new();
    let mut scores = Vec::new();
    for (i, (token, _)) in all.iter().enumerate() {
        let start = text.len();
        text.push_str(token.text);
        let left = x(token.at);
        let right = all.get(i + 1).map_or(1.0, |n| x(n.0.at));
        chars.push(CharSpan {
            start,
            end: text.len(),
            quad: Quad([
                line.at(left, 0.0),
                line.at(right, 0.0),
                line.at(right, 1.0),
                line.at(left, 1.0),
            ]),
            estimated: true,
            score: token.score,
        });
        scores.extend(token.score);
    }
    let score = (!scores.is_empty()).then(|| scores.iter().sum::<f32>() / scores.len() as f32);
    Reading {
        text,
        chars,
        score,
        squeezed: false,
        old_forms: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{incomplete, merge, Reading};
    use crate::{CharSpan, Quad};

    /// A reading of a line 20 high, with each character at an x position.
    fn reading(chars: &[(&str, f64, f32)]) -> Reading {
        let mut text = String::new();
        let spans = chars
            .iter()
            .map(|&(c, x, score)| {
                let start = text.len();
                text.push_str(c);
                CharSpan {
                    start,
                    end: text.len(),
                    quad: Quad::from_rect(x, 0.0, 10.0, 20.0),
                    estimated: true,
                    score: Some(score),
                }
            })
            .collect();
        Reading {
            text,
            chars: spans,
            score: None,
            squeezed: false,
            old_forms: Vec::new(),
        }
    }

    #[test]
    fn fills_the_han_characters_the_korean_model_skipped() {
        let line = Quad::from_rect(0.0, 0.0, 140.0, 20.0);
        let korean = reading(&[
            ("서", 0.0, 1.0),
            ("울", 20.0, 1.0),
            (")", 95.0, 0.9),
            ("의", 110.0, 1.0),
        ]);
        let general = reading(&[
            ("(", 45.0, 0.9),
            ("漢", 55.0, 0.9),
            ("城", 75.0, 1.0),
            (")", 95.0, 0.9),
        ]);
        assert!(incomplete(&korean, &line));
        assert_eq!(
            merge(&korean, &general, &line).unwrap().text,
            "서울(漢城)의"
        );
    }

    #[test]
    fn adds_hangul_to_a_japanese_line_but_ignores_a_single_stray_one() {
        let line = Quad::from_rect(0.0, 0.0, 100.0, 20.0);
        let general = reading(&[
            ("日", 0.0, 1.0),
            ("本", 20.0, 1.0),
            ("の", 40.0, 1.0),
            ("語", 60.0, 1.0),
        ]);
        let korean = reading(&[("한", 80.0, 1.0)]);
        assert!(merge(&korean, &general, &line).is_none());
        let korean = reading(&[("한", 80.0, 1.0), ("글", 95.0, 1.0)]);
        assert_eq!(
            merge(&korean, &general, &line).unwrap().text,
            "日本の語한글"
        );
    }

    #[test]
    fn a_complete_reading_is_left_alone() {
        let line = Quad::from_rect(0.0, 0.0, 60.0, 20.0);
        let korean = reading(&[("한", 0.0, 1.0), ("글", 20.0, 1.0), ("은", 40.0, 1.0)]);
        assert!(!incomplete(&korean, &line));
        let general = reading(&[("韓", 20.0, 0.9)]);
        assert!(merge(&korean, &general, &line).is_none());
    }
}

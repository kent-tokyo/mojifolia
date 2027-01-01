//! Comparing text that differs only in width, spacing or dash shape.

/// Full-width ASCII as ASCII, the ideographic space as a space, and the dashes
/// and yen signs of Japanese text as one form each.
pub fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => '-',
        '￥' => '¥',
        _ => c,
    }
}

/// Variant forms that a recognizer may give for a Japanese character.
fn fold(c: char) -> char {
    match c {
        '產' => '産',
        '剩' => '剰',
        '稅' => '税',
        '內' => '内',
        '戶' => '戸',
        _ => c,
    }
}

/// Text narrowed, lower-cased, without spaces and with variant characters
/// folded, that can be mapped back to
/// the original.
pub struct Normalized {
    pub text: String,
    /// For each byte of `text`, the byte range of its source character.
    map: Vec<(usize, usize)>,
}

impl Normalized {
    pub fn new(original: &str) -> Self {
        let mut text = String::new();
        let mut map = Vec::new();
        for (at, c) in original.char_indices() {
            if c.is_whitespace() {
                continue;
            }
            for lower in fold(narrow(c)).to_lowercase() {
                text.push(lower);
                map.extend(std::iter::repeat_n(
                    (at, at + c.len_utf8()),
                    lower.len_utf8(),
                ));
            }
        }
        Self { text, map }
    }

    /// Byte offset in the original just after the normalized byte `end`.
    pub fn original_end(&self, end: usize) -> usize {
        end.checked_sub(1)
            .and_then(|i| self.map.get(i))
            .map_or(0, |m| m.1)
    }

    /// Byte offset in the original of the normalized byte `start`.
    pub fn original_start(&self, start: usize) -> Option<usize> {
        self.map.get(start).map(|m| m.0)
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.text.contains(&Self::new(needle).text)
    }
}

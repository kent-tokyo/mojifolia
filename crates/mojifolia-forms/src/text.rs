//! Comparing text that differs only in width, spacing or dash shape.

/// The 214 Kangxi radicals from U+2F00 as the ideographs they look like.
const KANGXI: &str = "一丨丶丿乙亅二亠人儿入八冂冖冫几凵刀力勹匕匚匸十卜卩厂厶又口囗土士夂夊夕大女子宀寸小尢尸屮山巛工己巾干幺广廴廾弋弓彐彡彳心戈戶手支攴文斗斤方无日曰月木欠止歹殳毋比毛氏气水火爪父爻爿片牙牛犬玄玉瓜瓦甘生用田疋疒癶白皮皿目矛矢石示禸禾穴立竹米糸缶网羊羽老而耒耳聿肉臣自至臼舌舛舟艮色艸虍虫血行衣襾見角言谷豆豕豸貝赤走足身車辛辰辵邑酉釆里金長門阜隶隹雨靑非面革韋韭音頁風飛食首香馬骨高髟鬥鬯鬲鬼魚鳥鹵鹿麥麻黃黍黑黹黽鼎鼓鼠鼻齊齒龍龜龠";

/// A radical that stands for a whole character. Some PDF files store these in
/// place of the ideograph.
fn radical(c: char) -> Option<char> {
    match c {
        '\u{2f00}'..='\u{2fd5}' => KANGXI.chars().nth(c as usize - 0x2f00),
        '⻅' => Some('见'),
        '⻆' => Some('角'),
        '⻉' => Some('贝'),
        '⻋' => Some('车'),
        '⻓' => Some('长'),
        '⻔' => Some('门'),
        '⻚' => Some('页'),
        '⻛' => Some('风'),
        _ => None,
    }
}

/// Full-width ASCII as ASCII, the ideographic space as a space, radicals as
/// ideographs, and the dashes and yen signs of Japanese text as one form each.
pub fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => '-',
        '￥' => '¥',
        _ => radical(c).unwrap_or(c),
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

#[cfg(test)]
mod tests {
    use super::{narrow, KANGXI};

    #[test]
    fn radicals() {
        assert_eq!(KANGXI.chars().count(), 214);
        let folded: String = "2027年01\u{2f49}10\u{2f47}\u{2f29}写⻆"
            .chars()
            .map(narrow)
            .collect();
        assert_eq!(folded, "2027年01月10日小写角");
    }
}

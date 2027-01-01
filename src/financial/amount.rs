use serde::Serialize;

/// What a cell says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    /// A whole number in the unit of the statement. Negative for △ and ( ).
    Number(i64),
    /// A dash or an empty cell. Not zero.
    Blank,
    /// Text that is not clearly an amount. Nothing is guessed.
    Unreadable,
}

/// An amount with the text it was read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Amount {
    pub text: String,
    pub value: Value,
}

impl Amount {
    pub fn number(&self) -> Option<i64> {
        match self.value {
            Value::Number(n) => Some(n),
            _ => None,
        }
    }
}

/// The unit printed above a statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Yen,
    ThousandYen,
    MillionYen,
    HundredMillionYen,
}

/// Full-width ASCII as ASCII, and the ideographic space as a space.
pub(super) fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

fn is_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' | '─' | 'ー' | '一'
    )
}

/// Digits with commas only between groups of three.
fn digits(s: &str) -> Option<i64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == ',') {
        return None;
    }
    if s.contains(',') {
        let mut groups = s.split(',');
        let first = groups.next()?;
        if first.is_empty() || first.len() > 3 || !groups.all(|g| g.len() == 3) {
            return None;
        }
    }
    s.replace(',', "").parse().ok()
}

fn value(text: &str) -> Value {
    let s: String = text.chars().map(narrow).collect();
    // Recognition often puts a space after a thousands comma.
    let s = s.split(',').map(str::trim).collect::<Vec<_>>().join(",");
    let mut s = s.as_str();
    if s.chars().all(is_dash) {
        return Value::Blank;
    }
    s = s.strip_prefix(['¥', '￥']).unwrap_or(s).trim_start();
    s = s.strip_suffix('円').unwrap_or(s).trim_end();
    let mut negative = 0;
    if let Some(rest) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        negative += 1;
        s = rest.trim();
    }
    if let Some(rest) = s.strip_prefix(|c| c == '△' || c == '▲' || (is_dash(c) && c != '一')) {
        negative += 1;
        s = rest.trim_start();
    }
    match digits(s) {
        Some(n) if negative == 0 => Value::Number(n),
        Some(n) if negative == 1 => Value::Number(-n),
        _ => Value::Unreadable,
    }
}

pub fn parse_amount(text: &str) -> Amount {
    Amount {
        text: text.to_owned(),
        value: value(text),
    }
}

/// The unit in a note such as `（単位：百万円）`.
pub fn parse_unit(text: &str) -> Option<Unit> {
    let s: String = text
        .chars()
        .map(narrow)
        .filter(|c| !c.is_whitespace())
        .collect();
    let rest = &s[s.find("単位")? + "単位".len()..];
    let rest = rest.trim_start_matches([':', '：']);
    [
        ("百万円", Unit::MillionYen),
        ("千円", Unit::ThousandYen),
        ("億円", Unit::HundredMillionYen),
        ("円", Unit::Yen),
    ]
    .into_iter()
    .find(|(word, _)| rest.starts_with(word))
    .map(|(_, unit)| unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_blanks_and_grouping() {
        let read = |s| parse_amount(s).value;
        assert_eq!(read("1,234,567"), Value::Number(1_234_567));
        assert_eq!(read("１，２３４"), Value::Number(1234));
        assert_eq!(read("888, 458"), Value::Number(888_458));
        for s in [
            "△1,200",
            "▲ 1,200",
            "(1,200)",
            "（1,200）",
            "-1,200",
            "−1,200",
        ] {
            assert_eq!(read(s), Value::Number(-1200), "{s}");
        }
        for s in ["-", "－", "―", ""] {
            assert_eq!(read(s), Value::Blank, "{s}");
        }
        for s in [
            "1.234", "1,23", "12,3456", "1 234", "(△5)", "12%", "※1", "1,2O0",
        ] {
            assert_eq!(read(s), Value::Unreadable, "{s}");
        }
        assert_eq!(read("0"), Value::Number(0));
    }

    #[test]
    fn units() {
        assert_eq!(parse_unit("（単位：百万円）"), Some(Unit::MillionYen));
        assert_eq!(parse_unit("(単位 : 千円)"), Some(Unit::ThousandYen));
        assert_eq!(parse_unit("単位：円"), Some(Unit::Yen));
        assert_eq!(parse_unit("百万円"), None);
    }
}

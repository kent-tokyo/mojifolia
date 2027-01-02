//! Typed values. A value that cannot be read is reported as such, not guessed.

use serde::Serialize;

use crate::{narrow, parse_formatted, Format, Piece, Rect, ValueType};

/// What a value means, next to the text it was read from.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Parsed {
    Text(String),
    /// Whole currency units, negative for △, ▲, parentheses or a minus sign.
    Amount(i64),
    /// `digits / 10^scale`.
    Decimal {
        digits: i64,
        scale: u32,
    },
    /// `YYYY-MM-DD`.
    Date(String),
    /// `digits / 10^scale` of a currency, as an ISO 4217 code when written.
    Money {
        currency: Option<String>,
        digits: i64,
        scale: u32,
    },
    /// A dash in place of a number. This is not zero.
    Blank,
    /// The text does not have the form of the expected type.
    Unreadable,
}

/// One value with the place it came from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Value {
    /// As written.
    pub raw: String,
    pub parsed: Parsed,
    pub page: u32,
    pub rect: Rect,
    pub line_id: Option<String>,
    /// Other readings of the source line.
    pub alternatives: Vec<String>,
}

impl Value {
    pub fn from_piece(piece: &Piece, raw: &str, kind: ValueType) -> Self {
        Self {
            raw: raw.trim().to_owned(),
            parsed: parse_value(raw, kind),
            page: piece.page,
            rect: piece.rect,
            line_id: piece.line_id.clone(),
            alternatives: piece.alternatives.clone(),
        }
    }

    /// [`Value::from_piece`] for a document with its own way of writing.
    pub fn from_piece_as(piece: &Piece, raw: &str, kind: ValueType, format: &Format) -> Self {
        let mut value = Self::from_piece(piece, "", kind);
        value.raw = raw.trim().to_owned();
        value.parsed = parse_formatted(raw, kind, format);
        value
    }

    pub fn amount(&self) -> Option<i64> {
        match self.parsed {
            Parsed::Amount(v) => Some(v),
            _ => None,
        }
    }
}

pub fn parse_value(raw: &str, kind: ValueType) -> Parsed {
    let raw = raw.trim();
    match kind {
        ValueType::Text => Parsed::Text(raw.to_owned()),
        ValueType::Amount => parse_amount(raw),
        ValueType::Decimal => parse_decimal(raw),
        ValueType::Date => parse_date(raw).map_or(Parsed::Unreadable, Parsed::Date),
        ValueType::Money => parse_money(raw),
        ValueType::Thousands => parse_thousands(raw),
        ValueType::NumberWords => crate::parse_formatted(raw, kind, &crate::Format::default()),
    }
}

/// Written currencies, longest first where one contains another.
const CURRENCIES: [(&str, &str); 20] = [
    ("NT$", "TWD"),
    ("원", "KRW"),
    ("元", "CNY"),
    ("US$", "USD"),
    ("HK$", "HKD"),
    ("S$", "SGD"),
    ("USD", "USD"),
    ("HKD", "HKD"),
    ("SGD", "SGD"),
    ("EUR", "EUR"),
    ("JPY", "JPY"),
    ("CNY", "CNY"),
    ("GBP", "GBP"),
    ("KRW", "KRW"),
    ("TWD", "TWD"),
    ("€", "EUR"),
    ("£", "GBP"),
    ("₩", "KRW"),
    ("¥", "JPY"),
    ("円", "JPY"),
];

/// An amount with an optional currency and decimals. A comma must separate
/// groups of three, so `1.200,50` is unreadable. A bare `$` gives no currency.
fn parse_money(raw: &str) -> Parsed {
    parse_money_marked(raw, None)
}

/// [`parse_money`] where `shared` is the currency of `¥`, `元` and `$`.
pub(crate) fn parse_money_marked(raw: &str, shared: Option<&str>) -> Parsed {
    let mut s = compact(raw).to_uppercase();
    if s == "-" {
        return Parsed::Blank;
    }
    // A minus sign may stand before the currency.
    let mut negative = false;
    if let Some(rest) = s.strip_prefix(['-', '△', '▲']) {
        (negative, s) = (true, rest.to_owned());
    }
    let mut currency = None;
    let either = |s: &str, mark: &str| {
        s.strip_prefix(mark)
            .or_else(|| s.strip_suffix(mark))
            .map(str::to_owned)
    };
    if let Some(shared) = shared {
        if let Some(rest) = ["¥", "元"].iter().find_map(|m| either(&s, m)) {
            (s, currency) = (rest, Some(shared.to_owned()));
        } else if let Some(rest) = s.strip_prefix('$') {
            (s, currency) = (rest.to_owned(), Some(shared.to_owned()));
        }
    }
    if currency.is_none() {
        for (mark, code) in CURRENCIES {
            if let Some(rest) = either(&s, mark) {
                (s, currency) = (rest, Some(code.to_owned()));
                break;
            }
        }
    }
    let s = s.strip_prefix('$').unwrap_or(&s);
    let s = s.strip_suffix('-').unwrap_or(s);
    match parse_decimal(s) {
        // A unit after the number means this is not money.
        Parsed::Decimal { digits, scale } if s.ends_with(|c: char| c.is_ascii_digit()) => {
            Parsed::Money {
                currency,
                digits: if negative { -digits } else { digits },
                scale,
            }
        }
        _ => Parsed::Unreadable,
    }
}

fn parse_thousands(raw: &str) -> Parsed {
    let words: Vec<String> = raw
        .split_whitespace()
        .map(compact)
        .filter(|w| w != "千円" && w != "円")
        .collect();
    let amount = match words.as_slice() {
        [high] => grouped(high).and_then(|h| h.checked_mul(1000)),
        [high, low] if low.len() == 3 && low.bytes().all(|b| b.is_ascii_digit()) => grouped(high)
            .and_then(|h| h.checked_mul(1000))
            .and_then(|h| h.checked_add(low.parse().ok()?)),
        _ => None,
    };
    amount.map_or(Parsed::Unreadable, Parsed::Amount)
}

fn compact(raw: &str) -> String {
    raw.chars()
        .map(narrow)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Digits, with commas only between groups of three.
fn grouped(s: &str) -> Option<i64> {
    let mut parts = s.split(',');
    let head = parts.next()?;
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if !digits(head) {
        return None;
    }
    let mut all = head.to_owned();
    let mut grouped = false;
    for part in parts {
        if part.len() != 3 || !digits(part) {
            return None;
        }
        grouped = true;
        all.push_str(part);
    }
    if grouped && head.len() > 3 {
        return None;
    }
    all.parse().ok()
}

/// A whole amount such as `¥1,000`, `△1,000円`, `(1,000)` or `1,000-`. A dot
/// is not accepted: it is often a misread comma.
pub fn parse_amount(raw: &str) -> Parsed {
    let mut s = compact(raw);
    if s == "-" {
        return Parsed::Blank;
    }
    let mut negative = false;
    if let Some(inner) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        (negative, s) = (true, inner.to_owned());
    }
    let mut rest = s.as_str();
    // The sign may stand on either side of the currency sign.
    for _ in 0..2 {
        if let Some(r) = rest.strip_prefix(['△', '▲', '-']) {
            (negative, rest) = (true, r);
        }
        rest = rest.strip_prefix('¥').unwrap_or(rest);
    }
    // "¥1,000-" closes an amount so that nothing can be added.
    if s.contains('¥') {
        rest = rest.strip_suffix('-').unwrap_or(rest);
    }
    rest = rest.strip_suffix('円').unwrap_or(rest);
    match grouped(rest) {
        Some(v) => Parsed::Amount(if negative { -v } else { v }),
        None => Parsed::Unreadable,
    }
}

pub(crate) fn parse_decimal(raw: &str) -> Parsed {
    let s = compact(raw);
    if s == "-" {
        return Parsed::Blank;
    }
    let (negative, rest) = match s.strip_prefix(['△', '▲', '-']) {
        Some(r) => (true, r),
        None => (false, s.as_str()),
    };
    // A unit may follow: "3個", "1.5kg".
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(rest.len());
    let (number, unit) = rest.split_at(end);
    if unit.chars().count() > 3 || unit.contains(|c: char| c.is_ascii_digit()) {
        return Parsed::Unreadable;
    }
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let Some(whole) = grouped(whole) else {
        return Parsed::Unreadable;
    };
    if fraction.len() > 6 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return Parsed::Unreadable;
    }
    let scale = fraction.len() as u32;
    let digits = whole
        .checked_mul(10_i64.pow(scale))
        .and_then(|w| w.checked_add(fraction.parse().unwrap_or(0)));
    match digits {
        Some(d) => Parsed::Decimal {
            digits: if negative { -d } else { d },
            scale,
        },
        None => Parsed::Unreadable,
    }
}

/// The first date in the text as `YYYY-MM-DD`: `2027年4月1日`, `2027/4/1`,
/// `2027-04-01`, `2027.4.1`, `令和9年4月1日`, `R9.4.1`, `Apr. 1, 2027` or
/// `01-APR-2027`. `04/01/2027` is not read: its month and day are ambiguous.
pub fn parse_date(raw: &str) -> Option<String> {
    numeric_date(raw).or_else(|| english_date(raw))
}

fn english_date(raw: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let narrowed: String = raw.chars().map(narrow).collect();
    let words: Vec<String> = narrowed
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let month = |w: &str| {
        let at = MONTHS.iter().position(|m| {
            w == *m || (w.len() == 3 && m.starts_with(w)) || (w == "sept" && *m == "september")
        })?;
        Some(at as u32 + 1)
    };
    let day = |w: &str| {
        let w = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|s| w.strip_suffix(s))
            .unwrap_or(w);
        (w.len() <= 2).then(|| w.parse::<u32>().ok()).flatten()
    };
    let year = |w: &str| (w.len() == 4).then(|| w.parse::<u32>().ok()).flatten();
    words.windows(3).find_map(|w| {
        let (m, d) = match (month(&w[0]), month(&w[1])) {
            (Some(m), _) => (m, day(&w[1])?),
            (_, Some(m)) => (m, day(&w[0])?),
            _ => return None,
        };
        date(year(&w[2])?, m, d)
    })
}

pub(crate) fn date(year: u32, month: u32, day: u32) -> Option<String> {
    if !(1990..2100).contains(&year) {
        return None;
    }
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=days)
        .contains(&day)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

fn numeric_date(raw: &str) -> Option<String> {
    // Spaces are dropped, except those that keep two numbers apart.
    let mut s = String::new();
    for word in raw.split_whitespace() {
        let word: String = word.chars().map(narrow).collect();
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        if digit(s.chars().last()) && digit(word.chars().next()) {
            s.push(' ');
        }
        s.push_str(&word);
    }
    let mut chars = s.char_indices();
    let mut previous = None;
    chars.find_map(|(at, c)| {
        let inside = previous.is_some_and(|p: char| p.is_ascii_digit());
        previous = Some(c);
        if inside {
            None
        } else {
            date_at(&s[at..])
        }
    })
}

fn number(s: &str) -> Option<(u32, &str)> {
    if let Some(rest) = s.strip_prefix('元') {
        return Some((1, rest));
    }
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    Some((s[..end].parse().ok()?, &s[end..]))
}

fn date_at(s: &str) -> Option<String> {
    let (base, s) = match (s.strip_prefix("令和"), s.strip_prefix('R')) {
        (Some(r), _) | (_, Some(r)) => (2018, r),
        _ => (0, s),
    };
    let (year, s) = number(s)?;
    let year = match base {
        0 if (1990..2100).contains(&year) => year,
        2018 if (1..100).contains(&year) => base + year,
        _ => return None,
    };
    let s = s.strip_prefix(['年', '년', '/', '-', '.'])?;
    let (month, s) = number(s)?;
    let s = s.strip_prefix(['月', '월', '/', '-', '.'])?;
    let (day, _) = number(s)?;
    date(year, month, day)
}

/// Every amount written in the text, with its byte offset. Percentages, dates
/// and digits that are part of a word or code are left out.
pub fn amounts_in(text: &str) -> Vec<(usize, i64)> {
    let chars: Vec<(usize, char)> = text.char_indices().map(|(i, c)| (i, narrow(c))).collect();
    let part = |c: char| c.is_ascii_digit() || c == ',';
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_ascii_digit() {
            i += 1;
            continue;
        }
        let digit = |j: usize| chars.get(j).is_some_and(|c| c.1.is_ascii_digit());
        // A recognizer may put a space after a thousands separator.
        let spaced = |j: usize| {
            chars[j].1 == ' '
                && chars[j - 1].1 == ','
                && (1..=3).all(|n| digit(j + n))
                && !digit(j + 4)
        };
        let mut end = i;
        while end < chars.len() && (part(chars[end].1) || spaced(end)) {
            end += 1;
        }
        // A trailing comma separates items of a list.
        let mut last = end;
        while chars[last - 1].1 == ',' {
            last -= 1;
        }
        let before = i.checked_sub(1).map(|j| chars[j].1);
        let mut after = chars.get(last).map(|c| c.1);
        // "1 点" is a count, not an amount.
        if after == Some(' ') && chars.get(last + 1).is_some_and(|c| c.1 == '点') {
            after = Some('点');
        }
        let joined = |c: Option<char>| {
            c.is_some_and(|c| c.is_ascii_alphabetic() || "%./年月日点-:".contains(c))
        };
        // "1,000-" after a yen sign is still an amount.
        let yen = before == Some('¥');
        let ends = !joined(after) || (yen && after == Some('-'));
        if ends && (!joined(before) || matches!(before, Some('-' | ':'))) {
            let digits: String = chars[i..last]
                .iter()
                .map(|c| c.1)
                .filter(|&c| c != ' ')
                .collect();
            if let Some(v) = grouped(&digits) {
                let sign = chars[..i]
                    .iter()
                    .rev()
                    .map(|c| c.1)
                    .find(|c| !matches!(c, '¥' | ' '));
                let negative = matches!(sign, Some('△' | '▲'))
                    || (sign == Some('-') && (i < 2 || !chars[i - 2].1.is_alphanumeric()));
                out.push((chars[i].0, if negative { -v } else { v }));
            }
        }
        i = end;
    }
    out
}

/// The multiplier of a unit note such as `（単位：百万円）`.
pub fn unit_in(text: &str) -> Option<i64> {
    let s = compact(text);
    let rest = s.split_once("単位")?.1.trim_start_matches([':', '】', ')']);
    [
        ("百万円", 1_000_000),
        ("千円", 1_000),
        ("万円", 10_000),
        ("億円", 100_000_000),
        ("円", 1),
    ]
    .iter()
    .find(|(unit, _)| rest.starts_with(unit))
    .map(|(_, m)| *m)
}

#[cfg(test)]
mod tests {
    use super::{
        amounts_in, parse_amount, parse_date, parse_decimal, parse_value, unit_in, Parsed,
        ValueType,
    };

    #[test]
    fn amounts() {
        for (text, value) in [
            ("¥1,000", 1000),
            ("１，０００円", 1000),
            ("△1,234", -1234),
            ("▲ 5", -5),
            ("(300)", -300),
            ("-¥200", -200),
            ("¥13,200-", 13200),
            ("0", 0),
        ] {
            assert_eq!(parse_amount(text), Parsed::Amount(value), "{text}");
        }
        assert_eq!(parse_amount("－"), Parsed::Blank);
        for text in ["1.000", "1,00", "1000,000", "約100", ""] {
            assert_eq!(parse_amount(text), Parsed::Unreadable, "{text}");
        }
        assert_eq!(
            parse_decimal("1.5kg"),
            Parsed::Decimal {
                digits: 15,
                scale: 1
            }
        );
    }

    #[test]
    fn dates() {
        for text in [
            "2027年4月1日",
            "発行日:2027/04/01",
            "令和9年4月1日",
            "R9.4.1",
        ] {
            assert_eq!(parse_date(text).as_deref(), Some("2027-04-01"), "{text}");
        }
        assert_eq!(parse_date("令和元年5月1日").as_deref(), Some("2019-05-01"));
        assert_eq!(parse_date("2027/2/29"), None);
        assert_eq!(
            parse_date("No. INV-2027-110  2027年 4月 1日").as_deref(),
            Some("2027-04-01")
        );
        assert_eq!(parse_date("12027-01-01"), None);
    }

    #[test]
    fn money() {
        for (text, currency, digits, scale) in [
            ("US$23,809", Some("USD"), 23809, 0),
            ("EUR 1,200.50", Some("EUR"), 120050, 2),
            ("12.24", None, 1224, 2),
        ] {
            let want = Parsed::Money {
                currency: currency.map(str::to_owned),
                digits,
                scale,
            };
            assert_eq!(parse_value(text, ValueType::Money), want, "{text}");
        }
        for text in ["1.200,50", "USD", "10 PCS"] {
            assert_eq!(
                parse_value(text, ValueType::Money),
                Parsed::Unreadable,
                "{text}"
            );
        }
    }

    #[test]
    fn thousands() {
        for (text, value) in [
            ("2,500 000", 2_500_000),
            ("320", 320_000),
            ("320 750 円", 320_750),
        ] {
            assert_eq!(
                parse_value(text, ValueType::Thousands),
                Parsed::Amount(value)
            );
        }
        assert_eq!(
            parse_value("2,500 0", ValueType::Thousands),
            Parsed::Unreadable
        );
    }

    #[test]
    fn english_dates() {
        for text in [
            "Apr. 1, 2027",
            "01-APR-2027",
            "1st April 2027",
            "Date: APRIL 1 2027",
        ] {
            assert_eq!(parse_date(text).as_deref(), Some("2027-04-01"), "{text}");
        }
        assert_eq!(parse_date("04/01/2027"), None);
    }

    #[test]
    fn amounts_in_text() {
        let found: Vec<i64> = amounts_in("10%対象 88,000円 (消費税 8,000円) 2027/1/5 No.A12")
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(found, [88000, 8000]);
        assert_eq!(amounts_in("値引 △500")[0].1, -500);
        assert_eq!(amounts_in("888, 458")[0].1, 888_458);
        assert_eq!(parse_amount("888, 458"), Parsed::Amount(888_458));
        assert_eq!(unit_in("（単位：百万円）"), Some(1_000_000));
    }
}

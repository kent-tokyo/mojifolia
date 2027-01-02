//! How a kind of document writes numbers and dates.

use serde::Deserialize;

use crate::value::{date, parse_decimal, parse_money_marked, parse_value, Parsed};
use crate::{narrow, parse_date, ValueType};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Format {
    /// `1.234,56` or `1 234,56` in money and decimal values.
    pub decimal_comma: bool,
    /// `31.12.2027` and `31/12/2027` are day, month, year.
    pub day_first: bool,
    /// The currency of the marks `¥`, `元` and `$`, which several share. A
    /// number without a mark has no currency.
    pub currency: Option<String>,
    /// Years such as `115年` count from 1912, as in Taiwan.
    pub roc_year: bool,
    /// Twelve month names for dates such as `31. Dezember 2027`.
    pub months: Vec<String>,
}

impl Format {
    pub(crate) fn is_plain(&self) -> bool {
        !self.decimal_comma
            && !self.day_first
            && self.currency.is_none()
            && !self.roc_year
            && self.months.is_empty()
    }
}

/// [`parse_value`] for a document with its own way of writing.
pub fn parse_formatted(raw: &str, kind: ValueType, format: &Format) -> Parsed {
    if kind == ValueType::NumberWords {
        return number_words(raw, format);
    }
    if format.is_plain() {
        return parse_value(raw, kind);
    }
    let raw = raw.trim();
    match kind {
        ValueType::Money => match ungrouped(raw, format) {
            Some(s) => parse_money_marked(&s, format.currency.as_deref()),
            None => Parsed::Unreadable,
        },
        ValueType::Decimal => match ungrouped(raw, format) {
            Some(s) => parse_decimal(&s),
            None => Parsed::Unreadable,
        },
        ValueType::Date => own_date(raw, format).map_or(Parsed::Unreadable, Parsed::Date),
        _ => parse_value(raw, kind),
    }
}

/// With a decimal comma, drop the marks between groups of three digits and
/// write the comma as a dot. `None` if the marks do not group by three.
fn ungrouped(raw: &str, format: &Format) -> Option<String> {
    if !format.decimal_comma {
        return Some(raw.to_owned());
    }
    let chars: Vec<char> = raw.chars().map(narrow).collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let digit = |j: usize| chars.get(j).is_some_and(char::is_ascii_digit);
        let between = i > 0 && digit(i - 1) && digit(i + 1);
        match c {
            ',' => out.push('.'),
            '.' | '\'' | ' ' | '\u{a0}' | '\u{202f}' if between => {
                if !(digit(i + 2) && digit(i + 3) && !digit(i + 4)) {
                    return None;
                }
            }
            '.' => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

fn own_date(raw: &str, format: &Format) -> Option<String> {
    let narrowed: String = raw.chars().map(narrow).collect();
    if format.roc_year {
        if let Some(found) = roc_date(&narrowed) {
            return Some(found);
        }
    }
    if format.day_first {
        let numbers: Vec<&str> = narrowed
            .split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '/' | '-')))
            .collect();
        for word in numbers {
            let parts: Vec<&str> = word.trim_matches('.').split(['.', '/', '-']).collect();
            if let [d, m, y] = parts.as_slice() {
                if d.len() <= 2 && m.len() <= 2 && y.len() == 4 {
                    if let Some(found) = date(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?) {
                        return Some(found);
                    }
                }
            }
        }
    }
    if !format.months.is_empty() {
        let words: Vec<String> = narrowed
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let found = words.windows(3).find_map(|w| {
            let month = format
                .months
                .iter()
                .position(|m| m.to_lowercase() == w[1])?;
            let day = w[0].trim_end_matches(|c: char| c.is_alphabetic());
            date(w[2].parse().ok()?, month as u32 + 1, day.parse().ok()?)
        });
        if found.is_some() {
            return found;
        }
    }
    parse_date(raw)
}

/// `115年1月5日` as 2026-01-05.
fn roc_date(s: &str) -> Option<String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let at = s.find('年')?;
    let year = s[..at].rsplit(|c: char| !c.is_ascii_digit()).next()?;
    if !(2..=3).contains(&year.len()) {
        return None;
    }
    let rest = &s[at + '年'.len_utf8()..];
    let (month, rest) = rest.split_once('月')?;
    let (day, _) = rest.split_once('日')?;
    date(
        year.parse::<u32>().ok()? + 1911,
        month.parse().ok()?,
        day.parse().ok()?,
    )
}

/// An amount written in the formal numerals of Chinese, such as
/// `壹仟零伍圆叁角整`, in hundredths.
fn number_words(raw: &str, format: &Format) -> Parsed {
    let digit = |c| match c {
        '零' => Some(0),
        '壹' => Some(1),
        '贰' | '貳' => Some(2),
        '叁' | '參' | '叄' => Some(3),
        '肆' => Some(4),
        '伍' => Some(5),
        '陆' | '陸' => Some(6),
        '柒' => Some(7),
        '捌' => Some(8),
        '玖' => Some(9),
        _ => None,
    };
    let word = |c: char| digit(c).is_some() || "拾佰仟万萬亿億圆圓元角分整正".contains(c);
    let raw: String = raw.chars().map(narrow).collect();
    // The longest run of numerals, so that a mark or label around it is left.
    let run = raw
        .split(|c: char| !(word(c) || c.is_whitespace()))
        .max_by_key(|s| s.chars().filter(|&c| word(c)).count())
        .unwrap_or("");
    if !run.contains(['圆', '圓', '元', '整']) || !run.chars().any(|c| digit(c).is_some()) {
        return Parsed::Unreadable;
    }
    let (mut total, mut section, mut number, mut cents) = (0_i64, 0_i64, 0_i64, 0_i64);
    for c in run.chars().filter(|&c| word(c)) {
        if let Some(d) = digit(c) {
            number = d;
            continue;
        }
        match c {
            '拾' => section += number.max(1) * 10,
            '佰' => section += number * 100,
            '仟' => section += number * 1000,
            '万' | '萬' => {
                total = total.saturating_add((section + number).saturating_mul(10_000));
                section = 0;
            }
            '亿' | '億' => {
                total = total
                    .saturating_add(section + number)
                    .saturating_mul(100_000_000);
                section = 0;
            }
            '圆' | '圓' | '元' => {
                total = total.saturating_add(section + number);
                section = 0;
            }
            '角' => cents += number * 10,
            '分' => cents += number,
            _ => {}
        }
        number = 0;
    }
    total = total.saturating_add(section + number);
    match total.checked_mul(100).and_then(|t| t.checked_add(cents)) {
        Some(digits) => Parsed::Money {
            currency: format.currency.clone(),
            digits,
            scale: 2,
        },
        None => Parsed::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_formatted, Format};
    use crate::{Parsed, ValueType};

    fn money(raw: &str, kind: ValueType, format: &Format) -> Option<(Option<String>, i64, u32)> {
        match parse_formatted(raw, kind, format) {
            Parsed::Money {
                currency,
                digits,
                scale,
            } => Some((currency, digits, scale)),
            _ => None,
        }
    }

    #[test]
    fn numbers() {
        let comma = Format {
            decimal_comma: true,
            ..Format::default()
        };
        let eur = Some("EUR".to_owned());
        assert_eq!(
            money("1.234,50 €", ValueType::Money, &comma),
            Some((eur.clone(), 123_450, 2))
        );
        assert_eq!(
            money("1 234,50", ValueType::Money, &comma),
            Some((None, 123_450, 2))
        );
        assert_eq!(money("1.23,50", ValueType::Money, &comma), None);
        assert_eq!(money("12.50", ValueType::Money, &comma), None);
        let cn = Format {
            currency: Some("CNY".into()),
            ..Format::default()
        };
        assert_eq!(
            money("-¥100.00", ValueType::Money, &cn),
            Some((Some("CNY".into()), -10_000, 2))
        );
        assert_eq!(
            money("壹仟零伍圆叁角整", ValueType::NumberWords, &cn),
            Some((Some("CNY".into()), 100_530, 2))
        );
        assert_eq!(
            money(
                "⊗ 拾贰万叁仟肆佰伍拾陆圆柒角捌分",
                ValueType::NumberWords,
                &cn
            ),
            Some((Some("CNY".into()), 12_345_678, 2))
        );
        assert_eq!(money("备注", ValueType::NumberWords, &cn), None);
    }

    #[test]
    fn dates() {
        let parse = |raw, format: &Format| match parse_formatted(raw, ValueType::Date, format) {
            Parsed::Date(d) => Some(d),
            _ => None,
        };
        let day_first = Format {
            day_first: true,
            months: [
                "januar",
                "februar",
                "märz",
                "april",
                "mai",
                "juni",
                "juli",
                "august",
                "september",
                "oktober",
                "november",
                "dezember",
            ]
            .map(str::to_owned)
            .to_vec(),
            ..Format::default()
        };
        for text in [
            "01.04.2027",
            "Datum: 1/4/2027",
            "1. April 2027",
            "2027-04-01",
        ] {
            assert_eq!(
                parse(text, &day_first).as_deref(),
                Some("2027-04-01"),
                "{text}"
            );
        }
        let roc = Format {
            roc_year: true,
            ..Format::default()
        };
        for text in ["中華民國115年4月1日", "115年04月01日", "2026-04-01"] {
            assert_eq!(parse(text, &roc).as_deref(), Some("2026-04-01"), "{text}");
        }
        assert_eq!(
            parse("2027년 4월 1일", &Format::default()).as_deref(),
            Some("2027-04-01")
        );
    }
}

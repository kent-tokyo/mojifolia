//! Invoices in another currency than yen. Their figures have decimals, and the
//! consumption tax of a qualified invoice is stated in yen as well
//! (National Tax Agency Q&A, question 68).

use mojifolia_forms::{narrow, parse_value, Check, Document, Parsed, Status, Value, ValueType};

use crate::Invoice;

const SIGNS: [(&str, &str); 7] = [
    ("US$", "USD"),
    ("$", "USD"),
    ("€", "EUR"),
    ("£", "GBP"),
    ("USD", "USD"),
    ("EUR", "EUR"),
    ("GBP", "GBP"),
];

fn squeeze(text: &str) -> String {
    text.chars().map(narrow).collect::<String>().to_uppercase()
}

/// The currency of the amounts written with a sign or code, if there is one.
pub(crate) fn written_currency(document: &Document) -> Option<&'static str> {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    document.pieces().find_map(|p| {
        let text = squeeze(&p.text);
        SIGNS.iter().find_map(|&(sign, code)| {
            let written = text.match_indices(sign).any(|(at, _)| {
                let after = text[at + sign.len()..].trim_start();
                let before = text[..at].trim_end();
                digit(after.chars().next()) || digit(before.chars().last())
            });
            written.then_some(code)
        })
    })
}

/// A figure of money in a text.
pub(crate) struct Figure {
    /// Byte offset of its first digit.
    pub at: usize,
    pub parsed: Parsed,
    pub yen: bool,
}

/// Figures written with a currency or with two decimals.
pub(crate) fn money_in(text: &str, currency: &str) -> Vec<Figure> {
    let chars: Vec<(usize, char)> = text.char_indices().map(|(i, c)| (i, narrow(c))).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < chars.len() && (chars[end].1.is_ascii_digit() || ",.".contains(chars[end].1)) {
            end += 1;
        }
        while ",.".contains(chars[end - 1].1) {
            end -= 1;
        }
        let number: String = chars[i..end].iter().map(|c| c.1).collect();
        let before: String = chars[..i].iter().map(|c| c.1).collect();
        let before = before.trim_end().to_uppercase();
        let after: String = chars[end..].iter().map(|c| c.1).collect();
        let after = after.trim_start().to_uppercase();
        let yen = before.ends_with('¥') || before.ends_with('\\') || after.starts_with('円');
        let marked = SIGNS
            .iter()
            .any(|&(s, _)| before.ends_with(s) || after.starts_with(s));
        let cents = number.rsplit_once('.').is_some_and(|(_, d)| d.len() == 2);
        if (yen || marked || cents) && !after.starts_with('%') {
            // The sign of a negative figure stands before the currency.
            let lead = before.trim_end_matches(['$', '€', '£', '¥', 'U', 'S', 'D', ' ']);
            let negative = lead.ends_with(['-', '▲', '△']) || before.ends_with(['-', '▲', '△']);
            if let Parsed::Money { digits, scale, .. } = parse_value(&number, ValueType::Money) {
                out.push(Figure {
                    at: chars[i].0,
                    parsed: Parsed::Money {
                        currency: Some(if yen { "JPY" } else { currency }.to_owned()),
                        digits: if negative { -digits } else { digits },
                        scale,
                    },
                    yen,
                });
            }
        }
        i = end;
    }
    out
}

/// An amount in hundredths for money, in units otherwise.
pub(crate) fn minor(value: &Value) -> Option<i64> {
    match value.parsed {
        Parsed::Amount(v) => Some(v),
        Parsed::Money { digits, scale, .. } => match scale {
            0..=2 => digits.checked_mul(10_i64.pow(2 - scale)),
            _ => None,
        },
        _ => None,
    }
}

/// Yen per unit of the currency, as `digits / 10^scale`, from a line such as
/// `1USD=150.00円` or `TTM：115.21円`.
pub(crate) fn exchange_rate(document: &Document) -> Option<(i64, u32)> {
    document.rows().iter().find_map(|row| {
        let text = squeeze(&row.text());
        let at = ["TTM", "レート", "1USD", "1EUR", "1GBP", "1ドル", "1ユーロ"]
            .iter()
            .find_map(|w| text.find(&w.to_uppercase()).map(|at| at + w.len()))?;
        let rest = &text[at..];
        let rest = rest.split_once('=').map_or(rest, |r| r.1);
        let number: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        match parse_value(&number, ValueType::Decimal) {
            Parsed::Decimal { digits, scale } if digits > 0 => Some((digits, scale)),
            _ => None,
        }
    })
}

/// The invoice with every figure of money as a whole number of hundredths, on
/// which the rules can be run.
pub(crate) fn in_hundredths(invoice: &Invoice) -> Invoice {
    let mut copy = invoice.clone();
    let convert = |value: &mut Option<Value>| {
        if let Some(v) = value {
            if matches!(v.parsed, Parsed::Money { .. }) {
                v.parsed = minor(v).map_or(Parsed::Unreadable, Parsed::Amount);
            }
        }
    };
    for value in [
        &mut copy.total,
        &mut copy.subtotal,
        &mut copy.tendered,
        &mut copy.change,
    ] {
        convert(value);
    }
    for item in &mut copy.items {
        convert(&mut item.amount);
        convert(&mut item.unit_price);
    }
    for line in copy.tax_summary.iter_mut().chain(&mut copy.returns) {
        convert(&mut line.amount);
        convert(&mut line.tax);
    }
    copy
}

/// The tax in yen of each rate against its total and the exchange rate, within
/// one yen: the amount may be converted before or after the tax is taken.
pub(crate) fn yen_checks(invoice: &Invoice, rate_of_exchange: Option<(i64, u32)>) -> Vec<Check> {
    invoice
        .tax_summary
        .iter()
        .chain(&invoice.returns)
        .filter(|l| l.rate != 0)
        .map(|line| {
            let mut check = Check::new(format!("tax_in_yen_{}", line.rate), Status::Unknown);
            check.fields = vec![format!("tax_in_yen_{}", line.rate)];
            let parts = (
                line.amount.as_ref().and_then(minor),
                line.tax_in_yen.as_ref().and_then(minor),
                line.tax_included,
                rate_of_exchange,
            );
            let (Some(amount), Some(stated), Some(included), Some((digits, scale))) = parts else {
                return check;
            };
            let base = 100 + if included { i128::from(line.rate) } else { 0 };
            let exact = i128::from(amount) * i128::from(digits) * i128::from(line.rate);
            let divisor = 100 * base * 10_i128.pow(scale.min(9));
            // Both in hundredths of a yen.
            let expected = exact * 100 / divisor;
            let off = i128::from(stated) - expected;
            check.status = if off.abs() <= 100 {
                Status::Passed
            } else {
                Status::Failed
            };
            check.difference = i64::try_from(off / 100).ok();
            check
        })
        .collect()
}

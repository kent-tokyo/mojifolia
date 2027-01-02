//! Codes of a fixed form, such as the registration numbers of tax payers, and
//! their check digits. Nothing is looked up.

use serde::Deserialize;

use crate::narrow;

/// How the check digit of a code is calculated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckDigit {
    /// Korean business registration number, 10 digits.
    KrBusiness,
    /// Chinese unified social credit code, 18 characters. Older tax numbers
    /// have another form and are not judged.
    CnCreditCode,
    /// Taiwanese business number, 8 digits, by the rule in use since 2023.
    TwBusiness,
    /// VAT number with its country prefix. Only British, German and French
    /// numbers are judged.
    Vat,
}

impl CheckDigit {
    /// Whether the check digit fits. `None` if this kind of code has no rule
    /// here.
    pub fn verify(self, code: &str) -> Option<bool> {
        match self {
            Self::KrBusiness => {
                let d = digits(code, 10)?;
                let sum = weighted(&d, &[1, 3, 7, 1, 3, 7, 1, 3, 5]) + d[8] * 5 / 10;
                Some((10 - sum % 10) % 10 == d[9])
            }
            Self::CnCreditCode => credit_code(code),
            Self::TwBusiness => {
                let d = digits(code, 8)?;
                let sum: u32 = d
                    .iter()
                    .zip([1, 2, 1, 2, 1, 2, 4, 1])
                    .map(|(d, w)| d * w / 10 + d * w % 10)
                    .sum();
                // A seventh digit of 7 gives 28, and 2 + 8 counts as 1 or 0.
                Some(sum.is_multiple_of(5) || (d[6] == 7 && (sum - 9).is_multiple_of(5)))
            }
            Self::Vat => vat(code),
        }
    }
}

fn digits(code: &str, length: usize) -> Option<Vec<u32>> {
    let d: Vec<u32> = code
        .chars()
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()?;
    (d.len() == length).then_some(d)
}

fn weighted(digits: &[u32], weights: &[u32]) -> u32 {
    digits.iter().zip(weights).map(|(d, w)| d * w).sum()
}

fn credit_code(code: &str) -> Option<bool> {
    const CHARS: &str = "0123456789ABCDEFGHJKLMNPQRTUWXY";
    const WEIGHTS: [usize; 17] = [
        1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28,
    ];
    if code.len() != 18 {
        return None;
    }
    let Some(values) = code
        .chars()
        .map(|c| CHARS.find(c))
        .collect::<Option<Vec<usize>>>()
    else {
        return Some(false);
    };
    let sum: usize = values.iter().zip(WEIGHTS).map(|(v, w)| v * w).sum();
    Some((31 - sum % 31) % 31 == values[17])
}

fn vat(code: &str) -> Option<bool> {
    let (country, number) = (code.get(..2)?, code.get(2..)?);
    match country {
        "GB" | "XI" => {
            let d = digits(number.get(..9)?, 9)?;
            let sum = weighted(&d, &[8, 7, 6, 5, 4, 3, 2, 10, 1]);
            Some(sum.is_multiple_of(97) || (sum + 55).is_multiple_of(97))
        }
        "DE" => {
            let d = digits(number, 9)?;
            let product = d[..8].iter().fold(10, |product, digit| {
                let sum = match (digit + product) % 10 {
                    0 => 10,
                    s => s,
                };
                2 * sum % 11
            });
            Some((11 - product) % 10 == d[8])
        }
        "FR" => {
            // A key with letters follows another rule.
            let key: u32 = number.get(..2)?.parse().ok()?;
            let siren: u32 = number.get(2..)?.parse().ok()?;
            Some((12 + 3 * (siren % 97)) % 97 == key)
        }
        _ => None,
    }
}

fn separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '.')
}

/// Find a code in the text: `#` stands for a digit, `@` for a letter and `*`
/// for either. Spaces, hyphens and dots are ignored on both sides. Gives the
/// byte range and the code without separators, in capitals.
pub fn find_code(text: &str, pattern: &str) -> Option<(std::ops::Range<usize>, String)> {
    let chars: Vec<(usize, char)> = text
        .char_indices()
        .map(|(i, c)| (i, narrow(c).to_ascii_uppercase()))
        .collect();
    let wanted: Vec<char> = pattern.chars().filter(|&c| !separator(c)).collect();
    // A neighbour that makes the match a part of something longer.
    let joined = |near: Option<&(usize, char)>, next: Option<&(usize, char)>| match near {
        Some((_, '-')) => next.is_some_and(|c| c.1.is_ascii_digit()),
        Some((_, c)) => c.is_ascii_alphanumeric(),
        None => false,
    };
    (0..chars.len()).find_map(|start| {
        let before = |n: usize| start.checked_sub(n).and_then(|i| chars.get(i));
        if joined(before(1), before(2)) {
            return None;
        }
        let mut code = String::new();
        let mut at = start;
        for &want in &wanted {
            while !code.is_empty() && chars.get(at).is_some_and(|c| separator(c.1)) {
                at += 1;
            }
            let c = chars.get(at)?.1;
            let fits = match want {
                '#' => c.is_ascii_digit(),
                '@' => c.is_ascii_uppercase(),
                '*' => c.is_ascii_alphanumeric(),
                _ => c == want.to_ascii_uppercase(),
            };
            if !fits {
                return None;
            }
            code.push(c);
            at += 1;
        }
        if joined(chars.get(at), chars.get(at + 1)) || code.is_empty() {
            return None;
        }
        let end = chars.get(at).map_or(text.len(), |c| c.0);
        Some((chars[start].0..end, code))
    })
}

#[cfg(test)]
mod tests {
    use super::{find_code, CheckDigit};

    #[test]
    fn codes() {
        let code = |text, pattern| find_code(text, pattern).map(|c| c.1);
        assert_eq!(
            code("등록번호 １２３－４５－67890", "###-##-#####").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            code("賣方 12345678 買方 87654321", "########").as_deref(),
            Some("12345678")
        );
        assert_eq!(
            code("ab-12345678", "@@########").as_deref(),
            Some("AB12345678")
        );
        assert_eq!(
            code("VAT: DE 123 456 789.", "DE#########").as_deref(),
            Some("DE123456789")
        );
        assert_eq!(code("123456789", "########"), None);
        assert_eq!(code("1-12345678", "########"), None);
        assert_eq!(code("12345678-9", "########"), None);
    }

    #[test]
    fn check_digits() {
        use CheckDigit::{CnCreditCode, KrBusiness, TwBusiness, Vat};
        for (kind, code, want) in [
            // Built by the published rule, not the numbers of a business.
            (KrBusiness, "1234567891", Some(true)),
            (KrBusiness, "1234567890", Some(false)),
            (KrBusiness, "123", None),
            (TwBusiness, "12345675", Some(true)),
            (TwBusiness, "12345670", Some(true)),
            (TwBusiness, "12345672", Some(false)),
            (CnCreditCode, "123456789012345", None),
            (CnCreditCode, "91110000000ABCDEFT", Some(true)),
            (CnCreditCode, "91110000000ABCDEFU", Some(false)),
            (Vat, "DE136695976", Some(true)),
            (Vat, "DE136695978", Some(false)),
            (Vat, "GB980780684", Some(true)),
            (Vat, "GB980780685", Some(false)),
            (Vat, "FR83404833048", Some(true)),
            (Vat, "FR84404833048", Some(false)),
            (Vat, "IT00743110157", None),
        ] {
            assert_eq!(kind.verify(code), want, "{code}");
        }
    }
}

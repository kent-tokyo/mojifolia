//! Registration numbers of qualified invoice issuers: `T` and 13 digits.

use mojifolia_forms::narrow;

/// The first registration number in the text, as `T` and 13 ASCII digits.
/// Spaces and hyphens between them are allowed.
pub fn find_registration_number(text: &str) -> Option<String> {
    let chars: Vec<char> = text
        .chars()
        .map(narrow)
        .filter(|c| !matches!(c, ' ' | '-'))
        .collect();
    (0..chars.len()).find_map(|i| {
        if chars[i] != 'T' || (i > 0 && chars[i - 1].is_ascii_alphabetic()) {
            return None;
        }
        let digits: String = chars[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        (digits.len() == 13).then(|| format!("T{digits}"))
    })
}

/// Whether the first digit is the check digit of the other twelve, as in a
/// corporate number. Numbers of sole proprietors are not corporate numbers, so
/// `false` only means that the number should be looked at.
pub fn corporate_check_digit_ok(number: &str) -> bool {
    let digits: Vec<u32> = number.chars().filter_map(|c| c.to_digit(10)).collect();
    let [check, body @ ..] = digits.as_slice() else {
        return false;
    };
    if body.len() != 12 {
        return false;
    }
    // Weights 1, 2, 1, 2, ... from the lowest digit.
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| d * (1 + (i as u32 % 2)))
        .sum();
    *check == 9 - sum % 9
}

#[cfg(test)]
mod tests {
    use super::{corporate_check_digit_ok, find_registration_number};

    #[test]
    fn numbers() {
        assert_eq!(
            find_registration_number("登録番号：Ｔ７－００００－１２０５－０００２").as_deref(),
            Some("T7000012050002")
        );
        assert_eq!(find_registration_number("INVOICE1234567890123"), None);
        assert_eq!(find_registration_number("T123456789012"), None);
        // The corporate number of the National Tax Agency.
        assert!(corporate_check_digit_ok("T7000012050002"));
        assert!(!corporate_check_digit_ok("T7000012050003"));
    }
}

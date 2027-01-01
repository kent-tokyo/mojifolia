//! Consumption tax rates in percent, by the date they apply to.

/// `(percent, first day, last day)`. From 2027-04-01 to 2029-03-31 food and
/// drink are taxed at 1%, while newspapers and some earlier contracts stay
/// at 8%.
const RATES: [(u8, &str, &str); 3] = [
    (10, "2019-10-01", "9999-12-31"),
    (8, "2019-10-01", "9999-12-31"),
    (1, "2027-04-01", "2029-03-31"),
];

/// Whether `percent` was a rate on `date` (`YYYY-MM-DD`). 0 stands for sales
/// that are not taxed.
pub fn rate_applies(percent: u8, date: &str) -> bool {
    percent == 0
        || RATES
            .iter()
            .any(|&(p, from, to)| p == percent && from <= date && date <= to)
}

/// Whether `percent` has ever been a rate.
pub(crate) fn known_rate(percent: u8) -> bool {
    percent == 0 || RATES.iter().any(|r| r.0 == percent)
}

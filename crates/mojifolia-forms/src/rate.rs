//! Lines of a tax calculation: a base, a rate and a tax, found by where they
//! stand around the rate, as on boxed forms without a heading row to follow.

use std::collections::BTreeMap;

use crate::{
    narrow, parse_amount, parse_value, Check, Document, Extraction, Parsed, Piece, RateLines,
    Status, Table, TableRow, Value, ValueType,
};

/// A rate as `(numerator, denominator)`: `7.8%`, `22/78` or `FREE`.
pub(crate) fn rate(text: &str) -> Option<(i64, i64)> {
    let s: String = text
        .chars()
        .map(narrow)
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.eq_ignore_ascii_case("free") || s == "無税" {
        return Some((0, 1));
    }
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())
    };
    if let Some((a, b)) = s.split_once('/') {
        let (a, b) = (number(a)??, number(b)??);
        return (b > 0).then_some((a, b));
    }
    match parse_value(s.strip_suffix('%')?, ValueType::Decimal) {
        Parsed::Decimal { digits, scale } => Some((digits, 100 * 10_i64.checked_pow(scale)?)),
        _ => None,
    }
}

fn same(a: (i64, i64), b: (i64, i64)) -> bool {
    i128::from(a.0) * i128::from(b.1) == i128::from(b.0) * i128::from(a.1)
}

fn digits(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t.chars().all(|c| narrow(c).is_ascii_digit())
}

/// A rate and where it stands.
type Found = ((i64, i64), Piece);

/// The rates of a page with their place. A fraction printed as one number over
/// another is read too.
fn rates(document: &Document) -> (Vec<Found>, Vec<Piece>) {
    let pieces: Vec<&Piece> = document.pieces().collect();
    let mut out = Vec::new();
    // The numbers of stacked fractions, which are not amounts.
    let mut parts = Vec::new();
    for top in &pieces {
        if let Some(r) = rate(&top.text) {
            out.push((r, (*top).clone()));
            continue;
        }
        let under = pieces.iter().find(|p| {
            p.page == top.page
                && digits(&p.text)
                && p.rect.overlaps_x(&top.rect)
                && p.rect.center_y() > top.rect.bottom
                && p.rect.top - top.rect.bottom < 0.8 * top.rect.height()
        });
        if let (true, Some(under)) = (digits(&top.text), under) {
            if let Some(r) = rate(&format!("{}/{}", top.text, under.text)) {
                // A share of a tax is below one, and its parts are small.
                if r.0 < r.1 && (10..=100).contains(&r.1) {
                    let mut piece = (*top).clone();
                    piece.text = format!("{}/{}", top.text.trim(), under.text.trim());
                    piece.rect.bottom = under.rect.bottom;
                    parts.push((*top).clone());
                    parts.push((**under).clone());
                    out.push((r, piece));
                }
            }
        }
    }
    (out, parts)
}

/// The number on one side of a rate, nearest first. Two parts such as `24` and
/// `900`, split by the column for thousands, are one number.
fn number(document: &Document, parts: &[Piece], at: &Piece, left: bool) -> Option<Value> {
    // A stacked fraction is two lines high.
    let height = parts
        .iter()
        .find(|p| p.page == at.page && p.rect.top == at.rect.top && p.rect.left == at.rect.left)
        .map_or(at.rect.height(), |p| p.rect.height());
    let mut near: Vec<&Piece> = document
        .pieces()
        .filter(|p| {
            let gap = if left {
                at.rect.left - p.rect.right
            } else {
                p.rect.left - at.rect.right
            };
            p.page == at.page
                && gap > -0.5 * height
                && gap < 14.0 * height
                && (p.rect.center_y() - at.rect.center_y()).abs() <= height
                && !parts.contains(p)
                && p.text.chars().any(|c| narrow(c).is_ascii_digit())
        })
        .collect();
    near.sort_by(|a, b| {
        let key = |p: &Piece| if left { -p.rect.right } else { p.rect.left };
        key(a).total_cmp(&key(b))
    });
    // A number level with the rate goes before one a little above or below,
    // such as the number of a box.
    let level: Vec<&Piece> = near
        .iter()
        .copied()
        .filter(|p| (p.rect.center_y() - at.rect.center_y()).abs() <= 0.5 * height)
        .collect();
    if !level.is_empty() {
        near = level;
    }
    let first = *near.first()?;
    if let Some(&second) = near.get(1) {
        let (high, low) = if left {
            (second, first)
        } else {
            (first, second)
        };
        let three = low.text.trim().len() == 3 && digits(&low.text);
        if three
            && digits(&high.text.replace(',', ""))
            && low.rect.left - high.rect.right < 4.0 * height
        {
            let mut value = Value::from_piece(high, "", ValueType::Amount);
            value.raw = format!("{} {}", high.text.trim(), low.text.trim());
            value.parsed = parse_value(&value.raw, ValueType::Thousands);
            value.alternatives.clear();
            return Some(value);
        }
    }
    let value = Value::from_piece(first, &first.text, ValueType::Amount);
    Some(value)
}

fn cut(value: i64, unit: i64) -> i64 {
    value.div_euclid(unit.max(1)) * unit.max(1)
}

/// The table of rate lines, with its checks added to `out`.
pub(crate) fn rate_lines(spec: &RateLines, document: &Document, out: &mut Extraction) {
    let mut rows = Vec::new();
    // Rate, tax and whether the tax could be read, by line.
    let mut taxes: Vec<((i64, i64), Option<i64>)> = Vec::new();
    let (found, parts) = rates(document);
    for (share, piece) in found {
        let base = number(document, &parts, &piece, true);
        let tax = number(document, &parts, &piece, false);
        // A percentage in running text has no amounts on both sides.
        if base.is_none() || tax.is_none() {
            continue;
        }
        let amount = |v: &Option<Value>| {
            v.as_ref().and_then(|v| match parse_amount(&v.raw) {
                Parsed::Amount(a) => Some(a),
                _ => v.amount(),
            })
        };
        let (mut stated_base, stated_tax) = (amount(&base), amount(&tax));
        let base_unit = spec
            .base_units
            .iter()
            .find(|u| rate(&u.rate).is_some_and(|r| same(r, share)))
            .map_or(spec.base_unit, |u| u.unit);
        // A base below the unit it is cut to would give no tax: it stands in a
        // column of thousands.
        if share.0 > 0 {
            stated_base = stated_base.map(|b| if b < base_unit { b * 1000 } else { b });
        }
        let mut check = Check::new(format!("{}_{}", spec.id, rows.len() + 1), Status::Unknown);
        check.fields = vec![format!("{}.tax", spec.id)];
        if let (Some(base), Some(tax)) = (stated_base, stated_tax) {
            let exact = i128::from(cut(base, base_unit)) * i128::from(share.0);
            if let Ok(expected) = i64::try_from(exact.div_euclid(i128::from(share.1))) {
                // A line may be stated to the yen or already cut.
                let right = tax == expected || tax == cut(expected, spec.tax_unit);
                check.status = if right {
                    Status::Passed
                } else {
                    Status::Failed
                };
                check.difference = Some(tax.saturating_sub(expected));
            }
        }
        out.checks.push(check);
        taxes.push((share, stated_tax));
        let mut cells = BTreeMap::new();
        cells.insert(
            "rate".to_owned(),
            Value::from_piece(&piece, &piece.text, ValueType::Text),
        );
        cells.extend(base.map(|v| ("base".to_owned(), v)));
        cells.extend(tax.map(|v| ("tax".to_owned(), v)));
        rows.push(TableRow {
            cells,
            page: piece.page,
            left: piece.rect.left,
            top: piece.rect.top,
        });
    }
    for total in &spec.totals {
        let wanted: Vec<(i64, i64)> = total.rates.iter().filter_map(|r| rate(r)).collect();
        let mut check = Check::new(total.equals.clone(), Status::Unknown);
        check.fields = vec![total.equals.clone(), format!("{}.tax", spec.id)];
        let lines: Vec<Option<i64>> = taxes
            .iter()
            .filter(|(share, _)| wanted.iter().any(|&w| same(w, *share)))
            .map(|l| l.1)
            .collect();
        let sum = lines
            .iter()
            .try_fold(0_i64, |sum, tax| sum.checked_add((*tax)?))
            .filter(|_| !lines.is_empty());
        if let (Some(sum), Some(stated)) = (sum, out.amount(&total.equals)) {
            let expected = cut(sum, spec.tax_unit);
            check.status = if stated == expected {
                Status::Passed
            } else {
                Status::Failed
            };
            check.difference = Some(stated.saturating_sub(expected));
        }
        out.checks.push(check);
    }
    out.tables.push(Table {
        id: spec.id.clone(),
        unit: None,
        rows,
    });
}

//! Rules of the qualified invoice system and plain arithmetic.

use mojifolia_forms::{check_equals, Check, Parsed, Status, Term, Value};

use crate::{
    corporate_check_digit_ok, rate_applies, Invoice, Item, Kind, Registration, TaxLine, Validation,
};

pub(crate) fn empty() -> Validation {
    Validation {
        arithmetic: Status::Unknown,
        registration: Registration::NotChecked,
        missing_qualified: Vec::new(),
        missing_simplified: Vec::new(),
        checks: Vec::new(),
        review: Vec::new(),
        warnings: Vec::new(),
    }
}

fn date(value: Option<&Value>) -> Option<&str> {
    match &value?.parsed {
        Parsed::Date(d) => Some(d),
        _ => None,
    }
}

/// `base * rate / divisor` rounded down and up. The rounding method is the
/// issuer's choice: down, up or to the nearest yen.
fn tax_range(base: i64, rate: u8, included: bool) -> (i64, i64) {
    let divisor = i128::from(if included { 100 + i64::from(rate) } else { 100 });
    let exact = i128::from(base) * i128::from(rate);
    let floor = exact.div_euclid(divisor);
    let ceil = floor + i128::from(exact.rem_euclid(divisor) != 0);
    let clamp = |v: i128| i64::try_from(v).unwrap_or(i64::MAX);
    (clamp(floor), clamp(ceil))
}

/// The tax of one rate against its total. Settles whether the total includes
/// the tax when the invoice does not say.
fn tax_check(line: &mut TaxLine) -> Check {
    let mut check = Check::new(format!("tax_{}", line.rate), Status::Unknown);
    check.fields = vec![
        format!("amount_{}", line.rate),
        format!("tax_{}", line.rate),
    ];
    let (Some(base), Some(tax)) = (
        line.amount.as_ref().and_then(Value::amount),
        line.tax.as_ref().and_then(Value::amount),
    ) else {
        return check;
    };
    let ways: &[bool] = match line.tax_included {
        Some(true) => &[true],
        Some(false) => &[false],
        None => &[false, true],
    };
    // A return or a discount is rounded like a sale of the same size.
    let sign = if base < 0 { -1 } else { 1 };
    let (base, tax) = (base.saturating_mul(sign), tax.saturating_mul(sign));
    let mut closest = None::<i64>;
    for &included in ways {
        let (low, high) = tax_range(base, line.rate, included);
        if (low..=high).contains(&tax) {
            // Small amounts can fit both ways, which settles nothing.
            let (other_low, other_high) = tax_range(base, line.rate, !included);
            if !(other_low..=other_high).contains(&tax) {
                line.tax_included = Some(included);
            }
            check.status = Status::Passed;
            check.difference = Some(0);
            return check;
        }
        let off = tax - if tax < low { low } else { high };
        if closest.is_none_or(|c| off.abs() < c.abs()) {
            closest = Some(off);
        }
    }
    check.status = Status::Failed;
    check.difference = closest.map(|c| c * sign);
    check
}

fn term(name: String, value: Option<&Value>) -> Term {
    Term::new(name, value)
}

/// Quantity times unit price is the amount, within one yen.
fn line_check(number: usize, item: &Item) -> Option<Check> {
    let Parsed::Decimal { digits, scale } = item.quantity.as_ref()?.parsed else {
        return None;
    };
    let price = item.unit_price.as_ref()?.amount()?;
    let amount = item.amount.as_ref()?.amount()?;
    let exact = i128::from(digits) * i128::from(price);
    let divisor = 10_i128.pow(scale);
    let difference = i128::from(amount) * divisor - exact;
    let mut check = Check::new(
        format!("item_{number}"),
        if difference.abs() < divisor {
            Status::Passed
        } else {
            Status::Failed
        },
    );
    check.difference = i64::try_from(difference / divisor).ok();
    check.fields = ["quantity", "unit_price", "amount"]
        .map(|f| format!("items[{}].{f}", number - 1))
        .to_vec();
    Some(check)
}

/// The items of each rate add up to its total, if every item has a known rate.
/// Otherwise all items add up to all totals.
fn item_sums(invoice: &Invoice) -> Vec<Check> {
    if invoice.items.is_empty() || invoice.tax_summary.is_empty() {
        return Vec::new();
    }
    let reduced: Vec<u8> = invoice
        .tax_summary
        .iter()
        .map(|l| l.rate)
        .filter(|&r| r != 10 && r != 0)
        .collect();
    let rate_of = |item: &Item| {
        item.rate.or(match (item.reduced, reduced.as_slice()) {
            (true, [only]) => Some(*only),
            _ => None,
        })
    };
    // With marks, an unmarked item is at the standard rate.
    let marks = invoice.items.iter().any(|i| i.reduced);
    let rates: Vec<Option<u8>> = invoice
        .items
        .iter()
        .map(|i| rate_of(i).or((marks && !i.reduced).then_some(10)))
        .collect();
    let amounts = |wanted: Option<u8>| -> Vec<Term> {
        invoice
            .items
            .iter()
            .zip(&rates)
            .enumerate()
            .filter(|(_, (_, &r))| wanted.is_none() || r == wanted)
            .map(|(n, (i, _))| term(format!("items[{n}].amount"), i.amount.as_ref()))
            .collect()
    };
    let total_of = |l: &TaxLine| term(format!("amount_{}", l.rate), l.amount.as_ref());
    let totals: Option<i64> = invoice
        .tax_summary
        .iter()
        .map(|l| l.amount.as_ref().and_then(Value::amount))
        .sum();
    let stated = totals.map_or_else(
        || term("amounts".into(), None),
        |t| Term::known("amounts", t),
    );
    let mut all = check_equals("items_sum", stated, &amounts(None), 0);
    // An item priced with tax among totals without it cannot be added up.
    let with_tax = |i: &Item| {
        i.description
            .as_ref()
            .is_some_and(|d| d.raw.contains("（税込）"))
    };
    let mixed = invoice.items.iter().any(with_tax)
        && invoice
            .tax_summary
            .iter()
            .any(|l| l.tax_included == Some(false));
    let unsure = |check: &mut Check| {
        if mixed && check.status == Status::Failed {
            check.status = Status::Unknown;
        }
    };
    unsure(&mut all);
    if !rates.iter().all(Option::is_some) {
        return vec![all];
    }
    let mut per_rate: Vec<Check> = invoice
        .tax_summary
        .iter()
        .filter(|l| l.amount.is_some())
        .map(|l| {
            let rule = format!("items_sum_{}", l.rate);
            check_equals(&rule, total_of(l), &amounts(Some(l.rate)), 0)
        })
        .collect();
    // A mark is small and easy to miss. If the items add up as a whole, a
    // wrong split that rests on marks says nothing.
    if invoice.items.iter().any(|i| i.rate.is_none()) && all.status == Status::Passed {
        for check in &mut per_rate {
            if check.status == Status::Failed {
                check.status = Status::Unknown;
            }
        }
    }
    per_rate.iter_mut().for_each(unsure);
    per_rate.push(all);
    per_rate
}

/// The invoice total is the totals of the rates, plus their tax where it is not
/// included.
fn total_check(invoice: &Invoice) -> Option<Check> {
    invoice.total.as_ref()?;
    let mut parts = Vec::new();
    let back = invoice.returns.iter().map(|l| ("return_", l));
    let sales = invoice.tax_summary.iter().map(|l| ("", l));
    for (prefix, line) in sales.chain(back) {
        parts.push(term(
            format!("{prefix}amount_{}", line.rate),
            line.amount.as_ref(),
        ));
        if line.tax_included != Some(true) && line.rate != 0 {
            // Without knowing whether the tax is included, nothing can be said.
            let tax = line.tax_included.map(|_| ()).and(line.tax.as_ref());
            parts.push(term(format!("{prefix}tax_{}", line.rate), tax));
        }
    }
    // A single rate may state only its tax, beside a subtotal.
    if let [line] = invoice.tax_summary.as_slice() {
        if line.amount.is_none() && invoice.returns.is_empty() {
            let subtotal = invoice.subtotal.as_ref().and_then(Value::amount)?;
            let tax = line.tax.as_ref().and_then(Value::amount)?;
            let total = invoice.total.as_ref().and_then(Value::amount)?;
            let (low, high) = tax_range(subtotal, line.rate, false);
            return ((low..=high).contains(&tax) && subtotal.checked_add(tax) == Some(total)).then(
                || {
                    let mut check = Check::new("total", Status::Passed);
                    check.difference = Some(0);
                    check.fields = ["total", "subtotal", "tax"].map(String::from).to_vec();
                    check
                },
            );
        }
    }
    // Nothing to add to a subtotal that is the total.
    if parts.is_empty() && invoice.subtotal.is_some() {
        let total = invoice.total.as_ref().and_then(Value::amount);
        let same = total == invoice.subtotal.as_ref().and_then(Value::amount);
        return same.then(|| {
            let mut check = Check::new("total", Status::Passed);
            check.fields = ["total", "subtotal"].map(String::from).to_vec();
            check
        });
    }
    (!parts.is_empty()).then(|| {
        let total = term("total".into(), invoice.total.as_ref());
        check_equals("total", total, &parts, 0)
    })
}

/// The sums a receipt states beside its total.
fn receipt_checks(invoice: &Invoice) -> Vec<Check> {
    let mut checks = Vec::new();
    let items: Vec<Term> = invoice
        .items
        .iter()
        .enumerate()
        .map(|(n, i)| term(format!("items[{n}].amount"), i.amount.as_ref()))
        .collect();
    if invoice.subtotal.is_some() && !items.is_empty() {
        let subtotal = term("subtotal".into(), invoice.subtotal.as_ref());
        checks.push(check_equals("subtotal", subtotal, &items, 0));
    }
    if invoice.tendered.is_some() && invoice.change.is_some() && invoice.total.is_some() {
        let tendered = term("tendered".into(), invoice.tendered.as_ref());
        let parts = [
            term("total".into(), invoice.total.as_ref()),
            term("change".into(), invoice.change.as_ref()),
        ];
        checks.push(check_equals("change", tendered, &parts, 0));
    }
    if let Some(Parsed::Decimal { digits, scale: 0 }) =
        invoice.item_count.as_ref().map(|v| &v.parsed)
    {
        let counted: i64 = invoice
            .items
            .iter()
            .filter(|i| i.amount.as_ref().and_then(Value::amount) >= Some(0))
            .map(|i| match i.quantity.as_ref().map(|q| &q.parsed) {
                Some(Parsed::Decimal { digits, scale: 0 }) => *digits,
                _ => 1,
            })
            .sum();
        if counted > 0 {
            let mut check = Check::new(
                "item_count",
                if counted == *digits {
                    Status::Passed
                } else {
                    Status::Failed
                },
            );
            check.difference = Some(digits - counted);
            check.fields = vec!["item_count".into(), "items".into()];
            checks.push(check);
        }
    }
    checks
}

/// Whether the figure to be paid agrees with other figures. Other sums that
/// pass say nothing about a total that was not compared.
fn total_confirmed(checks: &[Check]) -> bool {
    checks
        .iter()
        .any(|c| matches!(c.rule.as_str(), "total" | "change") && c.status == Status::Passed)
}

pub(crate) fn verify(invoice: &mut Invoice) {
    let mut checks: Vec<Check> = invoice.tax_summary.iter_mut().map(tax_check).collect();
    checks.extend(invoice.returns.iter_mut().map(|line| {
        let mut check = tax_check(line);
        check.rule = format!("return_{}", check.rule);
        for field in &mut check.fields {
            *field = format!("return_{field}");
        }
        check
    }));
    // One invoice states all its totals the same way.
    let style: Vec<bool> = invoice
        .tax_summary
        .iter()
        .chain(&invoice.returns)
        .filter_map(|l| l.tax_included)
        .collect();
    if let Some(&first) = style.first() {
        if style.iter().all(|&s| s == first) {
            for line in invoice.tax_summary.iter_mut().chain(&mut invoice.returns) {
                line.tax_included.get_or_insert(first);
            }
        }
    }
    checks.extend(
        invoice
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| line_check(i + 1, item)),
    );
    checks.extend(item_sums(invoice));
    checks.extend(total_check(invoice));
    checks.extend(receipt_checks(invoice));

    let mut warnings = Vec::new();
    let when = date(invoice.transaction_date.as_ref())
        .or_else(|| invoice.items.iter().find_map(|i| date(i.date.as_ref())))
        .or_else(|| date(invoice.issue_date.as_ref()));
    if let Some(when) = when {
        for line in &invoice.tax_summary {
            let mut check = Check::new(
                format!("rate_{}_on_date", line.rate),
                if rate_applies(line.rate, when) {
                    Status::Passed
                } else {
                    Status::Failed
                },
            );
            check.fields = vec![format!("tax_summary.{}", line.rate)];
            // An issue date may be later than the sale it bills.
            if check.status == Status::Failed
                && invoice.transaction_date.is_none()
                && invoice.items.iter().all(|i| i.date.is_none())
            {
                check.status = Status::Unknown;
                warnings.push(format!(
                    "{}% did not apply on {when}; check the date of the sale",
                    line.rate
                ));
            }
            checks.push(check);
        }
    }
    if let Some(Parsed::Text(number)) = invoice
        .issuer
        .registration_number
        .as_ref()
        .map(|v| &v.parsed)
    {
        if !corporate_check_digit_ok(number) {
            warnings.push(
                "the registration number is not a corporate number: compare it with the original"
                    .into(),
            );
        }
    }
    let arithmetic_rules: Vec<&Check> = checks
        .iter()
        // Shops count weighed or bundled goods in their own ways.
        .filter(|c| !c.rule.starts_with("rate_") && c.rule != "item_count")
        .collect();
    let arithmetic = if arithmetic_rules.iter().any(|c| c.status == Status::Failed) {
        Status::Failed
    } else if total_confirmed(&checks) {
        Status::Passed
    } else {
        Status::Unknown
    };

    let issued = invoice.issuer.name.is_some();
    let dated = invoice.issue_date.is_some()
        || invoice.transaction_date.is_some()
        || invoice.items.iter().any(|i| i.date.is_some());
    let contents = invoice.items.iter().any(|i| i.description.is_some());
    let totals = invoice.tax_summary.iter().any(|l| l.amount.is_some());
    let taxes = invoice
        .tax_summary
        .iter()
        .all(|l| l.tax.is_some() || l.rate == 0)
        && invoice.tax_summary.iter().any(|l| l.tax.is_some());
    let rates = !invoice.tax_summary.is_empty();
    let mut missing = Vec::new();
    for (present, name) in [
        (issued, "issuer_name"),
        (
            invoice.issuer.registration_number.is_some(),
            "registration_number",
        ),
        (dated, "transaction_date"),
        (contents, "description"),
        (totals, "amount_per_rate"),
    ] {
        if !present {
            missing.push(name.to_owned());
        }
    }
    let mut qualified = missing.clone();
    // A qualified invoice states the tax and the rate, a simplified one either.
    if !rates {
        qualified.push("tax_rate".into());
    }
    if !taxes {
        qualified.push("tax_per_rate".into());
    }
    if invoice.recipient.is_none() {
        qualified.push("recipient".into());
    }
    if !rates {
        missing.push("tax_rate_or_tax".into());
    }
    if invoice.document_type == Kind::Simplified {
        warnings.push("only some businesses may issue simplified invoices".into());
    }
    let mut review = std::mem::take(&mut invoice.validation.review);
    if !total_confirmed(&checks) {
        review.push("total_not_confirmed".into());
    }
    let sales = invoice.tax_summary.iter().map(|l| ("", l));
    let back = invoice.returns.iter().map(|l| ("return_", l));
    for (prefix, line) in sales.chain(back) {
        let rule = format!("{prefix}tax_{}", line.rate);
        let passed = checks
            .iter()
            .any(|c| c.rule == rule && c.status == Status::Passed);
        if line.rate != 0 && !passed {
            review.push(format!("{rule}_not_checked"));
        }
    }
    // Items that no sum confirms may have been misread or missed.
    let summed = checks.iter().any(|c| {
        (c.rule.starts_with("items_sum") || c.rule == "subtotal") && c.status == Status::Passed
    });
    if !invoice.items.is_empty() && !summed {
        review.push("items_not_confirmed".into());
    }
    // A shop's name read from the head of a receipt has nothing to confirm it.
    let value = |v: &Option<mojifolia_forms::Value>| v.as_ref().map(|v| v.raw.clone());
    if invoice.issuer.name.is_some()
        && value(&invoice.issuer.name) != value(&invoice.issuer.company)
    {
        review.push("issuer_not_confirmed".into());
    }
    review.extend(
        checks
            .iter()
            .filter(|c| c.status == Status::Failed)
            .map(|c| format!("{}_failed", c.rule)),
    );
    invoice.validation = Validation {
        review,
        arithmetic,
        registration: Registration::NotChecked,
        missing_qualified: qualified,
        missing_simplified: missing,
        checks,
        warnings,
    };
}

#[cfg(test)]
mod tests {
    use super::tax_range;

    #[test]
    fn rounding_once_per_rate() {
        // Examples of the National Tax Agency, question 57.
        assert_eq!(tax_range(60_000, 10, true), (5454, 5455));
        assert_eq!(tax_range(40_000, 8, true), (2962, 2963));
        assert_eq!(tax_range(1_000, 8, false), (80, 80));
        assert_eq!(tax_range(199, 1, false), (1, 2));
    }
}

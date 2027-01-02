//! Checks over table rows and columns, with numbers that may have decimals.

use crate::{Check, Extraction, Parsed, Status, Table, Template, Value};

/// `numerator / denominator`, exact. The denominator is positive.
#[derive(Clone, Copy)]
struct Number(i128, i128);

impl Number {
    fn of(value: Option<&Value>) -> Option<Self> {
        Some(match &value?.parsed {
            Parsed::Amount(v) => Self(i128::from(*v), 1),
            Parsed::Decimal { digits, scale } | Parsed::Money { digits, scale, .. } => {
                Self(i128::from(*digits), 10_i128.checked_pow(*scale)?)
            }
            _ => return None,
        })
    }

    fn times(self, other: Self) -> Option<Self> {
        Some(Self(
            self.0.checked_mul(other.0)?,
            self.1.checked_mul(other.1)?,
        ))
    }

    fn plus(self, other: Self) -> Option<Self> {
        let top = self
            .0
            .checked_mul(other.1)?
            .checked_add(other.0.checked_mul(self.1)?)?;
        let bottom = self.1.checked_mul(other.1)?;
        // Keep the denominator from growing over a long column.
        let (mut a, mut b) = (top.unsigned_abs(), bottom.unsigned_abs());
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let g = i128::try_from(a.max(1)).ok()?;
        Some(Self(top / g, bottom / g))
    }

    /// `stated` against `expected`. Unless `exact`, `stated` may be off by less
    /// than one of its last digit.
    fn compare(stated: Self, expected: Self, exact: bool) -> Option<(bool, Option<i64>)> {
        let difference = stated.plus(Self(-expected.0, expected.1))?;
        let passed = if exact {
            difference.0 == 0
        } else {
            difference.0.checked_mul(stated.1)?.unsigned_abs() < difference.1.unsigned_abs()
        };
        let whole = (difference.1 == 1)
            .then(|| i64::try_from(difference.0).ok())
            .flatten();
        Some((passed, whole))
    }
}

fn check(rule: String, fields: Vec<String>, result: Option<(bool, Option<i64>)>) -> Check {
    let mut check = Check::new(rule, Status::Unknown);
    check.fields = fields;
    if let Some((passed, difference)) = result {
        check.status = if passed {
            Status::Passed
        } else {
            Status::Failed
        };
        check.difference = difference;
    }
    check
}

/// `total` equals the sum of `parts` within `tolerance`, for values with
/// decimals.
pub(crate) fn decimal_sum(
    total: Option<&Value>,
    parts: &[Option<&Value>],
    tolerance: i64,
) -> Option<(bool, Option<i64>)> {
    let sum = parts
        .iter()
        .try_fold(Number(0, 1), |sum, p| sum.plus(Number::of(*p)?))?;
    let difference = Number::of(total)?.plus(Number(-sum.0, sum.1))?;
    let within = difference.0.unsigned_abs()
        <= difference.1.unsigned_abs() * u128::from(tolerance.unsigned_abs());
    let whole = (difference.1 == 1)
        .then(|| i64::try_from(difference.0).ok())
        .flatten();
    Some((within, whole))
}

/// Whether `tax` is `rate` of `base`, off by less than `units` of its last
/// digit. Also gives whether it is above that.
fn taxed(tax: &Value, base: &Value, rate: (i64, i64), units: usize) -> Option<(bool, bool)> {
    let scale = match &tax.parsed {
        Parsed::Money { scale, .. } | Parsed::Decimal { scale, .. } => *scale,
        _ => 0,
    };
    let stated = Number::of(Some(tax))?;
    let expected = Number::of(Some(base))?.times(Number(i128::from(rate.0), i128::from(rate.1)))?;
    let difference = stated.plus(Number(-expected.0, expected.1))?;
    let size = difference.0.unsigned_abs() * 10_u128.checked_pow(scale)?;
    let within = size < difference.1.unsigned_abs() * units as u128;
    Some((
        within,
        !within && difference.0.signum() == stated.0.signum(),
    ))
}

impl Template {
    fn taxes(&self, out: &Extraction, checks: &mut Vec<Check>) {
        let table = |id: &str| -> Option<&Table> { out.tables.iter().find(|t| t.id == id) };
        for rule in &self.tax_checks {
            let units = rule
                .rounded_by
                .as_deref()
                .and_then(table)
                .map_or(1, |t| t.rows.len().max(1));
            let one = |rule_id: String, get: &dyn Fn(&str) -> Option<Value>, prefix: &str| {
                let result = (|| {
                    let (tax, base) = (get(&rule.tax)?, get(&rule.base)?);
                    let stated = rule
                        .rate
                        .as_deref()
                        .and_then(get)
                        .and_then(|v| crate::rate::rate(&v.raw));
                    let rates: Vec<(i64, i64)> = match (&rule.rate, stated) {
                        (_, Some(r)) => vec![r],
                        (Some(_), None) if rule.rates.is_empty() => return None,
                        _ => rule
                            .rates
                            .iter()
                            .filter_map(|r| crate::rate::rate(r))
                            .collect(),
                    };
                    let found: Vec<(bool, bool)> = rates
                        .iter()
                        .map(|&r| taxed(&tax, &base, r, units))
                        .collect::<Option<_>>()?;
                    if found.iter().any(|f| f.0) {
                        Some((true, None))
                    } else if rule.mixed && !found.iter().all(|f| f.1) {
                        None
                    } else {
                        Some((false, None))
                    }
                })();
                let fields = vec![
                    format!("{prefix}{}", rule.tax),
                    format!("{prefix}{}", rule.base),
                ];
                check(rule_id, fields, result)
            };
            match &rule.table {
                Some(id) => {
                    let rows = table(id).map_or(&[][..], |t| &t.rows);
                    for (i, row) in rows.iter().enumerate() {
                        if !row.cells.contains_key(&rule.tax) {
                            continue;
                        }
                        let get = |c: &str| row.cells.get(c).cloned();
                        checks.push(one(
                            format!("{}_{}", rule.id, i + 1),
                            &get,
                            &format!("{id}."),
                        ));
                    }
                }
                None => {
                    let get = |f: &str| out.fields.get(f).cloned();
                    checks.push(one(rule.id.clone(), &get, ""));
                }
            }
        }
    }

    pub(crate) fn code_checks(&self, out: &Extraction) -> Vec<Check> {
        let mut checks = Vec::new();
        for field in &self.fields {
            let Some(kind) = field.check_digit else {
                continue;
            };
            let Some(Value {
                parsed: Parsed::Text(code),
                ..
            }) = out.fields.get(&field.id)
            else {
                continue;
            };
            let result = kind.verify(code).map(|ok| (ok, None));
            let id = format!("{}_check_digit", field.id);
            checks.push(check(id, vec![field.id.clone()], result));
        }
        checks
    }

    pub(crate) fn more_checks(&self, out: &Extraction) -> Vec<Check> {
        let mut checks = Vec::new();
        let table = |id: &str| -> Option<&Table> { out.tables.iter().find(|t| t.id == id) };
        for rule in &self.row_products {
            let rows = table(&rule.table).map_or(&[][..], |t| &t.rows);
            for (i, row) in rows.iter().enumerate() {
                let number = |id: &String| Number::of(row.cells.get(id));
                // A row without any of the factors has nothing to check.
                if rule.factors.iter().all(|f| !row.cells.contains_key(f)) {
                    continue;
                }
                let result = (|| {
                    let product = number(&rule.factors[0])?.times(number(&rule.factors[1])?)?;
                    Number::compare(number(&rule.equals)?, product, false)
                })();
                let fields = vec![format!("{}.{}", rule.table, rule.equals)];
                checks.push(check(format!("{}_{}", rule.id, i + 1), fields, result));
            }
        }
        for rule in &self.column_sums {
            let result = (|| {
                let rows = &table(&rule.table)?.rows;
                // Every row needs the value, or the sum means nothing.
                let sum = rows
                    .iter()
                    .try_fold(Number(0, 1), |sum, row| {
                        sum.plus(Number::of(row.cells.get(&rule.column))?)
                    })
                    .filter(|_| !rows.is_empty())?;
                let stated = Number::of(out.fields.get(&rule.equals))?;
                Number::compare(stated, sum, true)
            })();
            let fields = vec![
                rule.equals.clone(),
                format!("{}.{}", rule.table, rule.column),
            ];
            checks.push(check(rule.id.clone(), fields, result));
        }
        for rule in &self.at_least {
            let result = (|| {
                let large = Number::of(out.fields.get(&rule.large))?;
                let small = Number::of(out.fields.get(&rule.small))?;
                let difference = large.plus(Number(-small.0, small.1))?;
                Some((difference.0 >= 0, None))
            })();
            let fields = vec![rule.large.clone(), rule.small.clone()];
            checks.push(check(rule.id.clone(), fields, result));
        }
        self.taxes(out, &mut checks);
        checks
    }
}

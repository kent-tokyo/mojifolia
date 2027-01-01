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

impl Template {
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
        checks
    }
}

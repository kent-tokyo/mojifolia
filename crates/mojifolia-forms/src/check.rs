//! Verification results, kept apart from what was read.

use serde::Serialize;

use crate::{parse_amount, Parsed, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Failed,
    /// Something needed for the rule is missing or unreadable.
    Unknown,
}

/// Another reading that would make the rule pass. The text is not changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub field: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub rule: String,
    pub status: Status,
    /// Stated value minus expected value.
    pub difference: Option<i64>,
    pub fields: Vec<String>,
    pub suggestion: Option<Suggestion>,
}

impl Check {
    pub fn new(rule: impl Into<String>, status: Status) -> Self {
        Self {
            rule: rule.into(),
            status,
            difference: None,
            fields: Vec::new(),
            suggestion: None,
        }
    }
}

/// A named amount of a rule.
#[derive(Clone, Debug)]
pub struct Term {
    pub name: String,
    pub amount: Option<i64>,
    /// Other readings of the line.
    pub alternatives: Vec<String>,
}

impl Term {
    pub fn new(name: impl Into<String>, value: Option<&Value>) -> Self {
        Self {
            name: name.into(),
            amount: value.and_then(Value::amount),
            alternatives: value.map_or_else(Vec::new, |v| v.alternatives.clone()),
        }
    }

    pub fn known(name: impl Into<String>, amount: i64) -> Self {
        Self {
            name: name.into(),
            amount: Some(amount),
            alternatives: Vec::new(),
        }
    }
}

/// `total` equals the sum of `parts`, within `tolerance` for rounding. When it
/// does not, look for one other reading that makes it so.
pub fn check_equals(rule: &str, total: Term, parts: &[Term], tolerance: i64) -> Check {
    let mut check = Check::new(rule, Status::Unknown);
    check.fields = std::iter::once(&total)
        .chain(parts)
        .map(|t| t.name.clone())
        .collect();
    let Some(stated) = total.amount else {
        return check;
    };
    let Some(amounts) = parts.iter().map(|p| p.amount).collect::<Option<Vec<_>>>() else {
        return check;
    };
    let Some(sum) = amounts.iter().try_fold(0_i64, |a, &b| a.checked_add(b)) else {
        return check;
    };
    let difference = stated.saturating_sub(sum);
    check.difference = Some(difference);
    if difference.abs() <= tolerance {
        check.status = Status::Passed;
        return check;
    }
    check.status = Status::Failed;
    let fixes = |term: &Term, wanted: i64| {
        term.alternatives
            .iter()
            .find(|a| {
                matches!(parse_amount(a), Parsed::Amount(v) if v.abs_diff(wanted) <= tolerance.unsigned_abs())
            })
            .map(|a| Suggestion {
                field: term.name.clone(),
                text: a.clone(),
            })
    };
    check.suggestion = fixes(&total, sum).or_else(|| {
        parts
            .iter()
            .zip(&amounts)
            .find_map(|(p, &a)| fixes(p, a.saturating_add(difference)))
    });
    check
}

//! Arithmetic relations between the totals of a statement.

use mojifolia_forms::{parse_amount, Parsed, Rect, Status, Suggestion, Value, ValueType};
use serde::Serialize;

use super::{concept, Kind, Period, Statement};

/// One row of a statement: a name and one value per period column.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub label: String,
    pub concept: Option<&'static str>,
    /// `None` where the row has nothing in that column.
    pub values: Vec<Option<Value>>,
    /// Left edge of the name, which keeps the indentation.
    pub left: f64,
}

impl Item {
    /// A row with amounts that did not come from a page.
    pub fn new(label: &str, amounts: &[&str]) -> Self {
        let value = |a: &&str| {
            let piece = mojifolia_forms::Piece::new(1, Rect::default(), *a);
            (!a.is_empty()).then(|| Value::from_piece(&piece, a, ValueType::Amount))
        };
        Item {
            label: label.to_owned(),
            concept: concept(label),
            values: amounts.iter().map(value).collect(),
            left: 0.0,
        }
    }
}

/// The result of one rule for one period column.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub rule: &'static str,
    pub column: usize,
    pub status: Status,
    /// The total as read minus the sum of its parts.
    pub difference: Option<i64>,
    /// Indexes of the items used, the total first.
    pub items: Vec<usize>,
    /// Other readings that would make the rule hold, named by the item's
    /// label. Never applied.
    pub suggestions: Vec<Suggestion>,
}

struct Rule {
    id: &'static str,
    total: &'static str,
    /// Concept, sign, and whether the statement may leave it out.
    parts: &'static [(&'static str, i8, bool)],
}

/// A part that is subtracted however the statement signs it.
const LESS: i8 = -2;

const RULES: &[Rule] = &[
    // IFRS
    Rule {
        id: "ifrs.assets",
        total: "AssetsIFRS",
        parts: &[
            ("CurrentAssetsIFRS", 1, false),
            ("NonCurrentAssetsIFRS", 1, false),
        ],
    },
    Rule {
        id: "ifrs.liabilities",
        total: "LiabilitiesIFRS",
        parts: &[
            ("TotalCurrentLiabilitiesIFRS", 1, false),
            ("NonCurrentLabilitiesIFRS", 1, false),
        ],
    },
    Rule {
        id: "ifrs.liabilities_and_equity",
        total: "LiabilitiesAndEquityIFRS",
        parts: &[("LiabilitiesIFRS", 1, false), ("EquityIFRS", 1, false)],
    },
    Rule {
        id: "ifrs.balance",
        total: "AssetsIFRS",
        parts: &[("LiabilitiesAndEquityIFRS", 1, false)],
    },
    Rule {
        id: "ifrs.gross_profit",
        total: "GrossProfitIFRS",
        parts: &[("RevenueIFRS", 1, false), ("CostOfSalesIFRS", LESS, false)],
    },
    Rule {
        id: "ifrs.net_increase",
        total: "NetIncreaseDecreaseInCashAndCashEquivalentsIFRS",
        parts: &[
            ("NetCashProvidedByUsedInOperatingActivitiesIFRS", 1, false),
            ("NetCashProvidedByUsedInInvestingActivitiesIFRS", 1, false),
            ("NetCashProvidedByUsedInFinancingActivitiesIFRS", 1, false),
            (
                "EffectOfExchangeRateChangesOnCashAndCashEquivalentsIFRS",
                1,
                true,
            ),
        ],
    },
    Rule {
        id: "ifrs.ending_balance",
        total: "CashAndCashEquivalentsAtEndIFRS",
        parts: &[
            ("CashAndCashEquivalentsAtBeginningIFRS", 1, false),
            ("NetIncreaseDecreaseInCashAndCashEquivalentsIFRS", 1, false),
        ],
    },
    Rule {
        id: "bs.assets",
        total: "Assets",
        parts: &[
            ("CurrentAssets", 1, false),
            ("NoncurrentAssets", 1, false),
            ("DeferredAssets", 1, true),
        ],
    },
    Rule {
        id: "bs.noncurrent_assets",
        total: "NoncurrentAssets",
        parts: &[
            ("PropertyPlantAndEquipment", 1, false),
            ("IntangibleAssets", 1, false),
            ("InvestmentsAndOtherAssets", 1, false),
        ],
    },
    Rule {
        id: "bs.liabilities",
        total: "Liabilities",
        parts: &[
            ("CurrentLiabilities", 1, false),
            ("NoncurrentLiabilities", 1, true),
        ],
    },
    Rule {
        id: "bs.liabilities_and_net_assets",
        total: "LiabilitiesAndNetAssets",
        parts: &[("Liabilities", 1, false), ("NetAssets", 1, false)],
    },
    Rule {
        id: "bs.balance",
        total: "Assets",
        parts: &[("LiabilitiesAndNetAssets", 1, false)],
    },
    Rule {
        id: "bs.equation",
        total: "Assets",
        parts: &[("Liabilities", 1, false), ("NetAssets", 1, false)],
    },
    Rule {
        id: "pl.gross_profit",
        total: "GrossProfit",
        parts: &[("NetSales", 1, false), ("CostOfSales", -1, false)],
    },
    Rule {
        id: "pl.operating_income",
        total: "OperatingIncome",
        parts: &[
            ("GrossProfit", 1, false),
            ("SellingGeneralAndAdministrativeExpenses", -1, false),
        ],
    },
    Rule {
        id: "pl.ordinary_income",
        total: "OrdinaryIncome",
        parts: &[
            ("OperatingIncome", 1, false),
            ("NonOperatingIncome", 1, true),
            ("NonOperatingExpenses", -1, true),
        ],
    },
    Rule {
        id: "pl.income_before_taxes",
        total: "IncomeBeforeIncomeTaxes",
        parts: &[
            ("OrdinaryIncome", 1, false),
            ("ExtraordinaryIncome", 1, true),
            ("ExtraordinaryLoss", -1, true),
        ],
    },
    Rule {
        id: "pl.profit",
        total: "ProfitLoss",
        parts: &[
            ("IncomeBeforeIncomeTaxes", 1, false),
            ("IncomeTaxes", -1, false),
        ],
    },
    Rule {
        id: "cf.net_increase",
        total: "NetIncreaseDecreaseInCashAndCashEquivalents",
        parts: &[
            ("NetCashProvidedByUsedInOperatingActivities", 1, false),
            ("NetCashProvidedByUsedInInvestmentActivities", 1, false),
            ("NetCashProvidedByUsedInFinancingActivities", 1, false),
            (
                "EffectOfExchangeRateChangeOnCashAndCashEquivalents",
                1,
                true,
            ),
        ],
    },
    Rule {
        id: "cf.ending_balance",
        total: "CashAndCashEquivalentsAtEnd",
        parts: &[
            ("CashAndCashEquivalentsAtBeginning", 1, false),
            ("NetIncreaseDecreaseInCashAndCashEquivalents", 1, false),
        ],
    },
];

/// What is left of an amount when up to two digits at its start are taken for
/// note numbers. Recognition can join "※2" or "*1,3" to the amount and lose
/// the marks.
pub(super) fn without_note_number(raw: &str) -> Vec<String> {
    let s: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let mut digits = 0;
    let mut out = Vec::new();
    for (at, c) in s.char_indices() {
        let rest = &s[at..];
        if digits > 0
            && c.is_ascii_digit()
            && c != '0'
            && rest.contains(',')
            && parse_amount(rest) != Parsed::Unreadable
        {
            out.push(rest.to_owned());
        }
        match c {
            '0'..='9' if digits < 2 => digits += 1,
            ',' => {}
            _ => break,
        }
    }
    out
}

/// Apply every rule whose total is among the rows, for every period column.
///
/// `unit` is the multiplier of the unit note, as from
/// [`unit_in`](mojifolia_forms::unit_in). Amounts shown in thousands or more
/// are usually cut off, not rounded, so a total may differ from its parts by up
/// to one unit per added part. In yen, or with an unknown unit, the total has to
/// match exactly.
pub fn check(items: &[Item], unit: Option<i64>) -> Vec<Check> {
    let columns = items.iter().map(|i| i.values.len()).max().unwrap_or(0);
    // A concept named twice is ambiguous and is not used.
    let find = |wanted: &str| {
        let mut found = (0..items.len()).filter(|&i| items[i].concept == Some(wanted));
        match (found.next(), found.next()) {
            (Some(i), None) => Some(i),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for rule in RULES {
        let Some(total) = find(rule.total) else {
            continue;
        };
        let mut used = vec![(total, 1i8)];
        // Costs that are shown as negative amounts are added, not subtracted.
        let shown_negative = |i: usize| {
            let values = items[i].values.iter().flatten();
            values.filter_map(Value::amount).any(|n| n < 0)
        };
        let mut complete = true;
        for &(name, sign, optional) in rule.parts {
            match find(name) {
                // The total is on the left, so its parts count against it.
                Some(i) if sign == LESS => used.push((i, if shown_negative(i) { -1 } else { 1 })),
                Some(i) => used.push((i, -sign)),
                None => complete &= optional,
            }
        }
        // Under IFRS other income and expenses are part of operating profit.
        let other =
            |i: &Item| i.label.starts_with("その他の収益") || i.label.starts_with("その他の費用");
        if rule.id == "pl.operating_income" && items.iter().any(other) {
            continue;
        }
        // With none of the parts on the sheet the rule does not apply.
        if used.len() == 1 {
            continue;
        }
        // Other changes in cash, such as from a new subsidiary, are listed
        // between the increase of the year and the closing balance.
        if rule.id == "cf.ending_balance" || rule.id == "ifrs.ending_balance" {
            let increase = used.last().map(|u| u.0);
            let after = used.iter().skip(1).map(|u| u.0).max().unwrap_or(total);
            if increase.is_some() {
                let others = (after + 1..total)
                    .filter(|&i| items[i].concept.is_none() || is_exchange(&items[i]));
                used.extend(others.map(|i| (i, -1)));
            }
        }
        // So are other changes in cash before an IFRS increase of the year.
        if rule.id == "ifrs.net_increase" {
            let after = used.iter().skip(1).map(|u| u.0).max().unwrap_or(total);
            let others = (after + 1..total).filter(|&i| items[i].concept.is_none());
            used.extend(others.map(|i| (i, -1)));
        }
        // Some statements show the effect of exchange rates after the increase
        // of the year, which then adds to the closing balance.
        if rule.id.ends_with("net_increase") {
            used.retain(|&(i, _)| i < total || !is_exchange(&items[i]));
        }
        let tolerance = match unit {
            Some(u) if u > 1 => used.len() as u64 - 2,
            _ => 0,
        };
        for column in 0..columns {
            let read = |i: usize| items[i].values.get(column).and_then(Option::as_ref);
            let sum = |changed: Option<(usize, i64)>| -> Option<i64> {
                used.iter().try_fold(0i64, |sum, &(i, sign)| {
                    let n = match changed {
                        Some((c, n)) if c == i => n,
                        _ => match read(i)?.parsed {
                            Parsed::Amount(n) => n,
                            // A dash counts as nothing in a sum, not as a total.
                            Parsed::Blank if i != total => 0,
                            _ => return None,
                        },
                    };
                    sum.checked_add(n.checked_mul(i64::from(sign))?)
                })
            };
            let holds = |d: i64| d.unsigned_abs() <= tolerance;
            let difference = sum(None).filter(|_| complete);
            let status = match difference {
                Some(d) if holds(d) => Status::Passed,
                Some(_) => Status::Failed,
                None => Status::Unknown,
            };
            // Try one other reading at a time, also for an unreadable cell.
            let mut suggestions = Vec::new();
            if complete && status != Status::Passed {
                for &(i, _) in &used {
                    let Some(value) = read(i) else { continue };
                    let others = without_note_number(&value.raw);
                    let new = others.iter().filter(|o| !value.alternatives.contains(o));
                    for other in value.alternatives.iter().chain(new) {
                        let fits = match parse_amount(other) {
                            Parsed::Amount(n) => sum(Some((i, n))).is_some_and(holds),
                            _ => false,
                        };
                        if fits {
                            suggestions.push(Suggestion {
                                field: items[i].label.clone(),
                                text: other.clone(),
                            });
                        }
                    }
                }
            }
            out.push(Check {
                rule: rule.id,
                column,
                status,
                difference,
                items: used.iter().map(|u| u.0).collect(),
                suggestions,
            });
        }
    }
    out.extend(check_sums(items, unit, columns));
    out.extend(check_across(items, unit, columns));
    out
}

fn squeezed(label: &str) -> String {
    label.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The effect of exchange rates on cash.
fn is_exchange(item: &Item) -> bool {
    item.concept
        .is_some_and(|c| c.starts_with("EffectOfExchangeRate"))
}

/// A row that adds up the rows above it.
fn is_total(item: &Item) -> bool {
    let name = squeezed(&item.label);
    name.ends_with("合計")
        || name == "小計"
        // IFRS adds profit and other comprehensive income under this name.
        || name == "当期包括利益"
        || matches!(
            item.concept,
            Some(
                "NetCashProvidedByUsedInOperatingActivities"
                    | "NetCashProvidedByUsedInInvestmentActivities"
                    | "NetCashProvidedByUsedInFinancingActivities"
                    | "NetCashProvidedByUsedInOperatingActivitiesIFRS"
                    | "NetCashProvidedByUsedInInvestingActivitiesIFRS"
                    | "NetCashProvidedByUsedInFinancingActivitiesIFRS"
            )
        )
}

/// A balance row of the changes in equity, such as 当期末残高 or
/// "2025年3月31日 残高".
fn is_balance(item: &Item) -> bool {
    let name = squeezed(&item.label);
    // "退職給付債務の期末残高" in the notes is not one.
    name.ends_with("残高")
        && !name.contains("現金")
        && (name.starts_with('当') || name.starts_with('期') || name.contains('日'))
}

/// Where the balance before `total` is among the rows not yet added up.
fn balance_before(items: &[Item], open: &[usize], total: usize) -> Option<usize> {
    let name = squeezed(&items[total].label);
    if !is_balance(&items[total]) || name.contains("首残高") {
        return None;
    }
    open.iter().rposition(|&i| is_balance(&items[i]))
}

/// Checks the total columns of changes in equity, such as 株主資本合計, against
/// the columns to their left, as [`check_sums`] does with rows.
fn check_across(items: &[Item], unit: Option<i64>, columns: usize) -> Vec<Check> {
    let mut out = Vec::new();
    if !items.iter().any(is_balance) {
        return out;
    }
    // A cell that was not read leaves the row unchecked.
    let read = |i: usize, c: usize| {
        items[i].values.get(c)?.as_ref()?;
        part(&items[i], c)
    };
    let gap = |i: usize, total: usize, parts: &[usize]| -> Option<i64> {
        let stated = items[i].values.get(total)?.as_ref()?.amount()?;
        parts
            .iter()
            .try_fold(stated, |rest, &c| rest.checked_sub(read(i, c)?))
    };
    let mut open: Vec<usize> = Vec::new();
    for total in 0..columns {
        let stated = |i: &usize| {
            let value = items[*i].values.get(total).and_then(Option::as_ref);
            value.and_then(Value::amount).is_some_and(|n| n != 0)
        };
        let rows: Vec<usize> = (0..items.len()).filter(stated).collect();
        let mut best = (0, 0);
        for from in (0..open.len().saturating_sub(1)).rev() {
            let parts = &open[from..];
            let count = rows
                .iter()
                .filter(|&&i| {
                    gap(i, total, parts)
                        .is_some_and(|d| d.unsigned_abs() <= slack(unit, parts.len()))
                })
                .count();
            if count > best.0 {
                best = (count, from);
            }
        }
        // Most rows have to agree before a column is taken for a total.
        let several = open.len().saturating_sub(best.1) >= 2;
        if several && best.0 >= 2 && best.0 * 3 >= rows.len() * 2 {
            let parts = open.split_off(best.1);
            for &i in &rows {
                let Some(difference) = gap(i, total, &parts) else {
                    continue;
                };
                out.push(Check {
                    rule: "equity.across",
                    column: total,
                    status: if difference.unsigned_abs() <= slack(unit, parts.len()) {
                        Status::Passed
                    } else {
                        Status::Failed
                    },
                    difference: Some(difference),
                    items: vec![i],
                    suggestions: Vec::new(),
                });
            }
        }
        open.push(total);
    }
    out
}

/// What a cell adds to a sum. A dash or an empty cell adds nothing.
fn part(item: &Item, column: usize) -> Option<i64> {
    match item.values.get(column).and_then(Option::as_ref) {
        None => Some(0),
        Some(v) => match v.parsed {
            Parsed::Amount(n) => Some(n),
            Parsed::Blank => Some(0),
            _ => None,
        },
    }
}

/// The total minus its parts, if every amount can be read.
fn gap(
    items: &[Item],
    total: usize,
    parts: &[usize],
    column: usize,
    changed: Option<(usize, i64)>,
) -> Option<i64> {
    let read = |i: usize| match changed {
        Some((c, n)) if c == i => Some(n),
        _ => part(&items[i], column),
    };
    let stated = match changed {
        Some((c, n)) if c == total => n,
        _ => items[total].values.get(column)?.as_ref()?.amount()?,
    };
    parts
        .iter()
        .try_fold(stated, |rest, &i| rest.checked_sub(read(i)?))
}

/// Rounding allowed for a sum of `parts` rows.
fn slack(unit: Option<i64>, parts: usize) -> u64 {
    match unit {
        Some(u) if u > 1 => parts.saturating_sub(1) as u64,
        _ => 0,
    }
}

fn sum_check(
    items: &[Item],
    rule: &'static str,
    unit: Option<i64>,
    column: usize,
    total: usize,
    parts: &[usize],
) -> Check {
    let holds = |d: i64| d.unsigned_abs() <= slack(unit, parts.len());
    let difference = gap(items, total, parts, column, None);
    let status = match difference {
        Some(d) if holds(d) => Status::Passed,
        Some(_) => Status::Failed,
        None => Status::Unknown,
    };
    let used: Vec<usize> = std::iter::once(total)
        .chain(parts.iter().copied())
        .collect();
    let mut suggestions = Vec::new();
    if status != Status::Passed {
        for &i in &used {
            let Some(value) = items[i].values.get(column).and_then(Option::as_ref) else {
                continue;
            };
            let others = without_note_number(&value.raw);
            let new = others.iter().filter(|o| !value.alternatives.contains(o));
            for other in value.alternatives.iter().chain(new) {
                if let Parsed::Amount(n) = parse_amount(other) {
                    if gap(items, total, parts, column, Some((i, n))).is_some_and(holds) {
                        suggestions.push(Suggestion {
                            field: items[i].label.clone(),
                            text: other.clone(),
                        });
                    }
                }
            }
        }
    }
    Check {
        rule,
        column,
        status,
        difference,
        items: used,
        suggestions,
    }
}

/// Checks the totals of the rows listed above them.
///
/// Which rows a total adds up is not written on the page, so it is found from
/// the amounts: the run of rows right above the total that agrees with it in
/// the most columns. A column that disagrees with that run is a failure. A
/// total that no run agrees with is left unchecked. Once found, a total stands
/// for its rows in the sums further down.
fn check_sums(items: &[Item], unit: Option<i64>, columns: usize) -> Vec<Check> {
    let mut out = Vec::new();
    // The rows not yet added up by a total.
    let mut open: Vec<usize> = Vec::new();
    for (total, item) in items.iter().enumerate() {
        let name = squeezed(&item.label);
        // "（純額）" is the asset less what has been written off it.
        if name.ends_with("（純額）") || name.ends_with("(純額)") {
            let written_off = open
                .iter()
                .rev()
                .take_while(|&&i| squeezed(&items[i].label).contains("累計額"))
                .count();
            if written_off > 0 && written_off < open.len() {
                let parts = open.split_off(open.len() - written_off - 1);
                for column in 0..columns {
                    out.push(sum_check(items, "sum.net", unit, column, total, &parts));
                }
            }
        } else if let Some(from) = balance_before(items, &open, total) {
            // A balance is the one before it and the changes since.
            let parts = open.split_off(from);
            let unadded = parts[1..].iter().any(|&i| is_total(&items[i]));
            let agreed = (0..columns).any(|c| {
                gap(items, total, &parts, c, None)
                    .is_some_and(|d| d.unsigned_abs() <= slack(unit, parts.len()))
            });
            // A total still listed with its rows would be counted twice.
            // Nothing lies between the balances of two tables set one under the other.
            if parts.len() > 1 && (agreed || !unadded) {
                for column in 0..columns {
                    // A total of changes without a cell here was not read.
                    let unread = parts.iter().any(|&i| {
                        is_total(&items[i])
                            && items[i].values.get(column).is_none_or(Option::is_none)
                    });
                    if !unread {
                        out.push(sum_check(
                            items,
                            "equity.balance",
                            unit,
                            column,
                            total,
                            &parts,
                        ));
                    }
                }
            }
        } else if is_total(item) {
            let agrees = |parts: &[usize], column| {
                let stated = items[total].values.get(column).and_then(Option::as_ref);
                stated.and_then(Value::amount).is_some_and(|n| n != 0)
                    && gap(items, total, parts, column, None)
                        .is_some_and(|d| d.unsigned_abs() <= slack(unit, parts.len()))
            };
            let mut best = (0, 0);
            // A 小計 adds up everything from the top of the cash flows.
            let starts = if name == "小計" && !open.is_empty() {
                0..1
            } else {
                0..open.len()
            };
            for from in starts.rev() {
                let parts = &open[from..];
                let count = (0..columns).filter(|&c| agrees(parts, c)).count();
                if count > best.0 {
                    best = (count, from);
                }
            }
            if best.0 > 0 {
                let parts = open.split_off(best.1);
                for column in 0..columns {
                    // One row alone is no proof of what the total adds up.
                    if parts.len() > 1 || agrees(&parts, column) {
                        out.push(sum_check(items, "sum.total", unit, column, total, &parts));
                    }
                }
            }
        }
        open.push(total);
    }
    out
}

/// One amount that two statements of a report both show.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CrossCheck {
    pub rule: &'static str,
    pub consolidated: Option<bool>,
    pub period: Period,
    pub status: Status,
    /// The first amount minus the second, in yen.
    pub difference: Option<i64>,
    /// Indexes of the two statements.
    pub statements: [usize; 2],
    /// Indexes of the two items in their statements.
    pub items: [usize; 2],
}

/// Rule, then the kind of statement and the account of each side.
const BETWEEN: &[(&str, &str, &str)] = &[
    (
        "pl_cf.income_before_taxes",
        "IncomeBeforeIncomeTaxes",
        "IncomeBeforeIncomeTaxes",
    ),
    ("pl_cf.profit", "ProfitLoss", "ProfitLoss"),
    (
        "pl_cf.income_before_taxes",
        "ProfitLossBeforeTaxIFRS",
        "ProfitLossBeforeTaxIFRS",
    ),
    ("pl_cf.profit", "ProfitLossIFRS", "ProfitLossIFRS"),
];

/// Compares the amounts that the income statement and the cash flows share.
///
/// Statements are paired when both are consolidated or both are not, and
/// their columns by period. Nothing is returned for an account that only one
/// of the two shows. In thousands of yen and larger units the two may differ
/// by one unit.
pub fn check_between(statements: &[Statement]) -> Vec<CrossCheck> {
    let of = |kind| {
        statements
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.kind == Some(kind))
    };
    let mut out = Vec::new();
    for (a, income) in of(Kind::IncomeStatement) {
        for (b, cash) in of(Kind::CashFlows) {
            if income.consolidated != cash.consolidated {
                continue;
            }
            for &(rule, left, right) in BETWEEN {
                let find = |s: &Statement, wanted| {
                    let mut found =
                        (0..s.items.len()).filter(|&i| s.items[i].concept == Some(wanted));
                    match (found.next(), found.next()) {
                        (Some(i), None) => Some(i),
                        _ => None,
                    }
                };
                let (Some(i), Some(j)) = (find(income, left), find(cash, right)) else {
                    continue;
                };
                for period in [Period::Previous, Period::Current] {
                    let read = |s: &Statement, item: usize| -> Option<i64> {
                        let column = s.columns.iter().position(|c| c.period == Some(period))?;
                        let value = s.items[item].values.get(column)?.as_ref()?;
                        value.amount()?.checked_mul(s.unit.unwrap_or(1))
                    };
                    let difference = read(income, i)
                        .zip(read(cash, j))
                        .and_then(|(x, y)| x.checked_sub(y));
                    let coarse = income.unit.unwrap_or(1).max(cash.unit.unwrap_or(1));
                    let slack = if coarse > 1 { coarse as u64 } else { 0 };
                    out.push(CrossCheck {
                        rule,
                        consolidated: income.consolidated,
                        period,
                        status: match difference {
                            Some(d) if d.unsigned_abs() <= slack => Status::Passed,
                            Some(_) => Status::Failed,
                            None => Status::Unknown,
                        },
                        difference,
                        statements: [a, b],
                        items: [i, j],
                    });
                }
            }
        }
    }
    out
}

/// Debit and credit of a trial balance.
///
/// The columns are the ones whose headings name 借方 and 貸方. On the 合計 row
/// both have to be equal, and each has to be the sum of the account rows.
/// Rows whose names end in 計 or 利益 are subtotals and are not added. An empty
/// cell adds nothing.
pub fn check_trial_balance(items: &[Item], headings: &[Option<&str>]) -> Vec<Check> {
    let column = |word: &str| {
        let mut found =
            (0..headings.len()).filter(|&c| headings[c].is_some_and(|h| h.contains(word)));
        match (found.next(), found.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    };
    let name = |i: &Item| -> String { i.label.chars().filter(|c| !c.is_whitespace()).collect() };
    let totals: Vec<usize> = (0..items.len())
        .filter(|&i| name(&items[i]) == "合計")
        .collect();
    let (Some(debit), Some(credit), [total]) = (column("借方"), column("貸方"), totals.as_slice())
    else {
        return Vec::new();
    };
    let total = *total;
    let amount = |i: usize, c: usize| -> Option<i64> {
        match items[i].values.get(c).and_then(Option::as_ref) {
            None => Some(0),
            Some(v) => match v.parsed {
                Parsed::Amount(n) => Some(n),
                Parsed::Blank => Some(0),
                _ => None,
            },
        }
    };
    let stated = |c: usize| items[total].values.get(c)?.as_ref()?.amount();
    let result = |rule, column, difference: Option<i64>, used: Vec<usize>| Check {
        rule,
        column,
        status: match difference {
            Some(0) => Status::Passed,
            Some(_) => Status::Failed,
            None => Status::Unknown,
        },
        difference,
        items: used,
        suggestions: Vec::new(),
    };
    let equal = stated(debit)
        .zip(stated(credit))
        .and_then(|(d, c)| d.checked_sub(c));
    let mut out = vec![result("tb.debit_equals_credit", debit, equal, vec![total])];
    let accounts: Vec<usize> = (0..items.len())
        .filter(|&i| {
            let n = name(&items[i]);
            i != total && !n.ends_with('計') && !n.ends_with("利益")
        })
        .collect();
    for c in [debit, credit] {
        let sum = accounts
            .iter()
            .try_fold(0i64, |sum, &i| sum.checked_add(amount(i, c)?));
        let difference = stated(c).zip(sum).and_then(|(t, s)| t.checked_sub(s));
        let mut used = vec![total];
        used.extend(&accounts);
        out.push(result("tb.column_total", c, difference, used));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balance(net_assets: &str) -> Vec<Item> {
        vec![
            Item::new("資産合計", &["30,000", "35,000"]),
            Item::new("負債合計", &["12,000", "14,000"]),
            Item::new("純資産合計", &["18,000", net_assets]),
        ]
    }

    #[test]
    fn balance_sheet_and_a_misread() {
        assert!(check(&balance("21,000"), None)
            .iter()
            .all(|c| c.status == Status::Passed));
        let mut items = balance("27,000");
        items[2].values[1].as_mut().unwrap().alternatives = vec!["21,000".into(), "24,000".into()];
        let checks = check(&items, None);
        let bad: Vec<_> = checks
            .iter()
            .filter(|c| c.status == Status::Failed)
            .collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].column, 1);
        assert_eq!(bad[0].difference, Some(-6000));
        assert_eq!(bad[0].suggestions.len(), 1);
        assert_eq!(bad[0].suggestions[0].field, "純資産合計");
        assert_eq!(bad[0].suggestions[0].text, "21,000");
        assert_eq!(items[2].values[1].as_ref().unwrap().raw, "27,000");
    }

    #[test]
    fn rounding_is_allowed_only_in_large_units() {
        let items = vec![
            Item::new("資産合計", &["101"]),
            Item::new("流動資産合計", &["50"]),
            Item::new("固定資産合計", &["50"]),
        ];
        assert_eq!(check(&items, Some(1_000_000))[0].status, Status::Passed);
        assert_eq!(check(&items, Some(1))[0].status, Status::Failed);
    }

    #[test]
    fn missing_or_unreadable_is_unknown() {
        let items = vec![
            Item::new("売上総利益", &["40"]),
            Item::new("売上高", &["1OO"]),
            Item::new("売上原価", &["60"]),
        ];
        assert_eq!(check(&items, None)[0].status, Status::Unknown);
        assert_eq!(check(&items[..2], None)[0].status, Status::Unknown);
    }

    #[test]
    fn trial_balance() {
        let headings = [Some("借方"), Some("貸方")];
        let rows = |sales: &str| {
            vec![
                Item::new("現金", &["100", ""]),
                Item::new("売上高", &["", sales]),
                Item::new("合計", &["100", "100"]),
            ]
        };
        let status = |sales| -> Vec<Status> {
            check_trial_balance(&rows(sales), &headings)
                .iter()
                .map(|c| c.status)
                .collect()
        };
        assert_eq!(status("100"), [Status::Passed; 3]);
        assert_eq!(
            status("180"),
            [Status::Passed, Status::Passed, Status::Failed]
        );
        assert_eq!(status("1OO")[2], Status::Unknown);
        assert!(check_trial_balance(&rows("100"), &[None, None]).is_empty());
    }

    #[test]
    fn note_number_joined_to_an_amount() {
        let items = vec![
            Item::new("売上総利益", &["1,919,695"]),
            Item::new("売上高", &["7,597,622"]),
            Item::new("売上原価", &["25, 677, 927"]),
        ];
        let check = &check(&items, Some(1_000))[0];
        assert_eq!(check.status, Status::Failed);
        assert_eq!(check.suggestions.len(), 1);
        assert_eq!(check.suggestions[0].text, "5,677,927");
        // "*1,3 91,240" with the marks lost.
        assert!(without_note_number("1 , 391, 240").contains(&"91,240".to_owned()));
    }

    #[test]
    fn totals_of_the_rows_above() {
        let rows = |goods: &str| {
            vec![
                Item::new("現金", &["100", "110"]),
                Item::new("商品", &["200", goods]),
                Item::new("流動資産合計", &["300", "330"]),
                Item::new("建物", &["900", "900"]),
                Item::new("減価償却累計額", &["△400", "△500"]),
                Item::new("建物（純額）", &["500", "400"]),
                Item::new("土地", &["50", "50"]),
                Item::new("固定資産合計", &["550", "450"]),
                Item::new("資産合計", &["850", "780"]),
            ]
        };
        let checks = check_sums(&rows("220"), Some(1), 2);
        assert_eq!(checks.len(), 8);
        assert!(checks.iter().all(|c| c.status == Status::Passed));
        let bad: Vec<_> = check_sums(&rows("270"), Some(1), 2)
            .into_iter()
            .filter(|c| c.status == Status::Failed)
            .collect();
        assert_eq!(bad.len(), 1);
        assert_eq!(
            (bad[0].column, bad[0].items.as_slice()),
            (1, &[2, 0, 1][..])
        );
    }

    #[test]
    fn between_income_and_cash_flows() {
        let statement = |kind, unit, amount: &str| Statement {
            kind: Some(kind),
            consolidated: Some(true),
            ifrs: false,
            unit: Some(unit),
            columns: vec![crate::financial::Column {
                heading: None,
                period: Some(Period::Current),
            }],
            items: vec![Item::new("税引前当期純利益", &[amount])],
        };
        let status = |cash: &str| {
            let checks = check_between(&[
                statement(Kind::IncomeStatement, 1_000, "5,000"),
                statement(Kind::CashFlows, 1_000, cash),
            ]);
            assert_eq!(checks.len(), 2);
            (checks[0].status, checks[1].status)
        };
        assert_eq!(status("5,000"), (Status::Unknown, Status::Passed));
        assert_eq!(status("8,000"), (Status::Unknown, Status::Failed));
    }

    #[test]
    fn exchange_rates_after_the_increase() {
        let items = vec![
            Item::new("営業活動によるキャッシュ・フロー", &["500"]),
            Item::new("投資活動によるキャッシュ・フロー", &["△200"]),
            Item::new("財務活動によるキャッシュ・フロー", &["△100"]),
            Item::new("現金及び現金同等物の増減額", &["200"]),
            Item::new("現金及び現金同等物の期首残高", &["1,000"]),
            Item::new("現金及び現金同等物に係る換算差額", &["30"]),
            Item::new("現金及び現金同等物の期末残高", &["1,230"]),
        ];
        let checks = check(&items, None);
        assert_eq!(checks.len(), 2);
        assert!(checks.iter().all(|c| c.status == Status::Passed));
    }

    #[test]
    fn changes_in_equity() {
        let rows = |closing: &str| {
            vec![
                Item::new("当期首残高", &["100", "200", "300"]),
                Item::new("当期純利益", &["－", "50", "50"]),
                Item::new("当期末残高", &["100", closing, "350"]),
            ]
        };
        let failed = |closing: &str| {
            let checks = check(&rows(closing), None);
            assert!(checks.iter().any(|c| c.status == Status::Passed));
            checks.iter().filter(|c| c.status == Status::Failed).count()
        };
        assert_eq!(failed("250"), 0);
        // Wrong down the column and across the row.
        assert_eq!(failed("280"), 2);
    }

    #[test]
    fn cash_from_a_new_subsidiary() {
        let items = vec![
            Item::new("現金及び現金同等物の増減額（△は減少）", &["200"]),
            Item::new("現金及び現金同等物の期首残高", &["1,000"]),
            Item::new("新規連結に伴う現金及び現金同等物の増加額", &["44"]),
            Item::new("現金及び現金同等物の期末残高", &["1,244"]),
        ];
        assert_eq!(check(&items, None)[0].status, Status::Passed);
    }

    #[test]
    fn cash_flow_with_losses() {
        let items = vec![
            Item::new("営業活動によるキャッシュ・フロー", &["500"]),
            Item::new("投資活動によるキャッシュ・フロー", &["△700"]),
            Item::new("財務活動によるキャッシュ・フロー", &["－"]),
            Item::new("現金及び現金同等物の増減額（△は減少）", &["△200"]),
            Item::new("現金及び現金同等物の期首残高", &["1,000"]),
            Item::new("現金及び現金同等物の期末残高", &["800"]),
        ];
        let checks = check(&items, Some(1_000));
        assert_eq!(checks.len(), 2);
        assert!(
            checks.iter().all(|c| c.status == Status::Passed),
            "{checks:?}"
        );
    }
}

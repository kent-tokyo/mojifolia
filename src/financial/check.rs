//! Arithmetic relations between the totals of a statement.

use mojifolia_forms::{parse_amount, Parsed, Rect, Status, Suggestion, Value, ValueType};
use serde::Serialize;

use super::concept;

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
            Some(Value::from_piece(&piece, a, ValueType::Amount))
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

const RULES: &[Rule] = &[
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
        let mut complete = true;
        for &(name, sign, optional) in rule.parts {
            match find(name) {
                // The total is on the left, so its parts count against it.
                Some(i) => used.push((i, -sign)),
                None => complete &= optional,
            }
        }
        // With none of the parts on the sheet the rule does not apply.
        if used.len() == 1 {
            continue;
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
                    for other in read(i).map_or(&[][..], |v| &v.alternatives) {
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

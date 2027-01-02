//! Account names of Japanese GAAP statements, mapped to the element names of
//! the EDINET taxonomy. Only exact names are matched; others stay unknown.

use mojifolia_forms::narrow;

const NAMES: &[(&str, &[&str])] = &[
    // Balance sheet
    (
        "CashAndDeposits",
        &["現金及び預金", "現金及び預貯金", "現金預金", "現預金"],
    ),
    ("CurrentAssets", &["流動資産合計", "流動資産計"]),
    ("NoncurrentAssets", &["固定資産合計", "固定資産計"]),
    (
        "PropertyPlantAndEquipment",
        &["有形固定資産", "有形固定資産合計"],
    ),
    ("IntangibleAssets", &["無形固定資産", "無形固定資産合計"]),
    (
        "InvestmentsAndOtherAssets",
        &["投資その他の資産", "投資その他の資産合計"],
    ),
    ("DeferredAssets", &["繰延資産合計"]),
    ("Assets", &["資産合計", "資産の部合計", "総資産"]),
    ("CurrentLiabilities", &["流動負債合計", "流動負債計"]),
    ("NoncurrentLiabilities", &["固定負債合計", "固定負債計"]),
    ("Liabilities", &["負債合計", "負債の部合計"]),
    ("CapitalStock", &["資本金"]),
    ("RetainedEarnings", &["利益剰余金", "利益剰余金合計"]),
    ("ShareholdersEquity", &["株主資本合計"]),
    ("NetAssets", &["純資産合計", "純資産の部合計"]),
    (
        "LiabilitiesAndNetAssets",
        &["負債純資産合計", "負債及び純資産合計", "負債・純資産合計"],
    ),
    // Profit and loss
    ("NetSales", &["売上高", "売上高合計"]),
    ("CostOfSales", &["売上原価", "売上原価合計"]),
    (
        "GrossProfit",
        &[
            "売上総利益",
            "売上総利益合計",
            "売上総利益又は売上総損失(△)",
        ],
    ),
    (
        "SellingGeneralAndAdministrativeExpenses",
        &["販売費及び一般管理費", "販売費及び一般管理費合計"],
    ),
    (
        "OperatingIncome",
        &["営業利益", "営業損失(△)", "営業利益又は営業損失(△)"],
    ),
    ("NonOperatingIncome", &["営業外収益合計"]),
    ("NonOperatingExpenses", &["営業外費用合計"]),
    (
        "OrdinaryIncome",
        &["経常利益", "経常損失(△)", "経常利益又は経常損失(△)"],
    ),
    ("ExtraordinaryIncome", &["特別利益合計"]),
    ("ExtraordinaryLoss", &["特別損失合計"]),
    (
        "IncomeBeforeIncomeTaxes",
        &[
            "税引前当期純利益",
            "税金等調整前当期純利益",
            "税引前当期純損失(△)",
            "税引前当期純利益又は税引前当期純損失(△)",
            "税金等調整前当期純損失(△)",
            "税金等調整前当期純利益又は税金等調整前当期純損失(△)",
        ],
    ),
    ("IncomeTaxes", &["法人税等合計"]),
    (
        "ProfitLoss",
        &["当期純利益", "当期純損失(△)", "当期純利益又は当期純損失(△)"],
    ),
    // Cash flows
    (
        "NetCashProvidedByUsedInOperatingActivities",
        &[
            "営業活動によるキャッシュ・フロー",
            "営業活動によるキャッシュフロー",
        ],
    ),
    (
        "NetCashProvidedByUsedInInvestmentActivities",
        &[
            "投資活動によるキャッシュ・フロー",
            "投資活動によるキャッシュフロー",
        ],
    ),
    (
        "NetCashProvidedByUsedInFinancingActivities",
        &[
            "財務活動によるキャッシュ・フロー",
            "財務活動によるキャッシュフロー",
        ],
    ),
    (
        "EffectOfExchangeRateChangeOnCashAndCashEquivalents",
        &["現金及び現金同等物に係る換算差額"],
    ),
    (
        "NetIncreaseDecreaseInCashAndCashEquivalents",
        &[
            "現金及び現金同等物の増減額(△は減少)",
            "現金及び現金同等物の増減額",
            "現金及び現金同等物の増加額",
        ],
    ),
    (
        "CashAndCashEquivalentsAtBeginning",
        &["現金及び現金同等物の期首残高"],
    ),
    (
        "CashAndCashEquivalentsAtEnd",
        &["現金及び現金同等物の期末残高"],
    ),
];

/// Account names of IFRS statements, mapped to the element names of the IFRS
/// part of the EDINET taxonomy (`jpigp_cor`).
const IFRS_NAMES: &[(&str, &[&str])] = &[
    ("CashAndCashEquivalentsIFRS", &["現金及び現金同等物"]),
    ("CurrentAssetsIFRS", &["流動資産合計"]),
    ("NonCurrentAssetsIFRS", &["非流動資産合計"]),
    ("AssetsIFRS", &["資産合計"]),
    ("TotalCurrentLiabilitiesIFRS", &["流動負債合計"]),
    // Spelled this way in the taxonomy.
    ("NonCurrentLabilitiesIFRS", &["非流動負債合計"]),
    ("LiabilitiesIFRS", &["負債合計"]),
    ("ShareCapitalIFRS", &["資本金"]),
    ("RetainedEarningsIFRS", &["利益剰余金"]),
    (
        "EquityAttributableToOwnersOfParentIFRS",
        &["親会社の所有者に帰属する持分合計"],
    ),
    ("EquityIFRS", &["資本合計"]),
    (
        "LiabilitiesAndEquityIFRS",
        &["負債及び資本合計", "負債及び資本の合計"],
    ),
    ("RevenueIFRS", &["売上収益"]),
    ("CostOfSalesIFRS", &["売上原価"]),
    ("GrossProfitIFRS", &["売上総利益"]),
    (
        "SellingGeneralAndAdministrativeExpensesIFRS",
        &["販売費及び一般管理費", "販売費及び一般管理費等"],
    ),
    ("OtherIncomeIFRS", &["その他の収益"]),
    ("OtherExpensesIFRS", &["その他の費用"]),
    (
        "OperatingProfitLossIFRS",
        &[
            "営業利益",
            "営業損失(△)",
            "営業利益(△は損失)",
            "営業利益又は営業損失(△)",
        ],
    ),
    ("FinanceIncomeIFRS", &["金融収益"]),
    ("FinanceCostsIFRS", &["金融費用"]),
    (
        "ProfitLossBeforeTaxIFRS",
        &[
            "税引前利益",
            "税引前当期利益",
            "税引前損失(△)",
            "税引前利益(△は損失)",
        ],
    ),
    ("IncomeTaxExpenseIFRS", &["法人所得税費用"]),
    (
        "ProfitLossIFRS",
        &[
            "当期利益",
            "当期損失(△)",
            "当期利益(△は損失)",
            "当期利益又は当期損失(△)",
        ],
    ),
    (
        "NetCashProvidedByUsedInOperatingActivitiesIFRS",
        &["営業活動によるキャッシュ・フロー"],
    ),
    (
        "NetCashProvidedByUsedInInvestingActivitiesIFRS",
        &["投資活動によるキャッシュ・フロー"],
    ),
    (
        "NetCashProvidedByUsedInFinancingActivitiesIFRS",
        &["財務活動によるキャッシュ・フロー"],
    ),
    (
        "EffectOfExchangeRateChangesOnCashAndCashEquivalentsIFRS",
        &[
            "現金及び現金同等物の為替変動による影響",
            "現金及び現金同等物の為替変動による影響額",
            "現金及び現金同等物に係る為替変動による影響",
            "現金及び現金同等物に係る為替変動による影響額",
            "現金及び現金同等物に係る換算差額",
            "現金及び現金同等物の為替換算による影響",
            "現金及び現金同等物に係る為替変動の影響額",
            "為替変動による現金及び現金同等物への影響",
            "為替変動による現金及び現金同等物への影響額",
        ],
    ),
    (
        "NetIncreaseDecreaseInCashAndCashEquivalentsIFRS",
        &[
            "現金及び現金同等物の増減額(△は減少)",
            "現金及び現金同等物の増減額",
            "現金及び現金同等物の増加額",
        ],
    ),
    // The balances of the cash flows have no elements of their own.
    (
        "CashAndCashEquivalentsAtBeginningIFRS",
        &["現金及び現金同等物の期首残高"],
    ),
    (
        "CashAndCashEquivalentsAtEndIFRS",
        &["現金及び現金同等物の期末残高"],
    ),
];

/// Japanese forms of characters that recognition sometimes returns in the
/// traditional or simplified form. Used for matching only.
fn modern(c: char) -> char {
    match c {
        '產' => '産',
        '剩' => '剰',
        '殘' => '残',
        '營' => '営',
        '經' => '経',
        '稅' => '税',
        '當' => '当',
        _ => c,
    }
}

/// A name without spaces, note marks and list numbers, in one bracket width.
fn key(label: &str) -> String {
    let mut s: String = label
        .chars()
        .map(narrow)
        .map(modern)
        .filter(|c| !c.is_whitespace())
        .collect();
    // Note references: "※1" or "*1,2" after the name.
    if let Some(at) = s.find(['※', '*']) {
        s.truncate(at);
    }
    let s = s.trim_start_matches(|c: char| {
        c.is_ascii_digit() || ".、".contains(c) || ('Ⅰ'..='Ⅻ').contains(&c)
    });
    // Note numbers after the name, as in "売上収益6,15".
    s.trim_end_matches(|c: char| c.is_ascii_digit() || ",，、".contains(c))
        .to_owned()
}

/// The EDINET element name for an account name, if it is a known one.
pub fn concept(label: &str) -> Option<&'static str> {
    find(NAMES, label)
}

/// The element name of an account of an IFRS statement.
pub(super) fn ifrs_concept(label: &str) -> Option<&'static str> {
    find(IFRS_NAMES, label)
}

/// Whether the name is one that only IFRS statements use.
pub(super) fn is_ifrs_name(label: &str) -> bool {
    let name = key(label);
    name.contains("為替変動")
        || name.contains("為替換算による影響")
        || name.starts_with("法人所得税")
        || name == "減価償却費及び償却費"
        || [
            "非流動資産合計",
            "非流動負債合計",
            "資本合計",
            "売上収益",
            "税引前利益",
            "法人所得税費用",
        ]
        .contains(&name.as_str())
}

fn find(names: &[(&'static str, &[&str])], label: &str) -> Option<&'static str> {
    let wanted = key(label);
    names
        .iter()
        .find(|(_, names)| names.iter().any(|n| key(n) == wanted))
        .map(|(concept, _)| *concept)
}

#[cfg(test)]
mod tests {
    use super::concept;

    #[test]
    fn spaces_numbers_and_notes() {
        assert_eq!(concept("現 金 及 び 預 金"), Some("CashAndDeposits"));
        assert_eq!(concept("Ⅰ　売上高"), Some("NetSales"));
        assert_eq!(concept("売上原価※1,2"), Some("CostOfSales"));
        assert_eq!(concept("営業損失（△）"), Some("OperatingIncome"));
        assert_eq!(concept("流動資產合計"), Some("CurrentAssets"));
        assert_eq!(concept("受取手形"), None);
        assert_eq!(concept("流動資産"), None);
    }
}

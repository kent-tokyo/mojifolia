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
    s.to_owned()
}

/// The EDINET element name for an account name, if it is a known one.
pub fn concept(label: &str) -> Option<&'static str> {
    let wanted = key(label);
    NAMES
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

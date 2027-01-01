use mojifolia_forms::{Document, Parsed, Piece, Rect, Status};
use mojifolia_invoice::{read, Invoice, Kind};

/// Rows of `(x, text)`, 30 apart.
fn document(rows: &[&[(f64, &str)]]) -> Document {
    let pieces = rows.iter().enumerate().flat_map(|(r, row)| {
        row.iter().map(move |&(x, text)| {
            let y = 40.0 + 30.0 * r as f64;
            let width = 14.0 * text.chars().count() as f64;
            let mut piece = Piece::new(1, Rect::new(x, y, x + width, y + 20.0), text);
            piece.line_id = Some(format!("r{r}"));
            piece
        })
    });
    Document::from_pieces(pieces.collect())
}

const INVOICE: &[&[(f64, &str)]] = &[
    &[(300.0, "請求書")],
    &[
        (40.0, "サンプル物産株式会社 御中"),
        (500.0, "請求書番号: INV-001"),
    ],
    &[(500.0, "発行日 2027年5月10日")],
    &[
        (40.0, "ご請求金額"),
        (220.0, "¥17,060-"),
        (500.0, "架空商事株式会社"),
    ],
    &[(500.0, "登録番号 T7000012050002")],
    &[
        (40.0, "取引日"),
        (160.0, "品名"),
        (400.0, "数量"),
        (500.0, "単価"),
        (620.0, "金額"),
    ],
    &[
        (40.0, "2027/4/2"),
        (160.0, "りんご ※"),
        (410.0, "10"),
        (500.0, "500"),
        (620.0, "5,000"),
    ],
    &[
        (40.0, "2027/4/9"),
        (160.0, "コピー用紙"),
        (410.0, "5"),
        (500.0, "2,200"),
        (620.0, "11,000"),
    ],
    &[(400.0, "小計"), (620.0, "16,000")],
    &[
        (160.0, "10%対象"),
        (400.0, "11,000"),
        (500.0, "消費税"),
        (620.0, "1,100"),
    ],
    &[
        (160.0, "1%対象"),
        (400.0, "5,000"),
        (500.0, "消費税"),
        (620.0, "50"),
    ],
    &[(40.0, "お支払期限: 2027年6月30日")],
    &[(40.0, "振込先 架空銀行 本店 普通 1234567")],
];

fn text(value: &Option<mojifolia_forms::Value>) -> &str {
    match value.as_ref().map(|v| &v.parsed) {
        Some(Parsed::Text(t) | Parsed::Date(t)) => t,
        _ => "",
    }
}

fn status(invoice: &Invoice, rule: &str) -> Status {
    invoice
        .validation
        .checks
        .iter()
        .find(|c| c.rule == rule)
        .unwrap_or_else(|| panic!("no rule {rule}"))
        .status
}

#[test]
fn a_qualified_invoice_with_two_rates() {
    // 16,000 + 1,150 would be 17,150: the total on the page is wrong.
    let invoice = read(&document(INVOICE));
    assert_eq!(invoice.document_type, Kind::Qualified);
    assert_eq!(text(&invoice.invoice_number), "INV-001");
    assert_eq!(text(&invoice.issue_date), "2027-05-10");
    assert_eq!(text(&invoice.due_date), "2027-06-30");
    assert_eq!(text(&invoice.recipient), "サンプル物産株式会社");
    assert_eq!(text(&invoice.issuer.name), "架空商事株式会社");
    assert_eq!(text(&invoice.issuer.registration_number), "T7000012050002");
    assert_eq!(invoice.items.len(), 2);
    assert!(invoice.items[0].reduced);
    let summary: Vec<_> = invoice
        .tax_summary
        .iter()
        .map(|l| {
            let amount = |v: &Option<mojifolia_forms::Value>| v.as_ref().and_then(|v| v.amount());
            (l.rate, amount(&l.amount), amount(&l.tax), l.tax_included)
        })
        .collect();
    assert_eq!(
        summary,
        [
            (10, Some(11000), Some(1100), Some(false)),
            (1, Some(5000), Some(50), Some(false))
        ]
    );
    assert_eq!(invoice.bank_account.len(), 1);
    for rule in [
        "tax_10",
        "tax_1",
        "item_1",
        "item_2",
        "items_sum_10",
        "items_sum_1",
        "rate_1_on_date",
    ] {
        assert_eq!(status(&invoice, rule), Status::Passed, "{rule}");
    }
    let total = invoice
        .validation
        .checks
        .iter()
        .find(|c| c.rule == "total")
        .unwrap();
    assert_eq!(
        (total.status, total.difference),
        (Status::Failed, Some(-90))
    );
    assert_eq!(invoice.validation.arithmetic, Status::Failed);
    assert!(invoice.validation.missing_qualified.is_empty());
    assert!(invoice.to_json().contains("jp_qualified_invoice"));
}

#[test]
fn another_reading_of_a_wrong_figure_is_suggested() {
    let mut rows = INVOICE.to_vec();
    rows[3] = &[(40.0, "ご請求金額"), (220.0, "¥17,160-")];
    let mut pieces: Vec<Piece> = document(&rows).pieces().cloned().collect();
    for p in &mut pieces {
        if p.text == "¥17,160-" {
            p.alternatives = vec!["¥17,150-".into()];
        }
    }
    let invoice = read(&Document::from_pieces(pieces));
    let total = invoice
        .validation
        .checks
        .iter()
        .find(|c| c.rule == "total")
        .unwrap();
    assert_eq!(total.status, Status::Failed);
    assert_eq!(
        total.suggestion.as_ref().map(|s| s.text.as_str()),
        Some("¥17,150-")
    );
}

#[test]
fn a_receipt_with_tax_included() {
    let invoice = read(&document(&[
        &[(100.0, "架空マート株式会社")],
        &[(100.0, "登録番号T1234567890123")],
        &[(100.0, "2027年3月3日 12:05")],
        &[(40.0, "お茶 ※"), (300.0, "¥108")],
        &[(40.0, "ノート"), (300.0, "¥330")],
        &[(40.0, "合計"), (300.0, "¥438")],
        &[(40.0, "(10%対象 ¥330 内消費税 ¥30)")],
        &[(40.0, "( 8%対象 ¥108 内消費税 ¥8)")],
    ]));
    assert_eq!(invoice.document_type, Kind::Simplified);
    assert_eq!(text(&invoice.issue_date), "2027-03-03");
    assert_eq!(status(&invoice, "tax_10"), Status::Passed);
    assert_eq!(status(&invoice, "tax_8"), Status::Passed);
    assert_eq!(status(&invoice, "total"), Status::Passed);
    assert_eq!(invoice.tax_summary[0].tax_included, Some(true));
    // The number of a sole proprietor or a misreading.
    assert!(invoice.validation.warnings[0].contains("registration number"));
}

#[test]
fn nothing_is_invented_for_other_text() {
    let invoice = read(&document(&[&[(10.0, "本日は晴天なり")]]));
    assert_eq!(invoice.validation.arithmetic, Status::Unknown);
    assert!(invoice.total.is_none() && invoice.tax_summary.is_empty());
    assert!(invoice.validation.missing_simplified.len() >= 5);
}

use mojifolia_forms::{Document, Parsed, Piece, Rect, Status};
use mojifolia_invoice::{
    check_account, read, to_jp_pint, AccountStatus, Invoice, Kind, KnownAccount, PintSettings,
};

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

fn amounts(invoice: &Invoice) -> Vec<i64> {
    invoice
        .items
        .iter()
        .filter_map(|i| i.amount.as_ref()?.amount())
        .collect()
}

#[test]
fn a_receipt_lists_its_items_without_headings() {
    let invoice = read(&document(&[
        &[(100.0, "サンプルマート中央店")],
        &[(100.0, "TEL 000-0000-0000")],
        &[(100.0, "2026年8月3日 18:38")],
        &[(40.0, "牛乳※"), (300.0, "¥420")],
        &[(60.0, "2コ × 単210")],
        &[(40.0, "3点×@¥100")],
        &[(40.0, "食パン※"), (300.0, "¥300")],
        &[(40.0, "値引"), (300.0, "-¥20")],
        &[(40.0, "洗剤")],
        &[(60.0, "2個 X 150円"), (300.0, "300円")],
        &[(40.0, "小計"), (300.0, "¥1,000")],
        &[(40.0, "合計"), (300.0, "¥1,000")],
        &[(40.0, "お預り"), (300.0, "¥2,000")],
        &[(40.0, "お釣り"), (300.0, "¥1,000")],
        &[(40.0, "お買上点数"), (300.0, "8点")],
    ]));
    assert_eq!(amounts(&invoice), [420, 300, -20, 300]);
    let counts: Vec<_> = invoice
        .items
        .iter()
        .map(|i| match i.quantity.as_ref().map(|q| &q.parsed) {
            Some(Parsed::Decimal { digits, .. }) => *digits,
            _ => 1,
        })
        .collect();
    assert_eq!(counts, [2, 3, 1, 2]);
    assert!(invoice.items[0].reduced);
    assert_eq!(text(&invoice.issuer.name), "サンプルマート中央店");
    assert_eq!(text(&invoice.payment_method), "cash");
    assert_eq!(text(&invoice.transaction_time), "18:38");
    assert_eq!(text(&invoice.phone), "000-0000-0000");
    for rule in ["subtotal", "change", "item_1", "item_2", "item_4"] {
        assert_eq!(status(&invoice, rule), Status::Passed, "{rule}");
    }
}

#[test]
fn a_wrong_change_and_a_missing_item_are_found() {
    let invoice = read(&document(&[
        &[(40.0, "ノート"), (300.0, "¥330")],
        &[(40.0, "小計"), (300.0, "¥660")],
        &[(40.0, "合計"), (300.0, "¥660")],
        &[(40.0, "お預り"), (300.0, "¥1,000")],
        &[(40.0, "お釣り"), (300.0, "¥240")],
    ]));
    assert_eq!(status(&invoice, "subtotal"), Status::Failed);
    assert_eq!(status(&invoice, "change"), Status::Failed);
}

#[test]
fn a_slip_number_is_not_a_price() {
    let invoice = read(&document(&[
        &[(40.0, "標準洗濯 7kg"), (300.0, "300円")],
        &[(40.0, "機械"), (200.0, "1234")],
        &[(40.0, "合計"), (300.0, "300円")],
    ]));
    assert_eq!(amounts(&invoice), [300]);
}

#[test]
fn the_examples_of_the_tax_agency() {
    // A count column, a note after a price and a tax on the next row.
    let invoice = read(&document(&[
        &[(40.0, "ボールペン"), (160.0, "1点"), (300.0, "¥218")],
        &[(40.0, "たばこ"), (300.0, "¥580"), (420.0, "税込")],
        &[(40.0, "税抜10%対象"), (300.0, "¥745")],
        &[(80.0, "消費税"), (300.0, "¥74")],
        &[(40.0, "合計"), (300.0, "¥819")],
    ]));
    assert_eq!(amounts(&invoice), [218, 580]);
    assert_eq!(text(&invoice.items[0].description), "ボールペン");
    assert_eq!(status(&invoice, "tax_10"), Status::Passed);
    assert_eq!(status(&invoice, "total"), Status::Passed);
    assert_eq!(status(&invoice, "items_sum"), Status::Unknown);
}

#[test]
fn a_total_that_was_not_compared_is_not_passed() {
    // The subtotal agrees with the items, but nothing confirms the total.
    let invoice = read(&document(&[
        &[(40.0, "ノート"), (300.0, "¥330")],
        &[(40.0, "小計"), (300.0, "¥330")],
        &[(40.0, "消費税(10%)"), (300.0, "¥33")],
        &[(40.0, "合計"), (300.0, "¥393")],
    ]));
    assert_eq!(status(&invoice, "subtotal"), Status::Passed);
    assert_eq!(invoice.validation.arithmetic, Status::Unknown);
    let review = &invoice.validation.review;
    assert!(review.contains(&"total_not_confirmed".to_owned()));
    assert!(review.contains(&"tax_10_not_checked".to_owned()));
}

#[test]
fn a_tax_without_its_base_is_checked_against_the_subtotal() {
    let invoice = read(&document(&[
        &[(40.0, "小計(税抜)"), (300.0, "52,400")],
        &[(40.0, "消費税(10%)"), (300.0, "5,240")],
        &[(40.0, "税込ご請求額"), (300.0, "57,640円")],
    ]));
    assert_eq!(status(&invoice, "total"), Status::Passed);
    assert_eq!(invoice.validation.arithmetic, Status::Passed);
}

#[test]
fn returns_are_taken_off_the_sales_of_their_rate() {
    let invoice = read(&document(&[
        &[(300.0, "支払通知書")],
        &[(40.0, "合計金額"), (300.0, "54,600円")],
        &[(40.0, "10%対象 33,000円 消費税 3,000円")],
        &[(40.0, "8%対象 21,600円 消費税 1,600円")],
        &[(40.0, "返品合計金額"), (300.0, "▲11,000円")],
        &[(40.0, "10%対象 ▲11,000円 消費税 ▲1,000円")],
        &[(40.0, "支払金額合計(税込)"), (300.0, "43,600円")],
    ]));
    assert_eq!(
        invoice.total.as_ref().and_then(|v| v.amount()),
        Some(43_600)
    );
    assert_eq!(invoice.returns.len(), 1);
    for rule in ["tax_10", "tax_8", "return_tax_10", "total"] {
        assert_eq!(status(&invoice, rule), Status::Passed, "{rule}");
    }
    assert!(invoice.validation.review.is_empty());
}

#[test]
fn items_go_on_to_a_page_without_headings() {
    let piece = |page, x: f64, row: f64, text: &str| {
        let y = 40.0 + 30.0 * row;
        let width = 14.0 * text.chars().count() as f64;
        Piece::new(page, Rect::new(x, y, x + width, y + 20.0), text)
    };
    let invoice = read(&Document::from_pieces(vec![
        piece(1, 40.0, 0.0, "品名"),
        piece(1, 500.0, 0.0, "金額"),
        piece(1, 40.0, 1.0, "ノート"),
        piece(1, 500.0, 1.0, "300"),
        piece(1, 40.0, 2.0, "次頁へ繰越"),
        piece(1, 500.0, 2.0, "300"),
        piece(2, 40.0, 0.0, "見本物産株式会社"),
        piece(2, 40.0, 1.0, "前頁より繰越"),
        piece(2, 500.0, 1.0, "300"),
        piece(2, 40.0, 2.0, "ペン"),
        piece(2, 500.0, 2.0, "200"),
        piece(2, 40.0, 3.0, "合計"),
        piece(2, 500.0, 3.0, "500"),
        piece(2, 40.0, 4.0, "備考の番号"),
        piece(2, 500.0, 4.0, "999"),
    ]));
    assert_eq!(amounts(&invoice), [300, 200]);
}

#[test]
fn a_return_invoice_is_named_as_one() {
    let invoice = read(&document(&[
        &[(300.0, "適格返還請求書")],
        &[(40.0, "10%対象 ▲15,400 消費税 ▲1,400")],
    ]));
    assert_eq!(invoice.document_type, Kind::Return);
    assert_eq!(status(&invoice, "tax_10"), Status::Passed);
}

#[test]
fn a_changed_account_is_noticed() {
    let invoice = read(&document(&[
        &[(500.0, "見本物産株式会社")],
        &[(500.0, "登録番号 T7000012050002")],
        &[(
            40.0,
            "お振込先:見本銀行(0999) 本店営業部(001) 普通預金 １２３４５６７",
        )],
        &[(40.0, "口座名義 ミホンブツサン(カ")],
    ]));
    let account = &invoice.accounts[0];
    assert_eq!(account.bank.as_deref(), Some("見本銀行"));
    assert_eq!(account.branch.as_deref(), Some("本店営業部"));
    assert_eq!(account.kind.as_deref(), Some("ordinary"));
    assert_eq!(account.number.as_deref(), Some("1234567"));
    assert_eq!(account.holder.as_deref(), Some("ミホンブツサン(カ"));
    let known = |issuer: &str, number: &str| {
        [KnownAccount {
            issuer: issuer.into(),
            number: number.into(),
            bank: Some("見本銀行".into()),
            branch: None,
        }]
    };
    let status = |k: &[KnownAccount]| check_account(&invoice, k);
    assert_eq!(
        status(&known("T7000012050002", "1234567")),
        AccountStatus::Matched
    );
    assert_eq!(
        status(&known("見本物産株式会社", "7654321")),
        AccountStatus::Changed
    );
    assert_eq!(
        status(&known("T1111111111111", "1234567")),
        AccountStatus::UnknownIssuer
    );
}

#[test]
fn a_dollar_total_alone_is_not_confirmed() {
    let invoice = read(&document(&[&[(40.0, "合計金額 $265.10")]]));
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    assert_ne!(invoice.validation.arithmetic, Status::Passed);
}

#[test]
fn a_dollar_invoice_with_its_tax_in_yen() {
    let invoice = read(&document(&[
        &[
            (40.0, "品名"),
            (400.0, "数量"),
            (500.0, "単価"),
            (620.0, "金額"),
        ],
        &[
            (40.0, "利用料"),
            (410.0, "2"),
            (500.0, "$120.50"),
            (620.0, "$241.00"),
        ],
        &[(40.0, "10%対象 $241.00 消費税 $24.10")],
        &[(40.0, "消費税額(円換算) ¥3,615 (1USD=150.00円)")],
        &[(40.0, "合計金額"), (620.0, "$265.10")],
    ]));
    assert_eq!(invoice.currency.as_deref(), Some("USD"));
    assert_eq!(invoice.items.len(), 1);
    assert!(matches!(
        invoice.total.as_ref().map(|v| &v.parsed),
        Some(Parsed::Money { currency: Some(c), digits: 26510, scale: 2 }) if c == "USD"
    ));
    let line = &invoice.tax_summary[0];
    assert!(line.tax_in_yen.is_some());
    for rule in ["tax_10", "item_1", "items_sum", "total", "tax_in_yen_10"] {
        assert_eq!(status(&invoice, rule), Status::Passed, "{rule}");
    }
    assert_eq!(invoice.validation.arithmetic, Status::Passed);
    assert!(
        invoice.validation.review.is_empty(),
        "{:?}",
        invoice.validation.review
    );
}

#[test]
fn an_english_bill_in_yen() {
    let invoice = read(&document(&[
        &[(40.0, "Tax Invoice")],
        &[(40.0, "TOTAL AMOUNT"), (500.0, "JPY 1,100")],
        &[(40.0, "Total JCT Amount at 10%"), (500.0, "JPY 100")],
        &[(
            40.0,
            "Example Cloud G.K. Registration Number: T7000012050002",
        )],
    ]));
    assert_eq!(invoice.currency, None);
    assert_eq!(invoice.total.as_ref().and_then(|v| v.amount()), Some(1100));
    assert_eq!(text(&invoice.issuer.name), "Example Cloud G.K.");
    assert_eq!(
        invoice.tax_summary[0].tax.as_ref().and_then(|v| v.amount()),
        Some(100)
    );
}

#[test]
fn a_name_set_one_character_at_a_time() {
    let row: Vec<(f64, &str)> = ["見", "本", "商", "事", "株", "式", "会", "社"]
        .iter()
        .enumerate()
        .map(|(i, &c)| (300.0 + 30.0 * i as f64, c))
        .collect();
    let invoice = read(&document(&[&[(40.0, "注文書")], &row]));
    assert_eq!(text(&invoice.issuer.name), "見本商事株式会社");
}

#[test]
fn a_receipt_is_headed_by_the_shop_and_branch() {
    let invoice = read(&document(&[
        &[(40.0, "SAMPLE MART")],
        &[(40.0, "領収書")],
        &[(40.0, "見本駅前店")],
        &[(40.0, "見本商事株式会社")],
        &[(40.0, "合計"), (300.0, "¥110")],
    ]));
    assert_eq!(text(&invoice.issuer.name), "SAMPLE MART 見本駅前店");
    assert_eq!(text(&invoice.issuer.company), "見本商事株式会社");
    let review = &invoice.validation.review;
    assert!(review.contains(&"issuer_not_confirmed".to_owned()));
}

#[test]
fn a_total_apart_from_its_label_needs_a_second_place() {
    let rows: [&[(f64, &str)]; 3] = [
        &[(40.0, "サンプルマート中央店")],
        &[(40.0, "合計")],
        &[(300.0, "¥990")],
    ];
    let total = |i: &Invoice| i.total.as_ref().and_then(|v| v.amount());
    assert_eq!(total(&read(&document(&rows))), None);
    let mut paid = rows.to_vec();
    paid.push(&[(40.0, "クレジット"), (300.0, "¥990")]);
    assert_eq!(total(&read(&document(&paid))), Some(990));
}

#[test]
fn a_tax_without_its_rate_takes_the_rate_the_total_shows() {
    let invoice = read(&document(&[
        &[(40.0, "サンプルマート中央店")],
        &[(40.0, "合計"), (300.0, "¥1,100")],
        &[(40.0, "内消費税等"), (300.0, "¥100")],
    ]));
    assert_eq!(invoice.tax_summary[0].rate, 10);
    assert_eq!(
        invoice.tax_summary[0].tax.as_ref().and_then(|v| v.amount()),
        Some(100)
    );
}

#[test]
fn items_without_a_sum_are_to_be_compared() {
    let invoice = read(&document(&[
        &[(40.0, "ノート"), (300.0, "¥330")],
        &[(40.0, "合計"), (300.0, "¥990")],
    ]));
    let review = &invoice.validation.review;
    assert!(review.contains(&"items_not_confirmed".to_owned()));
}

fn pint_invoice(total: &str) -> Invoice {
    read(&document(&[
        &[(300.0, "請求書")],
        &[
            (40.0, "サンプル物産株式会社 御中"),
            (500.0, "請求書番号: INV-002"),
        ],
        &[(500.0, "発行日 2027年5月10日")],
        &[(500.0, "見本商事株式会社")],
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
            (160.0, "紙 <A4> & 封筒"),
            (410.0, "5"),
            (500.0, "2,200"),
            (620.0, "11,000"),
        ],
        &[
            (160.0, "10%対象"),
            (400.0, "11,000"),
            (500.0, "消費税"),
            (620.0, "1,100"),
        ],
        &[
            (160.0, "8%対象"),
            (400.0, "5,000"),
            (500.0, "消費税"),
            (620.0, "400"),
        ],
        &[(40.0, "ご請求金額"), (220.0, total)],
    ]))
}

fn endpoints() -> PintSettings {
    let mut settings = PintSettings::default();
    settings.seller.endpoint = Some("0221:T7000012050002".into());
    settings.buyer.endpoint = Some("0188:1234567890123".into());
    settings
}

#[test]
fn an_invoice_is_written_as_jp_pint() {
    let xml = to_jp_pint(&pint_invoice("¥17,500"), &endpoints()).unwrap();
    for part in [
        "<cbc:CustomizationID>urn:peppol:pint:billing-1@jp-1</cbc:CustomizationID>",
        "<cbc:ID>INV-002</cbc:ID>",
        "<cbc:StartDate>2027-04-02</cbc:StartDate><cbc:EndDate>2027-04-09</cbc:EndDate>",
        "<cbc:CompanyID>T7000012050002</cbc:CompanyID>",
        "<cbc:TaxAmount currencyID=\"JPY\">1500</cbc:TaxAmount>",
        "<cbc:PayableAmount currencyID=\"JPY\">17500</cbc:PayableAmount>",
        "&lt;A4&gt; &amp;",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
}

#[test]
fn jp_pint_is_not_written_from_what_is_missing_or_wrong() {
    let missing = to_jp_pint(&pint_invoice("¥17,600"), &PintSettings::default()).unwrap_err();
    for what in ["seller_endpoint", "buyer_endpoint", "total_does_not_match"] {
        assert!(missing.contains(&what.to_owned()), "{missing:?}");
    }
}

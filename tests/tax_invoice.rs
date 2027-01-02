//! Built-in tax invoice templates on sample text.

use mojifolia::forms::{Document, Parsed, Piece, Rect, Status};
use mojifolia::tax_invoice;

fn document(rows: &[&[(f64, &str)]]) -> Document {
    let pieces = rows.iter().enumerate().flat_map(|(r, row)| {
        row.iter().map(move |&(left, text)| {
            let top = 40.0 * r as f64;
            let width = 8.0 * text.chars().count() as f64;
            Piece::new(1, Rect::new(left, top, left + width, top + 16.0), text)
        })
    });
    Document::from_pieces(pieces.collect())
}

fn status(read: &tax_invoice::TaxInvoice, rule: &str) -> Status {
    read.extraction
        .checks
        .iter()
        .find(|c| c.rule == rule)
        .unwrap_or_else(|| panic!("no check {rule}"))
        .status
}

fn text(read: &tax_invoice::TaxInvoice, field: &str) -> String {
    match &read.extraction.fields[field].parsed {
        Parsed::Text(t) | Parsed::Date(t) => t.clone(),
        other => panic!("{field} is {other:?}"),
    }
}

#[test]
fn korean_supplier_and_recipient_stand_side_by_side() {
    let read = tax_invoice::read(&document(&[
        &[(0.0, "전자세금계산서")],
        &[
            (0.0, "등록번호"),
            (80.0, "123-45-67891"),
            (300.0, "등록번호"),
            (380.0, "123-45-67890"),
        ],
        &[(0.0, "작성일자"), (150.0, "공급가액"), (300.0, "세액")],
        &[(0.0, "2027-04-01"), (150.0, "10,000"), (300.0, "1,000")],
        &[(0.0, "합계금액")],
        &[(0.0, "11,000")],
    ]))
    .unwrap();
    assert_eq!(read.template, "kr.tax_invoice");
    assert_eq!(text(&read, "supplier_id"), "1234567891");
    assert_eq!(text(&read, "recipient_id"), "1234567890");
    assert_eq!(status(&read, "supplier_id_check_digit"), Status::Passed);
    assert_eq!(status(&read, "recipient_id_check_digit"), Status::Failed);
    assert_eq!(status(&read, "tax_rate"), Status::Passed);
    assert_eq!(status(&read, "total"), Status::Passed);
}

#[test]
fn chinese_total_in_words_has_to_agree() {
    let read = tax_invoice::read(&document(&[
        &[(0.0, "电子发票（普通发票）")],
        &[(0.0, "发票号码：12345678901234567890")],
        &[(0.0, "开票日期：2027年04月01日")],
        &[
            (0.0, "合"),
            (20.0, "计"),
            (200.0, "¥100.00"),
            (320.0, "¥13.00"),
        ],
        &[
            (0.0, "价税合计（大写）⊗壹佰壹拾肆圆整"),
            (300.0, "（小写）¥113.00"),
        ],
    ]))
    .unwrap();
    assert_eq!(read.template, "cn.fapiao");
    assert_eq!(text(&read, "date"), "2027-04-01");
    assert_eq!(status(&read, "total"), Status::Passed);
    assert_eq!(status(&read, "total_in_words"), Status::Failed);
}

#[test]
fn german_amounts_have_a_decimal_comma() {
    let read = tax_invoice::read(&document(&[
        &[(0.0, "Rechnung")],
        &[(0.0, "Rechnungsdatum: 01.04.2027")],
        &[(0.0, "USt-IdNr.: DE 136 695 976")],
        &[(0.0, "Nettobetrag"), (300.0, "1.000,00 €")],
        &[(0.0, "Umsatzsteuer 19 %"), (300.0, "190,00 €")],
        &[(0.0, "Rechnungsbetrag"), (300.0, "1.190,00 €")],
    ]))
    .unwrap();
    assert_eq!(read.template, "vat.de");
    assert_eq!(text(&read, "date"), "2027-04-01");
    assert_eq!(status(&read, "supplier_vat_id_check_digit"), Status::Passed);
    assert_eq!(status(&read, "tax_rate"), Status::Passed);
    assert_eq!(status(&read, "total"), Status::Passed);
}

#[test]
fn taiwanese_number_and_year_of_the_republic() {
    let read = tax_invoice::read(&document(&[
        &[(0.0, "電子發票證明聯")],
        &[(0.0, "AB-12345678")],
        &[(0.0, "中華民國116年4月1日")],
        &[(0.0, "賣方12345675"), (200.0, "買方12345672")],
        &[(0.0, "銷售額合計 100")],
        &[(0.0, "營業稅 6")],
        &[(0.0, "總計 106")],
    ]))
    .unwrap();
    assert_eq!(read.template, "tw.uniform_invoice");
    assert_eq!(text(&read, "invoice_number"), "AB12345678");
    assert_eq!(text(&read, "date"), "2027-04-01");
    assert_eq!(status(&read, "seller_id_check_digit"), Status::Passed);
    assert_eq!(status(&read, "buyer_id_check_digit"), Status::Failed);
    assert_eq!(status(&read, "total"), Status::Passed);
    assert_eq!(status(&read, "tax_rate"), Status::Failed);
}

#[test]
fn other_documents_are_not_tax_invoices() {
    assert!(tax_invoice::read(&document(&[&[(0.0, "御見積書")], &[(0.0, "合計 100")]])).is_none());
}

//! Built-in trade templates on invented documents.

use mojifolia::forms::{Document, Piece, Rect, Status};
use mojifolia::trade;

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

#[test]
fn commercial_invoice_is_read_and_checked() {
    let read = trade::read(&document(&[
        &[(0.0, "COMMERCIAL INVOICE")],
        &[(0.0, "Invoice No.: EX-1"), (400.0, "Update 1999-01-01")],
        &[(0.0, "Date: Apr. 8, 2027")],
        &[
            (0.0, "Description"),
            (300.0, "Quantity"),
            (420.0, "Unit Price"),
            (560.0, "Amount"),
        ],
        &[
            (0.0, "Wall clocks"),
            (300.0, "100"),
            (420.0, "12.50"),
            (560.0, "1,250.00"),
        ],
        &[
            (0.0, "Desk lamps"),
            (300.0, "10"),
            (420.0, "3.00"),
            (560.0, "31.00"),
        ],
        &[(0.0, "Total Amount"), (560.0, "USD 1,281.00")],
    ]))
    .unwrap();
    assert_eq!(read.template, "trade.commercial_invoice");
    assert_eq!(read.extraction.fields["date"].raw, "Apr. 8, 2027");
    assert_eq!(read.extraction.tables[0].rows.len(), 2);
    let status: Vec<(&str, Status)> = read
        .extraction
        .checks
        .iter()
        .map(|c| (c.rule.as_str(), c.status))
        .collect();
    assert_eq!(
        status,
        [
            ("item_amount_1", Status::Passed),
            ("item_amount_2", Status::Failed),
            ("total", Status::Passed),
        ]
    );
}

#[test]
fn values_beside_labels_of_a_declaration() {
    let read = trade::read(&document(&[
        &[(0.0, "輸出申告書")],
        &[(130.0, "東京都千代田区")],
        &[(0.0, "輸出者住所氏名"), (300.0, "積込港"), (360.0, "東京")],
        &[(140.0, "税関 三郎")],
        &[
            (0.0, "品"),
            (60.0, "名"),
            (150.0, "統計品目番号"),
            (300.0, "数"),
            (340.0, "量"),
            (450.0, "申告価格(F.O.B)"),
        ],
        &[
            (0.0, "USED MOTOR"),
            (150.0, "8703.22-910"),
            (310.0, "10"),
            (450.0, "2,500"),
            (500.0, "000"),
        ],
        &[(0.0, "VEHICLE")],
    ]))
    .unwrap();
    let e = &read.extraction;
    assert_eq!(e.fields["loading_port"].raw, "東京");
    assert!(e.fields["exporter"].raw.contains("税関"));
    let cells = &e.tables[0].rows[0].cells;
    assert_eq!(cells["description"].raw, "USED MOTOR VEHICLE");
    assert_eq!(cells["fob_value"].raw, "2,500 000");
}

#[test]
fn other_documents_are_left_alone() {
    assert!(trade::read(&document(&[&[(0.0, "議事録")]])).is_none());
}

#[test]
fn tax_lines_of_an_import_declaration() {
    let read = |local: &str| {
        trade::read(&document(&[
            &[(0.0, "輸入(納税)申告書")],
            &[(0.0, "仕出人"), (150.0, "Specimen Ltd.")],
            &[
                (300.0, "5,439"),
                (370.0, "000"),
                (440.0, "3.2%"),
                (560.0, "174,048"),
            ],
            &[(300.0, "5,613,048"), (440.0, "7.8%"), (560.0, "437,814")],
            &[(300.0, "437,800"), (440.0, "22/78"), (560.0, local)],
            &[(300.0, "¥437,800-"), (440.0, "△消費税（欄）")],
            &[(300.0, "¥123,400-"), (440.0, "△地方消費税（欄）")],
        ]))
        .unwrap()
        .extraction
    };
    let right = read("123,482");
    assert!(
        right.checks.iter().all(|c| c.status == Status::Passed),
        "{:?}",
        right.checks
    );
    assert_eq!(right.tables[0].rows[0].cells["base"].raw, "5,439 000");
    let wrong = read("128,482");
    assert!(wrong.checks.iter().any(|c| c.status == Status::Failed));
}

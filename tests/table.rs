//! Tables from synthetic rules and boxes. No models.

mod common;

use common::line;
use mojifolia::{add_tables, build_page, find_rules, Page, Rules};

/// A 3x3 grid on a 400x200 mask. The first row merges columns 0 and 1, the
/// first column merges rows 1 and 2.
fn grid_mask() -> Rules {
    let (w, h) = (400, 200);
    let mut dark = vec![false; w * h];
    let mut hline = |y: usize, from: usize, to: usize| {
        (from..=to).for_each(|x| dark[y * w + x] = true);
    };
    hline(20, 20, 320);
    hline(60, 20, 320);
    hline(100, 120, 320);
    hline(140, 20, 320);
    for (x, from, to) in [
        (20, 20, 140),
        (120, 60, 140),
        (220, 20, 140),
        (320, 20, 140),
    ] {
        (from..=to).for_each(|y| dark[y * w + x] = true);
    }
    find_rules(&dark, w, h)
}

fn table_page() -> Page {
    let mut page = build_page(
        400,
        200,
        vec![
            line(30.0, 30.0, 150.0, 20.0, "品名, \"仕様\""),
            line(230.0, 30.0, 60.0, 20.0, "값"),
            line(30.0, 90.0, 60.0, 20.0, "结合"),
            line(130.0, 70.0, 60.0, 16.0, "第一行"),
            line(130.0, 84.0, 60.0, 14.0, "第二行"),
            line(130.0, 110.0, 180.0, 20.0, "跨列文字"),
            line(30.0, 170.0, 100.0, 20.0, "欄外注記"),
        ],
    );
    add_tables(&mut page, &grid_mask());
    page
}

#[test]
fn merged_empty_and_multi_line_cells() {
    let page = table_page();
    let t = &page.tables[0];
    assert_eq!((t.rows, t.cols, t.ruled), (3, 3, true));
    let shape: Vec<_> = t
        .cells
        .iter()
        .map(|c| (c.row, c.col, c.row_span, c.col_span))
        .collect();
    assert_eq!(
        shape,
        [
            (0, 0, 1, 2),
            (0, 2, 1, 1),
            (1, 0, 2, 1),
            (1, 1, 1, 1),
            (1, 2, 1, 1),
            (2, 1, 1, 1),
            (2, 2, 1, 1),
        ]
    );
    assert_eq!(t.cells[3].text, "第一行\n第二行");
    assert_eq!(t.cells[3].line_ids.len(), 2);
    // A line running across two cells is kept as unassigned, not split.
    assert_eq!(t.unassigned.len(), 1);
    assert!(page.plain_text().contains("欄外注記"));
    assert_eq!(Page::from_json(&page.to_json().unwrap()).unwrap(), page);
}

#[test]
fn csv_quotes_and_keeps_columns_aligned() {
    let csv = table_page().tables[0].to_csv();
    assert_eq!(
        csv,
        "\"品名, \"\"仕様\"\"\",,값\r\n结合,\"第一行\n第二行\",\r\n,,\r\n"
    );
}

#[test]
fn aligned_boxes_without_rules_form_a_table() {
    let mut boxes = Vec::new();
    for (row, cells) in [["品番", "数量"], ["AB-012", "3"], ["CD-7", "−20"]]
        .iter()
        .enumerate()
    {
        for (col, text) in cells.iter().enumerate() {
            boxes.push(line(
                50.0 + 250.0 * col as f64,
                50.0 + 40.0 * row as f64,
                80.0,
                24.0,
                text,
            ));
        }
    }
    boxes.push(line(50.0, 300.0, 300.0, 24.0, "表の外の本文です"));
    let mut page = build_page(600, 400, boxes);
    add_tables(&mut page, &Rules::default());
    assert_eq!(page.tables.len(), 1);
    assert!(!page.tables[0].ruled);
    assert_eq!(
        page.tables[0].to_csv(),
        "品番,数量\r\nAB-012,3\r\nCD-7,−20\r\n"
    );
}

#[test]
fn a_frame_or_plain_paragraphs_are_not_tables() {
    let mut page = build_page(
        400,
        200,
        (0..4)
            .map(|i| line(20.0, 20.0 + 30.0 * i as f64, 300.0, 20.0, "本文"))
            .collect(),
    );
    add_tables(&mut page, &Rules::default());
    assert!(page.tables.is_empty());
}

/// A 400x300 mask with the given rules: (position, from, to).
fn mask(horizontal: &[(usize, usize, usize)], vertical: &[(usize, usize, usize)]) -> Rules {
    let (w, h) = (400, 300);
    let mut dark = vec![false; w * h];
    for &(y, from, to) in horizontal {
        (from..=to).for_each(|x| dark[y * w + x] = true);
    }
    for &(x, from, to) in vertical {
        (from..=to).for_each(|y| dark[y * w + x] = true);
    }
    find_rules(&dark, w, h)
}

fn csv(rules: &Rules, boxes: &[(f64, f64, &str)]) -> String {
    let lines = boxes.iter().map(|&(x, y, t)| line(x, y, 60.0, 16.0, t));
    let mut page = build_page(400, 300, lines.collect());
    add_tables(&mut page, rules);
    page.tables[0].to_csv()
}

#[test]
fn a_table_without_side_borders_keeps_its_outer_columns() {
    let rules = mask(
        &[(20, 20, 380), (60, 20, 380), (100, 20, 380)],
        &[(140, 20, 100), (260, 20, 100)],
    );
    let boxes = [
        (40.0, 30.0, "name"),
        (170.0, 30.0, "amount"),
        (290.0, 30.0, "CAS"),
        (40.0, 70.0, "rosin"),
        (170.0, 70.0, "12.5"),
        (290.0, 70.0, "8050-09-7"),
    ];
    assert_eq!(
        csv(&rules, &boxes),
        "name,amount,CAS\r\nrosin,12.5,8050-09-7\r\n"
    );
}

#[test]
fn a_table_without_a_bottom_rule_keeps_its_body() {
    let rules = mask(
        &[(20, 20, 380), (60, 20, 380)],
        &[(20, 20, 280), (200, 20, 280), (380, 20, 280)],
    );
    let boxes = [
        (40.0, 30.0, "CAS"),
        (220.0, 30.0, "%"),
        (40.0, 70.0, "111-76-2"),
        (220.0, 70.0, "<1"),
    ];
    assert_eq!(csv(&rules, &boxes), "CAS,%\r\n111-76-2,<1\r\n");
}

#[test]
fn review_flags_without_changing_text() {
    let mut page = build_page(200, 50, vec![line(0.0, 0.0, 100.0, 20.0, "入ロ AB-012")]);
    page.lines[0].language = mojifolia::Language::Ja;
    page.review();
    assert_eq!(page.lines[0].text, "入ロ AB-012");
    assert_eq!(Page::corrected_text(&page.lines[0]), "入口 AB-012");
    assert!(page.validate().is_ok());
}

#[test]
fn rows_without_rules_in_ruled_columns_are_split() {
    let rules = mask(
        &[(20, 20, 380), (60, 20, 380), (200, 20, 380)],
        &[(20, 20, 200), (200, 20, 200), (380, 20, 200)],
    );
    let boxes = [
        (40.0, 30.0, "CAS"),
        (220.0, 30.0, "%"),
        (40.0, 70.0, "111-76-2"),
        (220.0, 70.0, "<1"),
        // The amount wraps.
        (220.0, 88.0, "(wt)"),
        (40.0, 130.0, "67-63-0"),
        (220.0, 130.0, "5"),
    ];
    assert_eq!(
        csv(&rules, &boxes),
        "CAS,%\r\n111-76-2,\"<1\n(wt)\"\r\n67-63-0,5\r\n"
    );
    // Wrapped text in one column is not a second row.
    let boxes = [
        (40.0, 30.0, "CAS"),
        (220.0, 30.0, "%"),
        (40.0, 70.0, "200 ppm"),
        (220.0, 70.0, "日本産業衛生"),
        (220.0, 90.0, "学会"),
    ];
    assert_eq!(
        csv(&rules, &boxes),
        "CAS,%\r\n200 ppm,\"日本産業衛生\n学会\"\r\n"
    );
}

#[test]
fn a_wrapped_cell_does_not_end_a_table_without_rules() {
    let boxes = [
        (20.0, 20.0, "name"),
        (150.0, 20.0, "CAS"),
        (280.0, 20.0, "GHS"),
        (20.0, 60.0, "rosin"),
        (150.0, 60.0, "8050-09-7"),
        (280.0, 60.0, "H317"),
        (280.0, 78.0, "H412"),
        (20.0, 110.0, "toluene"),
        (150.0, 110.0, "108-88-3"),
        (280.0, 110.0, "H225"),
    ];
    assert_eq!(
        csv(&Rules::default(), &boxes),
        "name,CAS,GHS\r\nrosin,8050-09-7,\"H317\nH412\"\r\ntoluene,108-88-3,H225\r\n"
    );
}

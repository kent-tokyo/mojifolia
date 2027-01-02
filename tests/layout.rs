//! Reading order, margin notes and ruby, from boxes only. No models.

mod common;

use common::line;
use mojifolia::{
    build_page, build_page_in, build_page_with_rules, Page, Role, Rule, Rules, Transform,
};

fn page(boxes: &[(f64, f64, f64, f64, &str)]) -> Page {
    build_page(
        1000,
        1000,
        boxes
            .iter()
            .map(|&(x, y, w, h, t)| line(x, y, w, h, t))
            .collect(),
    )
}

#[test]
fn heading_then_left_column_then_right_column() {
    let p = page(&[
        (520.0, 100.0, 400.0, 30.0, "r1"),
        (50.0, 100.0, 400.0, 30.0, "l1"),
        (520.0, 150.0, 400.0, 30.0, "r2"),
        (50.0, 150.0, 400.0, 30.0, "l2"),
        (520.0, 200.0, 400.0, 30.0, "r3"),
        (50.0, 200.0, 400.0, 30.0, "l3"),
        (150.0, 30.0, 700.0, 40.0, "title"),
    ]);
    assert_eq!(p.plain_text(), "title\nl1\nl2\nl3\nr1\nr2\nr3");
}

#[test]
fn short_label_value_pairs_are_read_in_rows() {
    let p = page(&[
        (50.0, 10.0, 80.0, 30.0, "name"),
        (300.0, 10.0, 80.0, 30.0, "A"),
        (50.0, 60.0, 80.0, 30.0, "lot"),
        (300.0, 60.0, 80.0, 30.0, "B"),
        (50.0, 110.0, 80.0, 30.0, "date"),
        (300.0, 110.0, 80.0, 30.0, "C"),
    ]);
    assert_eq!(p.plain_text(), "name\nA\nlot\nB\ndate\nC");
}

#[test]
fn margin_notes_on_either_side_follow_the_body() {
    for note_x in [20.0, 820.0] {
        let p = page(&[
            (note_x, 100.0, 100.0, 20.0, "note"),
            (200.0, 100.0, 550.0, 30.0, "a"),
            (200.0, 150.0, 550.0, 30.0, "b"),
            (200.0, 200.0, 550.0, 30.0, "c"),
        ]);
        assert_eq!(p.plain_text(), "a\nb\nc\nnote");
        assert_eq!(p.body_text(), "a\nb\nc");
        assert_eq!(p.lines[3].role, Role::MarginNote);
    }
}

#[test]
fn vertical_body_under_a_horizontal_heading_in_two_tiers() {
    let p = page(&[
        (500.0, 100.0, 30.0, 300.0, "upper-right"),
        (400.0, 100.0, 30.0, 300.0, "upper-left"),
        (500.0, 460.0, 30.0, 300.0, "lower-right"),
        (400.0, 460.0, 30.0, 300.0, "lower-left"),
        (350.0, 30.0, 250.0, 40.0, "heading"),
    ]);
    assert_eq!(
        p.plain_text(),
        "heading\nupper-right\nupper-left\nlower-right\nlower-left"
    );
}

#[test]
fn ruby_above_a_horizontal_line_is_attached_to_the_characters_under_it() {
    let mut base = line(100.0, 100.0, 200.0, 40.0, "漢字です");
    // As from the recognizer: a span starts near the middle of its glyph.
    base.chars = (0..4)
        .map(|i| mojifolia::CharSpan {
            start: i * 3,
            end: (i + 1) * 3,
            quad: mojifolia::Quad::from_rect(125.0 + 50.0 * i as f64, 100.0, 50.0, 40.0),
            estimated: true,
            score: None,
        })
        .collect();
    let p = build_page(
        400,
        200,
        vec![base, line(105.0, 82.0, 90.0, 16.0, "かんじ")],
    );
    assert_eq!(p.lines[1].role, Role::Ruby);
    let parent = p.lines[1].parent.as_ref().unwrap();
    assert_eq!((parent.start, parent.end), (0, 6));
    assert_eq!(p.body_text(), "漢字です");
    assert_eq!(p.annotated_text(), "漢字《かんじ》です");
    assert_eq!(p.plain_text(), "漢字です\nかんじ");
    assert_eq!(Page::from_json(&p.to_json().unwrap()).unwrap(), p);
}

#[test]
fn ruby_of_two_words_in_one_box_is_split_and_attached_to_the_kanji() {
    let spans = |text: &str, xs: &[f64], y: f64| -> Vec<mojifolia::CharSpan> {
        text.char_indices()
            .zip(xs)
            .map(|((start, c), &x)| mojifolia::CharSpan {
                start,
                end: start + c.len_utf8(),
                quad: mojifolia::Quad::from_rect(x, y, 10.0, 20.0),
                estimated: true,
                score: None,
            })
            .collect()
    };
    let mut base = line(100.0, 100.0, 200.0, 40.0, "秋が来た");
    base.chars = spans(&base.text, &[120.0, 170.0, 220.0, 270.0], 100.0);
    let mut ruby = line(110.0, 82.0, 140.0, 18.0, "あきく");
    ruby.chars = spans(&ruby.text, &[115.0, 129.0, 225.0], 82.0);
    let p = build_page(400, 200, vec![base, ruby]);
    assert_eq!(p.annotated_text(), "秋《あき》が来《く》た");
}

#[test]
fn ruby_right_of_a_vertical_line_and_zhuyin_are_separate_roles() {
    let p = page(&[
        (100.0, 100.0, 40.0, 300.0, "漢字"),
        (142.0, 120.0, 14.0, 80.0, "かんじ"),
        (300.0, 100.0, 40.0, 300.0, "注音"),
        (342.0, 120.0, 14.0, 80.0, "ㄓㄨˋ"),
    ]);
    let roles: Vec<Role> = p.lines.iter().map(|l| l.role).collect();
    assert_eq!(roles, [Role::Body, Role::Zhuyin, Role::Body, Role::Ruby]);
}

#[test]
fn ambiguous_or_full_size_kana_stay_independent() {
    let ambiguous = page(&[
        (100.0, 100.0, 200.0, 40.0, "一"),
        (100.0, 100.0, 200.0, 40.0, "二"),
        (110.0, 82.0, 60.0, 16.0, "かな"),
    ]);
    assert!(ambiguous.lines.iter().all(|l| l.parent.is_none()));
    let full = page(&[
        (100.0, 100.0, 200.0, 40.0, "漢字"),
        (100.0, 50.0, 100.0, 40.0, "かな"),
    ]);
    assert_eq!(full.plain_text(), "かな\n漢字");
}

#[test]
fn skewed_page_keeps_rows_when_deskewed() {
    // Two lines of two parts each on a page tilted by 6 degrees.
    let tilt = Transform::rotate(-0.1);
    let mut lines = Vec::new();
    for (x, y, t) in [(0.0, 100.0, "a"), (600.0, 100.0, "b"), (0.0, 140.0, "c")] {
        let mut l = line(x, y, 300.0, 30.0, t);
        l.quad = tilt.apply_quad(l.quad);
        lines.push(l);
    }
    let level = tilt.inverse().unwrap();
    let p = build_page_in(1000, 300, lines.clone(), level);
    assert_eq!(p.plain_text(), "a\nb\nc");
    assert_eq!(p.lines[0].quad, lines[0].quad);
}

#[test]
fn two_tables_side_by_side_are_read_one_after_the_other() {
    let mut boxes = Vec::new();
    let names: Vec<String> = (0..16)
        .map(|i| format!("name{}", "x".repeat(i + 1)))
        .collect();
    for row in 0..8 {
        let y = 100.0 + 40.0 * row as f64;
        for (side, x) in [(0, 50.0), (1, 520.0)] {
            boxes.push((x, y, 150.0, 30.0, names[side * 8 + row].as_str()));
            boxes.push((x + 190.0, y, 80.0, 30.0, "12.5"));
            boxes.push((x + 300.0, y, 80.0, 30.0, "7%"));
        }
    }
    let text = page(&boxes).plain_text();
    let first_of_right = text.find(&names[8]).unwrap();
    assert!(text.find(&names[7]).unwrap() < first_of_right);
    assert!(text.starts_with(&format!("{}\n12.5\n7%\n{}", names[0], names[1])));
}

#[test]
fn a_ruled_table_is_read_cell_by_cell() {
    use mojifolia::{build_page_with_rules, Rule, Rules, Transform};

    // Two rows, two columns; the first cell of each row wraps.
    let rule = |at, from, to| Rule { at, from, to };
    let rules = Rules {
        horizontal: [100.0, 200.0, 300.0]
            .map(|y| rule(y, 100.0, 700.0))
            .to_vec(),
        vertical: [100.0, 400.0, 700.0]
            .map(|x| rule(x, 100.0, 300.0))
            .to_vec(),
    };
    let lines = [
        (110.0, 110.0, "a1"),
        (410.0, 120.0, "b"),
        (110.0, 150.0, "a2"),
        (110.0, 210.0, "c"),
        (410.0, 220.0, "d"),
    ]
    .iter()
    .map(|&(x, y, t)| line(x, y, 100.0, 30.0, t))
    .collect();
    let p = build_page_with_rules(1000, 1000, lines, Transform::IDENTITY, &rules);
    assert_eq!(p.plain_text(), "a1\na2\nb\nc\nd");
}

#[test]
fn a_form_with_long_values_is_still_read_in_rows() {
    // Names and values seven line heights wide are a form, not two columns of
    // prose.
    let mut boxes = Vec::new();
    let texts = ["a", "1a", "b", "2b", "c", "3c"];
    for row in 0..3 {
        let y = 100.0 + 50.0 * row as f64;
        boxes.push((50.0, y, 210.0, 30.0, texts[row * 2]));
        boxes.push((400.0, y, 210.0, 30.0, texts[row * 2 + 1]));
    }
    assert_eq!(page(&boxes).plain_text(), "a\n1a\nb\n2b\nc\n3c");
}

#[test]
fn long_columns_of_equal_width_are_read_one_after_the_other() {
    // Lines seven line heights wide, as in a narrow newspaper column.
    let texts: Vec<String> = (0..40).map(|i| format!("t{i:02}")).collect();
    let mut boxes = Vec::new();
    for row in 0..20 {
        let y = 20.0 + 40.0 * row as f64;
        boxes.push((50.0, y, 210.0, 30.0, texts[row].as_str()));
        boxes.push((300.0, y, 210.0, 30.0, texts[20 + row].as_str()));
    }
    assert_eq!(page(&boxes).plain_text(), texts.join("\n"));
}

#[test]
fn the_pages_of_an_opened_vertical_book_are_read_one_after_the_other() {
    // Two pages of two columns, each with two tiers, side by side.
    let mut boxes = Vec::new();
    for (x, name) in [(700.0, "a"), (640.0, "b"), (260.0, "c"), (200.0, "d")] {
        boxes.push((x, 50.0, 30.0, 200.0, format!("{name}1")));
        boxes.push((x, 300.0, 30.0, 200.0, format!("{name}2")));
    }
    let boxes: Vec<_> = boxes
        .iter()
        .map(|(x, y, w, h, t)| line(*x, *y, *w, *h, t))
        .collect();
    let p = build_page(1000, 600, boxes);
    assert_eq!(p.plain_text(), "a1\nb1\na2\nb2\nc1\nd1\nc2\nd2");
}

#[test]
fn a_rule_down_a_dense_page_separates_its_columns() {
    // Narrow columns, which without the rule are read in rows.
    let mut boxes = Vec::new();
    for row in 0..45 {
        let y = 20.0 + 20.0 * f64::from(row);
        boxes.push(line(50.0, y, 100.0, 15.0, &format!("l{row}")));
        boxes.push(line(250.0, y, 100.0, 15.0, &format!("r{row}")));
    }
    let rules = Rules {
        horizontal: Vec::new(),
        vertical: vec![Rule {
            at: 200.0,
            from: 10.0,
            to: 930.0,
        }],
    };
    let p = build_page_with_rules(400, 1000, boxes, Transform::IDENTITY, &rules);
    let text = p.plain_text();
    assert!(text.starts_with("l0\nl1\nl2"), "{text}");
    assert!(text.contains("l44\nr0\nr1"), "{text}");
}

#[test]
fn vertical_columns_on_a_horizontal_page_are_read_right_to_left() {
    // Beside the horizontal lines, and below them.
    for (x, y) in [(260.0, 200.0), (60.0, 200.0)] {
        let mut boxes = vec![
            (x + 40.0, y, 20.0, 200.0, "right column"),
            (x, y, 20.0, 200.0, "left column"),
        ];
        boxes.extend([
            (20.0, 20.0, 200.0, 20.0, "horizontal 0"),
            (20.0, 60.0, 200.0, 20.0, "horizontal 1"),
            (20.0, 100.0, 200.0, 20.0, "horizontal 2"),
        ]);
        assert_eq!(
            page(&boxes).plain_text(),
            "horizontal 0\nhorizontal 1\nhorizontal 2\nright column\nleft column"
        );
    }
}

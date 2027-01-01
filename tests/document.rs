//! Document model tests. No model files and no network.

mod common;

use common::{fake_page, line};
use mojifolia::{
    build_page, from_ocrs_cjk_json, Candidate, CharSpan, Direction, Language, LineStatus, Page,
    PageStatus, Quad, Transform,
};

const SAMPLES: [(Language, &[&str]); 4] = [
    (
        Language::Ja,
        &["取り扱い", "一・ー ロ・口 髙橋", "ｱｲｳ っゃゅょ"],
    ),
    (Language::ZhHans, &["发展 头发 干燥", "中文，AB-012。"]),
    (Language::ZhHant, &["發展 頭髮 乾燥 臺灣", "ㄓㄨˋ ㄧㄣ"]),
    (Language::Ko, &["한글 문서", "값 읽기 漢字 AB 12"]),
];

#[test]
fn json_round_trip_keeps_text_and_coordinates_for_every_language() {
    for (language, texts) in SAMPLES {
        let page = fake_page(language, texts);
        let back = Page::from_json(&page.to_json().unwrap()).unwrap();
        assert_eq!(back, page);
        assert_eq!(back.plain_text(), texts.join("\n"));
        assert!(page
            .to_json()
            .unwrap()
            .contains("\"schema_version\": \"1.2\""));
    }
}

#[test]
fn decomposed_and_variant_characters_are_not_normalized() {
    // Combining dakuten, ideographic variation selector, conjoining jamo,
    // CJK compatibility ideograph, extension B, full-width and minus signs.
    let text = "か\u{3099} 葛\u{E0100} \u{1112}\u{1161}\u{11AB} \u{FA11} \u{20B9F} ＡＢ −20";
    let page = fake_page(Language::Ja, &[text]);
    let back = Page::from_json(&page.to_json().unwrap()).unwrap();
    assert_eq!(back.plain_text().as_bytes(), text.as_bytes());
}

#[test]
fn blank_and_failed_pages_differ() {
    assert_eq!(build_page(10, 10, vec![]).status, PageStatus::Blank);
    let failed = build_page(10, 10, vec![line(0.0, 0.0, 5.0, 2.0, "")]);
    assert_eq!(failed.status, PageStatus::Failed);
}

#[test]
fn unrecognized_lines_are_kept() {
    let page = build_page(
        100,
        100,
        vec![
            line(0.0, 0.0, 50.0, 10.0, "a"),
            line(0.0, 20.0, 50.0, 10.0, ""),
            line(0.0, 40.0, 50.0, 10.0, "c"),
        ],
    );
    assert_eq!(page.status, PageStatus::Partial);
    assert_eq!(page.lines[1].status, LineStatus::Empty);
    assert_eq!(page.plain_text(), "a\n\nc");
}

#[test]
fn horizontal_lines_are_read_in_rows() {
    let page = build_page(
        300,
        100,
        vec![
            line(160.0, 12.0, 100.0, 20.0, "right"),
            line(10.0, 50.0, 100.0, 20.0, "below"),
            line(10.0, 10.0, 100.0, 20.0, "left"),
        ],
    );
    assert_eq!(page.plain_text(), "left\nright\nbelow");
}

#[test]
fn vertical_columns_are_read_right_to_left() {
    let page = build_page(
        100,
        300,
        vec![
            line(10.0, 10.0, 20.0, 200.0, "二"),
            line(60.0, 10.0, 20.0, 200.0, "一"),
        ],
    );
    assert_eq!(page.lines[0].direction, Direction::Vertical);
    assert_eq!(page.plain_text(), "一\n二");
}

#[test]
fn order_and_ids_are_stable_for_identical_boxes() {
    let make = || {
        build_page(
            100,
            100,
            vec![
                line(0.0, 0.0, 50.0, 10.0, "first"),
                line(0.0, 0.0, 50.0, 10.0, "second"),
            ],
        )
    };
    let page = make();
    assert_eq!(page, make());
    assert_eq!(page.plain_text(), "first\nsecond");
    assert_eq!(page.lines[0].id, "p1-l0001");
}

#[test]
fn rotation_and_scale_round_trip_within_one_pixel() {
    let quad = Quad::from_rect(13.0, 7.0, 101.0, 31.0);
    for transform in [
        Transform::rotate90_cw(480.0),
        Transform::scale(960.0 / 1837.0, 928.0 / 1777.0),
    ] {
        let back = transform
            .inverse()
            .unwrap()
            .apply_quad(transform.apply_quad(quad));
        for (a, b) in quad.0.iter().zip(back.0) {
            assert!((a.x - b.x).hypot(a.y - b.y) <= 1.0, "{a:?} {b:?}");
        }
    }
    assert!(Transform::scale(0.0, 1.0).inverse().is_none());
}

#[test]
fn byte_ranges_must_fall_on_characters_of_the_original() {
    let mut page = fake_page(Language::Ja, &["漢字"]);
    let candidate = |range| Candidate {
        text: "感".into(),
        range: Some(range),
        language: Language::Ja,
        reason: "test".into(),
        score: None,
    };
    page.lines[0].candidates = vec![candidate((0, 3))];
    assert!(page.validate().is_ok());
    page.lines[0].candidates = vec![candidate((1, 3))];
    assert!(page.validate().is_err());
    page.lines[0].candidates = vec![];
    page.lines[0].chars = vec![CharSpan {
        start: 3,
        end: 9,
        quad: page.lines[0].quad,
        estimated: true,
        score: None,
    }];
    assert!(page.to_json().is_err());
}

#[test]
fn non_finite_coordinates_are_rejected() {
    let page = build_page(10, 10, vec![line(f64::NAN, 0.0, 5.0, 2.0, "x")]);
    assert!(page.validate().is_err());
}

#[test]
fn predecessor_json_converts_to_the_same_document() {
    let json = r#"{"image_width":100,"image_height":50,"paragraphs":[{"lines":[
        {"text":"臺灣","words":[],"vertices":[[60,5],[10,5],[10,25],[60,25]]}]}]}"#;
    let page = from_ocrs_cjk_json(json).unwrap();
    assert_eq!(page.plain_text(), "臺灣");
    assert_eq!(page.lines[0].quad, Quad::from_rect(10.0, 5.0, 50.0, 20.0));
    assert!(from_ocrs_cjk_json("{}").is_err());
}

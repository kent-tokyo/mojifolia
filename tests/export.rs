use mojifolia::{build_page, CharSpan, Page, Quad, RecognizedLine, Score};

/// Two words with character positions, an unread line, and text that needs
/// escaping and has no positions.
fn page() -> Page {
    let mut first = RecognizedLine::text(Quad::from_rect(10.0, 10.0, 100.0, 20.0), "型番 AB");
    first.score = Some(Score {
        value: 0.5,
        model: "m".into(),
    });
    first.chars = [(0, 3, 10.0), (3, 6, 30.0), (7, 8, 70.0), (8, 9, 90.0)]
        .map(|(start, end, left)| CharSpan {
            start,
            end,
            quad: Quad::from_rect(left, 10.0, 20.0, 20.0),
            estimated: true,
            score: Some(0.9),
        })
        .to_vec();
    let unread = RecognizedLine::text(Quad::from_rect(10.0, 40.0, 100.0, 20.0), "");
    let last = RecognizedLine::text(Quad::from_rect(-5.0, 70.0, 400.0, 20.0), "a<b&\"c\"\u{1}");
    build_page(200, 100, vec![first, unread, last])
}

#[test]
fn tsv_has_tesseract_columns() {
    let tsv = page().to_tsv().unwrap();
    let rows: Vec<Vec<&str>> = tsv.lines().map(|l| l.split('\t').collect()).collect();
    assert!(rows.iter().all(|r| r.len() == 12));
    let levels: Vec<&str> = rows[1..].iter().map(|r| r[0]).collect();
    // Page, block, paragraph, then each line with its words.
    assert_eq!(levels, ["1", "2", "3", "4", "5", "5", "4", "4", "5"]);
    let word = &rows[5];
    assert_eq!(word[6..10], ["10", "10", "40", "20"]);
    assert_eq!(word[10].parse::<f32>().unwrap().round(), 90.0);
    assert_eq!(word[11], "型番");
    // Without character positions the word has the box of its line, clipped.
    assert_eq!(rows[9][6..11], ["0", "70", "200", "20", "-1"]);
}

#[test]
fn hocr_keeps_lines_and_escapes() {
    let hocr = page().to_hocr("a \"b\";.png").unwrap();
    assert_eq!(hocr.matches("class=\"ocr_line\"").count(), 3);
    assert_eq!(hocr.matches("class=\"ocrx_word\"").count(), 3);
    assert!(hocr.contains("image &quot;a _b__.png&quot;; bbox 0 0 200 100"));
    assert!(hocr.contains("bbox 70 10 110 30; x_wconf 90\">AB</span>"));
    assert!(hocr.contains("a&lt;b&amp;&quot;c&quot;\u{fffd}</span>"));
}

#[test]
fn alto_gives_every_line_a_string() {
    let alto = page().to_alto("page.png").unwrap();
    assert_eq!(alto.matches("<TextLine ").count(), 3);
    assert_eq!(alto.matches("<String ").count(), 4);
    assert_eq!(alto.matches("<SP/>").count(), 1);
    assert!(alto.contains("<String CONTENT=\"\" HPOS=\"10\" VPOS=\"40\""));
}

#[test]
fn page_xml_keeps_line_text() {
    let xml = page().to_page_xml("page.png").unwrap();
    assert!(xml.contains("<Unicode>型番 AB</Unicode>"));
    assert!(xml.contains("<TextEquiv><Unicode></Unicode></TextEquiv>"));
    assert!(xml.contains("points=\"0,70 200,70 200,90 0,90\""));
    assert_eq!(page().to_page_xml("page.png").unwrap(), xml);
}

#[test]
fn blank_pages_have_no_text_elements() {
    let blank = build_page(20, 10, Vec::new());
    assert!(!blank.to_hocr("").unwrap().contains("ocr_carea\" id"));
    assert!(!blank.to_alto("").unwrap().contains("TextBlock"));
    assert!(!blank.to_page_xml("x").unwrap().contains("TextRegion"));
    assert_eq!(blank.to_tsv().unwrap().lines().count(), 2);
}

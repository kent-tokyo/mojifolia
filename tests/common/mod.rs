//! Fake recognition results for tests only.

use mojifolia::{build_page, Language, Page, Quad, RecognizedLine};

pub fn line(x: f64, y: f64, w: f64, h: f64, text: &str) -> RecognizedLine {
    RecognizedLine::text(Quad::from_rect(x, y, w, h), text)
}

#[allow(dead_code)]
pub fn fake_page(language: Language, texts: &[&str]) -> Page {
    let lines = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut l = line(10.0, 10.0 + 40.0 * i as f64, 300.0, 30.0, t);
            l.language = language;
            l
        })
        .collect();
    build_page(640, 480, lines)
}

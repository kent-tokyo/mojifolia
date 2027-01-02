//! Tests that need the downloaded models (`mojifolia fetch-models`).
//!
//! Run with `cargo test --release --test real_models -- --ignored --nocapture`.
#![cfg(feature = "inference")]

use mojifolia::{Engine, Error, Language, Limits, Options, Page, PageStatus};

const LANGS: [&str; 4] = ["ja", "zh-Hans", "zh-Hant", "ko"];

fn engine() -> Engine {
    let path = std::env::var("MOJIFOLIA_MODELS").unwrap_or_else(|_| "models/local.toml".into());
    Engine::from_manifest(path).expect("fetch the models first, see docs/models.md")
}

fn sample(name: &str) -> (Vec<u8>, serde_json::Value) {
    let base = format!("tests/fixtures/pages/{name}");
    let truth = std::fs::read_to_string(format!("{base}.json")).unwrap();
    (
        std::fs::read(format!("{base}.png")).unwrap(),
        serde_json::from_str(&truth).unwrap(),
    )
}

#[test]
#[ignore = "needs model files"]
fn four_languages_produce_the_same_schema() {
    let engine = engine();
    for lang in LANGS {
        let language: Language = lang.parse().unwrap();
        let options = Options::default().with_language(language);
        let page = engine.recognize_bytes(&sample(lang).0, &options).unwrap();
        assert_eq!(page.status, PageStatus::Ok, "{lang}");
        assert_eq!(page.lines.len(), 6, "{lang}");
        assert_eq!(Page::from_json(&page.to_json().unwrap()).unwrap(), page);
    }
}

#[test]
#[ignore = "needs model files"]
fn models_in_memory_read_like_models_on_disk() {
    let text = std::fs::read_to_string("models/local.toml").unwrap();
    let files = text
        .lines()
        .filter_map(|l| l.split_once("path = \""))
        .map(|(_, path)| path.trim_end_matches('"'))
        .map(|path| {
            (
                path.into(),
                std::fs::read(format!("models/{path}")).unwrap(),
            )
        })
        .collect();
    let options = Options::default().with_language(Language::Ja);
    let read = |e: Engine| e.recognize_bytes(&sample("ja").0, &options).unwrap();
    let disk = Engine::from_manifest("models/local.toml").unwrap();
    assert_eq!(read(Engine::from_files(&text, files).unwrap()), read(disk));
}

/// The boxes of `detect` are the ones of `recognize`, without a recognizer.
#[test]
#[ignore = "needs model files"]
fn detection_finds_the_boxes_of_recognition() {
    let engine = engine();
    let text = std::fs::read_to_string("models/local.toml").unwrap();
    let only = text.split("[recognizers").next().unwrap();
    let file = |name: &str| {
        let path = only
            .lines()
            .filter_map(|l| l.strip_prefix("path = \""))
            .map(|l| l.trim_end_matches('"'))
            .find(|p| p.contains(name))
            .unwrap();
        (
            path.into(),
            std::fs::read(format!("models/{path}")).unwrap(),
        )
    };
    let detector = Engine::from_files(only, [file("det"), file("doc_ori")].into()).unwrap();
    let options = Options::default().with_orientation(true);
    let key = |q: &mojifolia::Quad| format!("{q:?}");
    let turned = ["turn90-ja", "turn180-ko", "turn270-zh-Hans"]
        .map(|n| std::fs::read(format!("tests/fixtures/layout/{n}.png")).unwrap());
    for bytes in LANGS.map(|l| sample(l).0).into_iter().chain(turned) {
        let found = detector.detect_bytes(&bytes, &options).unwrap();
        let page = engine.recognize_bytes(&bytes, &options).unwrap();
        let mut want: Vec<_> = page.lines.iter().map(|l| key(&l.quad)).collect();
        let mut got: Vec<_> = found.regions.iter().map(|r| key(&r.quad)).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want);
        assert!(found.regions.iter().all(|r| (0.0..=1.0).contains(&r.score)));
    }
    assert!(matches!(
        detector.recognize_bytes(&sample("ja").0, &Options::default()),
        Err(Error::LanguageUnsupported(_))
    ));
    let white = vec![255; 64 * 64 * 3];
    let blank = detector.detect_rgb(64, 64, &white, &options).unwrap();
    assert!(blank.regions.is_empty());
    let small = options.with_detection_max_side(320);
    let found = detector.detect_bytes(&sample("ja").0, &small).unwrap();
    assert_eq!(found.regions.len(), 6);

    // A part of the image gives boxes in the coordinates of the whole.
    let all = detector.detect_bytes(&sample("ja").0, &options).unwrap();
    let (_, top, _, bottom) = all.regions[2].quad.bounds();
    let band = [0, top as u32 - 8, all.width, (bottom - top) as u32 + 16];
    let part = detector
        .detect_bytes(&sample("ja").0, &options.with_region(band))
        .unwrap();
    assert_eq!((part.width, part.height), (all.width, all.height));
    assert_eq!(part.regions.len(), 1);
    let (a, b) = (part.regions[0].quad.bounds(), all.regions[2].quad.bounds());
    assert!(
        (a.0 - b.0).abs() < 8.0 && (a.1 - b.1).abs() < 8.0,
        "{a:?} {b:?}"
    );
    for bad in [
        [0, 0, 0, 10],
        [0, 0, all.width + 1, 10],
        [u32::MAX, 0, 2, 2],
    ] {
        assert!(matches!(
            detector.detect_bytes(&sample("ja").0, &options.with_region(bad)),
            Err(Error::InvalidOptions(_))
        ));
    }
}

#[test]
#[ignore = "needs model files"]
fn turned_pages_read_like_upright_ones() {
    let engine = engine();
    let options = Options::default()
        .with_language(Language::Ja)
        .with_orientation(true);
    let upright = engine.recognize_bytes(&sample("ja").0, &options).unwrap();
    for turn in [90, 180, 270] {
        let path = format!("tests/fixtures/layout/turn{turn}-ja.png");
        let page = engine
            .recognize_bytes(&std::fs::read(path).unwrap(), &options)
            .unwrap();
        assert_eq!(page.plain_text(), upright.plain_text(), "{turn}");
    }
}

#[test]
#[ignore = "needs model files"]
fn ruled_tables_keep_merged_and_empty_cells() {
    let engine = engine();
    for lang in LANGS {
        let options = Options::default()
            .with_language(lang.parse().unwrap())
            .with_tables(true);
        let path = format!("tests/fixtures/tables/ruled-{lang}.png");
        let page = engine
            .recognize_bytes(&std::fs::read(path).unwrap(), &options)
            .unwrap();
        assert_eq!(page.tables.len(), 1, "{lang}");
        let table = &page.tables[0];
        assert_eq!((table.rows, table.cols, table.cells.len()), (4, 3, 10));
        assert!(table.unassigned.is_empty(), "{lang}");
    }
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "needs model files"]
fn pdf_gets_one_text_layer_only() {
    use mojifolia::pdf::{add_text_layer, images_to_pdf, PageOutcome};
    let engine = engine();
    let options = Options::default().with_language(Language::Ja);
    let (pdf, pages) = images_to_pdf(&engine, &[sample("ja").0], &options, 150.0).unwrap();
    assert_eq!(pages.len(), 1);
    let (_, outcomes) = add_text_layer(&engine, &pdf, &options).unwrap();
    assert!(matches!(outcomes[..], [PageOutcome::HasText]));
}

/// Recognizer alone, on crops made from the ground-truth boxes.
#[test]
#[ignore = "needs model files"]
fn line_only_error_rate() {
    let engine = engine();
    for lang in LANGS {
        let (bytes, truth) = sample(lang);
        let page = image::load_from_memory(&bytes).unwrap().into_rgb8();
        let (mut errors, mut total) = (0, 0);
        for line in truth["lines"].as_array().unwrap() {
            let b: Vec<u32> = line["box"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u32)
                .collect();
            // A small margin, as the detector leaves one.
            let crop = image::imageops::crop_imm(
                &page,
                b[0] - 6,
                b[1] - 6,
                b[2] - b[0] + 12,
                b[3] - b[1] + 12,
            )
            .to_image();
            let got = engine
                .recognize_line_rgb(crop.width(), crop.height(), &crop, lang.parse().unwrap())
                .unwrap();
            let want = line["text"].as_str().unwrap();
            errors += distance(want, &got);
            total += want.chars().count();
        }
        println!(
            "{lang}: line CER {:.2}% ({errors}/{total})",
            100.0 * errors as f64 / total as f64
        );
    }
}

#[test]
#[ignore = "needs model files"]
fn bad_inputs_are_typed_errors() {
    let engine = engine();
    let options = Options::default();
    let png = sample("ja").0;
    assert!(matches!(
        engine.recognize_bytes(b"garbage", &options),
        Err(Error::ImageDecode(_))
    ));
    assert!(matches!(
        engine.recognize_bytes(&png[..png.len() / 2], &options),
        Err(Error::ImageDecode(_))
    ));
    assert!(matches!(
        engine.recognize_bytes(b"%PDF-1.7", &options),
        Err(Error::PdfUnsupported)
    ));
    let small = Limits {
        max_pixels: 100,
        ..Limits::default()
    };
    assert!(matches!(
        engine.recognize_bytes(&png, &options.with_limits(small)),
        Err(Error::LimitExceeded { .. })
    ));
    let white = vec![255; 64 * 64 * 3];
    let blank = engine.recognize_rgb(64, 64, &white, &options).unwrap();
    assert_eq!(blank.status, PageStatus::Blank);
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(x != y));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

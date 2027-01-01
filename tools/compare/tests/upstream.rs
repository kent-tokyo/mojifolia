//! Why upstream ocrs is not used as the backend: its public API cannot run the
//! PaddleOCR models. Needs `scripts/fetch-models.sh`.
//!
//! cargo test --release --manifest-path tools/compare/Cargo.toml -- --ignored --nocapture

use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use rten::Model;

const MODELS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models");

#[test]
#[ignore = "needs model files"]
fn upstream_rejects_paddle_detection_input() {
    let model = Model::load_file(format!("{MODELS}/PP-OCRv5_mobile_det_onnx/inference.onnx"))
        .expect("model loads in RTen");
    let pixels = vec![255u8; 320 * 320 * 3];
    let result = OcrEngine::new(OcrEngineParams::default().with_detection_model(Some(model)))
        .and_then(|engine| {
            let input = engine.prepare_input(ImageSource::from_bytes(&pixels, (320, 320)).unwrap())?;
            engine.detect_words(&input)
        });
    let error = result.expect_err("upstream unexpectedly runs the model");
    println!("detection: {error}");
}

#[test]
#[ignore = "needs model files"]
fn upstream_rejects_paddle_recognition_input() {
    let model = Model::load_file(format!("{MODELS}/PP-OCRv5_mobile_rec_onnx/inference.onnx"))
        .expect("model loads in RTen");
    let mut pixels = vec![255u8; 320 * 64 * 3];
    pixels[..3000].fill(0);
    let result = OcrEngine::new(OcrEngineParams::default().with_recognition_model(Some(model)))
        .and_then(|engine| {
            let input = engine.prepare_input(ImageSource::from_bytes(&pixels, (320, 64)).unwrap())?;
            let line = rten_rect();
            engine.recognize_text(&input, &[vec![line]])
        });
    match result {
        Err(error) => println!("recognition: {error}"),
        Ok(_) => panic!("upstream unexpectedly runs the model"),
    }
}

fn rten_rect() -> rten_imageproc::RotatedRect {
    rten_imageproc::RotatedRect::from_rect(rten_imageproc::Rect::from_tlhw(8, 8, 48, 300).to_f32())
}

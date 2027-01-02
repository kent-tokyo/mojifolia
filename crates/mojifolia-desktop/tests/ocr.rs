//! Needs the downloaded models (`scripts/fetch-models.sh`).

use std::time::Duration;

use mojifolia_desktop::{
    Backend, Element, Error, Frame, MojifoliaOcr, Rect, Search, Status, TextFinder, TextReader,
    Window,
};

struct Picture(Frame);

impl Backend for Picture {
    fn window(&mut self) -> Result<Window, Error> {
        Ok(Window {
            id: 1,
            rect: self.0.rect,
        })
    }

    fn elements(
        &mut self,
        _: std::time::Instant,
        _: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        Ok(true)
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        Ok(self.0.clone())
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        Ok(Vec::new())
    }
}

#[test]
#[ignore = "needs model files"]
fn a_line_is_found_in_a_picture_and_read_once() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let image = image::open(format!("{root}/tests/fixtures/pages/ja.png"))
        .unwrap()
        .into_rgb8();
    let (width, height) = image.dimensions();
    let frame = Frame {
        width,
        height,
        rgb: image.into_raw(),
        rect: Rect::new(0.0, 0.0, width.into(), height.into()),
    };
    let mut ocr = MojifoliaOcr::new(format!("{root}/models/local-v6.toml"))
        .with_detector(format!("{root}/models/local-detect.toml"));
    let boxes = ocr.detect(&frame, None).unwrap();
    let first = ocr.read(&frame, &boxes).unwrap();
    assert_eq!(first[0].0, "取り扱い説明書");
    let read = ocr.lines_read;
    assert_eq!(ocr.read(&frame, &boxes).unwrap(), first);
    assert_eq!(ocr.lines_read, read);

    let mut finder = TextFinder::new(Box::new(Picture(frame)), Some(Box::new(ocr)));
    let search = Search {
        timeout: Duration::from_secs(60),
        ..Search::default()
    };
    let result = finder.find("取り扱い説明書", &search).unwrap();
    assert_eq!(result.status, Status::Ok);
    assert_eq!(finder.detect_regions(None).hits.len(), 6);
}

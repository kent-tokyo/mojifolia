use std::sync::{Arc, Mutex};

use super::*;

#[derive(Default)]
struct State {
    elements: Vec<Element>,
    frame: Vec<u8>,
    captures: usize,
    detections: usize,
    /// (x, y, text) of the lines of the picture, at 2 pixels per point.
    lines: Vec<(f64, f64, &'static str)>,
    error: Option<Error>,
    elements_error: Option<Error>,
    secrets: Vec<Rect>,
    dirty: bool,
    seen: Vec<u8>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<State>>, Rect);

const AREA: Rect = Rect {
    x: -800.0,
    y: 100.0,
    width: 800.0,
    height: 600.0,
};

impl Backend for Fake {
    fn window(&mut self) -> Result<Window, Error> {
        match &self.0.lock().unwrap().error {
            Some(e) => Err(e.clone()),
            None => Ok(Window {
                id: 7,
                rect: self.1,
            }),
        }
    }

    fn elements(
        &mut self,
        _deadline: Instant,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        if let Some(e) = &self.0.lock().unwrap().elements_error {
            return Err(e.clone());
        }
        let elements = self.0.lock().unwrap().elements.clone();
        for element in elements {
            if !visit(element) {
                break;
            }
        }
        Ok(true)
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        let mut state = self.0.lock().unwrap();
        state.captures += 1;
        Ok(Frame {
            width: 1600,
            height: 1200,
            rgb: state.frame.clone(),
            rect: self.1,
        })
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        Ok(self.0.lock().unwrap().secrets.clone())
    }

    fn changed(&mut self) -> bool {
        self.0.lock().unwrap().dirty
    }
}

impl TextReader for Fake {
    fn prepare(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn detect(
        &mut self,
        frame: &Frame,
        region: Option<[u32; 4]>,
    ) -> Result<Vec<TextRegion>, Error> {
        let mut state = self.0.lock().unwrap();
        state.detections += 1;
        state.seen = frame.rgb.clone();
        let mut lines = state.lines.clone();
        lines.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        let inside = |x: f64, y: f64| {
            region.is_none_or(|[l, t, w, h]| {
                x >= f64::from(l)
                    && x < f64::from(l + w)
                    && y >= f64::from(t)
                    && y < f64::from(t + h)
            })
        };
        Ok(lines
            .into_iter()
            .filter(|&(x, y, _)| inside(x, y))
            .map(|(x, y, _)| TextRegion {
                quad: Quad::from_rect(x, y, 100.0, 40.0),
                score: 0.9,
            })
            .collect())
    }

    fn read(&mut self, _: &Frame, boxes: &[TextRegion]) -> Result<Vec<(String, f32)>, Error> {
        let state = self.0.lock().unwrap();
        Ok(boxes
            .iter()
            .map(|b| {
                let (x, y, ..) = b.quad.bounds();
                let line = state.lines.iter().find(|l| l.0 == x && l.1 == y);
                (line.map_or("", |l| l.2).to_owned(), 0.8)
            })
            .collect())
    }
}

fn setup(state: State, area: Rect) -> (TextFinder, Arc<Mutex<State>>) {
    let state = Arc::new(Mutex::new(State {
        frame: vec![255; 1600 * 1200 * 3],
        ..state
    }));
    let fake = Fake(state.clone(), area);
    let finder = TextFinder::new(Box::new(fake.clone()), Some(Box::new(fake)));
    (finder, state)
}

fn counts(state: &Mutex<State>) -> (usize, usize) {
    let state = state.lock().unwrap();
    (state.captures, state.detections)
}

fn button(text: &str, x: f64, y: f64) -> Element {
    Element {
        text: text.into(),
        rect: Rect::new(x, y, 60.0, 20.0),
    }
}

fn search() -> Search {
    Search::default()
}

#[test]
fn matching_is_exact_unless_asked() {
    let exact = search();
    assert!(matches("保存", " 保存 ", &exact));
    assert!(!matches("保存", "保存先", &exact));
    let contains = Search {
        matching: Match::Contains,
        ..exact
    };
    assert!(matches("保存", "保存先", &contains));
    assert!(!matches("OK", "ＯＫ", &exact));
    assert!(matches(
        "OK",
        "ＯＫ",
        &Search {
            nfkc: true,
            ..exact
        }
    ));
    assert!(matches("\u{30d0}", "\u{30cf}\u{3099}", &exact)); // NFC
}

#[test]
fn an_element_hit_needs_no_picture() {
    let state = State {
        elements: vec![
            button("保存先", -700.0, 200.0),
            button("保存", -600.0, 200.0),
        ],
        ..State::default()
    };
    let (mut finder, state) = setup(state, AREA);
    let result = finder.find("保存", &search()).unwrap();
    assert_eq!(
        (result.status, result.completed),
        (Status::Ok, vec![Source::Ax])
    );
    assert_eq!(
        (result.hits[0].rect.x, result.hits[0].confidence),
        (-600.0, None)
    );
    assert_eq!(counts(&state), (0, 0));
}

#[test]
fn picture_hits_are_placed_on_the_screen_top_first() {
    let state = State {
        lines: vec![(400.0, 200.0, "承認"), (200.0, 100.0, "承認")],
        ..State::default()
    };
    let (mut finder, _) = setup(state, AREA);
    let first = finder.find("承認", &search()).unwrap();
    assert_eq!(first.hits[0].rect, Rect::new(-700.0, 150.0, 50.0, 20.0));
    assert_eq!(
        (first.hits[0].source, first.hits[0].kind),
        (Source::Ocr, Kind::Line)
    );
    assert_eq!(finder.find_all("承認", &search()).unwrap().hits.len(), 2);
}

#[test]
fn both_ways_are_merged_and_namesakes_kept() {
    let state = State {
        elements: vec![button("保存", -700.0, 150.0)],
        lines: vec![(200.0, 100.0, "保存"), (600.0, 100.0, "保存")],
        ..State::default()
    };
    let (mut finder, _) = setup(state, AREA);
    let result = finder.find_all("保存", &search()).unwrap();
    let sources: Vec<Source> = result.hits.iter().map(|h| h.source).collect();
    assert_eq!(sources, [Source::Ax, Source::Ocr]);
}

#[test]
fn many_queries_share_one_picture() {
    let state = State {
        lines: vec![(0.0, 0.0, "開く"), (200.0, 0.0, "閉じる")],
        ..State::default()
    };
    let (mut finder, state) = setup(state, AREA);
    let results = finder
        .find_many(&["開く", "閉じる", "無い"], &search())
        .unwrap();
    assert_eq!(counts(&state), (1, 1));
    assert_eq!(results[1].hits.len(), 1);
    assert_eq!(results[2].status, Status::NotFound);
}

#[test]
fn a_region_limits_both_ways_and_keeps_offsets() {
    // Client area at (-1600, 120), region from (100, 50), a picture at 2x.
    let area = Rect::new(-1600.0, 120.0, 800.0, 600.0);
    let state = State {
        elements: vec![button("保存", -900.0, 600.0)],
        lines: vec![(200.0, 100.0, "保存"), (1500.0, 1100.0, "保存")],
        ..State::default()
    };
    let (mut finder, _) = setup(state, area);
    let within = Search {
        roi: Some(Rect::new(100.0, 50.0, 400.0, 300.0)),
        ..search()
    };
    let result = finder.find_all("保存", &within).unwrap();
    let places: Vec<_> = result.hits.iter().map(|h| h.rect.whole()).collect();
    assert_eq!(places, [(-1500, 170, 50, 20)]);
}

#[test]
fn an_old_result_is_not_returned_after_a_change() {
    let state = State {
        lines: vec![(0.0, 0.0, "保存")],
        ..State::default()
    };
    let (mut finder, state) = setup(state, AREA);
    finder.ttl = Duration::from_secs(60);
    finder.find("保存", &search()).unwrap();
    finder.find("保存", &search()).unwrap();
    assert_eq!(state.lock().unwrap().captures, 1); // still valid
    {
        let mut state = state.lock().unwrap();
        (state.dirty, state.lines) = (true, Vec::new());
        state.frame[0] = 0;
    }
    let result = finder.find("保存", &search()).unwrap();
    assert_eq!(result.status, Status::NotFound);

    // The same pixels after the time limit are captured but not detected again.
    finder.ttl = Duration::ZERO;
    state.lock().unwrap().dirty = false;
    let before = state.lock().unwrap().detections;
    finder.find("保存", &search()).unwrap();
    assert_eq!(state.lock().unwrap().detections, before);
}

#[test]
fn failures_are_told_apart() {
    let (mut finder, state) = setup(State::default(), AREA);
    let no_time = Search {
        timeout: Duration::ZERO,
        ..search()
    };
    assert_eq!(finder.find("a", &no_time).unwrap().status, Status::Timeout);
    state.lock().unwrap().error = Some(Error::TargetGone("gone".into()));
    assert_eq!(
        finder.find("a", &search()).unwrap().status,
        Status::TargetGone
    );
    state.lock().unwrap().error = Some(Error::AccessDenied("no".into()));
    assert_eq!(
        finder.find("a", &search()).unwrap().status,
        Status::AccessDenied
    );
    assert!(finder.find(" ", &search()).is_err());
}

#[test]
fn the_picture_is_read_when_elements_cannot_be_listed() {
    let state = State {
        elements_error: Some(Error::Unavailable("2 windows match".into())),
        lines: vec![(0.0, 0.0, "保存")],
        ..State::default()
    };
    let (mut finder, _) = setup(state, AREA);
    let result = finder.find("保存", &search()).unwrap();
    assert_eq!(
        (result.status, result.completed),
        (Status::Ok, vec![Source::Ocr])
    );
    assert_eq!(result.reason, "2 windows match");
    let only = Search {
        mode: Mode::Ax,
        ..search()
    };
    assert_eq!(
        finder.find("保存", &only).unwrap().status,
        Status::BackendUnavailable
    );
}

#[test]
fn password_fields_are_painted_over() {
    let state = State {
        secrets: vec![Rect::new(-800.0, 100.0, 10.0, 10.0)],
        ..State::default()
    };
    let (mut finder, state) = setup(state, AREA);
    finder.find("a", &search()).unwrap();
    let seen = &state.lock().unwrap().seen;
    assert_eq!(seen[..3], [0, 0, 0]);
    assert_eq!(seen[seen.len() - 3..], [255, 255, 255]);
}

#[test]
fn without_ocr_only_elements_are_searched() {
    let fake = Fake(Arc::default(), AREA);
    let mut finder = TextFinder::new(Box::new(fake), None);
    assert!(finder
        .find("a", &search())
        .unwrap()
        .reason
        .contains("no OCR"));
    assert_eq!(
        finder.detect_regions(None).status,
        Status::BackendUnavailable
    );
}

#[test]
fn only_wanted_elements_are_visited() {
    let state = State {
        elements: vec![
            button("開く", -700.0, 200.0),
            button("保存", -600.0, 200.0),
            button("閉じる", -500.0, 200.0),
        ],
        ..State::default()
    };
    let mut fake = Fake(Arc::new(Mutex::new(state)), AREA);
    let mut seen = Vec::new();
    let complete = fake.matching(Instant::now(), &|t| t != "開く", &mut |e| {
        seen.push(e.text);
        false
    });
    assert_eq!((complete, seen), (Ok(true), vec!["保存".to_owned()]));
}

/// A backend that answers `matching` itself.
struct Own(Fake);

impl Backend for Own {
    fn window(&mut self) -> Result<Window, Error> {
        self.0.window()
    }

    fn elements(&mut self, _: Instant, _: &mut dyn FnMut(Element) -> bool) -> Result<bool, Error> {
        panic!("the finder asks for the wanted ones");
    }

    fn matching(
        &mut self,
        _: Instant,
        wanted: &dyn Fn(&str) -> bool,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        assert!(wanted(" 保存 ") && wanted("開く") && !wanted("保存先"));
        visit(button("保存", -600.0, 200.0));
        Ok(true)
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        self.0.capture()
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        self.0.secrets()
    }
}

#[test]
fn the_finder_wants_the_texts_of_any_query() {
    let mut finder = TextFinder::new(Box::new(Own(Fake(Arc::default(), AREA))), None);
    let results = finder.find_many(&["保存", "開く"], &search()).unwrap();
    assert_eq!((results[0].hits.len(), results[1].hits.len()), (1, 0));
}

#[test]
fn boxes_are_kept_while_their_region_is_unchanged() {
    let state = State {
        lines: vec![(10.0, 10.0, "保存")],
        ..State::default()
    };
    let (mut finder, state) = setup(state, AREA);
    finder.ttl = Duration::ZERO;
    let search = Search {
        mode: Mode::Ocr,
        roi: Some(Rect::new(0.0, 0.0, 400.0, 300.0)),
        ..search()
    };
    let first = finder.find("保存", &search).unwrap();
    // A pixel outside the region, and the window somewhere else.
    let last = state.lock().unwrap().frame.len() - 1;
    state.lock().unwrap().frame[last] ^= 1;
    let outside = finder.find("保存", &search).unwrap();
    assert_eq!(state.lock().unwrap().detections, 1);
    assert_eq!(outside.hits[0].rect, first.hits[0].rect);
    assert_ne!(outside.hits[0].generation, first.hits[0].generation);
    // A pixel inside it.
    state.lock().unwrap().frame[0] ^= 1;
    finder.find("保存", &search).unwrap();
    assert_eq!(state.lock().unwrap().detections, 2);
}

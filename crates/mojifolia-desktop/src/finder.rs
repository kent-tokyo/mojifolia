//! Search one window: the accessibility interface first, then its picture.

use std::time::{Duration, Instant};

use mojifolia_core::Quad;
use unicode_normalization::UnicodeNormalization;

use crate::{Element, Error, Frame, Hit, Kind, Rect, SearchResult, Source, Status};

/// Lines read at a time, so that a search can stop early and keep its deadline.
const BATCH: usize = 8;
/// Regions whose boxes are remembered.
const REGIONS: usize = 8;

/// `[left, top, right, bottom]` in pixels of a picture.
type Edges = [u32; 4];

/// The boxes of a region of the last picture.
struct Found {
    /// Whether they are for their position alone.
    position: bool,
    region: Option<[u32; 4]>,
    boxes: Vec<TextRegion>,
    /// What changed in the region since they were found.
    dirty: Option<Edges>,
}

/// The id of a window and where its contents are on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub id: u64,
    pub rect: Rect,
}

/// One fixed window of one system.
pub trait Backend: Send {
    /// Fails if the window is gone.
    fn window(&mut self) -> Result<Window, Error>;
    /// Give the visible elements with text to `visit`, until it returns `false`
    /// or `deadline` passes. `Ok(true)` if all were given or `visit` stopped.
    fn elements(
        &mut self,
        deadline: Instant,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error>;
    /// [`Self::elements`] for the texts that are `wanted` alone, so that a
    /// backend need not look up where the others are.
    fn matching(
        &mut self,
        deadline: Instant,
        wanted: &dyn Fn(&str) -> bool,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        self.elements(deadline, &mut |e| !wanted(&e.text) || visit(e))
    }
    /// A picture of the contents of the window.
    fn capture(&mut self) -> Result<Frame, Error>;
    /// Where password fields are, to be painted over before the picture is read.
    fn secrets(&mut self) -> Result<Vec<Rect>, Error>;
    /// Whether the window may have changed since the last call.
    fn changed(&mut self) -> bool {
        false
    }
}

/// A line of text found in a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextRegion {
    pub quad: Quad,
    pub score: f32,
}

/// Finds and reads text in pictures.
pub trait TextReader: Send {
    /// Load the models now instead of at the first use.
    fn prepare(&mut self) -> Result<(), Error>;
    /// Boxes to be read, top to bottom, in `region` of the picture or all of it.
    fn detect(&mut self, frame: &Frame, region: Option<[u32; 4]>)
        -> Result<Vec<TextRegion>, Error>;
    /// Boxes for their position alone.
    fn regions(
        &mut self,
        frame: &Frame,
        region: Option<[u32; 4]>,
    ) -> Result<Vec<TextRegion>, Error> {
        self.detect(frame, region)
    }
    /// The text and confidence of each box.
    fn read(&mut self, frame: &Frame, boxes: &[TextRegion]) -> Result<Vec<(String, f32)>, Error>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Match {
    /// The whole text, outer spaces aside.
    #[default]
    Exact,
    Contains,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The accessibility interface, then the picture.
    #[default]
    Auto,
    Ax,
    Ocr,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    pub matching: Match,
    pub mode: Mode,
    /// `(left, top)` from the top left of the window and a size, in the units of
    /// [`Rect`]. Nothing outside is searched.
    pub roi: Option<Rect>,
    pub timeout: Duration,
    /// Time the accessibility interface gets before the picture is read.
    pub ax_budget: Duration,
    /// Treat full and half width alike (NFKC instead of NFC).
    pub nfkc: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            matching: Match::Exact,
            mode: Mode::Auto,
            roi: None,
            timeout: Duration::from_secs(1),
            ax_budget: Duration::from_millis(100),
            nfkc: false,
        }
    }
}

fn normalize(text: &str, nfkc: bool) -> String {
    let text: String = if nfkc {
        text.nfkc().collect()
    } else {
        text.nfc().collect()
    };
    text.trim().to_owned()
}

fn matches(query: &str, text: &str, search: &Search) -> bool {
    let text = normalize(text, search.nfkc);
    match search.matching {
        Match::Exact => query == text,
        Match::Contains => text.contains(query),
    }
}

type Key = (Vec<String>, bool, Search);

struct Cached {
    key: Key,
    at: Instant,
    results: Vec<SearchResult>,
}

/// Searches one window. A result is used again only for `ttl` and while the
/// backend reports no change; after that the window is looked at again.
pub struct TextFinder {
    backend: Box<dyn Backend>,
    reader: Option<Box<dyn TextReader>>,
    pub ttl: Duration,
    started: Instant,
    generation: u64,
    frame: Option<Frame>,
    found: Vec<Found>,
    cache: Option<Cached>,
}

impl TextFinder {
    pub fn new(backend: Box<dyn Backend>, reader: Option<Box<dyn TextReader>>) -> Self {
        Self {
            backend,
            reader,
            ttl: Duration::from_millis(100),
            started: Instant::now(),
            generation: 0,
            frame: None,
            found: Vec::new(),
            cache: None,
        }
    }

    pub fn prepare_ocr(&mut self) -> Result<(), Error> {
        self.reader.as_mut().map_or(Ok(()), |r| r.prepare())
    }

    /// The first match: from the accessibility interface, else the topmost in
    /// the picture.
    pub fn find(&mut self, query: &str, search: &Search) -> Result<SearchResult, Error> {
        Ok(self.run(&[query], true, search)?.remove(0))
    }

    pub fn find_all(&mut self, query: &str, search: &Search) -> Result<SearchResult, Error> {
        Ok(self.run(&[query], false, search)?.remove(0))
    }

    /// All matches of several queries from one look at the window, in the order
    /// of the queries.
    pub fn find_many(
        &mut self,
        queries: &[&str],
        search: &Search,
    ) -> Result<Vec<SearchResult>, Error> {
        self.run(queries, false, search)
    }

    /// Where text is, without reading it. The hits have an empty text.
    pub fn detect_regions(&mut self, roi: Option<Rect>) -> SearchResult {
        let start = Instant::now();
        let mut result = SearchResult::default();
        let found = (|| {
            if self.reader.is_none() {
                return Err(Error::Unavailable("no OCR was given".into()));
            }
            let window = self.backend.window()?;
            let (region, area) = self.look(roi)?;
            result.area = area;
            let (Some(region), Some(reader), Some(frame)) =
                (region, self.reader.as_mut(), self.frame.as_ref())
            else {
                return Ok(());
            };
            for found in boxes_of(&mut self.found, reader.as_mut(), frame, region, true)? {
                let mut hit = self::hit(frame, &found, String::new(), found.score, window.id);
                hit.captured_at = self.started.elapsed().as_secs_f64();
                hit.generation = self.generation;
                result.hits.push(hit);
            }
            Ok(())
        })();
        match found {
            Ok(()) => {
                result.completed = vec![Source::Ocr];
                result.status = if result.hits.is_empty() {
                    Status::NotFound
                } else {
                    Status::Ok
                };
            }
            Err(e) => {
                result.status = e.status();
                result.reason = e.to_string();
            }
        }
        result.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        result
    }

    /// Failures of the window or the system are the status of the results. An
    /// error means that the request is wrong.
    fn run(
        &mut self,
        queries: &[&str],
        first: bool,
        search: &Search,
    ) -> Result<Vec<SearchResult>, Error> {
        let start = Instant::now();
        let normalized: Vec<String> = queries.iter().map(|q| normalize(q, search.nfkc)).collect();
        if normalized.iter().any(String::is_empty) {
            return Err(Error::Invalid("the query is empty".into()));
        }
        let key = (normalized.clone(), first, *search);
        let mut results = vec![SearchResult::default(); queries.len()];
        let outcome = self.search(&normalized, &key, first, search, start, &mut results);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        match outcome {
            Ok(Outcome::Cached(mut cached)) => {
                let elapsed = start.elapsed().as_secs_f64() * 1000.0;
                cached.iter_mut().for_each(|r| r.elapsed_ms = elapsed);
                Ok(cached)
            }
            Ok(Outcome::Searched { timed_out }) => {
                for r in &mut results {
                    r.hits.sort_by(|a, b| {
                        (a.source != Source::Ax)
                            .cmp(&(b.source != Source::Ax))
                            .then(a.rect.y.total_cmp(&b.rect.y))
                            .then(a.rect.x.total_cmp(&b.rect.x))
                    });
                    r.status = match (r.hits.is_empty(), timed_out) {
                        (true, true) => Status::Timeout,
                        (false, true) => Status::Partial,
                        (false, false) => Status::Ok,
                        (true, false) => Status::NotFound,
                    };
                    r.elapsed_ms = elapsed;
                }
                if !timed_out {
                    self.cache = Some(Cached {
                        key,
                        at: Instant::now(),
                        results: results.clone(),
                    });
                }
                Ok(results)
            }
            Err(e) => {
                self.cache = None;
                for r in &mut results {
                    r.status = if r.hits.is_empty() {
                        e.status()
                    } else {
                        Status::Partial
                    };
                    r.reason = e.to_string();
                    r.elapsed_ms = elapsed;
                }
                Ok(results)
            }
        }
    }

    fn search(
        &mut self,
        queries: &[String],
        key: &Key,
        first: bool,
        search: &Search,
        start: Instant,
        results: &mut [SearchResult],
    ) -> Result<Outcome, Error> {
        let deadline = start + search.timeout;
        let window = self.backend.window()?;
        let area = match search.roi {
            None => Some(window.rect),
            Some(roi) => window.rect.intersect(&Rect::new(
                window.rect.x + roi.x,
                window.rect.y + roi.y,
                roi.width,
                roi.height,
            )),
        };
        results.iter_mut().for_each(|r| r.area = area);
        if let Some(cached) = &self.cache {
            if cached.key == *key && cached.at.elapsed() < self.ttl && !self.backend.changed() {
                return Ok(Outcome::Cached(cached.results.clone()));
            }
        }
        let Some(area) = area else {
            return Ok(Outcome::Searched { timed_out: false });
        };
        let mut timed_out = false;
        if search.mode != Mode::Ocr {
            let limit = if search.mode == Mode::Ax {
                deadline
            } else {
                deadline.min(start + search.ax_budget)
            };
            let (id, started, generation) = (window.id, self.started, self.generation);
            let wanted = |text: &str| queries.iter().any(|q| matches(q, text, search));
            let listed = self.backend.matching(limit, &wanted, &mut |element| {
                let Some(rect) = element.rect.intersect(&area) else {
                    return true; // scrolled out or outside the region
                };
                for (query, result) in queries.iter().zip(results.iter_mut()) {
                    if (first && !result.hits.is_empty()) || !matches(query, &element.text, search)
                    {
                        continue;
                    }
                    result.hits.push(Hit {
                        text: element.text.clone(),
                        rect,
                        kind: Kind::Element,
                        source: Source::Ax,
                        confidence: None,
                        window_id: id,
                        captured_at: started.elapsed().as_secs_f64(),
                        generation,
                    });
                }
                !(first && results.iter().all(|r| !r.hits.is_empty()))
            });
            let complete = match listed {
                Ok(complete) => complete,
                // The picture can still be read.
                Err(Error::Unavailable(why))
                    if search.mode == Mode::Auto && self.reader.is_some() =>
                {
                    results.iter_mut().for_each(|r| r.reason.clone_from(&why));
                    false
                }
                Err(e) => return Err(e),
            };
            if complete {
                results
                    .iter_mut()
                    .for_each(|r| r.completed.push(Source::Ax));
            } else if search.mode == Mode::Ax {
                timed_out = true;
            }
        }
        let wanted: Vec<usize> = (0..queries.len())
            .filter(|&i| !(first && !results[i].hits.is_empty()))
            .collect();
        if search.mode == Mode::Ax || wanted.is_empty() {
            return Ok(Outcome::Searched { timed_out });
        }
        if self.reader.is_none() {
            for r in results.iter_mut() {
                r.reason =
                    "no OCR was given, so only the accessibility interface was searched".into();
            }
            return Ok(Outcome::Searched { timed_out });
        }
        if Instant::now() >= deadline {
            return Ok(Outcome::Searched { timed_out: true });
        }
        let (region, _) = self.look(search.roi)?;
        let (Some(region), Some(reader), Some(frame)) =
            (region, self.reader.as_mut(), self.frame.as_ref())
        else {
            return Ok(Outcome::Searched { timed_out });
        };
        let boxes = boxes_of(&mut self.found, reader.as_mut(), frame, region, false)?;
        for batch in boxes.chunks(BATCH) {
            if Instant::now() >= deadline {
                return Ok(Outcome::Searched { timed_out: true });
            }
            for (found, (text, confidence)) in batch.iter().zip(reader.read(frame, batch)?) {
                for &i in &wanted {
                    if (first && results[i].hits.iter().any(|h| h.source == Source::Ocr))
                        || !matches(&queries[i], &text, search)
                    {
                        continue;
                    }
                    let mut hit = hit(frame, found, text.clone(), confidence, window.id);
                    hit.captured_at = self.started.elapsed().as_secs_f64();
                    hit.generation = self.generation;
                    // The same text at the same place is the same thing.
                    let seen = results[i].hits.iter().any(|h| {
                        h.rect.holds(hit.rect.center()) && matches(&queries[i], &h.text, search)
                    });
                    if !seen {
                        results[i].hits.push(hit);
                    }
                }
            }
            if first && wanted.iter().all(|&i| !results[i].hits.is_empty()) {
                break;
            }
        }
        for &i in &wanted {
            results[i].completed.push(Source::Ocr);
        }
        Ok(Outcome::Searched { timed_out })
    }

    /// Note where the remembered boxes are out of date in the new picture. A
    /// window that only moved keeps them.
    fn mark(&mut self, new: &Frame) {
        let size = (new.width, new.height);
        let Some(old) = self.frame.as_ref().filter(|f| (f.width, f.height) == size) else {
            self.found.clear();
            return;
        };
        let Some(change) = changed(old, new) else {
            return;
        };
        for found in &mut self.found {
            let region = edges(found.region, new);
            if let Some(change) = overlap(region, change) {
                found.dirty = Some(found.dirty.map_or(change, |d| union(d, change)));
            }
        }
    }

    /// Capture the window into `self.frame`. Returns the region in its pixels
    /// (`Some(None)`: all of it; `None`: nothing) and the area of the screen.
    #[allow(clippy::type_complexity)]
    fn look(
        &mut self,
        roi: Option<Rect>,
    ) -> Result<(Option<Option<[u32; 4]>>, Option<Rect>), Error> {
        let secrets = self.backend.secrets()?;
        let mut frame = self.backend.capture()?;
        paint_over(&mut frame, &secrets);
        if self.frame.as_ref() != Some(&frame) {
            self.generation += 1;
            self.cache = None;
            self.mark(&frame);
        }
        let rect = frame.rect;
        let (width, height) = (frame.width, frame.height);
        self.frame = Some(frame);
        let Some(roi) = roi else {
            return Ok((Some(None), Some(rect)));
        };
        let (sx, sy) = (
            f64::from(width) / rect.width,
            f64::from(height) / rect.height,
        );
        let left = (roi.x * sx).max(0.0) as u32;
        let top = (roi.y * sy).max(0.0) as u32;
        let right = (((roi.x + roi.width) * sx).round().max(0.0) as u32).min(width);
        let bottom = (((roi.y + roi.height) * sy).round().max(0.0) as u32).min(height);
        if right <= left || bottom <= top {
            return Ok((None, None));
        }
        let area = Rect::new(
            rect.x + f64::from(left) / sx,
            rect.y + f64::from(top) / sy,
            f64::from(right - left) / sx,
            f64::from(bottom - top) / sy,
        );
        Ok((
            Some(Some([left, top, right - left, bottom - top])),
            Some(area),
        ))
    }
}

/// The boxes of a region of the picture, found before if nothing in it changed.
fn boxes_of(
    known: &mut Vec<Found>,
    reader: &mut dyn TextReader,
    frame: &Frame,
    region: Option<[u32; 4]>,
    position: bool,
) -> Result<Vec<TextRegion>, Error> {
    let at = known
        .iter()
        .position(|f| f.position == position && f.region == region);
    if let Some(found) = at.map(|i| &known[i]).filter(|f| f.dirty.is_none()) {
        return Ok(found.boxes.clone());
    }
    let boxes = if position {
        reader.regions(frame, region)?
    } else {
        reader.detect(frame, region)?
    };
    if let Some(i) = at {
        known.remove(i);
    } else if known.len() == REGIONS {
        known.remove(0);
    }
    known.push(Found {
        position,
        region,
        boxes: boxes.clone(),
        dirty: None,
    });
    Ok(boxes)
}

fn edges(region: Option<[u32; 4]>, frame: &Frame) -> Edges {
    match region {
        Some([left, top, width, height]) => [left, top, left + width, top + height],
        None => [0, 0, frame.width, frame.height],
    }
}

fn overlap(a: Edges, b: Edges) -> Option<Edges> {
    let (left, top) = (a[0].max(b[0]), a[1].max(b[1]));
    let (right, bottom) = (a[2].min(b[2]), a[3].min(b[3]));
    (right > left && bottom > top).then_some([left, top, right, bottom])
}

fn union(a: Edges, b: Edges) -> Edges {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Around every pixel that differs between two pictures of one size.
fn changed(a: &Frame, b: &Frame) -> Option<Edges> {
    let row = a.width as usize * 3;
    if row == 0 {
        return None;
    }
    let mut out: Option<Edges> = None;
    let rows = a.rgb.chunks_exact(row).zip(b.rgb.chunks_exact(row));
    for (y, (a, b)) in rows.enumerate() {
        if a == b {
            continue;
        }
        let differs = |(a, b): (&u8, &u8)| a != b;
        let first = a.iter().zip(b).position(differs).unwrap_or(0);
        let last = a.iter().zip(b).rposition(differs).unwrap_or(row - 1);
        let line = [
            (first / 3) as u32,
            y as u32,
            (last / 3) as u32 + 1,
            y as u32 + 1,
        ];
        out = Some(out.map_or(line, |o| union(o, line)));
    }
    out
}

enum Outcome {
    Cached(Vec<SearchResult>),
    Searched { timed_out: bool },
}

/// A hit at a box of the picture, placed on the screen.
fn hit(frame: &Frame, found: &TextRegion, text: String, confidence: f32, window_id: u64) -> Hit {
    let (left, top, right, bottom) = found.quad.bounds();
    let sx = frame.rect.width / f64::from(frame.width);
    let sy = frame.rect.height / f64::from(frame.height);
    Hit {
        text,
        rect: Rect::new(
            frame.rect.x + left * sx,
            frame.rect.y + top * sy,
            (right - left) * sx,
            (bottom - top) * sy,
        ),
        kind: Kind::Line,
        source: Source::Ocr,
        confidence: Some(confidence),
        window_id,
        captured_at: 0.0,
        generation: 0,
    }
}

fn paint_over(frame: &mut Frame, secrets: &[Rect]) {
    let sx = f64::from(frame.width) / frame.rect.width;
    let sy = f64::from(frame.height) / frame.rect.height;
    let row = frame.width as usize * 3;
    for secret in secrets {
        let left = ((secret.x - frame.rect.x) * sx).max(0.0) as usize;
        let top = ((secret.y - frame.rect.y) * sy).max(0.0) as usize;
        let right = (((secret.x + secret.width - frame.rect.x) * sx)
            .ceil()
            .max(0.0) as usize)
            .min(frame.width as usize);
        let bottom = (((secret.y + secret.height - frame.rect.y) * sy)
            .ceil()
            .max(0.0) as usize)
            .min(frame.height as usize);
        for y in top..bottom {
            if right > left {
                frame.rgb[y * row + left * 3..y * row + right * 3].fill(0);
            }
        }
    }
}

#[cfg(test)]
mod tests;

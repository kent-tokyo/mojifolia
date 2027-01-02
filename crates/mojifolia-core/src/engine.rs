use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rayon::prelude::*;

use crate::backend::{
    incomplete, merge, pool, Detector, Forms, Orienter, Reading, Recognizer, RgbImage,
};
use crate::cjk::{is_han, is_hangul, is_kana, is_new_form, is_old_form};
use crate::models::{DetectionSpec, Files, Manifest, OrientationSpec, RecognizerSpec};
use crate::{
    add_tables, build_page_with_rules, table, Candidate, Detections, Direction, Error, Language,
    LineStatus, ModelRef, Page, Point, Quad, RecognizedLine, Region, Rules, Score, Transform,
    Warning, DETECTION_SCHEMA_VERSION,
};

/// Bounds on the work a single input can cause.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_input_bytes: usize,
    pub max_side: u32,
    pub max_pixels: u64,
    pub max_lines: usize,
    /// Width in pixels of one line after scaling to the recognizer height.
    pub max_line_width: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 50 * 1024 * 1024,
            max_side: 10_000,
            max_pixels: 40_000_000,
            max_lines: 2_000,
            max_line_width: 3_200,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Options {
    pub language: Language,
    /// Detect pages turned by 90, 180 or 270 degrees. Needs an orientation
    /// model in the manifest.
    pub orientation: bool,
    /// Order lines along the estimated text angle of a skewed page.
    pub deskew: bool,
    /// Find tables (experimental).
    pub tables: bool,
    /// Flag unsure characters and suggest look-alikes. Text is not changed.
    pub review: bool,
    /// Longest side in pixels of the image given to the text detector, instead
    /// of the one in the manifest. Larger values keep small text on large
    /// images, such as screenshots, at the cost of time and memory. Images are
    /// never enlarged.
    pub detection_max_side: Option<u32>,
    /// `[left, top, width, height]` in pixels of the only part of the image in
    /// which [`Engine::detect_rgb`] looks for text, which is faster than the
    /// whole image. Boxes are still given in the coordinates of the image.
    /// Recognition rejects it.
    pub region: Option<[u32; 4]>,
    pub limits: Limits,
}

impl Options {
    /// Options from a JSON object with the optional keys `language`,
    /// `orient`, `deskew`, `tables`, `review`, `detection_max_side`
    /// and `region`. An empty string means the
    /// defaults. The language bindings use this.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default, deny_unknown_fields)]
        struct Keys {
            language: Option<Language>,
            orient: bool,
            deskew: bool,
            tables: bool,
            review: bool,
            detection_max_side: Option<u32>,
            region: Option<[u32; 4]>,
        }
        let keys: Keys = if json.trim().is_empty() {
            Keys::default()
        } else {
            serde_json::from_str(json).map_err(|e| Error::InvalidOptions(e.to_string()))?
        };
        let options = Self {
            detection_max_side: keys.detection_max_side,
            region: keys.region,
            ..Self::default()
        };
        Ok(options
            .with_language(keys.language.unwrap_or_default())
            .with_orientation(keys.orient)
            .with_deskew(keys.deskew)
            .with_tables(keys.tables)
            .with_review(keys.review))
    }

    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    pub fn with_orientation(mut self, on: bool) -> Self {
        self.orientation = on;
        self
    }

    pub fn with_deskew(mut self, on: bool) -> Self {
        self.deskew = on;
        self
    }

    pub fn with_tables(mut self, on: bool) -> Self {
        self.tables = on;
        self
    }

    pub fn with_review(mut self, on: bool) -> Self {
        self.review = on;
        self
    }

    pub fn with_detection_max_side(mut self, pixels: u32) -> Self {
        self.detection_max_side = Some(pixels);
        self
    }

    pub fn with_region(mut self, region: [u32; 4]) -> Self {
        self.region = Some(region);
        self
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }
}

fn detector(
    spec: DetectionSpec,
    fine: Option<DetectionSpec>,
    files: &mut Files,
) -> Result<Detector, Error> {
    let detector = Detector::load(spec, files)?;
    match fine {
        Some(fine) => detector.with_fine(fine, files),
        None => Ok(detector),
    }
}

/// The character forms to prefer in the text of a language.
fn forms(language: Language) -> Forms {
    match language {
        Language::Ja => Forms::Japanese,
        Language::ZhHant => Forms::Traditional,
        _ => Forms::Any,
    }
}

/// Readings that a dash is mistaken for.
const DASH_LOOKALIKES: [&str; 10] = ["一", "1", "I", "l", "|", "ー", "—", "–", "−", "－"];

const MIN_ORIENTATION_PROBABILITY: f32 = 0.8;
/// Smaller angles do not affect the reading order.
const MIN_SKEW: f64 = 0.005;

/// Median angle of the long lines, in radians, positive when text falls to
/// the right. `None` with too few lines or when they disagree.
fn skew_angle(quads: &[Quad]) -> Option<f64> {
    let mut angles: Vec<f64> = quads
        .iter()
        .filter(|q| q.width() >= 4.0 * q.height())
        .map(|q| (q.0[1].y - q.0[0].y).atan2(q.0[1].x - q.0[0].x))
        .collect();
    angles.sort_by(f64::total_cmp);
    let median = *angles.get(angles.len() / 2)?;
    let agree = angles.iter().filter(|a| (*a - median).abs() < 0.01).count();
    (angles.len() >= 3 && agree * 3 >= angles.len() * 2).then_some(median)
}

/// Rotate RGB pixels by `quarters` quarter turns clockwise.
pub(crate) fn turn_pixels(
    data: &[u8],
    w: usize,
    h: usize,
    quarters: u8,
) -> (Vec<u8>, usize, usize) {
    let (out_w, out_h) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = Vec::with_capacity(data.len());
    for y in 0..out_h {
        for x in 0..out_w {
            let (sx, sy) = match quarters % 4 {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                3 => (w - 1 - y, x),
                _ => (x, y),
            };
            let i = (sy * w + sx) * 3;
            out.extend_from_slice(&data[i..i + 3]);
        }
    }
    (out, out_w, out_h)
}

/// Rules are looked for among pixels clearly darker than paper.
fn dark_rules(image: RgbImage) -> Rules {
    let (width, height) = (image.width, image.height);
    pool().run(|| {
        let dark: Vec<bool> = image
            .data
            .par_chunks(3)
            .with_min_len(1 << 14)
            .map(is_dark)
            .collect();
        if dark.len() != width * height {
            return Rules::default();
        }
        let (horizontal, vertical) = rayon::join(
            || table::horizontal(&dark, width, height),
            || table::vertical(&dark, width, height),
        );
        Rules {
            horizontal,
            vertical,
        }
    })
}

fn is_dark(rgb: &[u8]) -> bool {
    rgb.iter().map(|&v| u32::from(v)).sum::<u32>() < 3 * 160
}

struct OrientationSlot {
    spec: OrientationSpec,
    loaded: OnceLock<Orienter>,
}

impl OrientationSlot {
    fn get(&self) -> Result<&Orienter, Error> {
        if let Some(o) = self.loaded.get() {
            return Ok(o);
        }
        let o = Orienter::load(self.spec.clone(), &mut Files::Disk)?;
        Ok(self.loaded.get_or_init(|| o))
    }
}

/// A line as read by [`Engine::read_lines`], to be handed to
/// [`Engine::assemble`]. It can be serialized, so that the lines of one page
/// can be read by several engines, such as one in each worker of a browser.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LineOutput {
    line: RecognizedLine,
    /// The line was wider than the input limit and was squeezed.
    squeezed: bool,
    /// Extra recognizers that looked at the line.
    used: Vec<String>,
    old_forms: Vec<(usize, String)>,
}

/// On a page printed with the old Japanese character forms, put back the ones
/// that were replaced while reading. A page counts as such when it has more of
/// them than of the new forms.
fn keep_old_forms(outputs: &mut [LineOutput]) {
    let (mut old, mut new) = (0, 0);
    for output in outputs.iter() {
        old += output.old_forms.len();
        for (at, c) in output.line.text.char_indices() {
            if output.old_forms.iter().any(|o| o.0 == at) {
                continue;
            }
            old += usize::from(is_old_form(c));
            new += usize::from(is_new_form(c));
        }
    }
    if old < 2 || old <= new {
        return;
    }
    for output in outputs {
        for (at, form) in &output.old_forms {
            // Both forms are one character of three bytes, so positions hold.
            let end = at + form.len();
            if output.line.text.get(*at..end).is_some() {
                output.line.text.replace_range(*at..end, form);
            }
        }
    }
}

struct Slot {
    spec: RecognizerSpec,
    loaded: OnceLock<Recognizer>,
    /// Held while loading, so that parallel lines load a model once.
    loading: Mutex<()>,
}

impl Slot {
    fn get(&self) -> Result<&Recognizer, Error> {
        if let Some(r) = self.loaded.get() {
            return Ok(r);
        }
        let _guard = self.loading.lock();
        if let Some(r) = self.loaded.get() {
            return Ok(r);
        }
        let r = Recognizer::load(&self.spec, &mut Files::Disk)?;
        Ok(self.loaded.get_or_init(|| r))
    }
}

/// Decode an image to opaque RGB, checking its size before allocating.
pub(crate) fn decode_rgb(bytes: &[u8], limits: Limits) -> Result<(u32, u32, Vec<u8>), Error> {
    check(
        "input size in bytes",
        bytes.len() as u64,
        limits.max_input_bytes as u64,
    )?;
    let reader = || {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| Error::ImageDecode(e.to_string()))
    };
    let (width, height) = reader()?
        .into_dimensions()
        .map_err(|e| Error::ImageDecode(e.to_string()))?;
    check_size(width, height, limits)?;
    let decoded = reader()?
        .decode()
        .map_err(|e| Error::ImageDecode(e.to_string()))?;
    let rgb = if decoded.color().has_alpha() {
        // Composite transparency over white paper.
        decoded
            .into_rgba8()
            .pixels()
            .flat_map(|p| {
                let a = u32::from(p[3]);
                [0, 1, 2].map(|c| ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8)
            })
            .collect()
    } else {
        decoded.into_rgb8().into_raw()
    };
    Ok((width, height, rgb))
}

/// Wall time of each stage of one page. Zero on `wasm32-unknown-unknown`, which has no clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    /// Orientation and text detection.
    pub detection: Duration,
    pub recognition: Duration,
    /// Layout, tables and review.
    pub analysis: Duration,
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn clock() -> Option<std::time::Instant> {
    Some(std::time::Instant::now())
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn clock() -> Option<std::time::Instant> {
    None
}

fn since(start: Option<std::time::Instant>) -> Duration {
    start.map_or(Duration::ZERO, |s| s.elapsed())
}

/// Holds the models. Create once and reuse for every page.
///
/// ```no_run
/// # extern crate mojifolia_core as mojifolia;
/// use mojifolia::{Engine, Language, Options};
///
/// let engine = Engine::from_manifest("models/local-v6.toml")?;
/// let options = Options::default().with_language(Language::Ja);
/// let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
/// println!("{}", page.plain_text());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Engine {
    detector: Detector,
    orienter: Option<OrientationSlot>,
    recognizers: Vec<Slot>,
}

impl Engine {
    /// Load a TOML model manifest. Every listed file must exist. The detector
    /// is loaded here, the other models on first use, and each file is checked
    /// against its SHA-256 before it is loaded.
    pub fn from_manifest(path: impl AsRef<Path>) -> Result<Self, Error> {
        let manifest = Manifest::load(path.as_ref())?;
        manifest.check_files()?;
        Ok(Self {
            orienter: manifest.orientation.map(|spec| OrientationSlot {
                spec,
                loaded: OnceLock::new(),
            }),
            detector: detector(
                manifest.detection,
                manifest.fine_detection,
                &mut Files::Disk,
            )?,
            recognizers: manifest
                .recognizers
                .into_values()
                .map(|spec| Slot {
                    spec,
                    loaded: OnceLock::new(),
                    loading: Mutex::new(()),
                })
                .collect(),
        })
    }

    /// Like [`Engine::from_manifest`] for places without a file system, such as
    /// a browser. `files` holds every file that the text of the manifest names,
    /// by the path written there. All models are loaded here, and the bytes are
    /// checked against their SHA-256 first.
    ///
    /// Leave recognizers and the orientation model that you do not need out of
    /// the manifest, so that their files are not needed either.
    pub fn from_files(manifest: &str, files: BTreeMap<PathBuf, Vec<u8>>) -> Result<Self, Error> {
        let manifest = Manifest::parse(manifest)?;
        let mut files = Files::Memory(files);
        Ok(Self {
            detector: detector(manifest.detection, manifest.fine_detection, &mut files)?,
            orienter: manifest
                .orientation
                .map(|spec| {
                    let loaded = Orienter::load(spec.clone(), &mut files)?.into();
                    Ok::<_, Error>(OrientationSlot { spec, loaded })
                })
                .transpose()?,
            recognizers: manifest
                .recognizers
                .into_values()
                .map(|spec| {
                    let loaded = Recognizer::load(&spec, &mut files)?.into();
                    let loading = Mutex::new(());
                    Ok(Slot {
                        spec,
                        loaded,
                        loading,
                    })
                })
                .collect::<Result<_, Error>>()?,
        })
    }

    fn slot(&self, language: Language) -> Option<&Slot> {
        self.recognizers
            .iter()
            .find(|s| s.spec.languages.contains(&language))
    }

    /// Decode a PNG, JPEG or WebP image and recognize it.
    pub fn recognize_bytes(&self, bytes: &[u8], options: &Options) -> Result<Page, Error> {
        if bytes.starts_with(b"%PDF") {
            return Err(Error::PdfUnsupported);
        }
        let (width, height, rgb) = decode_rgb(bytes, options.limits)?;
        self.recognize_rgb(width, height, &rgb, options)
    }

    /// Recognize 8-bit RGB pixels, row major without padding.
    pub fn recognize_rgb(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        options: &Options,
    ) -> Result<Page, Error> {
        Ok(self.recognize_rgb_timed(width, height, rgb, options)?.0)
    }

    /// Like [`Engine::recognize_rgb`], also reporting the time per stage.
    pub fn recognize_rgb_timed(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        options: &Options,
    ) -> Result<(Page, Timings), Error> {
        let mut timings = Timings::default();
        check_buffer(width, height, rgb, options)?;
        if options.region.is_some() {
            return Err(Error::InvalidOptions(
                "region applies to detection only".into(),
            ));
        }
        let auto = options.language == Language::Auto;
        let (primary, korean) = self.readers(options)?;

        let original = RgbImage {
            data: rgb,
            width: width as usize,
            height: height as usize,
        };
        let start = clock();
        let mut page_warnings = Vec::new();
        let quarters = if options.orientation {
            self.page_turns(original, &mut page_warnings)?
        } else {
            0
        };
        // `turn` maps original coordinates to the upright page.
        let turn = Transform::quarter_turns_cw(quarters, width.into(), height.into());
        let turned =
            (quarters != 0).then(|| turn_pixels(rgb, original.width, original.height, quarters));
        let image = turned.as_ref().map_or(original, |(data, w, h)| RgbImage {
            data,
            width: *w,
            height: *h,
        });
        // Load the recognizers before the lines run in parallel, so no model
        // is loaded twice. A load error is reported by the line that needs the
        // model.
        let load = || {
            let _ = primary.get();
            if let (true, Some(slot)) = (auto, korean) {
                let _ = slot.get();
            }
        };
        // Loading takes a visible share of the time of a page, so it runs
        // beside the detector.
        let detect = || {
            let max_side = options.detection_max_side;
            self.detector
                .detect(image, options.limits.max_lines, max_side)
        };
        let detection = pool().run(|| rayon::join(detect, load)).0?;
        timings.detection = since(start);
        let start = clock();

        // The search for ruled lines runs beside the readers, which rarely keep
        // every thread busy to the end.
        let quads = detection.quads;
        let (outputs, rules) = pool().run(|| {
            rayon::join(
                || self.read_all(image, quads, options),
                || dark_rules(image),
            )
        });
        let outputs = outputs?;
        timings.recognition = since(start);
        let start = clock();
        let page = self.page(
            (width, height),
            outputs,
            options,
            (quarters, turn, page_warnings),
            (detection.resize, detection.fine),
            rules,
        )?;
        timings.analysis = since(start);
        Ok((page, timings))
    }

    /// Decode a PNG, JPEG or WebP image and find where its text lines are,
    /// without reading them. No recognizer is loaded.
    pub fn detect_bytes(&self, bytes: &[u8], options: &Options) -> Result<Detections, Error> {
        if bytes.starts_with(b"%PDF") {
            return Err(Error::PdfUnsupported);
        }
        let (width, height, rgb) = decode_rgb(bytes, options.limits)?;
        self.detect_rgb(width, height, &rgb, options)
    }

    /// Like [`Engine::detect_bytes`] for 8-bit RGB pixels, row major without
    /// padding. Of the options, `orientation`, `detection_max_side`, `region`
    /// and `limits` apply.
    pub fn detect_rgb(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        options: &Options,
    ) -> Result<Detections, Error> {
        check_buffer(width, height, rgb, options)?;
        if let Some([left, top, w, h]) = options.region {
            let inside = |at: u32, size: u32, side: u32| {
                size > 0 && at.checked_add(size).is_some_and(|end| end <= side)
            };
            if !inside(left, w, width) || !inside(top, h, height) {
                return Err(Error::InvalidOptions(
                    "region is empty or outside the image".into(),
                ));
            }
            let row = width as usize * 3;
            let from = left as usize * 3;
            let pixels: Vec<u8> = rgb
                .chunks_exact(row)
                .skip(top as usize)
                .take(h as usize)
                .flat_map(|line| &line[from..from + w as usize * 3])
                .copied()
                .collect();
            let whole = Options {
                region: None,
                ..*options
            };
            let mut found = self.detect_rgb(w, h, &pixels, &whole)?;
            (found.width, found.height) = (width, height);
            for point in found.regions.iter_mut().flat_map(|r| &mut r.quad.0) {
                point.x += f64::from(left);
                point.y += f64::from(top);
            }
            return Ok(found);
        }
        let original = image(width, height, rgb);
        let mut page_warnings = Vec::new();
        let quarters = if options.orientation {
            self.page_turns(original, &mut page_warnings)?
        } else {
            0
        };
        let turn = Transform::quarter_turns_cw(quarters, width.into(), height.into());
        let turned =
            (quarters != 0).then(|| turn_pixels(rgb, original.width, original.height, quarters));
        let upright = turned.as_ref().map_or(original, |(data, w, h)| RgbImage {
            data,
            width: *w,
            height: *h,
        });
        let max_side = options.detection_max_side;
        let found = self
            .detector
            .detect(upright, options.limits.max_lines, max_side)?;
        let back = turn
            .inverse()
            .ok_or_else(|| Error::Inference("page rotation is not invertible".into()))?;
        let mut regions: Vec<Region> = found
            .quads
            .into_iter()
            .zip(found.scores)
            .map(|(quad, score)| Region {
                direction: Direction::of(&quad),
                quad: back.apply_quad(quad),
                score,
            })
            .collect();
        // Top to bottom, then left to right. This is not a reading order.
        regions.sort_by(|a, b| {
            let (al, at, ..) = a.quad.bounds();
            let (bl, bt, ..) = b.quad.bounds();
            at.total_cmp(&bt).then(al.total_cmp(&bl))
        });
        let det = self.detector.spec();
        let fine = self.detector.fine_spec().filter(|_| found.fine);
        let orienter = self.orienter.as_ref().filter(|_| options.orientation);
        let models = orienter
            .map(|o| ModelRef {
                role: "orientation".into(),
                id: o.spec.id.clone(),
                sha256: o.spec.sha256.clone(),
            })
            .into_iter()
            .chain([ModelRef {
                role: "detection".into(),
                id: det.id.clone(),
                sha256: det.sha256.clone(),
            }])
            .chain(fine.map(|d| ModelRef {
                role: "detection".into(),
                id: d.id.clone(),
                sha256: d.sha256.clone(),
            }))
            .collect();
        Ok(Detections {
            schema_version: DETECTION_SCHEMA_VERSION.into(),
            width,
            height,
            models,
            warnings: page_warnings
                .into_iter()
                .map(|(code, message)| Warning {
                    code: code.into(),
                    message: message.into(),
                    line_id: None,
                })
                .collect(),
            regions,
        })
    }

    fn readers(&self, options: &Options) -> Result<(&Slot, Option<&Slot>), Error> {
        let auto = options.language == Language::Auto;
        let primary_language = if auto { Language::Ja } else { options.language };
        let primary = self
            .slot(primary_language)
            .ok_or(Error::LanguageUnsupported(primary_language))?;
        Ok((primary, auto.then(|| self.slot(Language::Ko)).flatten()))
    }

    /// Read the lines in `quads` of an upright page.
    fn read_all(
        &self,
        image: RgbImage,
        quads: Vec<Quad>,
        options: &Options,
    ) -> Result<Vec<LineOutput>, Error> {
        let (primary, korean) = self.readers(options)?;
        let auto = options.language == Language::Auto;
        let read_line = |quad: Quad| -> Result<LineOutput, Error> {
            let mut squeezed = false;
            let mut used = Vec::new();
            let mut old_forms = Vec::new();
            let max_width = options.limits.max_line_width;
            let direction = Direction::of(&quad);
            // Vertical lines are turned a quarter turn counter-clockwise.
            let reading_quad = match direction {
                Direction::Horizontal => quad,
                Direction::Vertical => {
                    let [a, b, c, d] = quad.0;
                    Quad([b, c, d, a])
                }
            };
            let read = |slot: &Slot| {
                let r = slot.get()?;
                let reading = r.read(image, &reading_quad, max_width, forms(options.language))?;
                Ok::<_, Error>((reading, r.id().to_owned()))
            };
            let mut line = match read(primary) {
                Ok((mut reading, model)) => {
                    let mut candidates = Vec::new();
                    let mut language = options.language;
                    let mut chosen = model.clone();
                    // The general model has no Hangul and the Korean one no
                    // Han characters, so a line that may hold both is read by
                    // each and put together by position.
                    let mut other = None;
                    if auto {
                        language = Language::Undetermined;
                        let kana = reading.text.chars().any(is_kana);
                        if kana {
                            language = Language::Ja;
                        }
                        if let Some(slot) = korean {
                            if !kana || incomplete(&reading, &reading_quad) {
                                other = Some((read(slot)?, true));
                            }
                        }
                    } else if options.language == Language::Ko {
                        if let Some(slot) = self.slot(Language::Ja) {
                            if incomplete(&reading, &reading_quad) {
                                other = Some((read(slot)?, false));
                            }
                        }
                    }
                    if let Some(((second, second_model), second_is_korean)) = other {
                        used.push(second_model.clone());
                        let (ko, general) = if second_is_korean {
                            (&second, &reading)
                        } else {
                            (&reading, &second)
                        };
                        let merged =
                            merge(ko, general, &reading_quad).filter(|m| m.text != reading.text);
                        let scripts = |r: &Reading| {
                            let hangul = r.text.chars().filter(|&c| is_hangul(c)).count();
                            (hangul, r.text.chars().filter(|&c| is_han(c)).count())
                        };
                        let (hangul, _) = scripts(&second);
                        let replaced = if let Some(merged) = merged {
                            let old = std::mem::replace(&mut reading, merged);
                            let (hangul, han) = scripts(&reading);
                            if auto && hangul > 0 && hangul >= han {
                                language = Language::Ko;
                            }
                            chosen = second_model.clone();
                            Some((old.text, model.clone(), old.score, Language::Undetermined))
                        } else if second_is_korean && hangul > 0 {
                            // Decide by script only: scores of two models are
                            // not comparable. The general model turns Hangul
                            // into a few wrong Han characters, so Korean wins
                            // when it reads at least as many Hangul.
                            if hangul >= scripts(&reading).1 {
                                let old = std::mem::replace(&mut reading, second);
                                language = Language::Ko;
                                chosen = second_model;
                                Some((old.text, model.clone(), old.score, Language::Undetermined))
                            } else {
                                Some((second.text, second_model, second.score, Language::Ko))
                            }
                        } else {
                            None
                        };
                        if let Some((text, model, score, language)) = replaced {
                            if !text.is_empty() && text != reading.text {
                                candidates.push(Candidate {
                                    text,
                                    range: None,
                                    language,
                                    reason: "reading by another model".into(),
                                    score: score.map(|value| Score { value, model }),
                                });
                            }
                        }
                    }
                    old_forms = std::mem::take(&mut reading.old_forms);
                    // A lone dash, as in an empty table cell, is easily read
                    // as a digit or a letter. The shape of the ink decides.
                    if direction == Direction::Horizontal
                        && DASH_LOOKALIKES.contains(&reading.text.as_str())
                        && image.is_flat_stroke(&quad)
                    {
                        candidates.push(Candidate {
                            text: std::mem::replace(&mut reading.text, "-".into()),
                            range: None,
                            language,
                            reason: "read before the dash rule".into(),
                            score: reading.score.map(|value| Score {
                                value,
                                model: chosen.clone(),
                            }),
                        });
                        for c in &mut reading.chars {
                            (c.start, c.end) = (0, 1);
                        }
                    }
                    let mut line = RecognizedLine::text(quad, reading.text);
                    line.language = language;
                    line.score = reading.score.map(|value| Score {
                        value,
                        model: chosen,
                    });
                    line.chars = reading.chars;
                    line.candidates = candidates;
                    squeezed = reading.squeezed;
                    line
                }
                // A model problem affects every line, so it is not per line.
                Err(e @ Error::Inference(_)) => {
                    let mut line = RecognizedLine::text(quad, "");
                    line.status = LineStatus::Failed {
                        reason: e.to_string(),
                    };
                    line
                }
                Err(e) => return Err(e),
            };
            line.direction = direction;
            Ok(LineOutput {
                line,
                squeezed,
                used,
                old_forms,
            })
        };
        // One line per task on the inference thread pool. The long lines go
        // first, so that no thread starts one when the others are nearly done.
        let length = |q: &Quad| q.width().max(q.height()) / q.width().min(q.height()).max(1.0);
        let mut order: Vec<usize> = (0..quads.len()).collect();
        order.sort_by(|&a, &b| length(&quads[b]).total_cmp(&length(&quads[a])));
        let next = AtomicUsize::new(0);
        let mut outputs: Vec<_> = pool().run(|| {
            (0..order.len())
                .into_par_iter()
                .with_max_len(1)
                .map(|_| {
                    // Which task runs when is up to the pool; what it reads is not.
                    let i = order[next.fetch_add(1, Ordering::Relaxed)];
                    (i, read_line(quads[i]))
                })
                .collect()
        });
        // Back to the order of the boxes.
        outputs.sort_unstable_by_key(|o| o.0);
        outputs.into_iter().map(|o| o.1).collect()
    }

    /// Put read lines together as a page.
    fn page(
        &self,
        (width, height): (u32, u32),
        mut outputs: Vec<LineOutput>,
        options: &Options,
        (quarters, turn, mut page_warnings): (u8, Transform, Vec<(&'static str, &'static str)>),
        (resize, fine): (Transform, bool),
        rules: Rules,
    ) -> Result<Page, Error> {
        let primary = self.readers(options)?.0;
        keep_old_forms(&mut outputs);
        let mut warnings = Vec::new();
        let mut used = vec![primary.spec.id.clone()];
        let mut lines = Vec::new();
        for output in outputs {
            let quad = output.line.quad;
            if output.squeezed {
                warnings.push((quad, "line_squeezed", "line wider than the input limit"));
            }
            if output.line.direction == Direction::Vertical {
                warnings.push((
                    quad,
                    "vertical_experimental",
                    "vertical text is not validated",
                ));
            }
            for model in output.used {
                if !used.contains(&model) {
                    used.push(model);
                }
            }
            lines.push(output.line);
        }

        // Report everything in the coordinates of the input image.
        let back = turn
            .inverse()
            .ok_or_else(|| Error::Inference("page rotation is not invertible".into()))?;
        for line in &mut lines {
            line.quad = back.apply_quad(line.quad);
            for c in &mut line.chars {
                c.quad = back.apply_quad(c.quad);
            }
        }
        let mut transforms = Vec::new();
        if quarters != 0 {
            transforms.push(turn);
        }
        let mut to_layout = turn;
        if options.deskew {
            let quads: Vec<Quad> = lines.iter().map(|l| turn.apply_quad(l.quad)).collect();
            match skew_angle(&quads) {
                Some(angle) if angle.abs() >= MIN_SKEW => {
                    let level = Transform::rotate(angle);
                    transforms.push(level);
                    to_layout = turn.then(&level);
                }
                Some(_) => {}
                None => page_warnings
                    .push(("deskew_skipped", "text angle is uncertain, page kept as is")),
            }
        }
        transforms.push(resize);

        let quads: Vec<Quad> = warnings.iter().map(|w| back.apply_quad(w.0)).collect();
        let mut page = build_page_with_rules(width, height, lines, to_layout, &rules);
        page.warnings = warnings
            .into_iter()
            .zip(quads)
            .map(|((_, code, message), quad)| Warning {
                code: code.into(),
                message: message.into(),
                line_id: page
                    .lines
                    .iter()
                    .find(|l| l.quad == quad)
                    .map(|l| l.id.clone()),
            })
            .chain(page_warnings.into_iter().map(|(code, message)| Warning {
                code: code.into(),
                message: message.into(),
                line_id: None,
            }))
            .collect();
        page.transforms = transforms;
        if options.tables {
            if quarters == 0 {
                add_tables(&mut page, &rules);
            } else {
                page.warnings.push(Warning {
                    code: "tables_skipped".into(),
                    message: "tables are not analyzed on turned pages".into(),
                    line_id: None,
                });
            }
        }
        if options.review {
            page.review();
        }
        let det = self.detector.spec();
        let fine = self.detector.fine_spec().filter(|_| fine);
        let orienter = self.orienter.as_ref().filter(|_| options.orientation);
        page.models = orienter
            .map(|o| ModelRef {
                role: "orientation".into(),
                id: o.spec.id.clone(),
                sha256: o.spec.sha256.clone(),
            })
            .into_iter()
            .chain([ModelRef {
                role: "detection".into(),
                id: det.id.clone(),
                sha256: det.sha256.clone(),
            }])
            .chain(fine.map(|d| ModelRef {
                role: "detection".into(),
                id: d.id.clone(),
                sha256: d.sha256.clone(),
            }))
            .chain(
                self.recognizers
                    .iter()
                    .filter(|s| used.contains(&s.spec.id))
                    .map(|s| ModelRef {
                        role: "recognition".into(),
                        id: s.spec.id.clone(),
                        sha256: s.spec.sha256.clone(),
                    }),
            )
            .collect();
        Ok(page)
    }

    /// Number of parts in which this page is detected, see
    /// [`Engine::detect_part`].
    pub fn detection_parts(&self, width: u32, height: u32, rgb: &[u8]) -> Result<usize, Error> {
        let options = Options::default();
        check_buffer(width, height, rgb, &options)?;
        Ok(self.detector.parts(image(width, height, rgb)))
    }

    /// Detect one part of an upright page, or all of it if `part` is `None`.
    /// The lines of all parts, in the order of the parts, are the ones
    /// [`Engine::recognize_rgb`] finds. `None` means that this page cannot be
    /// detected in parts and `part` has to be `None`.
    ///
    /// This and [`Engine::read_lines`] and [`Engine::assemble`] let several
    /// engines share the work on one page. They do not turn pages
    /// (`Options::orientation`).
    pub fn detect_part(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        part: Option<usize>,
    ) -> Result<Option<Vec<Quad>>, Error> {
        check_buffer(width, height, rgb, &Options::default())?;
        self.detector.detect_part(image(width, height, rgb), part)
    }

    /// Read some of the detected lines of a page.
    pub fn read_lines(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        quads: Vec<Quad>,
        options: &Options,
    ) -> Result<Vec<LineOutput>, Error> {
        check_buffer(width, height, rgb, options)?;
        self.read_all(image(width, height, rgb), quads, options)
    }

    /// The page made of all its lines, in the order they were detected.
    pub fn assemble(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        lines: Vec<LineOutput>,
        options: &Options,
    ) -> Result<Page, Error> {
        check_buffer(width, height, rgb, options)?;
        check(
            "detected line count",
            lines.len() as u64,
            options.limits.max_lines as u64,
        )?;
        if options.orientation {
            return Err(Error::InvalidOptions(
                "orientation is not available for a page read in parts".into(),
            ));
        }
        let image = image(width, height, rgb);
        let turn = Transform::IDENTITY;
        self.page(
            (width, height),
            lines,
            options,
            (0, turn, Vec::new()),
            (
                self.detector.resize(image, options.detection_max_side),
                false,
            ),
            dark_rules(image),
        )
    }

    /// Quarter turns clockwise that make the page upright. Keeps the page as
    /// it is when the classifier is unsure.
    fn page_turns(
        &self,
        image: RgbImage,
        warnings: &mut Vec<(&'static str, &'static str)>,
    ) -> Result<u8, Error> {
        let orienter = self.orienter.as_ref().ok_or_else(|| {
            Error::Manifest("orientation was requested but the manifest has no model".into())
        })?;
        let (class, probability) = orienter.get()?.classify(image)?;
        if probability < MIN_ORIENTATION_PROBABILITY {
            warnings.push((
                "orientation_uncertain",
                "page orientation is uncertain, page kept as is",
            ));
            return Ok(0);
        }
        // The label is the clockwise rotation of the input; undo it.
        Ok((4 - class) % 4)
    }

    /// Recognize an image that holds exactly one horizontal line, without
    /// detection. Used to measure the recognizer on its own.
    pub fn recognize_line_rgb(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
        language: Language,
    ) -> Result<String, Error> {
        check_size(width, height, Limits::default())?;
        if rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
            return Err(Error::ImageDecode(
                "pixel buffer length does not match size".into(),
            ));
        }
        let slot = self
            .slot(language)
            .ok_or(Error::LanguageUnsupported(language))?;
        let image = RgbImage {
            data: rgb,
            width: width as usize,
            height: height as usize,
        };
        let corner = |x: u32, y: u32| Point {
            x: f64::from(x),
            y: f64::from(y),
        };
        let quad = Quad([
            corner(0, 0),
            corner(width, 0),
            corner(width, height),
            corner(0, height),
        ]);
        let reading = slot.get()?.read(
            image,
            &quad,
            Limits::default().max_line_width,
            forms(language),
        )?;
        let mut output = [LineOutput {
            line: RecognizedLine::text(quad, reading.text),
            squeezed: false,
            used: Vec::new(),
            old_forms: reading.old_forms,
        }];
        keep_old_forms(&mut output);
        let [output] = output;
        Ok(output.line.text)
    }
}

fn check(what: &'static str, actual: u64, limit: u64) -> Result<(), Error> {
    if actual > limit {
        return Err(Error::LimitExceeded {
            what,
            limit,
            actual,
        });
    }
    Ok(())
}

fn image(width: u32, height: u32, rgb: &[u8]) -> RgbImage<'_> {
    RgbImage {
        data: rgb,
        width: width as usize,
        height: height as usize,
    }
}

fn check_buffer(width: u32, height: u32, rgb: &[u8], options: &Options) -> Result<(), Error> {
    check_size(width, height, options.limits)?;
    if rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
        return Err(Error::ImageDecode(
            "pixel buffer length does not match size".into(),
        ));
    }
    Ok(())
}

fn check_size(width: u32, height: u32, limits: Limits) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::ImageDecode("image is empty".into()));
    }
    check("image width", width.into(), limits.max_side.into())?;
    check("image height", height.into(), limits.max_side.into())?;
    check(
        "pixel count",
        u64::from(width) * u64::from(height),
        limits.max_pixels,
    )
}

#[cfg(test)]
mod tests {
    use super::{dark_rules, is_dark, skew_angle, turn_pixels, RgbImage};
    use crate::table::{find_rules, runs, Rules};
    use crate::{Point, Quad, Transform};

    #[test]
    fn turned_pixels_match_the_coordinate_transform() {
        let (w, h) = (3, 2);
        let data: Vec<u8> = (0..w * h * 3).map(|v| v as u8).collect();
        for quarters in 0..4 {
            let (out, out_w, _) = turn_pixels(&data, w, h, quarters);
            let t = Transform::quarter_turns_cw(quarters, w as f64, h as f64);
            for y in 0..h {
                for x in 0..w {
                    let p = t.apply(Point {
                        x: x as f64 + 0.5,
                        y: y as f64 + 0.5,
                    });
                    let i = (p.y as usize * out_w + p.x as usize) * 3;
                    assert_eq!(out[i], data[(y * w + x) * 3], "{quarters}");
                }
            }
        }
    }

    #[test]
    fn skew_needs_several_agreeing_lines() {
        let level = Transform::rotate(0.05);
        let tilted = |y| {
            level
                .inverse()
                .unwrap()
                .apply_quad(Quad::from_rect(10.0, y, 300.0, 20.0))
        };
        let quads: Vec<Quad> = [10.0, 50.0, 90.0].map(tilted).into();
        let angle = skew_angle(&quads).unwrap();
        assert!((angle - 0.05).abs() < 1e-9, "{angle}");
        assert_eq!(skew_angle(&quads[..2]), None);
    }

    #[test]
    fn rules_found_on_threads_are_the_serial_ones() {
        let (width, height) = (301, 203);
        let mut seed = 1_u32;
        let data: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let random = seed >> 16;
                let (x, y) = (i % width, i / width);
                let dark = (x % 31 < 2 || y % 23 < 2) && !random.is_multiple_of(90)
                    || random.is_multiple_of(13);
                [if dark { 0 } else { 255 }; 3]
            })
            .collect();
        let dark: Vec<bool> = data.chunks(3).map(is_dark).collect();
        let serial = Rules {
            horizontal: runs(height, width, |line, pos| dark[line * width + pos]),
            vertical: runs(width, height, |line, pos| dark[pos * width + line]),
        };
        assert!(!serial.horizontal.is_empty() && !serial.vertical.is_empty());
        let image = RgbImage {
            data: &data,
            width,
            height,
        };
        assert_eq!(dark_rules(image), serial);
        assert_eq!(find_rules(&dark, width, height), serial);
        assert_eq!(find_rules(&[], 0, 5), Rules::default());
    }
}

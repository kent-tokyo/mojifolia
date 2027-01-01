use std::path::Path;
use std::sync::OnceLock;

use crate::backend::{Detector, Recognizer, RgbImage};
use crate::cjk::{is_han, is_hangul, is_kana};
use crate::models::{Manifest, RecognizerSpec};
use crate::{
    build_page, Candidate, Direction, Error, Language, LineStatus, ModelRef, Page, Point, Quad,
    RecognizedLine, Score, Warning,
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
    pub limits: Limits,
}

impl Options {
    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }
}

struct Slot {
    spec: RecognizerSpec,
    loaded: OnceLock<Recognizer>,
}

impl Slot {
    fn get(&self) -> Result<&Recognizer, Error> {
        if let Some(r) = self.loaded.get() {
            return Ok(r);
        }
        let r = Recognizer::load(&self.spec)?;
        Ok(self.loaded.get_or_init(|| r))
    }
}

/// Holds the models. Create once and reuse for every page.
///
/// ```no_run
/// use mojifolia::{Engine, Language, Options};
///
/// let engine = Engine::from_manifest("models/local.toml")?;
/// let options = Options::default().with_language(Language::Ja);
/// let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
/// println!("{}", page.plain_text());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Engine {
    detector: Detector,
    recognizers: Vec<Slot>,
}

impl Engine {
    /// Load a TOML model manifest. Every listed file is checked against its
    /// SHA-256 here; recognizers are loaded on first use.
    pub fn from_manifest(path: impl AsRef<Path>) -> Result<Self, Error> {
        let manifest = Manifest::load(path.as_ref())?;
        manifest.verify()?;
        Ok(Self {
            detector: Detector::load(manifest.detection)?,
            recognizers: manifest
                .recognizers
                .into_values()
                .map(|spec| Slot {
                    spec,
                    loaded: OnceLock::new(),
                })
                .collect(),
        })
    }

    fn slot(&self, language: Language) -> Option<&Slot> {
        self.recognizers
            .iter()
            .find(|s| s.spec.languages.contains(&language))
    }

    /// Decode a PNG, JPEG or WebP image and recognize it.
    pub fn recognize_bytes(&self, bytes: &[u8], options: &Options) -> Result<Page, Error> {
        let limits = options.limits;
        check(
            "input size in bytes",
            bytes.len() as u64,
            limits.max_input_bytes as u64,
        )?;
        if bytes.starts_with(b"%PDF") {
            return Err(Error::PdfUnsupported);
        }
        let reader = || {
            image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|e| Error::ImageDecode(e.to_string()))
        };
        // Check the dimensions before allocating the pixels.
        let (width, height) = reader()?
            .into_dimensions()
            .map_err(|e| Error::ImageDecode(e.to_string()))?;
        check_size(width, height, limits)?;
        let rgba = reader()?
            .decode()
            .map_err(|e| Error::ImageDecode(e.to_string()))?
            .into_rgba8();
        // Composite transparency over white paper.
        let rgb: Vec<u8> = rgba
            .pixels()
            .flat_map(|p| {
                let a = u32::from(p[3]);
                [0, 1, 2].map(|c| ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8)
            })
            .collect();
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
        check_size(width, height, options.limits)?;
        if rgb.len() as u64 != u64::from(width) * u64::from(height) * 3 {
            return Err(Error::ImageDecode(
                "pixel buffer length does not match size".into(),
            ));
        }
        let auto = options.language == Language::Auto;
        let primary_language = if auto { Language::Ja } else { options.language };
        let primary = self
            .slot(primary_language)
            .ok_or(Error::LanguageUnsupported(primary_language))?;
        let korean = auto.then(|| self.slot(Language::Ko)).flatten();

        let image = RgbImage {
            data: rgb,
            width: width as usize,
            height: height as usize,
        };
        let detection = self.detector.detect(image, options.limits.max_lines)?;

        let mut warnings = Vec::new();
        let mut used = vec![primary.spec.id.clone()];
        let mut lines = Vec::new();
        for quad in detection.quads {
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
                Ok::<_, Error>((r.read(image, &reading_quad, max_width)?, r.id().to_owned()))
            };
            let mut line = match read(primary) {
                Ok((mut reading, model)) => {
                    let mut candidates = Vec::new();
                    let mut language = options.language;
                    let mut chosen = model.clone();
                    if auto {
                        language = Language::Undetermined;
                        if reading.text.chars().any(is_kana) {
                            language = Language::Ja;
                        } else if let Some(slot) = korean {
                            let (other, other_model) = read(slot)?;
                            if !used.contains(&other_model) {
                                used.push(other_model.clone());
                            }
                            let hangul = other.text.chars().filter(|&c| is_hangul(c)).count();
                            if hangul > 0 {
                                // Decide by script only: scores of two models are
                                // not comparable. The general model turns Hangul
                                // into a few wrong Han characters, so Korean wins
                                // when it reads at least as many Hangul.
                                let use_korean =
                                    hangul >= reading.text.chars().filter(|&c| is_han(c)).count();
                                let (kept_text, kept_model, kept_score, alt_language) =
                                    if use_korean {
                                        let old = std::mem::replace(&mut reading, other);
                                        language = Language::Ko;
                                        chosen = other_model;
                                        (old.text, model, old.score, Language::Undetermined)
                                    } else {
                                        (other.text, other_model, other.score, Language::Ko)
                                    };
                                if !kept_text.is_empty() {
                                    candidates.push(Candidate {
                                        text: kept_text,
                                        range: None,
                                        language: alt_language,
                                        reason: "reading by another model".into(),
                                        score: kept_score.map(|value| Score {
                                            value,
                                            model: kept_model,
                                        }),
                                    });
                                }
                            }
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
                    if reading.squeezed {
                        warnings.push((quad, "line_squeezed", "line wider than the input limit"));
                    }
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
            if direction == Direction::Vertical {
                warnings.push((
                    quad,
                    "vertical_experimental",
                    "vertical text is not validated",
                ));
            }
            lines.push(line);
        }

        let mut page = build_page(width, height, lines);
        page.warnings = warnings
            .into_iter()
            .map(|(quad, code, message)| Warning {
                code: code.into(),
                message: message.into(),
                line_id: page
                    .lines
                    .iter()
                    .find(|l| l.quad == quad)
                    .map(|l| l.id.clone()),
            })
            .collect();
        page.transforms = vec![detection.resize];
        let det = self.detector.spec();
        page.models = std::iter::once(ModelRef {
            role: "detection".into(),
            id: det.id.clone(),
            sha256: det.sha256.clone(),
        })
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
        Ok(slot
            .get()?
            .read(image, &quad, Limits::default().max_line_width)?
            .text)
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

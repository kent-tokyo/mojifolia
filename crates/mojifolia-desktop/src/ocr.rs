//! Text of a picture through mojifolia.
//!
//! Lines are read a few at a time, and a line whose pixels were read before is
//! not read again, so a screen that changed in one place costs one detection
//! and the lines that changed.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use mojifolia_core::{Engine, Language, Options};
use sha2::{Digest, Sha256};

use crate::{Error, Frame, TextReader, TextRegion};

const CACHED_LINES: usize = 4096;

type Pixels = [u8; 32];

pub struct MojifoliaOcr {
    manifest: PathBuf,
    detector_manifest: Option<PathBuf>,
    reader: Option<Engine>,
    detector: Option<Engine>,
    pub language: Language,
    /// Longest side given to the detector.
    pub max_side: u32,
    /// Lines that were read, not counting the ones known from before.
    pub lines_read: usize,
    cache: HashMap<Pixels, (String, f32)>,
    oldest: VecDeque<Pixels>,
}

impl MojifoliaOcr {
    /// `manifest` is a model manifest such as `models/local-v6.toml`. Models
    /// load at the first use.
    pub fn new(manifest: impl Into<PathBuf>) -> Self {
        Self {
            manifest: manifest.into(),
            detector_manifest: None,
            reader: None,
            detector: None,
            language: Language::Ja,
            max_side: 960,
            lines_read: 0,
            cache: HashMap::new(),
            oldest: VecDeque::new(),
        }
    }

    /// A manifest for [`TextReader::regions`] alone, such as
    /// `models/local-detect.toml`, whose tighter boxes are for positions: they
    /// lose characters when read.
    pub fn with_detector(mut self, manifest: impl Into<PathBuf>) -> Self {
        self.detector_manifest = Some(manifest.into());
        self
    }

    /// Forget what was read.
    pub fn clear(&mut self) {
        self.cache.clear();
        self.oldest.clear();
    }

    fn boxes(
        &mut self,
        frame: &Frame,
        region: Option<[u32; 4]>,
        for_position: bool,
    ) -> Result<Vec<TextRegion>, Error> {
        let mut options = Options::default().with_detection_max_side(self.max_side);
        options.region = region;
        let engine = match &self.detector_manifest {
            Some(manifest) if for_position => load(&mut self.detector, manifest)?,
            _ => load(&mut self.reader, &self.manifest)?,
        };
        let found = engine
            .detect_rgb(frame.width, frame.height, &frame.rgb, &options)
            .map_err(failed)?;
        Ok(found
            .regions
            .iter()
            .map(|r| TextRegion {
                quad: r.quad,
                score: r.score,
            })
            .collect())
    }
}

fn load<'a>(slot: &'a mut Option<Engine>, manifest: &PathBuf) -> Result<&'a Engine, Error> {
    if slot.is_none() {
        *slot = Some(Engine::from_manifest(manifest).map_err(|e| {
            Error::Unavailable(format!(
                "OCR is not available: {e}. Get the models with `mojifolia fetch-models`"
            ))
        })?);
    }
    slot.as_ref()
        .ok_or_else(|| Error::Unavailable("OCR is not available".into()))
}

fn failed(e: mojifolia_core::Error) -> Error {
    Error::Unavailable(format!("OCR failed: {e}"))
}

/// A digest of the pixels of a box and its size.
fn key(frame: &Frame, found: &TextRegion) -> Pixels {
    let (left, top, right, bottom) = found.quad.bounds();
    let left = (left.max(0.0) as usize).min(frame.width as usize);
    let right = (right.max(0.0).ceil() as usize).clamp(left, frame.width as usize);
    let top = (top.max(0.0) as usize).min(frame.height as usize);
    let bottom = (bottom.max(0.0).ceil() as usize).clamp(top, frame.height as usize);
    let mut digest = Sha256::new();
    digest.update(
        [right - left, bottom - top]
            .map(usize::to_le_bytes)
            .concat(),
    );
    let row = frame.width as usize * 3;
    for y in top..bottom {
        digest.update(&frame.rgb[y * row + left * 3..y * row + right * 3]);
    }
    digest.finalize().into()
}

impl TextReader for MojifoliaOcr {
    fn prepare(&mut self) -> Result<(), Error> {
        load(&mut self.reader, &self.manifest)?;
        if let Some(manifest) = &self.detector_manifest {
            load(&mut self.detector, manifest)?;
        }
        Ok(())
    }

    fn detect(
        &mut self,
        frame: &Frame,
        region: Option<[u32; 4]>,
    ) -> Result<Vec<TextRegion>, Error> {
        self.boxes(frame, region, false)
    }

    fn regions(
        &mut self,
        frame: &Frame,
        region: Option<[u32; 4]>,
    ) -> Result<Vec<TextRegion>, Error> {
        self.boxes(frame, region, true)
    }

    fn read(&mut self, frame: &Frame, boxes: &[TextRegion]) -> Result<Vec<(String, f32)>, Error> {
        let keys: Vec<Pixels> = boxes.iter().map(|b| key(frame, b)).collect();
        let missing: Vec<usize> = (0..boxes.len())
            .filter(|&i| !self.cache.contains_key(&keys[i]))
            .collect();
        if !missing.is_empty() {
            let options = Options::default().with_language(self.language);
            let quads = missing.iter().map(|&i| boxes[i].quad).collect();
            let engine = load(&mut self.reader, &self.manifest)?;
            let lines = engine
                .read_lines(frame.width, frame.height, &frame.rgb, quads, &options)
                .map_err(failed)?;
            let page = engine
                .assemble(frame.width, frame.height, &frame.rgb, lines, &options)
                .map_err(failed)?;
            self.lines_read += missing.len();
            for &i in &missing {
                let (left, top, right, bottom) = boxes[i].quad.bounds();
                let mut text = String::new();
                let mut score: Option<f32> = None;
                // A box can come back as several lines (ruby).
                for line in &page.lines {
                    let (l, t, r, b) = line.quad.bounds();
                    let (x, y) = ((l + r) / 2.0, (t + b) / 2.0);
                    if (left..=right).contains(&x) && (top..=bottom).contains(&y) {
                        text.push_str(&line.text);
                        if let Some(s) = &line.score {
                            score = Some(score.map_or(s.value, |a| a.min(s.value)));
                        }
                    }
                }
                if self
                    .cache
                    .insert(keys[i], (text, score.unwrap_or(0.0)))
                    .is_none()
                {
                    self.oldest.push_back(keys[i]);
                }
            }
        }
        let out = keys.iter().map(|k| self.cache[k].clone()).collect();
        while self.oldest.len() > CACHED_LINES {
            if let Some(old) = self.oldest.pop_front() {
                self.cache.remove(&old);
            }
        }
        Ok(out)
    }
}

//! JavaScript interface of mojifolia. Runs on one thread: use a Web Worker, and
//! one worker per page to read several pages at once.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mojifolia::{Engine, Options};
use wasm_bindgen::prelude::*;

fn js(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

/// The files named in a manifest, by the path written there.
#[wasm_bindgen]
#[derive(Default)]
pub struct ModelFiles(BTreeMap<PathBuf, Vec<u8>>);

#[wasm_bindgen]
impl ModelFiles {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, path: &str, bytes: Vec<u8>) {
        self.0.insert(path.into(), bytes);
    }
}

#[wasm_bindgen]
pub struct Recognizer(Engine);

#[wasm_bindgen]
impl Recognizer {
    /// Load the models of a TOML manifest. `files` is used up.
    #[wasm_bindgen(constructor)]
    pub fn new(manifest: &str, files: ModelFiles) -> Result<Self, JsError> {
        Engine::from_files(manifest, files.0).map(Self).map_err(js)
    }

    /// Read the pixels of a canvas (`getImageData().data`) and return the page
    /// as JSON, see docs/json.md. `language` is as for `--lang`.
    pub fn recognize(
        &self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        language: &str,
    ) -> Result<String, JsError> {
        let page = PageImage::new(width, height, rgba, language)?;
        self.0
            .recognize_rgb(width, height, &page.rgb, &page.options)
            .and_then(|page| page.to_json())
            .map_err(js)
    }

    /// Bands in which this page is detected, for sharing the work on one page
    /// between workers, see `mojifolia-pool.js`.
    #[wasm_bindgen(js_name = detectionParts)]
    pub fn detection_parts(&self, page: &PageImage) -> Result<usize, JsError> {
        self.0
            .detection_parts(page.width, page.height, &page.rgb)
            .map_err(js)
    }

    /// The line boxes of one band as JSON, or of the whole page without
    /// `part`. "null" if this page cannot be detected in bands.
    pub fn detect(&self, page: &PageImage, part: Option<usize>) -> Result<String, JsError> {
        let quads = self
            .0
            .detect_part(page.width, page.height, &page.rgb, part)
            .map_err(js)?;
        serde_json::to_string(&quads).map_err(js)
    }

    /// Read the lines of some boxes, given as the JSON of `detect`. Returns
    /// JSON to be handed to `assemble`.
    #[wasm_bindgen(js_name = readLines)]
    pub fn read_lines(&self, page: &PageImage, quads: &str) -> Result<String, JsError> {
        let quads = serde_json::from_str(quads).map_err(js)?;
        let lines = self
            .0
            .read_lines(page.width, page.height, &page.rgb, quads, &page.options)
            .map_err(js)?;
        serde_json::to_string(&lines).map_err(js)
    }

    /// The page as JSON from the lines of `readLines`, as one array in the
    /// order of the boxes.
    pub fn assemble(&self, page: &PageImage, lines: &str) -> Result<String, JsError> {
        let lines = serde_json::from_str(lines).map_err(js)?;
        self.0
            .assemble(page.width, page.height, &page.rgb, lines, &page.options)
            .and_then(|page| page.to_json())
            .map_err(js)
    }
}

/// The pixels and the language of one page.
#[wasm_bindgen]
pub struct PageImage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    options: Options,
}

#[wasm_bindgen]
impl PageImage {
    #[wasm_bindgen(constructor)]
    pub fn new(
        width: u32,
        height: u32,
        mut rgba: Vec<u8>,
        language: &str,
    ) -> Result<PageImage, JsError> {
        let options = Options::default().with_language(language.parse().map_err(js)?);
        // Transparent pixels are placed on white paper. The pixels are packed
        // in place, as a second copy of a page is several megabytes.
        let mut out = 0;
        for at in 0..rgba.len() / 4 {
            let [r, g, b, a] = std::array::from_fn(|c| u32::from(rgba[at * 4 + c]));
            for c in [r, g, b] {
                rgba[out] = ((c * a + 255 * (255 - a)) / 255) as u8;
                out += 1;
            }
        }
        rgba.truncate(out);
        rgba.shrink_to_fit();
        Ok(PageImage {
            width,
            height,
            rgb: rgba,
            options,
        })
    }
}

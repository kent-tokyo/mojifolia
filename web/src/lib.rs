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
        rgba: &[u8],
        language: &str,
    ) -> Result<String, JsError> {
        let options = Options::default().with_language(language.parse().map_err(js)?);
        // Transparent pixels are placed on white paper.
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = u32::from(p[3]);
                [0, 1, 2].map(|c| ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8)
            })
            .collect();
        self.0
            .recognize_rgb(width, height, &rgb, &options)
            .and_then(|page| page.to_json())
            .map_err(js)
    }
}

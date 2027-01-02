//! Model manifest: which local files to load and how to feed them.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{Error, Language};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    pub schema_version: u32,
    pub detection: DetectionSpec,
    /// Larger detector for pages with small text that had to be shrunk.
    /// Loaded on first use.
    pub fine_detection: Option<DetectionSpec>,
    /// Page orientation classifier, used only on request.
    pub orientation: Option<OrientationSpec>,
    /// Empty or absent if the manifest is only used to detect text.
    #[serde(default)]
    pub recognizers: BTreeMap<String, RecognizerSpec>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ChannelOrder {
    Bgr,
    Rgb,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetectionSpec {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    // Provenance, required so that a manifest documents every model.
    #[allow(dead_code)]
    pub license: String,
    #[allow(dead_code)]
    pub source: String,
    #[allow(dead_code)]
    pub revision: String,
    pub channel_order: ChannelOrder,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub max_side: usize,
    pub threshold: f32,
    pub box_threshold: f32,
    pub unclip_ratio: f32,
    /// Run the detector on horizontal bands of the page with at most about this
    /// many input pixels each, which bounds its memory. Off when absent.
    pub band_pixels: Option<usize>,
    /// Detect a page that is smaller than `max_side` a second time, enlarged,
    /// when its median box is lower than this many pixels. Off when absent.
    /// Pages read in parts are not enlarged.
    pub small_text: Option<f32>,
    /// With `band_pixels`, join boxes that a band cut in two instead of
    /// detecting the whole page again. For pages with long vertical lines.
    #[serde(default)]
    pub stitch_bands: bool,
}

/// Classifier with the outputs 0, 90, 180 and 270 degrees.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrientationSpec {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    // Provenance, required so that a manifest documents every model.
    #[allow(dead_code)]
    pub license: String,
    #[allow(dead_code)]
    pub source: String,
    #[allow(dead_code)]
    pub revision: String,
}

impl OrientationSpec {
    pub fn model_bytes(&self, files: &mut Files) -> Result<Vec<u8>, Error> {
        verified(files, &self.path, &self.sha256, MAX_MODEL_BYTES)
    }
}

/// CTC recognizer: class 0 is blank, classes `1..=n` are the dictionary lines
/// and, if `append_space` is set, class `n + 1` is a space.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecognizerSpec {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    // Provenance, required so that a manifest documents every model.
    #[allow(dead_code)]
    pub license: String,
    #[allow(dead_code)]
    pub source: String,
    #[allow(dead_code)]
    pub revision: String,
    pub dict_path: PathBuf,
    pub dict_sha256: String,
    /// Where `dict_path` comes from in `source`, if not from `inference.yml`.
    /// Read by `mojifolia fetch-models`.
    #[allow(dead_code)]
    pub dict_source: Option<String>,
    pub channel_order: ChannelOrder,
    pub height: usize,
    pub min_width: usize,
    pub append_space: bool,
    /// Restore a space where blank wins but the space class is above this
    /// probability. Off when absent.
    pub space_threshold: Option<f32>,
    /// Thicken a line whose strokes are thinner than this many pixels at twice
    /// the input height. For handwriting. Off when absent.
    pub thicken_below: Option<f32>,
    pub languages: Vec<Language>,
}

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_DICT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_MODEL_BYTES: u64 = 1024 * 1024 * 1024;

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    let io = |source| {
        let path = path.to_path_buf();
        Error::Io { path, source }
    };
    let file = std::fs::File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::ModelMissing(path.to_path_buf())
        } else {
            io(e)
        }
    })?;
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data).map_err(io)?;
    if data.len() as u64 > limit {
        return Err(Error::LimitExceeded {
            what: "model file size",
            limit,
            actual: data.len() as u64,
        });
    }
    Ok(data)
}

/// Where the files named in a manifest come from.
pub(crate) enum Files {
    Disk,
    /// Bytes by the path written in the manifest, each handed out once.
    Memory(BTreeMap<PathBuf, Vec<u8>>),
}

impl Files {
    fn read(&mut self, path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
        match self {
            Self::Disk => read_limited(path, limit),
            Self::Memory(files) => files
                .remove(path)
                .ok_or_else(|| Error::ModelMissing(path.to_path_buf())),
        }
    }
}

fn verified(files: &mut Files, path: &Path, sha256: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let data = files.read(path, limit)?;
    let actual: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(sha256) {
        return Err(Error::ChecksumMismatch(path.to_path_buf()));
    }
    Ok(data)
}

/// One label per line. Labels are not trimmed: U+3000 is a valid label and
/// some labels are several code points long.
pub(crate) fn parse_dictionary(text: &str) -> Vec<String> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .map(str::to_owned)
        .collect()
}

impl Manifest {
    /// Parse a manifest and resolve its paths against its directory.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let text = String::from_utf8(read_limited(path, MAX_MANIFEST_BYTES)?)
            .map_err(|_| Error::Manifest("not UTF-8".into()))?;
        let mut manifest = Self::parse(&text)?;
        let base = path.parent().unwrap_or(Path::new("."));
        manifest.detection.path = base.join(&manifest.detection.path);
        if let Some(d) = &mut manifest.fine_detection {
            d.path = base.join(&d.path);
        }
        if let Some(o) = &mut manifest.orientation {
            o.path = base.join(&o.path);
        }
        for r in manifest.recognizers.values_mut() {
            r.path = base.join(&r.path);
            r.dict_path = base.join(&r.dict_path);
        }
        Ok(manifest)
    }

    /// Parse a manifest and leave its paths as written.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let manifest: Self = toml::from_str(text).map_err(|e| Error::Manifest(e.to_string()))?;
        if manifest.schema_version != 1 {
            return Err(Error::Manifest("unsupported schema_version".into()));
        }
        let mut seen = Vec::new();
        for lang in manifest.recognizers.values().flat_map(|r| &r.languages) {
            if seen.contains(lang) || matches!(lang, Language::Auto | Language::Undetermined) {
                return Err(Error::Manifest(format!(
                    "language {lang} listed twice or not allowed"
                )));
            }
            seen.push(*lang);
        }
        Ok(manifest)
    }

    /// Check that every listed file exists, so a broken install fails at start.
    /// Checksums are verified when a file is loaded.
    pub fn check_files(&self) -> Result<(), Error> {
        let orientation = self.orientation.iter().map(|o| &o.path);
        let recognizers = self
            .recognizers
            .values()
            .flat_map(|r| [&r.path, &r.dict_path]);
        let fine = self.fine_detection.iter().map(|d| &d.path);
        for path in [&self.detection.path]
            .into_iter()
            .chain(fine)
            .chain(orientation)
            .chain(recognizers)
        {
            if !path.is_file() {
                return Err(Error::ModelMissing(path.clone()));
            }
        }
        Ok(())
    }
}

impl DetectionSpec {
    pub fn model_bytes(&self, files: &mut Files) -> Result<Vec<u8>, Error> {
        verified(files, &self.path, &self.sha256, MAX_MODEL_BYTES)
    }
}

impl RecognizerSpec {
    pub fn model_bytes(&self, files: &mut Files) -> Result<Vec<u8>, Error> {
        verified(files, &self.path, &self.sha256, MAX_MODEL_BYTES)
    }

    pub fn dictionary(&self, files: &mut Files) -> Result<Vec<String>, Error> {
        let data = verified(files, &self.dict_path, &self.dict_sha256, MAX_DICT_BYTES)?;
        let text =
            String::from_utf8(data).map_err(|_| Error::Manifest("dictionary not UTF-8".into()))?;
        let labels = parse_dictionary(&text);
        if labels.iter().any(String::is_empty) {
            return Err(Error::Manifest("dictionary has an empty label".into()));
        }
        Ok(labels)
    }
}

#[cfg(test)]
mod tests {
    use super::parse_dictionary;

    #[test]
    fn dictionary_keeps_ideographic_space_and_multi_code_point_labels() {
        let labels = parse_dictionary("\u{3000}\n一\n🇯🇵\n \n");
        assert_eq!(labels, ["\u{3000}", "一", "🇯🇵", " "]);
    }
}

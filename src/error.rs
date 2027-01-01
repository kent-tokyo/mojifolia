use std::path::PathBuf;

use crate::Language;

/// Errors returned by this library. Messages never contain recognized text.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("cannot decode image: {0}")]
    ImageDecode(String),
    #[error("{what} is {actual}, above the limit of {limit}")]
    LimitExceeded {
        what: &'static str,
        limit: u64,
        actual: u64,
    },
    #[error("invalid options: {0}")]
    InvalidOptions(String),
    #[error("invalid model manifest: {0}")]
    Manifest(String),
    #[error("model file not found: {0}")]
    ModelMissing(PathBuf),
    #[error("SHA-256 of {0} does not match the manifest")]
    ChecksumMismatch(PathBuf),
    #[error("unsupported model: {0}")]
    UnsupportedModel(String),
    #[error("dictionary has {labels} labels but the model outputs {classes} classes")]
    DictionaryMismatch { labels: usize, classes: usize },
    #[error("no recognition model for language {0}")]
    LanguageUnsupported(Language),
    #[error("inference failed: {0}")]
    Inference(String),
    #[error("PDF input is not supported yet")]
    PdfUnsupported,
    #[error("invalid document: {0}")]
    InvalidDocument(String),
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

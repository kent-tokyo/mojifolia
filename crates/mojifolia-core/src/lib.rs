//! The library behind mojifolia: local OCR for printed Japanese, Chinese and
//! Korean documents.
//!
//! Most users want the [`mojifolia`](https://crates.io/crates/mojifolia) crate,
//! which re-exports everything here together with forms and invoices.
//!
//! The document model ([`Page`]) works without any model or network access.
//! Inference (`Engine`) needs the `inference` feature and local model files.
//!
//! ```
//! # extern crate mojifolia_core as mojifolia;
//! use mojifolia::{build_page, Quad, RecognizedLine};
//!
//! let line = RecognizedLine::text(Quad::from_rect(10.0, 10.0, 100.0, 20.0), "取り扱い");
//! let page = build_page(200, 100, vec![line]);
//! assert_eq!(page.plain_text(), "取り扱い");
//! assert_eq!(mojifolia::Page::from_json(&page.to_json()?)?, page);
//! # Ok::<(), mojifolia::Error>(())
//! ```

pub mod cjk;
mod document;
mod error;
mod export;
pub mod financial;
mod form_input;
pub mod geometry;
mod language;
mod layout;
mod review;
mod source;
mod table;

#[cfg(feature = "inference")]
mod backend;
#[cfg(feature = "inference")]
mod engine;
#[cfg(feature = "pdf")]
mod intake;
#[cfg(feature = "inference")]
mod models;
#[cfg(feature = "pdf")]
pub mod pdf;
pub mod sds;
pub mod tax_invoice;
pub mod trade;

pub use document::{
    Attachment, Candidate, CharSpan, Detections, Line, LineStatus, ModelRef, Page, PageStatus,
    Region, Score, Warning, DETECTION_SCHEMA_VERSION, SCHEMA_VERSION,
};
pub use error::Error;
pub use geometry::{Point, Quad, Transform};
pub use language::Language;
pub use layout::{Direction, Role};
pub use review::Flag;
pub use source::{
    add_tables, build_page, build_page_in, build_page_with_rules, from_ocrs_cjk_json,
    RecognizedLine,
};
pub use table::{find_rules, Cell, Rule, Rules, Table};

#[cfg(feature = "inference")]
pub use engine::{Engine, Limits, LineOutput, Options, Timings};
#[cfg(feature = "pdf")]
pub use intake::{read_document, Intake, IntakePage, TextSource, INTAKE_VERSION};

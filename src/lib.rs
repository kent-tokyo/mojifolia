//! Local OCR for printed Japanese, Chinese and Korean documents.
//!
//! The document model ([`Page`]) works without any model or network access.
//! Inference (`Engine`) needs the `inference` feature and local model files.
//!
//! The `desktop` feature, off by default, adds `mojifolia::desktop`: find a text
//! in the window of a desktop application.
//!
//! ```
//! use mojifolia::{build_page, Quad, RecognizedLine};
//!
//! let line = RecognizedLine::text(Quad::from_rect(10.0, 10.0, 100.0, 20.0), "取り扱い");
//! let page = build_page(200, 100, vec![line]);
//! assert_eq!(page.plain_text(), "取り扱い");
//! assert_eq!(mojifolia::Page::from_json(&page.to_json()?)?, page);
//! # Ok::<(), mojifolia::Error>(())
//! ```

/// Compile the README examples.
#[cfg(all(doctest, feature = "inference"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[doc(inline)]
pub use mojifolia_core::*;
/// Find a text in the window of a desktop application.
#[cfg(feature = "desktop")]
pub use mojifolia_desktop as desktop;
/// Template-driven extraction of fields, tables and sections.
pub use mojifolia_forms as forms;
/// Japanese qualified invoices.
#[cfg(feature = "invoice")]
pub use mojifolia_invoice as invoice;

/// Compile the example of docs/financial.md.
#[cfg(doctest)]
#[doc = include_str!("../docs/financial.md")]
struct FinancialDoctests;

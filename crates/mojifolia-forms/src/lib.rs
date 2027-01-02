//! Read forms from text with positions: which kind of document it is, its
//! fields and tables, and whether the numbers agree. Document kinds are
//! described in TOML ([`Template`]). No OCR happens here and the text is never
//! rewritten.
//!
//! ```
//! use mojifolia_forms::{Document, Piece, Rect, Template};
//!
//! let template = Template::from_toml(r#"
//!     [document]
//!     id = "example"
//!     title = "Example"
//!     [detect]
//!     keywords = ["請求書"]
//!     [[fields]]
//!     id = "total"
//!     labels = ["合計"]
//!     type = "amount"
//! "#)?;
//! let document = Document::from_pieces(vec![
//!     Piece::new(1, Rect::new(10.0, 10.0, 60.0, 30.0), "請求書"),
//!     Piece::new(1, Rect::new(10.0, 50.0, 60.0, 70.0), "合計"),
//!     Piece::new(1, Rect::new(200.0, 50.0, 280.0, 70.0), "¥1,200"),
//! ]);
//! assert!(template.detect(&document).is_some());
//! assert_eq!(template.extract(&document).amount("total"), Some(1200));
//! # Ok::<(), mojifolia_forms::Error>(())
//! ```

mod arithmetic;
mod check;
mod extract;
mod filled;
mod format;
mod identifier;
mod input;
mod item_lines;
mod rate;
mod sections;
mod template;
mod text;
mod value;

pub use check::{check_equals, Check, Status, Suggestion, Term};
pub use extract::{Extraction, Table, TableRow};
pub use filled::Filled;
pub use format::{parse_formatted, Format};
pub use identifier::{find_code, CheckDigit};
pub use input::{Document, Piece, Rect, Row};
pub use sections::{split_sections, Section, SectionRules, SectionText};
pub use template::{
    AtLeast, BaseUnit, Column, ColumnSum, Detect, Field, ItemLines, Nth, Position, RateLines,
    RateTotal, RowProduct, Sum, TableSpec, TaxCheck, Template, ValueType,
};
pub use text::{narrow, Normalized};
pub use value::{amounts_in, parse_amount, parse_date, parse_value, unit_in, Parsed, Value};

/// A template that cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid template: {0}")]
    Template(String),
}

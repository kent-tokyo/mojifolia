//! Trade documents: commercial invoices, packing lists and Japanese export and
//! import declarations, read with built-in [`mojifolia_forms`] templates. No rule
//! of customs law is judged, and no code is looked up.

use serde::Serialize;

use mojifolia_forms::{Document, Extraction, Template};

const TEMPLATES: [&str; 4] = [
    include_str!("trade/commercial_invoice.toml"),
    include_str!("trade/packing_list.toml"),
    include_str!("trade/export_declaration.toml"),
    include_str!("trade/import_declaration.toml"),
];

/// A document read with the template that fits it best.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TradeDocument {
    /// The id of the template, such as `trade.packing_list`.
    pub template: String,
    /// The share of the template's keywords found.
    pub detected: f64,
    #[serde(flatten)]
    pub extraction: Extraction,
}

/// The built-in templates.
pub fn templates() -> Vec<Template> {
    TEMPLATES
        .iter()
        .map(|t| Template::from_toml(t).expect("built-in templates are valid"))
        .collect()
}

/// Read the document with the built-in template that fits it best. `None` if
/// it is none of these kinds.
///
/// ```
/// # extern crate mojifolia_core as mojifolia;
/// use mojifolia::{build_page, trade, Quad, RecognizedLine};
///
/// let line = |y, text| RecognizedLine::text(Quad::from_rect(10.0, y, 200.0, 20.0), text);
/// let page = build_page(300, 100, vec![line(10.0, "PACKING LIST"), line(40.0, "Gross Weight")]);
/// let read = trade::read(&page.form_document()).unwrap();
/// assert_eq!(read.template, "trade.packing_list");
/// ```
pub fn read(document: &Document) -> Option<TradeDocument> {
    let (detected, template) = templates()
        .into_iter()
        .filter_map(|t| Some((t.detect(document)?, t)))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(TradeDocument {
        detected,
        extraction: template.extract(document),
        template: template.document.id,
    })
}

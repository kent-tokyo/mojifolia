//! Tax invoices of Korea, China, Taiwan, the United Kingdom and the EU, read
//! with built-in [`mojifolia_forms`] templates. Nothing is looked up at a tax
//! office, and whether a document is valid for tax purposes is not judged.
//! Japanese invoices are read by `mojifolia::invoice`.

use serde::Serialize;

use mojifolia_forms::{Document, Extraction, Template};

const TEMPLATES: [&str; 6] = [
    include_str!("tax_invoice/kr.toml"),
    include_str!("tax_invoice/cn.toml"),
    include_str!("tax_invoice/tw.toml"),
    include_str!("tax_invoice/vat_en.toml"),
    include_str!("tax_invoice/vat_de.toml"),
    include_str!("tax_invoice/vat_fr.toml"),
];

/// A tax invoice read with the template that fits it best.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaxInvoice {
    /// The id of the template, such as `kr.tax_invoice`.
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
/// use mojifolia::{build_page, tax_invoice, Quad, RecognizedLine};
///
/// let line = |y, text| RecognizedLine::text(Quad::from_rect(10.0, y, 300.0, 20.0), text);
/// let page = build_page(400, 100, vec![line(10.0, "전자세금계산서"), line(40.0, "공급가액")]);
/// let read = tax_invoice::read(&page.form_document()).unwrap();
/// assert_eq!(read.template, "kr.tax_invoice");
/// ```
pub fn read(document: &Document) -> Option<TaxInvoice> {
    let (detected, template) = templates()
        .into_iter()
        .filter_map(|t| Some((t.detect(document)?, t)))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(TaxInvoice {
        detected,
        extraction: template.extract(document),
        template: template.document.id,
    })
}

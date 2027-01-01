use serde::Serialize;

use crate::{Document, Extraction, Template};

/// What a template found, with the template it was.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Filled {
    /// The id of the template.
    pub template: String,
    /// The share of keywords found. `None` if the template has no keywords or
    /// the document does not fit it.
    pub detected: Option<f64>,
    #[serde(flatten)]
    pub extraction: Extraction,
}

impl Template {
    /// [`Template::detect`] and [`Template::extract`] together. The fields are
    /// read also where the document does not fit.
    pub fn fill(&self, document: &Document) -> Filled {
        Filled {
            template: self.document.id.clone(),
            detected: self.detect(document),
            extraction: self.extract(document),
        }
    }
}

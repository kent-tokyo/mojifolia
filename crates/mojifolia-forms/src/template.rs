//! Document kinds described in TOML.

use serde::Deserialize;

use crate::{Document, Error, Normalized, SectionRules};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    #[default]
    Text,
    Amount,
    Decimal,
    Date,
}

/// Where the value of a field stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    /// After the label or to its right, otherwise below it.
    #[default]
    Any,
    Right,
    Below,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub language: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detect {
    pub keywords: Vec<String>,
    #[serde(default = "one")]
    pub minimum_matches: usize,
    /// Any of these rules the template out.
    #[serde(default)]
    pub exclude: Vec<String>,
}

fn one() -> usize {
    1
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    /// Tried in this order.
    pub labels: Vec<String>,
    #[serde(default, rename = "type")]
    pub kind: ValueType,
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub id: String,
    /// Words of the column heading.
    pub labels: Vec<String>,
    #[serde(default, rename = "type")]
    pub kind: ValueType,
}

/// A table with any number of rows under a heading row.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableSpec {
    pub id: String,
    pub columns: Vec<Column>,
    /// Headings that must be found in one row to start the table.
    #[serde(default = "two")]
    pub minimum_columns: usize,
    /// A row that starts with one of these ends the table.
    #[serde(default)]
    pub end: Vec<String>,
}

fn two() -> usize {
    2
}

/// `equals` is the sum of the amounts named in `sum`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sum {
    pub id: String,
    pub equals: String,
    pub sum: Vec<String>,
    #[serde(default)]
    pub tolerance: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub document: Info,
    pub detect: Option<Detect>,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub tables: Vec<TableSpec>,
    #[serde(default)]
    pub checks: Vec<Sum>,
    pub sections: Option<SectionRules>,
}

impl Template {
    pub fn from_toml(toml: &str) -> Result<Self, Error> {
        let template: Self = toml::from_str(toml).map_err(|e| Error::Template(e.to_string()))?;
        let empty = |labels: &[String]| {
            labels.is_empty() || labels.iter().any(|l| Normalized::new(l).text.is_empty())
        };
        if let Some(d) = &template.detect {
            if empty(&d.keywords) || d.minimum_matches == 0 {
                return Err(Error::Template("detect needs keywords".into()));
            }
        }
        let columns = template.tables.iter().flat_map(|t| &t.columns);
        if template.fields.iter().any(|f| empty(&f.labels))
            || columns.into_iter().any(|c| empty(&c.labels))
        {
            return Err(Error::Template("a field or column has no label".into()));
        }
        for check in &template.checks {
            let known = |id: &String| template.fields.iter().any(|f| &f.id == id);
            if check.sum.is_empty() || !check.sum.iter().chain([&check.equals]).all(known) {
                return Err(Error::Template(format!(
                    "check {} names an unknown field",
                    check.id
                )));
            }
        }
        Ok(template)
    }

    /// The share of keywords found, if the document fits this template.
    pub fn detect(&self, document: &Document) -> Option<f64> {
        let detect = self.detect.as_ref()?;
        let rows: Vec<Normalized> = document
            .rows()
            .iter()
            .map(|r| Normalized::new(&r.text()))
            .collect();
        let found = |word: &String| rows.iter().any(|r| r.contains(word));
        if detect.exclude.iter().any(found) {
            return None;
        }
        let matches = detect.keywords.iter().filter(|k| found(k)).count();
        (matches >= detect.minimum_matches).then_some(matches as f64 / detect.keywords.len() as f64)
    }
}

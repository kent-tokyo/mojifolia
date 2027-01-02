//! Document kinds described in TOML.

use serde::Deserialize;

use crate::{CheckDigit, Document, Error, Format, Normalized, SectionRules};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    #[default]
    Text,
    Amount,
    Decimal,
    Date,
    /// A number with an optional currency, such as `US$1,200.50`.
    Money,
    /// A column in thousands, optionally followed by the three digits below
    /// a thousand, as on declaration forms: `2,500 000` is 2500000.
    Thousands,
    /// An amount in the formal numerals of Chinese.
    NumberWords,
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
    /// To the right of the label, also a little above or below it, as on
    /// printed forms whose labels stand beside a box.
    Beside,
    /// To the left of the label, as a total before the name of its box.
    Left,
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
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default, rename = "type")]
    pub kind: ValueType,
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub required: bool,
    /// Rows a text value may span below its label, such as a name and address.
    #[serde(default = "one")]
    pub lines: usize,
    /// The value is a code of one of these forms, as in
    /// [`find_code`](crate::find_code).
    #[serde(default)]
    pub patterns: Vec<String>,
    /// Adds the check `<id>_check_digit`.
    pub check_digit: Option<CheckDigit>,
    /// The label starts its piece of text.
    #[serde(default)]
    pub at_start: bool,
    /// The label stands `of` times, as for a seller and a buyer, and this is
    /// the `nth`. Nothing is read when it is found another number of times.
    pub nth: Option<Nth>,
    /// Which value to the right of the label, starting at 1.
    pub value: Option<usize>,
    /// A label in the heading row of one of the tables is not used, as where
    /// a column and a field share a name.
    #[serde(default)]
    pub outside_tables: bool,
    /// A label in a piece with one of these words is not used.
    #[serde(default)]
    pub except: Vec<String>,
    /// Without a label, take the first value in the document that has the form
    /// of `patterns` or of the type.
    #[serde(default)]
    pub anywhere: bool,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nth {
    pub nth: usize,
    pub of: usize,
}

/// The tax is a rate of its base, within one of its last digit.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaxCheck {
    pub id: String,
    /// Check each row of this table instead of the fields.
    pub table: Option<String>,
    pub base: String,
    pub tax: String,
    /// The column or field that states the rate, such as `13%`.
    pub rate: Option<String>,
    /// Rates of which one has to fit, where none is stated.
    #[serde(default)]
    pub rates: Vec<String>,
    /// The base may be taxed at several rates: a tax that fits no single rate
    /// is `unknown`, and `failed` only above the highest.
    #[serde(default)]
    pub mixed: bool,
    /// The tax was rounded in every row of this table, so it may be off by
    /// one per row.
    pub rounded_by: Option<String>,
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
    /// A column every row has. A row without a readable value in it continues
    /// the text of the row above, or is not part of the table.
    pub require: Option<String>,
    /// A column that lets the table go on to a following page that does not
    /// repeat the heading row. Only rows with a readable value in it are taken
    /// there.
    pub continue_with: Option<String>,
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

/// In every row of `table`, `equals` is the product of the two `factors`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowProduct {
    pub id: String,
    pub table: String,
    pub equals: String,
    pub factors: [String; 2],
}

/// The field `equals` is the sum of a table column.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnSum {
    pub id: String,
    pub table: String,
    pub column: String,
    pub equals: String,
}

/// The number of field `large` is not below that of field `small`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtLeast {
    pub id: String,
    pub large: String,
    pub small: String,
}

/// Items listed without a heading row, as on receipts: a name and a price in
/// a row, with an optional count and unit price near it. The result is a table
/// with `description`, `amount` and, where stated, `quantity`, `unit` and
/// `unit_price`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemLines {
    pub id: String,
    /// A row with one of these ends the items.
    pub end: Vec<String>,
    /// A row with one of these is not an item.
    #[serde(default)]
    pub skip: Vec<String>,
    /// An item with one of these in its name is taken off.
    #[serde(default)]
    pub discount: Vec<String>,
    /// Units of a count, as in `2コ`.
    pub units: Vec<String>,
}

/// Tax lines found around their rate: the base on its left and the tax on its
/// right. Each tax must be the rate of the base, the base cut to `base_unit`
/// first and the tax to the yen or to `tax_unit`. The result is a table with
/// the columns `base`, `rate` and `tax`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLines {
    pub id: String,
    pub base_unit: i64,
    pub tax_unit: i64,
    /// Rates whose base is cut to another unit.
    #[serde(default)]
    pub base_units: Vec<BaseUnit>,
    #[serde(default)]
    pub totals: Vec<RateTotal>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseUnit {
    pub rate: String,
    pub unit: i64,
}

/// The field `equals` is the sum of the taxes at `rates`, cut to `tax_unit`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateTotal {
    pub equals: String,
    pub rates: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub document: Info,
    pub detect: Option<Detect>,
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub tables: Vec<TableSpec>,
    #[serde(default)]
    pub checks: Vec<Sum>,
    #[serde(default)]
    pub row_products: Vec<RowProduct>,
    #[serde(default)]
    pub column_sums: Vec<ColumnSum>,
    #[serde(default)]
    pub at_least: Vec<AtLeast>,
    #[serde(default)]
    pub rate_lines: Vec<RateLines>,
    #[serde(default)]
    pub tax_checks: Vec<TaxCheck>,
    #[serde(default)]
    pub item_lines: Vec<ItemLines>,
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
        let unlabeled = |f: &Field| {
            f.anywhere
                && f.labels.is_empty()
                && (!f.patterns.is_empty() || f.kind != ValueType::Text)
        };
        if template
            .fields
            .iter()
            .any(|f| !unlabeled(f) && empty(&f.labels))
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
        let field = |id: &str| template.fields.iter().any(|f| f.id == id);
        let column = |table: &str, id: &str| {
            template
                .tables
                .iter()
                .any(|t| t.id == table && t.columns.iter().any(|c| c.id == id))
        };
        if template.tables.iter().any(|t| {
            t.require
                .as_ref()
                .is_some_and(|r| t.columns.iter().all(|c| &c.id != r))
        }) {
            return Err(Error::Template("require names an unknown column".into()));
        }
        let rows = template
            .row_products
            .iter()
            .all(|c| column(&c.table, &c.equals) && c.factors.iter().all(|f| column(&c.table, f)));
        let sums = template
            .column_sums
            .iter()
            .all(|c| column(&c.table, &c.column) && field(&c.equals));
        let order = template
            .at_least
            .iter()
            .all(|c| field(&c.large) && field(&c.small));
        let totals = template
            .rate_lines
            .iter()
            .flat_map(|l| &l.totals)
            .all(|t| field(&t.equals));
        let taxes = template.tax_checks.iter().all(|c| match &c.table {
            Some(t) => [Some(&c.base), Some(&c.tax), c.rate.as_ref()]
                .into_iter()
                .flatten()
                .all(|id| column(t, id)),
            None => [Some(&c.base), Some(&c.tax), c.rate.as_ref()]
                .into_iter()
                .flatten()
                .all(|id| field(id)),
        } && (c.rate.is_some() || !c.rates.is_empty())
            && c.rates.iter().all(|r| crate::rate::rate(r).is_some()));
        let words = |l: &[String]| l.iter().any(|w| Normalized::new(w).text.is_empty());
        if template
            .item_lines
            .iter()
            .any(|l| empty(&l.end) || empty(&l.units) || words(&l.skip) || words(&l.discount))
        {
            return Err(Error::Template("item_lines has an empty word".into()));
        }
        if !(rows && sums && order && totals && taxes) {
            return Err(Error::Template("a check names an unknown value".into()));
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

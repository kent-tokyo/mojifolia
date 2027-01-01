//! From rows of text to the entries of an invoice.

use std::sync::OnceLock;

use mojifolia_forms::{
    amounts_in, narrow, parse_date, Document, Normalized, Parsed, Piece, Table, Template, Value,
    ValueType,
};

use crate::{find_registration_number, rates::known_rate, Invoice, Issuer, Item, Kind, TaxLine};

fn template() -> &'static Template {
    static TEMPLATE: OnceLock<Template> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        Template::from_toml(crate::TEMPLATE).expect("the built-in template is tested")
    })
}

/// Read an invoice from positioned text. Nothing found is `None`.
pub fn read(document: &Document) -> Invoice {
    let mut extraction = template().extract(document);
    let items_table = extraction.tables.pop();
    let mut take = |id: &str| extraction.fields.remove(id);
    let (invoice_number, mut issue_date, transaction_date, due_date, total) = (
        take("invoice_number"),
        take("issue_date"),
        take("transaction_date"),
        take("due_date"),
        take("total"),
    );
    let registration = registration(document);
    let recipient = recipient(document);
    let issuer_name = issuer_name(document, registration.as_ref(), recipient.as_ref());
    let items = items_table.as_ref().map_or_else(Vec::new, items);
    // A date standing alone, as on most receipts.
    if issue_date.is_none() && transaction_date.is_none() {
        issue_date = first_date(document, due_date.as_ref());
    }
    let tax_summary = tax_summary(document, items_table.as_ref());
    let bank_account = document
        .rows()
        .iter()
        .map(|r| r.text())
        .filter(|t| {
            let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
            has(&["銀行", "信用金庫", "信用組合", "農協"]) && has(&["普通", "当座", "支店"])
                || has(&["口座番号", "口座名義"])
        })
        .collect();
    let mut invoice = Invoice {
        document_type: if recipient.is_some() {
            Kind::Qualified
        } else {
            Kind::Simplified
        },
        invoice_number,
        issue_date,
        transaction_date,
        due_date,
        issuer: Issuer {
            name: issuer_name,
            registration_number: registration,
        },
        recipient,
        items,
        tax_summary,
        total,
        bank_account,
        validation: crate::verify::empty(),
    };
    crate::verify::verify(&mut invoice);
    invoice
}

fn registration(document: &Document) -> Option<Value> {
    let found = |piece: &Piece, text: &str| {
        find_registration_number(text).map(|number| {
            let mut value = Value::from_piece(piece, text, ValueType::Text);
            value.parsed = Parsed::Text(number);
            value
        })
    };
    document.rows().iter().find_map(|row| {
        row.pieces
            .iter()
            .find_map(|p| found(p, &p.text))
            // The letter and the digits may have been detected apart.
            .or_else(|| row.pieces.first().and_then(|p| found(p, &row.text())))
    })
}

fn recipient(document: &Document) -> Option<Value> {
    document.rows().iter().take(15).find_map(|row| {
        row.pieces.iter().enumerate().find_map(|(i, piece)| {
            let text = piece.text.trim();
            let name = text
                .strip_suffix("御中")
                .or_else(|| text.strip_suffix('様'))?
                .trim();
            // The honorific may have been detected apart from the name.
            let (piece, name) = match (name.is_empty(), i.checked_sub(1)) {
                (false, _) => (piece, name),
                (true, Some(j)) => (&row.pieces[j], row.pieces[j].text.trim()),
                (true, None) => return None,
            };
            // "お客様" and "お疲れ様" are not names.
            if name.chars().count() < 2 || name.ends_with('客') {
                return None;
            }
            Some(Value::from_piece(piece, name, ValueType::Text))
        })
    })
}

const COMPANY: [&str; 12] = [
    "株式会社",
    "有限会社",
    "合同会社",
    "合資会社",
    "(株)",
    "(有)",
    "㈱",
    "㈲",
    "商店",
    "事務所",
    "法人",
    "組合",
];

/// The company name closest to the registration number.
fn issuer_name(
    document: &Document,
    registration: Option<&Value>,
    recipient: Option<&Value>,
) -> Option<Value> {
    let narrowed = |s: &str| s.chars().map(narrow).collect::<String>();
    let candidates = document.pieces().filter(|p| {
        let text = narrowed(&p.text);
        let honorific = text.trim_end().ends_with("御中") || text.trim_end().ends_with('様');
        let bank = ["銀行", "口座", "信用金庫"]
            .iter()
            .any(|w| text.contains(w));
        let recipient = recipient.is_some_and(|r| text.contains(&narrowed(&r.raw)));
        !honorific && !bank && !recipient && COMPANY.iter().any(|w| text.contains(&narrowed(w)))
    });
    let chosen = match registration {
        Some(r) => candidates.min_by(|a, b| {
            let far = |p: &Piece| {
                let pages = f64::from(p.page.abs_diff(r.page)) * 1e9;
                let x = p.rect.left - r.rect.left;
                let y = p.rect.center_y() - r.rect.center_y();
                pages + x.hypot(y)
            };
            far(a).total_cmp(&far(b))
        }),
        None => candidates.into_iter().next(),
    }?;
    Some(Value::from_piece(chosen, &chosen.text, ValueType::Text))
}

fn first_date(document: &Document, due: Option<&Value>) -> Option<Value> {
    document
        .pieces()
        .filter(|p| due.is_none_or(|d| d.rect != p.rect || d.page != p.page))
        .find_map(|p| {
            let date = parse_date(&p.text)?;
            let mut value = Value::from_piece(p, &p.text, ValueType::Text);
            value.parsed = Parsed::Date(date);
            Some(value)
        })
}

/// The percentages written in a text, with the byte offset after each.
fn percentages(text: &str) -> Vec<(usize, u8)> {
    let mut out = Vec::new();
    let mut digits = String::new();
    for (at, c) in text.char_indices() {
        match narrow(c) {
            d if d.is_ascii_digit() => digits.push(d),
            '%' => {
                if let Some(rate) = digits.parse().ok().filter(|&r| known_rate(r)) {
                    out.push((at + c.len_utf8(), rate));
                }
                digits.clear();
            }
            ' ' => {}
            _ => digits.clear(),
        }
    }
    out
}

fn marked(text: &str) -> bool {
    text.trim_start().starts_with(['※', '*', '＊', '★'])
        || text.trim_end().ends_with(['※', '*', '＊', '★', '軽'])
}

fn items(table: &Table) -> Vec<Item> {
    table
        .rows
        .iter()
        .filter_map(|row| {
            let cell = |id: &str| row.cells.get(id).cloned();
            let (description, amount) = (cell("description"), cell("amount"));
            // A note or a continuation line is not an item.
            amount.as_ref()?.amount()?;
            let reduced = row.cells.values().any(|v| marked(&v.raw));
            let rate = row
                .cells
                .get("rate")
                .and_then(|v| percentages(&v.raw).first().map(|p| p.1));
            Some(Item {
                date: cell("date"),
                description,
                quantity: cell("quantity"),
                unit_price: cell("unit_price"),
                amount,
                rate,
                reduced,
            })
        })
        .collect()
}

/// Which of the two amounts of a rate a piece of text names.
#[derive(Clone, Copy, PartialEq)]
enum Names {
    Amount,
    Tax,
}

/// Rows that state a total or a tax for a rate, such as `10%対象 8,000円`,
/// `消費税(10%) 800円` or `8% | 5,000 | 400` under a heading.
fn tax_summary(document: &Document, items: Option<&Table>) -> Vec<TaxLine> {
    let item_rows: Vec<(u32, f64)> = items.map_or_else(Vec::new, |t| {
        t.rows
            .iter()
            .filter(|r| r.cells.get("amount").and_then(Value::amount).is_some())
            .map(|r| (r.page, r.top))
            .collect()
    });
    let mut lines: Vec<TaxLine> = Vec::new();
    for row in document.rows() {
        if item_rows.contains(&(row.page, row.top())) {
            continue;
        }
        // The row as one string, remembering which piece each byte came from.
        let mut text = String::new();
        let mut ends = Vec::new();
        for piece in &row.pieces {
            text.push_str(&piece.text);
            text.push(' ');
            ends.push(text.len());
        }
        let rates = percentages(&text);
        for (i, &(after, rate)) in rates.iter().enumerate() {
            // The words of this rate run from the previous rate to the next.
            let before = i.checked_sub(1).map_or(0, |j| rates[j].0);
            let until = rates.get(i + 1).map_or(text.len(), |r| r.0);
            let lead = Normalized::new(&text[before..after]);
            let tail = Normalized::new(&text[after..until]);
            let says = |words: &[&str]| words.iter().any(|w| lead.contains(w) || tail.contains(w));
            let included = if says(&["税込", "内税", "内消費税", "うち消費税"]) {
                Some(true)
            } else if says(&["税抜", "外税"]) {
                Some(false)
            } else {
                None
            };
            let mut previous = after;
            // "消費税(10%) 800" names the tax before the rate.
            let mut names = if lead.contains("消費税") && !lead.contains("対象") {
                Names::Tax
            } else {
                Names::Amount
            };
            let mut found: Vec<(Names, Value)> = Vec::new();
            for (at, value) in amounts_in(&text[after..until]) {
                let at = after + at;
                let label = Normalized::new(&text[previous..at]);
                if label.contains("消費税") || label.contains("税額") || label.contains("内税")
                {
                    names = Names::Tax;
                }
                let Some(piece) = ends.iter().position(|&e| at < e) else {
                    continue;
                };
                let piece = &row.pieces[piece];
                let mut read = Value::from_piece(piece, &piece.text, ValueType::Text);
                read.parsed = Parsed::Amount(value);
                found.push((names, read));
                // A second figure without words is the tax column.
                names = Names::Tax;
                let figure = |c: char| !(narrow(c).is_ascii_digit() || narrow(c) == ',');
                previous = at + text[at..].find(figure).unwrap_or(text.len() - at);
            }
            if found.is_empty() {
                continue;
            }
            let index = lines
                .iter()
                .position(|l| l.rate == rate)
                .unwrap_or_else(|| {
                    lines.push(TaxLine {
                        rate,
                        amount: None,
                        tax: None,
                        tax_included: None,
                    });
                    lines.len() - 1
                });
            let line = &mut lines[index];
            line.tax_included = line.tax_included.or(included);
            for (names, value) in found {
                let slot = match names {
                    Names::Amount => &mut line.amount,
                    Names::Tax => &mut line.tax,
                };
                slot.get_or_insert(value);
            }
        }
    }
    lines.sort_by_key(|l| std::cmp::Reverse(l.rate));
    lines
}

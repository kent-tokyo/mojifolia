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
    // Items under a heading row, otherwise the lines of a receipt.
    let mut tables = std::mem::take(&mut extraction.tables);
    tables.retain(|t| !t.rows.is_empty());
    tables.sort_by_key(|t| t.id != "items");
    let items_table = tables.into_iter().next();
    let mut take = |id: &str| extraction.fields.remove(id);
    let (invoice_number, mut issue_date, transaction_date, due_date, total) = (
        take("invoice_number"),
        take("issue_date"),
        take("transaction_date"),
        take("due_date"),
        take("total"),
    );
    let (subtotal, tendered, change, item_count) = (
        take("subtotal"),
        take("tendered"),
        take("change"),
        take("item_count"),
    );
    let registration = registration(document);
    let recipient = recipient(document);
    let mut issuer_name = issuer_name(document, registration.as_ref(), recipient.as_ref());
    // A receipt starts with the name of the shop, often without a company form.
    if issuer_name.is_none() && recipient.is_none() {
        issuer_name = shop_name(document);
    }
    let items = items_table.as_ref().map_or_else(Vec::new, items);
    // A date standing alone, as on most receipts.
    if issue_date.is_none() && transaction_date.is_none() {
        issue_date = first_date(document, due_date.as_ref());
    }
    let Summary {
        sales: tax_summary,
        returns,
        conflicts,
    } = tax_summary(document, items_table.as_ref());
    let bank_account = document
        .rows()
        .iter()
        .map(|r| r.text())
        .filter(|t| {
            let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
            has(&["銀行", "信用金庫", "信用組合", "農協"]) && has(&["普通", "当座", "支店"])
                || has(&["口座番号", "口座名義"])
        })
        .collect::<Vec<String>>();
    let mut invoice = Invoice {
        document_type: if titled_return(document) {
            Kind::Return
        } else if recipient.is_some() {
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
        returns,
        total,
        subtotal,
        tendered,
        change,
        item_count,
        payment_method: payment_method(document),
        transaction_time: time(document),
        phone: phone(document),
        accounts: crate::account::accounts(&bank_account),
        bank_account,
        validation: crate::verify::empty(),
    };
    invoice.validation.review = conflicts
        .iter()
        .map(|rate| format!("conflicting_amounts_{rate}"))
        .collect();
    // Figures in another currency are not read yet; say so.
    if document.pieces().any(|p| foreign_currency(&p.text)) {
        invoice.validation.review.push("foreign_currency".into());
    }
    crate::verify::verify(&mut invoice);
    invoice
}

/// Whether a piece of text states an amount in a currency other than yen.
fn foreign_currency(text: &str) -> bool {
    let text: String = text.chars().map(narrow).collect::<String>().to_uppercase();
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    ['$', '€', '£'].iter().any(|&sign| {
        text.match_indices(sign)
            .any(|(at, _)| digit(text[at + sign.len_utf8()..].trim_start().chars().next()))
    }) || ["USD", "EUR", "GBP"].iter().any(|code| text.contains(code))
}

fn titled_return(document: &Document) -> bool {
    document.rows().iter().take(6).any(|row| {
        let text = Normalized::new(&row.text());
        text.contains("返還請求書") || text.contains("返還インボイス")
    })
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

/// The first line near the top that can be a name.
fn shop_name(document: &Document) -> Option<Value> {
    const NOT_A_NAME: [&str; 14] = [
        "領収",
        "レシート",
        "請求",
        "明細",
        "御中",
        "様",
        "ありがとう",
        "TEL",
        "電話",
        "登録番号",
        "No.",
        "日",
        "時刻",
        "番号",
    ];
    let piece = document.rows().iter().take(4).find_map(|row| {
        row.pieces.iter().find(|p| {
            let text = Normalized::new(&p.text);
            let letters = text.text.chars().filter(|c| c.is_alphabetic()).count();
            letters >= 2
                && !NOT_A_NAME.iter().any(|w| text.contains(w))
                && parse_date(&p.text).is_none()
                // "車番 S-083" and the like are not names.
                && !p.text.chars().any(|c| narrow(c).is_ascii_digit())
        })
    })?;
    Some(Value::from_piece(piece, &piece.text, ValueType::Text))
}

const PAYMENTS: [(&str, &str); 14] = [
    ("クレジット", "credit_card"),
    ("クレカ", "credit_card"),
    ("デビット", "debit_card"),
    ("電子マネー", "electronic_money"),
    ("交通系", "electronic_money"),
    ("コード決済", "code"),
    ("QR決済", "code"),
    ("バーコード決済", "code"),
    ("PayPay", "code"),
    ("楽天ペイ", "code"),
    ("d払い", "code"),
    ("商品券", "voucher"),
    ("現金", "cash"),
    ("お釣り", "cash"),
];

/// How it was paid, if a line says so.
fn payment_method(document: &Document) -> Option<Value> {
    PAYMENTS.iter().find_map(|(word, method)| {
        document.pieces().find_map(|p| {
            Normalized::new(&p.text).contains(word).then(|| {
                let mut value = Value::from_piece(p, &p.text, ValueType::Text);
                value.parsed = Parsed::Text((*method).to_owned());
                value
            })
        })
    })
}

/// `HH:MM` after the date of the sale.
fn time(document: &Document) -> Option<Value> {
    document.rows().iter().find_map(|row| {
        let text: String = row.text().chars().map(narrow).collect();
        parse_date(&text)?;
        let text = text.replace('時', ":");
        let time = text.match_indices(':').find_map(|(at, _)| {
            let hour: String = text[..at]
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let minute: String = text[at + 1..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let (h, m): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
            (minute.len() == 2 && h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
        })?;
        let piece = row
            .pieces
            .iter()
            .find(|p| p.text.contains([':', '：', '時']))?;
        let mut value = Value::from_piece(piece, &piece.text, ValueType::Text);
        value.parsed = Parsed::Text(time);
        Some(value)
    })
}

/// A telephone number of ten or eleven digits starting with 0.
fn phone(document: &Document) -> Option<Value> {
    document.rows().iter().find_map(|row| {
        let text: String = row.text().chars().map(narrow).collect();
        let upper = text.to_uppercase();
        let at = ["TEL", "電話"]
            .iter()
            .find_map(|w| upper.find(w).map(|at| at + w.len()))?;
        let number: String = upper[at..]
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || " -()".contains(*c))
            .collect();
        let digits = number.chars().filter(char::is_ascii_digit).count();
        if !number.starts_with('0') || !(10..=11).contains(&digits) {
            return None;
        }
        let piece = row.pieces.last()?;
        let mut value = Value::from_piece(piece, &piece.text, ValueType::Text);
        value.parsed = Parsed::Text(number.trim().replace(' ', "-"));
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
            // A sum carried from or to another page is not an item.
            if row.cells.values().any(|v| {
                ["繰越", "繰り越し", "前頁", "次頁"]
                    .iter()
                    .any(|w| v.raw.contains(w))
            }) {
                return None;
            }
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
#[derive(Default)]
struct Summary {
    sales: Vec<TaxLine>,
    returns: Vec<TaxLine>,
    /// Rates for which two different figures are stated.
    conflicts: Vec<u8>,
}

fn tax_summary(document: &Document, items: Option<&Table>) -> Summary {
    let item_rows: Vec<(u32, f64)> = items.map_or_else(Vec::new, |t| {
        t.rows
            .iter()
            .filter(|r| r.cells.get("amount").and_then(Value::amount).is_some())
            .map(|r| (r.page, r.top))
            .collect()
    });
    let mut out = Summary::default();
    // The rate of the row above, while its tax is still to come.
    let mut open: Option<(bool, usize)> = None;
    for row in document.rows() {
        let above = open.take();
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
        // "消費税 ¥74" under "10%対象 ¥745".
        if let (Some((back, index)), true) = (above, rates.is_empty()) {
            let mut amounts = amounts_in(&text).into_iter();
            if let (true, Some((at, value)), None) = (
                Normalized::new(&text).contains("消費税"),
                amounts.next(),
                amounts.next(),
            ) {
                if let Some(piece) = ends.iter().position(|&e| at < e) {
                    let piece = &row.pieces[piece];
                    let mut read = Value::from_piece(piece, &piece.text, ValueType::Text);
                    read.parsed = Parsed::Amount(value);
                    let lines = if back {
                        &mut out.returns
                    } else {
                        &mut out.sales
                    };
                    lines[index].tax.get_or_insert(read);
                }
            }
        }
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
            // "外税8% 64" and "内税 8% 47" state a tax; "外税8%対象額" an amount.
            let of_tax = ["消費税", "外税", "内税"].iter().any(|w| lead.contains(w));
            let of_amount = lead.contains("対象") || tail.contains("対象");
            let mut names = if of_tax && !of_amount {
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
            // Figures of the other sign beside the sales of a rate are what
            // was taken back from them.
            let sign = |v: &Value| v.amount().map(i64::signum);
            let back = sign(&found[0].1) == Some(-1)
                && out
                    .sales
                    .iter()
                    .any(|l| l.rate == rate && l.amount.as_ref().and_then(sign) == Some(1));
            let lines = if back {
                &mut out.returns
            } else {
                &mut out.sales
            };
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
            if line.tax.is_none() && found.iter().all(|f| f.0 == Names::Amount) {
                open = Some((back, index));
            }
            for (names, value) in found {
                let slot = match names {
                    Names::Amount => &mut line.amount,
                    Names::Tax => &mut line.tax,
                };
                let first = slot.get_or_insert_with(|| value.clone());
                if first.amount() != value.amount() && !out.conflicts.contains(&rate) {
                    out.conflicts.push(rate);
                }
            }
        }
    }
    out.sales.sort_by_key(|l| std::cmp::Reverse(l.rate));
    out.returns.sort_by_key(|l| std::cmp::Reverse(l.rate));
    out
}

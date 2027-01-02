//! From rows of text to the entries of an invoice.

use std::sync::OnceLock;

use mojifolia_forms::{
    amounts_in, narrow, parse_date, Document, Normalized, Parsed, Piece, Table, Template, Value,
    ValueType,
};

use crate::currency::{exchange_rate, minor, money_in, written_currency};
use crate::{find_registration_number, rates::known_rate, Invoice, Issuer, Item, Kind, TaxLine};

fn template() -> &'static Template {
    static TEMPLATE: OnceLock<Template> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        Template::from_toml(crate::TEMPLATE).expect("the built-in template is tested")
    })
}

/// The template with the amounts read as money with decimals.
fn money_template() -> &'static Template {
    static TEMPLATE: OnceLock<Template> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let source = crate::TEMPLATE.replace("type = \"amount\"", "type = \"money\"");
        Template::from_toml(&source).expect("the built-in template is tested")
    })
}

/// Read an invoice from positioned text. Nothing found is `None`.
pub fn read(document: &Document) -> Invoice {
    let mut extraction = template().extract(document);
    // A total written with "JPY" is yen, whatever else is on the page.
    let yen_total = money_template()
        .extract(document)
        .fields
        .remove("total")
        .and_then(|mut total| match total.parsed {
            Parsed::Money {
                currency: Some(ref code),
                digits,
                scale: 0,
            } if code == "JPY" => {
                total.parsed = Parsed::Amount(digits);
                Some(total)
            }
            _ => None,
        });
    if let Some(total) = yen_total {
        let read = extraction.fields.get("total").and_then(Value::amount);
        if read.is_none() {
            extraction.fields.insert("total".into(), total);
        }
    }
    // Another currency only when no total can be read as yen: a yen invoice
    // may well mention dollars.
    let currency = written_currency(document).filter(|_| {
        !extraction
            .fields
            .get("total")
            .is_some_and(|t| t.amount().is_some())
    });
    if currency.is_some() {
        extraction = money_template().extract(document);
    }
    // Items under a heading row, otherwise the lines of a receipt.
    let mut tables = std::mem::take(&mut extraction.tables);
    tables.retain(|t| !t.rows.is_empty());
    tables.sort_by_key(|t| t.id != "items");
    let items_table = tables.into_iter().next();
    let mut take = |id: &str| extraction.fields.remove(id);
    let (invoice_number, mut issue_date, transaction_date, due_date, mut total) = (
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
    let company = issuer_name(document, registration.as_ref(), recipient.as_ref());
    // A receipt is headed by the name of the shop; the company that runs it may
    // stand further down. Other documents are headed by what they are.
    let titled = document.rows().iter().take(6).any(|r| {
        let text = Normalized::new(&r.text()).text;
        ["請求書", "invoice", "注文書", "見積書", "納品書", "通知書"]
            .iter()
            .any(|title| text.contains(title))
    });
    let receipt = recipient.is_none() && !titled && currency.is_none();
    let issuer_name = receipt
        .then(|| shop_name(document))
        .flatten()
        .or_else(|| company.clone());
    let items = items_table.as_ref().map_or_else(Vec::new, items);
    // Receipts set the total in large type, which can fall out of the row of
    // its label. Read it again before giving up.
    if total.is_none() && receipt {
        total = receipt_total(document, tendered.as_ref(), change.as_ref());
    }
    // A date standing alone, as on most receipts.
    if issue_date.is_none() && transaction_date.is_none() {
        issue_date = first_date(document, due_date.as_ref());
    }
    let Summary {
        sales: tax_summary,
        returns,
        conflicts,
    } = tax_summary(document, items_table.as_ref(), currency);
    let mut tax_summary = tax_summary;
    if tax_summary.is_empty() && currency.is_none() {
        tax_summary.extend(tax_without_rate(document, total.as_ref()));
    }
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
        currency: currency.map(str::to_owned),
        invoice_number,
        issue_date,
        transaction_date,
        due_date,
        issuer: Issuer {
            name: issuer_name,
            company,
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
    // Another currency beside yen totals is not read; say so.
    if currency.is_none() && written_currency(document).is_some() {
        invoice.validation.review.push("foreign_currency".into());
    }
    if let Some(code) = currency {
        // "$" alone is shared by several currencies; the code of the document
        // says which.
        let items = invoice
            .items
            .iter_mut()
            .flat_map(|i| [&mut i.amount, &mut i.unit_price]);
        for value in [&mut invoice.total, &mut invoice.subtotal]
            .into_iter()
            .chain(items)
            .flatten()
        {
            if let Parsed::Money { currency, .. } = &mut value.parsed {
                currency.get_or_insert_with(|| code.to_owned());
            }
        }
        let mut copy = crate::currency::in_hundredths(&invoice);
        crate::verify::verify(&mut copy);
        // Differences are in hundredths.
        invoice.validation = copy.validation;
        for (line, checked) in invoice.tax_summary.iter_mut().zip(copy.tax_summary) {
            line.tax_included = checked.tax_included;
        }
        for (line, checked) in invoice.returns.iter_mut().zip(copy.returns) {
            line.tax_included = checked.tax_included;
        }
        add_yen_checks(&mut invoice, document);
    } else {
        crate::verify::verify(&mut invoice);
    }
    invoice
}

/// The tax in yen must be stated on a qualified invoice in another currency.
fn add_yen_checks(invoice: &mut Invoice, document: &Document) {
    let checks = crate::currency::yen_checks(invoice, exchange_rate(document));
    let validation = &mut invoice.validation;
    for check in &checks {
        match check.status {
            mojifolia_forms::Status::Passed => {}
            mojifolia_forms::Status::Failed => {
                validation.arithmetic = mojifolia_forms::Status::Failed;
                validation.review.push(format!("{}_failed", check.rule));
            }
            mojifolia_forms::Status::Unknown => {
                validation
                    .review
                    .push(format!("{}_not_checked", check.rule));
            }
        }
    }
    validation.checks.extend(checks);
    let lines = invoice.tax_summary.iter().chain(&invoice.returns);
    let stated = lines
        .filter(|l| l.rate != 0)
        .all(|l| l.tax_in_yen.is_some());
    if !stated || invoice.tax_summary.is_empty() {
        invoice
            .validation
            .missing_qualified
            .push("tax_in_yen".into());
        invoice
            .validation
            .missing_simplified
            .push("tax_in_yen".into());
    }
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

const COMPANY: [&str; 17] = [
    " Ltd",
    " Inc",
    "G.K.",
    "K.K.",
    "Co.,",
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
        // A justified name is stored with spaces between its characters.
        let text = narrowed(&p.text);
        let close: String = text.split_whitespace().collect();
        let honorific = text.trim_end().ends_with("御中") || text.trim_end().ends_with('様');
        let bank = ["銀行", "口座", "信用金庫"]
            .iter()
            .any(|w| text.contains(w));
        let recipient = recipient.is_some_and(|r| text.contains(&narrowed(&r.raw)));
        !honorific
            && !bank
            && !recipient
            && COMPANY
                .iter()
                .any(|w| text.contains(w) || (!w.is_ascii() && close.contains(&narrowed(w))))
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
    };
    let Some(chosen) = chosen else {
        return spaced_name(document);
    };
    // "Sample G.K. Registration Number: ..." names the company only up to its
    // form.
    let end = [" Ltd", " Inc", "G.K.", "K.K."]
        .iter()
        .find_map(|w| chosen.text.find(w).map(|at| at + w.len()));
    let name = end.map_or(chosen.text.as_str(), |at| &chosen.text[..at]);
    Some(Value::from_piece(chosen, name, ValueType::Text))
}

/// A company name set one character at a time, as on printed order forms.
fn spaced_name(document: &Document) -> Option<Value> {
    document.rows().iter().find_map(|row| {
        let single = |p: &Piece| p.text.trim().chars().count() == 1;
        let mut runs = row.pieces.split(|p| !single(p));
        runs.find_map(|run| {
            let name: String = run.iter().map(|p| p.text.trim()).collect();
            ["株式会社", "有限会社", "合同会社"]
                .iter()
                .any(|w| name.len() > w.len() && name.contains(w))
                .then(|| Value::from_piece(&run[0], &name, ValueType::Text))
        })
    })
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

/// A tax stated without its rate, such as `内消費税等 ¥184`, where the total
/// shows which rate it must be. The base is left out, so nothing confirms the
/// total with itself.
fn tax_without_rate(document: &Document, total: Option<&Value>) -> Option<TaxLine> {
    let total = i128::from(total?.amount()?);
    document.rows().iter().find_map(|row| {
        let text = Normalized::new(&row.text()).text;
        if !["消費税", "内税", "税額"].iter().any(|w| text.contains(w))
            || ["対象", "小計", "合計"].iter().any(|w| text.contains(w))
        {
            return None;
        }
        let (piece, tax) = row
            .pieces
            .iter()
            .rev()
            .find_map(|p| Some((p, amounts_in(&p.text).pop()?.1)))?;
        let mut rates = [10_i128, 8].into_iter().filter(|rate| {
            let exact = total * rate;
            let low = exact / (100 + rate);
            (low..=low + 1).contains(&i128::from(tax)) && tax > 0
        });
        let (Some(rate), None) = (rates.next(), rates.next()) else {
            return None;
        };
        let mut value = Value::from_piece(piece, &piece.text, ValueType::Text);
        value.parsed = Parsed::Amount(tax);
        Some(TaxLine {
            rate: u8::try_from(rate).ok()?,
            amount: None,
            tax: Some(value),
            tax_in_yen: None,
            tax_included: Some(true),
        })
    })
}

/// The total of a receipt from the rows around the word for it, or from two
/// other places that agree: what was paid with, and what was handed over less
/// the change.
fn receipt_total(
    document: &Document,
    tendered: Option<&Value>,
    change: Option<&Value>,
) -> Option<Value> {
    let rows = document.rows();
    let squeezed: Vec<String> = rows
        .iter()
        .map(|r| Normalized::new(&r.text()).text)
        .collect();
    // The figure of a row, or of a neighbour that holds nothing but a figure.
    let figure = |at: usize| -> Option<(i64, &Piece)> {
        let of = |row: usize| {
            rows[row].pieces.iter().rev().find_map(|p| {
                let amount = amounts_in(&p.text).pop()?.1;
                Some((amount, p))
            })
        };
        let bare = |row: &usize| {
            rows[*row].pieces.iter().all(|p| {
                p.text
                    .chars()
                    .map(narrow)
                    .all(|c| c.is_ascii_digit() || " ,.¥\\円-()*".contains(c))
            })
        };
        of(at).or_else(|| {
            [at + 1, at.wrapping_sub(1)]
                .into_iter()
                .filter(|&n| n < rows.len() && rows[n].page == rows[at].page)
                .filter(bare)
                .find_map(of)
        })
    };
    let has = |text: &str, words: &[&str]| words.iter().any(|w| text.contains(w));
    let found = |words: &[&str], not: &[&str]| -> Vec<(i64, &Piece)> {
        (0..rows.len())
            .filter(|&i| has(&squeezed[i], words) && !has(&squeezed[i], not))
            .filter_map(figure)
            .filter(|&(amount, _)| amount > 0)
            .collect()
    };
    let named = found(
        &[
            "合計",
            "現計",
            "お買上計",
            "お会計",
            "ご利用金額",
            "領収金額",
        ],
        &[
            "小計",
            "税合計",
            "税額合計",
            "対象",
            "点",
            "値引",
            "割引",
            "消費税",
            "返品",
            "預",
        ],
    );
    let paid = found(
        &[
            "クレジット",
            "paypay",
            "電子マネー",
            "quicpay",
            "交通系",
            "qr決済",
            "支払",
        ],
        &["番号", "期限", "方法", "手数料"],
    );
    let handed = match (
        tendered.and_then(Value::amount),
        change.and_then(Value::amount),
    ) {
        (Some(t), Some(c)) if t > c => Some(t - c),
        _ => None,
    };
    // A figure is taken only when a second place states it too: a wrong total
    // is worse than none.
    let chosen = named
        .iter()
        .find(|(a, _)| paid.iter().any(|p| p.0 == *a) || handed == Some(*a))
        .or_else(|| paid.iter().find(|(a, _)| handed == Some(*a)))?;
    let mut value = Value::from_piece(chosen.1, &chosen.1.text, ValueType::Text);
    value.parsed = Parsed::Amount(chosen.0);
    Some(value)
}

/// The shop as printed at the head of a receipt: the first line that can be a
/// name, and the line of the branch under it.
fn shop_name(document: &Document) -> Option<Value> {
    const NOT_A_NAME: [&str; 33] = [
        "!",
        "来店",
        "ポイント",
        "invoice",
        "receipt",
        "estimate",
        "order",
        "領収",
        "領收",
        "レシート",
        "請求",
        "明細",
        "御中",
        "様",
        "ありがと",
        "いらっしゃい",
        "TEL",
        "電話",
        "登録番号",
        "事業者",
        "番号",
        "No.",
        "時刻",
        "営業",
        "お問",
        "お客",
        "当店",
        "アンケート",
        "クレジット",
        "売上",
        "http",
        "www",
        ".com",
    ];
    let name = |p: &Piece| {
        let text = Normalized::new(&p.text);
        let letters = text.text.chars().filter(|c| c.is_alphabetic()).count();
        let digits = text.text.chars().filter(char::is_ascii_digit).count();
        // An address names its ward and gives the number of the block.
        let address = digits >= 2 && text.text.contains(['都', '道', '府', '県', '市', '区']);
        letters >= 2
            && digits <= 4
            && !address
            && !NOT_A_NAME.iter().any(|w| text.contains(w))
            && parse_date(&p.text).is_none()
    };
    let head: Vec<&Piece> = document
        .rows()
        .iter()
        .take(8)
        .flat_map(|r| &r.pieces)
        .collect();
    let at = head.iter().take(5).position(|p| name(p))?;
    let first = head[at];
    let squeeze = |p: &Piece| Normalized::new(&p.text).text;
    // "○○店" is the branch; a name ending in 店 such as "○○書店" is the shop.
    let branch = head[at + 1..].iter().take(7).find(|p| {
        let text = squeeze(p);
        name(p) && text.ends_with('店') && text.chars().count() <= 20
    });
    // A logo leaves marks before the name.
    let clean = |p: &Piece| {
        p.text
            .trim()
            .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '(')
            .to_owned()
    };
    let text = match branch {
        Some(b) if squeeze(b).contains(&squeeze(first)) => clean(b),
        Some(b) if !squeeze(first).ends_with('店') => format!("{} {}", clean(first), clean(b)),
        _ => clean(first),
    };
    Some(Value::from_piece(first, &text, ValueType::Text))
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
            minor(amount.as_ref()?)?;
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

fn tax_summary(document: &Document, items: Option<&Table>, currency: Option<&str>) -> Summary {
    // Figures of money, and whether they are yen beside another currency.
    let figures = |text: &str| -> Vec<(usize, Parsed, bool)> {
        match currency {
            Some(code) => money_in(text, code)
                .into_iter()
                .map(|f| (f.at, f.parsed, f.yen))
                .collect(),
            None => amounts_in(text)
                .into_iter()
                .map(|(at, v)| (at, Parsed::Amount(v), false))
                .collect(),
        }
    };
    let item_rows: Vec<(u32, f64)> = items.map_or_else(Vec::new, |t| {
        t.rows
            .iter()
            .filter(|r| r.cells.get("amount").and_then(minor).is_some())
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
            let mut amounts = figures(&text).into_iter().filter(|f| !f.2);
            if let (true, Some((at, value, _)), None) = (
                Normalized::new(&text).contains("消費税"),
                amounts.next(),
                amounts.next(),
            ) {
                if let Some(piece) = ends.iter().position(|&e| at < e) {
                    let piece = &row.pieces[piece];
                    let mut read = Value::from_piece(piece, &piece.text, ValueType::Text);
                    read.parsed = value;
                    let lines = if back {
                        &mut out.returns
                    } else {
                        &mut out.sales
                    };
                    lines[index].tax.get_or_insert(read);
                }
            }
        }
        // "消費税額(円換算) ¥3,615" beside a single rate.
        if currency.is_some() && rates.is_empty() && Normalized::new(&text).contains("消費税") {
            if let [line] = out.sales.as_mut_slice() {
                if let Some((at, value, _)) = figures(&text).into_iter().find(|f| f.2) {
                    if let Some(piece) = ends.iter().position(|&e| at < e) {
                        let piece = &row.pieces[piece];
                        let mut read = Value::from_piece(piece, &piece.text, ValueType::Text);
                        read.parsed = value;
                        line.tax_in_yen.get_or_insert(read);
                    }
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
            let of_tax = ["消費税", "外税", "内税", "JCT"]
                .iter()
                .any(|w| lead.contains(w));
            let of_amount = lead.contains("対象") || tail.contains("対象");
            let mut names = if of_tax && !of_amount {
                Names::Tax
            } else {
                Names::Amount
            };
            let mut found: Vec<(Names, Value)> = Vec::new();
            let mut yen = None;
            for (at, value, is_yen) in figures(&text[after..until]) {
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
                read.parsed = value;
                if is_yen {
                    yen.get_or_insert(read);
                    continue;
                }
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
            let sign = |v: &Value| minor(v).map(i64::signum);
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
                        tax_in_yen: None,
                        tax_included: None,
                    });
                    lines.len() - 1
                });
            let line = &mut lines[index];
            line.tax_included = line.tax_included.or(included);
            if let Some(yen) = yen {
                line.tax_in_yen.get_or_insert(yen);
            }
            if line.tax.is_none() && found.iter().all(|f| f.0 == Names::Amount) {
                open = Some((back, index));
            }
            for (names, value) in found {
                let slot = match names {
                    Names::Amount => &mut line.amount,
                    Names::Tax => &mut line.tax,
                };
                let first = slot.get_or_insert_with(|| value.clone());
                if minor(first) != minor(&value) && !out.conflicts.contains(&rate) {
                    out.conflicts.push(rate);
                }
            }
        }
    }
    out.sales.sort_by_key(|l| std::cmp::Reverse(l.rate));
    out.returns.sort_by_key(|l| std::cmp::Reverse(l.rate));
    out
}

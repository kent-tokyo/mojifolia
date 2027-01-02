//! Writing a read invoice as a Peppol PINT invoice for Japan (JP PINT).
//!
//! Only what was read, or what the caller states, is written. When something
//! required is not there, or the figures do not add up, nothing is written.
//!
//! <https://docs.peppol.eu/poac/jp/pint-jp/>

use std::fmt::Write;

use mojifolia_forms::{Parsed, Value};
use serde::Deserialize;

use crate::{Invoice, Item, Kind};

/// What an invoice does not show, or what should replace what was read.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PintSettings {
    pub seller: PintParty,
    pub buyer: PintParty,
    pub number: Option<String>,
    /// `YYYY-MM-DD`, as the other dates.
    pub issue_date: Option<String>,
    /// The invoicing period. Without it the dates of the items, or the date of
    /// the transaction, are used.
    pub period_start: Option<String>,
    pub period_end: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PintParty {
    pub name: Option<String>,
    /// The electronic address on the network, as `scheme:identifier`.
    pub endpoint: Option<String>,
    /// ISO 3166 code, `JP` if not given.
    pub country: Option<String>,
}

struct Line {
    name: String,
    quantity: String,
    price: String,
    amount: i64,
    rate: u8,
}

fn amount(value: &Option<Value>) -> Option<i64> {
    value.as_ref().and_then(Value::amount)
}

fn text(value: &Option<Value>) -> Option<String> {
    match value.as_ref().map(|v| &v.parsed) {
        Some(Parsed::Text(t) | Parsed::Date(t)) => Some(t.clone()),
        _ => None,
    }
}

fn is_date(date: &str) -> bool {
    date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

/// `digits / 10^scale` of a quantity or price.
fn number(value: &Option<Value>) -> Option<(i64, u32)> {
    match value.as_ref()?.parsed {
        Parsed::Amount(n) => Some((n, 0)),
        Parsed::Decimal { digits, scale } => Some((digits, scale)),
        _ => None,
    }
}

fn decimal((digits, scale): (i64, u32)) -> String {
    let ten = 10_u64.pow(scale.min(18));
    let sign = if digits < 0 { "-" } else { "" };
    let n = digits.unsigned_abs();
    if scale == 0 {
        format!("{sign}{n}")
    } else {
        let width = scale.min(18) as usize;
        format!("{sign}{}.{:0width$}", n / ten, n % ten)
    }
}

/// A price is never negative, so a discount has a negative quantity.
fn line(item: &Item, rate: u8, number_of_line: usize) -> Result<Line, String> {
    let fail = |what: &str| format!("item_{number_of_line}_{what}");
    let name = text(&item.description).ok_or_else(|| fail("name"))?;
    let total = amount(&item.amount).ok_or_else(|| fail("amount"))?;
    let sign = if total < 0 { -1 } else { 1 };
    let size = total.checked_abs().ok_or_else(|| fail("amount"))?;
    let (quantity, price) = match (number(&item.quantity), number(&item.unit_price)) {
        (None, None) => ((1, 0), (size, 0)),
        (Some((q, s)), Some((p, t))) => {
            let ten = 10_i128.pow((s + t).min(36));
            let product = i128::from(q.unsigned_abs()) * i128::from(p.unsigned_abs());
            if product != i128::from(size) * ten {
                return Err(fail("does_not_multiply"));
            }
            ((q.saturating_abs(), s), (p.saturating_abs(), t))
        }
        (Some((q, 0)), None) if q != 0 && size % q == 0 => {
            ((q.saturating_abs(), 0), ((size / q).abs(), 0))
        }
        (None, Some((p, 0))) if p != 0 && size % p == 0 => {
            (((size / p).abs(), 0), (p.saturating_abs(), 0))
        }
        _ => return Err(fail("quantity")),
    };
    Ok(Line {
        name,
        quantity: decimal((quantity.0 * sign, quantity.1)),
        price: decimal(price),
        amount: total,
        rate,
    })
}

fn escape(text: &str) -> String {
    text.chars()
        // XML 1.0 has no place for most control characters.
        .filter(|&c| !c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            _ => c.to_string(),
        })
        .collect()
}

struct Party {
    name: String,
    scheme: String,
    id: String,
    country: String,
}

fn party(given: &PintParty, read: Option<String>, role: &str, missing: &mut Vec<String>) -> Party {
    let name = given.name.clone().or(read).unwrap_or_default();
    if name.trim().is_empty() {
        missing.push(format!("{role}_name"));
    }
    let (scheme, id) = given
        .endpoint
        .as_deref()
        .and_then(|e| e.split_once(':'))
        .filter(|(s, i)| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) && !i.is_empty())
        .unwrap_or_default();
    if id.is_empty() {
        missing.push(format!("{role}_endpoint"));
    }
    let country = given.country.clone().unwrap_or_else(|| "JP".into());
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
        missing.push(format!("{role}_country"));
    }
    Party {
        name,
        scheme: scheme.into(),
        id: id.into(),
        country,
    }
}

const TAX_SCHEME: &str = "<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme>";

fn write_party(xml: &mut String, element: &str, party: &Party, registration: Option<&str>) {
    let tax = registration.map_or_else(String::new, |number| {
        format!(
            "<cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID>{TAX_SCHEME}</cac:PartyTaxScheme>",
            escape(number)
        )
    });
    // Writing to a string does not fail.
    let _ = writeln!(
        xml,
        "<cac:{element}><cac:Party><cbc:EndpointID schemeID=\"{}\">{}</cbc:EndpointID>\
<cac:PostalAddress><cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country></cac:PostalAddress>\
{tax}<cac:PartyLegalEntity><cbc:RegistrationName>{}</cbc:RegistrationName></cac:PartyLegalEntity></cac:Party></cac:{element}>",
        party.scheme,
        escape(&party.id),
        party.country,
        escape(&party.name),
    );
}

/// The invoice as JP PINT XML. `Err` lists what is missing or does not add up.
///
/// This version writes invoices in yen whose item prices exclude the tax, at
/// the rates of 10% and 8%, without returns. The result has not been through
/// the validation rules of Peppol.
pub fn to_jp_pint(invoice: &Invoice, settings: &PintSettings) -> Result<String, Vec<String>> {
    let mut missing = Vec::new();
    if invoice.currency.is_some() {
        missing.push("currency_not_supported".to_owned());
    }
    if invoice.document_type == Kind::Return || !invoice.returns.is_empty() {
        missing.push("returns_not_supported".into());
    }

    let id = settings
        .number
        .clone()
        .or_else(|| text(&invoice.invoice_number))
        .unwrap_or_default();
    if id.trim().is_empty() {
        missing.push("number".into());
    }
    let issue_date = settings
        .issue_date
        .clone()
        .or_else(|| text(&invoice.issue_date))
        .or_else(|| text(&invoice.transaction_date))
        .unwrap_or_default();
    if !is_date(&issue_date) {
        missing.push("issue_date".into());
    }
    let item_dates: Option<Vec<String>> = invoice.items.iter().map(|i| text(&i.date)).collect();
    let item_dates = item_dates.unwrap_or_default();
    let sale = text(&invoice.transaction_date);
    let start = settings
        .period_start
        .clone()
        .or_else(|| item_dates.iter().min().cloned())
        .or_else(|| sale.clone())
        .unwrap_or_default();
    let end = settings
        .period_end
        .clone()
        .or_else(|| item_dates.iter().max().cloned())
        .or(sale)
        .unwrap_or_default();
    if !is_date(&start) || !is_date(&end) || start > end {
        missing.push("period".into());
    }

    let registration = text(&invoice.issuer.registration_number).unwrap_or_default();
    if registration.len() != 14 || !registration.starts_with('T') {
        missing.push("seller_registration_number".into());
    }
    let seller = party(
        &settings.seller,
        text(&invoice.issuer.company).or_else(|| text(&invoice.issuer.name)),
        "seller",
        &mut missing,
    );
    let buyer = party(
        &settings.buyer,
        text(&invoice.recipient),
        "buyer",
        &mut missing,
    );

    if invoice.items.is_empty() {
        missing.push("items".into());
    }
    let mut lines = Vec::new();
    for (i, item) in invoice.items.iter().enumerate() {
        let rate = item.rate.unwrap_or(if item.reduced { 8 } else { 10 });
        match line(item, rate, i + 1) {
            Ok(line) => lines.push(line),
            Err(what) => missing.push(what),
        }
    }

    // The tax of each rate is what the invoice states, and it has to agree
    // with the items and the total.
    let mut taxes = Vec::new();
    let mut net: i128 = 0;
    let mut tax_total: i128 = 0;
    for stated in &invoice.tax_summary {
        let sum: i128 = lines
            .iter()
            .filter(|l| l.rate == stated.rate)
            .map(|l| i128::from(l.amount))
            .sum();
        if stated.rate != 10 && stated.rate != 8 {
            missing.push(format!("rate_{}_not_supported", stated.rate));
        }
        if stated.tax_included == Some(true) {
            missing.push("prices_include_tax".into());
        }
        if amount(&stated.amount).is_some_and(|a| i128::from(a) != sum) {
            missing.push(format!("items_sum_{}", stated.rate));
        }
        let Some(tax) = amount(&stated.tax).map(i128::from) else {
            missing.push(format!("tax_{}", stated.rate));
            continue;
        };
        let exact = sum * i128::from(stated.rate);
        if tax < exact.div_euclid(100) || tax > (exact + 99).div_euclid(100) {
            missing.push(format!("tax_{}_does_not_match", stated.rate));
        }
        net += sum;
        tax_total += tax;
        taxes.push((stated.rate, sum, tax));
    }
    if lines
        .iter()
        .any(|l| !invoice.tax_summary.iter().any(|t| t.rate == l.rate))
    {
        missing.push("tax_of_an_item_rate".into());
    }
    let gross = net + tax_total;
    if amount(&invoice.total).map(i128::from) != Some(gross) {
        missing.push("total_does_not_match".into());
    }

    if !missing.is_empty() {
        missing.dedup();
        return Err(missing);
    }

    let yen = "currencyID=\"JPY\"";
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" \
xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" \
xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n\
<cbc:CustomizationID>urn:peppol:pint:billing-1@jp-1</cbc:CustomizationID>\n\
<cbc:ProfileID>urn:peppol:bis:billing</cbc:ProfileID>\n",
    );
    let _ = writeln!(xml, "<cbc:ID>{}</cbc:ID>", escape(&id));
    let _ = writeln!(xml, "<cbc:IssueDate>{issue_date}</cbc:IssueDate>");
    if let Some(due) = text(&invoice.due_date).filter(|d| is_date(d)) {
        let _ = writeln!(xml, "<cbc:DueDate>{due}</cbc:DueDate>");
    }
    let _ = writeln!(
        xml,
        "<cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>\n\
<cbc:DocumentCurrencyCode>JPY</cbc:DocumentCurrencyCode>\n\
<cac:InvoicePeriod><cbc:StartDate>{start}</cbc:StartDate><cbc:EndDate>{end}</cbc:EndDate></cac:InvoicePeriod>"
    );
    write_party(
        &mut xml,
        "AccountingSupplierParty",
        &seller,
        Some(&registration),
    );
    write_party(&mut xml, "AccountingCustomerParty", &buyer, None);
    let category = |element: &str, rate: u8| {
        format!("<cac:{element}><cbc:ID>S</cbc:ID><cbc:Percent>{rate}</cbc:Percent>{TAX_SCHEME}</cac:{element}>")
    };
    let _ = writeln!(
        xml,
        "<cac:TaxTotal><cbc:TaxAmount {yen}>{tax_total}</cbc:TaxAmount>"
    );
    for (rate, sum, tax) in taxes {
        let _ = writeln!(
            xml,
            "<cac:TaxSubtotal><cbc:TaxableAmount {yen}>{sum}</cbc:TaxableAmount>\
<cbc:TaxAmount {yen}>{tax}</cbc:TaxAmount>{}</cac:TaxSubtotal>",
            category("TaxCategory", rate)
        );
    }
    let _ = writeln!(
        xml,
        "</cac:TaxTotal>\n<cac:LegalMonetaryTotal>\
<cbc:LineExtensionAmount {yen}>{net}</cbc:LineExtensionAmount>\
<cbc:TaxExclusiveAmount {yen}>{net}</cbc:TaxExclusiveAmount>\
<cbc:TaxInclusiveAmount {yen}>{gross}</cbc:TaxInclusiveAmount>\
<cbc:PayableAmount {yen}>{gross}</cbc:PayableAmount></cac:LegalMonetaryTotal>"
    );
    for (i, l) in lines.iter().enumerate() {
        let _ = writeln!(
            xml,
            "<cac:InvoiceLine><cbc:ID>{}</cbc:ID>\
<cbc:InvoicedQuantity unitCode=\"C62\">{}</cbc:InvoicedQuantity>\
<cbc:LineExtensionAmount {yen}>{}</cbc:LineExtensionAmount>\
<cac:Item><cbc:Name>{}</cbc:Name>{}</cac:Item>\
<cac:Price><cbc:PriceAmount {yen}>{}</cbc:PriceAmount></cac:Price></cac:InvoiceLine>",
            i + 1,
            l.quantity,
            l.amount,
            escape(&l.name),
            category("ClassifiedTaxCategory", l.rate),
            l.price,
        );
    }
    xml.push_str("</Invoice>\n");
    Ok(xml)
}

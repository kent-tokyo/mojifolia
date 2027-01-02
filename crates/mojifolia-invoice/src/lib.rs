//! Read a Japanese qualified invoice (適格請求書) or simplified one
//! (適格簡易請求書) from positioned text, and check what arithmetic and the
//! required entries can show. It does not decide whether an invoice qualifies
//! for tax purposes, and it does not look up registration numbers.

mod account;
mod currency;
mod number;
mod pint;
mod rates;
mod read;
mod registry;
mod verify;

use mojifolia_forms::{Check, Value};
use serde::Serialize;

pub use account::{check_account, Account, AccountStatus, KnownAccount};
pub use number::{corporate_check_digit_ok, find_registration_number};
pub use pint::{to_jp_pint, PintParty, PintSettings};
pub use rates::rate_applies;
pub use read::read;
pub use registry::{lookup_url, registration_on};

/// The template of the fields and the item table.
pub const TEMPLATE: &str = include_str!("invoice.toml");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[serde(rename = "jp_qualified_invoice")]
    Qualified,
    /// No recipient is named, as on most receipts.
    #[serde(rename = "jp_simplified_invoice")]
    Simplified,
    /// A document titled as a return invoice (適格返還請求書).
    #[serde(rename = "jp_return_invoice")]
    Return,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Issuer {
    /// On a receipt, the shop and branch at its head.
    pub name: Option<Value>,
    /// The line naming a company, if there is one.
    pub company: Option<Value>,
    /// `T` and 13 digits, with `raw` as written.
    pub registration_number: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub date: Option<Value>,
    pub description: Option<Value>,
    pub quantity: Option<Value>,
    pub unit_price: Option<Value>,
    pub amount: Option<Value>,
    /// Percent, from a rate column or the mark of the reduced rate.
    pub rate: Option<u8>,
    /// Marked with ※ or * as taxed at the reduced rate.
    pub reduced: bool,
}

/// What is stated for one rate.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TaxLine {
    /// Percent.
    pub rate: u8,
    /// Total of the sales at this rate.
    pub amount: Option<Value>,
    pub tax: Option<Value>,
    /// The tax converted to yen, on an invoice in another currency.
    pub tax_in_yen: Option<Value>,
    /// Whether `amount` includes the tax, if the invoice says so or the
    /// arithmetic shows it.
    pub tax_included: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    /// Not looked up at the National Tax Agency.
    NotChecked,
    /// Registered on the day asked for.
    Registered,
    /// Listed, but not registered on that day.
    NotRegistered,
    /// Not in the response.
    NotFound,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Validation {
    /// Failed if any rule failed, passed if at least one sum was checked and
    /// none failed.
    pub arithmetic: mojifolia_forms::Status,
    pub registration: Registration,
    /// Entries required of a qualified invoice that were not found.
    pub missing_qualified: Vec<String>,
    /// The same for a simplified invoice.
    pub missing_simplified: Vec<String>,
    pub checks: Vec<Check>,
    /// What a person should compare with the original, such as
    /// `total_not_confirmed`, `tax_10_not_checked` or
    /// `conflicting_amounts_10`. Empty does not mean that every character was
    /// read right.
    pub review: Vec<String>,
    /// Things to look at that are not failures.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Invoice {
    pub document_type: Kind,
    /// ISO 4217 code of the amounts when they are not in yen. They are then
    /// `money` values with decimals.
    pub currency: Option<String>,
    pub invoice_number: Option<Value>,
    pub issue_date: Option<Value>,
    pub transaction_date: Option<Value>,
    pub due_date: Option<Value>,
    pub issuer: Issuer,
    pub recipient: Option<Value>,
    pub items: Vec<Item>,
    pub tax_summary: Vec<TaxLine>,
    /// Returns and discounts stated per rate beside the sales, with negative
    /// figures. The total is `tax_summary` plus these.
    pub returns: Vec<TaxLine>,
    pub total: Option<Value>,
    /// The sum before tax or discounts, as stated.
    pub subtotal: Option<Value>,
    /// Money handed over, and the change, on a receipt paid in cash.
    pub tendered: Option<Value>,
    pub change: Option<Value>,
    /// The stated number of items.
    pub item_count: Option<Value>,
    /// `cash`, `credit_card`, `debit_card`, `electronic_money`, `code` or
    /// `voucher`, with the line that says so as `raw`.
    pub payment_method: Option<Value>,
    /// `HH:MM`.
    pub transaction_time: Option<Value>,
    pub phone: Option<Value>,
    /// Lines naming the account to pay into, as written.
    pub bank_account: Vec<String>,
    /// The parts of those lines.
    pub accounts: Vec<Account>,
    pub validation: Validation,
}

impl Invoice {
    pub fn to_json(&self) -> String {
        // Every field is a string, a number or a list of them.
        serde_json::to_string(self).unwrap_or_default()
    }
}

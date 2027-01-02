//! The account an invoice asks to be paid into, and how it compares with the
//! accounts already on file for that issuer. A difference is a reason to ask
//! the issuer through a channel known before; it does not show fraud, and a
//! match does not show that the invoice is genuine.

use mojifolia_forms::narrow;
use serde::{Deserialize, Serialize};

use crate::{find_registration_number, Invoice};

/// Parts that were recognized in the account lines.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Account {
    pub bank: Option<String>,
    pub branch: Option<String>,
    /// `ordinary` (普通) or `current` (当座).
    pub kind: Option<String>,
    /// ASCII digits.
    pub number: Option<String>,
    /// 口座名義 as written.
    pub holder: Option<String>,
}

/// An account the user has on file.
#[derive(Clone, Debug, Deserialize)]
pub struct KnownAccount {
    /// Registration number (`T...`) or name of the issuer.
    pub issuer: String,
    pub number: String,
    pub bank: Option<String>,
    pub branch: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// Every account on the invoice is on file for the issuer.
    Matched,
    /// The issuer is on file with other accounts.
    Changed,
    /// Nothing is on file for the issuer.
    UnknownIssuer,
    /// No account number was read.
    NotFound,
}

const BANKS: [&str; 5] = ["銀行", "信用金庫", "信用組合", "農業協同組合", "農協"];

fn after_label(word: &str) -> &str {
    word.rsplit([':', '：', '】']).next().unwrap_or(word)
}

/// The accounts in lines such as `見本銀行 本店営業部 普通 1234567 カ)ミホン`.
pub(crate) fn accounts(lines: &[String]) -> Vec<Account> {
    let mut out: Vec<Account> = Vec::new();
    for line in lines {
        let line: String = line.chars().map(narrow).collect();
        let mut account = Account::default();
        let mut holder = Vec::new();
        for word in line.split_whitespace() {
            let word = after_label(word);
            // "見本銀行(0999)本店" has its code and branch attached.
            for part in word.split_inclusive(')') {
                let name = part.split('(').next().unwrap_or(part).trim();
                if account.bank.is_none() && BANKS.iter().any(|b| name.ends_with(b)) {
                    account.bank = Some(name.to_owned());
                } else if account.branch.is_none()
                    && ["支店", "営業部", "出張所", "本店"]
                        .iter()
                        .any(|b| name.ends_with(b))
                {
                    account.branch = Some(name.to_owned());
                }
            }
            if word.contains("普通") {
                account.kind = Some("ordinary".into());
            } else if word.contains("当座") {
                account.kind = Some("current".into());
            }
            let digits: String = word.chars().filter(char::is_ascii_digit).collect();
            let plain = word
                .chars()
                .all(|c| c.is_ascii_digit() || "-普通当座預金口番号No.".contains(c));
            if account.number.is_none() && plain && (6..=8).contains(&digits.len()) {
                account.number = Some(digits);
            } else if account.number.is_some() && !word.contains("名義") {
                holder.push(word.to_owned());
            }
        }
        if let Some((_, name)) = line.split_once("名義") {
            let name = name.trim_start_matches([':', ' ', '人']).trim();
            holder = vec![name.to_owned()];
        }
        account.holder = (!holder.is_empty()).then(|| holder.join(" "));
        match out.last_mut() {
            // The name may stand on the line below the number.
            Some(last) if account.number.is_none() && account.bank.is_none() => {
                last.holder = last.holder.take().or(account.holder);
            }
            _ if account != Account::default() => out.push(account),
            _ => {}
        }
    }
    out
}

fn squeeze(text: &str) -> String {
    text.chars()
        .map(narrow)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// Compare the accounts of an invoice with those on file.
pub fn check_account(invoice: &Invoice, known: &[KnownAccount]) -> AccountStatus {
    let found: Vec<&Account> = invoice
        .accounts
        .iter()
        .filter(|a| a.number.is_some())
        .collect();
    if found.is_empty() {
        return AccountStatus::NotFound;
    }
    let text = |value: &Option<mojifolia_forms::Value>| match value.as_ref().map(|v| &v.parsed) {
        Some(mojifolia_forms::Parsed::Text(t)) => Some(squeeze(t)),
        _ => None,
    };
    let number = text(&invoice.issuer.registration_number);
    let names = [&invoice.issuer.name, &invoice.issuer.company].map(text);
    let on_file: Vec<&KnownAccount> = known
        .iter()
        .filter(|k| match find_registration_number(&k.issuer) {
            Some(t) => number.as_ref() == Some(&t),
            None => names.contains(&Some(squeeze(&k.issuer))),
        })
        .collect();
    if on_file.is_empty() {
        return AccountStatus::UnknownIssuer;
    }
    // A part that either side does not state cannot differ.
    let agrees = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => squeeze(a) == squeeze(b),
        _ => true,
    };
    let listed = |a: &&Account| {
        on_file.iter().any(|k| {
            a.number.as_deref() == Some(squeeze(&k.number).as_str())
                && agrees(&a.bank, &k.bank)
                && agrees(&a.branch, &k.branch)
        })
    };
    if found.iter().all(listed) {
        AccountStatus::Matched
    } else {
        AccountStatus::Changed
    }
}

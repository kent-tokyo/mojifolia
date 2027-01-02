//! Looking up a registration number in the Web-API of the National Tax
//! Agency. This crate sends nothing: it builds the address, which needs an
//! application ID of your own, and reads the response you fetched.
//!
//! <https://www.invoice-kohyo.nta.go.jp/web-api/web-api-download.files/k-web-api-kinou.pdf>

use serde::Deserialize;

use crate::Registration;

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    announcement: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Record {
    registrated_number: String,
    registration_date: String,
    disposal_date: String,
    expire_date: String,
}

/// `T` and 13 digits.
fn is_number(number: &str) -> bool {
    number
        .strip_prefix('T')
        .is_some_and(|d| d.len() == 13 && d.bytes().all(|b| b.is_ascii_digit()))
}

/// The address that asks for `number` as of `day` (`YYYY-MM-DD`), in JSON.
/// `None` if an argument does not have its form. The address carries the
/// application ID: do not log it.
pub fn lookup_url(application_id: &str, number: &str, day: &str) -> Option<String> {
    let id_ok =
        !application_id.is_empty() && application_id.bytes().all(|b| b.is_ascii_alphanumeric());
    let day_ok = day.len() == 10 && day.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    (id_ok && day_ok && is_number(number)).then(|| {
        format!(
            "https://web-api.invoice-kohyo.nta.go.jp/1/valid?id={application_id}&number={number}&day={day}&type=21"
        )
    })
}

/// What a response says about `number` on `day`. `None` if it is not a
/// response of the API.
pub fn registration_on(response: &str, number: &str, day: &str) -> Option<Registration> {
    let response: serde_json::Value = serde_json::from_str(response).ok()?;
    response.get("count")?;
    let response: Response = serde_json::from_value(response).ok()?;
    let Some(record) = response
        .announcement
        .iter()
        .find(|r| r.registrated_number == number)
    else {
        return Some(Registration::NotFound);
    };
    let ended = |date: &str| !date.is_empty() && date <= day;
    let registered = !record.registration_date.is_empty()
        && record.registration_date.as_str() <= day
        && !ended(&record.disposal_date)
        && !ended(&record.expire_date);
    Some(if registered {
        Registration::Registered
    } else {
        Registration::NotRegistered
    })
}

#[cfg(test)]
mod tests {
    use super::{lookup_url, registration_on};
    use crate::Registration;

    #[test]
    fn a_response_for_a_day() {
        let response = r#"{"lastUpdateDate":"2027-01-01","count":"1","divideNumber":"1",
            "divideSize":"1","announcement":[{"registratedNumber":"T7000012050002",
            "registrationDate":"2023-10-01","disposalDate":"","expireDate":"2027-04-01"}]}"#;
        let on = |day| registration_on(response, "T7000012050002", day);
        assert_eq!(on("2027-03-31"), Some(Registration::Registered));
        assert_eq!(on("2027-04-01"), Some(Registration::NotRegistered));
        assert_eq!(on("2023-09-30"), Some(Registration::NotRegistered));
        assert_eq!(
            registration_on(response, "T1234567890123", "2027-01-01"),
            Some(Registration::NotFound)
        );
        assert_eq!(registration_on("{}", "T7000012050002", "2027-01-01"), None);
        assert!(lookup_url("abc123", "T7000012050002", "2027-01-01").is_some());
        assert_eq!(lookup_url("a&b", "T7000012050002", "2027-01-01"), None);
        assert_eq!(lookup_url("abc", "T1&x=1", "2027-01-01"), None);
    }
}

//! The `lookup` command: asks the Web-API of the National Tax Agency about one
//! registration number. Nothing else of mojifolia uses the network this way,
//! and this command does only when it is run with an application ID. Like
//! `fetch-models`, it runs the `curl` of the system.

use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use mojifolia_invoice::{lookup_url, registration_on};

pub(crate) const USAGE: &str = "usage: mojifolia lookup <T + 13 digits> [--day YYYY-MM-DD]\n\
Sends the number and your application ID to the National Tax Agency.\n\
The ID is read from the environment variable MOJIFOLIA_NTA_ID.";

/// The terms of the API require a service that uses it to show this sentence.
const NOTICE: &str = "このサービスは、適格請求書発行事業者公表システムWeb-API機能を利用して取得した情報をもとに作成しているが、サービスの内容は国税庁によって保証されたものではない";

const ID: &str = "MOJIFOLIA_NTA_ID";

pub(crate) fn run(args: &[String]) -> ExitCode {
    let (number, day) = match args {
        [number] => (number, today()),
        [number, flag, day] if flag == "--day" => (number, day.clone()),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let id = std::env::var(ID).unwrap_or_default();
    if id.is_empty() {
        eprintln!("error: {ID} is not set, so nothing was sent\n{USAGE}");
        return ExitCode::from(2);
    }
    let Some(url) = lookup_url(&id, number, &day) else {
        eprintln!("error: the number, day or application ID is not in its form\n{USAGE}");
        return ExitCode::from(2);
    };
    let response = match request(&url) {
        Ok(response) => response,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(3);
        }
    };
    let Some(registration) = registration_on(&response, number, &day) else {
        eprintln!("error: the response is not one of the API");
        return ExitCode::from(3);
    };
    let output = serde_json::json!({
        "number": number,
        "day": day,
        "registration": registration,
    });
    eprintln!("{NOTICE}");
    match writeln!(std::io::stdout(), "{output}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(3),
    }
}

/// The address holds the application ID, so it goes to `curl` on standard
/// input: other users can read the arguments of a process.
fn request(url: &str) -> Result<String, String> {
    let curl = |e: std::io::Error| format!("{}: {e}", Path::new("curl").display());
    let mut child = Command::new("curl")
        .args(["--disable", "--silent", "--fail", "--proto", "=https"])
        .args(["--max-time", "30", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(curl)?;
    // `lookup_url` admits no quote, backslash or line break.
    if let Some(mut stdin) = child.stdin.take() {
        writeln!(stdin, "url = \"{url}\"").map_err(curl)?;
    }
    let output = child.wait_with_output().map_err(curl)?;
    if !output.status.success() {
        return Err(format!("the request failed (curl: {})", output.status));
    }
    String::from_utf8(output.stdout).map_err(|_| "the response is not UTF-8".into())
}

/// The day in Japan.
fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date((seconds + 9 * 3600) / 86_400)
}

/// The date that is `days` after 1970-01-01.
fn date(days: u64) -> String {
    // Years are counted from March, so that a leap day comes last.
    let days = days + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn days_become_dates() {
        for (days, expected) in [
            (0, "1970-01-01"),
            (19_782, "2024-02-29"),
            (20_833, "2027-01-15"),
        ] {
            assert_eq!(date(days), expected);
        }
    }
}

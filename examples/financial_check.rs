//! Check the statements of `recognize --format json` output. For measurements:
//! one line per statement with the number of rules that pass, fail or are
//! unknown. Join the pages of one statement with `+`. `--json` prints the rows
//! and the checks instead.

use mojifolia::financial::{check, check_trial_balance, read_statement, Status};
use mojifolia::forms::Document;
use mojifolia::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut json = false;
    for arg in std::env::args().skip(1) {
        if arg == "--json" {
            json = true;
            continue;
        }
        let mut pieces = Vec::new();
        for (number, path) in (1..).zip(arg.split('+')) {
            let mut page = Page::from_json(&std::fs::read_to_string(path)?)?;
            page.page_number = number;
            pieces.extend(page.form_document().pieces().cloned());
        }
        let statement = read_statement(&Document::from_pieces(pieces));
        let mut checks = check(&statement.items, statement.unit);
        let headings: Vec<_> = statement
            .columns
            .iter()
            .map(|c| c.heading.as_deref())
            .collect();
        checks.extend(check_trial_balance(&statement.items, &headings));
        if json {
            let out = serde_json::json!({"statement": statement, "checks": checks});
            println!("{out}");
            continue;
        }
        let count = |s| checks.iter().filter(|c| c.status == s).count();
        println!(
            "{arg} pass {} fail {} unknown {} columns {:?} {:?} {:?}",
            count(Status::Passed),
            count(Status::Failed),
            count(Status::Unknown),
            statement.kind,
            statement.consolidated,
            headings
        );
    }
    Ok(())
}

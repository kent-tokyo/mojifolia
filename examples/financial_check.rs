//! Check the statements of `recognize --format json` output. For measurements:
//! one line per page with the number of rules that pass, fail or are unknown.

use mojifolia::financial::{check, check_trial_balance, read_statement, Status};
use mojifolia::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let page = Page::from_json(&std::fs::read_to_string(&path)?)?;
        let statement = read_statement(&page.form_document());
        let mut checks = check(&statement.items, statement.unit);
        let headings: Vec<_> = statement
            .columns
            .iter()
            .map(|c| c.heading.as_deref())
            .collect();
        checks.extend(check_trial_balance(&statement.items, &headings));
        let count = |s| checks.iter().filter(|c| c.status == s).count();
        println!(
            "{path} pass {} fail {} unknown {} columns {:?} {:?} {:?}",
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

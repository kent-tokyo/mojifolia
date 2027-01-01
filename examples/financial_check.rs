//! Check the statements of `recognize --format json` output. For measurements:
//! one line per page with the number of rules that pass, fail or are unknown.

use mojifolia::financial::{check, read_statement, Status};
use mojifolia::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let page = Page::from_json(&std::fs::read_to_string(&path)?)?;
        let statement = read_statement(&page.form_document());
        let checks = check(&statement.items, statement.unit);
        let count = |s| checks.iter().filter(|c| c.status == s).count();
        println!(
            "{path} pass {} fail {} unknown {}",
            count(Status::Passed),
            count(Status::Failed),
            count(Status::Unknown)
        );
    }
    Ok(())
}

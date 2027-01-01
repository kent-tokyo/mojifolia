//! Check the statements of `recognize --format json` output. For measurements:
//! one line per page with the number of rules that pass, fail or are unknown.

use mojifolia::financial::{check, parse_unit, Item, Status};
use mojifolia::Page;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let page = Page::from_json(&std::fs::read_to_string(&path)?)?;
        let mut lines: Vec<_> = page
            .lines
            .iter()
            .map(|l| {
                let (left, top, _, bottom) = l.quad.bounds();
                ((top + bottom) / 2.0, bottom - top, left, l.text.as_str())
            })
            .collect();
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut rows: Vec<Vec<(f64, f64, f64, &str)>> = Vec::new();
        for line in &lines {
            match rows.last_mut() {
                Some(row) if line.0 - row[row.len() - 1].0 < line.1 / 2.0 => row.push(*line),
                _ => rows.push(vec![*line]),
            }
        }
        let unit = lines.iter().find_map(|l| parse_unit(l.3));
        let items: Vec<Item> = rows
            .iter_mut()
            .filter(|row| row.len() > 1)
            .map(|row| {
                row.sort_by(|a, b| a.2.total_cmp(&b.2));
                let amounts: Vec<&str> = row[1..].iter().map(|l| l.3).collect();
                Item::new(row[0].3, &amounts)
            })
            .collect();
        let checks = check(&items, unit);
        let count = |s| checks.iter().filter(|c| c.status == s).count();
        println!(
            "{path} pass {} fail {} unknown {}",
            count(Status::Pass),
            count(Status::Fail),
            count(Status::Unknown)
        );
    }
    Ok(())
}

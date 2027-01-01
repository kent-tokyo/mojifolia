//! Split a document with numbered headings, such as a safety data sheet.

use serde::{Deserialize, Serialize};

use crate::narrow;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub number: u8,
    /// A heading of this section contains one of these, in lower case and
    /// without spaces.
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionRules {
    /// A longer line is a sentence, not a heading.
    pub max_heading_chars: usize,
    /// Words before the number, such as "section" or "第".
    #[serde(default)]
    pub prefixes: Vec<String>,
    /// Words after the number, such as "部分" or "章".
    #[serde(default)]
    pub suffixes: Vec<String>,
    pub items: Vec<Section>,
}

fn number_at(s: &str) -> Option<(u8, &str)> {
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        return Some((s[..digits].parse().ok()?, &s[digits..]));
    }
    let value = |c| {
        "一二三四五六七八九"
            .chars()
            .position(|k| k == c)
            .map(|i| i as u8 + 1)
    };
    let mut chars = s.chars();
    let first = chars.next()?;
    let rest = chars.as_str();
    if first == '十' {
        let next = rest.chars().next();
        return Some(match next.and_then(value) {
            Some(v) => (10 + v, &rest[next.map_or(0, char::len_utf8)..]),
            None => (10, rest),
        });
    }
    value(first).map(|v| (v, rest))
}

impl SectionRules {
    /// The section number if `line` is a section heading.
    pub fn heading(&self, line: &str) -> Option<u8> {
        if line.chars().count() > self.max_heading_chars {
            return None;
        }
        let text: String = line.chars().map(narrow).collect::<String>().to_lowercase();
        let mut s = text.trim_start_matches(|c: char| " 【[(■□◆◇●○▶#*".contains(c));
        for prefix in &self.prefixes {
            if let Some(rest) = s.strip_prefix(prefix.as_str()) {
                s = rest.trim_start();
                break;
            }
        }
        let (number, mut rest) = number_at(s)?;
        let item = self.items.iter().find(|i| i.number == number)?;
        for suffix in &self.suffixes {
            if let Some(r) = rest.strip_prefix(suffix.as_str()) {
                rest = r;
                break;
            }
        }
        let rest = rest.trim_start_matches(|c: char| " .、,:)】]-・".contains(c));
        // "1.2 ..." is a subsection.
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let packed: String = rest.chars().filter(|c| !c.is_whitespace()).collect();
        item.keywords
            .iter()
            .any(|k| packed.contains(k.as_str()))
            .then_some(number)
    }
}

/// One section as found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SectionText {
    pub number: u8,
    /// The heading line as written.
    pub heading: String,
    pub first_page: u32,
    pub last_page: u32,
    /// The lines after the heading.
    pub text: String,
}

fn push_line(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(line);
}

/// Split `(page number, text)` pairs given in page order into the text before
/// the first section and the sections. A heading counts only if its number is
/// above the previous one, so a repeated page header or a reference to another
/// section does not split the text. `each` is called for every line with its
/// page and section.
pub fn split_sections<'a>(
    rules: &SectionRules,
    pages: impl IntoIterator<Item = (u32, &'a str)>,
    mut each: impl FnMut(&str, u32, Option<u8>),
) -> (String, Vec<SectionText>) {
    let mut preamble = String::new();
    let mut sections: Vec<SectionText> = Vec::new();
    for (page, text) in pages {
        for line in text.lines() {
            let current = sections.last().map_or(0, |s| s.number);
            if let Some(number) = rules.heading(line).filter(|&n| n > current) {
                sections.push(SectionText {
                    number,
                    heading: line.trim().to_owned(),
                    first_page: page,
                    last_page: page,
                    text: String::new(),
                });
            } else if let Some(section) = sections.last_mut() {
                section.last_page = page;
                push_line(&mut section.text, line);
            } else {
                push_line(&mut preamble, line);
            }
            each(line, page, sections.last().map(|s| s.number));
        }
    }
    (preamble, sections)
}

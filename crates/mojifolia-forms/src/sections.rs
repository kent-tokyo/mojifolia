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
    /// Whole titles, written the same way, that are a heading of this section
    /// even without a number, when the section before it was the last one.
    #[serde(default)]
    pub titles: Vec<String>,
    /// Other numbers that some documents give this section.
    #[serde(default)]
    pub also_numbered: Vec<u8>,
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

/// A line that may be a heading.
struct Heading {
    /// The number on the line, or `None` if it has a title only.
    written: Option<u8>,
    section: u8,
}

impl SectionRules {
    /// The section number if `line` is a numbered section heading.
    pub fn heading(&self, line: &str) -> Option<u8> {
        self.find(line)
            .filter(|h| h.written.is_some())
            .map(|h| h.section)
    }

    fn find(&self, line: &str) -> Option<Heading> {
        if line.chars().count() > self.max_heading_chars {
            return None;
        }
        let text: String = line.chars().map(narrow).collect::<String>().to_lowercase();
        let bare = text.trim_start_matches(|c: char| " `【[(■□◆◇●○▶#*".contains(c));
        let mut marked = bare.len() < text.trim_start().len();
        let mut s = bare;
        for prefix in &self.prefixes {
            if let Some(rest) = s.strip_prefix(prefix.as_str()) {
                s = rest.trim_start_matches([' ', ':']);
                marked = true;
                break;
            }
        }
        let Some((mut number, mut rest)) = number_at(s) else {
            return self.unnumbered(s, marked);
        };
        // Spaced digits: "1 2 Title" is 12.
        if let (1, Some((next, after))) = (number, rest.strip_prefix(' ').and_then(number_at)) {
            if next < 10 && !after.starts_with(['.', '-']) {
                (number, rest) = (10 + next, after);
            }
        }
        for suffix in &self.suffixes {
            if let Some(r) = rest.strip_prefix(suffix.as_str()) {
                rest = r;
                break;
            }
        }
        let rest = rest.trim_start_matches(|c: char| " .、,:︓)】]-・".contains(c));
        // "1.2 ..." is a subsection.
        if rest.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let packed = packed(rest);
        let named = |i: &&Section| i.keywords.iter().any(|k| packed.contains(k.as_str()));
        let usual = self.items.iter().filter(|i| i.number == number);
        let other = self
            .items
            .iter()
            .filter(|i| i.also_numbered.contains(&number));
        usual.chain(other).find(named).map(|i| Heading {
            written: Some(number),
            section: i.number,
        })
    }

    /// A heading without a number: a known title, or a keyword after a mark
    /// such as "◆" on a line that is hardly longer.
    fn unnumbered(&self, line: &str, marked: bool) -> Option<Heading> {
        let packed = packed(line);
        let short = marked && packed.chars().count() <= MARKED_CHARS;
        let item = self.items.iter().find(|i| {
            i.titles.contains(&packed)
                || (short && i.keywords.iter().any(|k| packed.contains(k.as_str())))
        })?;
        Some(Heading {
            written: None,
            section: item.number,
        })
    }
}

/// Longest marked title without a number.
const MARKED_CHARS: usize = 16;

fn packed(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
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

/// The lines that start a section, as `(line, section)` in the order of the
/// text.
fn starts(lines: &[(u32, &str)], rules: &SectionRules) -> Vec<(usize, u8)> {
    let (mut numbered, mut titled) = (Vec::new(), Vec::new());
    for (at, (_, line)) in lines.iter().enumerate() {
        match rules.find(line) {
            Some(Heading {
                written: Some(written),
                section,
            }) => numbered.push((at, written, section)),
            Some(h) => titled.push((at, h.section)),
            None => {}
        }
    }
    // The longest run of rising numbers, so that a few numbered lines before
    // the sections, as in a summary, do not hide them. `longest[n]` is the
    // length of the run that starts with the number `n` further on.
    let mut longest = [0_usize; 257];
    let mut lengths = vec![0; numbered.len()];
    for (i, &(_, written, _)) in numbered.iter().enumerate().rev() {
        let next = longest[usize::from(written) + 1..].iter().max();
        lengths[i] = 1 + next.copied().unwrap_or(0);
        let here = &mut longest[usize::from(written)];
        *here = lengths[i].max(*here);
    }
    let mut left = lengths.iter().copied().max().unwrap_or(0);
    let mut last = None;
    let mut out: Vec<(usize, u8)> = Vec::new();
    for (&(at, written, section), &length) in numbered.iter().zip(&lengths) {
        if length == left && last.is_none_or(|l| written > l) {
            left -= 1;
            last = Some(written);
            // One section may be numbered like another, but not twice.
            if out.iter().all(|&(_, s)| s != section) {
                out.push((at, section));
            }
        }
    }
    // A title without a number counts only right after the section before it.
    for (at, section) in titled {
        let next = out.partition_point(|&(line, _)| line < at);
        let before = next.checked_sub(1).map(|i| out[i].1);
        let follows = match before {
            Some(before) => section == before.saturating_add(1),
            None => section <= 2,
        };
        if follows && out.iter().all(|&(_, s)| s != section) {
            out.insert(next, (at, section));
        }
    }
    out
}

/// Split `(page number, text)` pairs given in page order into the text before
/// the first section and the sections. Headings are the longest run of lines
/// with rising numbers, so a repeated page header or a reference to another
/// section does not split the text. `each` is called for every line with its
/// page and section.
pub fn split_sections<'a>(
    rules: &SectionRules,
    pages: impl IntoIterator<Item = (u32, &'a str)>,
    mut each: impl FnMut(&str, u32, Option<u8>),
) -> (String, Vec<SectionText>) {
    let lines: Vec<(u32, &str)> = pages
        .into_iter()
        .flat_map(|(page, text)| text.lines().map(move |line| (page, line)))
        .collect();
    let mut starts = starts(&lines, rules).into_iter().peekable();
    let mut preamble = String::new();
    let mut sections: Vec<SectionText> = Vec::new();
    for (at, &(page, line)) in lines.iter().enumerate() {
        if let Some((_, number)) = starts.next_if(|&(start, _)| start == at) {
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
    (preamble, sections)
}

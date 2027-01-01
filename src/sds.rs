//! Safety data sheets: split text into the 16 sections and list CAS numbers.
//! The text is not changed or interpreted.

use std::sync::OnceLock;

use mojifolia_forms::{narrow, split_sections, SectionRules, Template};
use serde::Serialize;

use crate::Error;

/// Headings of the 16 sections, as a [`mojifolia_forms`] template.
pub const TEMPLATE: &str = include_str!("sds.toml");

fn rules() -> &'static SectionRules {
    static RULES: OnceLock<SectionRules> = OnceLock::new();
    RULES.get_or_init(|| {
        Template::from_toml(TEMPLATE)
            .ok()
            .and_then(|t| t.sections)
            .expect("the built-in template is tested")
    })
}

/// One numbered section of a sheet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Section {
    /// 1 to 16.
    pub number: u8,
    /// The heading line as written.
    pub heading: String,
    pub first_page: u32,
    pub last_page: u32,
    /// The lines after the heading.
    pub text: String,
}

/// A CAS registry number found in the text.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CasNumber {
    /// With ASCII digits and hyphens.
    pub number: String,
    /// Whether the check digit is right. A wrong one often means a misread.
    pub valid: bool,
    pub page_number: u32,
    /// The section it appears in, if any.
    pub section: Option<u8>,
}

/// The parts of a safety data sheet.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sds {
    /// Lines before the first section.
    pub preamble: String,
    /// Sections found, in the order of the text.
    pub sections: Vec<Section>,
    /// Section numbers with no heading found.
    pub missing: Vec<u8>,
    pub cas_numbers: Vec<CasNumber>,
}

fn check_digit_ok(number: &str) -> bool {
    let digits: Vec<u32> = number.chars().filter_map(|c| c.to_digit(10)).collect();
    let Some((check, body)) = digits.split_last() else {
        return false;
    };
    let sum: u32 = body.iter().rev().zip(1..).map(|(d, i)| d * i).sum();
    sum % 10 == *check
}

/// CAS numbers have 2 to 7, 2 and 1 digits.
fn cas_in(line: &str) -> impl Iterator<Item = String> {
    let text: String = line.chars().map(narrow).collect();
    text.split(|c: char| !(c.is_ascii_digit() || c == '-'))
        .filter(|token| {
            let parts: Vec<&str> = token.split('-').collect();
            matches!(parts.as_slice(), [a, b, c]
                if (2..=7).contains(&a.len()) && b.len() == 2 && c.len() == 1)
        })
        .map(str::to_owned)
        .collect::<Vec<_>>()
        .into_iter()
}

impl Sds {
    /// Split `(page number, text)` pairs given in page order. A heading
    /// counts only if its number is above the previous one, so a repeated
    /// page header or a reference to another section does not split the text.
    pub fn from_pages<'a>(pages: impl IntoIterator<Item = (u32, &'a str)>) -> Self {
        let mut sds = Sds::default();
        let mut cas_seen = std::collections::BTreeSet::new();
        let (preamble, sections) = split_sections(rules(), pages, |line, page, section| {
            for number in cas_in(line) {
                if cas_seen.insert((number.clone(), page, section)) {
                    sds.cas_numbers.push(CasNumber {
                        valid: check_digit_ok(&number),
                        number,
                        page_number: page,
                        section,
                    });
                }
            }
        });
        sds.preamble = preamble;
        sds.sections = sections
            .into_iter()
            .map(|s| Section {
                number: s.number,
                heading: s.heading,
                first_page: s.first_page,
                last_page: s.last_page,
                text: s.text,
            })
            .collect();
        sds.missing = (1..=16)
            .filter(|n| !sds.sections.iter().any(|s| s.number == *n))
            .collect();
        sds
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|e| Error::InvalidDocument(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{rules, Sds};

    fn heading(line: &str) -> Option<u8> {
        rules().heading(line)
    }

    #[test]
    fn headings_in_five_languages() {
        for (line, number) in [
            ("1. 化学品及び会社情報", 1),
            ("２．危険有害性の要約", 2),
            ("【3. 組成及び成分情報】", 3),
            ("第4部分 急救措施", 4),
            ("第五部分：消防措施", 5),
            ("十、安定性及反應性", 10),
            ("제15항 법적 규제현황", 15),
            ("16. 그 밖의 참고사항", 16),
            ("SECTION 14: Transport information", 14),
        ] {
            assert_eq!(heading(line), Some(number), "{line}");
        }
    }

    #[test]
    fn ordinary_lines_are_not_headings() {
        for line in [
            "1.1 製品の名称と成分",
            "詳細は8. ばく露防止を参照",
            "2024年1月5日",
            "3. 換気を行う",
            "17. その他",
        ] {
            assert_eq!(heading(line), None, "{line}");
        }
    }

    #[test]
    fn sections_pages_and_cas_numbers() {
        let sds = Sds::from_pages([
            (
                1,
                "安全データシート\n1. 製品及び会社情報\n製品 A\n3. 組成、成分情報\nCAS 64-17-5",
            ),
            (
                2,
                "1. 製品及び会社情報\n７７３２−１８−５ 64-17-6 2024-01-05",
            ),
        ]);
        assert_eq!(sds.preamble, "安全データシート");
        assert_eq!(sds.sections.len(), 2);
        assert_eq!(
            (sds.sections[1].first_page, sds.sections[1].last_page),
            (1, 2)
        );
        assert_eq!(sds.missing.len(), 14);
        let cas: Vec<_> = sds
            .cas_numbers
            .iter()
            .map(|c| (c.number.as_str(), c.valid))
            .collect();
        assert_eq!(
            cas,
            [("64-17-5", true), ("7732-18-5", true), ("64-17-6", false)]
        );
    }
}

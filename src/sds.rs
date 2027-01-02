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

/// CAS numbers have 2 to 7, 2 and 1 digits. One with spaces around a hyphen
/// counts only if its check digit is right.
fn cas_in(line: &str) -> Vec<String> {
    let text: Vec<char> = line.chars().map(narrow).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if !text[at].is_ascii_digit() || (at > 0 && is_part(text[at - 1])) {
            at += 1;
            continue;
        }
        match cas_at(&text[at..]) {
            Some((number, length)) => {
                out.push(number);
                at += length;
            }
            None => at += 1,
        }
    }
    out
}

fn is_part(c: char) -> bool {
    c.is_ascii_digit() || c == '-'
}

/// The number that `text` starts with, and its length there.
fn cas_at(text: &[char]) -> Option<(String, usize)> {
    let mut number = String::new();
    let mut spaced = false;
    let mut at = 0;
    for (i, lengths) in [2..=7, 2..=2, 1..=1].into_iter().enumerate() {
        if i > 0 {
            let hyphen = text[at..].iter().take(3).position(|&c| c == '-')?;
            let after = at + hyphen + 1;
            let digit = text[after..]
                .iter()
                .take(3)
                .position(char::is_ascii_digit)?;
            let end = after + digit;
            if !text[at..end].iter().all(|&c| c == ' ' || c == '-') {
                return None;
            }
            spaced |= end - at > 1;
            number.push('-');
            at = end;
        }
        let digits = text[at..].iter().take_while(|c| c.is_ascii_digit()).count();
        if !lengths.contains(&digits) {
            return None;
        }
        number.extend(&text[at..at + digits]);
        at += digits;
    }
    let ends = text.get(at).is_none_or(|&c| !is_part(c));
    (ends && (!spaced || check_digit_ok(&number))).then_some((number, at))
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
            ("セクション1︓物質または混合物および会社情報", 1),
            ("項目 13. 廃棄上の注意", 13),
            ("章节： 7. 操作处置与储存", 7),
            ("部分 6 泄漏应急处理", 6),
            ("部位： 五、滅火措施", 5),
            ("第二部分危险标识", 2),
            ("１ 化学品及び会社情報", 1),
            ("1 2 環境影響情報", 12),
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

    fn sections(text: &str) -> Vec<(u8, String)> {
        let sds = Sds::from_pages([(1, text)]);
        sds.sections
            .into_iter()
            .map(|s| (s.number, s.heading))
            .collect()
    }

    #[test]
    fn a_summary_before_the_sections_does_not_hide_them() {
        let found = sections(
            "1. 会社情報\n15. 適用法令\n16. その他の情報\n\
             SECTION 1 - 会社情報\nSECTION 2 - 危険有害性の要約\nSECTION 3 - 組成\n\
             SECTION 4 - 応急措置\nSECTION 4 - 応急措置 - continued",
        );
        let numbers: Vec<u8> = found.iter().map(|f| f.0).collect();
        assert_eq!(numbers, [1, 2, 3, 4]);
        assert!(found[1].1.starts_with("SECTION 2"));
    }

    #[test]
    fn titles_without_numbers_follow_the_section_before() {
        let found = sections(
            "◆危険有害性の要約\n◆組成、成分情報\n◆適用法令\n◆応急措置\n\
             ◆応急措置が必要なときはこの番号に電話してください",
        );
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [2, 3, 4]);
        let found = sections("９ 物理的及び化学的性質\n安定性及び反応性\n有害性情報\n輸送上の注意");
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [9, 10, 11]);
    }

    #[test]
    fn composition_may_come_before_hazards() {
        let found = sections("1. 会社情報\n2. 組成、成分情報\n3. 危険有害性の要約\n4. 応急処置");
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [1, 3, 2, 4]);
    }

    #[test]
    fn cas_numbers_with_spaces_need_a_right_check_digit() {
        assert_eq!(super::cas_in("酸 1 －422 7664 －38－2"), ["7664-38-2"]);
        assert_eq!(super::cas_in("7664 -38-3, 10 - 30 - 5"), [""; 0]);
        assert_eq!(super::cas_in("樹脂64-17-5、2024-01-05"), ["64-17-5"]);
        assert_eq!(super::cas_in("03-3969-3160 1-64-17-5"), [""; 0]);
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

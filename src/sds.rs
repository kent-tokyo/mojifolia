//! Safety data sheets: split text into the 16 sections and list CAS numbers.
//! The text is not changed or interpreted.

use serde::Serialize;

use crate::Error;

/// Words expected in the heading of sections 1 to 16, without spaces and in
/// lower case. Japanese, Chinese, Korean and English.
const KEYWORDS: [&[&str]; 16] = [
    &[
        "会社情報",
        "製品及び",
        "製品および",
        "化学品及",
        "化学品と",
        "化学品および",
        "化學品及",
        "化學品與",
        "化学品及企业",
        "企业标识",
        "企業標識",
        "廠商",
        "화학제품",
        "identification",
    ],
    &[
        "危険有害性",
        "危害性の要約",
        "危害の要約",
        "危険性の要約",
        "危险性概述",
        "危险性",
        "危害辨識",
        "危害辨识",
        "危害性",
        "유해성",
        "위험성",
        "hazard",
    ],
    &["組成", "组成", "成分", "구성성분", "함유량", "composition"],
    &["応急", "急救", "응급", "first-aid", "firstaid"],
    &[
        "火災", "火灾", "消防", "灭火", "滅火", "화재", "폭발", "fire",
    ],
    &["漏出", "泄漏", "洩漏", "누출", "release"],
    &[
        "取扱",
        "保管",
        "操作处置",
        "操作處置",
        "安全處置",
        "安全处置",
        "취급",
        "저장",
        "handling",
    ],
    &[
        "ばく露",
        "暴露",
        "曝露",
        "接触控制",
        "接觸控制",
        "保護措置",
        "防護措",
        "个体防护",
        "個人防護",
        "노출",
        "exposure",
    ],
    &["物理", "理化", "물리", "physical"],
    &[
        "安定性",
        "反応性",
        "稳定性",
        "穩定性",
        "安定性及",
        "반응성",
        "안정성",
        "stability",
    ],
    &["有害性情報", "毒理", "毒性", "독성", "toxicolog"],
    &["環境影響", "生态", "生態", "환경", "ecolog"],
    &["廃棄", "废弃", "廢棄", "폐기", "disposal"],
    &["輸送", "运输", "運送", "運輸", "운송", "transport"],
    &[
        "適用法令",
        "法令",
        "法规",
        "法規",
        "법적",
        "규제",
        "regulat",
    ],
    &["その他", "其他", "그밖", "기타", "otherinformation"],
];

/// A heading longer than this is a sentence, not a heading.
const MAX_HEADING_CHARS: usize = 60;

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

/// Full-width ASCII as ASCII, and the ideographic space as a space.
fn narrow(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        '‐' | '‑' | '‒' | '–' | '—' | '−' => '-',
        _ => c,
    }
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

/// The section number if `line` is a section heading.
fn heading(line: &str) -> Option<u8> {
    if line.chars().count() > MAX_HEADING_CHARS {
        return None;
    }
    let text: String = line.chars().map(narrow).collect::<String>().to_lowercase();
    let mut s = text.trim_start_matches(|c: char| " 【[(■□◆◇●○▶#*".contains(c));
    for prefix in ["section", "第", "제"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
            break;
        }
    }
    let (number, mut rest) = number_at(s)?;
    if !(1..=16).contains(&number) {
        return None;
    }
    for suffix in ["部分", "部份", "項", "项", "節", "节", "章", "항", "장"] {
        if let Some(r) = rest.strip_prefix(suffix) {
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
    KEYWORDS[usize::from(number) - 1]
        .iter()
        .any(|k| packed.contains(k))
        .then_some(number)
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
        for (page, text) in pages {
            for line in text.lines() {
                let current = sds.sections.last().map_or(0, |s| s.number);
                if let Some(number) = heading(line).filter(|&n| n > current) {
                    sds.sections.push(Section {
                        number,
                        heading: line.trim().to_owned(),
                        first_page: page,
                        last_page: page,
                        text: String::new(),
                    });
                } else if let Some(section) = sds.sections.last_mut() {
                    section.last_page = page;
                    push_line(&mut section.text, line);
                } else {
                    push_line(&mut sds.preamble, line);
                }
                let section = sds.sections.last().map(|s| s.number);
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
            }
        }
        sds.missing = (1..=16)
            .filter(|n| !sds.sections.iter().any(|s| s.number == *n))
            .collect();
        sds
    }

    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|e| Error::InvalidDocument(e.to_string()))
    }
}

fn push_line(text: &mut String, line: &str) {
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(line);
}

#[cfg(test)]
mod tests {
    use super::{heading, Sds};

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

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Requested language, or the language hint of a recognized line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Language {
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "zh-Hans")]
    ZhHans,
    #[serde(rename = "zh-Hant")]
    ZhHant,
    #[serde(rename = "ko")]
    Ko,
    /// As a request: decide per line.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// As a hint: could not be determined.
    #[serde(rename = "und")]
    Undetermined,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
            Self::Ko => "ko",
            Self::Auto => "auto",
            Self::Undetermined => "und",
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for Language {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        [Self::Ja, Self::ZhHans, Self::ZhHant, Self::Ko, Self::Auto]
            .into_iter()
            .find(|l| l.code() == s)
            .ok_or_else(|| format!("unknown language '{s}' (ja, zh-Hans, zh-Hant, ko, auto)"))
    }
}

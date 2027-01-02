//! `ToUnicode` maps: what the codes of a font mean.
//!
//! The PDF library reads the encoding of a font before this map, and falls
//! back to an unrelated encoding when it cannot parse either of them. The
//! result looks like text but is not, so the maps are read here.

use std::collections::BTreeMap;

/// A font has at most this many codes; a longer map is damaged.
const MAX_CODES: usize = 0x1_0000;

#[derive(Debug, PartialEq)]
enum Token<'a> {
    Hex(Vec<u8>),
    Open,
    Close,
    Word(&'a [u8]),
}

fn is_end(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, 0 | b'<' | b'>' | b'[' | b']' | b'/' | b'(' | b'%')
}

fn tokens(mut s: &[u8]) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    while let Some((&first, rest)) = s.split_first() {
        s = match first {
            b'<' if rest.first() == Some(&b'<') => &rest[1..],
            b'<' => {
                let end = rest.iter().position(|&b| b == b'>').unwrap_or(rest.len());
                let digits: Vec<u8> = rest[..end]
                    .iter()
                    .filter_map(|&b| char::from(b).to_digit(16).map(|d| d as u8))
                    .collect();
                let bytes = digits
                    .chunks(2)
                    .map(|d| d[0] << 4 | d.get(1).copied().unwrap_or(0))
                    .collect();
                out.push(Token::Hex(bytes));
                rest.get(end + 1..).unwrap_or_default()
            }
            b'[' => {
                out.push(Token::Open);
                rest
            }
            b']' => {
                out.push(Token::Close);
                rest
            }
            b'%' => {
                let end = rest.iter().position(|b| matches!(b, b'\n' | b'\r'));
                &rest[end.unwrap_or(rest.len())..]
            }
            b if is_end(b) && b != b'/' => rest,
            _ => {
                let end = 1 + rest.iter().position(|&b| is_end(b)).unwrap_or(rest.len());
                out.push(Token::Word(&s[..end]));
                &s[end..]
            }
        };
    }
    out
}

fn value(bytes: &[u8]) -> Option<u32> {
    (1..=4)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0, |v, &b| v << 8 | u32::from(b)))
}

/// The text of a target, `add` codes after it in a range.
fn target(bytes: &[u8], add: u32) -> Option<String> {
    let mut units: Vec<u16> = bytes
        .chunks(2)
        .map(|b| match *b {
            [high, low] => u16::from_be_bytes([high, low]),
            _ => u16::from(b[0]),
        })
        .collect();
    let last = units.last_mut()?;
    *last = last.checked_add(u16::try_from(add).ok()?)?;
    let text = String::from_utf16(&units).ok()?;
    (!text.is_empty() && !text.contains('\0')).then_some(text)
}

/// The text of each code, by the length of the code in bytes and its value.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct CMap(BTreeMap<(usize, u32), String>);

impl CMap {
    pub fn parse(stream: &[u8]) -> Self {
        let mut map = Self::default();
        let tokens = tokens(stream);
        let mut i = 0;
        while i < tokens.len() {
            let range = match tokens[i] {
                Token::Word(b"beginbfchar") => false,
                Token::Word(b"beginbfrange") => true,
                _ => {
                    i += 1;
                    continue;
                }
            };
            i += 1;
            while let Some(Token::Hex(code)) = tokens.get(i) {
                let (Some(first), length) = (value(code), code.len()) else {
                    break;
                };
                i += 1;
                let mut last = first;
                if range {
                    let Some(Token::Hex(code)) = tokens.get(i) else {
                        break;
                    };
                    last = value(code).unwrap_or(first);
                    i += 1;
                }
                match tokens.get(i) {
                    Some(Token::Hex(text)) => {
                        for code in (first..=last).take(MAX_CODES) {
                            map.add(length, code, target(text, code - first));
                        }
                    }
                    Some(Token::Open) => {
                        for code in first.. {
                            i += 1;
                            let Some(Token::Hex(text)) = tokens.get(i) else {
                                break;
                            };
                            map.add(length, code, target(text, 0));
                        }
                    }
                    // A glyph name, which is rare and not read.
                    Some(Token::Word(w)) if w.starts_with(b"/") => {}
                    _ => break,
                }
                i += 1;
            }
        }
        map
    }

    fn add(&mut self, length: usize, code: u32, text: Option<String>) {
        if let Some(text) = text.filter(|_| self.0.len() < MAX_CODES) {
            self.0.insert((length, code), text);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Give every code `length` bytes, as the font has, whatever the map says.
    pub fn with_code_length(self, length: usize) -> Self {
        Self(
            self.0
                .into_iter()
                .map(|((_, code), text)| ((length, code), text))
                .collect(),
        )
    }

    /// Add the meaning of a one-byte code that the map leaves out.
    pub fn fill(&mut self, code: u8, text: String) {
        if !text.is_empty() {
            self.0.entry((1, code.into())).or_insert(text);
        }
    }

    /// The text of a string. A code that is not in the map gives U+FFFD.
    pub fn decode(&self, mut bytes: &[u8]) -> String {
        let shortest = self.0.keys().next().map_or(1, |k| k.0);
        let mut out = String::new();
        while !bytes.is_empty() {
            let found = (shortest..=bytes.len().min(4)).find_map(|n| {
                let text = self.0.get(&(n, value(&bytes[..n])?))?;
                Some((n, text))
            });
            let length = match found {
                Some((n, text)) => {
                    out.push_str(text);
                    n
                }
                None => {
                    out.push('\u{fffd}');
                    shortest.min(bytes.len())
                }
            };
            bytes = &bytes[length..];
        }
        out
    }

    /// Write the map in the plain form that every reader can parse.
    pub fn to_stream(&self) -> Vec<u8> {
        let length = self.0.keys().next_back().map_or(1, |k| k.0);
        let mut out = format!(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<{}> <{}>\nendcodespacerange\n",
            "00".repeat(length),
            "FF".repeat(length)
        );
        let entries: Vec<String> = self
            .0
            .iter()
            .map(|(&(length, code), text)| {
                let text: String = text.encode_utf16().map(|u| format!("{u:04X}")).collect();
                format!("<{code:0width$X}> <{text}>\n", width = 2 * length)
            })
            .collect();
        for block in entries.chunks(100) {
            out += &format!("{} beginbfchar\n", block.len());
            block.iter().for_each(|e| out += e);
            out += "endbfchar\n";
        }
        out += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
        out.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::CMap;

    #[test]
    fn maps_are_read_however_they_are_written() {
        let map = CMap::parse(
            b"1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n\
              2 beginbfchar\n<0003><0020>\n< 00 04 > <D842DFB7>\nendbfchar % note <00>\n\
              2 beginbfrange <0010><0012><5B89> <0020> <0021> [<0041> <00420043>]\nendbfrange",
        );
        let read = map.decode(&[0, 3, 0, 4, 0, 0x10, 0, 0x12, 0, 0x21]);
        assert_eq!(read, " 𠮷安\u{5b8b}BC");
        assert_eq!(CMap::parse(&map.to_stream()), map);
    }

    #[test]
    fn an_unknown_code_does_not_swallow_the_next() {
        let map = CMap::parse(b"1 beginbfchar <0003> <0041> endbfchar");
        assert_eq!(map.decode(&[0, 9, 0, 3, 0]), "\u{fffd}A\u{fffd}");
        // A font with two-byte codes whose map writes one.
        let map = CMap::parse(b"1 beginbfchar <03> <0041> endbfchar").with_code_length(2);
        assert_eq!(map.decode(&[0, 3]), "A");
    }

    #[test]
    fn damaged_maps_end_early() {
        for bad in [
            &b"beginbfchar <00"[..],
            b"beginbfrange <00> <FFFFFFFF> <0041>",
            b"beginbfrange <00> <01> [<0041>",
            b"beginbfchar <0000000000> <41> ]",
        ] {
            CMap::parse(bad);
        }
    }
}

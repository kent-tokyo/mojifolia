//! Searchable PDF (experimental).
//!
//! Text is drawn invisibly over the page image with a small font that has no
//! visible glyphs and is generated here, so no third-party font is embedded.
//!
//! Scanned PDF input is handled only when a page is one upright image. Pages
//! that already have text are left alone, and anything else is reported as
//! unsupported. Nothing is rasterized or redrawn.

mod cmap;
mod lines;
pub(crate) use lines::PageLines;

use std::collections::BTreeMap;

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat};

use crate::engine::decode_rgb;
use crate::{Direction, Engine, Error, Options, Page, Point, Quad};

const MAX_PAGES: usize = 500;
const EOF: &[u8] = b"%%EOF";

/// What happened to one page of a PDF.
#[derive(Debug)]
pub enum PageOutcome {
    /// A text layer was added for this recognition result.
    Added(Box<Page>),
    /// The page already had text. Left unchanged.
    HasText,
    /// The page is not a single image. Left unchanged.
    Unsupported(&'static str),
}

fn pdf_error(e: impl std::fmt::Display) -> Error {
    Error::InvalidDocument(format!("PDF: {e}"))
}

/// Whether the text stored in a PDF page can be used as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStatus {
    Text,
    /// The page stores no text, as in a scan. Recognize it instead.
    Empty,
    /// The text cannot be mapped to characters reliably. Recognize the page instead.
    Unreliable,
}

/// The text stored in one page.
#[derive(Clone, Debug)]
pub struct PageText {
    pub page_number: u32,
    pub status: TextStatus,
    /// Lines in the order of the content stream, which is not always the
    /// reading order.
    pub text: String,
}

/// Read the text that a PDF already has, without any model.
pub fn extract_text(pdf: &[u8], limits: crate::Limits) -> Result<Vec<PageText>, Error> {
    let pages = stored_pages(pdf, limits)?;
    Ok(pages
        .into_iter()
        .map(|(text, lines)| PageText {
            text: lines.map_or(text.text, |l| l.as_stored),
            ..text
        })
        .collect())
}

/// The stored text of each page, with its lines put back together unless that
/// fails.
pub(crate) fn stored_pages(
    pdf: &[u8],
    limits: crate::Limits,
) -> Result<Vec<(PageText, Option<PageLines>)>, Error> {
    let doc = load_to_read(pdf, limits)?;
    let mut out = Vec::new();
    for (page_number, id) in doc.get_pages() {
        // The top edge of the page, A4 if it is not stated.
        let top = inherited(&doc, id, b"MediaBox")
            .and_then(|o| o.as_array().ok())
            .and_then(|a| a.get(3))
            .and_then(number)
            .unwrap_or(842.0);
        let lines = lines::page_lines(&doc, id, page_number, top).filter(|l| !l.text.is_empty());
        let (text, sure) = match &lines {
            Some(lines) => (lines.text.clone(), true),
            None => plain_text(&doc, page_number, id),
        };
        let status = if !sure || mostly_unmapped(&text) || scrambled(&text) {
            TextStatus::Unreliable
        } else if text.is_empty() {
            TextStatus::Empty
        } else {
            TextStatus::Text
        };
        let text = PageText {
            page_number,
            status,
            text,
        };
        out.push((text, lines));
    }
    Ok(out)
}

/// The text as the PDF library reads it, and whether every font is known.
fn plain_text(doc: &Document, number: u32, page: ObjectId) -> (String, bool) {
    let mut raw = String::new();
    let mut sure = true;
    for chunk in doc.extract_text_chunks(&[number]) {
        match chunk {
            Ok(chunk) => raw.push_str(&chunk),
            Err(_) => sure = false,
        }
    }
    let lines = raw.split(['\n', '\r']).map(str::trim);
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    // A composite font with no `ToUnicode` map stores glyph numbers only.
    let unmapped = doc.get_page_fonts(page).is_ok_and(|fonts| {
        fonts
            .values()
            .any(|font| is_composite(font) && font_encoding(doc, font).is_none())
    });
    (lines.join("\n"), sure && !unmapped)
}

/// A document whose text is read and that is not written again. Its fonts are
/// changed so that the PDF library decodes them as they are meant.
///
/// Fonts that are not embedded, as in the reports of EDINET, often use one of
/// the predefined maps from UTF-16 or UCS-2. The codes are the text itself,
/// whichever the language, but the PDF library knows only the Chinese name.
/// Maps for vertical text (`-V`) are left: lines are put together across.
///
/// Other fonts are read with their `ToUnicode` map, if they have one.
fn load_to_read(pdf: &[u8], limits: crate::Limits) -> Result<Document, Error> {
    let mut doc = load(pdf, limits)?;
    let fonts: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| o.as_dict().is_ok_and(|d| d.has_type(b"Font")))
        .map(|(id, _)| *id)
        .collect();
    for id in fonts {
        let Some(font) = doc.get_dictionary(id).ok().and_then(|f| readable(&doc, f)) else {
            continue;
        };
        let (mut font, map) = font;
        if let Some(map) = map {
            let map = doc.add_object(Stream::new(Dictionary::new(), map.to_stream()));
            font.set("ToUnicode", map);
        }
        doc.objects.insert(id, Object::Dictionary(font));
    }
    Ok(doc)
}

/// The font changed for reading, with its `ToUnicode` map if that decides what
/// the codes mean. `None` if it can stay as it is.
fn readable(doc: &Document, font: &Dictionary) -> Option<(Dictionary, Option<cmap::CMap>)> {
    let mut font = font.clone();
    let name = |key: &[u8]| font.get(key).and_then(Object::as_name).unwrap_or_default();
    let encoding = name(b"Encoding");
    let holds = |part: &[u8]| encoding.windows(part.len()).any(|w| w == part);
    let language = [&b"UniJIS"[..], b"UniCNS", b"UniKS"];
    if language.iter().any(|l| encoding.starts_with(l))
        && (holds(b"-UTF16-") || holds(b"-UCS2-"))
        && encoding.ends_with(b"-H")
    {
        font.set("Encoding", "UniGB-UTF16-H");
        return Some((font, None));
    }
    let composite = is_composite(&font);
    let type3 = name(b"Subtype") == b"Type3";
    let identity = encoding.starts_with(b"Identity");
    if composite && encoding.ends_with(b"-V") && !identity {
        return None;
    }
    // The type of an encoding is optional, but the PDF library wants it.
    let differences = dictionary(doc, &font, b"Encoding").cloned();
    if let Some(mut encoding) = differences.clone() {
        encoding.set("Type", "Encoding");
        font.set("Encoding", encoding);
    }
    let map = font
        .get(b"ToUnicode")
        .ok()
        .and_then(|o| resolve(doc, o))
        .and_then(|o| o.as_stream().ok())
        .and_then(|s| s.get_plain_content().ok())
        .map(|s| cmap::CMap::parse(&s))
        .filter(|m| !m.is_empty());
    let Some(mut map) = map else {
        return differences.is_some().then_some((font, None));
    };
    if composite {
        if identity {
            map = map.with_code_length(2);
        }
    } else {
        map = map.with_code_length(1);
        // The glyph names of a Type 3 font, as browsers write for bold text
        // they make themselves, say nothing. Others tell what the map omits.
        if !type3 && font.has(b"Encoding") {
            if let Some(encoding) = font_encoding(doc, &font) {
                for code in 0..=255 {
                    map.fill(code, encoding.bytes_to_string(&[code]).unwrap_or_default());
                }
            }
        }
    }
    font.remove(b"Encoding");
    Some((font, Some(map)))
}

/// How the PDF library decodes the font, or `None` if it does not know and
/// would take an unrelated encoding.
fn font_encoding<'a>(doc: &'a Document, font: &'a Dictionary) -> Option<lopdf::Encoding<'a>> {
    let encoding = font.get_font_encoding(doc).ok()?;
    let fell_back = matches!(encoding, lopdf::Encoding::OneByteEncoding(_))
        && (is_composite(font) || dictionary(doc, font, b"Encoding").is_some());
    (!fell_back).then_some(encoding)
}

fn is_composite(font: &Dictionary) -> bool {
    font.get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|name| name == b"Type0")
}

fn dictionary<'a>(doc: &'a Document, from: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    resolve(doc, from.get(key).ok()?)?.as_dict().ok()
}

/// More than 2% replacement, private use or control characters.
fn mostly_unmapped(text: &str) -> bool {
    let (mut all, mut bad) = (0_usize, 0_usize);
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        all += 1;
        bad +=
            usize::from(c == '\u{fffd}' || c.is_control() || ('\u{e000}'..'\u{f900}').contains(&c));
    }
    bad * 50 > all
}

/// Whether the text has many signs that documents hardly use but that the
/// standard encoding of fonts has. It is what codes look like when a font does
/// not say what they mean.
fn scrambled(text: &str) -> bool {
    const SIGNS: &str = "¡¢£⁄ƒ¤«‹›ﬁﬂ†‡¶‚„»‰¿´ˆ˜¯˘˙¨˚¸˝˛ˇÆªŁŒºæıłœ";
    let all = text.chars().filter(|c| !c.is_whitespace()).count();
    let signs = text.chars().filter(|&c| SIGNS.contains(c)).count();
    signs > 5 && signs * 20 > all
}

fn load(pdf: &[u8], limits: crate::Limits) -> Result<Document, Error> {
    if pdf.len() > limits.max_input_bytes {
        return Err(Error::LimitExceeded {
            what: "input size in bytes",
            limit: limits.max_input_bytes as u64,
            actual: pdf.len() as u64,
        });
    }
    let doc = Document::load_mem(pdf)
        .or_else(|e| {
            // Some servers add zeros or a web page after the end of the file.
            let end = pdf
                .windows(EOF.len())
                .rposition(|w| w == EOF)
                .map(|at| at + EOF.len());
            match end {
                Some(end) if end < pdf.len() => Document::load_mem(&pdf[..end]),
                _ => Err(e),
            }
        })
        .map_err(pdf_error)?;
    if doc.is_encrypted() {
        return Err(Error::PdfUnsupported);
    }
    let pages = doc.get_pages().len();
    if pages > MAX_PAGES {
        return Err(Error::LimitExceeded {
            what: "page count",
            limit: MAX_PAGES as u64,
            actual: pages as u64,
        });
    }
    Ok(doc)
}

/// Make a PDF with one page per input image (PNG, JPEG or WebP), at `dpi`.
pub fn images_to_pdf(
    engine: &Engine,
    images: &[Vec<u8>],
    options: &Options,
    dpi: f64,
) -> Result<(Vec<u8>, Vec<Page>), Error> {
    if images.is_empty() || images.len() > MAX_PAGES {
        return Err(Error::LimitExceeded {
            what: "page count",
            limit: MAX_PAGES as u64,
            actual: images.len() as u64,
        });
    }
    if !(dpi.is_finite() && (10.0..=2400.0).contains(&dpi)) {
        return Err(Error::InvalidDocument("dpi must be 10 to 2400".into()));
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut text = TextLayer::default();
    let font_id = doc.new_object_id();
    let mut kids = Vec::new();
    let mut results = Vec::new();

    for (number, bytes) in images.iter().enumerate() {
        let (width, height, rgb) = decode_rgb(bytes, options.limits)?;
        let mut page = engine.recognize_rgb(width, height, &rgb, options)?;
        page.page_number = number as u32 + 1;
        let scale = 72.0 / dpi;
        let (w, h) = (f64::from(width) * scale, f64::from(height) * scale);

        let mut image = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => i64::from(width), "Height" => i64::from(height),
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            },
            rgb,
        );
        image.compress().map_err(pdf_error)?;
        let image_id = doc.add_object(image);

        let mut ops = vec![
            Operation::new("q", vec![]),
            Operation::new("cm", reals(&[w, 0.0, 0.0, h, 0.0, 0.0])),
            Operation::new("Do", vec!["Im0".into()]),
            Operation::new("Q", vec![]),
        ];
        text.operations(
            &page,
            |p| Point {
                x: p.x * scale,
                y: h - p.y * scale,
            },
            &mut ops,
        );
        let content = Content { operations: ops }.encode().map_err(pdf_error)?;
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id,
            "MediaBox" => reals(&[0.0, 0.0, w, h]),
            "Contents" => content_id,
            "Resources" => dictionary! {
                "XObject" => dictionary! { "Im0" => image_id },
                "Font" => dictionary! { FONT_NAME => font_id },
            },
        });
        kids.push(Object::Reference(page_id));
        results.push(page);
    }

    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    text.add_font(&mut doc, font_id)?;
    Ok((save(doc)?, results))
}

/// Add a text layer to the image-only pages of `pdf`.
pub fn add_text_layer(
    engine: &Engine,
    pdf: &[u8],
    options: &Options,
) -> Result<(Vec<u8>, Vec<PageOutcome>), Error> {
    let mut doc = load(pdf, options.limits)?;
    let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
    let mut text = TextLayer::default();
    let font_id = doc.new_object_id();
    let mut outcomes = Vec::new();
    for (number, page_id) in pages.into_iter().enumerate() {
        let scan = match inspect(&doc, page_id, options)? {
            Inspected::Scan(scan) => scan,
            Inspected::Skip(outcome) => {
                outcomes.push(outcome);
                continue;
            }
        };
        let mut page = engine.recognize_rgb(scan.width, scan.height, &scan.rgb, options)?;
        page.page_number = number as u32 + 1;
        let mut ops = vec![Operation::new("Q", vec![])];
        text.operations(&page, |p| scan.to_user_space(p), &mut ops);
        append(&mut doc, page_id, font_id, ops)?;
        outcomes.push(PageOutcome::Added(Box::new(page)));
    }
    text.add_font(&mut doc, font_id)?;
    Ok((save(doc)?, outcomes))
}

fn save(mut doc: Document) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(pdf_error)?;
    Ok(out)
}

fn reals(values: &[f64]) -> Vec<Object> {
    values.iter().map(|&v| Object::Real(v as f32)).collect()
}

const FONT_NAME: &str = "MjfText";

/// Collects the characters used, so that one font can serve every page.
#[derive(Default)]
struct TextLayer {
    /// Character to character id, starting at 1.
    ids: BTreeMap<char, u16>,
}

impl TextLayer {
    /// Invisible text in reading order, one run per line, stretched over the
    /// line box. `map` converts image pixels to PDF user space.
    fn operations(&mut self, page: &Page, map: impl Fn(Point) -> Point, ops: &mut Vec<Operation>) {
        ops.push(Operation::new("BT", vec![]));
        ops.push(Operation::new("Tr", vec![3.into()]));
        for line in &page.lines {
            let mut codes = Vec::new();
            for c in line.text.chars() {
                let next = self.ids.len() + 1;
                // A page cannot need this many; drop rather than wrap.
                let Ok(next) = u16::try_from(next) else {
                    continue;
                };
                let id = *self.ids.entry(c).or_insert(next);
                codes.extend_from_slice(&id.to_be_bytes());
            }
            if codes.is_empty() {
                continue;
            }
            let quad = Quad(line.quad.0.map(&map));
            let [tl, tr, _, bl] = quad.0;
            // Baseline start, baseline direction and "up".
            let (origin, along, up) = match line.direction {
                Direction::Horizontal => (bl, sub(tr, tl), sub(tl, bl)),
                Direction::Vertical => (tl, sub(bl, tl), sub(tr, tl)),
            };
            let (length, size) = (along.x.hypot(along.y), up.x.hypot(up.y));
            if length <= 0.0 || size <= 0.0 {
                continue;
            }
            let characters = (codes.len() / 2) as f64;
            ops.push(Operation::new(
                "Tf",
                vec![FONT_NAME.into(), Object::Real(size as f32)],
            ));
            // Every glyph is one em wide; stretch the run to the line length.
            ops.push(Operation::new(
                "Tz",
                reals(&[100.0 * length / (characters * size)]),
            ));
            // The baseline sits a little above the bottom of the box.
            let base = Point {
                x: origin.x + up.x * DESCENT,
                y: origin.y + up.y * DESCENT,
            };
            ops.push(Operation::new(
                "Tm",
                reals(&[
                    along.x / length,
                    along.y / length,
                    up.x / size,
                    up.y / size,
                    base.x,
                    base.y,
                ]),
            ));
            ops.push(Operation::new(
                "Tj",
                vec![Object::String(codes, StringFormat::Hexadecimal)],
            ));
        }
        ops.push(Operation::new("ET", vec![]));
    }

    fn add_font(&self, doc: &mut Document, font_id: ObjectId) -> Result<(), Error> {
        let font = glyphless_font();
        let length = font.len() as i64;
        let mut font_file = Stream::new(dictionary! { "Length1" => length }, font);
        font_file.compress().map_err(pdf_error)?;
        let font_file = doc.add_object(font_file);
        let descriptor = doc.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "MojifoliaGlyphless",
            "Flags" => 4, "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()],
            "ItalicAngle" => 0, "Ascent" => 1000, "Descent" => 0, "CapHeight" => 1000,
            "StemV" => 80, "FontFile2" => font_file,
        });
        // Every character id uses glyph 1.
        let mut map = vec![0, 0];
        (0..self.ids.len()).for_each(|_| map.extend_from_slice(&[0, 1]));
        let mut map = Stream::new(Dictionary::new(), map);
        map.compress().map_err(pdf_error)?;
        let map = doc.add_object(map);
        let descendant = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "MojifoliaGlyphless",
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
            "FontDescriptor" => descriptor, "DW" => 1000, "CIDToGIDMap" => map,
        });
        let mut cmap = Stream::new(Dictionary::new(), to_unicode(&self.ids).into_bytes());
        cmap.compress().map_err(pdf_error)?;
        let cmap = doc.add_object(cmap);
        doc.objects.insert(
            font_id,
            Object::Dictionary(dictionary! {
                "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "MojifoliaGlyphless",
                "Encoding" => "Identity-H", "DescendantFonts" => vec![descendant.into()],
                "ToUnicode" => cmap,
            }),
        );
        Ok(())
    }
}

const DESCENT: f64 = 0.15;

fn sub(a: Point, b: Point) -> Point {
    Point {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}

fn to_unicode(ids: &BTreeMap<char, u16>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<String> = ids
        .iter()
        .map(|(c, id)| {
            let mut units = [0u16; 2];
            let hex: String = c
                .encode_utf16(&mut units)
                .iter()
                .map(|u| format!("{u:04X}"))
                .collect();
            format!("<{id:04X}> <{hex}>\n")
        })
        .collect();
    for block in entries.chunks(100) {
        out += &format!("{} beginbfchar\n", block.len());
        block.iter().for_each(|e| out += e);
        out += "endbfchar\n";
    }
    out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}

/// A TrueType font with two empty glyphs, each one em wide.
fn glyphless_font() -> Vec<u8> {
    fn be16(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    let mut head = be16(&[1, 0, 1, 0, 0, 0]); // version, revision, checksum
    head.extend(be16(&[0x5F0F, 0x3CF5, 0, 1000])); // magic, flags, units per em
    head.extend([0; 16]); // created, modified
    head.extend(be16(&[0, 0, 1000, 1000, 0, 8, 2, 0, 0])); // box, style, short loca
    let mut hhea = be16(&[1, 0, 1000, 0, 0, 1000, 0, 0, 1000, 1, 0, 0]);
    hhea.extend(be16(&[0, 0, 0, 0, 0, 2]));
    let mut maxp = be16(&[1, 0, 2]);
    maxp.extend([0; 26]);
    let tables: [(&[u8; 4], Vec<u8>); 6] = [
        (b"glyf", vec![0; 4]),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", be16(&[1000, 0, 1000, 0])),
        (b"loca", be16(&[0, 0, 0])),
        (b"maxp", maxp),
    ];
    let mut out = be16(&[1, 0, tables.len() as u16, 64, 2, 32]);
    let mut offset = out.len() + tables.len() * 16;
    let mut body = Vec::new();
    for (tag, data) in &tables {
        let padded = data.len().div_ceil(4) * 4;
        let mut data = data.clone();
        data.resize(padded, 0);
        let sum = data
            .chunks(4)
            .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
            .fold(0u32, u32::wrapping_add);
        out.extend_from_slice(*tag);
        for value in [sum, offset as u32, padded as u32] {
            out.extend(value.to_be_bytes());
        }
        offset += padded;
        body.extend(data);
    }
    out.extend(body);
    out
}

/// A page that consists of one image.
struct Scan {
    /// Pixels as displayed, that is after the page rotation.
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    /// Maps display pixels back to stored image pixels.
    to_image: crate::Transform,
    image_size: (f64, f64),
    /// The matrix that places the image's unit square on the page.
    placement: [f64; 6],
}

impl Scan {
    fn to_user_space(&self, p: Point) -> Point {
        let p = self.to_image.apply(p);
        let (u, v) = (p.x / self.image_size.0, 1.0 - p.y / self.image_size.1);
        let [a, b, c, d, e, f] = self.placement;
        Point {
            x: a * u + c * v + e,
            y: b * u + d * v + f,
        }
    }
}

/// Call `each` for the pages numbered in `wanted`, with the pixels of a page
/// that consists of one image, or the reason it cannot be read.
pub(crate) fn page_images(
    pdf: &[u8],
    options: &Options,
    wanted: &[u32],
    mut each: impl FnMut(u32, Result<(u32, u32, &[u8]), &'static str>) -> Result<(), Error>,
) -> Result<(), Error> {
    let doc = load(pdf, options.limits)?;
    for (number, page_id) in doc.get_pages() {
        if !wanted.contains(&number) {
            continue;
        }
        match inspect(&doc, page_id, options) {
            Ok(Inspected::Scan(s)) => each(number, Ok((s.width, s.height, &s.rgb)))?,
            Ok(Inspected::Skip(PageOutcome::Unsupported(why))) => each(number, Err(why))?,
            Ok(Inspected::Skip(_)) => each(number, Err("recognize an image of the page instead"))?,
            // One damaged page does not lose the others.
            Err(_) => each(number, Err("page could not be decoded"))?,
        }
    }
    Ok(())
}

enum Inspected {
    Scan(Box<Scan>),
    Skip(PageOutcome),
}

fn unsupported(reason: &'static str) -> Result<Inspected, Error> {
    Ok(Inspected::Skip(PageOutcome::Unsupported(reason)))
}

fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    doc.dereference(object).ok().map(|(_, o)| o)
}

/// A page attribute, which may be inherited from the page tree.
fn inherited<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    // Bounded in case the tree has a loop.
    for _ in 0..32 {
        if let Ok(value) = node.get(key) {
            return resolve(doc, value);
        }
        node = doc
            .get_dictionary(node.get(b"Parent").ok()?.as_reference().ok()?)
            .ok()?;
    }
    None
}

fn number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
}

fn inspect(doc: &Document, page: ObjectId, options: &Options) -> Result<Inspected, Error> {
    let bytes = doc.get_page_content(page).map_err(pdf_error)?;
    let content = Content::decode(&bytes).map_err(pdf_error)?;
    let shows_text = |o: &Operation| matches!(o.operator.as_str(), "Tj" | "TJ" | "'" | "\"");
    if content.operations.iter().any(shows_text) {
        return Ok(Inspected::Skip(PageOutcome::HasText));
    }

    // Only state changes and one image placement are accepted.
    let mut matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut stack = Vec::new();
    let mut placed: Option<(Vec<u8>, [f64; 6])> = None;
    for op in &content.operations {
        match op.operator.as_str() {
            "q" => stack.push(matrix),
            "Q" => matrix = stack.pop().unwrap_or(matrix),
            "cm" => {
                let m: Vec<f64> = op.operands.iter().filter_map(number).collect();
                let &[a, b, c, d, e, f] = m.as_slice() else {
                    return unsupported("malformed content");
                };
                let [p, q, r, s, t, u] = matrix;
                matrix = [
                    a * p + b * r,
                    a * q + b * s,
                    c * p + d * r,
                    c * q + d * s,
                    e * p + f * r + t,
                    e * q + f * s + u,
                ];
            }
            "Do" => {
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                    return unsupported("malformed content");
                };
                if placed.replace((name.to_vec(), matrix)).is_some() {
                    return unsupported("more than one image or form");
                }
            }
            "gs" | "ri" | "i" | "w" | "J" | "j" | "M" | "d" | "g" | "G" | "rg" | "RG" | "k"
            | "K" | "cs" | "CS" => {}
            _ => return unsupported("page draws more than one image"),
        }
    }
    let Some((name, placement)) = placed else {
        return unsupported("page has no image");
    };
    let [a, b, c, d, e, f] = placement;
    if !(a > 0.0 && d > 0.0 && b.abs() < 1e-6 && c.abs() < 1e-6) {
        return unsupported("image is rotated or mirrored by its matrix");
    }
    let boxed = inherited(doc, page, b"CropBox")
        .or_else(|| inherited(doc, page, b"MediaBox"))
        .and_then(|o| o.as_array().ok())
        .map(|a| a.iter().filter_map(number).collect::<Vec<_>>());
    if let Some(&[x0, y0, x1, y1]) = boxed.as_deref() {
        let (left, right) = (x0.min(x1), x0.max(x1));
        let (bottom, top) = (y0.min(y1), y0.max(y1));
        // Cropped-away parts of the image must not become searchable text.
        if e < left - 1.0 || f < bottom - 1.0 || e + a > right + 1.0 || f + d > top + 1.0 {
            return unsupported("image extends outside the visible page");
        }
    }
    let rotate = inherited(doc, page, b"Rotate")
        .and_then(number)
        .unwrap_or(0.0) as i64;
    if rotate % 90 != 0 {
        return unsupported("invalid page rotation");
    }
    // `/Rotate` is the clockwise turn applied for display.
    let quarters = (rotate.rem_euclid(360) / 90) as u8;

    let xobject = inherited(doc, page, b"Resources")
        .and_then(|r| r.as_dict().ok())
        .and_then(|r| r.get(b"XObject").ok())
        .and_then(|x| resolve(doc, x))
        .and_then(|x| x.as_dict().ok())
        .and_then(|x| x.get(&name).ok())
        .and_then(|i| resolve(doc, i))
        .and_then(|i| i.as_stream().ok());
    let Some(stream) = xobject else {
        return unsupported("image resource not found");
    };
    let Some((width, height, rgb)) = decode_image(doc, stream, options)? else {
        return unsupported("image encoding is not supported");
    };

    let (w, h) = (width as usize, height as usize);
    let turn = crate::Transform::quarter_turns_cw(quarters, width.into(), height.into());
    let to_image = turn.inverse().ok_or(Error::PdfUnsupported)?;
    let (rgb, out_w, out_h) = crate::engine::turn_pixels(&rgb, w, h, quarters);
    Ok(Inspected::Scan(Box::new(Scan {
        width: out_w as u32,
        height: out_h as u32,
        rgb,
        to_image,
        image_size: (width.into(), height.into()),
        placement,
    })))
}

/// `None` for encodings that are not handled.
fn decode_image(
    doc: &Document,
    stream: &Stream,
    options: &Options,
) -> Result<Option<(u32, u32, Vec<u8>)>, Error> {
    let dict = &stream.dict;
    let get = |key: &[u8]| dict.get(key).ok().and_then(|o| resolve(doc, o));
    if get(b"Subtype").and_then(|o| o.as_name().ok()) != Some(b"Image")
        || get(b"SMask").is_some()
        || get(b"Mask").is_some()
        || get(b"Decode").is_some()
        || get(b"DecodeParms").is_some()
    {
        return Ok(None);
    }
    let filters: Vec<&[u8]> = match get(b"Filter") {
        None => Vec::new(),
        Some(Object::Name(n)) => vec![n],
        Some(Object::Array(a)) => a.iter().filter_map(|o| o.as_name().ok()).collect(),
        Some(_) => return Ok(None),
    };
    if filters == [b"DCTDecode".as_slice()] {
        return decode_rgb(&stream.content, options.limits).map(Some);
    }
    let size = |key| get(key).and_then(number).map(|v| v as u32);
    let (Some(width), Some(height), Some(8)) =
        (size(b"Width"), size(b"Height"), size(b"BitsPerComponent"))
    else {
        return Ok(None);
    };
    let limits = options.limits;
    if width == 0
        || height == 0
        || width > limits.max_side
        || height > limits.max_side
        || u64::from(width) * u64::from(height) > limits.max_pixels
    {
        return Ok(None);
    }
    let channels = match get(b"ColorSpace").and_then(|o| o.as_name().ok()) {
        Some(b"DeviceRGB") => 3,
        Some(b"DeviceGray") => 1,
        _ => return Ok(None),
    };
    let data = if filters.is_empty() {
        stream.content.clone()
    } else if filters == [b"FlateDecode".as_slice()] {
        stream.decompressed_content().map_err(pdf_error)?
    } else {
        return Ok(None);
    };
    if data.len() != width as usize * height as usize * channels {
        return Ok(None);
    }
    let rgb = if channels == 3 {
        data
    } else {
        data.iter().flat_map(|&v| [v, v, v]).collect()
    };
    Ok(Some((width, height, rgb)))
}

/// Put a `q` before the existing content and our operators after it, so that
/// the existing graphics state cannot affect the text.
fn append(
    doc: &mut Document,
    page: ObjectId,
    font: ObjectId,
    ops: Vec<Operation>,
) -> Result<(), Error> {
    let content = Content { operations: ops }.encode().map_err(pdf_error)?;
    let open = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let close = doc.add_object(Stream::new(Dictionary::new(), content));
    let mut contents = vec![Object::Reference(open)];
    contents.extend(
        doc.get_page_contents(page)
            .into_iter()
            .map(Object::Reference),
    );
    contents.push(Object::Reference(close));

    // Resources may be shared or inherited: give the page its own copy.
    let mut resources = inherited(doc, page, b"Resources")
        .and_then(|r| r.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut fonts = resources
        .get(b"Font")
        .ok()
        .and_then(|f| resolve(doc, f))
        .and_then(|f| f.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    fonts.set(FONT_NAME, font);
    resources.set("Font", fonts);
    let page = doc
        .get_object_mut(page)
        .and_then(Object::as_dict_mut)
        .map_err(pdf_error)?;
    page.set("Resources", resources);
    page.set("Contents", contents);
    Ok(())
}

#[cfg(test)]
mod tests {
    use lopdf::{dictionary, Dictionary, Document, Stream};

    use super::{glyphless_font, inspect, mostly_unmapped, to_unicode, Inspected, PageOutcome};
    use crate::Options;

    /// One page with a 2x1 grey image and the given content.
    fn one_page(content: &[u8]) -> (Document, lopdf::ObjectId) {
        let mut doc = Document::with_version("1.5");
        let image = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![0, 255],
        ));
        let content = doc.add_object(Stream::new(Dictionary::new(), content.to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
            "Rotate" => 180,
            "Contents" => content,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => image } },
        });
        (doc, page)
    }

    fn outcome(content: &[u8]) -> Inspected {
        let (doc, page) = one_page(content);
        inspect(&doc, page, &Options::default()).unwrap()
    }

    #[test]
    fn a_single_image_page_is_a_scan_in_display_orientation() {
        let Inspected::Scan(scan) = outcome(b"q 200 0 0 100 0 0 cm /Im0 Do Q") else {
            panic!("not a scan");
        };
        assert_eq!(scan.rgb, [255, 255, 255, 0, 0, 0]);
        // The displayed top left is the stored bottom right.
        let p = scan.to_user_space(crate::Point { x: 0.0, y: 0.0 });
        assert_eq!((p.x, p.y), (200.0, 0.0));
    }

    #[test]
    fn pages_with_text_or_other_drawing_are_left_alone() {
        let text = outcome(b"BT (a) Tj ET");
        assert!(matches!(text, Inspected::Skip(PageOutcome::HasText)));
        for content in [
            &b"q 200 0 0 100 0 0 cm /Im0 Do Q 0 0 10 10 re f"[..],
            b"/Im0 Do /Im0 Do",
            b"q 0 100 -200 0 200 0 cm /Im0 Do Q",
            b"q 400 0 0 100 0 0 cm /Im0 Do Q",
            b"",
        ] {
            assert!(matches!(
                outcome(content),
                Inspected::Skip(PageOutcome::Unsupported(_))
            ));
        }
    }

    #[test]
    fn supplementary_characters_map_to_utf16_pairs() {
        let ids = [('𠮟', 1), ('a', 2)].into_iter().collect();
        let cmap = to_unicode(&ids);
        assert!(cmap.contains("<0001> <D842DF9F>"));
        assert!(cmap.contains("<0002> <0061>"));
    }

    #[test]
    fn font_tables_are_aligned_and_inside_the_file() {
        let font = glyphless_font();
        assert_eq!(font.len() % 4, 0);
        for i in 0..6 {
            let entry = &font[12 + i * 16..28 + i * 16];
            let word = |at: usize| u32::from_be_bytes(entry[at..at + 4].try_into().unwrap());
            assert!(word(8) % 4 == 0 && (word(8) + word(12)) as usize <= font.len());
        }
    }

    #[test]
    fn stored_text_is_read_and_garbage_is_reported() {
        assert!(!mostly_unmapped("安全データシート 1/9"));
        assert!(mostly_unmapped("安全\u{fffd}\u{fffd}シート"));
    }
}

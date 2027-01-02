//! One entry point for a whole document: an image or a PDF. Stored PDF text
//! is used where it can be trusted, and the other pages are recognized.

use serde::Serialize;

use crate::pdf::{page_images, stored_pages, TextStatus};
use crate::{Engine, Error, Options, Page};

/// Version of [`Intake::to_json`] and [`Intake::to_jsonl`].
pub const INTAKE_VERSION: &str = "1.0";

/// Where the text of a page came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSource {
    /// Text stored in the PDF.
    Stored,
    /// Recognized by a model.
    Ocr,
    /// The page could not be read. See [`IntakePage::warning`].
    None,
}

/// One page of a document.
#[derive(Clone, Debug, Serialize)]
pub struct IntakePage {
    pub page_number: u32,
    pub source: TextSource,
    pub text: String,
    /// Why the text is missing or should be checked.
    pub warning: Option<String>,
    /// Lines and positions, for recognized pages only.
    pub page: Option<Page>,
    /// Stored text with its positions. Not part of the JSON.
    #[serde(skip)]
    pub stored: Vec<mojifolia_forms::Piece>,
}

/// Every page of a document, including those that could not be read.
#[derive(Clone, Debug, Serialize)]
pub struct Intake {
    pub version: &'static str,
    pub pages: Vec<IntakePage>,
}

impl Intake {
    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string(self).map_err(|e| Error::InvalidDocument(e.to_string()))
    }

    /// One JSON object per page and line, each with the `version`.
    pub fn to_jsonl(&self) -> Result<String, Error> {
        #[derive(Serialize)]
        struct Row<'a> {
            version: &'static str,
            #[serde(flatten)]
            page: &'a IntakePage,
        }
        let mut out = String::new();
        for page in &self.pages {
            let row = Row {
                version: self.version,
                page,
            };
            out +=
                &serde_json::to_string(&row).map_err(|e| Error::InvalidDocument(e.to_string()))?;
            out.push('\n');
        }
        Ok(out)
    }

    /// Page texts separated by a form feed.
    pub fn plain_text(&self) -> String {
        let pages: Vec<&str> = self.pages.iter().map(|p| p.text.as_str()).collect();
        pages.join("\n\u{c}\n")
    }

    /// The text with its positions, for [`mojifolia_forms`] templates and
    /// invoices. A page whose stored text has no positions is left out.
    pub fn form_document(&self) -> mojifolia_forms::Document {
        let pieces = self.pages.iter().flat_map(|p| match &p.page {
            Some(page) => page.form_pieces(),
            None => p.stored.clone(),
        });
        mojifolia_forms::Document::from_pieces(pieces.collect())
    }

    /// Split the text into the sections of a safety data sheet.
    pub fn sds(&self) -> crate::sds::Sds {
        crate::sds::Sds::from_pages(self.pages.iter().map(|p| (p.page_number, p.text.as_str())))
    }
}

fn ocr_page(number: u32, mut page: Page) -> IntakePage {
    page.page_number = number;
    IntakePage {
        page_number: number,
        source: TextSource::Ocr,
        text: page.plain_text(),
        warning: (page.status != crate::PageStatus::Ok && page.status != crate::PageStatus::Blank)
            .then(|| "some lines were not recognized".into()),
        page: Some(page),
        stored: Vec::new(),
    }
}

const NO_ENGINE: &str = "needs recognition, but no model was given";

/// Read a PNG, JPEG, WebP or PDF document. `engine` may be `None` to read
/// only the stored text of a PDF.
///
/// In a PDF, a page with reliable stored text is not recognized. A page
/// without it is recognized if it consists of one image. A page that cannot be
/// recognized stays in the result with a warning, keeping any stored text.
///
/// ```no_run
/// # extern crate mojifolia_core as mojifolia;
/// use mojifolia::{read_document, Options};
///
/// let document = read_document(None, &std::fs::read("sds.pdf")?, &Options::default())?;
/// println!("{}", document.sds().to_json()?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn read_document(
    engine: Option<&Engine>,
    bytes: &[u8],
    options: &Options,
) -> Result<Intake, Error> {
    let pages = if bytes.starts_with(b"%PDF") {
        read_pdf(engine, bytes, options)?
    } else {
        let engine = engine
            .ok_or_else(|| Error::InvalidOptions("an image needs recognition models".into()))?;
        vec![ocr_page(1, engine.recognize_bytes(bytes, options)?)]
    };
    Ok(Intake {
        version: INTAKE_VERSION,
        pages,
    })
}

fn read_pdf(
    engine: Option<&Engine>,
    pdf: &[u8],
    options: &Options,
) -> Result<Vec<IntakePage>, Error> {
    let mut pages = Vec::new();
    let mut wanted = Vec::new();
    for (stored, lines) in stored_pages(pdf, options.limits)? {
        let text = stored.text;
        let pieces = lines.map_or_else(Vec::new, |l| l.pieces);
        let warning = match stored.status {
            TextStatus::Text => None,
            TextStatus::Empty => Some("the page stores no text".into()),
            TextStatus::Unreliable => Some("the stored text may be wrong".into()),
        };
        if warning.is_some() {
            wanted.push(stored.page_number);
        }
        pages.push(IntakePage {
            page_number: stored.page_number,
            source: if text.is_empty() {
                TextSource::None
            } else {
                TextSource::Stored
            },
            text,
            warning,
            page: None,
            stored: pieces,
        });
    }
    if wanted.is_empty() {
        return Ok(pages);
    }
    page_images(pdf, options, &wanted, |number, image| {
        let Some(slot) = pages.iter_mut().find(|p| p.page_number == number) else {
            return Ok(());
        };
        let why = match (image, engine) {
            (Ok((width, height, rgb)), Some(engine)) => {
                *slot = ocr_page(number, engine.recognize_rgb(width, height, rgb, options)?);
                return Ok(());
            }
            (Ok(_), None) => NO_ENGINE,
            (Err(why), _) => why,
        };
        let note = slot.warning.take().unwrap_or_default();
        slot.warning = Some(format!("{note}; {why}"));
        Ok(())
    })?;
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use lopdf::{dictionary, Document, Object, Stream};

    use super::{read_document, TextSource};
    use crate::Options;

    /// A page that stores text, then a scanned page.
    fn mixed() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let image = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![0, 255],
        ));
        let kids: Vec<Object> = [
            &b"BT /F1 12 Tf 10 50 Td (1. Identification) Tj ET"[..],
            b"q 200 0 0 100 0 0 cm /Im0 Do Q",
        ]
        .iter()
        .map(|content| {
            let content = doc.add_object(Stream::new(dictionary! {}, content.to_vec()));
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
                "Contents" => content,
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => font },
                    "XObject" => dictionary! { "Im0" => image },
                },
            })
            .into()
        })
        .collect();
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn without_models_stored_text_is_read_and_scans_are_reported() {
        let read = read_document(None, &mixed(), &Options::default()).unwrap();
        assert_eq!(read.pages.len(), 2);
        assert_eq!(read.pages[0].source, TextSource::Stored);
        assert_eq!(read.pages[0].text, "1. Identification");
        assert_eq!(read.pages[1].source, TextSource::None);
        assert!(read.pages[1]
            .warning
            .as_deref()
            .unwrap()
            .contains("no model"));
        assert_eq!(read.to_jsonl().unwrap().lines().count(), 2);
        assert_eq!(read.sds().sections.len(), 1);
    }

    #[test]
    fn text_stored_as_utf_16() {
        let mut doc = Document::load_mem(&mixed()).unwrap();
        for object in doc.objects.values_mut() {
            match object {
                Object::Dictionary(d) if d.has(b"BaseFont") => {
                    d.set("Subtype", "Type0");
                    d.set("Encoding", "UniJIS-UTF16-H");
                }
                Object::Stream(s) if s.content.starts_with(b"BT") => {
                    // A small note mark, then its amount.
                    s.set_plain_content(
                        b"BT /F1 6 Tf 10 50 Td <203BFF11> Tj ET \
                          BT /F1 9 Tf 22 50 Td <003300390036> Tj ET"
                            .to_vec(),
                    );
                }
                _ => {}
            }
        }
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        let read = read_document(None, &pdf, &Options::default()).unwrap();
        assert_eq!(read.pages[0].source, TextSource::Stored);
        assert_eq!(read.pages[0].text, "※１ 396");
        assert_eq!(read.pages[0].warning, None);
    }

    /// The pages of `mixed` with the font and the content of the first changed.
    fn with_font(change: impl Fn(&mut lopdf::Dictionary), cmap: &[u8], content: &[u8]) -> Vec<u8> {
        let mut doc = Document::load_mem(&mixed()).unwrap();
        let cmap = doc.add_object(Stream::new(dictionary! {}, cmap.to_vec()));
        for object in doc.objects.values_mut() {
            match object {
                Object::Dictionary(d) if d.has(b"BaseFont") => {
                    d.set("ToUnicode", cmap);
                    change(d);
                }
                Object::Stream(s) if s.content.starts_with(b"BT") => {
                    s.set_plain_content(content.to_vec());
                }
                _ => {}
            }
        }
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        pdf
    }

    fn first_page(pdf: &[u8]) -> super::IntakePage {
        let mut read = read_document(None, pdf, &Options::default()).unwrap();
        read.pages.remove(0)
    }

    #[test]
    fn the_unicode_map_of_a_font_decides_over_its_encoding() {
        // Written without line ends between the entries, and for codes that
        // the encoding of the font would read as other letters.
        let cmap = b"1 begincodespacerange<00><FF>endcodespacerange \
                     2 beginbfchar<41><5B89><42><5168>endbfchar";
        let pdf = with_font(|_| {}, cmap, b"BT /F1 12 Tf 10 50 Td (AB1) Tj ET");
        let page = first_page(&pdf);
        assert_eq!((page.text.as_str(), page.warning), ("安全1", None));
        let text = crate::pdf::extract_text(&pdf, Options::default().limits).unwrap();
        assert_eq!(text[0].text, "安全1");
    }

    #[test]
    fn codes_without_a_meaning_are_not_given_as_text() {
        let composite = |d: &mut lopdf::Dictionary| {
            d.set("Subtype", "Type0");
            d.set("Encoding", "Identity-H");
            d.remove(b"ToUnicode");
        };
        let pdf = with_font(composite, b"", b"BT /F1 12 Tf 10 50 Td <00410042> Tj ET");
        let page = first_page(&pdf);
        assert_eq!(page.text, "\u{fffd}\u{fffd}");
        assert!(page.warning.unwrap().contains("may be wrong"));
    }

    #[test]
    fn a_font_set_inside_saved_state_ends_with_it() {
        let pdf = with_font(
            |_| {},
            b"1 beginbfchar <41> <5B89> endbfchar",
            b"/F1 12 Tf q /F9 12 Tf Q BT 10 50 Td (A) Tj ET",
        );
        assert_eq!(first_page(&pdf).text, "安");
    }

    #[test]
    fn columns_of_one_string_stay_apart_and_bold_is_read_once() {
        let widths = |d: &mut lopdf::Dictionary| {
            d.remove(b"ToUnicode");
            d.set("FirstChar", 32);
            d.set("Widths", vec![Object::Integer(500); 95]);
        };
        let content = b"BT /F1 12 Tf 10 50 Td [(10-) -30 (30) -4000 (74-98-6)] TJ ET \
                        BT /F1 12 Tf 10 20 Td (Bold) Tj ET BT /F1 12 Tf 10.3 20 Td (Bold) Tj ET";
        let pdf = with_font(widths, b"", content);
        assert_eq!(first_page(&pdf).text, "10-30 74-98-6\nBold");
    }

    #[test]
    fn data_after_the_end_of_a_pdf_is_ignored() {
        for tail in [&[0_u8; 1800][..], &b"<html>error</html>\n".repeat(90)] {
            let mut pdf = mixed();
            pdf.extend_from_slice(tail);
            assert_eq!(first_page(&pdf).text, "1. Identification");
        }
    }

    #[test]
    fn an_image_needs_models() {
        assert!(read_document(None, b"\x89PNG", &Options::default()).is_err());
    }
}

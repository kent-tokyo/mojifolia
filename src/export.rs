//! hOCR, ALTO XML, Tesseract-style TSV and PAGE XML.
//!
//! These formats carry less than the JSON output; `docs/formats.md` lists what
//! each one loses. Lines are written in reading order, unrecognized lines
//! included. Words are the space-separated parts of a line.

use std::fmt::Write;

use crate::{Direction, Error, Language, Line, Page, Quad};

/// A space-separated part of a line.
struct Word<'a> {
    text: &'a str,
    rect: Rect,
    /// Between 0 and 1.
    confidence: Option<f32>,
}

/// Whole pixels inside the page.
#[derive(Clone, Copy)]
struct Rect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Rect {
    fn width(&self) -> u32 {
        self.right - self.left
    }
    fn height(&self) -> u32 {
        self.bottom - self.top
    }
}

impl Page {
    /// hOCR 1.2. `image` is the file name to record, or empty.
    pub fn to_hocr(&self, image: &str) -> Result<String, Error> {
        self.validate()?;
        let page = self.rect_all();
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\"\n    \
             \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\">\n <head>\n  <title></title>\n  \
             <meta http-equiv=\"Content-Type\" content=\"text/html;charset=utf-8\"/>\n",
        );
        let _ = writeln!(
            out,
            "  <meta name=\"ocr-system\" content=\"mojifolia {}\"/>",
            env!("CARGO_PKG_VERSION")
        );
        out.push_str(
            "  <meta name=\"ocr-capabilities\" content=\"ocr_page ocr_carea ocr_par \
             ocr_line ocrx_word\"/>\n </head>\n <body>\n",
        );
        let image = if image.is_empty() {
            String::new()
        } else {
            format!("image \"{}\"; ", image.replace(['"', ';'], "_"))
        };
        let _ = writeln!(
            out,
            "  <div class=\"ocr_page\" id=\"page_1\" title=\"{}{}; ppageno {}\">",
            escape(&image),
            bbox(page),
            self.page_number - 1
        );
        if !self.lines.is_empty() {
            let area = self.text_area();
            let _ = writeln!(
                out,
                "   <div class=\"ocr_carea\" id=\"block_1_1\" title=\"{0}\">\n    \
                 <p class=\"ocr_par\" id=\"par_1_1\" title=\"{0}\">",
                bbox(area)
            );
            let mut word_number = 0;
            for (i, line) in self.ordered().into_iter().enumerate() {
                let mut title = bbox(self.rect(&line.quad));
                if line.direction == Direction::Vertical {
                    title.push_str("; x_direction vertical");
                }
                let _ = write!(
                    out,
                    "     <span class=\"ocr_line\" id=\"line_1_{}\"{} title=\"{title}\">",
                    i + 1,
                    language_attribute(" lang", line.language),
                );
                for (k, word) in self.words(line).into_iter().enumerate() {
                    word_number += 1;
                    let mut title = bbox(word.rect);
                    if let Some(c) = word.confidence {
                        let _ = write!(title, "; x_wconf {}", (c * 100.0).round());
                    }
                    let space = if k == 0 { "" } else { " " };
                    let _ = write!(
                        out,
                        "{space}<span class=\"ocrx_word\" id=\"word_1_{word_number}\" \
                         title=\"{title}\">{}</span>",
                        escape(word.text)
                    );
                }
                out.push_str("</span>\n");
            }
            out.push_str("    </p>\n   </div>\n");
        }
        out.push_str("  </div>\n </body>\n</html>\n");
        Ok(out)
    }

    /// ALTO 4.4. `image` is the file name to record, or empty.
    pub fn to_alto(&self, image: &str) -> Result<String, Error> {
        self.validate()?;
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <alto xmlns=\"http://www.loc.gov/standards/alto/ns-v4#\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:schemaLocation=\"http://www.loc.gov/standards/alto/ns-v4# \
             http://www.loc.gov/standards/alto/v4/alto-4-4.xsd\">\n \
             <Description>\n  <MeasurementUnit>pixel</MeasurementUnit>\n",
        );
        if !image.is_empty() {
            let _ = writeln!(
                out,
                "  <sourceImageInformation><fileName>{}</fileName></sourceImageInformation>",
                escape(image)
            );
        }
        let _ = writeln!(
            out,
            "  <Processing ID=\"ocr\"><processingSoftware><softwareName>mojifolia</softwareName>\
             <softwareVersion>{}</softwareVersion></processingSoftware></Processing>",
            env!("CARGO_PKG_VERSION")
        );
        let (w, h) = (self.width, self.height);
        let _ = writeln!(
            out,
            " </Description>\n <Layout>\n  <Page ID=\"page_{n}\" PHYSICAL_IMG_NR=\"{n}\" \
             WIDTH=\"{w}\" HEIGHT=\"{h}\">\n   <PrintSpace HPOS=\"0\" VPOS=\"0\" \
             WIDTH=\"{w}\" HEIGHT=\"{h}\">",
            n = self.page_number
        );
        if !self.lines.is_empty() {
            let _ = writeln!(
                out,
                "    <TextBlock ID=\"block_1\" {}>",
                alto_box(self.text_area())
            );
            for (i, line) in self.ordered().into_iter().enumerate() {
                let i = i + 1;
                let _ = writeln!(
                    out,
                    "     <TextLine ID=\"line_{i}\" {}{}>\n      \
                     <Shape><Polygon POINTS=\"{}\"/></Shape>",
                    alto_box(self.rect(&line.quad)),
                    language_attribute(" LANG", line.language),
                    self.points(&line.quad)
                );
                let words = self.words(line);
                // A TextLine needs a String, also when nothing was read.
                if words.is_empty() {
                    let _ = writeln!(
                        out,
                        "      <String CONTENT=\"\" {}/>",
                        alto_box(self.rect(&line.quad))
                    );
                }
                for (k, word) in words.iter().enumerate() {
                    if k > 0 {
                        out.push_str("      <SP/>\n");
                    }
                    let confidence = word
                        .confidence
                        .map(|c| format!(" WC=\"{c:.4}\""))
                        .unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "      <String CONTENT=\"{}\" {}{confidence}/>",
                        escape(word.text),
                        alto_box(word.rect)
                    );
                }
                out.push_str("     </TextLine>\n");
            }
            out.push_str("    </TextBlock>\n");
        }
        out.push_str("   </PrintSpace>\n  </Page>\n </Layout>\n</alto>\n");
        Ok(out)
    }

    /// TSV with the columns and levels of `tesseract ... tsv`.
    pub fn to_tsv(&self) -> Result<String, Error> {
        self.validate()?;
        let mut out = String::from(
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\t\
             left\ttop\twidth\theight\tconf\ttext\n",
        );
        let p = self.page_number;
        let mut row = |level: u8, ids: [usize; 4], r: Rect, conf: Option<f32>, text: &str| {
            let [block, par, line, word] = ids;
            let conf = conf.map_or("-1".into(), |c| format!("{:.6}", c * 100.0));
            let text = text.replace(['\t', '\r', '\n'], " ");
            let _ = writeln!(
                out,
                "{level}\t{p}\t{block}\t{par}\t{line}\t{word}\t{}\t{}\t{}\t{}\t{conf}\t{text}",
                r.left,
                r.top,
                r.width(),
                r.height()
            );
        };
        row(1, [0; 4], self.rect_all(), None, "");
        if !self.lines.is_empty() {
            let area = self.text_area();
            row(2, [1, 0, 0, 0], area, None, "");
            row(3, [1, 1, 0, 0], area, None, "");
            for (i, line) in self.ordered().into_iter().enumerate() {
                row(4, [1, 1, i + 1, 0], self.rect(&line.quad), None, "");
                for (k, word) in self.words(line).into_iter().enumerate() {
                    row(
                        5,
                        [1, 1, i + 1, k + 1],
                        word.rect,
                        word.confidence,
                        word.text,
                    );
                }
            }
        }
        Ok(out)
    }

    /// PAGE XML 2019-07-15. `image` is the image file name, which the format
    /// requires. The two dates it also requires are fixed at 1970-01-01, so
    /// that the same page always gives the same output.
    pub fn to_page_xml(&self, image: &str) -> Result<String, Error> {
        self.validate()?;
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <PcGts xmlns=\"http://schema.primaresearch.org/PAGE/gts/pagecontent/2019-07-15\" \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:schemaLocation=\"http://schema.primaresearch.org/PAGE/gts/pagecontent/2019-07-15 \
             http://schema.primaresearch.org/PAGE/gts/pagecontent/2019-07-15/pagecontent.xsd\">\n",
        );
        let _ = writeln!(
            out,
            " <Metadata>\n  <Creator>mojifolia {}</Creator>\n  \
             <Created>1970-01-01T00:00:00</Created>\n  \
             <LastChange>1970-01-01T00:00:00</LastChange>\n </Metadata>",
            env!("CARGO_PKG_VERSION")
        );
        let _ = writeln!(
            out,
            " <Page imageFilename=\"{}\" imageWidth=\"{}\" imageHeight=\"{}\">",
            escape(image),
            self.width,
            self.height
        );
        if !self.lines.is_empty() {
            let area = self.text_area();
            let corners = Quad::from_rect(
                area.left.into(),
                area.top.into(),
                area.width().into(),
                area.height().into(),
            );
            let _ = writeln!(
                out,
                "  <TextRegion id=\"r1\">\n   <Coords points=\"{}\"/>",
                self.points(&corners)
            );
            for (i, line) in self.ordered().into_iter().enumerate() {
                let direction = match line.direction {
                    Direction::Vertical => " readingDirection=\"top-to-bottom\"",
                    Direction::Horizontal => "",
                };
                let language = match line.language {
                    Language::Ja => " primaryLanguage=\"Japanese\"",
                    Language::ZhHans | Language::ZhHant => " primaryLanguage=\"Chinese\"",
                    Language::Ko => " primaryLanguage=\"Korean\"",
                    Language::Auto | Language::Undetermined => "",
                };
                let _ = writeln!(
                    out,
                    "   <TextLine id=\"l{}\"{language}{direction}>\n    <Coords points=\"{}\"/>",
                    i + 1,
                    self.points(&line.quad)
                );
                for (k, word) in self.words(line).into_iter().enumerate() {
                    let r = word.rect;
                    let _ = writeln!(
                        out,
                        "    <Word id=\"l{}w{}\">\n     \
                         <Coords points=\"{l},{t} {r},{t} {r},{b} {l},{b}\"/>\n     \
                         <TextEquiv{}><Unicode>{}</Unicode></TextEquiv>\n    </Word>",
                        i + 1,
                        k + 1,
                        confidence_attribute(word.confidence),
                        escape(word.text),
                        l = r.left,
                        t = r.top,
                        r = r.right,
                        b = r.bottom,
                    );
                }
                let _ = writeln!(
                    out,
                    "    <TextEquiv{}><Unicode>{}</Unicode></TextEquiv>\n   </TextLine>",
                    confidence_attribute(line.score.as_ref().map(|s| unit(s.value))),
                    escape(&line.text)
                );
            }
            let _ = writeln!(
                out,
                "   <TextEquiv><Unicode>{}</Unicode></TextEquiv>\n  </TextRegion>",
                escape(&self.plain_text())
            );
        }
        out.push_str(" </Page>\n</PcGts>\n");
        Ok(out)
    }

    fn ordered(&self) -> Vec<&Line> {
        let mut lines: Vec<&Line> = self.lines.iter().collect();
        lines.sort_by_key(|l| l.reading_order);
        lines
    }

    fn rect_all(&self) -> Rect {
        Rect {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    /// Bounds of a quad, clipped to the page.
    fn rect(&self, quad: &Quad) -> Rect {
        let (l, t, r, b) = quad.bounds();
        let clip = |v: f64, max: u32| v.clamp(0.0, f64::from(max)) as u32;
        Rect {
            left: clip(l.floor(), self.width),
            top: clip(t.floor(), self.height),
            right: clip(r.ceil(), self.width),
            bottom: clip(b.ceil(), self.height),
        }
    }

    /// Bounds of all lines.
    fn text_area(&self) -> Rect {
        self.lines
            .iter()
            .map(|l| self.rect(&l.quad))
            .reduce(union)
            .unwrap_or_else(|| self.rect_all())
    }

    /// `x,y` pairs of the four corners, clipped to the page.
    fn points(&self, quad: &Quad) -> String {
        let clip = |v: f64, max: u32| v.round().clamp(0.0, f64::from(max)) as u32;
        quad.0
            .map(|p| format!("{},{}", clip(p.x, self.width), clip(p.y, self.height)))
            .join(" ")
    }

    /// A word covers the characters it holds. Without character positions it
    /// gets the box of its line: no position is made up.
    fn words<'a>(&self, line: &'a Line) -> Vec<Word<'a>> {
        let score = line.score.as_ref().map(|s| unit(s.value));
        line.text
            .split_whitespace()
            .map(|text| {
                // `text` is a slice of `line.text`.
                let start = text.as_ptr() as usize - line.text.as_ptr() as usize;
                let end = start + text.len();
                let chars = || {
                    line.chars
                        .iter()
                        .filter(|c| c.start >= start && c.end <= end)
                };
                let rect = chars()
                    .map(|c| self.rect(&c.quad))
                    .reduce(union)
                    .unwrap_or_else(|| self.rect(&line.quad));
                let scores: Vec<f32> = chars().filter_map(|c| c.score).collect();
                let confidence = if scores.is_empty() {
                    score
                } else {
                    Some(unit(scores.iter().sum::<f32>() / scores.len() as f32))
                };
                Word {
                    text,
                    rect,
                    confidence,
                }
            })
            .collect()
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn bbox(r: Rect) -> String {
    format!("bbox {} {} {} {}", r.left, r.top, r.right, r.bottom)
}

fn alto_box(r: Rect) -> String {
    format!(
        "HPOS=\"{}\" VPOS=\"{}\" WIDTH=\"{}\" HEIGHT=\"{}\"",
        r.left,
        r.top,
        r.width(),
        r.height()
    )
}

fn language_attribute(name: &str, language: Language) -> String {
    match language {
        Language::Auto | Language::Undetermined => String::new(),
        l => format!("{name}=\"{}\"", l.code()),
    }
}

fn confidence_attribute(confidence: Option<f32>) -> String {
    confidence
        .map(|c| format!(" conf=\"{c:.4}\""))
        .unwrap_or_default()
}

/// Escape for XML text and attributes. Characters that XML 1.0 forbids become
/// U+FFFD.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => {
                let _ = write!(out, "&#{};", c as u32);
            }
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

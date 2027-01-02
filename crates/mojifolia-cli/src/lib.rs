//! The command line tool of mojifolia, as a library.
//!
//! Most users want the [`mojifolia`](https://crates.io/crates/mojifolia) crate:
//! `cargo install mojifolia` installs the command.

use std::io::{Read, Write};
use std::process::ExitCode;

use mojifolia_core::{Engine, Error, Language, Limits, Options};

mod fetch;
mod lookup;

const USAGE: &str = "usage: mojifolia recognize <image> --models <manifest.toml> \
[--lang ja|zh-Hans|zh-Hant|ko|auto] [--format text|json|csv|hocr|alto|tsv|page] [--text all|body|annotated] \
[--orient] [--deskew] [--tables] [--review] [--max-side <pixels>]\n       mojifolia detect <image> --models <manifest.toml> [--format json|tsv] [--orient] [--max-side <pixels>] [--region <left,top,width,height>]\n       mojifolia pdf <input.pdf | image>... --models <manifest.toml> --output <out.pdf> [--lang ...] [--dpi 150]\n       mojifolia pdf-text <input.pdf>\n       mojifolia read <image | input.pdf> [--models <manifest.toml>] [--format text|json|jsonl] [--sds | --invoice | --tax-invoice | --trade | --form <template.toml> | --jp-pint <parties.json>] [--lang ...]\n       mojifolia fetch-models <manifest.toml>...\n       mojifolia lookup <registration number> [--day YYYY-MM-DD]";

struct Args {
    image: String,
    /// The `pdf-text` command, which needs no model.
    stored_text: bool,
    /// The `detect` command.
    detect: bool,
    max_side: Option<u32>,
    region: Option<[u32; 4]>,
    /// The `read` command.
    document: Option<Extract>,
    /// Set for the `pdf` command.
    pdf: Option<PdfArgs>,
    models: String,
    language: Language,
    format: Format,
    text: Text,
    tables: bool,
    review: bool,
    orientation: bool,
    deskew: bool,
}

/// What `read` takes out of a document.
#[derive(Clone, PartialEq)]
enum Extract {
    Text,
    Sds,
    Invoice,
    /// A template file.
    Form(String),
    TaxInvoice,
    Trade,
    /// A file with what the invoice does not show.
    JpPint(String),
}

struct PdfArgs {
    more: Vec<String>,
    output: String,
    dpi: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Text,
    Json,
    Jsonl,
    Csv,
    Hocr,
    Alto,
    Tsv,
    Page,
}

#[derive(Clone, Copy)]
enum Text {
    All,
    Body,
    Annotated,
}

fn parse() -> Result<Option<Args>, String> {
    use lexopt::prelude::*;
    let mut parser = lexopt::Parser::from_env();
    let (mut command, mut image, mut models) = (None, None, None);
    let mut language = Language::Auto;
    let mut more = Vec::new();
    let (mut output, mut dpi) = (None, 150.0);
    let mut format = None;
    let mut max_side = None;
    let mut region = None;
    let (mut tables, mut review) = (false, false);
    let mut extract = Vec::new();
    let mut text_mode = Text::All;
    let mut text_mode_given = false;
    let (mut orientation, mut deskew) = (false, false);
    let text = |p: &mut lexopt::Parser| -> Result<String, String> {
        p.value()
            .and_then(|v| v.string())
            .map_err(|e| e.to_string())
    };
    while let Some(arg) = parser.next().map_err(|e| e.to_string())? {
        match arg {
            Short('h') | Long("help") => return Ok(None),
            Long("output") => output = Some(text(&mut parser)?),
            Long("dpi") => {
                dpi = text(&mut parser)?
                    .parse()
                    .map_err(|_| "--dpi is a number")?;
            }
            Long("max-side") => {
                max_side = Some(
                    text(&mut parser)?
                        .parse()
                        .ok()
                        .filter(|&n: &u32| n > 0)
                        .ok_or("--max-side is a number of pixels")?,
                );
            }
            Long("region") => {
                let value = text(&mut parser)?;
                let numbers: Option<Vec<u32>> =
                    value.split(',').map(|n| n.trim().parse().ok()).collect();
                region = Some(
                    numbers
                        .and_then(|n| <[u32; 4]>::try_from(n).ok())
                        .ok_or("--region is left,top,width,height in pixels")?,
                );
            }
            Long("models") => models = Some(text(&mut parser)?),
            Long("lang") => language = text(&mut parser)?.parse()?,
            Long("orient") => orientation = true,
            Long("deskew") => deskew = true,
            Long("text") => {
                text_mode_given = true;
                text_mode = match text(&mut parser)?.as_str() {
                    "all" => Text::All,
                    "body" => Text::Body,
                    "annotated" => Text::Annotated,
                    _ => return Err("--text is all, body or annotated".into()),
                }
            }
            Long("tables") => tables = true,
            Long("sds") => extract.push(Extract::Sds),
            Long("invoice") => extract.push(Extract::Invoice),
            Long("tax-invoice") => extract.push(Extract::TaxInvoice),
            Long("trade") => extract.push(Extract::Trade),
            Long("jp-pint") => extract.push(Extract::JpPint(text(&mut parser)?)),
            Long("form") => extract.push(Extract::Form(text(&mut parser)?)),
            Long("review") => review = true,
            Long("format") => {
                format = Some(match text(&mut parser)?.as_str() {
                    "json" => Format::Json,
                    "jsonl" => Format::Jsonl,
                    "text" => Format::Text,
                    "csv" => Format::Csv,
                    "hocr" => Format::Hocr,
                    "alto" => Format::Alto,
                    "tsv" => Format::Tsv,
                    "page" => Format::Page,
                    _ => {
                        return Err(
                            "--format is text, json, jsonl, csv, hocr, alto, tsv or page".into(),
                        )
                    }
                })
            }
            Value(v) => {
                let v = v.string().map_err(|_| "argument is not UTF-8")?;
                if command.is_none() {
                    command = Some(v);
                } else if image.is_none() {
                    image = Some(v);
                } else {
                    more.push(v);
                }
            }
            other => return Err(other.unexpected().to_string()),
        }
    }
    if command.as_deref() == Some("pdf-text") {
        if !more.is_empty() || output.is_some() {
            return Err("pdf-text takes one PDF and writes to stdout".into());
        }
        models.get_or_insert_with(String::new);
    }
    let detect = command.as_deref() == Some("detect");
    if detect {
        if !more.is_empty() || output.is_some() {
            return Err("detect takes one image and writes to stdout".into());
        }
        if !matches!(format, None | Some(Format::Json | Format::Tsv)) {
            return Err("detect writes json or tsv".into());
        }
        if tables || review || deskew || text_mode_given || language != Language::Auto {
            return Err(
                "detect takes only --models, --format, --orient, --max-side and --region".into(),
            );
        }
    } else if region.is_some() {
        return Err("--region belongs to 'detect'".into());
    }
    let format = format.unwrap_or(if detect { Format::Json } else { Format::Text });
    let read = command.as_deref() == Some("read");
    if read {
        if !more.is_empty() || output.is_some() {
            return Err("read takes one file and writes to stdout".into());
        }
        if !matches!(format, Format::Text | Format::Json | Format::Jsonl) {
            return Err("read writes text, json or jsonl".into());
        }
        models.get_or_insert_with(String::new);
    } else if !extract.is_empty() || format == Format::Jsonl {
        return Err(
            "--sds, --invoice, --tax-invoice, --trade, --form, --jp-pint and jsonl belong to 'read'".into(),
        );
    }
    if extract.len() > 1 {
        return Err(
            "choose one of --sds, --invoice, --tax-invoice, --trade, --form and --jp-pint".into(),
        );
    }
    let extract = extract.pop().unwrap_or(Extract::Text);
    let pdf = match command.as_deref() {
        Some("pdf-text" | "read" | "detect") => None,
        Some("recognize") if more.is_empty() && output.is_none() => None,
        Some("recognize") => return Err("recognize takes one image and writes to stdout".into()),
        Some("pdf") => Some(PdfArgs {
            more,
            output: output.ok_or("missing --output")?,
            dpi,
        }),
        _ => {
            return Err(
                "expected the 'recognize', 'detect', 'read', 'pdf' or 'pdf-text' command".into(),
            )
        }
    };
    Ok(Some(Args {
        stored_text: command.as_deref() == Some("pdf-text"),
        detect,
        max_side,
        region,
        document: read.then_some(extract),
        image: image.ok_or("missing input path")?,
        pdf,
        models: models.ok_or("missing --models")?,
        language,
        format,
        text: text_mode,
        // CSV output is made of tables.
        tables: tables || format == Format::Csv,
        review,
        orientation,
        deskew,
    }))
}

fn io_error(path: &str) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.into(),
        source,
    }
}

fn read(path: &str) -> Result<Vec<u8>, Error> {
    let limit = Limits::default().max_input_bytes as u64;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(io_error(path))?;
    Ok(bytes)
}

fn write_pdf(args: &Args, pdf: &PdfArgs, options: &Options) -> Result<(), Error> {
    let mut inputs = vec![args.image.as_str()];
    inputs.extend(pdf.more.iter().map(String::as_str));
    // The output is a new file: never write over an input or anything else.
    if std::path::Path::new(&pdf.output).exists() {
        return Err(Error::Io {
            path: pdf.output.clone().into(),
            source: std::io::ErrorKind::AlreadyExists.into(),
        });
    }
    let files = inputs
        .iter()
        .map(|p| read(p))
        .collect::<Result<Vec<_>, _>>()?;
    let engine = Engine::from_manifest(&args.models)?;
    let bytes = match files.as_slice() {
        [one] if one.starts_with(b"%PDF") => {
            let (bytes, outcomes) = mojifolia_core::pdf::add_text_layer(&engine, one, options)?;
            for (i, outcome) in outcomes.iter().enumerate() {
                use mojifolia_core::pdf::PageOutcome;
                match outcome {
                    PageOutcome::Added(page) => {
                        eprintln!("page {}: {} lines", i + 1, page.lines.len())
                    }
                    PageOutcome::HasText => eprintln!("page {}: already has text", i + 1),
                    PageOutcome::Unsupported(why) => {
                        eprintln!("page {}: unsupported, {why}", i + 1)
                    }
                }
            }
            bytes
        }
        _ => mojifolia_core::pdf::images_to_pdf(&engine, &files, options, pdf.dpi)?.0,
    };
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&pdf.output)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(io_error(&pdf.output))
}

/// Pages are separated by a form feed.
fn write_stored_text(bytes: &[u8], limits: Limits) -> Result<(), Error> {
    use mojifolia_core::pdf::TextStatus;
    let pages = mojifolia_core::pdf::extract_text(bytes, limits)?;
    for p in &pages {
        match p.status {
            TextStatus::Text => {}
            TextStatus::Empty => eprintln!("warning: page {}: no text; use OCR", p.page_number),
            TextStatus::Unreliable => eprintln!(
                "warning: page {}: text may be wrong; use OCR",
                p.page_number
            ),
        }
    }
    let text: Vec<&str> = pages.iter().map(|p| p.text.as_str()).collect();
    writeln!(std::io::stdout(), "{}", text.join("\n\u{c}")).map_err(|source| Error::Io {
        path: "<stdout>".into(),
        source,
    })
}

/// The fields and tables of a template.
fn fill(path: &str, document: &mojifolia_forms::Document) -> Result<String, Error> {
    let toml = std::fs::read_to_string(path).map_err(io_error(path))?;
    let template = mojifolia_forms::Template::from_toml(&toml)
        .map_err(|e| Error::InvalidOptions(e.to_string()))?;
    serde_json::to_string(&template.fill(document))
        .map_err(|e| Error::InvalidDocument(e.to_string()))
}

/// The invoice of a document as JP PINT XML.
fn jp_pint(path: &str, document: &mojifolia_forms::Document) -> Result<String, Error> {
    let settings: mojifolia_invoice::PintSettings = serde_json::from_slice(&read(path)?)
        .map_err(|e| Error::InvalidOptions(format!("{path}: {e}")))?;
    mojifolia_invoice::to_jp_pint(&mojifolia_invoice::read(document), &settings).map_err(
        |missing| {
            Error::InvalidDocument(format!(
                "no JP PINT invoice was written: {}",
                missing.join(", ")
            ))
        },
    )
}

/// The `read` command.
fn write_document(
    args: &Args,
    extract: &Extract,
    bytes: &[u8],
    options: &Options,
) -> Result<(), Error> {
    let engine = (!args.models.is_empty())
        .then(|| Engine::from_manifest(&args.models))
        .transpose()?;
    let document = mojifolia_core::read_document(engine.as_ref(), bytes, options)?;
    for p in &document.pages {
        if let Some(warning) = &p.warning {
            eprintln!("warning: page {}: {warning}", p.page_number);
        }
    }
    let output = match (extract, args.format) {
        (Extract::Text, Format::Json) => document.to_json()?,
        (Extract::Text, Format::Jsonl) => document.to_jsonl()?,
        (Extract::Text, _) => document.plain_text(),
        (_, Format::Jsonl) => {
            return Err(Error::InvalidOptions(
                "--sds, --invoice, --tax-invoice, --trade and --form write json".into(),
            ))
        }
        // The rest is only useful as data.
        (Extract::Sds, _) => document.sds().to_json()?,
        (Extract::Invoice, _) => mojifolia_invoice::read(&document.form_document()).to_json(),
        (Extract::TaxInvoice, _) => {
            let read = mojifolia_core::tax_invoice::read(&document.form_document());
            if read.is_none() {
                eprintln!("warning: not a tax invoice this version reads");
            }
            serde_json::to_string(&read).map_err(|e| Error::InvalidDocument(e.to_string()))?
        }
        (Extract::Trade, _) => {
            let read = mojifolia_core::trade::read(&document.form_document());
            if read.is_none() {
                eprintln!("warning: not a trade document this version reads");
            }
            serde_json::to_string(&read).map_err(|e| Error::InvalidDocument(e.to_string()))?
        }
        (Extract::Form(path), _) => fill(path, &document.form_document())?,
        (Extract::JpPint(path), _) => jp_pint(path, &document.form_document())?,
    };
    writeln!(std::io::stdout(), "{}", output.trim_end_matches('\n')).map_err(|source| Error::Io {
        path: "<stdout>".into(),
        source,
    })
}

fn run(args: &Args) -> Result<(), Error> {
    let mut options = Options::default()
        .with_language(args.language)
        .with_orientation(args.orientation)
        .with_deskew(args.deskew)
        .with_tables(args.tables)
        .with_review(args.review);
    if let Some(region) = args.region {
        options = options.with_region(region);
    }
    if let Some(max_side) = args.max_side {
        options = options.with_detection_max_side(max_side);
    }
    if let Some(pdf) = &args.pdf {
        return write_pdf(args, pdf, &options);
    }
    let bytes = read(&args.image)?;
    if args.stored_text {
        return write_stored_text(&bytes, options.limits);
    }
    if let Some(extract) = &args.document {
        return write_document(args, extract, &bytes, &options);
    }
    let engine = Engine::from_manifest(&args.models)?;
    if args.detect {
        let found = engine.detect_bytes(&bytes, &options)?;
        for w in &found.warnings {
            eprintln!("warning: {}: {}", w.code, w.message);
        }
        eprintln!("regions: {}", found.regions.len());
        let output = match args.format {
            Format::Tsv => found.to_tsv(),
            _ => found.to_json()?,
        };
        return writeln!(std::io::stdout(), "{}", output.trim_end_matches('\n')).map_err(
            |source| Error::Io {
                path: "<stdout>".into(),
                source,
            },
        );
    }
    let page = engine.recognize_bytes(&bytes, &options)?;
    for w in &page.warnings {
        eprintln!(
            "warning: {} {}: {}",
            w.line_id.as_deref().unwrap_or("-"),
            w.code,
            w.message
        );
    }
    eprintln!("status: {:?}, lines: {}", page.status, page.lines.len());
    // Only the file name: a full path can reveal a user or folder name.
    let name = std::path::Path::new(&args.image)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let output = match args.format {
        Format::Hocr => page.to_hocr(&name)?,
        Format::Alto => page.to_alto(&name)?,
        Format::Tsv => page.to_tsv()?,
        Format::Page => page.to_page_xml(&name)?,
        Format::Json => page.to_json()?,
        Format::Jsonl => unreachable!("rejected while parsing arguments"),
        // Tables are separated by an empty line.
        Format::Csv => page
            .tables
            .iter()
            .map(|t| t.to_csv())
            .collect::<Vec<_>>()
            .join("\r\n"),
        Format::Text => match args.text {
            Text::All => page.plain_text(),
            Text::Body => page.body_text(),
            Text::Annotated => page.annotated_text(),
        },
    };
    // The XML and TSV writers end their own last line.
    let output = match args.format {
        Format::Hocr | Format::Alto | Format::Tsv | Format::Page => {
            output.strip_suffix('\n').unwrap_or(&output)
        }
        _ => &output,
    };
    writeln!(std::io::stdout(), "{output}").map_err(|source| Error::Io {
        path: "<stdout>".into(),
        source,
    })
}

/// 2 usage, 3 input, 4 model, 5 inference or output.
fn exit_code(error: &Error) -> u8 {
    match error {
        Error::ImageDecode(_) | Error::LimitExceeded { .. } | Error::PdfUnsupported => 3,
        Error::Manifest(_)
        | Error::ModelMissing(_)
        | Error::ChecksumMismatch(_)
        | Error::UnsupportedModel(_)
        | Error::DictionaryMismatch { .. }
        | Error::LanguageUnsupported(_) => 4,
        Error::InvalidOptions(_) => 2,
        Error::Io { .. } => 3,
        _ => 5,
    }
}

/// The `fetch-models` command, which shares no option with the others.
fn fetch_models(manifests: &[String], known: &[(&str, &str)]) -> ExitCode {
    if manifests.is_empty() || manifests.iter().any(|a| a.starts_with('-')) {
        eprintln!("{}", fetch::USAGE);
        return ExitCode::from(2);
    }
    match fetch::run(manifests, known) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(exit_code(&e))
        }
    }
}

/// Run the command with the arguments of the process. `known` holds the file
/// names and texts of the manifests that `fetch-models` writes when they are
/// missing.
pub fn main(known: &[(&str, &str)]) -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if let Some(("fetch-models", manifests)) = args.split_first().map(|(a, b)| (a.as_str(), b)) {
        return fetch_models(manifests, known);
    }
    if let Some(("lookup", rest)) = args.split_first().map(|(a, b)| (a.as_str(), b)) {
        return lookup::run(rest);
    }
    match parse() {
        Ok(None) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Some(args)) => match run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(exit_code(&e))
            }
        },
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

use std::io::{Read, Write};
use std::process::ExitCode;

use mojifolia::{Engine, Error, Language, Limits, Options};

const USAGE: &str = "usage: mojifolia recognize <image> --models <manifest.toml> \
[--lang ja|zh-Hans|zh-Hant|ko|auto] [--format text|json]";

struct Args {
    image: String,
    models: String,
    language: Language,
    json: bool,
}

fn parse() -> Result<Option<Args>, String> {
    use lexopt::prelude::*;
    let mut parser = lexopt::Parser::from_env();
    let (mut command, mut image, mut models) = (None, None, None);
    let mut language = Language::Auto;
    let mut json = false;
    let text = |p: &mut lexopt::Parser| -> Result<String, String> {
        p.value()
            .and_then(|v| v.string())
            .map_err(|e| e.to_string())
    };
    while let Some(arg) = parser.next().map_err(|e| e.to_string())? {
        match arg {
            Short('h') | Long("help") => return Ok(None),
            Long("models") => models = Some(text(&mut parser)?),
            Long("lang") => language = text(&mut parser)?.parse()?,
            Long("format") => {
                json = match text(&mut parser)?.as_str() {
                    "json" => true,
                    "text" => false,
                    _ => return Err("--format is text or json".into()),
                }
            }
            Value(v) => {
                let v = v.string().map_err(|_| "argument is not UTF-8")?;
                if command.is_none() {
                    command = Some(v);
                } else if image.is_none() {
                    image = Some(v);
                } else {
                    return Err("too many arguments".into());
                }
            }
            other => return Err(other.unexpected().to_string()),
        }
    }
    if command.as_deref() != Some("recognize") {
        return Err("expected the 'recognize' command".into());
    }
    Ok(Some(Args {
        image: image.ok_or("missing image path")?,
        models: models.ok_or("missing --models")?,
        language,
        json,
    }))
}

fn run(args: &Args) -> Result<(), Error> {
    let limit = Limits::default().max_input_bytes as u64;
    let mut bytes = Vec::new();
    std::fs::File::open(&args.image)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|source| Error::Io {
            path: args.image.clone().into(),
            source,
        })?;
    let engine = Engine::from_manifest(&args.models)?;
    let page = engine.recognize_bytes(&bytes, &Options::default().with_language(args.language))?;
    for w in &page.warnings {
        eprintln!(
            "warning: {} {}: {}",
            w.line_id.as_deref().unwrap_or("-"),
            w.code,
            w.message
        );
    }
    eprintln!("status: {:?}, lines: {}", page.status, page.lines.len());
    let output = if args.json {
        page.to_json()?
    } else {
        page.plain_text()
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
        Error::Io { .. } => 3,
        _ => 5,
    }
}

fn main() -> ExitCode {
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

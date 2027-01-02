//! `mojifolia-desktop list` and `mojifolia-desktop find <text>`.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use mojifolia_desktop::{
    windows_on_screen, Error, Match, Mode, MojifoliaOcr, Search, Status, TextFinder, TextReader,
};

const USAGE: &str = "\
usage: mojifolia-desktop list
       mojifolia-desktop find <text> [options]

options:
  --window <id>        window id from `list` (default: the window in front)
  --mode <mode>        auto (default), ax or ocr
  --match <match>      exact (default) or contains
  --all                every match, not only the first
  --nfkc               treat full and half width alike
  --models <path>      model manifest (default models/local-v6.toml)
  --timeout-ms <n>     default 1000
  --repeat <n>         search n times and print the times taken";

struct Arguments {
    query: String,
    window: Option<u64>,
    search: Search,
    all: bool,
    models: String,
    repeat: usize,
}

fn arguments(mut words: impl Iterator<Item = String>) -> Result<Arguments, Error> {
    let invalid = || Error::Invalid(USAGE.into());
    let mut out = Arguments {
        query: String::new(),
        window: None,
        search: Search::default(),
        all: false,
        models: "models/local-v6.toml".into(),
        repeat: 0,
    };
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or_else(invalid);
        match word.as_str() {
            "--window" => {
                let id = value()?;
                out.window = Some(
                    match id.strip_prefix("0x") {
                        Some(hex) => u64::from_str_radix(hex, 16),
                        None => id.parse(),
                    }
                    .map_err(|_| invalid())?,
                );
            }
            "--mode" => {
                out.search.mode = match value()?.as_str() {
                    "auto" => Mode::Auto,
                    "ax" | "uia" => Mode::Ax,
                    "ocr" => Mode::Ocr,
                    _ => return Err(invalid()),
                };
            }
            "--match" => {
                out.search.matching = match value()?.as_str() {
                    "exact" => Match::Exact,
                    "contains" => Match::Contains,
                    _ => return Err(invalid()),
                };
            }
            "--all" => out.all = true,
            "--nfkc" => out.search.nfkc = true,
            "--models" => out.models = value()?,
            "--timeout-ms" => {
                out.search.timeout =
                    Duration::from_millis(value()?.parse().map_err(|_| invalid())?);
            }
            "--repeat" => out.repeat = value()?.parse().map_err(|_| invalid())?,
            _ if out.query.is_empty() && !word.starts_with('-') => out.query = word,
            _ => return Err(invalid()),
        }
    }
    if out.query.is_empty() {
        return Err(invalid());
    }
    Ok(out)
}

fn run() -> Result<ExitCode, Error> {
    let mut words = std::env::args().skip(1);
    match words.next().as_deref() {
        Some("list") => {
            for w in windows_on_screen()? {
                println!("{:#x}\t{}\t{}", w.id, w.pid, w.title);
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("find") => find(&arguments(words)?),
        _ => Err(Error::Invalid(USAGE.into())),
    }
}

fn find(args: &Arguments) -> Result<ExitCode, Error> {
    let mut ocr = MojifoliaOcr::new(&args.models);
    let reader: Option<Box<dyn TextReader>> = if args.search.mode == Mode::Ax {
        None
    } else {
        ocr.prepare()?;
        Some(Box::new(ocr))
    };
    let mut finder = match args.window {
        Some(id) => TextFinder::for_window(id, None, reader)?,
        None => TextFinder::frontmost(reader)?,
    };
    let once = |finder: &mut TextFinder| {
        if args.all {
            finder.find_all(&args.query, &args.search)
        } else {
            finder.find(&args.query, &args.search)
        }
    };
    let result = once(&mut finder)?;
    for hit in &result.hits {
        let (x, y, width, height) = hit.rect.whole();
        println!(
            "{x},{y},{width},{height}\t{:?}\t{:?}\t{}",
            hit.kind, hit.source, hit.text
        );
    }
    eprintln!(
        "{:?} in {:.1} ms {}",
        result.status, result.elapsed_ms, result.reason
    );
    if args.repeat > 0 {
        finder.ttl = Duration::ZERO; // look every time
        let mut times = Vec::with_capacity(args.repeat);
        for _ in 0..args.repeat {
            let start = Instant::now();
            once(&mut finder)?;
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let at = |p: usize| times[(times.len() - 1) * p / 100];
        eprintln!(
            "{} runs: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms",
            times.len(),
            at(50),
            at(95),
            at(100)
        );
    }
    Ok(if result.status == Status::Ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    run().unwrap_or_else(|e| {
        eprintln!("{e}");
        ExitCode::from(2)
    })
}

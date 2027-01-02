//! Builds and checks the packages that carry mojifolia to other programs.

mod half_weights;
mod mcpb;
mod web;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};
use toml::{Table, Value};

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

const USAGE: &str = "usage: cargo run --manifest-path tools/xtask/Cargo.toml -- <command>
  web                 build the npm package into web/pkg
  web-files           only its models, notice and package.json
  mcpb [out-dir]      build the MCP bundle of this system (default: out)
  check-mcpb <file>   start the server of a bundle and read two documents";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["web"] => web::build(),
        ["web-files"] => web::files(&root().join("web/pkg")),
        ["mcpb"] => mcpb::build(&root().join("out")),
        ["mcpb", out] => mcpb::build(Path::new(out)),
        ["check-mcpb", file] => mcpb::check(Path::new(file)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The repository.
fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().nth(2).unwrap().to_path_buf()
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|e| format!("{}: {e}", command.get_program().display()))?;
    if !status.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn read_text(path: &Path) -> Result<String> {
    // A checkout on Windows may have changed the line ends.
    Ok(String::from_utf8(read(path)?)?.replace("\r\n", "\n"))
}

/// Write a file and the directories it is in.
fn write(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()).into())
}

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A text entry of a TOML table.
fn text<'a>(table: &'a Table, key: &str) -> Result<&'a str> {
    table
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {key}").into())
}

/// The models of a manifest in the order they are written.
fn models(manifest: &Table) -> Vec<&Table> {
    let single = ["detection", "orientation"]
        .into_iter()
        .filter_map(|name| manifest.get(name));
    let recognizers = manifest.get("recognizers").and_then(Value::as_table);
    single
        .chain(recognizers.into_iter().flat_map(Table::values))
        .filter_map(Value::as_table)
        .collect()
}

/// One line on the origin of each model.
fn credits(models: &[&Table]) -> Result<String> {
    let mut out = String::new();
    for m in models {
        let [id, source, revision, license] =
            ["id", "source", "revision", "license"].map(|key| text(m, key));
        out += &format!(
            "- {}: {} (revision {}), {}\n",
            id?, source?, revision?, license?
        );
    }
    Ok(out)
}

/// The notice before and after its paragraph on the models.
fn notice() -> Result<(String, String)> {
    let notice = read_text(&root().join("NOTICE"))?;
    let (before, rest) = notice
        .split_once("Models are not distributed")
        .ok_or("NOTICE has no paragraph on the models")?;
    let after = rest
        .find("The table of old and new")
        .ok_or("NOTICE has no paragraph on the character forms")?;
    Ok((before.into(), rest[after..].into()))
}

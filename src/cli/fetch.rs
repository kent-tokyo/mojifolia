//! `mojifolia fetch-models`: download the files that a manifest names.
//!
//! The only part of the program that uses the network, and only when asked. It
//! runs the `curl` of the system, because TLS in Rust still needs C or assembly.

use std::path::Path;
use std::process::Command;

use mojifolia::Error;
use sha2::{Digest, Sha256};
use toml::{Table, Value};

pub const USAGE: &str = "usage: mojifolia fetch-models <manifest.toml>...";

/// Written to the given path when it does not exist, by file name.
const MANIFESTS: [(&str, &str); 6] = [
    (
        "local-v6-auto.toml",
        include_str!("../../models/local-v6-auto.toml"),
    ),
    (
        "local-v6-accurate.toml",
        include_str!("../../models/local-v6-accurate.toml"),
    ),
    (
        "local-detect.toml",
        include_str!("../../models/local-detect.toml"),
    ),
    ("local.toml", include_str!("../../models/local.toml")),
    ("local-v6.toml", include_str!("../../models/local-v6.toml")),
    (
        "local-handwriting.toml",
        include_str!("../../models/local-handwriting.toml"),
    ),
];

pub fn run(manifests: &[String]) -> Result<(), Error> {
    for path in manifests {
        let path = Path::new(path);
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let name = path.file_name().unwrap_or_default();
                let (_, text) = MANIFESTS
                    .iter()
                    .find(|(known, _)| name == *known)
                    .ok_or_else(|| Error::ModelMissing(path.into()))?;
                create_parent(path)?;
                std::fs::write(path, text).map_err(io_error(path))?;
                text.to_string()
            }
            Err(e) => return Err(io_error(path)(e)),
        };
        let manifest: Table = text
            .parse()
            .map_err(|e: toml::de::Error| Error::Manifest(e.to_string()))?;
        for model in models(&manifest) {
            fetch(path.parent().unwrap_or(Path::new(".")), model)?;
        }
    }
    Ok(())
}

/// Every table that names a file: `[detection]`, `[fine_detection]`, `[orientation]` and each of
/// `[recognizers]`.
fn models(manifest: &Table) -> impl Iterator<Item = &Table> {
    let single = ["detection", "fine_detection", "orientation"]
        .into_iter()
        .filter_map(|name| manifest.get(name)?.as_table());
    let recognizers = manifest.get("recognizers").and_then(Value::as_table);
    single.chain(
        recognizers
            .into_iter()
            .flat_map(|t| t.values().filter_map(Value::as_table)),
    )
}

fn fetch(base: &Path, model: &Table) -> Result<(), Error> {
    let key = |name: &str| {
        model
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Manifest(format!("missing {name}")))
    };
    let source = key("source")?;
    if !source.starts_with("https://") {
        return Err(Error::Manifest("source is not an https address".into()));
    }
    let revision = key("revision")?;
    let url = |file: &str| format!("{source}/resolve/{revision}/{file}");

    let (path, sha256) = (base.join(key("path")?), key("sha256")?);
    if !present(&path, sha256)? {
        save(&path, &download(&url("inference.onnx"), &path)?, sha256)?;
    }
    if model.contains_key("dict_path") {
        let (path, sha256) = (base.join(key("dict_path")?), key("dict_sha256")?);
        if !present(&path, sha256)? {
            let labels = match model.get("dict_source").and_then(Value::as_str) {
                Some(file) => download(&url(file), &path)?,
                None => character_dict(&download(&url("inference.yml"), &path)?)?.into_bytes(),
            };
            save(&path, &labels, sha256)?;
        }
    }
    Ok(())
}

/// Whether the file is there. One with other content is an error and is kept.
fn present(path: &Path, sha256: &str) -> Result<bool, Error> {
    match std::fs::read(path) {
        Ok(data) => verify(path, &data, sha256).map(|()| true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(path)(e)),
    }
}

fn verify(path: &Path, data: &[u8], sha256: &str) -> Result<(), Error> {
    let actual: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(sha256) {
        return Err(Error::ChecksumMismatch(path.into()));
    }
    eprintln!("{}: OK", path.display());
    Ok(())
}

/// The file gets its name only when it is whole and has the right checksum.
fn save(path: &Path, data: &[u8], sha256: &str) -> Result<(), Error> {
    verify(path, data, sha256)?;
    let part = path.with_extension("part");
    std::fs::write(&part, data)
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(io_error(path))
}

fn download(url: &str, beside: &Path) -> Result<Vec<u8>, Error> {
    create_parent(beside)?;
    let part = beside.with_extension("part");
    eprintln!("{url}");
    // Retries cover rate limits (HTTP 429).
    let status = Command::new("curl")
        .args(["-fL", "--globoff", "--proto", "=https"])
        .args(["--retry", "6", "--retry-delay", "10", "--output"])
        .arg(&part)
        .args(["--url", url])
        .status()
        .map_err(io_error(Path::new("curl")))?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(io_error(Path::new(url))(std::io::Error::other(
            "curl could not download it",
        )));
    }
    let data = std::fs::read(&part).map_err(io_error(&part))?;
    std::fs::remove_file(&part).map_err(io_error(&part))?;
    Ok(data)
}

/// `PostProcess.character_dict` of an `inference.yml`, one label per line. This
/// reads only the forms those files use. `dict_sha256` rejects a wrong result.
fn character_dict(yml: &[u8]) -> Result<String, Error> {
    let bad = || Error::Manifest("no character_dict in inference.yml".into());
    let text = std::str::from_utf8(yml).map_err(|_| bad())?;
    let mut lines = text.split('\n');
    lines
        .find(|line| line.trim() == "character_dict:")
        .ok_or_else(bad)?;
    let mut out = String::new();
    for label in lines.map_while(|line| line.strip_prefix("  - ")) {
        let inside = |quote| label.strip_prefix(quote)?.strip_suffix(quote);
        if let Some(label) = inside('\'') {
            out += &label.replace("''", "'");
        } else if inside('"').is_some() {
            out += &serde_json::from_str::<String>(label).map_err(|_| bad())?;
        } else {
            out += label;
        }
        out.push('\n');
    }
    Ok(out)
}

fn create_parent(path: &Path) -> Result<(), Error> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(io_error(parent))
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.into(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_unquoted_and_not_trimmed() {
        let yml = "PostProcess:\n  character_dict:\n  - a\n  - ''''\n  - '#'\n  - \"\\\\\"\n  - \u{3000}\n  - '\n  - \"\nOther: 1\n  - no\n";
        let labels = character_dict(yml.as_bytes()).unwrap();
        assert_eq!(labels, "a\n'\n#\n\\\n\u{3000}\n'\n\"\n");
        assert!(character_dict(b"Global: {}\n").is_err());
    }

    #[test]
    fn every_known_manifest_lists_its_models() {
        for (name, text) in MANIFESTS {
            let manifest: Table = text.parse().unwrap();
            let recognizers = if name == "local-detect.toml" { 0 } else { 2 };
            let fine = usize::from(name == "local-v6-auto.toml");
            assert_eq!(models(&manifest).count(), 2 + recognizers + fine, "{name}");
        }
    }

    #[test]
    fn a_file_with_other_content_is_kept() {
        let dir = std::env::temp_dir().join(format!("mojifolia-fetch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("m.toml");
        std::fs::write(dir.join("det.onnx"), "mine").unwrap();
        let text = "[detection]\npath = \"det.onnx\"\nsha256 = \"00\"\nsource = \"https://example.com/x\"\nrevision = \"1\"\n";
        std::fs::write(&manifest, text).unwrap();
        let manifest = manifest.to_str().unwrap().to_owned();
        assert!(matches!(run(&[manifest]), Err(Error::ChecksumMismatch(_))));
        assert_eq!(std::fs::read(dir.join("det.onnx")).unwrap(), b"mine");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

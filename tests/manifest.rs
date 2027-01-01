//! Manifest and command line errors. No real model files.
#![cfg(feature = "cli")]

use std::path::PathBuf;
use std::process::Command;

use mojifolia::{Engine, Error};

fn write(name: &str, model_sha: &str, model: Option<&[u8]>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mojifolia-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(bytes) = model {
        std::fs::write(dir.join("det.onnx"), bytes).unwrap();
    }
    let toml = format!(
        "schema_version = 1\n[detection]\nid = \"d\"\npath = \"det.onnx\"\nsha256 = \"{model_sha}\"\n\
         license = \"x\"\nsource = \"x\"\nrevision = \"x\"\nchannel_order = \"bgr\"\n\
         mean = [0.5, 0.5, 0.5]\nstd = [0.5, 0.5, 0.5]\nmax_side = 960\nthreshold = 0.3\n\
         box_threshold = 0.6\nunclip_ratio = 1.5\n[recognizers]\n"
    );
    let path = dir.join("manifest.toml");
    std::fs::write(&path, toml).unwrap();
    path
}

/// SHA-256 of the bytes `not a model`.
const SHA: &str = "708811ccb1510c6d6c6e6379ef09be39bdbb0e7edcf44fefcca21c6228ee6d89";

#[test]
fn missing_and_altered_models_are_reported() {
    let missing = write("missing", SHA, None);
    assert!(matches!(
        Engine::from_manifest(missing),
        Err(Error::ModelMissing(_))
    ));
    let altered = write("altered", &"0".repeat(64), Some(b"not a model"));
    assert!(matches!(
        Engine::from_manifest(altered),
        Err(Error::ChecksumMismatch(_))
    ));
}

#[test]
fn a_missing_recognizer_fails_at_start() {
    let path = write("no-recognizer", SHA, Some(b"not a model"));
    let mut toml = std::fs::read_to_string(&path).unwrap();
    toml.push_str(
        "[recognizers.general]\nid = \"r\"\npath = \"rec.onnx\"\nsha256 = \"0\"\n\
         license = \"x\"\nsource = \"x\"\nrevision = \"x\"\nchannel_order = \"bgr\"\n\
         dict_path = \"dict.txt\"\ndict_sha256 = \"0\"\nheight = 48\nmin_width = 320\n\
         append_space = true\nlanguages = [\"ja\"]\n",
    );
    std::fs::write(&path, toml.replace("[recognizers]\n", "")).unwrap();
    assert!(matches!(
        Engine::from_manifest(path),
        Err(Error::ModelMissing(_))
    ));
}

#[test]
fn files_in_memory_are_checked_like_files_on_disk() {
    let text = std::fs::read_to_string(write("memory", SHA, None)).unwrap();
    let load = |files: &[(&str, &[u8])]| {
        let files = files.iter().map(|(p, b)| (p.into(), b.to_vec()));
        Engine::from_files(&text, files.collect()).err().unwrap()
    };
    assert!(matches!(load(&[]), Error::ModelMissing(_)));
    let altered = load(&[("det.onnx", b"altered")]);
    assert!(matches!(altered, Error::ChecksumMismatch(_)));
    // The right bytes get as far as the model loader.
    let whole = load(&[("det.onnx", b"not a model")]);
    assert!(matches!(whole, Error::UnsupportedModel(_)));
}

#[test]
fn cli_exit_codes_and_streams() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mojifolia"))
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(run(&["bogus"]).status.code(), Some(2));
    assert_eq!(run(&["--help"]).status.code(), Some(0));
    let manifest = write("cli", SHA, None);
    let out = run(&[
        "recognize",
        "Cargo.toml",
        "--models",
        manifest.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

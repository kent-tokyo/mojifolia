//! The npm package: the WebAssembly module and the models.
//!
//! Needs the wasm32-unknown-unknown target, wasm-bindgen 0.2.132 and the models
//! of `models/local-v6.toml`.

use std::path::Path;
use std::process::Command;

use serde_json::json;
use toml::Table;

use crate::{
    credits, half_weights, models, notice, read, read_text, root, run, sha256, text, write, Result,
};

pub fn build() -> Result<()> {
    let web = root().join("web");
    let (pkg, target) = (web.join("pkg"), web.join("target"));
    let relaxed = target.join("relaxed");
    let relaxed_pkg = target.join("relaxed-pkg");
    for dir in [&pkg, &relaxed_pkg] {
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
    }
    module(&target, "+simd128", &pkg)?;
    // A second build for browsers with relaxed SIMD, which is faster.
    module(&relaxed, "+simd128,+relaxed-simd", &relaxed_pkg)?;
    if read(&pkg.join("mojifolia.js"))? != read(&relaxed_pkg.join("mojifolia.js"))? {
        return Err("the two modules need different JavaScript".into());
    }
    std::fs::copy(
        relaxed_pkg.join("mojifolia_bg.wasm"),
        pkg.join("mojifolia_relaxed_bg.wasm"),
    )?;
    for entry in std::fs::read_dir(web.join("js"))? {
        let entry = entry?;
        std::fs::copy(entry.path(), pkg.join(entry.file_name()))?;
    }
    std::fs::copy(web.join("README.md"), pkg.join("README.md"))?;
    for name in ["LICENSE-MIT.txt", "LICENSE-APACHE.txt"] {
        std::fs::copy(root().join(name), pkg.join(name))?;
    }
    files(&pkg)
}

fn module(target: &Path, features: &str, out: &Path) -> Result<()> {
    run(Command::new("cargo")
        .args(["build", "--release", "--locked"])
        .args(["--target", "wasm32-unknown-unknown", "--manifest-path"])
        .arg(root().join("web/Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .env("RUSTFLAGS", format!("-C target-feature={features}")))?;
    run(Command::new("wasm-bindgen")
        .args(["--target", "web", "--remove-name-section"])
        .args(["--out-name", "mojifolia", "--out-dir"])
        .arg(out)
        .arg(target.join("wasm32-unknown-unknown/release/mojifolia_web.wasm")))
}

/// The models with their manifest, the notice and `package.json`.
pub fn files(pkg: &Path) -> Result<()> {
    let source = root().join("models");
    let mut manifest = String::new();
    // Korean and page orientation would add 20 MB to what a visitor downloads.
    let mut skip = false;
    for line in read_text(&source.join("local-v6.toml"))?.split_inclusive('\n') {
        if line.starts_with('[') {
            skip = matches!(line.trim_end(), "[orientation]" | "[recognizers.korean]");
        }
        if !skip {
            manifest += line;
        }
    }
    // Bands keep the memory of detection down, see DetectionSpec::band_pixels.
    manifest = manifest.replace("[detection]\n", "[detection]\nband_pixels = 700000\n");
    let parsed: Table = manifest.parse()?;
    let models = models(&parsed);
    let out = pkg.join("models");
    let mut paths = Vec::new();
    for model in &models {
        let (path, expected) = (text(model, "path")?, text(model, "sha256")?);
        let data = read(&source.join(path))?;
        if sha256(&data) != expected {
            return Err(format!("{path} is not the pinned model").into());
        }
        let data = half_weights::convert(&data)?;
        write(&out.join(path), &data)?;
        manifest = manifest.replace(expected, &sha256(&data));
        paths.push(path);
        if model.contains_key("dict_path") {
            let path = text(model, "dict_path")?;
            write(&out.join(path), read(&source.join(path))?)?;
            paths.push(path);
        }
    }
    write(&out.join("manifest.toml"), &manifest)?;
    write(&out.join("files.json"), format!("{}\n", json!(paths)))?;
    let notice = format!(
        "{}The models in models/ are published by PaddlePaddle and were changed in one way:\n\
         float32 weights are stored as float16. Each dict.txt is the character list taken from\n\
         the model's inference.yml.\n\n{}",
        notice()?.0,
        credits(&models)?
    );
    write(&pkg.join("NOTICE"), notice)?;
    let cargo: Table = read_text(&root().join("web/Cargo.toml"))?.parse()?;
    let package = cargo["package"].as_table().ok_or("no package")?;
    let json = json!({
        "name": "@kent-tokyo/mojifolia",
        "version": text(package, "version")?,
        "description": text(package, "description")?,
        "license": "(MIT OR Apache-2.0) AND Apache-2.0",
        "repository": {"type": "git", "url": "git+https://github.com/kent-tokyo/mojifolia.git"},
        "type": "module",
        "main": "mojifolia.js",
        "types": "mojifolia.d.ts",
        "sideEffects": false,
        "files": ["mojifolia*", "models", "LICENSE-*.txt", "NOTICE"],
    });
    write(
        &pkg.join("package.json"),
        format!("{}\n", serde_json::to_string_pretty(&json)?),
    )
}

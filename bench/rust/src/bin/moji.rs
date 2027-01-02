//! Read pages with one mojifolia engine, for the time per page with the models
//! already loaded (the counterpart of `oar.rs`).
//!
//! moji <manifest.toml> <out dir> <lang=image>...

use std::path::Path;
use std::time::Instant;

use mojifolia::{Engine, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [manifest, out, inputs @ ..] = args.as_slice() else {
        return Err("usage: moji <manifest> <out> <lang=image>...".into());
    };
    let engine = Engine::from_manifest(manifest)?;
    std::fs::create_dir_all(out)?;
    for input in inputs {
        let (lang, path) = input.split_once('=').ok_or("inputs are lang=image")?;
        let options = Options::default().with_language(lang.parse()?);
        let start = Instant::now();
        let image = image::open(path)?.into_rgb8();
        let failed = engine
            .recognize_rgb(image.width(), image.height(), &image, &options)
            .is_err();
        let seconds = start.elapsed().as_secs_f64();
        let name = Path::new(path).file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::write(
            format!("{out}/{name}.json"),
            serde_json::to_string(&serde_json::json!({"seconds": seconds, "failed": failed}))?,
        )?;
    }
    Ok(())
}

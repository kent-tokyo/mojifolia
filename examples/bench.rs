//! Load time, steady-state time per stage and peak memory.
//!
//! cargo run --release --example bench -- <manifest> <lang=image>...
//!
//! Set `RTEN_NUM_THREADS` to fix the thread count.

use std::time::{Duration, Instant};

use mojifolia::{Engine, Options};

const ROUNDS: usize = 3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let manifest = args
        .next()
        .ok_or("usage: bench <manifest> <lang=image>...")?;
    let mut inputs = Vec::new();
    for arg in args {
        let (lang, path) = arg.split_once('=').ok_or("inputs are lang=image")?;
        let image = image::open(path)?.into_rgb8();
        let options = Options::default().with_language(lang.parse()?);
        inputs.push((image, options));
    }
    if inputs.is_empty() {
        return Err("no inputs".into());
    }

    let start = Instant::now();
    let engine = Engine::from_manifest(&manifest)?;
    println!("manifest check and detector load: {:?}", start.elapsed());
    // The first pass also loads the recognizers.
    let start = Instant::now();
    for (image, options) in &inputs {
        engine.recognize_rgb(image.width(), image.height(), image, options)?;
    }
    println!("first pass, {} pages: {:?}", inputs.len(), start.elapsed());

    let mut totals = Vec::new();
    let mut stages = [Vec::new(), Vec::new(), Vec::new()];
    let mut failed = 0;
    for _ in 0..ROUNDS {
        for (image, options) in &inputs {
            let start = Instant::now();
            match engine.recognize_rgb_timed(image.width(), image.height(), image, options) {
                Ok((_, t)) => {
                    totals.push(start.elapsed());
                    stages[0].push(t.detection);
                    stages[1].push(t.recognition);
                    stages[2].push(t.analysis);
                }
                Err(_) => failed += 1,
            }
        }
    }
    report("page total", &mut totals);
    for (name, values) in ["detection", "recognition", "analysis"]
        .iter()
        .zip(&mut stages)
    {
        report(name, values);
    }
    println!("failed: {failed}");
    if let Some(peak) = peak_rss_kb() {
        println!("peak RSS: {} MB", peak / 1024);
    }
    Ok(())
}

fn report(name: &str, values: &mut [Duration]) {
    values.sort();
    let at = |p: usize| values.get((values.len() * p).div_ceil(100).saturating_sub(1));
    if let (Some(p50), Some(p95)) = (at(50), at(95)) {
        println!("{name}: p50 {p50:?}, p95 {p95:?}");
    }
}

/// Linux only.
fn peak_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    line.split_whitespace().next()?.parse().ok()
}

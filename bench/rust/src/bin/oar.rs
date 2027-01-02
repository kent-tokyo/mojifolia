//! Read pages with oar-ocr and write one prediction file per page.
//!
//! oar <det.onnx> <rec.onnx> <dict.txt> <out dir> <image>...
//!
//! The models are loaded once. "seconds" is the time for one page, including
//! decoding the image. OMP/ORT threads are left at the library default; run
//! under `taskset` to limit the cores.

use std::path::Path;
use std::time::Instant;

use oar_ocr::oarocr::OAROCRBuilder;
use oar_ocr::utils::load_image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [det, rec, dict, out, images @ ..] = args.as_slice() else {
        return Err("usage: oar <det> <rec> <dict> <out> <image>...".into());
    };
    let ocr = OAROCRBuilder::new(det.as_str(), rec.as_str(), dict).build()?;
    std::fs::create_dir_all(out)?;
    for path in images {
        let start = Instant::now();
        let result = ocr.predict(&[load_image(path)?]);
        let seconds = start.elapsed().as_secs_f64();
        let mut lines = Vec::new();
        let failed = result.is_err();
        if let Ok(pages) = result {
            for region in &pages[0].text_regions {
                let Some(text) = &region.text else { continue };
                let points = &region.bounding_box.points;
                let min = |f: &dyn Fn(usize) -> f32| (0..points.len()).map(f).fold(f32::MAX, f32::min);
                let max = |f: &dyn Fn(usize) -> f32| (0..points.len()).map(f).fold(f32::MIN, f32::max);
                lines.push(serde_json::json!({
                    "text": text.as_ref(),
                    "box": [min(&|i| points[i].x), min(&|i| points[i].y),
                            max(&|i| points[i].x), max(&|i| points[i].y)],
                }));
            }
        }
        let name = Path::new(path).file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::write(
            format!("{out}/{name}.json"),
            serde_json::to_string(&serde_json::json!({"lines": lines, "seconds": seconds, "failed": failed}))?,
        )?;
    }
    Ok(())
}

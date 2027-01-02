//! Tables of each page with oar-ocr's PP-StructureV3 parts.
//!
//! oar-table <table model dir> <det.onnx> <rec.onnx> <dict.txt> <out dir> <image>...

use std::path::Path;
use std::time::Instant;

use oar_ocr::oarocr::OARStructureBuilder;
use oar_ocr::utils::load_image;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, det, rec, dict, out, images @ ..] = args.as_slice() else {
        return Err("usage: oar-table <dir> <det> <rec> <dict> <out> <image>...".into());
    };
    let model = |name: &str| format!("{dir}/{name}/inference.onnx");
    let structure = OARStructureBuilder::new(model("PP-DocLayout_plus-L").as_str())
        .layout_model_name("PP-DocLayout_plus-L")
        .with_ocr(det.as_str(), rec.as_str(), dict)
        .with_table_classification(model("PP-LCNet_x1_0_table_cls").as_str())
        .with_wired_table_structure(model("SLANeXt_wired").as_str())
        .with_wireless_table_structure(model("SLANet_plus").as_str())
        .with_wired_table_cell_detection(model("RT-DETR-L_wired_table_cell_det").as_str())
        .with_wireless_table_cell_detection(model("RT-DETR-L_wireless_table_cell_det").as_str())
        .wired_table_structure_model_name("SLANeXt_wired")
        .wireless_table_structure_model_name("SLANet_plus")
        // With the default (cell detection for ruled tables) the cells of the
        // ruled samples came out broken, so both kinds use the end-to-end model.
        .use_e2e_wired_table_rec(true)
        .table_structure_dict_path(format!("{dir}/table_structure_dict_ch.txt"))
        .build()?;
    std::fs::create_dir_all(out)?;
    for path in images {
        let start = Instant::now();
        let result = structure.predict_image(&load_image(path)?);
        let seconds = start.elapsed().as_secs_f64();
        let failed = result.is_err();
        let tables: Vec<String> = result
            .map(|r| r.tables.iter().filter_map(|t| t.html_structure.clone()).collect())
            .unwrap_or_default();
        let name = Path::new(path).file_stem().unwrap().to_string_lossy().into_owned();
        std::fs::write(
            format!("{out}/{name}.json"),
            serde_json::to_string(&serde_json::json!({"lines": [], "tables": tables, "seconds": seconds, "failed": failed}))?,
        )?;
    }
    Ok(())
}

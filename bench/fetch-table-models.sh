#!/usr/bin/env bash
# PP-StructureV3 table models (official ONNX exports, Apache-2.0) for the oar-ocr
# table comparison. usage: fetch-table-models.sh <dir>
set -euo pipefail
dir="$1"
for name in PP-DocLayout_plus-L PP-LCNet_x1_0_table_cls SLANeXt_wired SLANet_plus \
  RT-DETR-L_wired_table_cell_det RT-DETR-L_wireless_table_cell_det; do
  mkdir -p "$dir/$name"
  for f in inference.onnx inference.yml; do
    [ -f "$dir/$name/$f" ] || {
      curl -fsSL --retry 6 --retry-delay 10 -o "$dir/$name/$f.part" \
        "https://huggingface.co/PaddlePaddle/${name}_onnx/resolve/main/$f"
      mv "$dir/$name/$f.part" "$dir/$name/$f"
    }
  done
done
python3 -I - "$dir" <<'PY'
import sys
labels, inside = [], False
for line in open(sys.argv[1] + "/SLANeXt_wired/inference.yml", encoding="utf-8").read().split("\n"):
    if line.strip() == "character_dict:":
        inside = True
    elif inside and line.lstrip().startswith("- "):
        x = line.lstrip()[2:]
        if len(x) > 1 and x[0] == x[-1] and x[0] in "'\"":
            x = x[1:-1]
        labels.append(x)
    elif inside:
        break
open(sys.argv[1] + "/table_structure_dict_ch.txt", "w", encoding="utf-8").write("\n".join(labels) + "\n")
PY

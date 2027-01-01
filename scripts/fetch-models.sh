#!/usr/bin/env bash
# Download the pinned PaddleOCR ONNX models (Apache-2.0) and check their SHA-256.
# Needs curl, sha256sum and python3 with PyYAML (to extract the dictionaries).
set -euo pipefail
dir="${1:-models}"
mkdir -p "$dir"
fetch() { # name revision sha256
  local d="$dir/$1" base="https://huggingface.co/PaddlePaddle/$1/resolve/$2"
  mkdir -p "$d"
  [ -f "$d/inference.onnx" ] || curl -fL -o "$d/inference.onnx" "$base/inference.onnx"
  [ -f "$d/inference.yml" ] || curl -fL -o "$d/inference.yml" "$base/inference.yml"
  echo "$3  $d/inference.onnx" | sha256sum -c -
  python3 -I - "$d" <<'PY'
import sys, yaml
d = sys.argv[1]
cfg = yaml.safe_load(open(d + "/inference.yml", encoding="utf-8"))
labels = cfg.get("PostProcess", {}).get("character_dict")
if labels:
    with open(d + "/dict.txt", "w", encoding="utf-8", newline="") as f:
        f.write("".join(str(x) + "\n" for x in labels))
PY
}
fetch PP-OCRv5_mobile_det_onnx e6f4fa85f00e168c862bc462aebca69eef9b3d3d a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d
fetch PP-OCRv5_mobile_rec_onnx ed152b8b495f84de93cda5709d768548a9127622 da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092
fetch korean_PP-OCRv5_mobile_rec_onnx 5c6f574b8e2230adf4287b33e736d71b9fabd28e 92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08
fetch PP-OCRv6_small_det_onnx 28fe5895c24fd108c19eb3e8479f4ab385fbfc62 d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e
fetch PP-OCRv6_small_rec_onnx b8f84f0b80c529de40b4fbb3544b84fa7233a513 5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634

#!/usr/bin/env bash
# Download the pinned PaddleOCR ONNX models (Apache-2.0) and check their SHA-256.
# Needs curl, python3 (standard library only) and sha256sum or shasum.
set -euo pipefail
handwriting=
accurate=
while true; do
  case "${1:-}" in
    --handwriting) handwriting=1 ;;
    --accurate) accurate=1 ;;
    *) break ;;
  esac
  shift
done
dir="${1:-models}"
mkdir -p "$dir"
download() { # url file
  [ -f "$2" ] && return
  # Retries cover rate limits (HTTP 429). The file gets its name only when whole.
  curl -fL --retry 6 --retry-delay 10 -o "$2.part" "$1"
  mv "$2.part" "$2"
}
check() { # sha256 file
  if command -v sha256sum >/dev/null; then
    echo "$1  $2" | sha256sum -c -
  else
    echo "$1  $2" | shasum -a 256 -c -
  fi
}
fetch() { # name revision sha256
  local d="$dir/$1" base="https://huggingface.co/PaddlePaddle/$1/resolve/$2"
  mkdir -p "$d"
  download "$base/inference.onnx" "$d/inference.onnx"
  download "$base/inference.yml" "$d/inference.yml"
  check "$3" "$d/inference.onnx"
  python3 -I - "$d" <<'PY'
import json, sys
d = sys.argv[1]
# Read PostProcess.character_dict without a YAML library. The manifest's
# dict_sha256 rejects the result if this ever parses a label wrongly.
labels, inside = [], False
for line in open(d + "/inference.yml", encoding="utf-8").read().split("\n"):
    if line.strip() == "character_dict:":
        inside = True
    elif inside and line.startswith("  - "):
        x = line[4:]
        if len(x) > 1 and x[0] == x[-1] == "'":
            x = x[1:-1].replace("''", "'")
        elif len(x) > 1 and x[0] == x[-1] == '"':
            x = json.loads(x)
        labels.append(x)
    elif inside:
        break
if labels:
    with open(d + "/dict.txt", "w", encoding="utf-8", newline="") as f:
        f.write("".join(x + "\n" for x in labels))
PY
}
fetch PP-OCRv5_mobile_det_onnx e6f4fa85f00e168c862bc462aebca69eef9b3d3d a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d
fetch PP-OCRv5_mobile_rec_onnx ed152b8b495f84de93cda5709d768548a9127622 da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092
fetch korean_PP-OCRv5_mobile_rec_onnx 5c6f574b8e2230adf4287b33e736d71b9fabd28e 92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08
fetch PP-OCRv6_small_det_onnx 28fe5895c24fd108c19eb3e8479f4ab385fbfc62 d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e
fetch PP-OCRv6_small_rec_onnx b8f84f0b80c529de40b4fbb3544b84fa7233a513 5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634
fetch PP-LCNet_x1_0_doc_ori_onnx 7330ab7039123e46af2dc03154b9969aa412c61d af9a0a4f317ff0709ce752067807f819cb15d883f8ecad89f28df1c6ee2d9c92
# The larger models of models/local-handwriting.toml and
# models/local-v6-accurate.toml.
if [ -n "$handwriting$accurate" ]; then
  fetch PP-OCRv6_medium_rec_onnx 50c7eacafc52fa7bcf4194e8cd08e46f8558504b 9c09abf0957f7968c7586464b7397b84ad2387a0497a351af40e9acc71b673ba
fi
if [ -n "$accurate" ]; then
  fetch PP-OCRv6_medium_det_onnx 61323801669c338b7891481ec7bac61ce31b576a eb13b44b25bb36f89528b68720af8a61d9cf381176107f465db1757b65d086e1
fi
if [ -n "$handwriting" ]; then
  ko="$dir/korean_handwriting_rec"
  base=https://huggingface.co/Rebeccaaaaaaaa/korean-handwriting-rec/resolve/5daa70e3889a5bc4a6294ca47c584d387d00b654
  mkdir -p "$ko"
  download "$base/inference.onnx" "$ko/inference.onnx"
  download "$base/model/ppocrv5_korean_dict.txt" "$ko/dict.txt"
  check 30b50029ba534c22ee34b4a250f7cd79b6a74ff1439e6487835520710fbb314b "$ko/inference.onnx"
fi

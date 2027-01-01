#!/usr/bin/env bash
# Run the predecessor (ocrs-cjk) on the fixed samples with the same v5 models.
# usage: scripts/baseline.sh <path to ocrs-cjk binary> [models dir] [out dir]
set -euo pipefail
bin="$1"; models="${2:-models}"; out="${3:-out/old}"
mkdir -p "$out"
for lang in ja zh-Hans zh-Hant ko; do
  rec=PP-OCRv5_mobile_rec_onnx
  [ "$lang" = ko ] && rec=korean_PP-OCRv5_mobile_rec_onnx
  # ocrs-cjk wants one concatenated string with one code point per label
  # (see its README) plus the trailing space class.
  python3 -I - "$models/$rec/dict.txt" "$out/$rec.alphabet" <<'PY'
import sys
labels = open(sys.argv[1], encoding="utf-8", newline="").read().removesuffix("\n").split("\n")
open(sys.argv[2], "w", encoding="utf-8").write("".join(x[0] for x in labels) + " ")
PY
  "$bin" --detect-model "$models/PP-OCRv5_mobile_det_onnx/inference.onnx" \
    --rec-model "$models/$rec/inference.onnx" --alphabet-file "$out/$rec.alphabet" \
    -j -o "$out/$lang.json" "tests/fixtures/pages/$lang.png"
done
python3 scripts/eval.py tests/fixtures/pages "$out" --format ocrs-cjk

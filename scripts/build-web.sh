#!/usr/bin/env bash
# Build the npm package with the WebAssembly module and the models into web/pkg.
# Needs the wasm32-unknown-unknown target, wasm-bindgen 0.2.132, python3 and the
# models from scripts/fetch-models.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
RUSTFLAGS="-C target-feature=+simd128" cargo build --release --locked \
  --manifest-path web/Cargo.toml --target wasm32-unknown-unknown
# A second build for browsers with relaxed SIMD, which is faster.
RUSTFLAGS="-C target-feature=+simd128,+relaxed-simd" cargo build --release --locked \
  --manifest-path web/Cargo.toml --target wasm32-unknown-unknown \
  --target-dir web/target/relaxed
rm -rf web/pkg web/target/relaxed-pkg
bindgen() { # output directory, module
  wasm-bindgen --target web --remove-name-section --out-dir "$1" --out-name mojifolia "$2"
}
bindgen web/pkg web/target/wasm32-unknown-unknown/release/mojifolia_web.wasm
bindgen web/target/relaxed-pkg web/target/relaxed/wasm32-unknown-unknown/release/mojifolia_web.wasm
# Both are loaded by the same JavaScript.
cmp web/pkg/mojifolia.js web/target/relaxed-pkg/mojifolia.js
cp web/target/relaxed-pkg/mojifolia_bg.wasm web/pkg/mojifolia_relaxed_bg.wasm
cp web/js/* web/pkg/
cp web/README.md LICENSE-MIT.txt LICENSE-APACHE.txt web/pkg/
python3 -I - <<'PY'
import hashlib, json, re, shutil, subprocess, sys, tomllib
from pathlib import Path

pkg = Path("web/pkg")
text = Path("models/local-v6.toml").read_text(encoding="utf-8")
# Korean and page orientation would add 20 MB to what a visitor downloads.
tables = re.split(r"(?m)^(?=\[)", text)
text = "".join(t for t in tables if not t.startswith(("[orientation]", "[recognizers.korean]")))
# Bands keep the memory of detection down, see DetectionSpec::band_pixels.
text = text.replace("[detection]\n", "[detection]\nband_pixels = 700000\n")
manifest = tomllib.loads(text)
models = [manifest["detection"], *manifest["recognizers"].values()]
(pkg / "models").mkdir()
paths = []
for model in models:
    paths += [model[k] for k in ("path", "dict_path") if k in model]
sha256 = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
for path in paths:
    (pkg / "models" / path).parent.mkdir(parents=True, exist_ok=True)
for model in models:
    source, target = Path("models") / model["path"], pkg / "models" / model["path"]
    assert sha256(source) == model["sha256"], f"{source} is not the pinned model"
    subprocess.run([sys.executable, "-I", "scripts/half-weights.py", source, target], check=True)
    text = text.replace(model["sha256"], sha256(target))
    if "dict_path" in model:
        shutil.copyfile(Path("models") / model["dict_path"], pkg / "models" / model["dict_path"])
(pkg / "models/manifest.toml").write_text(text, encoding="utf-8")
(pkg / "models/files.json").write_text(json.dumps(paths) + "\n")
credits = "".join(f"- {m['id']}: {m['source']} (revision {m['revision']}), {m['license']}\n" for m in models)
(pkg / "NOTICE").write_text(
    Path("NOTICE").read_text(encoding="utf-8").split("Models are not distributed")[0]
    + "The models in models/ are published by PaddlePaddle and were changed in one way:\n"
    "float32 weights are stored as float16. Each dict.txt is the character list taken from\n"
    "the model's inference.yml.\n\n" + credits, encoding="utf-8")
crate = tomllib.loads(Path("web/Cargo.toml").read_text())["package"]
(pkg / "package.json").write_text(json.dumps({
    "name": "@kent-tokyo/mojifolia",
    "version": crate["version"],
    "description": crate["description"],
    "license": "(MIT OR Apache-2.0) AND Apache-2.0",
    "repository": {"type": "git", "url": "git+https://github.com/kent-tokyo/mojifolia.git"},
    "type": "module",
    "main": "mojifolia.js",
    "types": "mojifolia.d.ts",
    "sideEffects": False,
    "files": ["mojifolia*", "models", "LICENSE-*.txt", "NOTICE"],
}, indent=2) + "\n")
PY

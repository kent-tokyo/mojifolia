#!/usr/bin/env bash
# Build the npm package with the WebAssembly module and the models into web/pkg.
# Needs the wasm32-unknown-unknown target, wasm-bindgen 0.2.132, python3 and the
# models from scripts/fetch-models.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
RUSTFLAGS="-C target-feature=+simd128" cargo build --release --locked \
  --manifest-path web/Cargo.toml --target wasm32-unknown-unknown
rm -rf web/pkg
wasm-bindgen --target web --remove-name-section --out-dir web/pkg --out-name mojifolia \
  web/target/wasm32-unknown-unknown/release/mojifolia_web.wasm
cp web/README.md LICENSE-MIT.txt LICENSE-APACHE.txt web/pkg/
python3 -I - <<'PY'
import json, re, shutil, tomllib
from pathlib import Path

pkg = Path("web/pkg")
text = Path("models/local-v6.toml").read_text(encoding="utf-8")
# Korean and page orientation would add 20 MB to what a visitor downloads.
tables = re.split(r"(?m)^(?=\[)", text)
text = "".join(t for t in tables if not t.startswith(("[orientation]", "[recognizers.korean]")))
manifest = tomllib.loads(text)
models = [manifest["detection"], *manifest["recognizers"].values()]
(pkg / "models").mkdir()
(pkg / "models/manifest.toml").write_text(text, encoding="utf-8")
paths = []
for model in models:
    paths += [model[k] for k in ("path", "dict_path") if k in model]
for path in paths:
    (pkg / "models" / path).parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(Path("models") / path, pkg / "models" / path)
(pkg / "models/files.json").write_text(json.dumps(paths) + "\n")
credits = "".join(f"- {m['id']}: {m['source']} (revision {m['revision']}), {m['license']}\n" for m in models)
(pkg / "NOTICE").write_text(
    Path("NOTICE").read_text(encoding="utf-8").split("Models are not distributed")[0]
    + "The models in models/ are published by PaddlePaddle and are unchanged. Each dict.txt\n"
    "is the character list taken from the model's inference.yml.\n\n" + credits, encoding="utf-8")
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

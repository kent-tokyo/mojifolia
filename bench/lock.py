#!/usr/bin/env python3
"""Pin what a measurement was made with, and stop when it differs.

    lock.py write bench/environment.json
    lock.py check bench/environment.json

The file holds the versions of the programs and the SHA-256 of every model
file under MODELS (default <repo>/models). Environment: MODELS,
MOJIFOLIA_BIN, PADDLE_PYTHON.
"""
import hashlib
import json
import os
import pathlib
import platform
import subprocess
import sys

REPO = pathlib.Path(__file__).resolve().parent.parent


def first_line(command):
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=300)
    except OSError:
        return None
    out = (done.stdout or done.stderr).strip().splitlines()
    return out[0] if out and done.returncode == 0 else None


def sha256(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def state():
    models = pathlib.Path(os.environ.get("MODELS", REPO / "models")).resolve()
    paddle = os.environ.get("PADDLE_PYTHON")
    binary = pathlib.Path(os.environ.get("MOJIFOLIA_BIN", REPO / "target/release/mojifolia")).resolve()
    cpu = next((line.split(":", 1)[1].strip() for line in open("/proc/cpuinfo") if line.startswith("model name")),
               platform.processor()) if os.path.exists("/proc/cpuinfo") else platform.processor()
    return {
        "machine": {"cpu": cpu, "cpus": os.cpu_count(), "system": platform.system(), "arch": platform.machine()},
        "versions": {
            "mojifolia": first_line(["git", "-C", str(binary.parent.parent.parent), "describe", "--tags", "--always"]),
            "rustc": first_line(["rustc", "--version"]),
            "python": platform.python_version(),
            "tesseract": first_line(["tesseract", "--version"]),
            "pdftoppm": first_line(["pdftoppm", "-v"]),
            "paddle": paddle and first_line(
                [paddle, "-c", "import importlib.metadata as m;print(' '.join(f'{p}=={m.version(p)}' for p in "
                               "('paddleocr','paddlepaddle','onnxruntime')))"]),
        },
        "models": {str(p.relative_to(models)): sha256(p) for p in sorted(models.rglob("*")) if p.is_file()},
    }


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("write", "check"):
        sys.exit(__doc__)
    path, now = pathlib.Path(sys.argv[2]), state()
    if sys.argv[1] == "write":
        path.write_text(json.dumps(now, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
        return
    locked = json.loads(path.read_text(encoding="utf-8"))
    different = [f"{section}.{name}: locked {locked[section].get(name)}, now {now[section].get(name)}"
                 for section in locked for name in sorted(set(locked[section]) | set(now[section]))
                 if locked[section].get(name) != now[section].get(name)]
    if different:
        sys.exit("\n".join(different))
    print("same environment")


if __name__ == "__main__":
    main()

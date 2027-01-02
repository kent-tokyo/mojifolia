#!/usr/bin/env python3
"""Time and peak memory per page, measured the same way for every engine.

usage: speed.py <page dir> [--pages N] [--engines a,b,...]

cold      one process per page: wall time and peak resident memory from start to
          exit, so model loading is included.
resident  all pages in one process: time per page with the models loaded (the
          median and 95th percentile), and the peak memory of that process.
Pages are taken evenly from the folder, per language. Run it with nothing else
busy. Environment as for run.py; MOJI_BIN for the resident mojifolia runner.
"""
import argparse
import json
import os
import pathlib
import shutil
import statistics
import sys
import tempfile
import types

HERE = pathlib.Path(__file__).resolve().parent
sys.dont_write_bytecode = True
# run.py defines language() and loads scripts/evaluate.py; reuse both.
source = (HERE / "run.py").read_text(encoding="utf-8")
runner = types.ModuleType("runner")
runner.__file__ = str(HERE / "run.py")
exec(compile(source.removesuffix("main()\n"), runner.__file__, "exec"), runner.__dict__)
evaluate, language = runner.evaluate, runner.language
ENGINES = ["mojifolia-v5", "mojifolia-v6", "mojifolia-accurate", "tesseract-fast", "tesseract-best", "paddle-same", "paddle-default", "oar"]
RESIDENT = ["mojifolia-v5", "mojifolia-v6", "mojifolia-accurate", "paddle-same", "paddle-default", "oar"]


def command(engine, images, out, models):
    """One process that reads these images."""
    korean = language(images[0]) == "ko"
    if engine.startswith("paddle-"):
        python = os.environ.get("PADDLE_PYTHON", sys.executable)
        return [python, str(HERE / "paddle_run.py"), engine.split("-")[1], str(out)] + \
            [f"{language(i)}={i}" for i in images]
    if engine == "oar":
        rec = models / ("korean_PP-OCRv5_mobile_rec_onnx" if korean else "PP-OCRv6_small_rec_onnx")
        return [os.environ.get("OAR_BIN", str(HERE / "rust/target/release/oar")),
                str(models / "PP-OCRv6_small_det_onnx/inference.onnx"), str(rec / "inference.onnx"),
                str(rec / "dict.txt"), str(out)] + [str(i) for i in images]
    kind, variant = engine.split("-")
    manifest = str(models / ({"v5": "local.toml", "v6": "local-v6.toml", "accurate": "local-v6-accurate.toml"}.get(variant, "")))
    if kind == "tesseract":
        code = evaluate.TESSERACT[language(images[0])]
        return [shutil.which("tesseract"), str(images[0]), str(out / images[0].stem), "--tessdata-dir",
                str(models / "tessdata" / variant), "-l", code, "--psm", "6"]
    if len(images) == 1:
        return [str(pathlib.Path(os.environ["MOJIFOLIA_BIN"]).resolve()), "recognize", str(images[0]),
                "--models", manifest, "--lang", language(images[0])]
    return [os.environ.get("MOJI_BIN", str(HERE / "rust/target/release/moji")), manifest, str(out)] + \
        [f"{language(i)}={i}" for i in images]


def percentile(values, p):
    values = sorted(values)
    return values[max(0, -(-len(values) * p // 100) - 1)]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("pages", type=pathlib.Path)
    p.add_argument("--pages-per-language", type=int, default=5)
    p.add_argument("--engines", default=",".join(ENGINES))
    a = p.parse_args()
    models = pathlib.Path(os.environ.get("MODELS", HERE.parent / "models")).resolve()
    groups = {}
    for image in runner.pages(a.pages):
        groups.setdefault(language(image), []).append(image.resolve())
    n = a.pages_per_language
    sample = {k: v[::max(1, len(v) // n)][:n] for k, v in sorted(groups.items())}
    print("| engine | cold p50 s | cold p95 s | cold peak MB | resident p50 s | resident p95 s | resident peak MB |")
    print("|---|---|---|---|---|---|---|")
    for engine in a.engines.split(","):
        with tempfile.TemporaryDirectory() as temporary:
            out = pathlib.Path(temporary)
            cold, peaks, resident, resident_peaks, failed = [], [], [], [], 0
            for images in sample.values():
                for image in images:
                    seconds, peak, ok = evaluate.run(command(engine, [image], out, models), None)
                    cold.append(seconds)
                    peaks.append(peak)
                    failed += not ok
            if engine in RESIDENT:
                # One process per language: oar takes one recognizer per run.
                for images in sample.values():
                    folder = out / language(images[0])
                    folder.mkdir()
                    _, peak, ok = evaluate.run(command(engine, images, folder, models), None)
                    failed += not ok
                    resident_peaks.append(peak)
                    # The first page includes one-time work; leave it out.
                    for image in images[1:]:
                        resident.append(json.loads((folder / f"{image.stem}.json").read_text())["seconds"])
        tail = (f"{statistics.median(resident):.3f} | {percentile(resident, 95):.3f} | {max(resident_peaks):.0f}"
                if resident else "- | - | -")
        print(f"| {engine} | {statistics.median(cold):.3f} | {percentile(cold, 95):.3f} | {max(peaks):.0f} | "
              f"{tail} |" + (f" ({failed} failed)" if failed else ""), flush=True)


main()

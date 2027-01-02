#!/usr/bin/env python3
"""Read every page of a folder with one engine and keep one prediction per page.

usage: run.py <engine> <page dir> <out dir> [--limit N] [--tables]

engines: mojifolia-v5 mojifolia-v6 mojifolia-accurate tesseract-fast tesseract-best
         paddle-same paddle-default paddle-structure oar oar-table

A prediction is {"lines": [{"text", "box"}], "seconds", "peak_mb"?, "failed"}.
mojifolia and tesseract start one process per page (seconds includes loading the
models); paddle-* and oar load once per folder. speed.py measures all of them
the same way.

Environment: MOJIFOLIA_BIN, MODELS (default <repo>/models), PADDLE_PYTHON,
OAR_BIN, OAR_TABLE_BIN, TABLE_MODELS, ORT_DYLIB_PATH, TESSERACT_MODE=real (page segmentation for scans).
"""
import argparse
import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import types

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("evaluate", REPO / "scripts/evaluate.py")
evaluate = importlib.util.module_from_spec(spec)
source = (REPO / "scripts/evaluate.py").read_text(encoding="utf-8")
assert source.endswith("\nmain()\n")
evaluate.__file__ = str(REPO / "scripts/evaluate.py")
exec(compile(source[:-len("main()\n")], evaluate.__file__, "exec"), evaluate.__dict__)


def language(image):
    for suffix in (".json", ".checks.json"):
        truth = image.parent / (image.stem + suffix)
        if truth.exists():
            return json.loads(truth.read_text(encoding="utf-8"))["language"]
    raise SystemExit(f"no truth file for {image.name}")


def pages(folder):
    return sorted(x for x in folder.iterdir() if x.suffix.lower() in (".png", ".jpg", ".jpeg"))


def tables_of(json_file):
    """Tables of a mojifolia page as cell lists."""
    data = json.loads(json_file.read_text(encoding="utf-8"))
    return [t["cells"] for t in data.get("tables", [])]


def per_process(engine, images, out, models, tables):
    kind, variant = engine.split("-")
    with tempfile.TemporaryDirectory() as temporary:
        work = pathlib.Path(temporary)
        for image in images:
            lang = language(image)
            if kind == "mojifolia":
                manifest = models / ({"v5": "local.toml", "v6": "local-v6.toml", "accurate": "local-v6-accurate.toml"}[variant])
                result = work / (image.stem + ".json")
                command = [str(pathlib.Path(os.environ["MOJIFOLIA_BIN"]).resolve()), "recognize", str(image),
                           "--models", str(manifest), "--lang", lang, "--format", "json"]
                if tables:
                    command.append("--tables")
                seconds, peak, ok = evaluate.run(command, str(result))
                lines = evaluate.score.load(result, "mojifolia") if ok else []
            else:
                real = os.environ.get("TESSERACT_MODE") == "real"
                args = types.SimpleNamespace(
                    bin=shutil.which("tesseract"), tessdata=str(models / "tessdata" / variant),
                    psm=(6 if lang == "ko" else 3) if real else 6,
                    vertical=real and lang in ("ja", "zh-Hant"))
                lines, seconds, peak, ok = evaluate.tesseract(args, image, lang, work)
            page = {"lines": [{"text": t, "box": list(b)} for t, b in lines], "seconds": seconds,
                    "peak_mb": peak, "failed": not ok}
            if tables and kind == "mojifolia" and ok:
                page["tables"] = tables_of(result)
            (out / f"{image.stem}.json").write_text(json.dumps(page, ensure_ascii=False), encoding="utf-8")


def resident(engine, images, out, models):
    if engine.startswith("paddle-"):
        python = os.environ.get("PADDLE_PYTHON", sys.executable)
        command = [python, str(HERE / "paddle_run.py"), engine.split("-")[1], str(out)]
        subprocess.run(command + [f"{language(i)}={i}" for i in images], check=True,
                       stdout=subprocess.DEVNULL, stderr=(out / "log").open("w"))
        return
    binary = os.environ.get("OAR_BIN", str(HERE / "rust/target/release/oar"))
    extra = []
    if engine == "oar-table":
        binary = os.environ.get("OAR_TABLE_BIN", str(HERE / "rust/target/release/oar-table"))
        extra = [os.environ["TABLE_MODELS"]]
    for korean in (False, True):
        group = [i for i in images if (language(i) == "ko") == korean]
        rec = models / ("korean_PP-OCRv5_mobile_rec_onnx" if korean else "PP-OCRv6_small_rec_onnx")
        if group:
            subprocess.run([binary] + extra + [str(models / "PP-OCRv6_small_det_onnx/inference.onnx"),
                            str(rec / "inference.onnx"), str(rec / "dict.txt"), str(out)] +
                           [str(i) for i in group], check=True, stdout=subprocess.DEVNULL,
                           stderr=(out / "log").open("a"))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("engine")
    p.add_argument("pages", type=pathlib.Path)
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--limit", type=int)
    p.add_argument("--tables", action="store_true")
    p.add_argument("--resume", action="store_true", help="skip pages already predicted")
    a = p.parse_args()
    models = pathlib.Path(os.environ.get("MODELS", REPO / "models")).resolve()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    images = [i.resolve() for i in pages(a.pages)][:a.limit]
    if a.resume:
        images = [i for i in images if not (out / f"{i.stem}.json").exists()]
    if not images:
        return
    if a.engine.startswith(("mojifolia-", "tesseract-")):
        per_process(a.engine, images, out, models, a.tables)
    else:
        resident(a.engine, images, out, models)


main()

#!/usr/bin/env python3
"""Run an OCR engine over a folder of pages and score it.

usage: evaluate.py <dir> [--engine mojifolia|ocrs-cjk|rapidocr] [--manifest models/local.toml]
                   [--bin PATH] [--lang LANG] [--out DIR]

<dir> holds <name>.png or .jpg with ground truth next to it: <name>.json
({"language", "lines": [{"text", "box"}]}) or <name>.txt (text only, then
missed lines are not counted; pass --lang). Only aggregate numbers are
printed, never page text, so private pages can be measured locally.

CER counts Unicode scalar values over all pages of a language. "no space"
drops all whitespace first. Time is the wall time of one process per page,
including model loading; rapidocr runs in this process and loads once.
"""
import argparse
import importlib.util
import json
import os
import pathlib
import statistics
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("score", HERE / "eval.py")
score = importlib.util.module_from_spec(spec)
spec.loader.exec_module(score)

MODELS = HERE.parent / "models"


def run(command, stdout):
    """Run a command; return (seconds, peak RSS in MB, succeeded)."""
    start = time.perf_counter()
    pid = os.fork()
    if pid == 0:
        null = os.open(os.devnull, os.O_WRONLY)
        os.dup2(os.open(stdout, os.O_WRONLY | os.O_CREAT | os.O_TRUNC) if stdout else null, 1)
        os.dup2(null, 2)
        os.execv(command[0], command)
    _, status, usage = os.wait4(pid, 0)
    return time.perf_counter() - start, usage.ru_maxrss / 1024, status == 0


def rec_model(lang):
    return MODELS / ("korean_PP-OCRv5_mobile_rec_onnx" if lang == "ko" else "PP-OCRv5_mobile_rec_onnx")


def rapidocr(lang, cache={}):
    if lang not in cache:
        from rapidocr import RapidOCR
        cache[lang] = RapidOCR(params={
            "Global.use_cls": False,
            "Global.log_level": "critical",
            "Det.model_path": str(MODELS / "PP-OCRv5_mobile_det_onnx/inference.onnx"),
            "Rec.model_path": str(rec_model(lang) / "inference.onnx"),
            "Rec.rec_keys_path": str(rec_model(lang) / "dict.txt"),
        })
    return cache[lang]


def read(args, image, lang, work):
    """Return (lines as (text, box), seconds, peak MB or None, succeeded)."""
    out = work / (image.stem + ".json")
    if args.engine == "mojifolia":
        seconds, peak, ok = run([args.bin, "recognize", str(image), "--models", args.manifest,
                                 "--lang", lang, "--format", "json"], out)
        return score.load(out, "mojifolia"), seconds, peak, ok
    if args.engine == "ocrs-cjk":
        alphabet = work / f"{rec_model(lang).name}.alphabet"
        if not alphabet.exists():
            labels = (rec_model(lang) / "dict.txt").read_text(encoding="utf-8").rstrip("\n").split("\n")
            alphabet.write_text("".join(x[0] for x in labels) + " ", encoding="utf-8")
        seconds, peak, ok = run([args.bin, "--detect-model",
                                 str(MODELS / "PP-OCRv5_mobile_det_onnx/inference.onnx"),
                                 "--rec-model", str(rec_model(lang) / "inference.onnx"),
                                 "--alphabet-file", str(alphabet), "-j", "-o", str(out),
                                 str(image)], None)
        return score.load(out, "ocrs-cjk"), seconds, peak, ok
    engine = rapidocr(lang)
    start = time.perf_counter()
    result = engine(str(image))
    seconds = time.perf_counter() - start
    lines = []
    if result.txts is not None:
        for text, box in zip(result.txts, result.boxes):
            xs, ys = [p[0] for p in box], [p[1] for p in box]
            lines.append((text, (min(xs), min(ys), max(xs), max(ys))))
    return lines, seconds, None, True


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("--engine", choices=["mojifolia", "ocrs-cjk", "rapidocr"], default="mojifolia")
    p.add_argument("--manifest", default=str(MODELS / "local.toml"))
    p.add_argument("--bin", default=str(HERE.parent / "target/release/mojifolia"))
    p.add_argument("--lang")
    p.add_argument("--out", type=pathlib.Path, help="keep the JSON outputs here")
    args = p.parse_args()
    args.bin = str(pathlib.Path(args.bin).resolve())

    images = sorted(x for x in args.dir.iterdir() if x.suffix.lower() in (".png", ".jpg", ".jpeg"))
    totals = {}
    with tempfile.TemporaryDirectory() as temporary:
        work = args.out or pathlib.Path(temporary)
        work.mkdir(parents=True, exist_ok=True)
        for image in images:
            truth_json = image.with_suffix(".json")
            if truth_json.exists():
                data = json.loads(truth_json.read_text(encoding="utf-8"))
                lang = args.lang or data["language"]
                truth = [(l["text"], l.get("box")) for l in data["lines"]]
            else:
                lang = args.lang or sys.exit("--lang is required with .txt ground truth")
                text = image.with_suffix(".txt").read_text(encoding="utf-8").rstrip("\n")
                truth = [(t, None) for t in text.split("\n")]
            lines, seconds, peak, ok = read(args, image, lang, work)
            t = totals.setdefault(lang, {"pages": 0, "chars": 0, "edits": 0, "chars_ns": 0,
                                         "edits_ns": 0, "lines": 0, "missed": 0, "failed": 0,
                                         "seconds": [], "peak": []})
            want = unicodedata_nfc("\n".join(x for x, _ in truth))
            got = unicodedata_nfc("\n".join(x for x, _ in lines))
            bare_want, bare_got = "".join(want.split()), "".join(got.split())
            t["pages"] += 1
            t["failed"] += not ok
            t["chars"] += len(want)
            t["edits"] += score.distance(want, got)
            t["chars_ns"] += len(bare_want)
            t["edits_ns"] += score.distance(bare_want, bare_got)
            for _, box in truth:
                if box:
                    t["lines"] += 1
                    t["missed"] += not any(score.iou(box, b) >= 0.5 for _, b in lines)
            t["seconds"].append(seconds)
            if peak:
                t["peak"].append(peak)

    print("| language | pages | CER | CER no space | missed lines | p50 s | p95 s | peak MB | failed |")
    print("|---|---|---|---|---|---|---|---|---|")
    cers = []
    for lang, t in sorted(totals.items()):
        cers.append(t["edits"] / t["chars"])
        times = sorted(t["seconds"])
        p95 = times[max(0, -(-len(times) * 95 // 100) - 1)]
        missed = f"{t['missed']}/{t['lines']}" if t["lines"] else "-"
        peak = f"{max(t['peak']):.0f}" if t["peak"] else "-"
        print(f"| {lang} | {t['pages']} | {cers[-1]:.2%} | {t['edits_ns'] / t['chars_ns']:.2%} | "
              f"{missed} | {statistics.median(times):.3f} | {p95:.3f} | {peak} | {t['failed']} |")
    print(f"\nmean CER {statistics.mean(cers):.2%}")


def unicodedata_nfc(s):
    return score.unicodedata.normalize("NFC", s)


main()

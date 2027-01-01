#!/usr/bin/env python3
"""Run an OCR engine over a folder of pages and score it.

usage: evaluate.py <dir> [--engine mojifolia|tesseract|ocrs-cjk|rapidocr]
                   [--manifest models/local.toml] [--bin PATH] [--lang LANG] [--out DIR]
                   [--tessdata models/tessdata/fast] [--psm 6] [--vertical]

<dir> holds <name>.png or .jpg with ground truth next to it: <name>.json
({"language", "lines": [{"text", "box"}]}) or <name>.txt (text only, then
missed lines are not counted; pass --lang). Only aggregate numbers are
printed, never page text, so private pages can be measured locally.

CER counts Unicode scalar values over all pages of a language. "no space"
drops all whitespace first. "found" is the share of the non-space characters of
the truth that appear anywhere in the output, ignoring order. Time is the wall time of one process per page,
including model loading; tesseract runs the
`tesseract` command found on PATH with preserve_interword_spaces=1, without which
it puts a space between CJK characters; rapidocr runs in this process and loads once.
"""
import argparse
import collections
import importlib.util
import json
import os
import pathlib
import shutil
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


TESSERACT = {"ja": "jpn", "zh-Hans": "chi_sim", "zh-Hant": "chi_tra", "ko": "kor"}


def tesseract_boxes(tsv):
    """(left, top, right, bottom) of each line that has a word, from Tesseract TSV."""
    lines = {}
    for row in tsv.split("\n")[1:]:
        f = row.split("\t")
        if len(f) == 12 and f[0] == "5" and f[11].strip():
            left, top, width, height = map(int, f[6:10])
            box = (left, top, left + width, top + height)
            a = lines.setdefault(tuple(f[1:5]), box)
            lines[tuple(f[1:5])] = (min(a[0], box[0]), min(a[1], box[1]),
                                    max(a[2], box[2]), max(a[3], box[3]))
    return list(lines.values())


def tesseract(args, image, lang, work):
    code = TESSERACT[lang]
    if args.vertical and lang != "ko":
        code += f"+{code}_vert"
    base = work / image.stem
    seconds, peak, ok = run([args.bin, str(image), str(base), "--tessdata-dir", args.tessdata,
                             "-l", code, "--psm", str(args.psm), "-c", "tessedit_create_txt=1",
                             "-c", "tessedit_create_tsv=1", "-c", "preserve_interword_spaces=1"], None)
    text = base.with_suffix(".txt").read_text(encoding="utf-8") if ok else ""
    texts = [t for t in text.replace("\f", "").split("\n") if t.strip()]
    boxes = tesseract_boxes(base.with_suffix(".tsv").read_text(encoding="utf-8")) if ok else []
    # Text and boxes come from two outputs; pair them in order. Missing boxes
    # can not match anything.
    boxes += [(0, 0, 0, 0)] * (len(texts) - len(boxes))
    return list(zip(texts, boxes)), seconds, peak, ok


def read(args, image, lang, work):
    """Return (lines as (text, box), seconds, peak MB or None, succeeded)."""
    out = work / (image.stem + ".json")
    if args.engine == "tesseract":
        return tesseract(args, image, lang, work)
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
    p.add_argument("--engine", choices=["mojifolia", "tesseract", "ocrs-cjk", "rapidocr"], default="mojifolia")
    p.add_argument("--manifest", default=str(MODELS / "local.toml"))
    p.add_argument("--bin")
    p.add_argument("--tessdata", default=str(MODELS / "tessdata/fast"))
    p.add_argument("--psm", type=int, default=6, help="Tesseract page segmentation mode")
    p.add_argument("--vertical", action="store_true", help="add Tesseract's vertical models")
    p.add_argument("--lang")
    p.add_argument("--out", type=pathlib.Path, help="keep the JSON outputs here")
    args = p.parse_args()
    if args.engine == "tesseract":
        args.bin = args.bin or shutil.which("tesseract") or sys.exit("tesseract is not installed")
    args.bin = str(pathlib.Path(args.bin or HERE.parent / "target/release/mojifolia").resolve())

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
                                         "edits_ns": 0, "found": 0, "lines": 0, "missed": 0, "failed": 0,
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
            t["found"] += sum((collections.Counter(bare_want) & collections.Counter(bare_got)).values())
            for _, box in truth:
                if box:
                    t["lines"] += 1
                    t["missed"] += not any(score.iou(box, b) >= 0.5 for _, b in lines)
            t["seconds"].append(seconds)
            if peak:
                t["peak"].append(peak)

    print("| language | pages | CER | CER no space | found | missed lines | p50 s | p95 s | peak MB | failed |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    cers = []
    for lang, t in sorted(totals.items()):
        cers.append(t["edits"] / t["chars"])
        times = sorted(t["seconds"])
        p95 = times[max(0, -(-len(times) * 95 // 100) - 1)]
        missed = f"{t['missed']}/{t['lines']}" if t["lines"] else "-"
        peak = f"{max(t['peak']):.0f}" if t["peak"] else "-"
        print(f"| {lang} | {t['pages']} | {cers[-1]:.2%} | {t['edits_ns'] / t['chars_ns']:.2%} | "
              f"{t['found'] / t['chars_ns']:.1%} | {missed} | {statistics.median(times):.3f} | {p95:.3f} | {peak} | {t['failed']} |")
    print(f"\nmean CER {statistics.mean(cers):.2%}")


def unicodedata_nfc(s):
    return score.unicodedata.normalize("NFC", s)


main()

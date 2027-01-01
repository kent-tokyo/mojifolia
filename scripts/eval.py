#!/usr/bin/env python3
"""Score OCR JSON against ground truth.

usage: eval.py <truth_dir> <hyp_dir> [--format mojifolia|ocrs-cjk]

CER counts Unicode scalar values and keeps whitespace. The page text is the
lines in reading order joined with newlines. A missing or unreadable output
counts as an empty prediction.
"""
import json
import pathlib
import sys
import unicodedata


def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        prev, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            prev, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, prev + (x != y))
    return row[-1]


def load(path, fmt):
    try:
        d = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []
    if fmt == "ocrs-cjk":
        lines = [(l["text"], l["vertices"]) for p in d["paragraphs"] for l in p["lines"]]
    else:
        lines = [(l["text"], [[p["x"], p["y"]] for p in l["quad"]])
                 for l in sorted(d["lines"], key=lambda l: l["reading_order"])]
    return [(t, (min(x for x, _ in v), min(y for _, y in v),
                 max(x for x, _ in v), max(y for _, y in v))) for t, v in lines]


def iou(a, b):
    w = max(0, min(a[2], b[2]) - max(a[0], b[0]))
    h = max(0, min(a[3], b[3]) - max(a[1], b[1]))
    union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h
    return w * h / union if union else 0.0


def main():
    truth_dir, hyp_dir = map(pathlib.Path, sys.argv[1:3])
    fmt = sys.argv[4] if "--format" in sys.argv else "mojifolia"
    print("| language | chars | CER raw | CER NFC | lines | matched (IoU>=0.5) | missed |")
    print("|---|---|---|---|---|---|---|")
    cers = []
    for path in sorted(truth_dir.glob("*.json")):
        truth = json.loads(path.read_text(encoding="utf-8"))["lines"]
        hyp = load(hyp_dir / path.name, fmt)
        ref = "\n".join(l["text"] for l in truth)
        got = "\n".join(t for t, _ in hyp)
        raw = distance(ref, got) / len(ref)
        nfc = distance(*(unicodedata.normalize("NFC", s) for s in (ref, got))) / len(ref)
        free = list(range(len(hyp)))
        matched = 0
        for line in truth:
            best = max(free, key=lambda i: iou(line["box"], hyp[i][1]), default=None)
            if best is not None and iou(line["box"], hyp[best][1]) >= 0.5:
                free.remove(best)
                matched += 1
        cers.append(raw)
        print(f"| {path.stem} | {len(ref)} | {raw:.2%} | {nfc:.2%} | {len(hyp)} | "
              f"{matched}/{len(truth)} | {len(truth) - matched} |")
    if cers:
        print(f"\nmean CER {sum(cers) / len(cers):.2%}, worst {max(cers):.2%}")


if __name__ == "__main__":
    main()

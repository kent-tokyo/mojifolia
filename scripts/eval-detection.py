#!/usr/bin/env python3
"""Score text detection against line boxes.

usage: eval-detection.py <dir> [--models models/local-detect.toml] [--bin PATH]
                         [--max-side N]...

<dir> holds <name>.png or .jpg with <name>.json ({"lines": [{"box": [left, top,
right, bottom]}]}). Per --max-side it prints:
  precision, recall, Hmean  one to one matches with IoU >= 0.5
  clickable                 truth boxes whose center lies in exactly one
                            detected box that holds no other truth center
  ms                        median wall time of one process per image, which
                            includes loading the model
"""
import argparse
import json
import pathlib
import statistics
import subprocess
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent


def iou(a, b):
    w = max(0, min(a[2], b[2]) - max(a[0], b[0]))
    h = max(0, min(a[3], b[3]) - max(a[1], b[1]))
    union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h
    return w * h / union if union else 0.0


def holds(box, truth):
    x, y = (truth[0] + truth[2]) / 2, (truth[1] + truth[3]) / 2
    return box[0] <= x <= box[2] and box[1] <= y <= box[3]


def matches(truth, found):
    """One to one matches, best overlap first."""
    pairs = sorted(((iou(t, f), i, j) for i, t in enumerate(truth) for j, f in enumerate(found)),
                   reverse=True)
    used_t, used_f = set(), set()
    for score, i, j in pairs:
        if score < 0.5:
            break
        if i not in used_t and j not in used_f:
            used_t.add(i)
            used_f.add(j)
    return len(used_t)


def clickable(truth, found):
    count = 0
    for t in truth:
        hit = [f for f in found if holds(f, t)]
        count += len(hit) == 1 and sum(holds(hit[0], other) for other in truth) == 1
    return count


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("--models", default=str(ROOT / "models/local-detect.toml"))
    p.add_argument("--bin", default=str(ROOT / "target/release/mojifolia"))
    p.add_argument("--max-side", type=int, action="append")
    args = p.parse_args()
    images = sorted(x for x in args.dir.iterdir()
                    if x.suffix.lower() in (".png", ".jpg", ".jpeg") and x.with_suffix(".json").exists())
    if not images:
        raise SystemExit("no images with ground truth")
    print("| max side | images | lines | precision | recall | Hmean | clickable | p50 ms |")
    print("|---|---|---|---|---|---|---|---|")
    for side in args.max_side or [None]:
        lines = found_all = matched = clicked = 0
        times = []
        for image in images:
            truth = [l["box"] for l in json.loads(image.with_suffix(".json").read_text("utf-8"))["lines"]]
            command = [args.bin, "detect", str(image), "--models", args.models]
            if side:
                command += ["--max-side", str(side)]
            start = time.perf_counter()
            out = subprocess.run(command, capture_output=True, check=True).stdout
            times.append((time.perf_counter() - start) * 1000)
            found = []
            for region in json.loads(out)["regions"]:
                xs = [c["x"] for c in region["quad"]]
                ys = [c["y"] for c in region["quad"]]
                found.append((min(xs), min(ys), max(xs), max(ys)))
            lines += len(truth)
            found_all += len(found)
            matched += matches(truth, found)
            clicked += clickable(truth, found)
        precision = matched / found_all if found_all else 0.0
        recall = matched / lines
        hmean = 2 * precision * recall / (precision + recall) if matched else 0.0
        print(f"| {side or 'manifest'} | {len(images)} | {lines} | {precision:.1%} | {recall:.1%} | "
              f"{hmean:.1%} | {clicked / lines:.1%} | {statistics.median(times):.0f} |")


if __name__ == "__main__":
    main()

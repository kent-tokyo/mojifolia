#!/usr/bin/env python3
"""Rows and amounts read from the pages of make-financial.py.

usage: eval-financial.py <truth dir> <hyp dir>

<hyp dir> holds the JSON of `recognize --tables`, named like the truth. A row
is read when one line says its name and the lines level with it are its
amounts in order. "table" counts rows that one table row holds the same way.
"""
import json
import pathlib
import sys

truth_dir, hyp_dir = map(pathlib.Path, sys.argv[1:3])


def norm(s):
    table = str.maketrans({"（": "(", "）": ")", "，": ",", "：": ":", "−": "-"})
    return "".join(s.translate(table).split())


def level_rows(lines):
    """Lines grouped when their vertical centers fall inside each other."""
    boxes = []
    for line in lines:
        ys = [p["y"] for p in line["quad"]]
        xs = [p["x"] for p in line["quad"]]
        boxes.append((sum(ys) / 4, max(ys) - min(ys), min(xs), line["text"]))
    rows = []
    for box in sorted(boxes):
        if rows and box[0] - rows[-1][-1][0] < box[1] / 2:
            rows[-1].append(box)
        else:
            rows.append([box])
    return [[norm(b[3]) for b in sorted(row, key=lambda b: b[2])] for row in rows]


def found(rows, label, amounts):
    for cells in rows:
        cells = [c for c in cells if c]
        if label in cells:
            return cells[cells.index(label) + 1:] == amounts
    return False


total = {}
for path in sorted(truth_dir.glob("*.json")):
    truth = json.loads(path.read_text(encoding="utf-8"))
    page = json.loads((hyp_dir / path.name).read_text(encoding="utf-8"))
    rows = level_rows(page["lines"])
    table_rows = []
    for t in page["tables"]:
        for n in range(t["rows"]):
            table_rows.append([norm(c["text"]) for c in sorted(t["cells"], key=lambda c: c["col"]) if c["row"] == n])
    texts = [norm(line["text"]) for line in page["lines"]]
    score = total.setdefault((path.stem.split("-")[0], path.stem.split("-")[2]), [0] * 6)
    for row in truth["rows"]:
        label, amounts = norm(row["label"]), [norm(a) for a in row["amounts"]]
        score[0] += 1
        score[1] += found(rows, label, amounts)
        score[2] += found(table_rows, label, amounts)
        score[3] += label in texts
        for a in amounts:
            score[4] += 1
            score[5] += a in texts

print("| statement | image | rows read by position | rows read from tables | names exact | amounts exact |")
print("|---|---|---|---|---|---|")
for (kind, quality), s in sorted(total.items()):
    print(f"| {kind} | {quality} | {s[1]}/{s[0]} | {s[2]}/{s[0]} | {s[3]}/{s[0]} | {s[5]}/{s[4]} |")

#!/usr/bin/env python3
"""Reading order and ruby scores on tests/fixtures/layout.

usage: eval-layout.py <hyp_dir>   (mojifolia JSON named like the truth files)

Each truth line is matched to at most one predicted line by edit similarity
(at least 0.5). Order agreement is the share of matched truth pairs whose
predicted order is the same. Ruby F1 counts (ruby text, base text) pairs.
"""
import json
import pathlib
import sys

sys.dont_write_bytecode = True
exec((pathlib.Path(__file__).parent / "eval.py").read_text().split("def main")[0])

truth_dir = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures/layout"
print("| sample | CER | lines found | order agreement | ruby tp/fp/fn |")
print("|---|---|---|---|---|")
for path in sorted(truth_dir.glob("*.json")):
    truth = json.loads(path.read_text(encoding="utf-8"))["lines"]
    page = json.loads((pathlib.Path(sys.argv[1]) / path.name).read_text(encoding="utf-8"))
    hyp = sorted(page["lines"], key=lambda l: l["reading_order"])
    pairs = sorted(((1 - distance(t["text"], h["text"]) / max(len(t["text"]), len(h["text"]), 1), i, j)
                    for i, t in enumerate(truth) for j, h in enumerate(hyp)), reverse=True)
    match, used = {}, set()
    for score, i, j in pairs:
        if score >= 0.5 and i not in match and j not in used:
            match[i] = j
            used.add(j)
    found = [match[i] for i in sorted(match)]
    order = [a < b for k, a in enumerate(found) for b in found[k + 1:]]
    ref = "\n".join(l["text"] for l in truth)
    got = "\n".join(l["text"] for l in hyp)
    ids = {l["id"]: l["text"] for l in hyp}
    want = [(l["text"], l["parent"]) for l in truth if l.get("parent")]
    have = [(l["text"], ids[l["parent"]["line_id"]]) for l in hyp if l["parent"]]
    similar = lambda a, b: distance(a, b) <= 0.34 * max(len(a), len(b))
    left, tp = list(have), 0
    for ruby, base in want:
        hit = next((h for h in left if similar(ruby, h[0]) and similar(base, h[1])), None)
        if hit:
            left.remove(hit)
            tp += 1
    ruby = f"{tp}/{len(left)}/{len(want) - tp}" if want or have else "-"
    agreement = f"{sum(order)}/{len(order)}" if order else "-"
    print(f"| {path.stem} | {distance(ref, got) / len(ref):.2%} | {len(match)}/{len(truth)} | {agreement} | {ruby} |")

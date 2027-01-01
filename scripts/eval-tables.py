#!/usr/bin/env python3
"""Table and review scores.

usage: eval-tables.py <table_hyp_dir> <review_hyp_dir>

Cell position: same (row, col, row_span, col_span). Exact text: cell text equal
to the truth; "ignoring spaces" removes blanks first. Review: CER of the fixed
page samples before and after applying candidates, and the number of
candidates that changed a correct character.
"""
import json
import pathlib
import sys

sys.dont_write_bytecode = True
here = pathlib.Path(__file__).parent
exec((here / "eval.py").read_text().split("def main")[0])
root = here.resolve().parent / "tests/fixtures"

print("| table | grid | cells matched | exact text, filled | exact ignoring spaces | empty correct |")
print("|---|---|---|---|---|---|")
for path in sorted((root / "tables").glob("*.json")):
    truth = json.loads(path.read_text(encoding="utf-8"))
    page = json.loads((pathlib.Path(sys.argv[1]) / path.name).read_text(encoding="utf-8"))
    tables = page["tables"]
    got = {(c["row"], c["col"], c["row_span"], c["col_span"]): c["text"] for c in tables[0]["cells"]} if tables else {}
    want = {(c["row"], c["col"], c["row_span"], c["col_span"]): c["text"] for c in truth["cells"]}
    filled = [k for k in want if want[k]]
    empty = [k for k in want if not want[k]]
    squeeze = lambda s: s.replace(" ", "")
    grid = f"{tables[0]['rows']}x{tables[0]['cols']}" if tables else "none"
    print(f"| {path.stem} | {grid} | {sum(k in got for k in want)}/{len(want)} | "
          f"{sum(got.get(k) == want[k] for k in filled)}/{len(filled)} | "
          f"{sum(squeeze(got.get(k, '')) == squeeze(want[k]) for k in filled)}/{len(filled)} | "
          f"{sum(got.get(k) == '' for k in empty)}/{len(empty)} |")


def corrected(line):
    text = line["text"].encode()
    for c in sorted((c for c in line["candidates"] if c["range"]), key=lambda c: -c["range"][0]):
        s, e = c["range"]
        text = text[:s] + c["text"].encode() + text[e:]
    return text.decode()


print("\n| sample | CER before | CER after | candidates | wrong corrections | flags |")
print("|---|---|---|---|---|---|")
for path in sorted((root / "pages").glob("*.json")):
    ref = "\n".join(l["text"] for l in json.loads(path.read_text(encoding="utf-8"))["lines"])
    page = json.loads((pathlib.Path(sys.argv[2]) / path.name).read_text(encoding="utf-8"))
    lines = sorted(page["lines"], key=lambda l: l["reading_order"])
    before = distance(ref, "\n".join(l["text"] for l in lines))
    after = distance(ref, "\n".join(corrected(l) for l in lines))
    n = sum(1 for l in lines for c in l["candidates"] if c["range"])
    wrong = 0
    for l in lines:
        for c in (c for c in l["candidates"] if c["range"]):
            one = dict(l, candidates=[c])
            base = "\n".join(x["text"] for x in lines)
            changed = "\n".join(corrected(one) if x is l else x["text"] for x in lines)
            wrong += distance(ref, changed) > distance(ref, base)
    flags = sum(len(l["flags"]) for l in lines)
    print(f"| {path.stem} | {before / len(ref):.2%} | {after / len(ref):.2%} | {n} | {wrong} | {flags} |")

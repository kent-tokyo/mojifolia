#!/usr/bin/env python3
"""Score predictions (see run.py) against a folder of truth files.

usage: score.py <truth dir> <name>=<prediction dir>... [--base <name>] [--json FILE]

Per language and engine; every number is a total over the pages unless noted.
  cer, cer_ns     character error rate in reading order, with and without spaces
  recall, precision  characters found and characters right, ignoring order
  line_f1         detected lines matching a truth line with IoU >= 0.5
                  (line_p, line_r); only where the truth has boxes for lines
  line_cer        CER without spaces of the matched line pairs (recognition alone)
  order, continuity  reading order, mean over pages (scripts/order.py)
  cas_p, cas_r, cas_f1  CAS numbers with a valid check digit
  teds, teds_s    table similarity with and without the cell text, mean over tables
  sentences       share of reviewed sentences found (letters and digits only)
A missing or failed prediction counts as empty. With --base, each other engine
gets "cer_ns - base" with a 95% interval from 2000 bootstrap resamples of pages.
Only numbers are printed, never page text.
"""
import argparse
import collections
import html.parser
import importlib.util
import json
import pathlib
import random
import re
import sys
import unicodedata

HERE = pathlib.Path(__file__).resolve().parent
sys.dont_write_bytecode = True


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


order = load_module("order", HERE.parent / "scripts/order.py")
try:
    from rapidfuzz.distance import Levenshtein
    distance = Levenshtein.distance
except ImportError:
    distance = load_module("eval", HERE.parent / "scripts/eval.py").distance

nfc = lambda s: unicodedata.normalize("NFC", s)
bare = lambda s: "".join(s.split())
letters = lambda s: "".join(c for c in s if c.isalnum())

DASHES = str.maketrans({c: "-" for c in "‐‑‒–—―−ー"})
CAS = re.compile(r"(?<![0-9-])([0-9]{2,7})-([0-9]{2})-([0-9])(?![0-9-])")


def cas_numbers(texts):
    found = collections.Counter()
    for text in texts:
        for m in CAS.finditer(unicodedata.normalize("NFKC", text).translate(DASHES)):
            digits = (m[1] + m[2])[::-1]
            if sum((i + 1) * int(d) for i, d in enumerate(digits)) % 10 == int(m[3]):
                found[m[0]] += 1
    return found


def iou(a, b):
    w = max(0, min(a[2], b[2]) - max(a[0], b[0]))
    h = max(0, min(a[3], b[3]) - max(a[1], b[1]))
    union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h
    return w * h / union if union > 0 else 0.0


def match(truth, found):
    """One-to-one pairs with IoU >= 0.5, best first."""
    pairs = sorted(((iou(a["box"], b["box"]), i, j) for i, a in enumerate(truth)
                    for j, b in enumerate(found)), reverse=True)
    used_i, used_j, out = set(), set(), []
    for value, i, j in pairs:
        if value < 0.5:
            break
        if i not in used_i and j not in used_j:
            used_i.add(i)
            used_j.add(j)
            out.append((i, j))
    return out


# --- TEDS (Zhong et al. 2020) ---------------------------------------------

class Table(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.cells, self.row, self.col, self.open, self.taken = [], -1, 0, None, set()

    def handle_starttag(self, tag, attrs):
        if tag == "tr":
            self.row, self.col = self.row + 1, 0
        elif tag in ("td", "th"):
            a = dict(attrs)
            self.open = [max(self.row, 0), int(a.get("colspan") or 1), int(a.get("rowspan") or 1), ""]
        elif tag == "br" and self.open:
            self.open[3] += "\n"

    def handle_endtag(self, tag):
        if tag in ("td", "th") and self.open:
            self.cells.append(self.open)
            self.open = None

    def handle_data(self, data):
        if self.open:
            self.open[3] += data


def tree_of(table):
    """A table as rows of (colspan, rowspan, text), from HTML or a cell list."""
    if isinstance(table, str):
        parser = Table()
        parser.feed(table)
        rows = collections.defaultdict(list)
        for row, cs, rs, text in parser.cells:
            rows[row].append((cs, rs, bare(nfc(text))))
    else:
        rows = collections.defaultdict(list)
        for c in sorted(table, key=lambda c: (c["row"], c["col"])):
            rows[c["row"]].append((c["col_span"], c["row_span"], bare(nfc(c["text"]))))
    return [rows[r] for r in sorted(rows)]


def teds(truth, found, with_text):
    from apted import APTED, Config

    class Node:
        def __init__(self, tag, span=None, text="", children=()):
            self.tag, self.span, self.text, self.children = tag, span, text, list(children)

    class Cost(Config):
        def rename(self, a, b):
            if a.tag != b.tag or a.span != b.span:
                return 1.0
            if with_text and a.tag == "td" and (a.text or b.text):
                return distance(a.text, b.text) / max(len(a.text), len(b.text))
            return 0.0

        def children(self, node):
            return node.children

    def build(rows):
        node = Node("table", children=[Node("tr", children=[Node("td", (cs, rs), text) for cs, rs, text in row])
                                       for row in rows])
        return node, 1 + sum(1 + len(row) for row in rows)

    a, n = build(tree_of(truth))
    b, m = build(tree_of(found))
    return max(0.0, 1 - APTED(a, b, Cost()).compute_edit_distance() / max(n, m))


# --- pages ------------------------------------------------------------------

def score_page(truth, page):
    s = collections.Counter()
    means = collections.defaultdict(list)
    found = page.get("lines", []) if page else []
    s["pages"] = 1
    s["failed"] = int(page is None or page.get("failed", False))
    o = nfc("\n".join(x["text"] for x in found))
    if "must_contain" in truth:
        s["sentences"] = len(truth["must_contain"])
        s["sentences_found"] = sum(letters(nfc(c)) in letters(o) for c in truth["must_contain"])
        return s, means
    want = truth["lines"]
    t = nfc("\n".join(x["text"] for x in want))
    s["chars"], s["edits"] = len(t), distance(t, o)
    s["chars_ns"], s["edits_ns"] = len(bare(t)), distance(bare(t), bare(o))
    s["common"] = sum((collections.Counter(bare(t)) & collections.Counter(bare(o))).values())
    s["output_ns"] = len(bare(o))
    r = order.order_scores(t, o)
    if r:
        means["order"].append(r["order"])
        means["continuity"].append(r["continuity"])
    # Lines with boxes, on both sides, and a truth that is split into lines.
    if (truth.get("granularity", "line") == "line" and all(x.get("box") for x in want)
            and all(x.get("box") for x in found)):
        pairs = match(want, found)
        s["lines_truth"], s["lines_found"], s["lines_matched"] = len(want), len(found), len(pairs)
        for i, j in pairs:
            a, b = bare(nfc(want[i]["text"])), bare(nfc(found[j]["text"]))
            s["pair_chars"] += len(a)
            s["pair_edits"] += distance(a, b)
    cas_truth = collections.Counter(truth["cas"]) if "cas" in truth else cas_numbers([t])
    # PP-StructureV3 puts table HTML in its text: tags separate the cells.
    cas_found = cas_numbers([re.sub(r"<[^>]*>", "\n", o)] if o.strip() else
                            [re.sub(r"<[^>]*>", "\n", h) for h in (page or {}).get("tables", []) if isinstance(h, str)])
    s["cas_truth"] = sum(cas_truth.values())
    s["cas_found"] = sum(cas_found.values())
    s["cas_hit"] = sum((cas_truth & cas_found).values())
    if "tables" in truth:
        got = page.get("tables", []) if page else []
        for i, table in enumerate(truth["tables"]):
            means["teds"].append(teds(table, got[i], True) if i < len(got) else 0.0)
            means["teds_s"].append(teds(table, got[i], False) if i < len(got) else 0.0)
    return s, means


def ratio(a, b):
    return a / b if b else None


def summary(s, means):
    out = {"pages": s["pages"], "failed": s["failed"]}
    if s["sentences"]:
        out["sentences"] = ratio(s["sentences_found"], s["sentences"])
    if s["chars"]:
        out.update(cer=ratio(s["edits"], s["chars"]), cer_ns=ratio(s["edits_ns"], s["chars_ns"]),
                   recall=ratio(s["common"], s["chars_ns"]), precision=ratio(s["common"], s["output_ns"]))
    if s["lines_truth"]:
        p, r = ratio(s["lines_matched"], s["lines_found"]) or 0, ratio(s["lines_matched"], s["lines_truth"])
        out.update(line_p=p, line_r=r, line_f1=2 * p * r / (p + r) if p + r else 0.0,
                   line_cer=ratio(s["pair_edits"], s["pair_chars"]))
    if s["cas_truth"]:
        p, r = ratio(s["cas_hit"], s["cas_found"]) or 0, ratio(s["cas_hit"], s["cas_truth"])
        out.update(cas=s["cas_truth"], cas_p=p, cas_r=r, cas_f1=2 * p * r / (p + r) if p + r else 0.0,
                   cas_wrong=s["cas_found"] - s["cas_hit"])
    for name, values in means.items():
        out[name] = sum(values) / len(values)
        out[name + "_n"] = len(values)
    return out


def interval(base, other, rounds=2000):
    """95% interval of the CER-without-spaces difference over resampled pages."""
    rng = random.Random(0)
    keys = sorted(base)
    values = []
    for _ in range(rounds):
        pick = [rng.choice(keys) for _ in keys]
        chars = sum(base[k]["chars_ns"] for k in pick)
        values.append((sum(other[k]["edits_ns"] for k in pick) - sum(base[k]["edits_ns"] for k in pick)) / chars)
    values.sort()
    return values[int(rounds * 0.025)], values[int(rounds * 0.975) - 1]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("truth", type=pathlib.Path)
    p.add_argument("engines", nargs="+")
    p.add_argument("--base")
    p.add_argument("--json", type=pathlib.Path, help="also write totals and per-page counts")
    a = p.parse_args()
    truths = {f.name.removesuffix(".json").removesuffix(".checks"): json.loads(f.read_text(encoding="utf-8"))
              for f in sorted(a.truth.glob("*.json"))}
    pages, totals = {}, {}
    for item in a.engines:
        name, folder = item.split("=", 1)
        pages[name] = {}
        for stem, truth in truths.items():
            file = pathlib.Path(folder) / f"{stem}.json"
            page = json.loads(file.read_text(encoding="utf-8")) if file.exists() else None
            pages[name][stem] = (truth["language"], *score_page(truth, page))
        languages = sorted({v[0] for v in pages[name].values()})
        totals[name] = {}
        for lang in languages:
            s, means = collections.Counter(), collections.defaultdict(list)
            for l, counts, m in pages[name].values():
                if l == lang:
                    s.update(counts)
                    for k, v in m.items():
                        means[k] += v
            totals[name][lang] = summary(s, means)
    if a.base:
        for name in totals:
            if name == a.base:
                continue
            for lang, row in totals[name].items():
                base = {k: v[1] for k, v in pages[a.base].items() if v[0] == lang and v[1]["chars_ns"]}
                if base:
                    other = {k: pages[name][k][1] for k in base}
                    diff = (sum(v["edits_ns"] for v in other.values()) - sum(v["edits_ns"] for v in base.values()))
                    row["cer_ns_minus_base"] = diff / sum(v["chars_ns"] for v in base.values())
                    row["cer_ns_minus_base_95"] = interval(base, other)
    for name, rows in totals.items():
        for lang, row in rows.items():
            print(name, lang, " ".join(
                f"{k}={v:.4f}" if isinstance(v, float) else
                f"{k}=[{v[0]:.4f},{v[1]:.4f}]" if isinstance(v, tuple) else f"{k}={v}"
                for k, v in row.items()))
    if a.json:
        a.json.write_text(json.dumps(
            {"totals": totals, "pages": {n: {k: [v[0], dict(v[1]), dict(v[2])] for k, v in d.items()}
                                          for n, d in pages.items()}}, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()

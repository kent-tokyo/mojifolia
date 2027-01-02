#!/usr/bin/env python3
"""Score fields read from documents, the same way for every kind of document.

    fields.py <records.jsonl>... [--group KEY] [--show]

A record is one document:

    {"id": "...", "group": "publisher", "tags": {"standard": "IFRS"},
     "fields": [{"name": "total", "truth": 1100, "got": [1100], "flagged": false}]}

"got" holds the values returned for the field: empty when none was. "flagged"
means the reader said the value can not be trusted (a failed check, or
unreadable). "review" is the weaker request to have a person look at it. A field
whose truth is null must not be returned.

Each field is correct (any returned value equals the truth), wrong (values
returned, none right) or missing (nothing returned). "unnoticed" is the share
of wrong fields that were not flagged. Intervals are 95 % bootstrap intervals
over groups.
"""
import argparse
import json
import pathlib
import random
import sys


def outcome(field):
    if field["truth"] is None:
        return "wrong" if field["got"] else "correct"
    if field["truth"] in field["got"]:
        return "correct"
    return "wrong" if field["got"] else "missing"


def counts(record):
    c = dict(fields=0, correct=0, wrong=0, missing=0, unnoticed=0, returned=0, false_alarm=0, unseen=0, doubted=0)
    for field in record["fields"]:
        o = outcome(field)
        c["fields"] += 1
        c[o] += 1
        c["returned"] += bool(field["got"])
        flagged = field.get("flagged", False)
        c["unnoticed"] += o == "wrong" and not flagged
        c["false_alarm"] += o == "correct" and flagged
        review = field.get("review", False)
        c["unseen"] += o == "wrong" and not flagged and not review
        c["doubted"] += o == "correct" and (flagged or review)
    c["docs"] = 1 if c["fields"] else 0
    c["exact"] = 1 if c["fields"] and c["correct"] == c["fields"] else 0
    c["docs_unnoticed"] = 1 if c["unnoticed"] else 0
    c["empty"] = 0 if c["fields"] else 1
    return c


def add(parts):
    total = {}
    for part in parts:
        for key, value in part.items():
            total[key] = total.get(key, 0) + value
    return total


RATES = [
    ("fields correct", "correct", "fields"),
    ("documents exact", "exact", "docs"),
    ("fields missing", "missing", "fields"),
    ("fields wrong", "wrong", "fields"),
    ("wrong fields unnoticed", "unnoticed", "wrong"),
    ("returned values silently wrong", "unnoticed", "returned"),
    ("documents with a silent error", "docs_unnoticed", "docs"),
    ("right values flagged", "false_alarm", "correct"),
    ("wrong fields neither flagged nor up for review", "unseen", "wrong"),
    ("right values flagged or up for review", "doubted", "correct"),
]


def rate(c, num, den):
    return c.get(num, 0) / c[den] if c.get(den) else None


def interval(groups, num, den, rounds=2000):
    rng = random.Random(1)
    sample = []
    for _ in range(rounds):
        r = rate(add(rng.choices(groups, k=len(groups))), num, den)
        if r is not None:
            sample.append(r)
    sample.sort()
    if not sample:
        return None
    return sample[int(0.025 * len(sample))], sample[int(0.975 * len(sample)) - 1]


def report(records, title):
    groups = {}
    for r in records:
        groups.setdefault(r.get("group", r["id"]), []).append(counts(r))
    groups = [add(g) for g in groups.values()]
    total = add(groups)
    print(f"## {title}: {len(records)} documents, {len(groups)} publishers, "
          f"{total.get('fields', 0)} fields, {total.get('empty', 0)} without any\n")
    print("| measure | count | share | 95% interval |\n|---|---|---|---|")
    for name, num, den in RATES:
        r = rate(total, num, den)
        if r is None:
            print(f"| {name} | 0/0 | - | - |")
            continue
        low, high = interval(groups, num, den)
        print(f"| {name} | {total[num]}/{total[den]} | {r:.1%} | {low:.1%}-{high:.1%} |")
    print()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("records", nargs="+", type=pathlib.Path)
    p.add_argument("--group", help="also report by this tag")
    p.add_argument("--show", action="store_true", help="list wrong and missing fields (dev only)")
    a = p.parse_args()
    for path in a.records:
        records = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
        if a.show and any(r.get("tags", {}).get("split") not in (None, "dev") for r in records):
            sys.exit("--show is for dev records only")
        report(records, path.stem)
        if a.group:
            for value in sorted({str(r.get("tags", {}).get(a.group)) for r in records}):
                report([r for r in records if str(r.get("tags", {}).get(a.group)) == value],
                       f"{path.stem}, {a.group} {value}")
        if a.show:
            for r in records:
                for f in r["fields"]:
                    if outcome(f) != "correct":
                        print(r["id"], f["name"], "truth", f["truth"], "got", f["got"],
                              "flagged" if f.get("flagged") else "")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Fields of invoices and receipts read by `mojifolia read --invoice`, as records
for fields.py.

    documents.py <dir> <records.jsonl> [--bin PATH] [--models PATH] [--jobs 2]

<dir> holds documents (pdf, png, jpg), each with a truth file of the same name:

    {"key": "issuer",
     "fields": {"issuer": ["Name", "Another accepted spelling"],
                "date": "2026-03-31", "total": 1100, "tax": 100,
                "registration": "T1234567890123", "item_amounts": [300, 800]}}

A field that is left out is not assessed. A field that is null is not on the
document and must not be returned.
"""
import argparse
import concurrent.futures as cf
import json
import pathlib
import subprocess
import unicodedata


def text(s):
    return "".join(unicodedata.normalize("NFKC", s).split()).casefold()


def value(v):
    return v["parsed"].get("value") if v else None


def run(path, a):
    command = [a.bin, "read", str(path), "--invoice", "--models", a.models, "--lang", "ja"]
    done = subprocess.run(command, capture_output=True, text=True, timeout=900)
    if done.returncode or done.stdout.strip() == "null":
        return None
    return json.loads(done.stdout)


def returned(got, name):
    if name == "issuer":
        return value(got["issuer"]["name"])
    if name == "registration":
        return value(got["issuer"]["registration_number"])
    if name == "date":
        return value(got["issue_date"] or got["transaction_date"])
    if name == "total":
        return value(got["total"])
    if name == "tax":
        taxes = [value(line["tax"]) for line in got["tax_summary"] if line["tax"]]
        return sum(taxes) if taxes else None
    amounts = sorted(value(i["amount"]) for i in got["items"] if value(i["amount"]) is not None)
    return amounts or None


def record(path, a):
    truth = json.loads(path.with_suffix(".json").read_text(encoding="utf-8"))
    got = run(path, a)
    checks = [c for c in (got or {}).get("validation", {}).get("checks", []) if c["status"] == "failed"]
    involved = {f for c in checks for f in c.get("fields", [])}
    flags = {"total": "total" in involved, "tax": any(f.startswith("tax") for f in involved),
             "item_amounts": any(f.startswith("item") or f == "total" for f in involved),
             "registration": any(c["rule"].startswith("registration") for c in checks)}
    # Readers after 0.3.0 also name what they could not confirm, such as
    # "total_not_confirmed".
    review = (got or {}).get("validation", {}).get("review", [])
    doubted = {json.dumps(r, ensure_ascii=False) for r in review}
    fields = []
    for name, want in truth["fields"].items():
        one = returned(got, name) if got else None
        read = [] if one is None else [one]
        if name == "issuer" and want is not None:
            accepted = {text(w) for w in want}
            read = [want[0] if text(r) in accepted else r for r in read]
            want = want[0]
        stem = "items" if name == "item_amounts" else name
        in_review = any(f"{stem}_not_confirmed" in r for r in doubted)
        fields.append(dict(name=name, truth=want, got=read, flagged=flags.get(name, False), review=in_review))
    return dict(id=path.stem, group=truth.get("key", path.stem), fields=fields,
                tags=dict(split=path.parent.name.replace("-sealed", ""), read="yes" if got else "nothing"))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("records", type=pathlib.Path)
    p.add_argument("--bin", default="target/release/mojifolia")
    p.add_argument("--models", default="models/local-v6.toml")
    p.add_argument("--jobs", type=int, default=2)
    a = p.parse_args()
    paths = sorted(x for x in a.dir.iterdir()
                   if x.suffix.lower() in (".pdf", ".png", ".jpg", ".jpeg") and x.with_suffix(".json").exists())
    # One line per document as it is read, so that a stopped run continues.
    done = set()
    if a.records.exists():
        done = {json.loads(line)["id"] for line in a.records.read_text(encoding="utf-8").splitlines()}
    with cf.ThreadPoolExecutor(a.jobs) as pool, a.records.open("a", encoding="utf-8") as sink:
        for r in pool.map(lambda x: record(x, a), [x for x in paths if x.stem not in done]):
            sink.write(json.dumps(r, ensure_ascii=False) + "\n")
            sink.flush()


if __name__ == "__main__":
    main()

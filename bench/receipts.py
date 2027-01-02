#!/usr/bin/env python3
"""Lay out the receipts of JaWildText (llm-jp/jawildtext, receipt_kie,
Apache-2.0) as documents.py reads them, split by shop.

    receipts.py <parquet dir> <out dir> [--sets dev check]

<parquet dir> holds receipt_kie/train-0000?-of-00008.parquet from Hugging Face
(about 3.7 GB). Needs pyarrow. Only the named sets are written; leave final out
unless you are the one who scores it.
"""
import argparse
import json
import pathlib
import re
import sys
import unicodedata

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from split import split_of  # noqa: E402


def amount(s):
    found = re.findall(r"-?\d[\d,]*", unicodedata.normalize("NFKC", s or ""))
    return int(found[-1].replace(",", "")) if len(found) == 1 else None


def date(s):
    m = re.search(r"(20\d\d)\D{1,3}(\d{1,2})\D{1,3}(\d{1,2})", unicodedata.normalize("NFKC", s or ""))
    return f"{m[1]}-{int(m[2]):02}-{int(m[3]):02}" if m else None


def truth(fields):
    def get(name):
        return (fields.get(name) or {}).get("value")

    out = {}
    if get("store_name"):
        out["issuer"] = [get("store_name")]
    if date(get("date")):
        out["date"] = date(get("date"))
    for name, source in (("total", "total_amount"), ("tax", "tax_amount")):
        if amount(get(source)) is not None:
            out[name] = amount(get(source))
    items = sorted(x for x in (amount((i.get("item_price") or {}).get("value"))
                               for i in fields.get("line_items") or []) if x is not None)
    if items:
        out["item_amounts"] = items
    return out


def main():
    import pyarrow.parquet as pq

    p = argparse.ArgumentParser()
    p.add_argument("parquet", type=pathlib.Path)
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--sets", nargs="+", default=["dev", "check"], choices=["dev", "check", "final"])
    a = p.parse_args()
    for path in sorted(a.parquet.glob("*.parquet")):
        for batch in pq.ParquetFile(path).iter_batches(batch_size=16):
            for row in batch.to_pylist():
                fields = row["fields"] or {}
                store = (fields.get("store_name") or {}).get("value")
                key = ("".join(unicodedata.normalize("NFKC", store).split()) if store
                       else f"jawildtext/{row['image_id']}")
                split = split_of(key)
                if split not in a.sets:
                    continue
                folder = a.out / split
                folder.mkdir(parents=True, exist_ok=True)
                name = str(row["image_id"]).replace("/", "_")
                suffix = pathlib.Path(row["filename"] or "x.jpg").suffix or ".jpg"
                (folder / (name + suffix)).write_bytes(row["image"]["bytes"])
                (folder / (name + ".json")).write_text(
                    json.dumps(dict(key=key, fields=truth(fields)), ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()

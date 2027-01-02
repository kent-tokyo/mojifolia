#!/usr/bin/env python3
"""Character error rate on real Japanese handwriting.

usage: eval-handwriting.py <dir> <manifest> [--bin PATH]

Downloads 57 pages to <dir> on the first run: one short memo copied by 57 writers,
"Japanese Handwriting - Office Memo" by IngCrowd Inc.,
https://huggingface.co/datasets/IngCrowd/japanese-handwriting-office-memo,
CC BY-NC 4.0. Use them for measuring only, not for training, and do not put them
or anything trained on them into this repository. Odd pages are dev, even pages
are test. Spaces and full-width forms are ignored.
"""
import argparse
import pathlib
import re
import subprocess
import unicodedata

SOURCE = "https://huggingface.co/datasets/IngCrowd/japanese-handwriting-office-memo/resolve/main/images/"
TRUTH = "明日の会議は午後3時からです。資料をコピーして、受付に置いてください。"


def plain(text):
    return re.sub(r"\s", "", unicodedata.normalize("NFKC", text))


def distance(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


def main():
    parser = argparse.ArgumentParser(usage=__doc__.split("\n\n")[1])
    parser.add_argument("dir", type=pathlib.Path)
    parser.add_argument("manifest")
    parser.add_argument("--bin", default="target/release/mojifolia")
    args = parser.parse_args()
    args.dir.mkdir(parents=True, exist_ok=True)
    truth = plain(TRUTH)
    errors = {"dev": [], "test": []}
    for n in range(1, 58):
        page = args.dir / f"handwriting_{n:03}.jpg"
        if not page.exists():
            subprocess.run(["curl", "-sSfL", "--retry", "5", "-o", str(page), SOURCE + page.name], check=True)
        read = subprocess.run([args.bin, "recognize", str(page), "--models", args.manifest, "--lang", "ja"],
                              capture_output=True, text=True).stdout
        errors["dev" if n % 2 else "test"].append(distance(truth, plain(read)) / len(truth))
    for split, rates in errors.items():
        exact = sum(r == 0 for r in rates)
        print(f"{split}: {len(rates)} pages, CER {100 * sum(rates) / len(rates):.1f}%, {exact} without an error")


main()

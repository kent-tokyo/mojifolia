#!/usr/bin/env python3
"""Which set a source belongs to: dev, check or final.

    split.py <key>...

The key is one per publisher: the EDINET code of a filer; the registration
number of an invoice issuer, or its name without spaces; "<dataset>/<id>" for
a page of a public dataset. Material that had already been used for tuning or
scoring is dev, whatever its key says.

dev: look at anything and tune. check: look at totals only. final: score once
per release, never tune.
"""
import hashlib
import sys

SALT = "mojifolia-eval-1:"


def split_of(key):
    h = int(hashlib.sha256((SALT + key).encode()).hexdigest()[:8], 16) % 10
    return "dev" if h < 3 else "check" if h < 5 else "final"


if __name__ == "__main__":
    for key in sys.argv[1:]:
        print(key, split_of(key))

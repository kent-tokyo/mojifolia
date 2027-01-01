#!/usr/bin/env python3
"""Reading-order scores from two texts, independent of the engine and of its line boxes.

usage: order.py <truth.txt> <output.txt>

Both texts are normalized to NFC and lose all whitespace. An anchor is a run of
4 characters that occurs exactly once in the truth and exactly once in the
output, so misread and repeated text (figures, dashes) does not count.

order       share of anchor pairs in the same order in both texts. 1 is perfect.
            Falls when a large part of the page is in the wrong place.
continuity  share of anchors followed in the output by the same anchor as in the
            truth. 1 is perfect. Falls when columns or cells are interleaved.
breaks      number of anchors not followed by the right one.
coverage    anchors per 4-character run of the truth.

A page with fewer than 20 anchors has no score (None); report how many there
were. Average `order` and `continuity` over pages; add up `breaks`.
"""
import collections
import pathlib
import sys
import unicodedata

RUN = 4
MIN_ANCHORS = 20


def bare(text):
    return "".join(unicodedata.normalize("NFC", text).split())


def runs(text):
    return [text[i:i + RUN] for i in range(len(text) - RUN + 1)]


def order_scores(truth, output):
    want, got = runs(bare(truth)), runs(bare(output))
    once = lambda items: {k for k, n in collections.Counter(items).items() if n == 1}
    both = once(want) & once(got)
    n = len(both)
    if n < MIN_ANCHORS:
        return None
    rank = {run: i for i, run in enumerate(r for r in got if r in both)}
    ranks = [rank[r] for r in want if r in both]
    # Count pairs in the wrong order with a Fenwick tree.
    tree, wrong = [0] * (n + 1), 0
    for seen, r in enumerate(ranks):
        before, i = 0, r + 1
        while i:
            before += tree[i]
            i &= i - 1
        wrong += seen - before
        i = r + 1
        while i <= n:
            tree[i] += 1
            i += i & -i
    breaks = sum(b != a + 1 for a, b in zip(ranks, ranks[1:]))
    return {"order": 1 - wrong / (n * (n - 1) / 2), "continuity": 1 - breaks / (n - 1),
            "breaks": breaks, "coverage": n / len(want)}


if __name__ == "__main__":
    print(order_scores(*(pathlib.Path(p).read_text(encoding="utf-8") for p in sys.argv[1:3])))

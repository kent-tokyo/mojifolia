#!/usr/bin/env python3
"""Check that hOCR, ALTO, TSV and PAGE output is read like Tesseract's.

usage: check-formats.py <image> --lang ja [--manifest models/local-v6.toml] [--bin PATH]
                        [--tessdata models/tessdata/fast] [--schemas DIR]

One reader per format takes the output of both programs. The lines, words and
boxes of mojifolia must also agree between the formats and with its JSON.
--schemas DIR holds alto.xsd and page.xsd (with what they import) and checks
the XML with xmllint. Tesseract is checked only when --tessdata is given.
"""
import argparse
import json
import pathlib
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
TESSERACT = {"ja": "jpn", "zh-Hans": "chi_sim", "zh-Hant": "chi_tra", "ko": "kor"}
LINE_CLASSES = {"ocr_line", "ocr_header", "ocr_caption", "ocr_textfloat"}


def local(tag):
    return tag.rsplit("}", 1)[-1]


# Each reader returns lines as (box, [(word, box, confidence in 0..100 or None)]).


def read_tsv(text):
    rows = text.split("\n")
    assert rows[0].split("\t") == ("level page_num block_num par_num line_num word_num "
                                   "left top width height conf text").split(), "TSV header"
    lines = {}
    for row in rows[1:]:
        if not row:
            continue
        f = row.split("\t")
        assert len(f) == 12, "TSV columns"
        left, top, width, height = map(int, f[6:10])
        box = (left, top, left + width, top + height)
        if f[0] == "4":
            lines[tuple(f[1:5])] = (box, [])
        elif f[0] == "5":
            conf = float(f[10])
            lines[tuple(f[1:5])][1].append((f[11], box, None if conf < 0 else conf))
    return list(lines.values())


def title(element):
    parts = (p.strip().split(" ", 1) for p in element.get("title", "").split(";"))
    return {p[0]: p[1] if len(p) > 1 else "" for p in parts}


def read_hocr(text):
    lines = []
    for element in ET.fromstring(text.encode()).iter():
        if element.get("class") in LINE_CLASSES:
            words = []
            for word in element.iter():
                if word.get("class") == "ocrx_word":
                    t = title(word)
                    conf = float(t["x_wconf"]) if "x_wconf" in t else None
                    words.append(("".join(word.itertext()),
                                  tuple(map(int, t["bbox"].split())), conf))
            lines.append((tuple(map(int, title(element)["bbox"].split())), words))
    return lines


def read_alto(text):
    def box(e):
        left, top, width, height = (int(float(e.get(k))) for k in ("HPOS", "VPOS", "WIDTH", "HEIGHT"))
        return left, top, left + width, top + height

    lines = []
    for element in ET.fromstring(text.encode()).iter():
        if local(element.tag) == "TextLine":
            words = [(s.get("CONTENT"), box(s),
                      float(s.get("WC")) * 100 if s.get("WC") else None)
                     for s in element if local(s.tag) == "String" and s.get("CONTENT")]
            lines.append((box(element), words))
    return lines


def read_page(text):
    def box(e):
        coords = next(c for c in e if local(c.tag) == "Coords")
        points = [tuple(map(int, p.split(","))) for p in coords.get("points").split()]
        xs, ys = zip(*points)
        return min(xs), min(ys), max(xs), max(ys)

    def text_of(e):
        equiv = next(c for c in e if local(c.tag) == "TextEquiv")
        conf = equiv.get("conf")
        return "".join(equiv[0].itertext()), float(conf) * 100 if conf else None

    lines = []
    for element in ET.fromstring(text.encode()).iter():
        if local(element.tag) == "TextLine":
            words = []
            for word in element:
                if local(word.tag) == "Word":
                    content, conf = text_of(word)
                    words.append((content, box(word), conf))
            lines.append((box(element), words))
    return lines


READERS = {"tsv": read_tsv, "hocr": read_hocr, "alto": read_alto, "page": read_page}
SCHEMAS = {"alto": "alto.xsd", "page": "page.xsd"}


def run(command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def validate(schemas, fmt, output):
    if not schemas or fmt not in SCHEMAS:
        return
    with tempfile.NamedTemporaryFile("w", suffix=".xml", encoding="utf-8") as f:
        f.write(output)
        f.flush()
        run(["xmllint", "--noout", "--schema", str(schemas / SCHEMAS[fmt]), f.name])


def summary(lines):
    words = [w for _, ws in lines for w in ws]
    scored = sum(w[2] is not None for w in words)
    return f"{len(lines)} lines, {len(words)} words, {scored} with confidence"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("image")
    p.add_argument("--lang", required=True, choices=TESSERACT)
    p.add_argument("--manifest", default=str(HERE.parent / "models/local-v6.toml"))
    p.add_argument("--bin", default=str(HERE.parent / "target/release/mojifolia"))
    p.add_argument("--tessdata")
    p.add_argument("--schemas", type=pathlib.Path)
    args = p.parse_args()

    base = [args.bin, "recognize", args.image, "--models", args.manifest, "--lang", args.lang,
            "--format"]
    page = json.loads(run(base + ["json"]))
    expected = sorted(page["lines"], key=lambda l: l["reading_order"])
    first = None
    for fmt, reader in READERS.items():
        output = run(base + [fmt])
        validate(args.schemas, fmt, output)
        lines = reader(output)
        assert len(lines) == len(expected), f"{fmt}: line count"
        for (box, words), line in zip(lines, expected):
            assert [w[0] for w in words] == line["text"].split(), f"{fmt}: words of {line['id']}"
            xs = [q["x"] for q in line["quad"]]
            ys = [q["y"] for q in line["quad"]]
            want = (min(xs), min(ys), max(xs), max(ys))
            want = [max(0, min(v, page[d])) for v, d in zip(want, ("width", "height") * 2)]
            assert all(abs(a - b) <= 1 for a, b in zip(box, want)), f"{fmt}: box of {line['id']}"
        if first is None:
            first = lines
        else:
            for (_, a), (_, b) in zip(first, lines):
                for x, y in zip(a, b):
                    assert x[1] == y[1], f"{fmt}: word box differs from TSV"
                    assert (x[2] is None) == (y[2] is None) and (
                        x[2] is None or abs(x[2] - y[2]) <= 0.5), f"{fmt}: confidence differs"
        print(f"mojifolia {fmt}: ok, {summary(lines)}")

    if args.tessdata:
        with tempfile.TemporaryDirectory() as work:
            out = pathlib.Path(work) / "out"
            run(["tesseract", args.image, str(out), "--tessdata-dir", args.tessdata,
                 "-l", TESSERACT[args.lang], "--psm", "6", "-c", "tessedit_create_tsv=1",
                 "-c", "tessedit_create_hocr=1", "-c", "tessedit_create_alto=1"])
            for fmt, suffix in (("tsv", ".tsv"), ("hocr", ".hocr"), ("alto", ".xml")):
                output = out.with_suffix(suffix).read_text(encoding="utf-8")
                print(f"tesseract {fmt}: read, {summary(READERS[fmt](output))}")


main()

#!/usr/bin/env python3
"""Rebuild the public evaluation pages from their original publishers.

usage: fetch-public.py <out dir> [--set ndl-pdm|wikisource|cjk-ocr-benchmark|kdoc] [--limit N]

public-set.json lists the pages. Nothing is redistributed from this repository:
images and transcriptions are downloaded and converted here, and each page's
transcription is checked against a SHA-256 (a mismatch is reported and the page
is not written). Writes <out>/<set>/<dev|test>/<lang>/. Needs Pillow; kdoc
needs pdftoppm (poppler-utils). Wikimedia limits downloads, so wikisource
takes about half a minute per page. Terms of each source: see README.md.
"""
import argparse
import hashlib
import io
import json
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
AGENT = "mojifolia-bench/1.0 (offline OCR benchmark; low volume)"
NDL = "https://lab.ndl.go.jp/dataset/pdm_ocr_dataset/line/tosho_all_linejson.zip"
CJK = "https://raw.githubusercontent.com/paulexi/cjk-ocr-benchmark/main/real_scans"
KDOC = "https://huggingface.co/datasets/ONTHEIT/KDoc-OCRBench-V2/resolve/e94ba5be6b3c6ec4fed85b0789fc73395f6930fb/"


def get(url, headers={}):
    for attempt in range(6):
        try:
            request = urllib.request.Request(url, headers={"User-Agent": AGENT, **headers})
            with urllib.request.urlopen(request, timeout=60) as r:
                return r.read()
        except (urllib.error.URLError, TimeoutError) as e:
            if attempt == 5:
                raise
            wait = getattr(e, "headers", None) and e.headers.get("retry-after")
            time.sleep(min(int(wait or 15), 90) + 2)


def write(folder, entry, suffix, record, text):
    if hashlib.sha256(text.encode()).hexdigest() != entry["truth_sha256"]:
        print(f"{entry['name']}: transcription differs from the recorded one, skipped", file=sys.stderr)
        return False
    (folder / (entry["name"] + suffix)).write_text(json.dumps(record, ensure_ascii=False, indent=1), encoding="utf-8")
    return True


def page_record(entry, lines):
    return {"language": entry["lang"], "granularity": entry["granularity"], "flags": entry["flags"], "lines": lines}


# --- National Diet Library: one 5 GB zip, read by byte range -----------------

class Remote(io.RawIOBase):
    def __init__(self, url):
        request = urllib.request.Request(url, method="HEAD", headers={"User-Agent": AGENT})
        with urllib.request.urlopen(request, timeout=60) as r:
            self.size = int(r.headers["content-length"])
        self.url, self.pos, self.start, self.buffer = url, 0, 0, b""

    def seekable(self):
        return True

    def readable(self):
        return True

    def tell(self):
        return self.pos

    def seek(self, offset, whence=0):
        self.pos = {0: 0, 1: self.pos, 2: self.size}[whence] + offset
        return self.pos

    def read(self, n=-1):
        if n < 0:
            n = self.size - self.pos
        if not (self.start <= self.pos and self.pos + n <= self.start + len(self.buffer)):
            end = min(self.size, self.pos + max(n, 1 << 18)) - 1
            self.start, self.buffer = self.pos, get(self.url, {"Range": f"bytes={self.pos}-{end}"})
        data = self.buffer[self.pos - self.start:self.pos - self.start + n]
        self.pos += len(data)
        return data


def box(q):
    return [min(q["x1"], q["x4"]), min(q["y1"], q["y2"]), max(q["x2"], q["x3"]), max(q["y3"], q["y4"])]


def ndl(entry, folder, cache={}):
    from PIL import Image, ImageDraw
    if "zip" not in cache:
        archive = zipfile.ZipFile(Remote(NDL))
        cache["zip"] = archive
        cache["images"] = {(pathlib.Path(n).parent.name, pathlib.Path(n).stem): n
                           for n in archive.namelist() if not n.endswith(("/", ".json"))}
    path = pathlib.Path(entry["file"])
    data = json.loads(cache["zip"].read(entry["file"]))
    image = Image.open(io.BytesIO(cache["zip"].read(cache["images"][path.parent.name, path.stem]))).convert("RGB")
    ignore = data.get("dontcare") or []
    ignore = [q for e in ignore for q in (e if isinstance(e, list) else [e])]
    ignore = [box(q.get("quad", q)) for q in ignore]
    lines = [{"text": b["text"], "box": box(b["quad"]), "direction": b["orientation"]}
             for b in data["boxes"] if b["text"].strip()]
    scale = min(1, 4000 / max(image.size))
    if scale < 1:
        image = image.resize((round(image.width * scale), round(image.height * scale)), Image.Resampling.LANCZOS)
    for item in lines:
        item["box"] = [round(v * scale) for v in item["box"]]
    draw = ImageDraw.Draw(image)
    for zone in ([round(v * scale) for v in z] for z in ignore):
        # "Do not care" zones are painted white unless labelled text is inside.
        if not any(min(zone[2], x["box"][2]) - max(zone[0], x["box"][0]) > 2 and
                   min(zone[3], x["box"][3]) - max(zone[1], x["box"][1]) > 2 for x in lines):
            draw.rectangle(zone, fill=(255, 255, 255))
    if write(folder, entry, ".json", page_record(entry, lines), "\n".join(x["text"] for x in lines)):
        image.save(folder / (entry["name"] + ".jpg"), quality=90)


# --- Wikisource ---------------------------------------------------------------

# Templates that only position or style their argument.
DROP = {"여백", "gap", "dhr", "rule", "pad", "nop", "-", "—"}
SPACED = {"lsp", "ls", "letter-spacing", "spaced"}


def strip_templates(text):
    for _ in range(60):
        m = re.search(r"\{\{([^{}]*)\}\}", text)
        if not m:
            return text
        parts = m.group(1).split("|")
        name = parts[0].strip().lower()
        args = [re.sub(r"^\d+=", "", x) for x in parts[1:] if not re.match(r"^\s*[a-z_-]+\s*=", x)]
        if name in DROP:
            out = ""
        elif name in SPACED:
            out = "".join(args[1:] if args and re.match(r"^[\d.]+(em|px)?$", args[0]) else args)
        elif name in ("rh", "runningheader"):
            out = "\n".join(x for x in args if x.strip())
        else:
            args = [x for x in args if not re.match(r"^\s*[-\d.]+\s*(em|px|%)?\s*$", x)] or args
            out = args[0] if args else ""
        text = text[:m.start()] + out + text[m.end():]
    return text


def wikitext_lines(text):
    text = re.sub(r"<pagequality[^>]*/>|</?(noinclude|onlyinclude|includeonly)>|<references */>|<section[^>]*>", "", text)
    text = re.sub(r"-\{([^{}|:;]*)\}-", r"\1", text)
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    text = strip_templates(re.sub(r"<br\s*/?>", "\n", text))
    text = re.sub(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]", r"\1", text)
    text = re.sub(r"</?(div|span|center|big|small|p|u|b|i|s|poem|references|sup|sub|section)\b[^>]*>", "", text,
                  flags=re.I).replace("'''", "").replace("''", "")
    lines = []
    for line in text.split("\n"):
        line = re.sub(r"^\s*=+\s*(.*?)\s*=+\s*$", r"\1", line)
        line = re.sub(r"^[:;*#]+", "", line).replace("__NOEDITSECTION__", "").replace("&nbsp;", " ").strip(" \u3000\t")
        if line:
            lines.append(line)
    return lines


def wikisource(entry, folder):
    query = urllib.parse.urlencode({"action": "query", "revids": entry["revid"], "prop": "revisions",
                                    "rvprop": "content", "rvslots": "main", "format": "json", "formatversion": 2})
    data = json.loads(get("https://zh.wikisource.org/w/api.php?" + query))
    text = data["query"]["pages"][0]["revisions"][0]["slots"]["main"]["content"]
    lines = [{"text": x} for x in wikitext_lines(text)]
    # The image first, so that a refused download leaves no half page behind.
    time.sleep(20)
    image = get(entry["image"])
    if write(folder, entry, ".json", page_record(entry, lines), "\n".join(x["text"] for x in lines)):
        (folder / (entry["name"] + ".jpg")).write_bytes(image)


# --- cjk-ocr-benchmark (CC0) --------------------------------------------------

def cjk(entry, folder):
    text = get(f"{CJK}/ground_truth/{entry['name']}.txt").decode("utf-8")
    lines = [{"text": x} for x in text.split("\n") if x.strip()]
    if write(folder, entry, ".json", page_record(entry, lines), "\n".join(x["text"] for x in lines)):
        (folder / (entry["name"] + ".jpg")).write_bytes(get(f"{CJK}/images/{entry['name']}_scan.jpg"))


# --- KDoc-OCRBench-V2: sentences that must appear on the page -----------------

def kdoc(entry, folder, cache={}):
    if not cache:
        for row in get(KDOC + "text_present.jsonl").decode("utf-8").splitlines():
            record = json.loads(row)
            cache.setdefault(record["pdf"], []).append(record["text"])
    checks = cache[entry["file"].removeprefix("pdfs/")]
    record = {"language": "ko", "must_contain": checks}
    if write(folder, entry, ".checks.json", record, "\n".join(checks)):
        pdf = folder / (entry["name"] + ".pdf")
        pdf.write_bytes(get(KDOC + urllib.parse.quote(entry["file"])))
        subprocess.run(["pdftoppm", "-r", "200", "-scale-to", "3000", "-singlefile", "-jpeg", "-jpegopt",
                        "quality=90", str(pdf), str(folder / entry["name"])], check=True, timeout=120)
        pdf.unlink()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--set", choices=["ndl-pdm", "wikisource", "cjk-ocr-benchmark", "kdoc"])
    p.add_argument("--limit", type=int, help="pages per set, for a quick check")
    a = p.parse_args()
    fetch = {"ndl-pdm": ndl, "wikisource": wikisource, "cjk-ocr-benchmark": cjk, "kdoc": kdoc}
    done, failed = {}, 0
    for entry in json.loads((HERE / "public-set.json").read_text(encoding="utf-8")):
        kind = entry["set"]
        if a.set not in (None, kind) or (a.limit and done.get(kind, 0) >= a.limit):
            continue
        done[kind] = done.get(kind, 0) + 1
        folder = a.out / kind / entry["part"] / entry["lang"]
        folder.mkdir(parents=True, exist_ok=True)
        if list(folder.glob(entry["name"] + ".jpg")):
            continue
        try:
            fetch[kind](entry, folder)
        except Exception as e:  # keep going; report at the end
            failed += 1
            print(f"{entry['name']}: {type(e).__name__}: {e}", file=sys.stderr)
    print(f"pages requested: {done}, errors: {failed}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Pages in handwriting-like fonts, to notice regressions.

usage: make-handwriting.py <font dir> <out dir>   writes <out>/dev and <out>/test

Fonts are much easier to read than real handwriting. Do not quote accuracy
from these pages. Download the fonts below from https://github.com/google/fonts
(check each font's licence) into <font dir> as <name>-Regular.ttf. Dev and test
share no font or sentence, except zh-Hant fonts are one per split.
"""
import json
import pathlib
import random
import sys

from PIL import Image, ImageDraw, ImageFont

source = pathlib.Path(__file__).with_name("make-eval.py").read_text(encoding="utf-8")
shared = {"__name__": "shared"}
exec(source.rsplit("\nmain()", 1)[0], shared)
TEXT = shared["TEXT"]

FONTS = {  # language: (dev, test)
    "ja": (["Yomogi", "KleeOne"], ["ZenKurenaido", "HachiMaruPop", "YujiBoku"]),
    "zh-Hans": (["LongCang", "MaShanZheng"], ["ZhiMangXing", "LiuJianMaoCao"]),
    "zh-Hant": (["LXGWWenKaiTC"], ["Iansui"]),
    "ko": (["NanumPenScript", "Gaegu"],
           ["NanumBrushScript", "HiMelody", "GamjaFlower", "EastSeaDokdo"]),
}


def page(fonts, lang, split, n):
    rng = random.Random(f"hw/{lang}/{split}/{n}")
    name = FONTS[lang][split == "test"][n % len(FONTS[lang][split == "test"])]
    size = rng.choice([32, 38, 44])
    font = ImageFont.truetype(str(fonts / f"{name}-Regular.ttf"), size)
    missing = bytes(font.getmask("\U0010fffe"))

    def drawable(text):
        return all(c in " \u3000" or (font.getbbox(c) != (0, 0, 0, 0)
                   and bytes(font.getmask(c)) != missing) for c in text)

    texts = []
    for template in TEXT[lang][split == "test"::2]:
        text = template.format(
            n=rng.randint(2, 28), m=rng.randint(1, 9),
            c=f"{rng.choice('ABKXZ')}{rng.choice('BCDFT')}-{rng.randint(10, 999)}")
        if drawable(text):
            texts.append(text)
    texts = rng.sample(texts, min(len(texts), 8))
    gap = int(size * 2.1)
    image = Image.new("RGB", (1000, 100 + gap * len(texts)), "white")
    draw = ImageDraw.Draw(image)
    lines = []
    for i, text in enumerate(texts):
        origin = (rng.randint(40, 90), 50 + i * gap)
        draw.text(origin, text, font=font, fill=(30, 30, 50))
        lines.append({"text": text, "box": list(map(int, draw.textbbox(origin, text, font=font)))})
    return image, {"language": lang, "font": name, "lines": lines}


def main():
    fonts, out = map(pathlib.Path, sys.argv[1:3])
    for split in ("dev", "test"):
        directory = out / split
        directory.mkdir(parents=True, exist_ok=True)
        for lang in FONTS:
            for n in range(12):
                image, truth = page(fonts, lang, split, n)
                image.save(directory / f"{lang}-{n:02}.png")
                (directory / f"{lang}-{n:02}.json").write_text(
                    json.dumps(truth, ensure_ascii=False), encoding="utf-8")


main()

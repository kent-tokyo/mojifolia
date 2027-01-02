#!/usr/bin/env python3
"""Synthetic composition tables as found in safety data sheets, 4 languages.

usage: make-sds.py <out dir>

Writes 48 pages (12 per language): <name>.png and <name>.json with the text
lines and boxes, the table cells and the CAS numbers on the page. Half the
tables are ruled, half are not; some have a merged note row. CAS numbers have
valid check digits. Deterministic for a given Pillow and font set. Needs the
Noto CJK fonts.
"""
import json
import pathlib
import random
import sys

from PIL import Image, ImageDraw, ImageFont

NOTO = "/usr/share/fonts/opentype/noto/Noto{}CJK-Regular.ttc"
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}
WORDS = {
    "ja": (["化学名", "CAS番号", "含有量 (%)"], "3. 組成及び成分情報",
           ["エタノール", "アセトン", "トルエン", "キシレン", "酢酸エチル", "水酸化ナトリウム", "塩化ナトリウム",
            "イソプロピルアルコール", "メタノール", "酸化チタン", "二酸化けい素", "エチルベンゼン"],
           "上記以外の成分は非開示です。"),
    "zh-Hans": (["化学品名称", "CAS号", "含量 (%)"], "3. 成分/组成信息",
                ["乙醇", "丙酮", "甲苯", "二甲苯", "乙酸乙酯", "氢氧化钠", "氯化钠", "异丙醇", "甲醇", "二氧化钛",
                 "二氧化硅", "乙苯"], "其他成分不予公开。"),
    "zh-Hant": (["化學品名稱", "CAS編號", "含量 (%)"], "3. 成分辨識資料",
                ["乙醇", "丙酮", "甲苯", "二甲苯", "乙酸乙酯", "氫氧化鈉", "氯化鈉", "異丙醇", "甲醇", "二氧化鈦",
                 "二氧化矽", "乙苯"], "其他成分不予公開。"),
    "ko": (["화학물질명", "CAS 번호", "함유량 (%)"], "3. 구성성분의 명칭 및 함유량",
           ["에탄올", "아세톤", "톨루엔", "자일렌", "아세트산에틸", "수산화나트륨", "염화나트륨", "이소프로필알코올",
            "메탄올", "이산화티타늄", "이산화규소", "에틸벤젠"], "그 밖의 성분은 비공개입니다."),
}


def cas(rng):
    head = str(rng.randint(50, 9999999))[:rng.randint(2, 7)]
    mid = f"{rng.randint(0, 99):02}"
    digits = (head + mid)[::-1]
    return f"{head}-{mid}-{sum((i + 1) * int(d) for i, d in enumerate(digits)) % 10}"


def page(lang, n):
    rng = random.Random(f"sds/{lang}/{n}")
    header, title, names, note = WORDS[lang]
    size = rng.choice([22, 24, 28])
    font = ImageFont.truetype(NOTO.format("Sans" if n % 2 == 0 else "Serif"), size, index=FACE[lang])
    ruled = n % 4 < 2
    rows = [header] + [[name, cas(rng), f"{rng.randint(1, 40)} - {rng.randint(41, 99)}"]
                       for name in rng.sample(names, rng.randint(3, 8))]
    merged = n % 3 == 0
    xs = [60, 460, 720, 940]
    height = int(size * rng.uniform(1.9, 2.4))
    top = 130
    total = len(rows) + merged
    image = Image.new("RGB", (1000, top + total * height + 60), "white")
    draw = ImageDraw.Draw(image)
    lines, cells = [], []

    def put(x, y, text):
        draw.text((x, y), text, font=font, fill=(20, 20, 20))
        lines.append({"text": text, "box": list(draw.textbbox((x, y), text, font=font))})

    put(60, 60, title)
    for r, row in enumerate(rows):
        y = top + r * height
        for c, text in enumerate(row):
            if ruled:
                draw.rectangle([xs[c], y, xs[c + 1], y + height], outline=(0, 0, 0), width=2)
            put(xs[c] + 12, y + (height - size) // 2 - 3, text)
            cells.append({"row": r, "col": c, "row_span": 1, "col_span": 1, "text": text})
    if merged:
        y = top + len(rows) * height
        if ruled:
            draw.rectangle([xs[0], y, xs[3], y + height], outline=(0, 0, 0), width=2)
        put(xs[0] + 12, y + (height - size) // 2 - 3, note)
        cells.append({"row": len(rows), "col": 0, "row_span": 1, "col_span": 3, "text": note})
    return image, {"language": lang, "ruled": ruled, "lines": lines, "tables": [cells],
                   "cas": [row[1] for row in rows[1:]]}


def main():
    out = pathlib.Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for lang in WORDS:
        for n in range(12):
            image, truth = page(lang, n)
            image.save(out / f"{lang}-{n:02}.png")
            (out / f"{lang}-{n:02}.json").write_text(json.dumps(truth, ensure_ascii=False), encoding="utf-8")


main()

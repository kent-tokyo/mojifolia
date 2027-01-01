#!/usr/bin/env python3
"""Table samples with truth cells: ruled (merged, empty, two-line cells) and
unruled, one per language. Same font terms as make-fixtures.py."""
import json
import pathlib
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}
out = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures/tables"
out.mkdir(parents=True, exist_ok=True)
WORDS = {
    "ja": ["品名と仕様", "数量", "保管条件", "型番 AB-012", "25", "冷暗所", "直射日光を避ける", "温度 −20 °C", "試薬ロット", "0.05 %"],
    "zh-Hans": ["品名与规格", "数量", "储存条件", "型号 AB-012", "25", "阴凉处", "避免阳光直射", "温度 −20 °C", "试剂批号", "0.05 %"],
    "zh-Hant": ["品名與規格", "數量", "儲存條件", "型號 AB-012", "25", "陰涼處", "避免陽光直射", "溫度 −20 °C", "試劑批號", "0.05 %"],
    "ko": ["품명과 사양", "수량", "보관 조건", "모델 AB-012", "25", "냉암소", "직사광선 차단", "온도 −20 °C", "시약 번호", "0.05 %"],
}
XS = [40, 330, 500, 860]
YS = [40, 110, 180, 290, 360]

for lang, w in WORDS.items():
    font = ImageFont.truetype(FONT, 28, index=FACE[lang])
    # Ruled: row 3 merges columns 1-2, column 0 merges rows 1-2.
    cells = [(0, 0, 1, 1, w[0]), (0, 1, 1, 1, w[1]), (0, 2, 1, 1, w[2]),
             (1, 0, 2, 1, w[3]), (1, 1, 1, 1, w[4]), (1, 2, 1, 1, w[5]),
             (2, 1, 1, 1, ""), (2, 2, 1, 1, w[6] + "\n" + w[7]),
             (3, 0, 1, 1, w[8]), (3, 1, 1, 2, w[9])]
    page = Image.new("RGB", (900, 400), "white")
    draw = ImageDraw.Draw(page)
    for row, col, rs, cs, text in cells:
        draw.rectangle([XS[col], YS[row], XS[col + cs], YS[row + rs]], outline=(0, 0, 0), width=2)
        for i, part in enumerate(text.split("\n")):
            if part:
                draw.text((XS[col] + 14, YS[row] + 14 + i * 44), part, font=font, fill=(20, 20, 20))
    page.save(out / f"ruled-{lang}.png", optimize=True)
    (out / f"ruled-{lang}.json").write_text(json.dumps(
        {"rows": 4, "cols": 3, "cells": [dict(row=r, col=c, row_span=a, col_span=b, text=t)
                                          for r, c, a, b, t in cells]},
        ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    # Unruled: three columns, four rows.
    rows = [[w[0], w[1], w[2]], [w[3], w[4], w[5]], [w[8], "3", w[6]], [w[7], "12", w[9]]]
    page = Image.new("RGB", (900, 300), "white")
    draw = ImageDraw.Draw(page)
    for r, row in enumerate(rows):
        for c, text in enumerate(row):
            draw.text((XS[c] + 14, 40 + r * 60), text, font=font, fill=(20, 20, 20))
    page.save(out / f"plain-{lang}.png", optimize=True)
    (out / f"plain-{lang}.json").write_text(json.dumps(
        {"rows": 4, "cols": 3, "cells": [dict(row=r, col=c, row_span=1, col_span=1, text=t)
                                          for r, row in enumerate(rows) for c, t in enumerate(row)]},
        ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

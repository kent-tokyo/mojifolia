#!/usr/bin/env python3
"""Draw mock screens of a desktop application with the box of every text.

Light and dark windows at 1x and 2x scale with a menu, a side bar, a table and
buttons, in the small sizes that applications use. They measure text detection
(scripts/eval-detection.py) and say nothing about real applications.

usage: make-screens.py <out dir> [--font <file.ttf>]
"""
import argparse
import json
import pathlib
import random
import sys

from PIL import Image, ImageDraw, ImageFont

FONTS = ["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
         "/usr/share/fonts/opentype/ipafont-gothic/ipagp.ttf",
         "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"]
WORDS = ["ファイル", "編集", "表示", "ヘルプ", "保存", "キャンセル", "OK", "設定", "検索", "新規作成",
         "開く", "印刷", "適用する", "閉じる", "File", "Edit", "View", "Settings", "Save changes",
         "Cancel", "Search…", "Download", "更新日時", "サイズ", "名前", "下書き.txt", "report_2027.pdf",
         "10:42", "3.2 MB", "次へ", "戻る", "ログイン", "文件", "设置", "搜索", "確認"]


def screen(font_file, dark, width, height, scale):
    # The same words at every scale and color.
    rng = random.Random(width)
    back, ink, pane = ((30, 30, 30), (221, 221, 221), (42, 42, 42)) if dark else (
        (246, 246, 246), (34, 34, 34), (255, 255, 255))
    page = Image.new("RGB", (width * scale, height * scale), back)
    draw = ImageDraw.Draw(page)
    draw.rectangle([200 * scale, 40 * scale, width * scale, (height - 30) * scale], fill=pane)
    lines = []

    def text(x, y, size, fill=ink, button=None):
        word = rng.choice(WORDS)
        font = ImageFont.truetype(font_file, size * scale)
        origin = (x * scale, y * scale)
        box = draw.textbbox(origin, word, font=font)
        if button:
            pad = (14 * scale, 5 * scale)
            draw.rounded_rectangle([box[0] - pad[0], box[1] - pad[1], box[2] + pad[0], box[3] + pad[1]],
                                   6 * scale, fill=button)
        draw.text(origin, word, font=font, fill=fill)
        lines.append({"text": word, "box": list(box)})

    for x in range(12, 732, 90):
        text(x, 8, 13)
    # A toolbar with little room between the items.
    for x in range(760, width - 70, 74):
        text(x, 8, 12)
    for y in range(48, height - 60, 30):
        text(16, y, rng.choice([11, 12, 13, 14]))
    for y in range(56, height - 100, 34):
        for x in range(220, width - 200, 260):
            text(x, y, 12)
    for x in range(500, 1100, 150):
        text(x, height - 70, 13, fill=(255, 255, 255), button=(47, 111, 222))
    text(12, height - 24, 11)
    return page, lines


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--font")
    args = p.parse_args()
    font = args.font or next((f for f in FONTS if pathlib.Path(f).exists()), None)
    if not font:
        sys.exit("no CJK font found, pass --font")
    args.out.mkdir(parents=True, exist_ok=True)
    for name, dark, width, height, scale in [
            ("light", False, 1280, 760, 1), ("dark", True, 1280, 760, 1),
            ("light-2x", False, 1280, 760, 2), ("dark-2x", True, 1280, 760, 2),
            ("light-1080p", False, 1920, 1080, 1), ("dark-1080p", True, 1920, 1080, 1)]:
        page, lines = screen(font, dark, width, height, scale)
        page.save(args.out / f"{name}.png")
        (args.out / f"{name}.json").write_text(
            json.dumps({"language": "ja", "lines": lines}, ensure_ascii=False), encoding="utf-8")
    print(f"6 screens in {args.out}, font {font}")


if __name__ == "__main__":
    main()

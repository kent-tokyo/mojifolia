#!/usr/bin/env python3
"""Layout samples: columns, vertical text, ruby and turned pages.

Truth lines are listed in the correct reading order. Same text and font terms
as make-fixtures.py.
"""
import json
import pathlib
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}
out = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures/layout"
out.mkdir(parents=True, exist_ok=True)

COLUMNS = {
    "ja": ["段組みの読み順を確認する", "左の段の最初の行です。", "左の段の次の行が続きます。", "左の段はここで終わります。",
           "右の段の最初の行です。", "右の段の次の行が続きます。", "右の段はここで終わります。"],
    "zh-Hans": ["两栏排版的阅读顺序测试", "左栏的第一行文字内容。", "左栏的第二行继续说明。", "左栏到这里就结束了。",
                "右栏的第一行文字内容。", "右栏的第二行继续说明。", "右栏到这里就结束了。"],
    "zh-Hant": ["兩欄排版的閱讀順序測試", "左欄的第一行文字內容。", "左欄的第二行繼續說明。", "左欄到這裡就結束了。",
                "右欄的第一行文字內容。", "右欄的第二行繼續說明。", "右欄到這裡就結束了。"],
    "ko": ["두 단 편집의 읽기 순서 확인", "왼쪽 단의 첫 번째 줄입니다.", "왼쪽 단의 다음 줄이 이어집니다.", "왼쪽 단은 여기서 끝납니다.",
           "오른쪽 단의 첫 번째 줄입니다.", "오른쪽 단의 다음 줄입니다.", "오른쪽 단은 여기서 끝납니다."],
}
VERTICAL = {
    "ja": ["縦書きの見出し", "説明書を読んでください", "保管温度に注意して下さい", "使用前によく確認すること",
           "下の段も右から左へ読みます", "最後の行はここになります"],
    "zh-Hans": ["竖排标题示例", "请仔细阅读产品使用说明", "储存时请注意环境温度", "使用之前务必确认清楚",
                "下面一段同样从右向左读", "这是本页的最后一行文字"],
    "zh-Hant": ["直排標題範例", "請仔細閱讀產品使用說明", "儲存時請注意環境溫度", "使用之前務必確認清楚",
                "下面一段同樣從右向左讀", "這是本頁的最後一行文字"],
}


def font(lang, size):
    return ImageFont.truetype(FONT, size, index=FACE[lang])


def save(name, page, lines, **extra):
    page.save(out / f"{name}.png", optimize=True)
    (out / f"{name}.json").write_text(
        json.dumps({"lines": lines, **extra}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


def horizontal(draw, lang, origin, text, size, role="body", parent=None):
    draw.text(origin, text, font=font(lang, size), fill=(20, 20, 20))
    line = {"text": text, "box": list(draw.textbbox(origin, text, font=font(lang, size))), "role": role}
    if parent:
        line["parent"] = parent
    return line


def vertical(draw, lang, x, y, text, size, role="body", parent=None):
    f = font(lang, size)
    boxes = []
    for i, char in enumerate(text):
        origin = (x, y + i * int(size * 1.08))
        draw.text(origin, char, font=f, fill=(20, 20, 20))
        boxes.append(draw.textbbox(origin, char, font=f))
    box = [min(b[0] for b in boxes), boxes[0][1], max(b[2] for b in boxes), boxes[-1][3]]
    line = {"text": text, "box": box, "role": role}
    if parent:
        line["parent"] = parent
    return line


for lang, texts in COLUMNS.items():
    page = Image.new("RGB", (1000, 420), "white")
    draw = ImageDraw.Draw(page)
    lines = [horizontal(draw, lang, (250, 30), texts[0], 36)]
    for column, x in enumerate((40, 540)):
        for row in range(3):
            lines.append(horizontal(draw, lang, (x, 140 + row * 70), texts[1 + column * 3 + row], 26))
    save(f"columns-{lang}", page, lines)

for lang, texts in VERTICAL.items():
    page = Image.new("RGB", (620, 1060), "white")
    draw = ImageDraw.Draw(page)
    lines = [horizontal(draw, lang, (170, 30), texts[0], 40)]
    for x, y, text in [(430, 130, texts[1]), (310, 130, texts[2]), (190, 130, texts[3]),
                       (430, 560, texts[4]), (310, 560, texts[5])]:
        lines.append(vertical(draw, lang, x, y, text, 30))
    save(f"vertical-{lang}", page, lines)

# Ruby above horizontal lines.
page = Image.new("RGB", (800, 420), "white")
draw = ImageDraw.Draw(page)
lines = []
for i, (text, notes) in enumerate([("東京都の天気を確認する", [(0, 3, "とうきょうと"), (4, 6, "てんき")]),
                                   ("薬品の取扱に注意する", [(0, 2, "やくひん"), (3, 5, "とりあつかい")]),
                                   ("これは普通の行です", [])]):
    y = 70 + i * 110
    base = horizontal(draw, "ja", (60, y), text, 40)
    lines.append(base)
    f = font("ja", 40)
    for start, end, ruby in notes:
        left = 60 + draw.textlength(text[:start], font=f)
        width = draw.textlength(text[start:end], font=f)
        small = font("ja", 18)
        x = left + (width - draw.textlength(ruby, font=small)) / 2
        lines.append(horizontal(draw, "ja", (x, y - 14), ruby, 18, "ruby", text))
save("ruby-horizontal-ja", page, lines)

# Ruby to the right of vertical lines.
page = Image.new("RGB", (520, 640), "white")
draw = ImageDraw.Draw(page)
lines = []
for x, text, notes in [(360, "東京都の天気を確認する", [(0, 3, "とうきょうと"), (4, 6, "てんき")]),
                       (220, "薬品の取扱に注意する", [(0, 2, "やくひん")]),
                       (80, "これは普通の行です", [])]:
    lines.append(vertical(draw, "ja", x, 60, text, 40))
    for start, end, ruby in notes:
        span = (end - start) * int(40 * 1.08)
        y = 60 + start * int(40 * 1.08) + (span - len(ruby) * int(18 * 1.08)) // 2
        lines.append(vertical(draw, "ja", x + 46, max(y, 50), ruby, 18, "ruby", text))
save("ruby-vertical-ja", page, lines)

# The four fixed samples, turned and tilted.
pages = out.parent / "pages"
for lang in FACE:
    source = Image.open(pages / f"{lang}.png")
    truth = json.loads((pages / f"{lang}.json").read_text(encoding="utf-8"))["lines"]
    texts = [{"text": l["text"]} for l in truth]
    for turn in (90, 180, 270):
        save(f"turn{turn}-{lang}", source.rotate(-turn, expand=True, fillcolor="white"), texts, turn=turn)
    save(f"skew-{lang}", source.rotate(-3, expand=True, fillcolor="white",
                                        resample=Image.Resampling.BICUBIC), texts)

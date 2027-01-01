#!/usr/bin/env python3
"""Draw the four fixed sample pages and their ground truth.

The text was written for this repository. Fonts (Noto CJK, SIL OFL 1.1) are
only rasterized, not redistributed. The PNG files are committed, so this only
needs to run when the samples change.
"""
import json
import pathlib
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}
PAGES = {
    "ja": ["取り扱い説明書", "髙橋さんはロ・口を区別した。", "コンピューターのサーバー一覧",
           "型番 AB-012　濃度 0.05 %", "保管温度は −20 °C です。", "ちょっと待ってください"],
    "zh-Hans": ["发展与头发干燥", "产品型号 AB-012，浓度 0.05 %。", "请在阴凉干燥处保存。",
                "储存温度：−20 °C", "批号 LOT O01I", "中文与 English 混合文本"],
    "zh-Hant": ["臺灣的發展", "請將頭髮完全乾燥。", "產品型號 AB-012，濃度 0.05 %。",
                "儲存溫度：−20 °C", "批號 LOT O01I", "繁體中文與 English 混合"],
    "ko": ["한글 문서 읽기", "값을 확인해 주세요.", "모델 AB-012 농도 0.05 %",
           "보관 온도는 −20 °C 입니다.", "번호 LOT O01I", "大韓民國 한자 혼용 문장"],
}

out = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures/pages"
out.mkdir(parents=True, exist_ok=True)
for lang, lines in PAGES.items():
    page = Image.new("RGB", (900, 620), "white")
    draw = ImageDraw.Draw(page)
    truth = []
    for i, text in enumerate(lines):
        font = ImageFont.truetype(FONT, 40 if i == 0 else 30, index=FACE[lang])
        origin = (60, 50 + i * 88)
        draw.text(origin, text, font=font, fill=(20, 20, 20))
        truth.append({"text": text, "box": list(draw.textbbox(origin, text, font=font))})
    page.save(out / f"{lang}.png", optimize=True)
    (out / f"{lang}.json").write_text(
        json.dumps({"language": lang, "lines": truth}, ensure_ascii=False, indent=1) + "\n",
        encoding="utf-8")

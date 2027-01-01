#!/usr/bin/env python3
"""Tuning pages, separate from the fixed evaluation samples in tests/fixtures.

Different sentences, sizes and faces. Settings are chosen on these only.
usage: make-dev.py <out dir>
"""
import json
import pathlib
import sys
from PIL import Image, ImageDraw, ImageFont

FONTS = ["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
         "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc"]
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}
TEXT = {
    "ja": ["製品番号 XZ-7 の仕様書", "湿度 40 % 以下で保存する。", "新しい API を公開しました",
           "全長 12.5 cm、重量 300 g", "第 3 章　安全上の注意", "Web サイトで確認できます"],
    "zh-Hans": ["本品含有 5 % 乙醇。", "使用 USB 接口连接电脑", "型号 KT-90 的技术参数",
                "长度 12.5 cm，重量 300 g", "第 3 章　安全须知", "详情请访问 Web 网站"],
    "zh-Hant": ["本品含有 5 % 乙醇。", "使用 USB 介面連接電腦", "型號 KT-90 的技術參數",
                "長度 12.5 cm，重量 300 g", "第 3 章　安全須知", "詳情請造訪 Web 網站"],
    "ko": ["본 제품은 에탄올 5 % 함유", "USB 단자로 컴퓨터에 연결", "형번 KT-90 의 기술 사양",
           "길이 12.5 cm, 무게 300 g", "제 3 장 안전 주의사항", "웹 사이트를 확인하세요"],
}

out = pathlib.Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
for lang, lines in TEXT.items():
    for n, (font_path, size, gap) in enumerate([(FONTS[0], 24, 60), (FONTS[1], 32, 80), (FONTS[0], 44, 96)]):
        page = Image.new("RGB", (900, 70 + gap * len(lines)), "white")
        draw = ImageDraw.Draw(page)
        truth = []
        for i, text in enumerate(lines):
            font = ImageFont.truetype(font_path, size, index=FACE[lang])
            origin = (50, 40 + i * gap)
            draw.text(origin, text, font=font, fill=(25, 25, 25))
            truth.append({"text": text, "box": list(draw.textbbox(origin, text, font=font))})
        page.save(out / f"{lang}-{n}.png")
        (out / f"{lang}-{n}.json").write_text(
            json.dumps({"language": lang, "lines": truth}, ensure_ascii=False), encoding="utf-8")

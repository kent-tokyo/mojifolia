#!/usr/bin/env python3
"""Stack line strips of the fixed pages into one page with four languages."""
import json
import pathlib

from PIL import Image

root = pathlib.Path(__file__).resolve().parent.parent / "tests/fixtures"
out = root / "mixed"
out.mkdir(exist_ok=True)
# (language of the fixed page, line index)
picks = [("ja", 1), ("ja", 2), ("zh-Hans", 1), ("zh-Hant", 1), ("ko", 1), ("ko", 2)]
page = Image.new("RGB", (900, 620), "white")
lines = []
for row, (lang, index) in enumerate(picks):
    source = Image.open(root / f"pages/{lang}.png").convert("RGB")
    truth = json.loads((root / f"pages/{lang}.json").read_text(encoding="utf-8"))["lines"][index]
    left, top, right, bottom = truth["box"]
    y = 40 + row * 92
    page.paste(source.crop((0, top - 10, 900, bottom + 10)), (0, y))
    lines.append({"text": truth["text"], "box": [left, y + 10, right, y + 10 + bottom - top]})
page.save(out / "mixed.png")
(out / "mixed.json").write_text(
    json.dumps({"language": "auto", "lines": lines}, ensure_ascii=False, indent=1) + "\n",
    encoding="utf-8",
)

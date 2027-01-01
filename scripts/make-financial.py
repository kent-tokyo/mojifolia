#!/usr/bin/env python3
"""Invented balance sheets and income statements with their amounts as truth.

usage: make-financial.py <out dir> [--font <file>]

Writes <name>.png and <name>.json. The companies and numbers are made up and
the totals add up. Drawn text is cleaner than a real filing: use the pages to
compare versions, not to claim accuracy on real documents.
"""
import io
import json
import pathlib
import random
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

FONT = "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf"
ARGS = sys.argv[1:]
if "--font" in ARGS:
    FONT = ARGS.pop(ARGS.index("--font") + 1)
    ARGS.remove("--font")
OUT = pathlib.Path(ARGS[0])
OUT.mkdir(parents=True, exist_ok=True)


def cut(values, unit=1):
    return [v // unit for v in values]


def amount(v, style):
    if v >= 0:
        return f"{v:,}"
    return {"tri": "△", "black": "▲", "paren": "("}[style] + f"{-v:,}" + (")" if style == "paren" else "")


def balance_sheet(r):
    """Rows of (indent, label, [previous, current]); a heading has no values."""
    v = {k: [r.randint(lo, hi) for _ in range(2)] for k, lo, hi in [
        ("cash", 2000, 90000), ("ar", 1000, 60000), ("inv", 500, 30000), ("ppe", 3000, 80000),
        ("ia", 100, 9000), ("inv2", 200, 20000), ("ap", 900, 30000), ("debt", 100, 40000),
        ("lt", 500, 50000), ("cap", 1000, 10000)]}
    add = lambda *ks: [sum(v[k][i] for k in ks) for i in range(2)]
    ca = add("cash", "ar", "inv")
    nca = add("ppe", "ia", "inv2")
    assets = [ca[i] + nca[i] for i in range(2)]
    cl = add("ap", "debt")
    liab = [cl[i] + v["lt"][i] for i in range(2)]
    net = [assets[i] - liab[i] for i in range(2)]
    ret = [net[i] - v["cap"][i] for i in range(2)]
    return [
        (0, "資産の部", None), (1, "流動資産", None), (2, "現金及び預金", v["cash"]),
        (2, "売掛金", v["ar"]), (2, "棚卸資産", v["inv"]), (2, "流動資産合計", ca),
        (1, "固定資産", None), (2, "有形固定資産合計", v["ppe"]), (2, "無形固定資産合計", v["ia"]),
        (2, "投資その他の資産合計", v["inv2"]), (2, "固定資産合計", nca), (0, "資産合計", assets),
        (0, "負債の部", None), (1, "流動負債", None), (2, "買掛金", v["ap"]),
        (2, "短期借入金", v["debt"]), (2, "流動負債合計", cl), (2, "固定負債合計", v["lt"]),
        (1, "負債合計", liab), (0, "純資産の部", None), (2, "資本金", v["cap"]),
        (2, "利益剰余金", ret), (1, "純資産合計", net), (0, "負債純資産合計", assets),
    ]


def income_statement(r):
    pair = lambda lo, hi: [r.randint(lo, hi) for _ in range(2)]
    sales = pair(50000, 900000)
    cost = [int(s * r.uniform(0.55, 0.85)) for s in sales]
    gross = [sales[i] - cost[i] for i in range(2)]
    sga = [int(g * r.uniform(0.5, 1.2)) for g in gross]
    op = [gross[i] - sga[i] for i in range(2)]
    ni, ne = pair(10, 3000), pair(10, 3000)
    ordinary = [op[i] + ni[i] - ne[i] for i in range(2)]
    ei, el = pair(0, 2000), pair(0, 2000)
    before = [ordinary[i] + ei[i] - el[i] for i in range(2)]
    tax = [max(0, int(b * 0.3)) for b in before]
    profit = [before[i] - tax[i] for i in range(2)]
    return [
        (0, "売上高", sales), (0, "売上原価", cost), (0, "売上総利益", gross),
        (0, "販売費及び一般管理費", sga), (0, "営業利益又は営業損失(△)", op),
        (0, "営業外収益合計", ni), (0, "営業外費用合計", ne), (0, "経常利益又は経常損失(△)", ordinary),
        (0, "特別利益合計", ei), (0, "特別損失合計", el), (0, "税引前当期純利益", before),
        (0, "法人税等合計", tax), (0, "当期純利益", profit),
    ]


def trial_balance(r):
    """Opening balance, debit, credit, closing balance."""
    names = ["現金及び預金", "売掛金", "棚卸資産", "買掛金", "短期借入金", "資本金", "売上高", "仕入高", "給料手当", "支払利息"]
    rows = []
    for name in names[:-1]:
        before, debit, credit = r.randint(100, 9000), r.randint(0, 5000), r.randint(0, 5000)
        rows.append((0, name, [before, debit, credit, before + debit - credit]))
    debit = sum(v[1] for _, _, v in rows)
    credit = sum(v[2] for _, _, v in rows)
    rows.append((0, names[-1], [0, max(0, credit - debit), max(0, debit - credit), 0]))
    total = [sum(v[i] for _, _, v in rows) for i in range(4)]
    rows.append((0, "合計", total))
    return rows


def draw(rows, title, style, ruled, quality, r):
    size = 24
    font = ImageFont.truetype(FONT, size)
    step = 38
    page = Image.new("RGB", (1000, 200 + step * len(rows)), "white")
    d = ImageDraw.Draw(page)
    d.text((500, 30), title, font=font, fill=(15, 15, 15), anchor="ma")
    d.text((950, 80), "（単位：百万円）", font=font, fill=(15, 15, 15), anchor="ra")
    if title.endswith("試算表"):
        xs, heads = (500, 650, 800, 950), ("前月残高", "借方", "貸方", "当月残高")
    else:
        xs, heads = (740, 950), ("前事業年度", "当事業年度")
    for x, head in zip(xs, heads):
        d.text((x, 125), head, font=font, fill=(15, 15, 15), anchor="ra")
    d.line([(50, 165), (950, 165)], fill=(0, 0, 0), width=2)
    for n, (indent, label, values) in enumerate(rows):
        y = 175 + n * step
        d.text((60 + indent * 30, y), label, font=font, fill=(15, 15, 15))
        if values:
            for x, v in zip(xs, values):
                d.text((x, y), amount(v, style), font=font, fill=(15, 15, 15), anchor="ra")
        if ruled:
            d.line([(50, y + step - 7), (950, y + step - 7)], fill=(120, 120, 120), width=1)
    if quality == "scan":
        page = page.rotate(r.uniform(-0.6, 0.6), fillcolor="white", resample=Image.BICUBIC)
        page = page.filter(ImageFilter.GaussianBlur(0.8))
        data = io.BytesIO()
        page.save(data, "JPEG", quality=50)
        page = Image.open(data).convert("RGB")
    elif quality == "small":
        page = page.resize((page.width * 55 // 100, page.height * 55 // 100), Image.BICUBIC)
    return page


for seed in range(4):
    for kind, build, title in [("bs", balance_sheet, "貸借対照表"), ("pl", income_statement, "損益計算書"), ("tb", trial_balance, "合計残高試算表")]:
        for quality in ("clean", "scan", "small"):
            r = random.Random(f"{kind}-{seed}")
            rows = build(r)
            style = ("tri", "black", "paren", "tri")[seed]
            name = f"{kind}-{seed}-{quality}"
            draw(rows, title, style, seed % 2 == 1, quality, r).save(OUT / f"{name}.png")
            truth = {"unit": "百万円", "rows": [
                {"label": label, "amounts": [amount(v, style) for v in values]}
                for _, label, values in rows if values]}
            (OUT / f"{name}.json").write_text(json.dumps(truth, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")

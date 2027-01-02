#!/usr/bin/env python3
"""Sample Japanese receipts with truth values, as PDFs with stored text and as
images. `dev` layouts are for tuning, `test` layouts for one final measure.
Score them with eval-invoices.py. Needs a Chromium binary (CHROME) and a
Japanese font.

    make-receipts.py <out-dir> [--set dev|test] [--count 5]
"""
import argparse, json, os, pathlib, random, subprocess

CHROME = os.environ.get("CHROME", "/opt/pw-browsers/chromium")
GOODS = [("牛乳", 8), ("食パン", 8), ("バナナ", 8), ("納豆 3パック", 8), ("緑茶", 8), ("弁当", 8),
         ("洗剤", 10), ("電池", 10), ("ごみ袋", 10), ("ノート", 10), ("ボールペン", 10)]
SHOPS = ["サンプルマート 中央店", "見本ストア 駅前店", "テスト青果", "例示ドラッグ 本町店"]


def corporate_number(rng):
    body = "".join(str(rng.randrange(10)) for _ in range(12))
    total = sum(int(d) * (1 + i % 2) for i, d in enumerate(reversed(body)))
    return "T" + str(9 - total % 9) + body


def make(rng, included, cash):
    items = []
    for name, rate in rng.sample(GOODS, rng.randrange(3, 8)):
        q = rng.choice([1, 1, 1, 2, 3])
        price = rng.randrange(8, 90) * 10 + rng.choice([0, 8])
        items.append({"name": name, "rate": rate, "quantity": q, "unit_price": price, "amount": q * price})
    if rng.random() < 0.5:
        i = rng.choice([i for i in items])
        items.append({"name": "値引", "rate": i["rate"], "quantity": 1, "unit_price": -20,
                      "amount": -20, "after": i["name"]})
        items.sort(key=lambda x: (x.get("after") or x["name"]) != i["name"])
    taxes = {}
    for rate in sorted({i["rate"] for i in items}, reverse=True):
        base = sum(i["amount"] for i in items if i["rate"] == rate)
        taxes[rate] = (base, base * rate // (100 + rate if included else 100))
    subtotal = sum(i["amount"] for i in items)
    total = subtotal + (0 if included else sum(t for _, t in taxes.values()))
    tendered = (total // 1000 + 1) * 1000 if cash else None
    return {"date": (2026, rng.randrange(1, 13), rng.randrange(1, 28)), "time": (rng.randrange(8, 22), rng.randrange(60)),
            "issuer": rng.choice(SHOPS), "registration": corporate_number(rng), "items": items,
            "taxes": taxes, "subtotal": subtotal, "total": total, "included": included,
            "tendered": tendered, "change": tendered - total if cash else None,
            "count": sum(i["quantity"] for i in items if i["amount"] > 0)}


def y(n):
    return f"-¥{-n:,}" if n < 0 else f"¥{n:,}"


def row(a, b):
    return f"<div class=r><span>{a}</span><span>{b}</span></div>"


def head(d):
    y_, m, day = d["date"]
    h, minute = d["time"]
    return (f"<p class=c>{d['issuer']}</p><p class=c>TEL 000-0000-0000</p><p class=c>登録番号 {d['registration']}</p>"
            f"<p>{y_}年{m}月{day}日 {h:02}:{minute:02}</p>")


def tail(d, count_label):
    out = row("合計", y(d["total"]))
    if d["tendered"]:
        out += row("お預り", y(d["tendered"])) + row("お釣り", y(d["change"]))
    else:
        out += row("クレジット", y(d["total"]))
    return out + row(count_label, f"{d['count']}点")


def mark(i):
    return "※" if i["rate"] == 8 else ""


def supermarket(d):
    body = ""
    for i in d["items"]:
        body += row(i["name"] + mark(i), y(i["amount"]))
        if i["quantity"] > 1:
            body += row(f"&nbsp;&nbsp;{i['quantity']}コ × 単{i['unit_price']:,}", "")
    taxes = "".join(row(f"{r}%対象", y(b)) + row(f"内消費税 {r}%", y(t)) for r, (b, t) in d["taxes"].items())
    return head(d) + body + row("小計", y(d["subtotal"])) + taxes + tail(d, "お買上点数")


def external(d):
    body = "".join(
        (row(f"{i['quantity']}点×@¥{i['unit_price']:,}", "") if i["quantity"] > 1 else "")
        + row(i["name"] + mark(i), y(i["amount"])) for i in d["items"])
    taxes = "".join(row(f"外税{r}%対象額", y(b)) + row(f"外税{r}%", y(t)) for r, (b, t) in d["taxes"].items())
    return head(d) + body + row("小計", y(d["subtotal"])) + taxes + tail(d, "商品点数")


def two_lines(d):
    body = ""
    for i in d["items"]:
        if i["quantity"] > 1:
            body += f"<p>{i['name']}{mark(i)}</p>" + row(f"&nbsp;&nbsp;{i['quantity']}個 X {i['unit_price']:,}円", f"{i['amount']:,}円")
        else:
            body += row(i["name"] + mark(i), f"{i['amount']:,}円")
    taxes = "".join(f"<p>({r}%対象 {b:,}円 内税 {t:,}円)</p>" for r, (b, t) in d["taxes"].items())
    return head(d) + body + tail(d, "点数") + taxes


# (layout, tax included in prices, paid in cash)
SETS = {"dev": [(supermarket, True, True), (external, False, False)],
        "test": [(two_lines, True, True), (supermarket, True, False)]}
CSS = """<meta charset=utf-8><style>body{font-family:IPAGothic;font-size:17px;margin:20px;width:360px}
p{margin:4px 0}.r{display:flex;justify-content:space-between;margin:4px 0}.c{text-align:center}</style>"""


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--set", choices=SETS, default="dev")
    p.add_argument("--count", type=int, default=5)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(1 if args.set == "dev" else 2)
    flags = ["--headless", "--no-sandbox", "--disable-gpu", "--no-pdf-header-footer"]
    for number, (layout, included, cash) in enumerate(SETS[args.set]):
        for n in range(args.count):
            data = make(rng, included, cash)
            # Every fifth sheet states a wrong total.
            data["wrong_total"] = n % 5 == 4
            if data["wrong_total"]:
                data["total"] += rng.choice([-100, -10, 10, 100])
            stem = args.out / f"{layout.__name__}-{number}-{n}"
            if layout is two_lines:
                del data["subtotal"]  # this layout prints none
            page = stem.with_suffix(".html")
            page.write_text(CSS + layout(data), encoding="utf-8")
            url = page.resolve().as_uri()
            for extra in ([f"--print-to-pdf={stem.resolve()}.pdf"],
                          [f"--screenshot={stem.resolve()}.png", "--window-size=400,800", "--force-device-scale-factor=2"]):
                subprocess.run([CHROME, *flags, *extra, url], check=True, capture_output=True)
            stem.with_suffix(".json").write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
            page.unlink()


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Invented Japanese invoices with truth values, as PDFs with stored text and
as images. `dev` layouts are for tuning, `test` layouts for one final measure.
Nothing here names a real business. Needs a Chromium binary (CHROME) and a
Japanese font.

    make-invoices.py <out-dir> [--set dev|test] [--count 5]
"""
import argparse, json, os, pathlib, random, subprocess

CHROME = os.environ.get("CHROME", "/opt/pw-browsers/chromium")
ITEMS = [("コピー用紙 A4", 10), ("ボールペン", 10), ("清掃用品", 10), ("事務椅子", 10),
         ("緑茶ペットボトル", 8), ("弁当", 8), ("菓子詰合せ", 8), ("飲料水", 8)]
ISSUERS = ["架空商事株式会社", "見本物産株式会社", "試験文具有限会社", "例示サービス合同会社"]
BUYERS = ["サンプル工業株式会社", "テスト設計株式会社", "仮名運輸有限会社"]


def corporate_number(rng):
    body = "".join(str(rng.randrange(10)) for _ in range(12))
    total = sum(int(d) * (1 + i % 2) for i, d in enumerate(reversed(body)))
    return "T" + str(9 - total % 9) + body


def make(rng, included):
    year, month, day = rng.choice([2026, 2027]), rng.randrange(4, 12), rng.randrange(1, 28)
    food = 1 if year == 2027 else 8
    items = []
    for name, rate in rng.sample(ITEMS, rng.randrange(2, 6)):
        q, price = rng.randrange(1, 20), rng.randrange(2, 300) * 10
        items.append({"name": name, "rate": food if rate == 8 else rate,
                      "quantity": q, "unit_price": price, "amount": q * price})
    taxes = {}
    for rate in sorted({i["rate"] for i in items}, reverse=True):
        base = sum(i["amount"] for i in items if i["rate"] == rate)
        taxes[rate] = (base, base * rate // (100 + rate if included else 100))
    total = sum(b + (0 if included else t) for b, t in taxes.values())
    return {"number": f"INV-{year}-{rng.randrange(1000):03d}", "date": (year, month, day),
            "issuer": rng.choice(ISSUERS), "registration": corporate_number(rng),
            "recipient": rng.choice(BUYERS), "items": items, "taxes": taxes,
            "total": total, "included": included}


def y(n):
    return f"{n:,}"


def jdate(d, era=False):
    return f"令和{d[0] - 2018}年{d[1]}月{d[2]}日" if era else f"{d[0]}年{d[1]}月{d[2]}日"


def mark(i):
    return " ※" if i["rate"] not in (10,) else ""


def table(head, rows, ruled=True):
    cells = lambda tag, r: "".join(
        f"<{tag} class='{'n' if str(c).replace(',', '').replace('¥', '').isdigit() else ''}'>{c}</{tag}>" for c in r)
    body = "".join(f"<tr>{cells('td', r)}</tr>" for r in rows)
    return f"<table class='{'r' if ruled else ''}'><tr>{cells('th', head)}</tr>{body}</table>"


def standard(d):
    rows = [(i["name"] + mark(i), i["quantity"], y(i["unit_price"]), y(i["amount"])) for i in d["items"]]
    tax = "".join(f"<tr><td>{r}%対象</td><td class=n>{y(b)}</td><td>消費税</td><td class=n>{y(t)}</td></tr>"
                  for r, (b, t) in d["taxes"].items())
    return f"""<h1>請求書</h1><div class=two><div><p>{d['recipient']} 御中</p>
<p>ご請求金額 <b>¥{y(d['total'])}-</b></p></div><div><p>請求書番号: {d['number']}</p><p>発行日: {jdate(d['date'])}</p>
<p>{d['issuer']}</p><p>登録番号 {d['registration']}</p></div></div>
{table(['品名', '数量', '単価', '金額'], rows)}<table>{tax}</table><p>※は軽減税率対象</p>
<p>振込先 架空銀行 本店 普通 1234567</p>"""


def receipt(d):
    rows = "".join(f"<tr><td>{i['name']}{mark(i)}</td><td class=n>¥{y(i['amount'])}</td></tr>" for i in d["items"])
    tax = "".join(f"<p>({r}%対象 ¥{y(b)} 内消費税 ¥{y(t)})</p>" for r, (b, t) in d["taxes"].items())
    return f"""<div style='width:420px'><h1>領収書</h1><p>{d['issuer']}</p><p>登録番号 {d['registration']}</p>
<p>{jdate(d['date'])} 12:34</p><table style='width:100%'>{rows}
<tr><td><b>合計</b></td><td class=n><b>¥{y(d['total'])}</b></td></tr></table>{tax}</div>"""


def rate_column(d):
    rows = [(i["name"], f"{i['rate']}%", i["quantity"], y(i["unit_price"]), y(i["amount"])) for i in d["items"]]
    tax = [(f"{r}%", y(b), y(t)) for r, (b, t) in d["taxes"].items()]
    return f"""<h1>御請求書</h1><p>{d['recipient']} 御中</p>
<div style='text-align:right'><p>No. {d['number']}</p><p>請求日 {d['date'][0]}/{d['date'][1]:02}/{d['date'][2]:02}</p>
<p>{d['issuer']}</p><p>登録番号: {d['registration']}</p></div>
{table(['摘要', '税率', '数量', '単価', '金額'], rows)}<br>
{table(['税率', '対象額', '消費税額'], tax)}<p>合計金額 ¥{y(d['total'])}</p>"""


def boxed(d):
    rows = [(i["name"] + mark(i), i["quantity"], y(i["unit_price"]), y(i["amount"])) for i in d["items"]]
    tax = "".join(f"<tr><td>{r}%対象(税抜)</td><td class=n>{y(b)}円</td></tr><tr><td>消費税({r}%)</td><td class=n>{y(t)}円</td></tr>"
                  for r, (b, t) in d["taxes"].items())
    return f"""<p>{d['issuer']}</p><p>登録番号:{d['registration']}</p><h1>請 求 書</h1>
<p>{d['recipient']} 様</p><p>伝票番号 {d['number']}　　{jdate(d['date'])}</p>
<table class=r><tr><th>ご請求金額(税込)</th></tr><tr><td><b>¥{y(d['total'])}</b></td></tr></table><br>
{table(['内容', '数量', '単価', '金額'], rows, False)}<table>{tax}</table>
<p>お支払期限 {jdate(d['date'])}</p>"""


def delivery(d):
    rows = [(f"{d['date'][1]}/{d['date'][2]}", i["name"] + mark(i), i["quantity"], y(i["unit_price"]), y(i["amount"]))
            for i in d["items"]]
    tax = [(f"{r}%対象計", y(b), "消費税等", y(t)) for r, (b, t) in d["taxes"].items()]
    lines = "".join(f"<tr><td>{a}</td><td class=n>{b}</td><td>{c}</td><td class=n>{e}</td></tr>" for a, b, c, e in tax)
    return f"""<div class=two><div><h1>納品書兼請求書</h1><p>{d['recipient']}　御中</p></div>
<div><p>{d['issuer']}</p><p>{d['registration']}</p><p>取引年月日 {jdate(d['date'])}</p></div></div>
{table(['月日', '品目', '数量', '単価', '価格'], rows)}<table>{lines}</table>
<p>税込合計 {y(d['total'])}円</p>"""


def era(d):
    rows = [(i["name"] + mark(i), i["quantity"], i["unit_price"] and y(i["unit_price"]), y(i["amount"])) for i in d["items"]]
    tax = [(f"{r}%", y(b), y(t)) for r, (b, t) in d["taxes"].items()]
    return f"""<h1>請求書</h1><div class=two><div><p>{d['recipient']} 御中</p></div>
<div><p>{jdate(d['date'], True)}</p><p>{d['issuer']}</p><p>登録番号 {d['registration']}</p></div></div>
{table(['商品名', '数量', '単価', '金額'], rows)}<br>{table(['税率', '税抜金額', '消費税'], tax)}
<table class=r><tr><td>総合計</td><td class=n>¥{y(d['total'])}</td></tr></table>"""


def billing(d):
    rows = [(i["name"] + mark(i), f"{i['quantity']}個", y(i["unit_price"]), y(i["amount"])) for i in d["items"]]
    tax = "".join(f"<p>{r}%対象額 {y(b)}円　消費税額 {y(t)}円</p>" for r, (b, t) in d["taxes"].items())
    return f"""<h1>ご利用明細 兼 請求書</h1><p>{d['recipient']} 御中</p><div style='text-align:right'>
<p>{d['issuer']}</p><p>事業者登録番号 {d['registration']}</p><p>書類番号 {d['number']}</p><p>作成日 {jdate(d['date'])}</p></div>
<p>今回ご請求額　<b>{y(d['total'])}円</b></p>
{table(['ご利用内容', '数', '単価', 'ご利用金額'], rows)}{tax}<p>※印は軽減税率(8%・1%)の対象</p>
<p>お振込先 架空銀行(0000) 本店営業部 普通 1234567 口座名義 カクウシヨウジ(カ</p>"""


def statement(d):
    rows = [(f"{n}", i["name"] + mark(i), y(i["quantity"]), y(i["unit_price"]), y(i["amount"]))
            for n, i in enumerate(d["items"], 1)]
    tax = [(f"{r}%", y(b), y(t), y(b if d["included"] else b + t)) for r, (b, t) in d["taxes"].items()]
    return f"""<div class=two><div><p>{d['recipient']}　御中</p><p>下記のとおりご請求申し上げます。</p></div>
<div><h1>請求書</h1><p>NO　{d['number']}</p><p>{d['date'][0]}.{d['date'][1]}.{d['date'][2]}</p><p>{d['issuer']}</p>
<p>インボイス登録番号：{d['registration']}</p></div></div>
<table class=r><tr><th>税込請求金額</th><td class=n>{y(d['total'])}円</td></tr></table>
{table(['No', '品番・品名', '数量', '単価(税抜)', '金額(税抜)'], rows)}
{table(['税率区分', '税抜金額', '消費税額', '税込金額'], tax)}"""


SETS = {"check": [(billing, False), (statement, False)], "dev": [(standard, False), (receipt, True), (rate_column, False), (boxed, False)],
        "test": [(delivery, False), (era, False)]}
CSS = """<meta charset=utf-8><style>body{font-family:IPAGothic;font-size:15px;margin:30px}
table{border-collapse:collapse;margin:8px 0}td,th{padding:4px 14px}.r td,.r th{border:1px solid #000}
.n{text-align:right}.two{display:flex;justify-content:space-between}h1{text-align:center}</style>"""


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--set", choices=SETS, default="dev")
    p.add_argument("--count", type=int, default=5)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random({"dev": 1, "test": 2, "check": 3}[args.set])
    flags = ["--headless", "--no-sandbox", "--disable-gpu", "--no-pdf-header-footer"]
    for layout, included in SETS[args.set]:
        for n in range(args.count):
            data = make(rng, included)
            # Every fifth sheet states a wrong total.
            wrong = n % 5 == 4
            if wrong:
                data["total"] += rng.choice([-1, 1]) * rng.choice([10, 100, 1000])
            stem = args.out / f"{layout.__name__}-{n}"
            page = stem.with_suffix(".html")
            page.write_text(CSS + layout(data), encoding="utf-8")
            url = page.resolve().as_uri()
            for extra in ([f"--print-to-pdf={stem.resolve()}.pdf"],
                          [f"--screenshot={stem.resolve()}.png", "--window-size=800,900", "--force-device-scale-factor=2"]):
                subprocess.run([CHROME, *flags, *extra, url], check=True, capture_output=True)
            data["wrong_total"] = wrong
            stem.with_suffix(".json").write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
            page.unlink()


if __name__ == "__main__":
    main()

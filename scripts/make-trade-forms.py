#!/usr/bin/env python3
"""Invented commercial invoices, packing lists and import declarations with
truth values, as PDFs
with stored text and as images. `dev` layouts are for tuning, `test` layouts
for one final measure. Nothing here names a real business. Needs a Chromium
binary (CHROME).

    make-trade-forms.py <out-dir> [--set dev|test] [--count 5]
"""
import argparse, json, os, pathlib, random, subprocess

CHROME = os.environ.get("CHROME", "/opt/pw-browsers/chromium")
GOODS = [("Steel hex bolts M8", "7318.15"), ("Cotton work gloves", "6116.92"),
         ("Wall clocks", "9105.21"), ("LED desk lamps", "9405.21"),
         ("Ceramic mugs", "6912.00"), ("Rubber gaskets", "4016.93"),
         ("Paper notebooks", "4820.10"), ("Hand pumps", "8413.20")]
SELLERS = [("Example Trading Co., Ltd.", "1-2-3 Sample, Chuo-ku, Osaka, Japan"),
           ("Specimen Exports Pte. Ltd.", "10 Fictional Road, Singapore")]
BUYERS = [("Placeholder Imports Inc.", "500 Nowhere Avenue, Seattle, WA, USA"),
          ("Dummy Handels GmbH", "Musterweg 4, 20095 Hamburg, Germany")]
MONTHS = "JAN FEB MAR APR MAY JUN JUL AUG SEP OCT NOV DEC".split()


def make(rng):
    month, day = rng.randrange(1, 13), rng.randrange(1, 28)
    items = []
    for name, code in rng.sample(GOODS, rng.randrange(2, 5)):
        q, cents = rng.randrange(2, 500) * 10, rng.randrange(25, 5000)
        cartons = rng.randrange(1, 20)
        net = rng.randrange(20, 4000)
        items.append({"name": name, "hs": code, "quantity": q, "price": cents,
                      "amount": q * cents, "cartons": cartons, "net": net,
                      "gross": net + rng.randrange(5, 200)})
    return {"number": f"EX-2027-{rng.randrange(1000):03d}", "date": (2027, month, day),
            "seller": rng.choice(SELLERS), "buyer": rng.choice(BUYERS),
            "currency": rng.choice(["USD", "EUR"]),
            "incoterms": rng.choice(["FOB Osaka", "CIF Hamburg", "CFR Seattle"]),
            "items": items, "total": sum(i["amount"] for i in items)}


def money(cents):
    return f"{cents / 100:,.2f}"


def table(head, rows):
    body = "".join("<tr>" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for r in rows)
    return "<table><tr>" + "".join(f"<th>{h}</th>" for h in head) + f"</tr>{body}</table>"


def party(title, p):
    return f"<div><p><b>{title}:</b></p><p>{p[0]}</p><p>{p[1]}</p></div>"


def kg(tenths):
    return f"{tenths / 10:,.1f}"


def invoice_a(d):
    y, m, day = d["date"]
    rows = [(i["name"], i["hs"], f"{i['quantity']:,}", "PCS", money(i["price"]), money(i["amount"])) for i in d["items"]]
    return f"""<h1>COMMERCIAL INVOICE</h1><div class=two>{party('Seller', d['seller'])}
<div><p>Invoice No.: {d['number']}</p><p>Date: {MONTHS[m - 1].title()}. {day}, {y}</p></div></div>
{party('Consignee', d['buyer'])}<p>Incoterms: {d['incoterms']}</p>
{table(['Description of Goods', 'HS Code', 'Quantity', 'Unit', 'Unit Price', 'Amount'], rows)}
<p>Total Amount: {d['currency']} {money(d['total'])}</p>"""


def invoice_b(d):
    y, m, day = d["date"]
    rows = [(i["name"], f"{i['quantity']:,}", f"{d['currency']} {money(i['price'])}",
             f"{d['currency']} {money(i['amount'])}") for i in d["items"]]
    return f"""<div class=two><h1>Commercial Invoice</h1><div><p>Invoice Number {d['number']}</p>
<p>Invoice Date {day:02}-{MONTHS[m - 1]}-{y}</p></div></div>
<div class=two>{party('Shipper', d['seller'])}{party('Buyer', d['buyer'])}</div>
<p>Terms of Delivery: {d['incoterms']}</p>
{table(['Commodity', 'Qty', 'Unit Price', 'Amount'], rows)}
<p>Grand Total {d['currency']} {money(d['total'])}</p>"""


def invoice_c(d):
    y, m, day = d["date"]
    rows = [(n + 1, i["name"], i["hs"], f"{i['quantity']:,}", money(i["price"]), money(i["amount"])) for n, i in enumerate(d["items"])]
    return f"""<h1>INVOICE</h1><p>COMMERCIAL INVOICE</p><p>{d['seller'][0]}</p>
<table class=k><tr><td>Invoice No</td><td>{d['number']}</td></tr><tr><td>Date of Issue</td><td>{y}/{m:02}/{day:02}</td></tr>
<tr><td>Price Terms</td><td>{d['incoterms']}</td></tr></table>{party('Bill To', d['buyer'])}
{table(['No', 'Description', 'H.S. Code', 'Quantity', f"Unit Price ({d['currency']})", 'Amount'], rows)}
<p>Total Invoice Value: {d['currency']} {money(d['total'])}</p>"""


def totals(d):
    return (sum(i["cartons"] for i in d["items"]), sum(i["net"] for i in d["items"]),
            sum(i["gross"] for i in d["items"]))


def packing_a(d):
    y, m, day = d["date"]
    c, n, g = totals(d)
    rows = [(i["name"], f"{i['quantity']:,}", i["cartons"], kg(i["net"]), kg(i["gross"])) for i in d["items"]]
    return f"""<h1>PACKING LIST</h1><div class=two>{party('Shipper', d['seller'])}
<div><p>Invoice No.: {d['number']}</p><p>Date: {MONTHS[m - 1].title()} {day}, {y}</p></div></div>
{party('Consignee', d['buyer'])}
{table(['Description', 'Quantity', 'Cartons', 'N.W.', 'G.W.'], rows)}
<p>Total Cartons: {c}</p><p>Total Net Weight: {kg(n)} kg</p><p>Total Gross Weight: {kg(g)} kg</p>"""


def packing_b(d):
    y, m, day = d["date"]
    c, n, g = totals(d)
    rows = [(k + 1, i["name"], f"{i['quantity']:,}", kg(i["net"]), kg(i["gross"])) for k, i in enumerate(d["items"])]
    return f"""<h1>Packing List</h1><p>P/L No. {d['number']}</p><p>Date {day} {MONTHS[m - 1].title()} {y}</p>
<div class=two>{party('Exporter', d['seller'])}{party('Importer', d['buyer'])}</div>
{table(['Case No.', 'Description of Goods', 'Qty', 'Net Weight', 'Gross Weight'], rows)}
<p>Total Packages {c}</p><p>Total N.W. {kg(n)} KGS</p><p>Total G.W. {kg(g)} KGS</p>"""


def declaration(d, shift):
    """A boxed form in the manner of C-5020: labels on the left of values, tax
    lines without a heading row, totals left of their names."""
    y, m, day = d["date"]
    out = []

    def at(x, top, text, size=13):
        out.append(f"<div style='position:absolute;left:{x}px;top:{top + shift}px;font-size:{size}px;white-space:nowrap'>{text}</div>")

    at(220, 20, "輸入（納税）申告書", 22)
    at(560, 60, "申告番号")
    at(660, 60, d["number"])
    for top, label, value in [(90, "申告年月日", f"{y}年{m}月{day}日"), (130, "輸入者住所氏名", d["buyer"][0]),
                              (190, "仕出人住所氏名", d["seller"][0]), (250, "積載船（機）名", d["vessel"]),
                              (290, "入港年月日", f"{y}年{m}月{day}日"), (330, "原産地", d["origin"]),
                              (370, "船荷証券番号", d["bl"])]:
        at(40, top, label)
        at(200 + shift, top, value)
    top = 440
    for line in d["lines"]:
        value, duty, tax, local = line["value"], line["duty"], line["tax"], line["local"]
        at(40, top, line["name"])
        at(360, top, f"{value // 1000:,}")
        at(420, top, "000")
        at(490, top, line["rate"])
        at(600, top, f"{duty:,}")
        at(360, top + 34, f"{value + duty:,}")
        at(490, top + 34, "7.8%")
        at(600, top + 34, f"{tax:,}")
        at(360, top + 68, f"{tax // 100 * 100:,}")
        at(492, top + 60, "<u>22</u>", 11)
        at(492, top + 74, "78", 11)
        at(600, top + 68, f"{local:,}")
        top += 120
    for name, key in [("△消費税（欄）", "tax_total"), ("△地方消費税（欄）", "local_total")]:
        at(480, top, f"¥{d[key]:,}-")
        at(600, top, name)
        top += 34
    return "".join(out)


def declare(rng, data):
    lines = []
    for name, _ in rng.sample(GOODS, rng.randrange(1, 3)):
        value = rng.randrange(200, 9000) * 1000
        text, num = rng.choice([("FREE", 0), ("3.2%", 32), ("5.3%", 53)])
        duty = value * num // 1000
        tax = (value + duty) // 1000 * 1000 * 78 // 1000
        local = tax // 100 * 100 * 22 // 78
        lines.append({"name": name, "value": value, "rate": text, "duty": duty, "tax": tax, "local": local})
    data.update(number=f"{rng.randrange(1000, 9999)}-{rng.randrange(1000, 9999)}",
                vessel="SPECIMEN MARU", origin="U.S.A", bl=f"XY-{rng.randrange(1000, 9999)}", lines=lines,
                tax_total=sum(x["tax"] for x in lines) // 100 * 100,
                local_total=sum(x["local"] for x in lines) // 100 * 100)
    return data


def import_a(d):
    return declaration(d, 0)


def import_b(d):
    return declaration(d, 14)


SETS = {"dev": [invoice_a, invoice_b, packing_a, import_a], "test": [invoice_c, packing_b, import_b]}
CSS = """<meta charset=utf-8><style>body{font-family:sans-serif;font-size:14px;margin:30px}
table{border-collapse:collapse;margin:8px 0}td,th{padding:4px 12px;border:1px solid #000}
.k td{border:0}.two{display:flex;justify-content:space-between}</style>"""


def main():
    p = argparse.ArgumentParser()
    p.add_argument("out", type=pathlib.Path)
    p.add_argument("--set", choices=SETS, default="dev")
    p.add_argument("--count", type=int, default=5)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(1 if args.set == "dev" else 2)
    flags = ["--headless", "--no-sandbox", "--disable-gpu", "--no-pdf-header-footer"]
    for layout in SETS[args.set]:
        for n in range(args.count):
            data = make(rng)
            if layout.__name__.startswith("import"):
                data = declare(rng, data)
            # Every fifth sheet states a wrong total.
            data["wrong_total"] = n % 5 == 4
            if data["wrong_total"] and "lines" in data:
                data["tax_total"] += 100
            elif data["wrong_total"]:
                data["total"] += rng.choice([-1, 1]) * rng.choice([100, 1000])
            if data["wrong_total"] and layout.__name__.startswith("packing"):
                # State a gross weight that the rows do not add up to.
                stated = totals(data)[2]
                shown = layout(data).replace(kg(stated), kg(stated + 100))
            else:
                shown = layout(data)
            stem = args.out / f"{layout.__name__}-{n}"
            page = stem.with_suffix(".html")
            page.write_text(CSS + shown, encoding="utf-8")
            url = page.resolve().as_uri()
            for extra in ([f"--print-to-pdf={stem.resolve()}.pdf"],
                          [f"--screenshot={stem.resolve()}.png", "--window-size=850,900", "--force-device-scale-factor=2"]):
                subprocess.run([CHROME, *flags, *extra, url], check=True, capture_output=True)
            stem.with_suffix(".json").write_text(json.dumps(data), encoding="utf-8")
            page.unlink()


if __name__ == "__main__":
    main()

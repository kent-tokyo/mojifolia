#!/usr/bin/env python3
"""Sample tax invoices of Korea, China, Taiwan, the United Kingdom, Germany and
France with truth values, as PDFs with stored text and as images. `dev` layouts
are for tuning, `test` layouts for one final measure. Nothing here names a real
business. Needs a Chromium binary (CHROME) and the Noto CJK fonts.

    make-tax-invoices.py <out-dir> [--set dev|test] [--count 5]
"""
import argparse, json, os, pathlib, random, subprocess

CHROME = os.environ.get("CHROME", "/opt/pw-browsers/chromium")
NAMES = {
    "kr": (["예시상사 주식회사", "견본물산 주식회사"], ["샘플공업 주식회사", "테스트설계 주식회사"],
           ["사무용 의자", "복사용지", "청소용품", "책상 스탠드"]),
    "cn": (["示例贸易有限公司", "样本科技有限公司"], ["测试设计有限公司", "样张运输有限公司"],
           ["办公椅", "复印纸", "清洁用品", "台灯"]),
    "tw": (["範例貿易股份有限公司", "樣本科技有限公司"], ["測試設計股份有限公司", "樣張運輸有限公司"],
           ["辦公椅", "影印紙", "清潔用品", "檯燈"]),
    "en": (["Example Supplies Ltd", "Specimen Goods Ltd"], ["Placeholder Works Ltd", "Dummy Design Ltd"],
           ["Office chair", "Copier paper", "Cleaning kit", "Desk lamp"]),
    "de": (["Beispiel Handel GmbH", "Muster Waren GmbH"], ["Probe Werke GmbH", "Test Design GmbH"],
           ["Bürostuhl", "Kopierpapier", "Reinigungsset", "Tischlampe"]),
    "fr": (["Exemple Commerce SARL", "Modèle Biens SARL"], ["Essai Ateliers SARL", "Test Design SARL"],
           ["Chaise de bureau", "Papier copieur", "Kit de nettoyage", "Lampe de bureau"]),
}


def digits(rng, n):
    return "".join(str(rng.randrange(10)) for _ in range(n))


def kr_number(rng):
    while True:
        b = digits(rng, 9)
        s = sum(int(a) * w for a, w in zip(b, [1, 3, 7, 1, 3, 7, 1, 3, 5])) + int(b[8]) * 5 // 10
        n = b + str((10 - s % 10) % 10)
        return f"{n[:3]}-{n[3:5]}-{n[5:]}"


def cn_code(rng):
    chars = "0123456789ABCDEFGHJKLMNPQRTUWXY"
    weights = [1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28]
    b = "91" + digits(rng, 6) + "".join(rng.choice(chars) for _ in range(9))
    s = sum(chars.index(c) * w for c, w in zip(b, weights))
    return b + chars[(31 - s % 31) % 31]


def tw_number(rng):
    while True:
        n = digits(rng, 8)
        s = sum(d * w // 10 + d * w % 10 for d, w in zip(map(int, n), [1, 2, 1, 2, 1, 2, 4, 1]))
        if s % 5 == 0:
            return n


def gb_vat(rng):
    while True:
        n = digits(rng, 9)
        if sum(int(a) * w for a, w in zip(n, [8, 7, 6, 5, 4, 3, 2, 10, 1])) % 97 == 0:
            return "GB" + n


def de_vat(rng):
    b = digits(rng, 8)
    p = 10
    for d in map(int, b):
        s = (d + p) % 10 or 10
        p = 2 * s % 11
    return "DE" + b + str((11 - p) % 10)


def fr_vat(rng):
    siren = digits(rng, 9)
    return f"FR{(12 + 3 * (int(siren) % 97)) % 97:02d}{siren}"


NUMBER = {"kr": kr_number, "cn": cn_code, "tw": tw_number, "en": gb_vat, "de": de_vat, "fr": fr_vat}
RATE = {"kr": [10], "cn": [13, 9, 6], "tw": [5], "en": [20], "de": [19, 7], "fr": [20]}


def make(rng, country):
    sellers, buyers, goods = NAMES[country]
    whole = country in ("kr", "tw")
    rate = rng.choice(RATE[country])
    items = []
    for name in rng.sample(goods, rng.randrange(2, 5)):
        q = rng.randrange(1, 20)
        price = rng.randrange(10, 900) * 100 if whole else rng.randrange(150, 90000)
        amount = q * price
        items.append({"name": name, "quantity": q, "price": price, "amount": amount,
                      "tax": round(amount * rate / 100 + 1e-9)})
    net = sum(i["amount"] for i in items)
    tax = sum(i["tax"] for i in items) if country == "cn" else int(net * rate / 100 + 0.5)
    y, m, d = 2027, rng.randrange(1, 13), rng.randrange(1, 28)
    number = {"kr": f"2027{digits(rng, 8)}-{digits(rng, 8)}", "cn": digits(rng, 20),
              "tw": rng.choice(["AB", "CD", "EF"]) + digits(rng, 8)}.get(country, f"INV-2027-{digits(rng, 4)}")
    return {"country": country, "number": number, "date": [y, m, d], "rate": rate, "items": items,
            "net": net, "tax": tax, "total": net + tax, "seller": rng.choice(sellers),
            "buyer": rng.choice(buyers), "seller_id": NUMBER[country](rng), "buyer_id": NUMBER[country](rng)}


def money(cents, country):
    if country in ("kr", "tw"):
        return f"{cents:,}"
    s = f"{cents / 100:,.2f}"
    if country in ("de", "fr"):
        s = s.replace(",", " " if country == "fr" else ".")
        head, tail = s.rsplit(".", 1)
        s = f"{head},{tail}"
    return s


def words(cents, traditional=False):
    ds = "零壹贰叁肆伍陆柒捌玖" if not traditional else "零壹貳參肆伍陸柒捌玖"
    wan, yuan = ("萬", "元") if traditional else ("万", "圆")

    def group(n):
        out, zero = "", False
        for unit, size in (("仟", 1000), ("佰", 100), ("拾", 10), ("", 1)):
            d = n // size % 10
            if d:
                out += ("零" if zero and out else "") + ds[d] + unit
                zero = False
            else:
                zero = True
        return out

    n, fraction = divmod(cents, 100)
    high, low = divmod(n, 10000)
    text = (group(high) + wan if high else "") + ("零" if high and 0 < low < 1000 else "") + group(low)
    text += yuan
    jiao, fen = divmod(fraction, 10)
    if not fraction:
        return text + "整"
    return text + (ds[jiao] + "角" if jiao else "零") + (ds[fen] + "分" if fen else "整")


def table(head, rows, cls=""):
    body = "".join("<tr>" + "".join(f"<td>{c}</td>" for c in r) + "</tr>" for r in rows)
    return f"<table class={cls}><tr>" + "".join(f"<th>{h}</th>" for h in head) + f"</tr>{body}</table>"


def kr_box(title, name, number):
    return (f"<table><tr><th rowspan=2>{title}</th><td>등록번호</td><td>{number}</td></tr>"
            f"<tr><td>상호(법인명)</td><td>{name}</td></tr></table>")


def kr_a(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(m, day, i["name"], i["quantity"], money(i["price"], c), money(i["amount"], c),
             money(i["tax"], c)) for i in d["items"]]
    return f"""<h1>전자세금계산서</h1><p>승인번호 {d['number']}</p>
<div class=two>{kr_box('공급자', d['seller'], d['seller_id'])}{kr_box('공급받는자', d['buyer'], d['buyer_id'])}</div>
{table(['작성일자', '공급가액', '세액'], [(f'{y}-{m:02}-{day:02}', money(d['net'], c), money(d['tax'], c))])}
{table(['월', '일', '품목', '수량', '단가', '공급가액', '세액'], rows)}
{table(['합계금액', '현금', '수표'], [(money(d['total'], c), '', '')])}"""


def kr_b(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(i["name"], i["quantity"], money(i["price"], c), money(i["amount"], c), money(i["tax"], c))
            for i in d["items"]]
    return f"""<h1>세금계산서</h1><div class=two><div><p>공급자</p><p>등록번호 {d['seller_id']}</p>
<p>상호 {d['seller']}</p></div><div><p>공급받는자</p><p>등록번호 {d['buyer_id']}</p><p>상호 {d['buyer']}</p></div></div>
<p>작성일자 {y}년 {m}월 {day}일</p>
{table(['품목', '수량', '단가', '공급가액', '세액'], rows)}
<p>공급가액 {money(d['net'], c)}</p><p>세액 {money(d['tax'], c)}</p><p>합계금액 {money(d['total'], c)}</p>"""


def cn_a(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(i["name"], "件", i["quantity"], money(i["price"], c), money(i["amount"], c),
             f"{d['rate']}%", money(i["tax"], c)) for i in d["items"]]
    party = lambda t, n, num: (f"<div><p>{t}信息</p><p>名称：{n}</p>"
                               f"<p>统一社会信用代码/纳税人识别号：{num}</p></div>")
    return f"""<h1>电子发票（增值税专用发票）</h1><div class=right><p>发票号码：{d['number']}</p>
<p>开票日期：{y}年{m:02}月{day:02}日</p></div>
<div class=two>{party('购买方', d['buyer'], d['buyer_id'])}{party('销售方', d['seller'], d['seller_id'])}</div>
{table(['项目名称', '单位', '数量', '单价', '金额', '税率/征收率', '税额'], rows)}
<div class=row><span>合 计</span><span>¥{money(d['net'], c)}</span><span>¥{money(d['tax'], c)}</span></div>
<div class=row><span>价税合计（大写）⊗{words(d['total'])}</span><span>（小写）¥{money(d['total'], c)}</span></div>
<p>开票人：张样例</p>"""


def cn_b(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(i["name"], i["quantity"], money(i["price"], c), money(i["amount"], c), f"{d['rate']}%",
             money(i["tax"], c)) for i in d["items"]]
    return f"""<h1>增值税电子普通发票</h1><p>发票号码：{d['number']}</p><p>开票日期：{y}-{m:02}-{day:02}</p>
<p>名称：{d['buyer']}</p><p>纳税人识别号：{d['buyer_id']}</p>
{table(['货物或应税劳务、服务名称', '数量', '单价', '金额', '税率', '税额'], rows)}
<div class=row><span>合计</span><span>¥{money(d['net'], c)}</span><span>¥{money(d['tax'], c)}</span></div>
<p>价税合计(大写) {words(d['total'])}</p><p>价税合计(小写) ¥{money(d['total'], c)}</p>
<p>名称：{d['seller']}</p><p>纳税人识别号：{d['seller_id']}</p>"""


def tw_a(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(i["name"], i["quantity"], money(i["price"], c), money(i["amount"], c)) for i in d["items"]]
    return f"""<h1>電子發票證明聯</h1><p>發票號碼：{d['number'][:2]}-{d['number'][2:]}</p>
<p>發票日期：{y}-{m:02}-{day:02}</p><p>買方：{d['buyer']}</p><p>統一編號：{d['buyer_id']}</p>
{table(['品名', '數量', '單價', '金額'], rows)}
<p>銷售額合計 {money(d['net'], c)}</p><p>營業稅 {money(d['tax'], c)}</p><p>總計 {money(d['total'], c)}</p>
<p>賣方統一編號：{d['seller_id']}</p>"""


def tw_b(d):
    c = d["country"]
    y, m, day = d["date"]
    rows = [(i["name"], i["quantity"], money(i["price"], c), money(i["amount"], c)) for i in d["items"]]
    return f"""<h1>統一發票（三聯式）</h1><p>{d['number'][:2]}{d['number'][2:]}</p>
<p>中華民國{y - 1911}年{m}月{day}日</p><p>買受人：{d['buyer']}</p><p>統一編號：{d['buyer_id']}</p>
{table(['品名', '數量', '單價', '金額'], rows)}
<div class=row><span>銷售額合計</span><span>{money(d['net'], c)}</span></div>
<div class=row><span>營業稅</span><span>應稅</span><span>{money(d['tax'], c)}</span></div>
<div class=row><span>總計</span><span>{money(d['total'], c)}</span></div>
<p>總計新臺幣 {words(d['total'] * 100, True)}</p><p>賣方 {d['seller_id']}</p>"""


def european(d, labels, date, rate_label):
    c = d["country"]
    symbol = {"en": "£"}.get(c, "")
    euro = " €" if c in ("de", "fr") else ""
    m_ = lambda v: f"{symbol}{money(v, c)}{euro}"
    rows = [(i["name"], i["quantity"], m_(i["price"]), f"{d['rate']}%", m_(i["amount"])) for i in d["items"]]
    return f"""<h1>{labels['title']}</h1><div class=two><div><p>{d['seller']}</p>
<p>{labels['vat_id']}: {d['seller_id']}</p></div><div><p>{labels['number']}: {d['number']}</p>
<p>{labels['date']}: {date}</p></div></div>
<p>{labels['customer']}: {d['buyer']}</p>
{table(labels['head'], rows)}
<div class=totals><p>{labels['net']} {m_(d['net'])}</p><p>{rate_label} {m_(d['tax'])}</p>
<p>{labels['total']} {m_(d['total'])}</p></div>"""


def en_a(d):
    y, m, day = d["date"]
    return european(d, {"title": "VAT Invoice", "vat_id": "VAT Reg No", "number": "Invoice Number",
                        "date": "Invoice Date", "customer": "Bill To",
                        "head": ["Description", "Quantity", "Unit Price", "VAT Rate", "Net Amount"],
                        "net": "Subtotal", "total": "Total Due"},
                    f"{day:02}/{m:02}/{y}", f"VAT ({d['rate']}%)")


def en_b(d):
    y, m, day = d["date"]
    return european(d, {"title": "TAX INVOICE", "vat_id": "VAT Number", "number": "Invoice No.",
                        "date": "Date", "customer": "Customer",
                        "head": ["Item", "Qty", "Price", "VAT", "Amount"],
                        "net": "Net Total", "total": "Invoice Total"},
                    f"{day} {['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'][m - 1]} {y}", "Total VAT")


def de_a(d):
    y, m, day = d["date"]
    return european(d, {"title": "Rechnung", "vat_id": "USt-IdNr.", "number": "Rechnungsnummer",
                        "date": "Rechnungsdatum", "customer": "Kunde",
                        "head": ["Beschreibung", "Menge", "Einzelpreis", "MwSt.", "Gesamtpreis"],
                        "net": "Nettobetrag", "total": "Rechnungsbetrag"},
                    f"{day:02}.{m:02}.{y}", f"MwSt. {d['rate']} %")


def de_b(d):
    y, m, day = d["date"]
    months = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September",
              "Oktober", "November", "Dezember"]
    return european(d, {"title": "Rechnung", "vat_id": "USt-ID", "number": "Rechnung Nr.",
                        "date": "Datum", "customer": "An",
                        "head": ["Bezeichnung", "Anzahl", "Einzelpreis", "USt.", "Betrag"],
                        "net": "Zwischensumme", "total": "Gesamtbetrag"},
                    f"{day}. {months[m - 1]} {y}", "Umsatzsteuer")


def fr_a(d):
    y, m, day = d["date"]
    return european(d, {"title": "Facture", "vat_id": "N° TVA", "number": "Facture n°",
                        "date": "Date de facture", "customer": "Client",
                        "head": ["Désignation", "Quantité", "Prix unitaire", "TVA", "Montant HT"],
                        "net": "Total HT", "total": "Total TTC"},
                    f"{day:02}/{m:02}/{y}", "Total TVA")


def fr_b(d):
    y, m, day = d["date"]
    months = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
              "octobre", "novembre", "décembre"]
    return european(d, {"title": "FACTURE", "vat_id": "TVA intracommunautaire", "number": "Numéro de facture",
                        "date": "Date", "customer": "Client",
                        "head": ["Description", "Qté", "P.U.", "TVA", "Montant"],
                        "net": "Montant total HT", "total": "Net à payer"},
                    f"{day} {months[m - 1]} {y}", f"TVA {d['rate']} %")


SETS = {"dev": [kr_a, cn_a, tw_a, en_a, de_a, fr_a], "test": [kr_b, cn_b, tw_b, en_b, de_b, fr_b]}
CSS = """<meta charset=utf-8><style>body{font-family:'Noto Sans','Noto Sans CJK KR',sans-serif;font-size:14px;margin:30px}
table{border-collapse:collapse;margin:8px 0}td,th{padding:4px 10px;border:1px solid #000}
.two{display:flex;justify-content:space-between;gap:20px}.right{text-align:right}
.row{display:flex;gap:90px;margin:8px 0}.totals{text-align:right}</style>"""
LANG = {"kr": "ko", "cn": "zh-CN", "tw": "zh-TW"}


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
        country = layout.__name__.split("_")[0]
        for n in range(args.count):
            data = make(rng, country)
            # Every fifth sheet states a wrong total.
            data["wrong_total"] = n % 5 == 4
            # The paper form of `kr_b` has no approval number.
            if layout is kr_b:
                data["number"] = ""
            shown = dict(data)
            if data["wrong_total"]:
                step = 1000 if country in ("kr", "tw") else 10000
                data["total"] += rng.choice([-1, 1]) * step
                shown = data
            stem = args.out / f"{layout.__name__}-{n}"
            page = stem.with_suffix(".html")
            body = layout(shown)
            page.write_text(f"<html lang={LANG.get(country, 'en')}>{CSS}{body}", encoding="utf-8")
            url = page.resolve().as_uri()
            for extra in ([f"--print-to-pdf={stem.resolve()}.pdf"],
                          [f"--screenshot={stem.resolve()}.png", "--window-size=900,900",
                           "--force-device-scale-factor=2"]):
                subprocess.run([CHROME, *flags, *extra, url], check=True, capture_output=True)
            stem.with_suffix(".json").write_text(json.dumps(data), encoding="utf-8")
            page.unlink()


if __name__ == "__main__":
    main()

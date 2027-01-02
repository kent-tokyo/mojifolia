#!/usr/bin/env python3
"""Score `mojifolia read --tax-invoice` on the output of make-tax-invoices.py.

    eval-tax-invoices.py <dir> --kind pdf|png [--bin PATH] [--models PATH] [--show]
"""
import argparse, json, pathlib, subprocess

TEMPLATE = {"kr": "kr.tax_invoice", "cn": "cn.fapiao", "tw": "tw.uniform_invoice",
            "en": "vat.en", "de": "vat.de", "fr": "vat.fr"}
LANG = {"kr": "ko", "cn": "zh-Hans", "tw": "zh-Hant", "en": "ja", "de": "ja", "fr": "ja"}
# Field ids of number, seller id, buyer id, net, tax and total.
FIELDS = {"kr": ("approval_number", "supplier_id", "recipient_id", "supply_value", "tax", "total"),
          "cn": ("invoice_number", "seller_id", "buyer_id", "amount", "tax", "total"),
          "tw": ("invoice_number", "seller_id", "buyer_id", "sales_amount", "tax", "total"),
          "eu": ("invoice_number", "supplier_vat_id", None, "net_total", "vat_total", "total")}


def value(v, cents):
    p = v["parsed"] if v else None
    if not p:
        return None
    if p["kind"] == "money":
        m = p["value"]
        return m["digits"] * (100 if cents else 1) // 10 ** m["scale"]
    if p["kind"] == "decimal":
        m = p["value"]
        return m["digits"] // 10 ** m["scale"]
    return p.get("value")


def code(s):
    return "".join(c for c in (s or "") if c.isalnum()).upper()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("--kind", choices=["pdf", "png"], default="pdf")
    p.add_argument("--bin", default="target/release/mojifolia")
    p.add_argument("--models", default="models/local-v6.toml")
    p.add_argument("--show", action="store_true")
    args = p.parse_args()
    score, verdicts = {}, {}
    for path in sorted(args.dir.glob(f"*.{args.kind}")):
        truth = json.loads(path.with_suffix(".json").read_text())
        country = truth["country"]
        command = [args.bin, "read", str(path), "--tax-invoice"]
        if args.kind == "png":
            command += ["--models", args.models, "--lang", LANG[country]]
        got = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
        got = got or {"template": None, "fields": {}, "tables": [], "checks": []}
        f = got["fields"]
        cents = country not in ("kr", "tw")
        y, m, d = truth["date"]
        number, seller, buyer, net, tax, total = FIELDS[country if country in FIELDS else "eu"]
        rows = got["tables"][0]["rows"] if got["tables"] else []
        want = [("template", TEMPLATE[country], got["template"]),
                ("number", code(truth["number"]), code(value(f.get(number), cents))),
                ("date", f"{y}-{m:02}-{d:02}", value(f.get("date"), cents)),
                ("seller_id", code(truth["seller_id"]), code(value(f.get(seller), cents))),
                ("net", truth["net"], value(f.get(net), cents)),
                ("tax", truth["tax"], value(f.get(tax), cents)),
                ("total", truth["total"], value(f.get(total), cents)),
                ("amounts", [i["amount"] for i in truth["items"]],
                 [value(r["cells"].get("amount"), cents) for r in rows])]
        if buyer:
            want.append(("buyer_id", code(truth["buyer_id"]), code(value(f.get(buyer), cents))))
        for name, right, have in want:
            s = score.setdefault(country, {}).setdefault(name, [0, 0])
            s[0] += right == have
            s[1] += 1
            if right != have and args.show:
                print(path.name, name, "want", right, "got", have)
        failed = [c["rule"] for c in got["checks"] if c["status"] == "failed"]
        v = verdicts.setdefault(country, {"right": 0, "right_flagged": 0, "wrong": 0, "wrong_missed": 0})
        if truth["wrong_total"]:
            v["wrong"] += 1
            v["wrong_missed"] += not failed
        else:
            v["right"] += 1
            v["right_flagged"] += bool(failed)
            if failed and args.show:
                print(path.name, "flagged", failed)
    for country, fields in score.items():
        ok, n = map(sum, zip(*fields.values()))
        print(country, f"{ok}/{n}", {k: f"{a}/{b}" for k, (a, b) in fields.items() if a != b})
        print("  ", verdicts[country])


if __name__ == "__main__":
    main()

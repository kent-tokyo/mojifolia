#!/usr/bin/env python3
"""Score `mojifolia read --trade` on the output of make-trade-forms.py.

    eval-trade-forms.py <dir> --kind pdf|png [--bin PATH] [--models PATH] [--show]
"""
import argparse, json, pathlib, subprocess


def value(v):
    p = v["parsed"] if v else None
    if not p:
        return None
    if p["kind"] == "money":
        m = p["value"]
        return m["digits"] * 100 // 10 ** m["scale"]
    if p["kind"] == "decimal":
        m = p["value"]
        return m["digits"] * 10 // 10 ** m["scale"]
    return p.get("value")


def fields(truth, got, packing):
    y, m, d = truth["date"]
    f = got["fields"]
    rows = got["tables"][0]["rows"] if got["tables"] else []
    column = lambda name: [value(r["cells"].get(name)) for r in rows]
    first = lambda v: (value(v) or "").split("\n")[0]
    if "lines" in truth:
        yield "number", truth["number"], value(f.get("declaration_number"))
        yield "date", f"{y}-{m:02}-{d:02}", value(f.get("date"))
        yield "importer", truth["buyer"][0], value(f.get("importer"))
        yield "shipper", truth["seller"][0], value(f.get("shipper"))
        yield "vessel", truth["vessel"], value(f.get("vessel"))
        yield "origin", truth["origin"], value(f.get("origin"))
        yield "bill_of_lading", truth["bl"], value(f.get("bill_of_lading"))
        yield "tax_total", truth["tax_total"], value(f.get("consumption_tax_total"))
        yield "local_total", truth["local_total"], value(f.get("local_tax_total"))
        want = sorted(x for l in truth["lines"] for x in (l["duty"], l["tax"], l["local"]))
        yield "taxes", want, sorted(value(r["cells"].get("tax")) or 0 for r in rows)
        return
    yield "number", truth["number"], value(f.get("number" if packing else "invoice_number"))
    yield "date", f"{y}-{m:02}-{d:02}", value(f.get("date"))
    yield "seller", truth["seller"][0], first(f.get("shipper" if packing else "seller"))
    yield "buyer", truth["buyer"][0], first(f.get("consignee" if packing else "buyer"))
    items = truth["items"]
    if packing:
        yield "net_total", sum(i["net"] for i in items), value(f.get("total_net_weight"))
        yield "net_rows", [i["net"] for i in items], column("net_weight")
        yield "gross_rows", [i["gross"] for i in items], column("gross_weight")
    else:
        yield "total", truth["total"], value(f.get("total"))
        yield "amounts", [i["amount"] for i in items], column("amount")
        yield "quantities", [i["quantity"] * 10 for i in items], column("quantity")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("--kind", choices=["pdf", "png"], default="pdf")
    p.add_argument("--bin", default="target/release/mojifolia")
    p.add_argument("--models", default="models/local-v6.toml")
    p.add_argument("--show", action="store_true")
    args = p.parse_args()
    score, verdicts = {}, {"right": 0, "right_flagged": 0, "wrong": 0, "wrong_missed": 0}
    for path in sorted(args.dir.glob(f"*.{args.kind}")):
        truth = json.loads(path.with_suffix(".json").read_text())
        packing = path.name.startswith("packing")
        command = [args.bin, "read", str(path), "--trade"]
        if args.kind == "png":
            command += ["--models", args.models, "--lang", "ja"]
        got = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
        kind = ("jp.customs.import_declaration" if path.name.startswith("import")
                else "trade.packing_list" if packing else "trade.commercial_invoice")
        got = got or {"template": None, "fields": {}, "tables": [], "checks": []}
        for name, want, have in [("template", kind, got["template"]), *fields(truth, got, packing)]:
            s = score.setdefault(name, [0, 0])
            s[0] += want == have
            s[1] += 1
            if want != have and args.show:
                print(path.name, name, "want", want, "got", have)
        failed = [c["rule"] for c in got["checks"] if c["status"] == "failed"]
        if truth["wrong_total"]:
            verdicts["wrong"] += 1
            verdicts["wrong_missed"] += not failed
        else:
            verdicts["right"] += 1
            verdicts["right_flagged"] += bool(failed)
            if failed and args.show:
                print(path.name, "flagged", failed)
    for name, (ok, n) in score.items():
        print(f"{name}: {ok}/{n}")
    print(verdicts)


if __name__ == "__main__":
    main()

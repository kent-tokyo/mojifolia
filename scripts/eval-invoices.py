#!/usr/bin/env python3
"""Score `mojifolia read --invoice` on the output of make-invoices.py or
make-receipts.py.

    eval-invoices.py <dir> --kind pdf|png [--bin PATH] [--models PATH] [--show]
"""
import argparse, json, pathlib, subprocess


def value(v):
    return v["parsed"].get("value") if v else None


def fields(truth, got):
    y, m, d = truth["date"]
    dated = got["issue_date"] or got["transaction_date"]
    yield "registration", truth["registration"], value(got["issuer"]["registration_number"])
    # OCR may drop the spaces within a name.
    name = lambda n: n and "".join(n.split())
    yield "issuer", name(truth["issuer"]), name(value(got["issuer"]["name"]))
    yield "date", f"{y}-{m:02}-{d:02}", value(dated)
    yield "total", truth["total"], value(got["total"])
    if got["document_type"] == "jp_qualified_invoice" or "recipient" in truth:
        want = None if truth["included"] else truth.get("recipient")
        yield "recipient", want, value(got["recipient"])
    want = sorted((int(r), b, t) for r, (b, t) in truth["taxes"].items())
    have = sorted((l["rate"], value(l["amount"]), value(l["tax"])) for l in got["tax_summary"])
    yield "tax_summary", want, have
    want = sorted(i["amount"] for i in truth["items"])
    have = sorted(value(i["amount"]) or 0 for i in got["items"])
    yield "items", want, have
    for name in ("subtotal", "tendered", "change"):
        if truth.get(name) is not None:
            yield name, truth[name], value(got[name])
    if truth.get("count") is not None:
        count = value(got["item_count"])
        yield "count", truth["count"], count and count["digits"]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("dir", type=pathlib.Path)
    p.add_argument("--kind", choices=["pdf", "png"], default="pdf")
    p.add_argument("--bin", default="target/release/mojifolia")
    p.add_argument("--models", default="models/local-v6.toml")
    p.add_argument("--show", action="store_true")
    args = p.parse_args()
    score, verdicts = {}, {"right_total_flagged": 0, "wrong_total_missed": 0, "right": 0, "wrong": 0}
    for path in sorted(args.dir.glob(f"*.{args.kind}")):
        truth = json.loads(path.with_suffix(".json").read_text())
        command = [args.bin, "read", str(path), "--invoice"]
        if args.kind == "png":
            command += ["--models", args.models, "--lang", "ja"]
        got = json.loads(subprocess.run(command, check=True, capture_output=True).stdout)
        for name, want, have in fields(truth, got):
            s = score.setdefault(name, [0, 0])
            s[0] += want == have
            s[1] += 1
            if want != have and args.show:
                print(path.name, name, "want", want, "got", have)
        status = got["validation"]["arithmetic"]
        if truth["wrong_total"]:
            verdicts["wrong"] += 1
            verdicts["wrong_total_missed"] += status != "failed"
        else:
            verdicts["right"] += 1
            verdicts["right_total_flagged"] += status == "failed"
            if status == "failed" and args.show:
                print(path.name, "flagged", [c for c in got["validation"]["checks"] if c["status"] == "failed"])
    for name, (ok, n) in score.items():
        print(f"{name}: {ok}/{n}")
    print(verdicts)


if __name__ == "__main__":
    main()

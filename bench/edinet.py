#!/usr/bin/env python3
"""Annual securities reports of EDINET as an evaluation set.

    edinet.py fetch <data> --count 220 [--from 2026-06-15 --to 2026-06-30]
    edinet.py pages <data>/<split>
    edinet.py read <data>/<split> <out> [--bin PATH] [--models PATH]
    edinet.py records <data>/<split> <out> <records.jsonl>

fetch needs EDINET_API_KEY. It draws filers of general businesses (no banks,
insurers or securities firms) at random and puts each in the set that
split.py gives its EDINET code; --exclude names codes used before, which are
dev. The files stay on the machine: they are not part of the repository.

pages finds the balance sheet, income statement and cash flow pages from the
text of the PDF. read draws them at 200 dpi, recognizes them and reads the
rows. records compares the
amounts of known accounts with the XBRL values of the same filing, as records
for fields.py.

The binary `financial_check` is examples/financial_check.rs.
"""
import argparse
import concurrent.futures as cf
import csv
import datetime
import io
import json
import os
import pathlib
import random
import re
import subprocess
import sys
import time
import urllib.request
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from split import split_of  # noqa: E402

REPO = pathlib.Path(__file__).resolve().parent.parent
API = "https://api.edinet-fsa.go.jp/api/v2/documents"
SKIP = ("銀行", "保険", "証券", "フィナンシャル", "銀")
SOLO = ("bs", "pl", "cf")
NAMES = {"連結財政状態計算書": "cbs", "連結貸借対照表": "cbs", "貸借対照表": "bs",
         "連結損益計算書": "cpl", "連結損益及び包括利益計算書": "cpl",
         "連結損益計算書及び連結包括利益計算書": "cpl", "損益計算書": "pl",
         "連結キャッシュ・フロー計算書": "ccf", "キャッシュ・フロー計算書": "cf"}
HEAD = re.compile(
    r"[【](連結財政状態計算書|連結貸借対照表|貸借対照表|連結損益(?:及び包括利益)?計算書|連結損益計算書及び連結包括利益計算書"
    r"|損益計算書|連結包括利益計算書|連結株主資本等変動計算書|株主資本等変動計算書|連結キャッシュ・フロー計算書"
    r"|キャッシュ・フロー計算書|注記事項|製造原価明細書|売上原価明細書|附属明細表|[^】【]{0,10}原価(?:報告書|明細書)"
    r"|主な資産及び負債の内容)[】]")
CF = {"NetCashProvidedByUsedInOperatingActivities", "NetCashProvidedByUsedInInvestmentActivities",
      "NetCashProvidedByUsedInFinancingActivities", "EffectOfExchangeRateChangeOnCashAndCashEquivalents",
      "NetIncreaseDecreaseInCashAndCashEquivalents", "CashAndCashEquivalentsAtBeginning",
      "CashAndCashEquivalentsAtEnd"}
BS = {"CashAndDeposits", "CurrentAssets", "NoncurrentAssets", "PropertyPlantAndEquipment", "IntangibleAssets",
      "InvestmentsAndOtherAssets", "DeferredAssets", "Assets", "CurrentLiabilities", "NoncurrentLiabilities",
      "Liabilities", "CapitalStock", "RetainedEarnings", "ShareholdersEquity", "NetAssets",
      "LiabilitiesAndNetAssets"}


def concepts():
    source = (REPO / "crates/mojifolia-core/src/financial/accounts.rs").read_text(encoding="utf-8")
    found = set(re.findall(r'^\s+\(?\s*"([A-Z]\w+)",', source, re.M))
    return found | set(re.findall(r'^\s+"([A-Z][A-Za-z]{6,})",$', source, re.M))


def get(url):
    request = urllib.request.Request(url, headers={"Ocp-Apim-Subscription-Key": os.environ["EDINET_API_KEY"]})
    with urllib.request.urlopen(request, timeout=180) as response:
        return response.read(), response.headers.get("content-type")


def fetch(a):
    day, last = datetime.date.fromisoformat(a.start), datetime.date.fromisoformat(a.to)
    listed = []
    while day <= last:
        listed += json.loads(get(f"{API}.json?date={day}&type=2")[0]).get("results", [])
        day += datetime.timedelta(1)
        time.sleep(1)
    found = {x["edinetCode"]: x for x in listed
             if x["docTypeCode"] == "120" and x["ordinanceCode"] == "010" and x["formCode"] == "030000"
             and x["secCode"] and not x["fundCode"] and x["xbrlFlag"] == x["csvFlag"] == x["pdfFlag"] == "1"
             and not any(w in x["filerName"] for w in SKIP)}
    used = set(a.exclude or [])
    codes = sorted(set(found) - used)
    random.Random(20270102).shuffle(codes)
    meta = []
    for code in codes[:a.count]:
        x = found[code]
        folder = a.data / split_of(code) / code
        folder.mkdir(parents=True, exist_ok=True)
        for kind, name in ((5, "csv.zip"), (2, "doc.pdf")):
            if (folder / name).exists():
                continue
            body, content = get(f"{API}/{x['docID']}?type={kind}")
            if "json" in content:
                sys.exit(f"error for {x['docID']} type {kind}: {body[:300]}")
            (folder / name).write_bytes(body)
            time.sleep(1)
        meta.append(dict(split=split_of(code), code=code, docID=x["docID"], name=x["filerName"],
                         periodEnd=x["periodEnd"], submitted=x["submitDateTime"]))
        print(len(meta), end=" ", flush=True)
    (a.data / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=1), encoding="utf-8")
    print("\ncandidates", len(found), "drawn", len(meta))


def find_pages(folder):
    text = subprocess.run(["pdftotext", "-layout", folder / "doc.pdf", "-"],
                          capture_output=True, text=True).stdout.split("\f")
    marks = [(i, m.group(1)) for i, page in enumerate(text, 1) for m in HEAD.finditer(re.sub(r"[ \u3000]", "", page))]
    out, cut = {}, {}
    for k, (i, name) in enumerate(marks):
        key = NAMES.get(name)
        if key is None or key in out:
            continue
        following, following_name = next(
            ((j, n) for j, n in marks[k + 1:] if not (j == i and "損益計算書" in n and key in ("pl", "cpl"))),
            (i + 1, None))
        pages = list(range(i, max(i + 1, min(following, i + 4))))
        # The next statement may begin further down a page.
        if i < following < i + 4 and following_name:
            lines = [line.strip() for line in text[following - 1].split("\n") if line.strip()]
            at = next((n for n, line in enumerate(lines)
                       if following_name in line.replace(" ", "").replace("\u3000", "")), 0)
            if at > 8:
                pages.append(following)
                cut[f"{key}:{following}"] = following_name
        out[key] = pages
    (folder / "pages.json").write_text(json.dumps(dict(pages=out, cut=cut), ensure_ascii=False), encoding="utf-8")


def documents(data):
    return sorted(p for p in data.iterdir() if p.is_dir())


def image(folder, page):
    (folder / "img").mkdir(exist_ok=True)
    png = folder / "img" / f"p{page}.png"
    if not png.exists():
        subprocess.run(["pdftoppm", "-r", "200", "-png", "-singlefile", "-f", str(page), "-l", str(page),
                        folder / "doc.pdf", png.with_suffix("")], check=True, capture_output=True)
    return png


def read_one(folder, a):
    out = a.out.resolve() / folder.name
    out.mkdir(parents=True, exist_ok=True)
    found = json.loads((folder / "pages.json").read_text(encoding="utf-8"))
    checker = a.bin.parent / "examples/financial_check"
    for key, pages in found["pages"].items():
        if (out / f"{key}.out.json").exists():
            continue
        files = []
        for page in pages:
            result = out / f"p{page}.json"
            if not result.exists():
                done = subprocess.run([a.bin, "recognize", image(folder, page), "--models", a.models,
                                       "--lang", "ja", "--format", "json", "--tables"],
                                      capture_output=True, text=True)
                if done.returncode:
                    print("failed", folder.name, page, done.stderr[-200:], file=sys.stderr)
                    continue
                result.write_text(done.stdout, encoding="utf-8")
            name = found["cut"].get(f"{key}:{page}")
            if name:
                j = json.loads(result.read_text(encoding="utf-8"))
                y = min((line["quad"][0]["y"] for line in j["lines"] if name in line["text"].replace(" ", "")),
                        default=None)
                if y is not None:
                    j["lines"] = [line for line in j["lines"] if line["quad"][2]["y"] < y]
                    result = out / f"{key}-p{page}.json"
                    result.write_text(json.dumps(j), encoding="utf-8")
            files.append(str(result))
        if files:
            done = subprocess.run([checker, "--json", "+".join(files)], capture_output=True, text=True, check=True)
            (out / f"{key}.out.json").write_text(done.stdout, encoding="utf-8")


def read(a):
    folders = documents(a.data)
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        for n, _ in enumerate(pool.map(lambda f: read_one(f, a), folders), 1):
            if n % 10 == 0:
                print(n, "of", len(folders), flush=True)


def truth_of(folder):
    z = zipfile.ZipFile(folder / "csv.zip")
    name = next(n for n in z.namelist() if "/jpcrp" in n)
    rows = list(csv.reader(io.StringIO(z.read(name).decode("utf-16")), delimiter="\t"))[1:]
    truth, ifrs = {}, False
    for r in rows:
        element, context, value = r[0], r[2], r[8]
        ifrs = ifrs or element.startswith("jpigp_cor:")
        if not element.startswith("jppfs_cor:"):
            continue
        m = re.fullmatch(r"(Prior1Year|CurrentYear|Prior2Year)(Instant|Duration)(_NonConsolidatedMember)?", context)
        if m and re.fullmatch(r"-?\d+", value):
            truth[(element[10:], m[1], bool(m[3]))] = int(value)
    return truth, ifrs


def wanted(truth, statement, known):
    solo = statement in SOLO
    group = BS if statement.endswith("bs") else CF if statement.endswith("cf") else known - BS - CF
    want = {}
    for (element, period, own), value in truth.items():
        if own != solo:
            continue
        if element == "CashAndCashEquivalents" and statement.endswith("cf"):
            if period != "Prior2Year":
                want[("CashAndCashEquivalentsAtEnd", period)] = value
            if period == "Prior1Year":
                want[("CashAndCashEquivalentsAtBeginning", "CurrentYear")] = value
            if period == "Prior2Year":
                want[("CashAndCashEquivalentsAtBeginning", "Prior1Year")] = value
        elif element in group and period != "Prior2Year":
            want[(element, period)] = value
    return want


def unit_of(folder, pages):
    text = subprocess.run(["pdftotext", "-layout", "-f", str(pages[0]), "-l", str(pages[-1]), folder / "doc.pdf", "-"],
                          capture_output=True, text=True).stdout
    m = re.search(r"単位[：:]\s*(百万円|千円|円)", text.replace(" ", ""))
    return {"百万円": 10 ** 6, "千円": 1000, "円": 1, None: 1}[m and m[1]]


def records(a):
    known = concepts()
    split = a.data.name.replace("-sealed", "")
    with a.records.open("w", encoding="utf-8") as sink:
        for folder in documents(a.data):
            truth, ifrs = truth_of(folder)
            found = json.loads((folder / "pages.json").read_text(encoding="utf-8"))["pages"]
            fields = []
            # Statements whose pages were not found count as missing.
            expected = set(found) | {"bs", "pl"}
            if not ifrs:
                expected |= {k for k in ("cbs", "cpl", "ccf") if any(not own for _, _, own in truth)}
            for statement in sorted(expected):
                out = a.out / folder.name / f"{statement}.out.json"
                result = json.loads(out.read_text(encoding="utf-8")) if out.exists() else None
                s = result["statement"] if result else {"items": [], "columns": []}
                unit = unit_of(folder, found[statement]) if statement in found else 1
                periods = [c["period"] for c in s["columns"]]
                headed = "previous" in periods and "current" in periods
                n = len(periods)
                column = {"Prior1Year": periods.index("previous") if headed else n - 2,
                          "CurrentYear": periods.index("current") if headed else n - 1}
                doubted = {(i, c["column"]) for c in (result["checks"] if result else [])
                           if c["status"] == "failed" for i in c["items"]}
                for (element, period), value in sorted(wanted(truth, statement, known).items()):
                    c = column[period]
                    got, flagged = [], False
                    for index, item in enumerate(s["items"]):
                        if item["concept"] != element or not 0 <= c < len(item["values"]):
                            continue
                        cell = item["values"][c]
                        if not cell:
                            continue
                        flagged = flagged or (index, c) in doubted or cell["parsed"]["kind"] == "unreadable"
                        if cell["parsed"]["kind"] == "amount":
                            read_value = cell["parsed"]["value"] * unit
                            # Filings round or cut to the unit they print.
                            got.append(value if abs(read_value - value) < unit else read_value)
                    fields.append(dict(name=f"{statement}.{element}.{period}", truth=value, got=got,
                                       flagged=flagged))
            sink.write(json.dumps(dict(id=folder.name, group=folder.name, fields=fields,
                                       tags=dict(split=split, standard="IFRS" if ifrs else "JGAAP")),
                                  ensure_ascii=False) + "\n")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="command", required=True)
    f = sub.add_parser("fetch")
    f.add_argument("data", type=pathlib.Path)
    f.add_argument("--count", type=int, default=220)
    f.add_argument("--from", dest="start", default="2026-06-15")
    f.add_argument("--to", default="2026-06-30")
    f.add_argument("--exclude", nargs="*")
    g = sub.add_parser("pages")
    g.add_argument("data", type=pathlib.Path)
    r = sub.add_parser("read")
    r.add_argument("data", type=pathlib.Path)
    r.add_argument("out", type=pathlib.Path)
    r.add_argument("--bin", type=pathlib.Path, default=REPO / "target/release/mojifolia")
    r.add_argument("--models", type=pathlib.Path, default=REPO / "models/local-v6.toml")
    r.add_argument("--jobs", type=int, default=2)
    s = sub.add_parser("records")
    s.add_argument("data", type=pathlib.Path)
    s.add_argument("out", type=pathlib.Path)
    s.add_argument("records", type=pathlib.Path)
    a = p.parse_args()
    if a.command == "fetch":
        fetch(a)
    elif a.command == "pages":
        with cf.ThreadPoolExecutor(4) as pool:
            list(pool.map(find_pages, documents(a.data)))
    elif a.command == "read":
        read(a)
    else:
        records(a)


if __name__ == "__main__":
    main()

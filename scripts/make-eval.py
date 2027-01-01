#!/usr/bin/env python3
"""Synthetic evaluation set: 4 languages x (25 dev + 25 test) pages.

usage: make-eval.py <out dir>      writes <out>/dev and <out>/test

Deterministic for a given Pillow and font set. Dev and test share no sentence.
Choose settings on dev only. These pages are for regression and tuning; they
say nothing about accuracy on real documents. Needs the Noto CJK fonts.
"""
import io
import json
import math
import pathlib
import random
import re
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

NOTO = "/usr/share/fonts/opentype/noto/Noto{}CJK-{}.ttc"
FACES = [("Sans", "Regular"), ("Serif", "Regular"), ("Serif", "Bold"), ("Sans", "Bold")]
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}

# {n} {m}: numbers, {c}: a product code. Odd and even entries go to dev and test.
TEXT = {
    "ja": [
        "本製品は {n} % のエタノールを含みます。", "保管温度は {n} °C 以下にしてください。",
        "型番 {c} の仕様を確認する", "新しい API の提供を開始しました", "全長 {n}.{m} cm、重量 {n} g",
        "第 {m} 章　安全上の注意", "詳しくは Web サイトをご覧ください", "取扱説明書をよくお読みください。",
        "申請書は {n} 月 {m} 日までに提出", "換気の良い場所で使用すること", "合計金額　{n},{m}00 円",
        "担当者：山田　内線 {n}", "使用後は必ず電源を切ってください。", "濃度 0.{n} mg/L 未満",
        "容量は {n} mL です", "お問い合わせは窓口まで", "改訂日 2026/{m}/{n}", "ロット番号 {c}",
        "ファイルを PDF 形式で保存します", "会議は午後 {m} 時から始まります。",
    ],
    "zh-Hans": [
        "本品含有 {n} % 乙醇。", "储存温度不得超过 {n} °C", "请核对型号 {c} 的参数",
        "现已开放新的 API 接口", "长度 {n}.{m} cm，重量 {n} g", "第 {m} 章　安全须知",
        "详情请访问 Web 网站", "使用前请仔细阅读说明书。", "申请表须在 {n} 月 {m} 日前提交",
        "请在通风良好处使用", "合计金额　{n},{m}00 元", "联系人：王芳　分机 {n}",
        "用毕请务必切断电源。", "浓度低于 0.{n} mg/L", "净含量 {n} mL", "如有疑问请咨询服务台",
        "修订日期 2026/{m}/{n}", "批号 {c}", "将文件保存为 PDF 格式", "会议于下午 {m} 点开始。",
    ],
    "zh-Hant": [
        "本品含有 {n} % 乙醇。", "儲存溫度不得超過 {n} °C", "請核對型號 {c} 的參數",
        "現已開放新的 API 介面", "長度 {n}.{m} cm，重量 {n} g", "第 {m} 章　安全須知",
        "詳情請造訪 Web 網站", "使用前請仔細閱讀說明書。", "申請表須於 {n} 月 {m} 日前提交",
        "請在通風良好處使用", "合計金額　{n},{m}00 元", "聯絡人：陳怡君　分機 {n}",
        "用畢請務必切斷電源。", "濃度低於 0.{n} mg/L", "淨含量 {n} mL", "如有疑問請洽服務台",
        "修訂日期 2026/{m}/{n}", "批號 {c}", "將檔案儲存為 PDF 格式", "會議於下午 {m} 點開始。",
    ],
    "ko": [
        "본 제품은 에탄올 {n} % 를 함유합니다.", "보관 온도는 {n} °C 이하입니다.",
        "형번 {c} 의 사양을 확인", "새로운 API 를 공개했습니다", "길이 {n}.{m} cm, 무게 {n} g",
        "제 {m} 장 안전 주의사항", "자세한 내용은 Web 사이트 참조", "사용 전에 설명서를 읽어 주세요.",
        "신청서는 {n} 월 {m} 일까지 제출", "환기가 잘 되는 곳에서 사용", "합계 금액 {n},{m}00 원",
        "담당자: 김민수 내선 {n}", "사용 후에는 전원을 꺼 주세요.", "농도 0.{n} mg/L 미만",
        "용량은 {n} mL 입니다", "문의는 창구로 해 주세요", "개정일 2026/{m}/{n}", "로트 번호 {c}",
        "파일을 PDF 형식으로 저장합니다", "회의는 오후 {m} 시에 시작합니다.",
    ],
}
DEGRADE = ["clean", "jpeg", "tilt", "blur", "gray"]


def page(lang, split, n):
    rng = random.Random(f"{lang}/{split}/{n}")
    pool = TEXT[lang][split == "test"::2]
    family, weight = FACES[n % len(FACES)]
    size = rng.choice([22, 26, 30, 36])
    font = ImageFont.truetype(NOTO.format(family, weight), size, index=FACE[lang])
    count = rng.randint(6, 9)
    gap = int(size * rng.uniform(2.0, 2.6))
    image = Image.new("RGB", (1000, 120 + gap * count), "white")
    draw = ImageDraw.Draw(image)
    ink = rng.randint(0, 60)
    tight = lang != "ko" and n % 2 == 1
    lines = []
    for i, template in enumerate(rng.sample(pool, count)):
        code = f"{rng.choice('ABKXZ')}{rng.choice('BCDFT')}-{rng.randint(10, 999)}"
        text = template.format(n=rng.randint(2, 28), m=rng.randint(1, 9), c=code)
        # Japanese and Chinese are often set without spaces around Latin text
        # and numbers. Every other page does that, so that restoring spaces
        # is also checked for inserting ones that are not there.
        if tight:
            text = re.sub(r"(?<=[^\x00-\x7f]) (?=[\x21-\x7e])|(?<=[\x21-\x7e]) (?=[^\x00-\x7f])", "", text)
        origin = (rng.randint(50, 90), 60 + i * gap)
        draw.text(origin, text, font=font, fill=(ink, ink, ink))
        lines.append((text, draw.textbbox(origin, text, font=font)))
    kind = DEGRADE[n // 5 % len(DEGRADE)]
    if kind == "tilt":
        angle = rng.choice([-1, 1]) * rng.uniform(0.5, 1.5)
        cx, cy = image.width / 2, image.height / 2
        image = image.rotate(angle, Image.Resampling.BICUBIC, fillcolor="white")
        cos, sin = math.cos(math.radians(angle)), math.sin(math.radians(angle))

        def turned(box):
            left, top, right, bottom = box
            points = [(cx + (x - cx) * cos + (y - cy) * sin, cy - (x - cx) * sin + (y - cy) * cos)
                      for x in (left, right) for y in (top, bottom)]
            xs, ys = zip(*points)
            return [round(min(xs)), round(min(ys)), round(max(xs)), round(max(ys))]

        lines = [(text, turned(box)) for text, box in lines]
    elif kind == "blur":
        image = image.filter(ImageFilter.GaussianBlur(rng.uniform(0.5, 0.9)))
    elif kind == "gray":
        paper = rng.randint(200, 230)
        image = image.point(lambda v: v * paper // 255)
    elif kind == "jpeg":
        buffer = io.BytesIO()
        image.save(buffer, "JPEG", quality=rng.randint(50, 80))
        image = Image.open(buffer).convert("RGB")
    truth = {"language": lang, "degradation": kind, "tight": tight,
             "lines": [{"text": t, "box": list(b)} for t, b in lines]}
    return image, truth


def main():
    out = pathlib.Path(sys.argv[1])
    for split in ("dev", "test"):
        directory = out / split
        directory.mkdir(parents=True, exist_ok=True)
        for lang in TEXT:
            for n in range(25):
                image, truth = page(lang, split, n)
                image.save(directory / f"{lang}-{n:02}.png")
                (directory / f"{lang}-{n:02}.json").write_text(
                    json.dumps(truth, ensure_ascii=False), encoding="utf-8")


main()

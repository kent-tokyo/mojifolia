#!/usr/bin/env python3
"""Pages for the hard parts of CJK text: old and variant character forms, units,
Hangul mixed with Han characters, several languages in one line, and ruby.

usage: make-cjk.py <out dir>

Writes dev/ and test/ like make-eval.py, 10 pages per topic and split. Drawn
text is clean and easy: use the pages to compare versions, not to claim accuracy
on real documents. Needs the Noto CJK fonts.
"""
import io
import json
import pathlib
import random
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

NOTO = "/usr/share/fonts/opentype/noto/Noto{}CJK-{}.ttc"
FACES = [("Sans", "Regular"), ("Serif", "Regular"), ("Serif", "Bold")]
FACE = {"ja": 0, "ko": 1, "zh-Hans": 2, "zh-Hant": 3}

# Topic: (language, font language, lines). Even entries go to dev, odd to test.
TOPICS = {
    # Korean text with Han characters, alone and in brackets after the Hangul.
    "hanja": ("ko", "ko", [
        "대한민국(大韓民國) 헌법 전문", "조선일보(朝鮮日報) 창간호", "國漢文 혼용 문장을 읽는다",
        "漢字와 한글을 함께 쓴다", "이 法律은 公布한 날부터 시행한다", "경제(經濟) 성장과 무역(貿易)",
        "김영수(金永洙) 교수의 논문", "박정희(朴正熙) 기념관 안내", "民法 제3조의 解釋에 관하여",
        "憲法 제10조의 意味에 대하여", "서울(漢城)의 옛 지도", "부산(釜山)의 옛 사진",
        "第一章 總則", "第二章 權利와 義務", "東洋 哲學의 기본 개념", "西洋 美術의 역사적 배경",
        "한자 표기: 學校, 先生, 圖書館", "한자 표기: 病院, 醫師, 看護師", "甲과 乙은 다음과 같이 約定한다",
        "申請人은 住所를 기재한다",
    ]),
    # Japanese in the character forms used before 1946.
    "old": ("ja", "ja", [
        "國稅ノ徵收ニ關スル法律", "產業ノ發達ニ步調ヲ合ハス", "內閣總理大臣ノ說明", "黃色ノ布ヲ揭ゲル",
        "戶籍ノ謄本ヲ錄ス", "學校ノ狀況ヲ錄ス", "歷史ヲ硏究スル會", "尙、詳細ハ別紙ニ揭グ",
        "每月ノ會費ヲ徵ス", "內地ノ產物ヲ賣ル", "卽チ次ノ如シ", "溫泉ノ效能ヲ說ク",
        "舊來ノ慣習ヲ廢ス", "圖書館ニ於テ閱覽ス", "所得稅法ノ改正ニ就テ", "狀態ノ變化ヲ觀察ス",
        "步行者ハ右側ヲ通ル", "戶外ノ氣溫ヲ測ル", "兩國ノ關係ヲ說ク", "卽日ヨリ實施ス",
    ]),
    # Modern Japanese with characters whose Chinese form looks nearly the same.
    "modern": ("ja", "ja", [
        "洗剤の成分と測定値", "薬剤の使用量と基準値", "海洋汚染を防止する対策", "土壌汚染の調査結果",
        "毎日の歩数を記録する", "毎週の進歩を記録する", "税務署に申告書を提出", "所得税の還付を受ける",
        "図書館の内部を見学", "内容を黄色で強調する", "地図を拡大して掲示", "戸籍の写しを請求",
        "産業の状況を説明する", "生産の現状を説明する", "髙橋さんと渡邉さん", "瀨戸さんと德田さん",
        "即日発送に対応します", "歴史的な価値がある建物", "減圧弁の点検手順", "検査報告書の発行",
    ]),
    "units": ("ja", "ja", [
        "床面積 {n} m² の倉庫", "排水量 {n} m³/h 以下", "速度 {n} m/s²", "密度 1.{n} g/cm³",
        "面積は約 {n} km² です", "体積 {n} cm³ の容器", "粒径 {n} µm 以下", "電流 {n} µA を流す",
        "抵抗 {n} Ω ± 5 %", "抵抗 {n} kΩ ± 1 %", "水温 {n} ℃ ± 2 ℃", "気温 {n} ℃ を保つ",
        "重さ {n} ㎏ の荷物", "長さ {n} ㎝ の棒", "広さ {n} ㎡ の部屋", "厚さ {n} ㎜ の板",
        "x ≦ {n} かつ y ≧ 3", "①確認 ②記録 ③報告", "角度 {n}° で固定", "LD₅₀ {n}00 mg/kg",
    ]),
    "mixed": ("auto", "ko", [
        "韓国語で「안녕하세요」と言う", "ソウル（서울）の地図", "「감사합니다」は感謝の言葉",
        "釜山（부산）へ行く船", "한국어 とひらがな", "日本語のカナと 한글", "中文说明 / 한국어 설명",
        "简体中文 / 한국어 안내", "出口 출구 Exit", "入口 입구 Entrance", "化粧室 화장실 Toilet",
        "案内所 안내소 Information", "일본(日本)의 수도는 도쿄", "중국(中國)의 수도는 베이징",
        "注意 주의 Caution", "危険 위험 Danger", "東京 도쿄 Tokyo", "大阪 오사카 Osaka",
        "営業中 영업중 Open", "準備中 준비중 Closed",
    ]),
}
# (base, reading) pairs; a plain string has no ruby.
RUBY = [
    [("読書", "どくしょ"), "の", ("秋", "あき"), "が", ("来", "き"), "ました。"],
    [("山田", "やまだ"), "さんは", ("毎朝", "まいあさ"), ("早", "はや"), "く", ("起", "お"), "きます。"],
    [("安全", "あんぜん"), "のため", ("手袋", "てぶくろ"), "を", ("使", "つか"), "う。"],
    [("電車", "でんしゃ"), "に", ("乗", "の"), "って", ("学校", "がっこう"), "へ", ("行", "い"), "く。"],
    [("新", "あたら"), "しい", ("靴", "くつ"), "を", ("買", "か"), "いに", ("出", "で"), "かける。"],
    [("静", "しず"), "かな", ("湖", "みずうみ"), "の", ("水面", "すいめん"), "が", ("光", "ひか"), "る。"],
    [("宇宙", "コスモス"), "の", ("神秘", "しんぴ"), "を", ("探", "さぐ"), "る", ("旅", "たび"), "。"],
    [("図書館", "としょかん"), "で", ("辞書", "じしょ"), "を", ("借", "か"), "りる。"],
    [("危険", "きけん"), "な", ("場所", "ばしょ"), "には", ("近", "ちか"), "づかない。"],
    [("強敵", "ライバル"), "に", ("勝", "か"), "つための", ("作戦", "さくせん"), "。"],
    [("祖母", "そぼ"), "の", ("昔話", "むかしばなし"), "を", ("聞", "き"), "いた。"],
    [("友達", "ともだち"), "と", ("一緒", "いっしょ"), "に", ("歌", "うた"), "う。"],
]
DEGRADE = ["clean", "jpeg", "blur", "tilt", "gray"]


def degrade(image, kind, rng):
    if kind == "jpeg":
        buffer = io.BytesIO()
        image.save(buffer, "JPEG", quality=rng.randint(50, 80))
        return Image.open(buffer).convert("RGB")
    if kind == "blur":
        return image.filter(ImageFilter.GaussianBlur(rng.uniform(0.5, 0.9)))
    if kind == "tilt":
        # Small enough for the boxes of the truth to stay valid.
        return image.rotate(rng.choice([-0.4, 0.4]), Image.Resampling.BICUBIC, fillcolor="white")
    if kind == "gray":
        paper = rng.randint(200, 230)
        return image.point(lambda v: v * paper // 255)
    return image


def text_page(topic, split, n):
    rng = random.Random(f"{topic}/{split}/{n}")
    lang, face, pool = TOPICS[topic]
    family, weight = FACES[n % len(FACES)]
    size = rng.choice([22, 26, 30, 36])
    font = ImageFont.truetype(NOTO.format(family, weight), size, index=FACE[face])
    chosen = rng.sample(pool[split == "test"::2], 8)
    gap = int(size * rng.uniform(2.0, 2.6))
    image = Image.new("RGB", (1000, 120 + gap * len(chosen)), "white")
    draw = ImageDraw.Draw(image)
    lines = []
    for i, template in enumerate(chosen):
        text = template.replace("{n}", str(rng.randint(2, 98)))
        origin = (rng.randint(50, 90), 60 + i * gap)
        draw.text(origin, text, font=font, fill="black")
        lines.append({"text": text, "box": list(map(round, draw.textbbox(origin, text, font=font)))})
    return image, {"language": lang, "topic": topic, "lines": lines}


def ruby_page(split, n):
    """Ruby lines carry `parent`, the text under them, and come after their base line."""
    rng = random.Random(f"ruby/{split}/{n}")
    family, weight = FACES[n % len(FACES)]
    size = rng.choice([24, 28, 32, 40])
    path = NOTO.format(family, weight)
    font, small = (ImageFont.truetype(path, s, index=0) for s in (size, size // 2))
    chosen = rng.sample(RUBY[split == "test"::2], 6)
    gap = int(size * rng.uniform(2.0, 2.4))
    image = Image.new("RGB", (1000, 120 + gap * len(chosen)), "white")
    draw = ImageDraw.Draw(image)
    lines = []
    for i, parts in enumerate(chosen):
        x, y = rng.randint(50, 90), 70 + i * gap
        base = "".join(p if isinstance(p, str) else p[0] for p in parts)
        notes = []
        draw.text((x, y), base, font=font, fill="black")
        lines.append({"text": base, "box": list(map(round, draw.textbbox((x, y), base, font=font)))})
        for part in parts:
            text, ruby = (part, None) if isinstance(part, str) else part
            width = len(text) * size
            if ruby:
                # The Noto ascent leaves about a quarter of the size empty above the characters.
                origin = (x + (width - len(ruby) * (size // 2)) / 2, y + size * 0.28 - size * 0.72)
                draw.text(origin, ruby, font=small, fill="black")
                box = list(map(round, draw.textbbox(origin, ruby, font=small)))
                notes.append({"text": ruby, "box": box, "role": "ruby", "parent": text})
            x += width
        lines += notes
    return image, {"language": "ja", "topic": "ruby", "lines": lines}


def main():
    for split in ("dev", "test"):
        directory = pathlib.Path(sys.argv[1]) / split
        directory.mkdir(parents=True, exist_ok=True)
        for topic in [*TOPICS, "ruby"]:
            for n in range(10):
                image, truth = ruby_page(split, n) if topic == "ruby" else text_page(topic, split, n)
                kind = DEGRADE[n % len(DEGRADE)]
                image = degrade(image, kind, random.Random(f"{topic}/{split}/{n}/{kind}"))
                truth["degradation"] = kind
                image.save(directory / f"{topic}-{n:02}.png")
                (directory / f"{topic}-{n:02}.json").write_text(
                    json.dumps(truth, ensure_ascii=False), encoding="utf-8")


main()

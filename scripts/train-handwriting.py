#!/usr/bin/env python3
"""Train a recognizer further on lines drawn with handwriting-like fonts.

usage: train-handwriting.py text <aozorabunko-dedupe-clean.jsonl.gz> <text>
       train-handwriting.py preview <fonts> <text> <out.png>
       train-handwriting.py train <fonts> <text> <weights> <in.onnx> <out.onnx> [--minutes N]

<fonts>    directory with the font files named below (Google Fonts, all OFL)
<text>     Japanese text, one sentence per line, UTF-8. "text" takes it from the start
           of the Hugging Face dataset globis-university/aozorabunko-clean, of
           which the first 40 MB are enough
<weights>  directory of PP-OCRv6_small_rec_safetensors (or medium)
<in.onnx>  the ONNX file of the same model. Its graph is kept and only the
           weights are replaced, so mojifolia runs the result like the original.

Needs torch, transformers, onnx, opencv-python-headless, scikit-image, Pillow.
Runs on a CPU. Half-way files are written to <out.onnx> every few minutes.

A font draws the same letter the same way each time and with thick, even strokes.
People do not. So every glyph is reduced to its centre line, redrawn with a pen of
random width, bent, and placed with uneven size, height and spacing. Part of each
batch is print, where the model is held to what it answered before training, and
the weights written are a mix of the old and the trained ones, which keeps print
better and reads real handwriting as well.
Do not put sentences of an evaluation set into <text>.
"""
import argparse
import functools
import multiprocessing
import pathlib
import random
import re
import time

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HAND = ["Yomogi-Regular", "KleeOne-Regular", "KleeOne-SemiBold", "ZenKurenaido-Regular",
        "YuseiMagic-Regular", "SlacksideOne-Regular", "DarumadropOne-Regular",
        "YujiSyuku-Regular", "YujiMai-Regular"]
HAND_WEIGHTS = [4, 4, 1, 5, 2, 3, 1, 1, 1]
LATIN = ["PatrickHand-Regular", "Kalam-Light", "IndieFlower-Regular", "ReenieBeanie",
         "NothingYouCouldDo", "ShadowsIntoLight", "GochiHand-Regular", "CoveredByYourGrace",
         "ArchitectsDaughter-Regular"]
# The model also reads Chinese, and forgets it without these.
HAND_ZH = {"gb2312": ["LongCang-Regular", "MaShanZheng-Regular"], "big5": ["LXGWWenKaiTC-Regular"]}
PRINT = {"ja": ["NotoSansJP[wght]", "NotoSerifJP[wght]"],
         "gb2312": ["NotoSansSC[wght]", "NotoSerifSC[wght]"], "big5": ["NotoSansTC[wght]"]}
CELL = 128  # a glyph is drawn at 88 px in the middle of a square of this size
EM = 88

SURNAMES = "佐藤 鈴木 高橋 田中 伊藤 渡辺 山本 中村 小林 加藤 吉田 山田 佐々木 山口 松本 井上 木村 林 斎藤 清水 山崎 森 池田 橋本 阿部 石川 前田 藤田 小川 岡田 後藤 長谷川 村上 近藤 石井 坂本 遠藤 青木 藤井 西村 福田 太田 三浦 岡本 松田 中川 中野 原田 小野 竹内".split()
GIVEN = "太郎 花子 健一 美咲 大輔 陽子 翔太 由美 拓也 恵子 誠 直樹 久美子 浩二 さくら 結衣 蓮 葵 優 真由美 隆 和也 智子 学 洋子".split()
PLACES = "東京都千代田区 大阪府大阪市北区 神奈川県横浜市中区 愛知県名古屋市中村区 北海道札幌市中央区 福岡県福岡市博多区 京都府京都市左京区 宮城県仙台市青葉区 広島県広島市南区 埼玉県さいたま市大宮区 千葉県船橋市 兵庫県神戸市灘区 静岡県浜松市 新潟県長岡市 沖縄県那覇市".split()
TOWNS = "本町 中央 栄町 緑町 東町 西新宿 南大通 桜木町 若葉台 旭町 丸の内 泉 元町 港町".split()
GOODS = "ボールペン コピー用紙 封筒 付箋 ノート クリアファイル りんご みかん 牛乳 食パン コーヒー豆 緑茶 お弁当 醤油 タオル 手袋 電池 延長コード ネジ ボルト 塗料 段ボール箱 ガムテープ 名刺 伝票 ケーキ 花束 プリンター トナー 椅子 机 ホワイトボード マスク 洗剤".split()
UNITS = "個 本 箱 枚 冊 袋 台 セット 缶 kg 束 点 ケース 足 名 人 回".split()
NOTES = "至急お願いします 午前中に配達 のし紙希望 領収書必要 折り返し電話ください 了解しました 確認済み 在庫なし 入荷次第連絡 配達は玄関前 代金引換 変更あり 別紙参照 以上 お世話になっております 担当者不在 よろしくお願いします 要返却 検討中 色は青 サイズはL 包装不要 キャンセル 追加注文".split()
PRINTED = "数量 品名 氏名 住所 電話番号 備考 合計 担当 日付 単価 金額 お名前 ご注文数 納期 会社名 部署 受付 確認 摘要 小計".split()


def form_entry(rng):
    """What people write into forms, memos and orders."""
    n = rng.randint
    name = lambda: rng.choice(SURNAMES) + rng.choice(GIVEN)
    return rng.choice([
        name, name,
        lambda: f"{rng.choice(SURNAMES)}{rng.choice(['様', 'さん', '', '部長', '課長'])}",
        lambda: f"{rng.choice(PLACES)}{rng.choice(TOWNS)}{n(1, 9)}-{n(1, 30)}-{n(1, 30)}",
        lambda: f"{rng.choice(TOWNS)}{n(1, 9)}丁目{n(1, 30)}番{n(1, 30)}号",
        lambda: f"{n(2020, 2030)}年{n(1, 12)}月{n(1, 31)}日",
        lambda: f"令和{n(1, 12)}年{n(1, 12)}月{n(1, 31)}日",
        lambda: f"{n(1, 12)}月{n(1, 31)}日({rng.choice('月火水木金土日')}){rng.choice(['', '午前', '午後'])}{n(1, 12)}時",
        lambda: f"{n(1, 12)}/{n(1, 31)}", lambda: f"{n(0, 23)}:{n(0, 59):02}",
        lambda: f"0{n(3, 99)}-{n(100, 9999)}-{n(0, 9999):04}",
        lambda: f"〒{n(100, 999)}-{n(0, 9999):04}",
        lambda: f"{rng.choice(['¥', '￥', ''])}{n(1, 999)},{n(0, 999):03}{rng.choice(['', '円', '-', '円也'])}",
        lambda: f"{n(1, 300)}{rng.choice(UNITS)}", lambda: str(n(0, 99999)),
        lambda: f"{rng.choice(GOODS)}{n(1, 50)}{rng.choice(UNITS)}",
        lambda: f"{rng.choice(GOODS)}、{rng.choice(GOODS)}",
        lambda: rng.choice(GOODS), lambda: rng.choice(NOTES),
        lambda: f"{rng.choice(NOTES)}。{rng.choice(SURNAMES)}",
        lambda: f"{rng.choice('ABCDEFGHKLMNPRSTXZ')}{rng.choice('ABCDEFGHKLMNPRSTXZ')}-{n(10, 9999)}",
        lambda: f"{rng.choice(SURNAMES)}さんへ、{n(1, 12)}時に{rng.choice(['電話', '来客', '会議', '打合せ'])}あり",
    ])()


def common(charset):
    """The everyday half of a Chinese character set, which both sort first."""
    first, last = {"gb2312": (0xB0, 0xD7), "big5": (0xA4, 0xC6)}[charset]
    pairs = (bytes([a, b]) for a in range(first, last + 1) for b in range(0x40, 0xFF))
    return [c for c in (p.decode(charset, "ignore") for p in pairs) if len(c) == 1 and c >= "\u4e00"]


WORDS = "API PDF Web OCR kg mg/L cm mL % °C No. Tel Fax LED USB A4 Ver. OK CO2 Wi-Fi AI Excel".split()


class Lines:
    """Draws training lines. One per worker process."""

    def __init__(self, fonts, text, seed):
        self.rng = random.Random(seed)
        self.np = np.random.default_rng(seed)
        self.fonts = pathlib.Path(fonts)
        self.sentences = [s for s in pathlib.Path(text).read_text(encoding="utf-8").split("\n") if s]
        count = {}
        for s in self.sentences:
            for c in s:
                count[c] = count.get(c, 0) + 1
        self.chars = sorted(count)  # rare characters are drawn more often than they occur
        self.weights = [count[c] ** 0.35 for c in self.chars]
        self.chinese = {name: common(name) for name in HAND_ZH}
        self.glyph = functools.lru_cache(12000)(self._glyph)
        self.font = functools.lru_cache(64)(self._font)
        self.thin = functools.lru_cache(12000)(self._thin)

    def _font(self, name, size=EM):
        path = self.fonts / f"{name}.ttf"
        font = ImageFont.truetype(str(path), size)
        return font, bytes(font.getmask("\U0010fffe"))

    def _glyph(self, name, c):
        """A picture of the character and its advance, or None when it is missing."""
        font, missing = self.font(name)
        if font.getbbox(c) == (0, 0, 0, 0) or bytes(font.getmask(c)) == missing:
            return None
        image = Image.new("L", (CELL, CELL))
        width = font.getlength(c)
        ImageDraw.Draw(image).text(((CELL - width) / 2, CELL * 0.8), c, font=font, fill=255, anchor="ls")
        return np.asarray(image), width

    def _thin(self, name, c):
        from skimage.morphology import skeletonize
        return skeletonize(self.glyph(name, c)[0] > 110).astype(np.uint8) * 255

    def zh_text(self, charset):
        rng = self.rng
        s = "".join(rng.choices(self.chinese[charset], k=rng.randint(3, 16)))
        if rng.random() < 0.4:
            at = rng.randint(1, len(s) - 1)
            s = s[:at] + rng.choice("，、：。") + s[at:]
        return s + rng.choice(["", "", "。", str(rng.randint(1, 9999))])

    def mixed(self, s):
        """Latin words and numbers set between spaces, as in print."""
        rng = self.rng
        for _ in range(rng.randint(1, 2)):
            at = rng.randint(0, len(s))
            word = rng.choice([rng.choice(WORDS), str(rng.randint(0, 2030)), f"{rng.randint(0, 99)}.{rng.randint(0, 9)}"])
            s = f"{s[:at]} {word} {s[at:]}"
        return re.sub(" +", " ", s).strip()

    def text(self):
        r = self.rng.random()
        if r < 0.58:
            s = self.rng.choice(self.sentences)
            n = self.rng.randint(4, 26)
            at = self.rng.randint(0, max(0, len(s) - n)) if self.rng.random() < 0.5 else 0
            return s[at:at + n]
        if r < 0.93:
            return form_entry(self.rng)
        return "".join(self.rng.choices(self.chars, self.weights, k=self.rng.randint(2, 14)))

    def hand(self, text, zh=None):
        """Ink (0 to 1) of one handwritten line, 2 to 4 times the input height."""
        rng = self.rng
        name = rng.choice(HAND_ZH[zh]) if zh else rng.choices(HAND, HAND_WEIGHTS)[0]
        latin = rng.choice(LATIN) if rng.random() < 0.5 else name
        pen = rng.choice([0, 2, 2, 3, 3, 4, 5, 7]) if not zh else rng.choice([0, 3, 4, 5])
        wild = rng.uniform(0.3, 1.0)  # how uneven this writer is
        kana = rng.uniform(0.52, 1.0)
        slant, turn = rng.gauss(0, 0.10), rng.gauss(0, 2)
        aspect = rng.uniform(0.78, 1.15)
        spacing = rng.choice([rng.uniform(-10, 6), rng.uniform(0, 45)]) if " " not in text else rng.uniform(-10, 6)
        drift = rng.gauss(0, 0.02)
        placed, x = [], 20.0
        for c in text:
            if c == " ":
                x += rng.uniform(45, 110)
                continue
            font = latin if c.isascii() and self.glyph(latin, c) else name
            got = self.glyph(font, c)
            if got is None:
                return None
            picture, width = got
            if pen:
                line = self.thin(font, c)
                picture = cv2.dilate(line, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (pen, pen)))
            small = kana if re.match(r"[\u3040-\u30ff0-9a-z]", c) else 1.0
            size = small * (1 + rng.gauss(0, 0.09) * wild)
            sx, sy = size * aspect * (1 + rng.gauss(0, 0.07) * wild), size * (1 + rng.gauss(0, 0.07) * wild)
            a = np.radians(turn + rng.gauss(0, 4) * wild)
            shear = slant + rng.gauss(0, 0.06) * wild
            m = np.array([[np.cos(a), -np.sin(a)], [np.sin(a), np.cos(a)]]) @ np.array([[sx, shear], [0, sy]])
            inv = np.linalg.inv(m)
            ys, xs = np.mgrid[0:CELL, 0:CELL].astype(np.float32) - CELL / 2
            bend = self.np.normal(0, 3.2 * wild, (2, 4, 4)).astype(np.float32)
            bx, by = (cv2.resize(b, (CELL, CELL), interpolation=cv2.INTER_CUBIC) for b in bend)
            mx = (inv[0, 0] * xs + inv[0, 1] * ys + CELL / 2 + bx).astype(np.float32)
            my = (inv[1, 0] * xs + inv[1, 1] * ys + CELL / 2 + by).astype(np.float32)
            picture = cv2.remap(picture, mx, my, cv2.INTER_LINEAR)
            if rng.random() < 0.01 * wild:  # crossed by the pen
                at = rng.randint(30, 90)
                cv2.line(picture, (at, 40), (at + 8, 60), 255, max(pen, 2))
            advance = width * sx
            placed.append((picture, x + advance / 2 - CELL / 2, x * drift + rng.gauss(0, 5) * wild))
            x += max(12.0, advance + spacing + rng.gauss(0, 7) * wild)
        canvas = np.zeros((CELL * 3, int(x) + CELL), np.uint8)
        for picture, px, py in placed:
            px, py = int(px + 40), int(np.clip(CELL + py, 0, CELL * 2))
            part = canvas[py:py + CELL, max(px, 0):px + CELL]
            np.maximum(part, picture[:, max(-px, 0):max(-px, 0) + part.shape[1]], out=part)
        return canvas

    def printed(self, text, script="ja"):
        name = self.rng.choice(PRINT[script])
        font, _ = self.font(name, self.rng.choice([60, 88]))
        image = Image.new("L", (int(font.getlength(text)) + 60, CELL * 2))
        ImageDraw.Draw(image).text((30, CELL), text, font=font, fill=255, anchor="ls",
                                   stroke_width=self.rng.choice([0, 0, 1]))
        return np.asarray(image)

    @staticmethod
    def tight(ink):
        ys, xs = np.where(ink.max(1) > 60)[0], np.where(ink.max(0) > 60)[0]
        return ink[ys[0]:ys[-1] + 1, xs[0]:xs[-1] + 1] if len(ys) else None

    def sample(self):
        """(line image 48 px high, text or None). None: hold to the old answer."""
        rng = self.rng
        while True:
            text, kind = self.text().strip(), rng.random()
            if not text:
                continue
            if kind < 0.64:
                if rng.random() < 0.08:
                    text = self.mixed(text)
                ink, label = self.hand(text), text
                if ink is not None and rng.random() < 0.12:  # a printed label before the entry
                    head = rng.choice(PRINTED) + rng.choice(["", ":", "："])
                    a, b = self.tight(self.printed(head)), self.tight(ink)
                    if a is None or b is None:
                        continue
                    h = max(a.shape[0], b.shape[0])
                    pad = lambda m: np.pad(m, (((h - m.shape[0]) // 2, h - m.shape[0] - (h - m.shape[0]) // 2), (0, rng.randint(10, 60))))
                    ink, label = np.hstack([pad(a), pad(b)]), head + text
            elif kind < 0.72:
                charset = rng.choice(list(HAND_ZH))
                text = self.zh_text(charset)
                ink, label = self.hand(text, zh=charset), text
            else:
                script = rng.choice(["ja", "ja", "gb2312", "big5"])
                text = text if script == "ja" else self.zh_text(script)
                ink, label = self.printed(self.mixed(text) if rng.random() < 0.5 else text, script), None
            ink = None if ink is None else self.tight(ink)
            if ink is None or min(ink.shape) < 8:
                continue
            return self.photograph(ink, label is None), label

    def photograph(self, ink, held):
        rng = self.rng
        h, w = ink.shape
        if h < 50:  # a lone dash or comma is still cut out with room around it
            ink = np.pad(ink, (((50 - h) // 2 + 1,) * 2, (0, 0)))
            h = ink.shape[0]
        m = lambda lo, hi: max(0, int(h * rng.uniform(lo, hi)))
        ink = np.pad(ink, ((m(0, .18), m(0, .18)), (m(0, .25), m(0, .25))))
        h, w = ink.shape
        angle = rng.gauss(0, 0.5)
        if w < 1500 and abs(angle) > 0.3:
            ink = cv2.warpAffine(ink, cv2.getRotationMatrix2D((w / 2, h / 2), angle, 1), (w, h))
        if rng.random() < 0.10:  # ruled line or cell border
            y = rng.choice([rng.randint(0, 4), h - 1 - rng.randint(0, 6)])
            ink = ink.copy()
            cv2.line(ink, (0, y), (w, y), rng.randint(60, 255), rng.randint(1, 4))
        width = max(16, round(48 * w / h))
        if rng.random() < 0.5:  # through twice the size, as small scans are
            ink = cv2.resize(ink, (width * 2, 96), interpolation=cv2.INTER_AREA)
        ink = cv2.resize(ink, (width, 48), interpolation=rng.choice([cv2.INTER_AREA, cv2.INTER_AREA, cv2.INTER_LINEAR]))
        ink = ink.astype(np.float32)[..., None] / 255
        paper = np.full(3, rng.uniform(215, 255)) + self.np.normal(0, 3, 3)
        dark = rng.uniform(0, 110)
        pen = np.array([dark + rng.choice([0, 0, rng.uniform(20, 120)]), dark, dark])  # BGR: black or blue
        image = paper * (1 - ink) + pen * ink + self.np.normal(0, rng.uniform(0, 5), (48, width, 1))
        image = np.clip(image, 0, 255).astype(np.uint8)
        if held and rng.random() < 0.08:  # light text on a dark ground
            image = 255 - image
        if rng.random() < 0.2:
            image = cv2.GaussianBlur(image, (3, 3), rng.uniform(0.3, 0.8))
        if rng.random() < 0.3:
            image = cv2.imdecode(cv2.imencode(".jpg", image, [1, rng.randint(40, 90)])[1], 1)
        return image


def work(fonts, text, seed, batch, queue):
    cv2.setNumThreads(1)
    lines = Lines(fonts, text, seed)
    while True:  # lines of similar length go together
        pool = sorted((lines.sample() for _ in range(batch * 8)), key=lambda s: s[0].shape[1])
        groups = [pool[i:i + batch] for i in range(0, len(pool), batch)]
        lines.rng.shuffle(groups)
        for group in groups:
            width = min(1200, max(320, max(s[0].shape[1] for s in group)))
            x = np.zeros((len(group), 3, 48, width), np.float32)
            for i, (image, _) in enumerate(group):
                if image.shape[1] > width:
                    image = cv2.resize(image, (width, 48), interpolation=cv2.INTER_AREA)
                x[i, :, :, :image.shape[1]] = image.transpose(2, 0, 1) / 127.5 - 1
            queue.put((x, [label for _, label in group]))


def load(weights):
    import torch
    from transformers import AutoModelForTextRecognition
    model = AutoModelForTextRecognition.from_pretrained(weights).eval()
    for block in model.model.modules():  # the ONNX file has these joined
        conv, norm = getattr(block, "convolution", None), getattr(block, "normalization", None)
        if conv is not None and isinstance(norm, torch.nn.BatchNorm2d):
            block.convolution = torch.nn.utils.fusion.fuse_conv_bn_eval(conv, norm)
            block.normalization = torch.nn.Identity()
    return model


def places(model, graph):
    """Parameter name -> (initializer, transposed), found by equal values."""
    from onnx import numpy_helper
    found = {}
    arrays = [(i, numpy_helper.to_array(i)) for i in graph.initializer if i.data_type == 1]
    for name, p in model.named_parameters():
        value = p.detach().numpy()
        for initializer, array in arrays:
            for turned in (False, True):
                v = value.T if turned and value.ndim == 2 else value
                if v.size == array.size and np.abs(v.ravel() - array.ravel()).max() < 1e-3 * max(1, np.abs(array).max()):
                    found.setdefault(name, (initializer, turned and value.ndim == 2))
        if name not in found:
            raise SystemExit(f"{name} is not in the ONNX file")
    return found


def train(args):
    import copy
    import onnx
    import torch
    from onnx import numpy_helper
    from transformers import AutoImageProcessor

    torch.manual_seed(0)
    torch.set_num_threads(args.threads)
    characters = AutoImageProcessor.from_pretrained(args.weights).character_list
    index = {c: i for i, c in enumerate(characters)}
    model = load(args.weights)
    onnx_file = onnx.load(args.source)
    where = places(model, onnx_file.graph)
    old = copy.deepcopy(model).requires_grad_(False)
    average = copy.deepcopy(model).requires_grad_(False)
    before = {name: p.numpy() for name, p in old.named_parameters()}

    def logits(m, x):
        return m.head.head(m.head.encoder(m.model(x).last_hidden_state).last_hidden_state)

    def save():
        for name, p in average.named_parameters():
            initializer, turned = where[name]
            value = before[name] + args.mix * (p.numpy() - before[name])
            value = value.T if turned else value
            value = np.ascontiguousarray(value.reshape(tuple(initializer.dims)))
            initializer.CopyFrom(numpy_helper.from_array(value, initializer.name))
        onnx.save(onnx_file, args.out)

    queue = multiprocessing.Queue(24)
    for seed in range(args.workers):
        multiprocessing.Process(target=work, args=(args.fonts, args.text, seed, args.batch, queue), daemon=True).start()
    optimizer = torch.optim.AdamW(model.parameters(), lr=args.rate, weight_decay=0)
    start = saved = time.time()
    step, sums = 0, [0.0, 0.0, 0]
    while (done := (time.time() - start) / (args.minutes * 60)) < 1:
        x, labels = queue.get()
        x = torch.from_numpy(x)
        hand = [i for i, t in enumerate(labels) if t is not None and all(c in index for c in t)]
        keep = [i for i, t in enumerate(labels) if t is None]
        out = logits(model, x).log_softmax(-1)
        loss = 0
        if hand:
            target = [[index[c] for c in labels[i]] for i in hand]
            ctc = torch.nn.functional.ctc_loss(
                out[hand].transpose(0, 1), torch.tensor(sum(target, [])),
                torch.full((len(hand),), out.shape[1]), torch.tensor([len(t) for t in target]),
                reduction="mean", zero_infinity=True)
            loss = loss + ctc * len(hand) / len(labels)
            sums[0] += float(ctc.detach())
        if keep:
            answer = logits(old, x[keep]).log_softmax(-1)
            drift = (answer.exp() * (answer - out[keep])).sum(-1).mean()
            # Spaces are restored from small probabilities, so these count extra.
            p, q = (v[..., -1].exp().clamp(1e-6, 1 - 1e-6) for v in (answer, out[keep]))
            drift = drift + 5 * (p * (p / q).log() + (1 - p) * ((1 - p) / (1 - q)).log()).mean()
            loss = loss + args.hold * drift * len(keep) / len(labels)
            sums[1] += float(drift.detach())
        if not hand and not keep:
            continue
        rate = args.rate * min(1, (step + 1) / 200) * (0.02 + 0.98 * (1 + np.cos(np.pi * done)) / 2)
        for group in optimizer.param_groups:
            group["lr"] = rate
        optimizer.zero_grad()
        loss.backward()
        torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
        optimizer.step()
        step += 1
        sums[2] += 1
        with torch.no_grad():
            slow = min(0.999, step / (step + 10))
            for a, b in zip(average.parameters(), model.parameters()):
                a.lerp_(b, 1 - slow)
        if step % 100 == 0:
            print(f"{time.time() - start:6.0f}s step {step} ctc {sums[0] / sums[2]:.3f} "
                  f"drift {sums[1] / sums[2]:.4f} queue {queue.qsize()}", flush=True)
            sums = [0.0, 0.0, 0]
        if time.time() - saved > 300:
            save()
            saved = time.time()
    save()


def text(args):
    import json
    import zlib
    data = zlib.decompressobj(31).decompress(pathlib.Path(args.source).read_bytes())
    found = set()
    for line in data.split(b"\n")[:-1]:  # the last one may be cut off
        book = json.loads(line)
        if book["meta"].get("文字遣い種別") == "新字新仮名":
            parts = (s.strip() for s in re.findall(r"[^。\n「」『』]{4,60}[。」]?", book["text"]))
            # Nothing like the sentences of eval-handwriting.py.
            parts = [s for s in parts if len(s) >= 4 and not re.search("明日の会議|受付に置|コピーして|資料を", s)]
            found.update(parts[:300])
    lines = sorted(found)
    random.Random(0).shuffle(lines)
    pathlib.Path(args.out).write_text("\n".join(lines[:150000]), encoding="utf-8")


def preview(args):
    lines = Lines(args.fonts, args.text, 1)
    sheet = np.full((26 * 54, 1500, 3), 128, np.uint8)
    start = time.time()
    for i in range(26):
        x = 0
        while x < 1100:
            image, label = lines.sample()
            image = image[:, :1500 - x]
            sheet[i * 54:i * 54 + 48, x:x + image.shape[1]] = image
            x += image.shape[1] + 16
    print(f"{time.time() - start:.1f}s")
    cv2.imwrite(args.out, sheet)


def main():
    parser = argparse.ArgumentParser(usage=__doc__.split("\n\n")[1])
    commands = parser.add_subparsers(required=True)
    p = commands.add_parser("text")
    p.set_defaults(run=text)
    for name in ("source", "out"):
        p.add_argument(name)
    p = commands.add_parser("preview")
    p.set_defaults(run=preview)
    for name in ("fonts", "text", "out"):
        p.add_argument(name)
    p = commands.add_parser("train")
    p.set_defaults(run=train)
    for name in ("fonts", "text", "weights", "source", "out"):
        p.add_argument(name)
    p.add_argument("--minutes", type=float, default=60)
    p.add_argument("--rate", type=float, default=1e-4)
    p.add_argument("--hold", type=float, default=5.0)
    p.add_argument("--mix", type=float, default=0.75,
                   help="how far to go from the old weights to the trained ones")
    p.add_argument("--batch", type=int, default=16)
    p.add_argument("--workers", type=int, default=1)
    p.add_argument("--threads", type=int, default=3)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()

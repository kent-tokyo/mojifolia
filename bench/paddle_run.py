#!/usr/bin/env python3
"""PaddleOCR worker; run with the Python that has paddleocr installed.

usage: paddle_run.py same|default|structure <out dir> <lang=image>...

same       PP-OCRv6 small detection and recognition (the files mojifolia v6 uses;
           Korean: korean_PP-OCRv5_mobile_rec)
default    PaddleOCR's own model choice for the language
structure  PP-StructureV3, for tables
Document orientation and unwarping are off in all three, so that boxes stay in
the coordinates of the input image.
"""
import json
import os
import pathlib
import sys
import time

os.environ.setdefault("PADDLE_PDX_MODEL_SOURCE", "huggingface")
os.environ.setdefault("HF_HUB_DISABLE_XET", "1")

LANG = {"ja": "japan", "zh-Hans": "ch", "zh-Hant": "chinese_cht", "ko": "korean"}
OFF = dict(use_doc_orientation_classify=False, use_doc_unwarping=False,
           use_textline_orientation=False, device="cpu", cpu_threads=4)


def build(config, lang):
    if config == "structure":
        from paddleocr import PPStructureV3
        return PPStructureV3(lang=LANG[lang], use_formula_recognition=False, use_seal_recognition=False,
                             use_chart_recognition=False, **OFF)
    from paddleocr import PaddleOCR
    if config == "default":
        return PaddleOCR(lang=LANG[lang], **OFF)
    rec = "korean_PP-OCRv5_mobile_rec" if lang == "ko" else "PP-OCRv6_small_rec"
    return PaddleOCR(text_detection_model_name="PP-OCRv6_small_det",
                     text_recognition_model_name=rec, **OFF)


def lines(result):
    return [{"text": t, "box": [float(v) for v in b]}
            for t, b in zip(result["rec_texts"], result["rec_boxes"])]


def main():
    config, out = sys.argv[1], pathlib.Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    engines = {}
    for item in sys.argv[3:]:
        lang, path = item.split("=", 1)
        # Japanese and the Chinese scripts share models in "same".
        key = ("ko" if lang == "ko" else "ja") if config == "same" else lang
        if key not in engines:
            engines[key] = build(config, lang)
        start = time.perf_counter()
        page = {"lines": [], "failed": False}
        try:
            result = engines[key].predict(path)[0]
            if config == "structure":
                page["tables"] = [t["pred_html"] for t in result["table_res_list"]]
                page["lines"] = [{"text": x, "box": None} for b in result["parsing_res_list"]
                                 for x in str(b.content).split("\n")]
            else:
                page["lines"] = lines(result)
        except Exception as e:
            page["failed"], page["error"] = True, type(e).__name__
        page["seconds"] = time.perf_counter() - start
        (out / f"{pathlib.Path(path).stem}.json").write_text(json.dumps(page, ensure_ascii=False), encoding="utf-8")


main()

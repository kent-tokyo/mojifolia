# 比較条件と測定値

測定日 2027-01-01。4 コア Linux コンテナ、Rust 1.100.1、RTen 0.28.0、release ビルド。

固定入力は `tests/fixtures/pages/`（自作の印刷風ページ各言語 1 枚、900×620、6 行、`scripts/make-fixtures.py`）。
**動作確認用の合成画像であり、精度の主張には使えない。** 指示書の公開比較（200 ページ以上、人手確認済み正解）は未実施。

## 再現

```sh
scripts/fetch-models.sh
git clone https://github.com/kent-tokyo/ocrs-cjk && git -C ocrs-cjk checkout bf18a1d
cargo build --release --manifest-path ocrs-cjk/Cargo.toml -p ocrs-cjk-cli
scripts/baseline.sh ocrs-cjk/target/release/ocrs          # 旧版
cargo build --release
for l in ja zh-Hans zh-Hant ko; do
  target/release/mojifolia recognize tests/fixtures/pages/$l.png \
    --models models/local.toml --lang $l --format json > out/new/$l.json   # mkdir -p out/new
done
python3 scripts/eval.py tests/fixtures/pages out/new
```

## ページ全体 CER（Unicode スカラー値、空白保持。NFC 後も同値）

すべて PP-OCRv5 mobile（韓国語は korean_PP-OCRv5 mobile_rec）。参照実装は RapidOCR（onnxruntime、向き分類なし、同じモデル）。

| 言語 | 正解文字数 | 旧版 ocrs-cjk | mojifolia | 差 | 参照実装 | mojifolia v6 small |
|---|---|---|---|---|---|---|
| ja | 86 | 15.12% | 11.63% | −3.49 | 12.79% | 9.30% |
| zh-Hans | 82 | 9.76% | 12.20% | +2.44 | 9.76% | 4.88% |
| zh-Hant | 79 | 5.06% | 5.06% | 0.00 | 5.06% | 6.33% |
| ko | 85 | 9.41% | 9.41% | 0.00 | 11.76% | 11.76% |
| 4 言語平均 | | 9.84% | 9.57% | −0.27（相対 −2.7%） | 9.84% | 8.07% |
| 混在（専用セット） | 0 | 未測定 | 未測定 | | | |

- 検出は全条件で 6/6 行（IoU 0.5 以上）、未検出 0。読み順の誤りなし。
- `--lang auto` の mojifolia は 11.63 / 12.20 / 5.06 / 9.41%（平均 9.57%）。
- 指示書の目標のうち「言語別の悪化 0.5 ポイント以内」は zh-Hans で未達、「平均を相対 10% 改善」も未達（v5 同士）。
- 評価用 4 枚に合わせた閾値調整はしていない。

## 認識器単体 CER（正解矩形＋余白 6px の行画像）

ja 16.05% / zh-Hans 10.39% / zh-Hant 6.76% / ko 11.25%
（`cargo test --release --test real_models -- --ignored --nocapture`）

## 時間とメモリ

| 言語 | 起動から出力まで（モデル読込込み、3 回の中央値） |
|---|---|
| ja | 0.46 s |
| zh-Hans | 0.43 s |
| zh-Hant | 0.43 s |
| ko | 0.41 s |

最大 RSS は約 105 MB。定常処理の p50/p95 は Phase 6 で測る。

## 主な誤り

- 和欧混在の空白と全角空白が落ちる（`型番 AB-012　濃度` → `型番AB-012濃度`）。
- `髙`→`高`、`ロ`→`口`、`一`→`ー`。
- `℃`／`°C` が `C`、`°℃`、`'C` になる。
- `LOT O01I` の字形混同。韓国語モデルは漢字を 1 字も出力できない。

## zh-Hans の悪化の切り分け（2027-01-01）

- 空白（半角と全角）を除いた CER は、固定サンプルで旧版 4.05% に対し mojifolia 2.70%。**悪化分はすべて空白の脱落。**
- 評価用とは別の調整用 12 ページ（`scripts/make-dev.py`、書体・サイズ違い）では、空白込みの zh-Hans は旧版 16.86% に対し 16.08%。系統的な悪化はない。
- 空白を除くと調整用では旧版がわずかに良い（zh-Hans 0.97 対 1.93%、zh-Hant 0.00 対 1.45%）。主因は `%` が `％` になることと、全角空白を含む大きい行が 2 矩形に分かれること。
- 調整用で unclip_ratio、min_width、threshold を振ったが、全言語で改善する値はなく、設定は公式値のままにした。

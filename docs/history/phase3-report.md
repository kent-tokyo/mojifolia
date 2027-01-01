# Phase 3 報告（2027-01-01）

## 1. 完成した機能

- 読み順: 段組み、段をまたぐ見出し、左右の余白注、横見出し付き縦書き、段（上下）のある縦書き。短い項目名と値の並び（帳票）は行順。
- `--orient`（90/180/270 度。PP-LCNet_x1_0_doc_ori、Apache-2.0）と `--deskew`。自信がない場合は原画像のまま警告。座標は常に入力画像基準。
- ルビを親行と文字範囲に対応付け。注音は別の種別。曖昧なものは独立行。`--text all|body|annotated`。
- JSON の schema_version は 1.1（`role` と `parent` を追加）。

主な変更: `src/layout.rs`、`src/engine.rs`、`src/backend/orient.rs`、`src/source.rs`、`tests/layout.rs`、`scripts/make-layout.py`、`scripts/eval-layout.py`。

試し方（モデル取得を再実行すると向き判定モデルが追加される）:

```sh
scripts/fetch-models.sh && cargo run --release -- recognize tests/fixtures/layout/ruby-vertical-ja.png --models models/local.toml --lang ja --text annotated
```

## 2. テスト

| 区分 | 成功 | 失敗 | スキップ |
|---|---|---|---|
| 通常（モデルなし。doctest 3 件を含む） | 30 | 0 | 4（実モデル用。下の行で実行） |
| 実モデル（`--ignored`） | 4 | 0 | 0 |

`fmt`、`clippy -D warnings`、`check --no-default-features` も通過。固定 4 サンプルの CER は Phase 2 から変化なし（平均 9.57%）。上流 ocrs の再現と旧版のテストは今回再実行していない。

## 3. 測定（自作の合成画像。開発用で、閾値をこれに合わせたため精度の根拠にはならない）

| sample | CER | lines found | order agreement | ruby tp/fp/fn |
|---|---|---|---|---|
| columns-ja | 0.00% | 7/7 | 21/21 | - |
| columns-ko | 0.00% | 7/7 | 21/21 | - |
| columns-zh-Hans | 0.00% | 7/7 | 21/21 | - |
| columns-zh-Hant | 0.00% | 7/7 | 21/21 | - |
| ruby-horizontal-ja | 1.82% | 6/7 | 15/15 | 2/1/2 |
| ruby-vertical-ja | 2.08% | 6/6 | 15/15 | 3/0/0 |
| skew-ja | 12.79% | 6/6 | 15/15 | - |
| skew-ko | 10.59% | 6/6 | 15/15 | - |
| skew-zh-Hans | 10.98% | 6/6 | 15/15 | - |
| skew-zh-Hant | 6.33% | 6/6 | 15/15 | - |
| turn180-ja | 11.63% | 6/6 | 15/15 | - |
| turn180-ko | 9.41% | 6/6 | 15/15 | - |
| turn180-zh-Hans | 12.20% | 6/6 | 15/15 | - |
| turn180-zh-Hant | 5.06% | 6/6 | 15/15 | - |
| turn270-ja | 11.63% | 6/6 | 15/15 | - |
| turn270-ko | 9.41% | 6/6 | 15/15 | - |
| turn270-zh-Hans | 12.20% | 6/6 | 15/15 | - |
| turn270-zh-Hant | 5.06% | 6/6 | 15/15 | - |
| turn90-ja | 11.63% | 6/6 | 15/15 | - |
| turn90-ko | 9.41% | 6/6 | 15/15 | - |
| turn90-zh-Hans | 12.20% | 6/6 | 15/15 | - |
| turn90-zh-Hant | 5.06% | 6/6 | 15/15 | - |
| vertical-ja | 0.00% | 6/6 | 15/15 | - |
| vertical-zh-Hans | 0.00% | 6/6 | 15/15 | - |
| vertical-zh-Hant | 0.00% | 6/6 | 15/15 | - |

- 旧版は段組み、向き判定、ルビの親文字範囲を同じ形で出力できないため、比較していない。
- 傾き 3 度の画像は 1 段組みなので、読み順の検証にはなっていない。傾き補正は単体テストで確認した。
- `--orient` は、正立の 13 画像をどれも回転させなかった。

## 4. 最も悪かったサンプル

- ruby-horizontal-ja: 隣り合う 2 つのルビが 1 矩形に結合し、対応が 1 件にまとまった（tp 2 / fp 1 / fn 2）。
- 仮説: 検出モデルが小さい文字の間の空きを分離できない。
- 次に試すこと: 空白を含むルビ行を文字位置で分割する。

ほかに、ルビの小書き文字の脱落（「とうきょうと」→「とうきうと」）が縦書きで出た。

## 5. 次に進める項目と保留

- 進める: Phase 4（表と誤認識レビュー）。
- 保留: 実資料での縦書き・段組み・ルビの評価（利用許可のある資料と正解が要る）、注音の認識（対応モデルがない）。

# 移行元の一覧（ocrs-cjk bf18a1d）

いずれも MIT OR Apache-2.0。「テスト」は旧版にある単体テスト数。mojifolia へ移植済みのものは「扱い」に明記し、それ以外は未移植。

| 移行元 | 入力 | 失われる情報 | 依存型 | テスト | 扱い |
|---|---|---|---|---|---|
| `cjk_text::{is_cjk, segment, alphabet_chars}` | `char` / `&str` | なし。`segment` は空白を捨てる | なし | 32 | 文字種判定だけ新規実装（`src/cjk.rs`）。辞書はモデル同梱の yml から作るためアルファベット生成は不要 |
| `OcrEngine`（検出・認識） | 画素、RTen モデル、辞書文字列 | 色（濃淡化）、複数コードポイントのラベル | rten | 9 | 直接接続で置き換え（`src/backend/`） |
| `deskew`, `auto_rotate`, `rotate90_cw` | RGB テンソル | 回転角以外の変換履歴。逆変換がない | rten-tensor | 6 | Phase 3。`Transform` に角度と逆変換を残して移植 |
| `detect_tables`, `group_into_blocks` | `TextLine` 列 | セルから元行への対応、結合セル | ocrs-cjk | 3 | Phase 4 |
| `detect_ruby`, `RubyLine` | `TextLine` 列 | 親文字の範囲（行全体の対応のみ）、注音の区別 | ocrs-cjk | 2 | Phase 3 |
| `apply_ja`, `normalize_ja` | `TextLine` 列 | 原文を上書きする | ocrs-cjk | 7 | Phase 4。候補と根拠を返す形に変える |
| `output.rs`（JSON, TSV, hOCR, ALTO） | `TextLine` 列 | JSON は状態・読み順・スキーマ版がない | ocrs-cjk, serde_json | 8 | JSON と text を新規実装。旧 JSON の取り込みは `from_ocrs_cjk_json`。他形式は Phase 5 |
| `pdf.rs` | PDF パス、OCR 結果 | 画像抽出はページ表示を再現しない場合がある | lopdf | 0 | Phase 5。PDF 入力は現状 `PdfUnsupported` |

## 上流 ocrs をそのまま使えない確認

`tools/compare/tests/upstream.rs` で再現する。上流 8ac950d（0.14.0）に PP-OCRv5 を与えると、検出は
`model input shape is not supported`、認識は `inference failed` になる。

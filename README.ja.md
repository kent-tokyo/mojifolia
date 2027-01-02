# mojifolia

[![codecov](https://codecov.io/gh/kent-tokyo/mojifolia/graph/badge.svg)](https://codecov.io/gh/kent-tokyo/mojifolia)

日本語、簡体字中国語、繁体字中国語、韓国語の印刷文書を読み取る、pure RustのOCRです。
認識はすべて手元のマシンで行い、ネットワークには接続しません。

[English README](README.md) | [ドキュメント(英語)](docs/README.md) | [変更履歴(英語)](CHANGELOG.md)

- [pure Rust](#pure-rust)です。CやC++のライブラリ、ONNX Runtime、Tesseract、Pythonは使いません
- 画像を読み取り、テキスト、位置と読み順を含むJSON、表のCSVを出力します
- hOCR、ALTO、TSV、PAGE XMLも出力できます
- 文字を読まずに位置だけを返せます。画面のスクリーンショットにも使えます(`mojifolia detect`)
- WindowsとmacOSのアプリのウィンドウから文字列を探して座標を返します([mojifolia-desktop](crates/mojifolia-desktop/README.md))
- 段組み、縦書き、ルビに対応しています
- スキャンしたPDFを検索可能にします
- 請求書、貿易帳票、財務諸表、SDSの項目を取り出します([対応帳票](#対応帳票))
- 読めなかった行は隠さず、印を付けて出力に残します
- コマンドとしても、Rustのライブラリとしても使えます

まだ初期の版です。現代の印刷物が最も得意で、表、新聞、古い印刷物は苦手です。使う前に[精度](#精度)を確認してください。
APIとJSONの形式は、1.0までに変わる可能性があります。

この文書は[英語版](README.md)の翻訳です。内容が異なる場合は英語版を優先します。

## インストール

Rust 1.94以降が必要です。

```sh
cargo install mojifolia
```

モデルは別に取得します。次の手順で、現在のディレクトリの `models/` に約70 MBをダウンロードします。
`curl` と `python3` が必要です。ネットワークを使うのはこの手順だけです。

```sh
base=https://raw.githubusercontent.com/kent-tokyo/mojifolia/v0.2.0
mkdir -p models
curl -fL -o fetch-models.sh "$base/scripts/fetch-models.sh"
curl -fL -o models/local.toml "$base/models/local.toml"
curl -fL -o models/local-v6.toml "$base/models/local-v6.toml"
bash fetch-models.sh models
```

mainブランチと次の版では、`python3` もシェルスクリプトも使わずに取得できます。Windowsでも同じです。

```sh
mojifolia fetch-models models/local-v6.toml
```

ネットワークにつながらないマシンで使う場合は、[オフラインでの導入(英語)](docs/models.md#offline-install)を参照してください。

## コマンド

```sh
# テキスト
mojifolia recognize page.png --models models/local-v6.toml --lang ja

# 文字の位置だけ(画面のスクリーンショット向け。0.2.0には含まれません)
mojifolia detect screen.png --models models/local-detect.toml

# 位置、読み順、認識状態、スコアを含むJSON
mojifolia recognize page.png --models models/local-v6.toml --lang ja --format json

# 表をCSVで出力(実験的)
mojifolia recognize form.png --models models/local-v6.toml --lang ja --format csv

# hOCR、ALTO、TSV、PAGE XML
mojifolia recognize page.png --models models/local-v6.toml --lang ja --format hocr

# 画像またはスキャンPDFから検索可能PDFを作成(実験的)
mojifolia pdf scan1.jpg scan2.jpg --models models/local-v6.toml --lang ja --output out.pdf

# PDFに保存済みの文字を取り出す(モデル不要)
mojifolia pdf-text document.pdf

# 画像やPDFをページごとに読む(必要なページだけOCR)
mojifolia read document.pdf --models models/local-v6.toml --lang ja --format json

# 安全データシート(SDS)の項目とCAS番号
mojifolia read sds.pdf --models models/local-v6.toml --sds

# 適格請求書とレシート(検算つき)
mojifolia read invoice.pdf --invoice
# Commercial Invoice、Packing List、輸出入申告書
mojifolia read shipment.pdf --trade
# 韓国・中国・台湾・欧州の税務請求書
mojifolia read invoice.pdf --tax-invoice
```

`--lang` には `ja`、`zh-Hans`、`zh-Hant`、`ko`、`auto`(既定)を指定します。入力画像はPNG、JPEG、WebPです。

| よく使うオプション | 効果 |
|---|---|
| `--orient` | 90度、180度、270度回転したページを正しい向きで読む |
| `--deskew` | 傾いたページの行を、文字の傾きに沿って並べる |
| `--text body` | ルビと余白の注を除く |
| `--text annotated` | ルビを `東京《とうきょう》` の形で本文に入れる |
| `--review` | 自信のない文字に印を付け、似た字の候補を出す(JSONのみ。本文は変えない) |

全オプションと終了コードは[コマンドの説明(英語)](docs/cli.md)、出力の形式は[JSONの説明(英語)](docs/json.md)にあります。
[他の出力形式](docs/formats.md)と[Tesseractからの移行](docs/tesseract.md)の説明(英語)もあります。

`--invoice`、`--tax-invoice`、`--trade`と、独自の帳票をTOMLのテンプレートで読み取る`--form`は[forms.md](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/forms.md)(英語)を参照してください。どちらもmainブランチの機能で、0.2.0には含まれません。

## 対応帳票

| 帳票 | 使い方 | 確認したデータ |
|---|---|---|
| 適格請求書 | `read --invoice` | サンプル書類 |
| 適格簡易請求書、領収書、レシート(明細を含む) | `read --invoice` | サンプル書類 |
| 韓国・中国・台湾の税務請求書、英語・ドイツ語・フランス語のVATインボイス | `read --tax-invoice` | サンプル書類 |
| Commercial Invoice、Packing List(英語の見出し) | `read --trade` | サンプル書類 |
| 輸出申告書(C-5010) | `read --trade` | 税関の記入例1件 |
| 輸入(納税)申告書(C-5020) | `read --trade` | サンプル書類、税関の記入例1件 |
| 貸借対照表、損益計算書、キャッシュ・フロー計算書、試算表(実験的) | Rustライブラリのみ | 実際の有価証券報告書16社分(試算表はサンプル書類のみ) |
| 安全データシート(SDS) | `read --sds` | 公開されている実物101件 |
| 独自の帳票 | `read --form` とTOMLのテンプレート | - |

0.2.0に含まれるのはSDSだけです。サンプル書類は実物より読みやすいので、使う前に手元の書類で確認してください。
読み取る項目、検算の内容、未対応の点は[対応帳票の一覧(英語)](docs/supported-forms.md)にあります。

## ライブラリ

```sh
cargo add mojifolia --no-default-features --features inference
```

```rust
use mojifolia::{Engine, Language, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // エンジンはモデルを保持するので、一度だけ読み込んで使い回します。
    let engine = Engine::from_manifest("models/local-v6.toml")?;
    let options = Options::default().with_language(Language::Ja);
    let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
    println!("{}", page.plain_text());
    for line in &page.lines {
        println!("{} {:?} {}", line.id, line.quad.bounds(), line.text);
    }
    Ok(())
}
```

| 機能フラグ | 追加される内容 |
|---|---|
| なし | 文書モデル、レイアウト、表、JSON(推論なし) |
| `inference` | `Engine` |
| `pdf` | 検索可能PDFと、保存済みの文字の取り出し。`inference` を含む |
| `cli`(既定) | `mojifolia` コマンド。`pdf` を含む |

## pure Rust

ライブラリ、コマンド、`mojifolia-desktop`と、それらの依存関係は、すべての機能フラグを有効にしてもRustだけでできています。
推論は[RTen](https://github.com/robertknight/rten)とmojifolia自身の演算で行い、ONNX Runtimeは使いません。画像とPDFの読み込みもRustです。
C、C++、アセンブリのファイルはコンパイルしません。依存関係に混ざるとテストが失敗します。
なお、ほかのRustのプログラムと同じく、Rustの標準ライブラリはOSのCライブラリを使います。`mojifolia-desktop`はWindowsとmacOSのライブラリも呼び出します。

Rustではない部分は次のとおりです。

- モデルはデータです。PaddleOCRの重みをONNXファイルで使います。
- `fetch-models` はOSの `curl` を呼び出します。ほかの処理は外部のプログラムを使いません。
- C、Python、MCPの接続部分はRustで書いています。相手側に必要なCのヘッダーと、npmパッケージの少量のJavaScriptだけが例外です。
- テスト用ページの作成、精度の測定、他のOCRとの比較に使うスクリプトはPythonです。ライブラリには含まれません。

詳しくは[設計の説明(英語)](docs/design.md#pure-rust)にあります。

## 他の言語やツールから使う

リポジトリをcloneすると、[`bindings/`](https://github.com/kent-tokyo/mojifolia/tree/HEAD/bindings)にCライブラリ、Pythonモジュール、AIアシスタント向けのMCPサーバーがあります。使い方は[bindings.md](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/bindings.md)(英語)を参照してください。Claude DesktopやClaude Codeでの設定手順は[mcp.md](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/mcp.md)(英語)にあります。パッケージレジストリには公開していません。

## モデル

| マニフェスト | 用途 |
|---|---|
| `models/local-v6.toml` | 推奨。PP-OCRv6 small。実資料での精度が高い |
| `models/local.toml` | PP-OCRv5 mobile。メモリ使用量がやや少ない |

韓国語にはどちらも同じPP-OCRv5のモデルを使います。ファイルは読み込む前に、マニフェストのSHA-256と照合します。
詳しくは[モデルの説明(英語)](docs/models.md)を参照してください。

## 精度

書籍、新聞、帳票などの実際のスキャンを `local-v6.toml` で測った結果です。

| | ja(69ページ) | zh-Hans(83) | zh-Hant(23) | ko(41) |
|---|---|---|---|---|
| 読み取れた文字の割合。順序は問わない(高いほど良い) | 88.4% | 90.5% | 94.9% | 97.9% |
| 読み順も含めた文字誤り率(低いほど良い) | 41.4% | 31.6% | 15.4% | 29.2% |

きれいな合成画像100ページでの平均文字誤り率は、`local.toml` で4.05%、`local-v6.toml` で3.12%です。
4コアでの処理時間は、小さなページで約0.3秒、実際のスキャンで約2秒です。
同じ合成画像でのTesseract 5.3.4(`fast` モデル)は6.4%で、小さなページの処理はTesseractのほうが速いです。
測定方法、他の実装との比較、メモリ使用量は[ベンチマーク(英語)](docs/benchmarks.md)にあります。

## 既知の制限

- 注音には対応していません。手書きは実験的な対応で、`models/local-handwriting.toml` が必要です([手書きの説明(英語)](docs/models.md#handwriting))。
- 韓国語のモデルは漢字を出力できません。ハングルと混ざる行は `--lang auto` か `ko` で両方のモデルを使って読みますが、文字が欠けることはあります。
- 和文と英数字の間の空白は、復元できないことがあります。
- 縦書きは小さな合成画像でしか検証していないため、警告を出します。
- PDFに文字を追加できるのは、正立した1枚の画像(JPEG、Flate、非圧縮)だけでできたページです。CCITTとJBIG2のスキャンには対応していません。
- 検索可能PDFで行の一部を選択したとき、ハイライトの位置は目安です。

## WebAssembly

| ターゲット | 機能フラグ | 確認した範囲 |
|---|---|---|
| `wasm32-wasip1` | なし | 文書、レイアウト、表のテストをNodeで実行 |
| `wasm32-wasip1` | `inference` | サンプル1ページをNodeで実行。結果はネイティブと同じで、約4.6秒 |
| `wasm32-unknown-unknown` | なし | コンパイルのみ |
| `wasm32-unknown-unknown` | `inference` | ChromiumとNodeでページを読み取り |

`Engine::from_files`はモデルをメモリから読み込みます。JavaScriptから使う場合は、
[`web/`](https://github.com/kent-tokyo/mojifolia/tree/HEAD/web)で本体とモデルを含むnpmパッケージを作れます。

## 開発への参加

[CONTRIBUTING.md(英語)](CONTRIBUTING.md)を参照してください。IssueとPull Requestは日本語でも受け付けます。

## ライセンス

MIT OR Apache-2.0。[NOTICE](NOTICE)も参照してください。モデルとフォントは同梱していません。
スクリプトで取得するPaddleOCRのモデルはApache-2.0です。

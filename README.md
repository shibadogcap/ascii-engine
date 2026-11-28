# ascii-engine

`ascii-engine`は、3D符号付き距離関数（SDF）によるリアルタイムASCIIレンダリングとキャラクター行動シミュレーションを提供するTypeScript・Rust統合エンジンです。

動物や背景の形状、質感、リグ、配色、環境レイヤをすべて外部の宣言的JSON（`schemas/animal.schema.json`と`schemas/background.schema.json`）から読み込みます。`ascii-zoo`や任意のJSONファイルを渡すだけで、エンジン本体を書き換えずに新しい動物や背景を描画できます。

## リポジトリ構成

共通スキーマを`schemas/`に配置しており、TypeScriptとRustの両ランタイムから同一仕様を参照する設計です。ブラウザ（Canvas 2D、Custom Element、React、Astro）やNode.jsヘッドレス環境向けのTypeScriptエンジンは`packages/ts/`にあります。ターミナル描画およびCLIバイナリ向けのRustエンジンは`crates/ascii-engine-tui/`にあり、依存クレートを`crossterm`のみに抑えています。

## TypeScriptパッケージのビルドと利用

`packages/ts`ディレクトリでビルドすると、ESM形式の`index.js`・`element.js`、ブラウザ向けIIFEの`ascii-engine.iife.js`・`ascii-engine.element.iife.js`、および型定義ファイルが一式そろう構成です。

```bash
cd packages/ts
pnpm install
pnpm build
```

ブラウザ上では`registerZooPack(zooPack)`でデータを登録するほか、Custom Elementの`<ascii-scene>`や互換タグ`<ascii-shiba>`を利用できます。Node.js環境では`createHeadlessScene`を呼び出すことで、DOMやCanvasを使わずにプレーンテキストやANSIカラー付きのASCIIフレームを取得できます。

## RustクレートのビルドとCLI実行

外部シリアライザに頼らず、内蔵のRFC-8259 JSONパーサ（`src/core/json.rs`）でデータパックや単体ファイルを読み込みます。

```bash
cd crates/ascii-engine-tui
cargo test
cargo build --release
```

ビルドした`target/release/ascii-engine`は、`--zoo=PATH`（または環境変数`ASCII_ZOO_DIR`、カレント・親ディレクトリ・`/data/ascii-zoo`の自動探索）からデータ一式を読み込みます。単体ファイルを直接試すときは`--animal-file=PATH`や`--background-file=PATH`を指定してください。

```bash
# 読み込まれた動物・背景の一覧表示
./target/release/ascii-engine --zoo=/data/ascii-zoo --list

# 金魚が水槽を泳ぐ様子をターミナルで実行
./target/release/ascii-engine --zoo=/data/ascii-zoo --animal=goldfish --background=aquarium

# 複数種類の動物を同時表示して1フレーム確認
./target/release/ascii-engine --zoo=/data/ascii-zoo --cast=shiba:aka,cat:mike,penguin:emperor --still --size=96x28
```

| 操作入力 | 動作内容 |
| --- | --- |
| `a` / `b` キー | 表示中の動物 / 背景の切り替え |
| `t` / `w` / `R` キー | テーマ切替 / 手動天気切替 / ライブ天気再取得 |
| `v` / `q` / `Esc` キー | 訪問キャラクターの呼び出し / 終了 |
| 地面クリック / 動物クリック | ボール投げ / 撫でアクション |

## ライセンス

MIT Licenseのもとで公開しています。詳細は`LICENSE`ファイルをご確認ください。

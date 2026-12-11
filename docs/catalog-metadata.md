# `@catalog` metadata の生成契約

## UBNF の書き方を学ぶ catalog/help との区別

VSIX の「UBNF: はじめの一歩 / Catalog・Help」は **文法を編集する人向け**の入門と構文一覧です。
その内容は `unlaxer-dsl/src/main/resources/ubnf-help/catalog.json` で管理し、
Java / Rust の共通テストで掲載サンプルを検証します。
以下の `@catalog` は **定義した言語の外部シンボル一覧**の metadata で、別の用途です。

## ルールの利用者向け説明 `@doc`

3.3.0 以降、Java-hosted / native Rust の両 Rust emitter は `@doc('説明')` を
`parser.rs` の `pub const RULE_DOCS: &[(&str, &[&str])]` に保持します。
ルール宣言順、同一ルール内の annotation 順を保存し、説明のないルールは含めません。
説明はデータであり、認識・CST・AST・評価を変更しません。未記載の文法には定数を生成せず、
従来の生成物を変えません。これは任意の HTML を実行する機能ではありません。

## 外部シンボルの catalog

`@catalog(context='...')` は parser の受理、AST、mapper、evaluator を変更しない tooling 用 annotation である。
Rust backend は annotation を捨てず、生成する `parser.rs` に次の静的 metadata を宣言する。

```rust
pub struct CatalogSpec {
    pub rule: &'static str,
    pub context: &'static str,
    pub captures: &'static [&'static str],
}

pub const CATALOGS: &[CatalogSpec] = &[
    CatalogSpec {
        rule: "VariableRef",
        context: "variable",
        captures: &["name", "type"],
    },
];
```

`CATALOGS` は文法の rule 宣言順、`captures` は名前順で安定して生成する。catalog を持たない文法には型と定数を出力せず、従来の5ファイルを変更しない。annotated rule 自身に再帰的に見つかる capture が一つもない場合は生成前に拒否する。Rust backend は曖昧な複数 `@catalog` も拒否する。この追加検査は Java の一般 validator ではなく、Java frontend/native frontend の両 Rust lowering 経路に同じ契約として実装している。

## Java と Rust の現在の境界

開発版（3.3.0 公開後）の生成 Classic LSP は、Java と両生成ホストの Rust で
`@catalog` の rule/context/capture を completion・hover に接続する（#1058）。
元文書を EditorCst として解析し、カーソルを含む非 synthetic capture のうち最短、
同じ長さなら開始位置、最後に文法宣言順で対象を決める。completion は capture の末尾も含み、
hover は末尾を含まない。位置は元文書の UTF-16 range に変換する。

resolver は対象 context と完全一致する entry を選び、名前の前方一致で補完し、
完全一致で hover を返す。同じ context/name の衝突は登録順の先勝ち。
completion の既存候補と同名の entry は追加しない。明示 language-query provider は
空結果・失敗も含め自動 catalog より優先する。未登録名・対象外 capture・空 catalog は
通常の keyword completion／syntax hover に戻る。

`initializationOptions.catalogPath`、次いで `<GRAMMAR>_CATALOG_PATH` から既存
`.tecatalog` ファイルを読む。Java は既存の `<grammar>.catalog.path` system property も
環境変数より先に参照する。区切りは host の path separator、directory 内はファイル名順。
読み取れないファイルは既存 Java 契約どおり空として扱う。明示 resolver は file 設定より優先する。
Java の `setCatalogResolver`／Rust の `set_catalog_resolver` から独自実装を登録できる。
resolver の失敗は InternalError (-32603) とし、保持文書・version・後続要求を維持する。
Rust の独自 backend は生成 `with_catalog(Server::new(backend))` で同じ metadata を利用できる。

共通 fixture は `docs/fixtures/classic-lsp/catalog.{ubnf,tecatalog,tsv}`。
`ClassicLspCatalogConformanceTest` は実 stdio で Java と両 Rust 生成経路の候補順序、
hover、UTF-16 range、衝突・未登録・空・provider 優先順位・失敗後の状態を検証する。
静的 metadata 自体は ParseContext、CST、scope store に runtime event を追加しない。
外部データ取得の別 API は [resolver tutorial](../examples/resolver-tutorial/README.md) を参照。

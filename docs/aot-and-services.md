# AOT とサービスの範囲

文法から parser を作る以外の機能——DSL を実行ファイルにする AOT、外のコンパイラを使う解析、MCP・HTTP のサービス——を、どの repository が持ち、どこまで動くかをまとめる（#1070）。

## だれが持つか

| 機能 | 持ち主 | いまの状態 | 残り |
|---|---|---|---|
| MCP・HTTP・`/healthz` | この repository | `unlaxer serve`（下の節）。Java と Rust で同じ応答 | [#1117](https://github.com/opaopa6969/unlaxer-parser/issues/1117): 本番を Node から移す |
| 生成する LSP・DAP | この repository | Java と Rust で動く（[LSP](classic-rust-lsp.md)、[DAP](classic-rust-dap.md)） | — |
| 外のコンパイラを使う解析 | この repository | 利用者が登録したときだけ動く（[外部の解析器](external-language-providers.md)） | — |
| Rust の本文を組み込む AOT | [tinyexpression](https://github.com/opaopa6969/tinyexpression) | `tinyexpression-aot` が動く | — |
| FormulaInfo 全体の AOT、式の機械語化 | tinyexpression | なし。実行時に parse して評価する | [tinyexpression#263](https://github.com/opaopa6969/tinyexpression/issues/263) |
| Java の本文から Rust への翻訳 | tinyexpression | なし。Java 用と Rust 用を別々に書く | [tinyexpression#264](https://github.com/opaopa6969/tinyexpression/issues/264) |
| AOT の結果を LSP・DAP で見る | tinyexpression | なし | [tinyexpression#265](https://github.com/opaopa6969/tinyexpression/issues/265) |

式の値と型の意味は DSL ごとに違うので、AOT は DSL の repository が持つ。この repository は、parser・typed AST・元のソースの位置を渡すところまでを受け持つ。tinyexpression との境目は [production bridge](tinyexpression-production-bridge.md) にある。

## コンパイラを起動するとき

通常の解析では、コンパイラを起動しない。

- `unlaxer` の `check`・`generate`・`forest`・`serve` は、`javac`・`rustc` などを起動しない。`generate` はソースを書くだけである。
- 生成した parser も、外のプロセスを起動しない。起動するのは、利用者が `ProviderProcess` を登録した言語だけである。
- 文法・ソースファイル・package の中の指定で、登録や許可が増えることはない。

Java と Rust の CLI・サービスについては、`PATH` に「呼ばれたら記録する偽のコンパイラ」だけを置いて確かめている（`AnalysisServiceConformanceTest`）。

## `unlaxer serve`

文法の解析を、MCP で使えるようにする。Java の CLI と Rust の CLI は、同じ要求に同じ応答を返す。

```console
$ unlaxer serve --stdio
$ unlaxer serve --http 9228
http://127.0.0.1:9228
```

- `--stdio` は、1 行に 1 つの JSON-RPC を読み、1 行で返す。入力が終わると終わる。
- `--http` は `127.0.0.1` だけで待つ。`0` を渡すと空いている番号を選び、1 行目に URL を出す。

tool は 2 つある。結果は JSON の文字列で返る。

| tool | 引数 | 結果 |
|---|---|---|
| `check` | `grammar`、`target`（`java` か `rust`） | その言語の parser を生成できるか。`unlaxer check` と同じ JSON |
| `forest` | `grammar`、`input`、`entry`（省略できる） | すべての構文木。[`unlaxer forest`](parse-forest.md) と同じ JSON |

どちらも、要求の中の文字列だけを調べる。**ファイルを読み書きせず、プロセスを起動しない。** 文法の `@import` の先は読まない。`@import` のある文法は、`forest` では `unsupported` になり、`check` では先を調べないまま答える。そういう文法は、ファイルを渡す `unlaxer check`・`unlaxer forest` で調べる。

### HTTP

| 要求 | 応答 |
|---|---|
| `POST /mcp` | 200 と JSON-RPC の応答。通知（`id` のないもの）には 202 |
| `GET /healthz` | 200 `{"name":"unlaxer","ok":true}` |
| 上の 2 つの、ほかの method | 405 |
| ほかの path | 404 |
| 1 MiB を超える本文 | 413 |
| ほかのサイトの `Origin` | 403 |

session は作らず、要求ごとに完結する。SSE と `Transfer-Encoding: chunked` の本文には対応を約束しない。認証はないので、ほかの機械へ公開するときは、認証のある gateway の後ろに置く。

### MCP

対応する method は `initialize`・`ping`・`tools/list`・`tools/call`。版は `2025-06-18`・`2025-03-26`・`2024-11-05`。

| 誤り | code |
|---|---|
| JSON として読めない | -32700 |
| 形が違う（`id` が文字列でも整数でもない、配列でまとめて送った、など） | -32600 |
| 知らない method | -32601 |
| 知らない tool、足りない引数・余分な引数・型の違う引数 | -32602 |

共通の 43 の要求と応答は [`spec-corpus/analysis-service/cases.json`](../spec-corpus/analysis-service/cases.json) にある。

### 本番のサービスとの違い

本番で動いている MCP サービスは、`mcp/server.mjs`（Node）が Java の CLI を呼ぶ、別のものである（[状態](mcp/STATUS.md)）。生成や図の出力など、書き込む tool はそちらにしかない。`unlaxer serve` への切り替えは #1117 で扱う。

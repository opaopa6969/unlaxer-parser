# AOT とサービスの範囲

文法から parser を作る以外の機能——DSL を実行ファイルにする AOT、外のコンパイラを使う解析、MCP・HTTP のサービス——を、どの repository が持ち、どこまで動くかをまとめる（#1070）。

## だれが持つか

| 機能 | 持ち主 | いまの状態 | 残り |
|---|---|---|---|
| MCP・HTTP・`/healthz` | この repository | `unlaxer serve`（下の節）。Java と Rust で同じ応答 | [#1117](https://github.com/opaopa6969/unlaxer-parser/issues/1117): 本番の切り替え（[案](#本番の切り替えの案)） |
| 生成する LSP・DAP | この repository | Java と Rust で動く（[LSP](classic-rust-lsp.md)、[DAP](classic-rust-dap.md)） | — |
| 外のコンパイラを使う解析 | この repository | 利用者が登録したときだけ動く（[外部の解析器](external-language-providers.md)） | — |
| Rust の本文を組み込む AOT | [tinyexpression](https://github.com/opaopa6969/tinyexpression) | `tinyexpression-aot` が動く | — |
| FormulaInfo 全体の AOT、式の機械語化 | tinyexpression | なし。実行時に parse して評価する | [tinyexpression#263](https://github.com/opaopa6969/tinyexpression/issues/263) |
| Java の本文から Rust への翻訳 | tinyexpression | なし。Java 用と Rust 用を別々に書く | [tinyexpression#264](https://github.com/opaopa6969/tinyexpression/issues/264) |
| AOT の結果を LSP・DAP で見る | tinyexpression | なし | [tinyexpression#265](https://github.com/opaopa6969/tinyexpression/issues/265) |

式の値と型の意味は DSL ごとに違うので、AOT は DSL の repository が持つ。この repository は、parser・typed AST・元のソースの位置を渡すところまでを受け持つ。tinyexpression との境目は [production bridge](tinyexpression-production-bridge.md) にある。

## コンパイラを起動するとき

通常の解析では、コンパイラを起動しない。

- `unlaxer` の `check`・`generate`・`forest`・`serve` は、`javac`・`rustc` などを起動しない。`generate` は、CLI でも `serve` の tool でも、ソースを書くだけである。
- 生成した parser も、外のプロセスを起動しない。起動するのは、利用者が `ProviderProcess` を登録した言語だけである。
- 文法・ソースファイル・package の中の指定で、登録や許可が増えることはない。

Java と Rust の CLI・サービスについては、`PATH` に「呼ばれたら記録する偽のコンパイラ」だけを置いて確かめている（`AnalysisServiceConformanceTest`）。

## `unlaxer serve`

文法の解析と Rust の parser の生成を、MCP で使えるようにする。Java の CLI と Rust の CLI は、同じ要求に同じ応答を返す。

```console
$ unlaxer serve --stdio
$ unlaxer serve --http 9228
http://127.0.0.1:9228
$ unlaxer serve --http 9228 --output-root /srv/unlaxer/out
http://127.0.0.1:9228
```

- `--stdio` は、1 行に 1 つの JSON-RPC を読み、1 行で返す。入力が終わると終わる。
- `--http` は `127.0.0.1` だけで待つ。`0` を渡すと空いている番号を選び、1 行目に URL を出す。
- `--output-root` は、`generate` が書いてよい場所を決める。すでにあるディレクトリを渡す。起動のときに symlink をたどった実際の場所に直し、それより後に変えることはできない。ないディレクトリ・ファイル・空の文字列を渡すと、終了コード 2 で止まる。付けないと、`generate` は一覧に出ず、呼んでも「知らない tool」になる。

### tool

結果は JSON の文字列で返る。

| tool | 引数 | 結果 |
|---|---|---|
| `check` | `grammar`、`target`（`java` か `rust`） | その言語の parser を生成できるか。`unlaxer check` と同じ JSON |
| `forest` | `grammar`、`input`、`entry`（省略できる） | すべての構文木。[`unlaxer forest`](parse-forest.md) と同じ JSON |
| `generate`（`--output-root` のときだけ） | `grammar`、`output` | Rust の parser の module を、`<output-root>/<output>` に新しく書く |

`check` と `forest` は、要求の中の文字列だけを調べ、**ファイルを読み書きせず、プロセスを起動しない。** 文法の `@import` の先は読まない。`@import` のある文法は、`forest` では `unsupported` になり、`check` では先を調べないまま答える。そういう文法は、ファイルを渡す `unlaxer check`・`unlaxer forest` で調べる。

`generate` も、要求の中の文法だけを読む。書くのは次の場所だけである。

- `output` は、英数字・`_`・`-` だけの 1〜64 文字の名前である。`/`・`.`・`..` を含む名前は、引数の誤り（-32602）になる。そのため、書く場所は必ず `<output-root>` の直下の 1 段になる。
- そのディレクトリを新しく作り、その中にだけ書く。もうあれば（symlink でも）作らず、何も書かない。上書きはしない。
- 生成する前に `check`（`target` は `rust`）と同じ検査をする。`@import` のある文法は、ここで P-IMPORT として断る。

| `status` | 意味 | 書いたもの |
|---|---|---|
| `generated` | `files` に、書いたファイルの相対パスを名前順で返す | `<output-root>/<output>` の下 |
| `exists` | `<output-root>/<output>` がもうある | なし |
| `rejected` | `check` が通らなかった。`check` にその結果が付く | なし |
| `failed` | `check` は通ったが、生成できなかった | なし |

書いたファイルの中身は、`unlaxer generate --target rust` と同じである。結果に中身は入らない。書いた先は**サーバの disk** なので、離れた client はそのファイルを読めない。消すのは運用者の仕事である。

### resource

volta は、backend の resource から skill を読む。`unlaxer serve` は、次の skill を resource として出す。本文は [`unlaxer-dsl/src/main/resources/service-skills/`](../unlaxer-dsl/src/main/resources/service-skills/) にある 1 つのファイルで、Java は classpath から、Rust は build のときに埋め込んで読む。

| resource | 出すとき | 使う tool |
|---|---|---|
| `skill://write_ubnf_grammar` | いつも | `check`・`forest` |
| `skill://build_dsl_with_unlaxer` | `--output-root` のときだけ | `check`・`generate` |

`resources/list` と `resources/read`（引数は `uri`）に答える。知らない `uri` は -32002 になる。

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

対応する method は `initialize`・`ping`・`tools/list`・`tools/call`・`resources/list`・`resources/read`。版は `2025-06-18`・`2025-03-26`・`2024-11-05`。

| 誤り | code |
|---|---|
| JSON として読めない | -32700 |
| 形が違う（`id` が文字列でも整数でもない、配列でまとめて送った、など） | -32600 |
| 知らない method | -32601 |
| 知らない tool、足りない引数・余分な引数・型の違う引数 | -32602 |
| 知らない resource | -32002 |

共通の 67 の要求と応答は [`spec-corpus/analysis-service/cases.json`](../spec-corpus/analysis-service/cases.json) にある。`root` の付いた 19 は、`--output-root` を付けて起動したサーバに送る。`AnalysisServiceConformanceTest` は、Java と Rust のサーバを stdio と HTTP で 1 つずつ、`--output-root` のありとなしで起動し、全部に同じ応答を求める。`--output-root` を付けた 4 つのサーバが書いたファイルは、パスも中身もすべて同じでなければならない。

### 本番（Node）の tool と resource の行き先（#1117）

本番で動いている MCP サービスは、`mcp/server.mjs`（Node）が Java の CLI を呼ぶ、別のものである（[状態](mcp/STATUS.md)）。その tool と resource を、`unlaxer serve` に載せるものと載せないものに分けた。載せるかどうかは、次で決めた。

- Java と Rust の両方に同じ働きがあり、同じ要求に同じ応答を返せるか。
- 要求の中だけで完結するか。書くなら、起動のときに許可した場所だけに書けるか。
- 離れた client（volta の向こうの agent）にとって意味があるか。サーバの disk に書いたものを、その client は読めない。

| 本番の機能 | `unlaxer serve` | 理由 |
|---|---|---|
| tool `validate` | 載せない。`check` が代わる | Node 版は repository の中のファイルを読み、Java の CLI の `--validate-only` を呼ぶ。`check` は要求の文字列だけで、Java と Rust の両方について生成できるかを返す |
| tool `generate` | 載せる。Rust の module だけで、`--output-root` のときだけ | Java と Rust の CLI は、同じ Rust の module を生成する（`generate --target rust`）。Java の parser 一式（Node 版の `generators`）は、Rust 側に生成器がないので載せない。`dry_run`・`clean_output` は、新しいディレクトリにだけ書くので要らない |
| tool `generate_railroad` | 載せない | Java にしかない（SVG を組み立て、PNG は AWT で描く）。図はサーバの disk に書くので、離れた client は読めない。手元の `RailroadMain` で作る |
| tool `init` | 載せない | Java にしかない。作るのは Maven のプロジェクト（`pom.xml`・Java の起動クラス・VS Code の拡張）のひな形で、人が手元で編集して build するためのものである。サーバの disk に作っても、離れた client は使えない。手元の `unlaxer init` を使う |
| tool `export_parser_ir`・`validate_parser_ir`・`convert_to_ebnf` | 載せない | Parser IR と EBNF への変換は Java にしかない。Node 版は `/tmp` に一時ファイルを書く |
| resource `skill://write_ubnf_grammar`・`skill://build_dsl_with_unlaxer` | 載せる。本文は書き直した | volta はこの 2 つを backend の resource から読む（`skill__list` の `origin` が `backend`）。載せないと、切り替えで volta から skill が消える。本文は Node 版の tool（`validate`・`convert_to_ebnf`・`init`）と、いまの UBNF にない書き方（`(* token: ... *)`）を指していたので、`check`・`forest`・`generate` に合わせて書き直した。名前は変えない |
| resource `unlaxer://spec` | 載せない | Node 版の 7 つの tool を手で書いた目録で、`tools/list` と重なる。volta の tool の一覧（`catalog__describe_service`）は `tools/list` から作られる。切り替えの前に、volta がこの resource を読んでいないことを確かめる |
| resource `unlaxer://guide`・`unlaxer://ubnf-guide` | 載せない | Node 版の tool の使い方と、いまの UBNF にない書き方を載せている。書き方は skill と repository の docs に任せる |

### 本番の切り替えの案

本番（`volta.service.json`・`run.sh`・`deploy/`）は、まだ Node のままである。切り替えは運用者の確認を得てから行う。次は、その手順と戻し方の案である。

切り替えの前に決めること:

1. **待つ address。** `unlaxer serve --http` は `127.0.0.1` だけで待つ。いまの gateway の route は `http://192.168.1.50:9228` を指しているので、そのままでは届かない。gateway が同じ機械にあるなら、route を `http://127.0.0.1:9228` に変える。別の機械にあるなら、待つ address を選ぶ option を `unlaxer serve` に足すか、同じ機械に reverse proxy を置く。
2. **tool の名前が変わること。** `unlaxer__validate` などの 7 つが消え、`unlaxer__check`・`unlaxer__forest`・`unlaxer__generate` になる。古い名前を使う client や skill がないかを確かめる。
3. **書き込み先。** 例えば `/home/opa/unlaxer-serve/out` を作り、`--output-root` に渡す。古いものを消す仕組み（systemd の timer など）も決める。
4. **session。** Node 版は `mcp-session-id` を使う Streamable HTTP の session を作る。`unlaxer serve` は session を作らない。volta の backend がそれで動くことを、本番の前に確かめる。

手順:

1. 本番の機械で `cargo build --release --locked -p unlaxer-generator` を流し、`rust/target/release/unlaxer` を作る。JVM は要らない。
2. `run.sh` の最後を `exec "$REPO_DIR/rust/target/release/unlaxer" serve --http "${PORT:-9228}" --output-root "$OUTPUT_ROOT"` に変える。classpath を作る部分は要らなくなる。
3. `deploy/unlaxer-parser.service` から `JAVA_HOME` を外し、`OUTPUT_ROOT` を足す。
4. `volta.service.json` の `type`・`description`・`mcp.description`・`tags` を、新しい tool に合わせる。
5. `systemctl --user restart unlaxer-parser` のあと、`/healthz` が 200 を返すこと、`catalog__describe_service` で tool が 3 つ・resource が 2 つになること、`skill__list` に 2 つの skill が残ることを確かめる。

戻し方:

1. 切り替えの commit を `git revert` し、本番で pull する。`run.sh` は Node を起動する形に戻る。
2. `systemctl --user restart unlaxer-parser` のあと、`catalog__describe_service` で 7 つの tool に戻ったことを確かめる。
3. `mcp/` の Node は、切り替えのあと、決めた期間に戻すことがなければ、別の PR で消す。消すまでは、上の 2 手で戻せる。

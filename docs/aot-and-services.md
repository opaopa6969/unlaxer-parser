# AOT とサービスの範囲

文法から parser を作る以外の機能——DSL を実行ファイルにする AOT、外のコンパイラを使う解析、MCP・HTTP のサービス——を、どの repository が持ち、どこまで動くかをまとめる（#1070）。

## だれが持つか

| 機能 | 持ち主 | いまの状態 | 残り |
|---|---|---|---|
| MCP・HTTP・`/healthz` | この repository | `unlaxer serve`（下の節）。Java と Rust で同じ応答 | #1117 で本番を切り替えた（[本番の切り替え](#本番の切り替え2026-12-17)） |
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
$ unlaxer serve --http 9228 --bind 0.0.0.0
http://0.0.0.0:9228
$ unlaxer serve --http 0 --bind ::1
http://[::1]:41237
```

```text
Usage: unlaxer serve (--stdio | --http <port> [--bind <address>]) [--output-root <directory>]
```

- `--stdio` は、1 行に 1 つの JSON-RPC を読み、1 行で返す。入力が終わると終わる。
- `--http` は、既定では `127.0.0.1` だけで待つ。`0` を渡すと空いている番号を選ぶ。1 行目に、実際に待っている address と番号の URL を出す。
- `--bind` は、`--http` の待つ address を選ぶ（[#1117](https://github.com/opaopa6969/unlaxer-parser/issues/1117)）。付けなければ `127.0.0.1` のまま。下の「`--bind`」を見る。
- `--output-root` は、`generate` が書いてよい場所を決める。すでにあるディレクトリを渡す。起動のときに symlink をたどった実際の場所に直し、それより後に変えることはできない。ないディレクトリ・ファイル・空の文字列を渡すと、終了コード 2 で止まる。付けないと、`generate` は一覧に出ず、呼んでも「知らない tool」になる。

- 先頭は `--stdio` か `--http <port>` で、そのあとの option は順不同である。同じ option を 2 度付ける、`--stdio` に `--bind` を付ける、値が空、などは、使い方の 1 行を出して終了コード 2 で止まる。

### `--bind`

- 受け付けるのは、IPv4 と IPv6 の address の literal だけである（`0.0.0.0`・`::` を含む）。host 名は名前解決が要り、何を指すかが起動のときの DNS で変わるので断る。書き方は Rust の `IpAddr` が読むものに合わせた: IPv4 は 10 進の 4 つの数（各 0〜255、先頭に 0 を付けない）、IPv6 は 1〜4 桁の 16 進の 8 つの組（`::` で 1 つ以上の 0 の組を省く。最後の 2 組を IPv4 の書き方にしてよい。大文字も読む）。
- 断るもの: host 名（`localhost` も）、port 付き（`127.0.0.1:9228`）、`[...]` で囲んだもの、zone 付き（`fe80::1%eth0`）、IPv4-mapped の IPv6（`::ffff:127.0.0.1`。Java は IPv4 として待つので、Java と Rust で振る舞いが分かれる）、`127.1` のような省略形。どれも `bind address must be an IP address literal: <値>` を出して終了コード 2 で止まる。
- その機械にない address（`192.0.2.1` など）は、待てないので `I/O error: ...` を出して終了コード 4 で止まる。文面は OS と言語で違う。
- 1 行目の URL は、実際に待っている address を出す。IPv6 は `[...]` で囲み、0 の組の最も長い並びを `::` に縮め、16 進は小文字にする（RFC 5952。`--bind 0:0:0:0:0:0:0:1` でも `http://[::1]:<port>` になる）。`0.0.0.0`・`::` で待つと、URL もそのまま `http://0.0.0.0:<port>`・`http://[::]:<port>` になる。つなぐ側は、その機械の address を使う。
- IPv4 の address（`0.0.0.0` も）で待つと、IPv6 の接続は受けない。Java も IPv4 だけで待つ（Java は `0.0.0.0` を IPv6 も受ける `::` として待つので、IPv4 の address のときは `java.net.preferIPv4Stack` を立てる）。
- `::` で待つときに IPv4 の接続も受けるかは、Rust は OS の設定（Linux の `net.ipv6.bindv6only`。既定の 0 なら受ける）により、Java はいつも受ける。Java と Rust で同じにするなら、`::` でなく `0.0.0.0` か個々の address を選ぶ。
- **認証はない。** loopback 以外で待つと、その address に届くだれでも、`check`・`forest` と、`--output-root` を付けたときは `generate`（サーバの disk に書く）も呼べる。loopback 以外で待つのは、認証のある gateway（本番では volta の gateway）の後ろに置き、firewall で gateway の機械からしか届かないようにするときだけにする。`Origin` の検査（下の HTTP の表）は変わらないので、ほかのサイトのページからブラウザ経由で呼ばれることは、`--bind` でも断る。

共通の引数の事例は [`spec-corpus/analysis-service/arguments.json`](../spec-corpus/analysis-service/arguments.json) にある。断るものは、Java と Rust で終了コードと標準エラーが同じでなければならない。起動するもの（既定、`--bind 127.0.0.1`・`0.0.0.0`・`::1`・`0:0:0:0:0:0:0:1`・`::`）は、1 行目の URL を確かめ、`127.0.0.1` か `[::1]` から `/healthz` と `tools/list` が通ること、`0.0.0.0` のときは `[::1]` から届かないことを確かめる。`AnalysisServiceConformanceTest`（Java と Rust の CLI の両方）と、Rust の `tests/serve_arguments.rs` が読む。IPv6 の loopback のない機械では、IPv6 の事例を飛ばして `[assumption]` を出す。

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

session は作らず、要求ごとに完結する。SSE と `Transfer-Encoding: chunked` の本文には対応を約束しない。認証はないので、`--bind` でほかの機械へ公開するときは、認証のある gateway の後ろに置く。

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

本番で動いていた MCP サービスは、`mcp/server.mjs`（Node）が Java の CLI を呼ぶ、別のものだった（[状態](mcp/STATUS.md)）。2026-12-17 に `unlaxer serve` へ切り替え、`mcp/` は repository から消した（[本番の切り替え](#本番の切り替え2026-12-17)）。その tool と resource を、`unlaxer serve` に載せるものと載せないものに分けた。載せるかどうかは、次で決めた。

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

### 本番の切り替え（2026-12-17）

本番の MCP サービス（`unlaxer.unlaxer.org`、volta の namespace `unlaxer`）は、2026-12-17 に Node の `mcp/server.mjs` から `unlaxer serve`（Rust）に切り替えた。オーナーの承認は 2026-12-17。

本番の形:

- 機械は aerie（`192.168.1.50`）と、replica の p52（`192.168.1.61`）の 2 台。volta の gateway は `unlaxer.unlaxer.org` を 2 台に振り分ける。どちらも、system の unit `unlaxer-parser.service`（`/etc/systemd/system`）が `run.sh` を起動する。unit は変えていない（`PORT=9228` を渡す。p52 の unit には Node 用の `NODE_BIN`・`NODE_OPTIONS` も残っているが、`run.sh` は使わない）。
- 再起動は、aerie は volta の `volta__svc_restart`、p52 は p52 で `sudo systemctl restart unlaxer-parser.service` で行う。volta の `svc_restart` は replica を node で指定できない（`node=p52 に一致する environment がありません`）。2 台は同じ commit・同じ実行ファイルにそろえる。片方だけ替えると、gateway の振り分けで別の版に当たる。
- `run.sh` は `unlaxer serve --http "$PORT" --bind "$BIND" --output-root "$OUTPUT_ROOT"` を exec する。値は環境変数か、repository の直下の `run.env`（git の外。`KEY=VALUE` の行）から読む。`run.env` は、aerie が `BIND=192.168.1.50`、p52 が `BIND=192.168.1.61` で、どちらも `OUTPUT_ROOT=/home/opa/unlaxer-serve/out` を持つ。
- **待つ address。** volta の gateway は docker のコンテナから `http://192.168.1.50:9228` と `http://192.168.1.61:9228` に来るので、それぞれの機械の LAN の address で待つ。以前の Node は `0.0.0.0` で待っていたので、届く範囲は以前より狭い。認証はない。届いてよいのは gateway だけという前提は、以前と同じである（[`--bind`](#--bind)）。
- **実行ファイル。** aerie には cargo も JVM もないので、別の x86_64 Linux（glibc 2.34 以上を求める。aerie は 2.39、p52 は 2.43）で `cargo build --release --locked -p unlaxer-generator --bin unlaxer` した実行ファイルを、`rust/target/release/unlaxer` に置く。2 台に同じものを置く。置いたものの commit と sha256 は #1117 に書く。別の場所に置くときは `UNLAXER_BIN` で渡す。
- **tool の名前。** `unlaxer__validate` などの 7 つは消え、`unlaxer__check`・`unlaxer__forest`・`unlaxer__generate` になった。resource は skill の 2 つ（`skill://write_ubnf_grammar`・`skill://build_dsl_with_unlaxer`）だけになった。
- **書き込み先。** `generate` は `/home/opa/unlaxer-serve/out` の直下に新しいディレクトリを作るだけで、上書きしない。古いものを自動で消す仕組みはまだない。大きくなったら手で消す。
- **volta の registry。** registry の行は、宛先・port・`run.sh`・`/healthz` が新しい形と同じなので書き換えていない。`type`（`node`）と説明文は古いまま残る。repo の `volta.service.json` を `volta__svc_add` に渡すと replica の p52 が消えるためで、残りは #1183 で扱う。
- **session。** `unlaxer serve` は `mcp-session-id` を作らない。切り替えの前に、aerie で volta と同じ `@modelcontextprotocol/sdk` 1.30 の client から、空いている番号で起動した同じ実行ファイルにつなぎ、`initialize`・`tools/list`・`tools/call`・`resources/read` が通り、transport の誤りが出ないこと（`GET /mcp` は 405）を確かめた。

確かめること（切り替えのたび）: `http://192.168.1.50:9228/healthz`・`http://192.168.1.61:9228/healthz`・`https://unlaxer.unlaxer.org/healthz` が 200、`catalog__describe_service` で tool が 3 つ・resource が 2 つ、`skill__list` に 2 つの skill が残ること。

戻し方:

1. aerie と p52 の `~/unlaxer-parser` を、切り替えの前の commit（`ae70537`）に戻し、退避した手元の変更を戻す。退避は両方の機械の `~/unlaxer-parser-backup-20261217`（`HEAD.txt`・`local.patch`・git の外にあったファイル）にある。`run.sh` は Node を起動する形に戻る。`mcp/node_modules` と `mcp/classpath.txt` は git の外にあり、消していない。
2. aerie は `volta__svc_restart`、p52 は `sudo systemctl restart unlaxer-parser.service` で再起動し、`catalog__describe_service` で 7 つの tool に戻ったことを確かめる。
3. `mcp/` は、切り替えを確かめたあとに repository から消した。`ae70537` には `mcp/` があるので、1 の戻し方はそのまま使える。master の上で Node に戻すときは、`mcp/` を消した PR と切り替えの PR（#1182）を revert する。

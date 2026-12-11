# custom trace の予算境界 DAP fixture（#1076・#1135）

#866 の修正後の token trace の予算を、生成文法の custom callback と実 stdio DAP で検証する。
対象は、生成 Java・Java-host で生成した Rust・native で生成した Rust の3つ。

| ファイル | 内容 |
|---|---|
| `grammar.ubnf` | 6種の custom token（`ADAPTER`）を1つの文法から呼ぶ |
| `cases.json` | 共通の入力と独立した期待値 |
| `JavaMain.java.txt` | Java の callback と DAP の入口 |
| `Main.rs.txt` | Rust の callback と DAP の入口。両 host の生成物に共通 |

## 期待値

`steps` の1行は `[label, 本文, 開始 CP, 終了 CP, line, column, endLine, endColumn, "consumed:matched"]`。
label の `A|B` は、Java が A（生成 class 名）、Rust が B（基底の class 名）を表示することを示す。
行と列は 1-based、列は UTF-16。`consumed` / `matched` は解析の終わりの両 cursor。

`retained` は最終 trace に残る `[件数, UTF-8 bytes]`、`required` は `Limit` にならない最小の予算。
2つが違うのは、callback が認識して返さない leaf を、callback の終わりまで数える場合だけである
（[契約](../../token-trace.md#上限custom-parsermemo)）。

| case | 見るもの |
|---|---|
| `returned` | callback の leaf がすべて残る |
| `unreturned` / `unreturned-repeat` | 返さない leaf は残らず、callback の後の件数・bytes は戻る |
| `hidden` / `virtual` | collector が除く kind の leaf は数えない。予算が残る leaf ちょうどでも `Limit` にならない |
| `choice-loser` | 敗者の callback の leaf・`Limit`・`Unsupported` は残らない |
| `rejected` | どの予算でも同じ構文エラー |
| `undeclared` | 宣言のない callback は `Unsupported` |
| `*-removed` / `optional-match-only` / `optional-lookahead` / `optional-in-repeat` | 子がすべて除かれた collector が leaf になる（#1135） |
| `*-absent` | 中身が一致しない Optional / 反復も leaf になる |

## Java との差

- Java には trace の予算 API がない。Java の実 leaf・両 cursor・原文位置を完全な trace の基準にし、
  n-1 / n / n+1（件数と bytes）は Rust だけで動かす。
- Java には complete 宣言がない。`undeclared` は Java では表示でき、Rust では `Unsupported` になる。

`Limit`・`Unsupported` では、`stopped` を送らず、`stderr` → `terminated` → `exited` で終わる。
frame・scope・token の変数は空で、`next` / `continue` は失敗する。表示中の session からの relaunch も確かめる。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=TraceBudgetDapProtocolConformanceTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
```

証跡は `unlaxer-dsl/target/trace-budget-dap-protocol.tsv`。CI は各 host の行数まで必須にする。

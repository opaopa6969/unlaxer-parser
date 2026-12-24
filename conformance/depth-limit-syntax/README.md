# 深さの上限で止まる、間違いのある式（#1194）

`nested.ubnf` は TinyExpression の `if(...){..}else{ 入れ子 }` と同じ形を小さくした文法です。
正しい入力は `Strict` だけで進みます。一番内側に間違いがあると、各段が `Loose`（96 段の `[ ]` で深くした
別の候補）で同じ内側を試し直すので、同じ段数の正しい入力より先に深さの上限へ達します。

`cases.tsv` の入力は `if(1){1}else{` を `levels` 回、`leaf`、`}` を `levels` 回つないだものです。
`leaf` が `1+` のとき、間違いの位置は `13 * levels + 2`（期待は `1`）です。結果は次の形で書きます。

| 書き方 | 意味 |
|---|---|
| `ok` | 全文を受理する |
| `syntax@P` | 構文エラー。位置と最遠の失敗が P |
| `trailing_input@P+F` | P から先が余り、最遠の失敗が F |
| `limit@P+F` | P で資源の上限に達して止まり、それまでの最遠の構文失敗 F（P より先）が付く |
| `limit@P` | P で資源の上限に達して止まる。P より先の構文失敗はない |

両版とも 5 段までは構文エラー、6 段からは上限＋構文失敗です。正しい入力は、Rust が 84 段まで
（85 段で規則の深さ 256）、Java はこの表のすべての段数で受理します。Rust が正しい入力を受理する
84 段までは、間違いの位置と期待が両版で必ず返ります。上限の位置 P は frame の数え方が違うので版ごとに固定します。

読む試験は次の 2 つです。どちらも memo 2 通り × 診断 3 通り（AUTO / DETAILED / DETAILED_ON_FAILURE）の
すべてで同じ結果を要求します。

- Java `DepthLimitSyntaxConformanceTest`: 生成した mapper の `diagnose` と `parse`。`-DrustConformance=true` では、
  Java host と native の生成器が出した Rust parser も
- Rust `unlaxer-runtime/tests/depth_limit_syntax.rs`: 生成される規則と同じ形の手書きの規則

契約は [java-parser-limits.md](../../docs/java-parser-limits.md#間違いのある深い式) にあります。

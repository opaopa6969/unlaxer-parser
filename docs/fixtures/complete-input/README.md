# 入力の読み切りの fixture（#1133）

「入力を末尾まで読んだか」を consumed cursor で判定することを、生成 Java・Java-host で生成した Rust・
native で生成した Rust の実 stdio（LSP と DAP）で検証する。

`VIRTUAL` は `😀` を virtual の Token として読む custom callback である。cursor は進むが、collector が
Token を除くので、root Token の本文には `😀` が残らない。本文の長さで判定すると、末尾まで読んでも
途中で止まったように見える。

| ファイル | 内容 |
|---|---|
| `grammar.ubnf` | 宣言と参照の文法。`VIRTUAL` は field の捕捉の外に置く（捕捉の値は原文そのものが必要なため） |
| `cases.json` | 共通の入力と期待値。位置は 0-based、列は UTF-16 |
| `JavaMain.java.txt` / `Main.rs.txt` | callback と、LSP・DAP の入口 |

`cases.json` の `token` / `ast` は DAP の表示モードで、`steps` の1行は
`[frame 名, line, column, endLine, endColumn]`。

| case | 見るもの |
|---|---|
| `plain` | 普通の入力 |
| `virtual` | 診断なし。色付け・補完・定義・step がすべて出る |
| `partial` / `partial-virtual` / `partial-statement` | 途中で止まる。`offset` は cursor の UTF-16 長 |

`virtual` の `ast` の `Program` の終わり（列 13）は、cursor（列 16）ではなく残った本文の長さから決まる。
両言語とも同じで、#1133 では変えていない。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=CompleteInputProtocolConformanceTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
```

証跡は `unlaxer-dsl/target/complete-input-protocol.tsv`。CI は各 host の行数まで必須にする。

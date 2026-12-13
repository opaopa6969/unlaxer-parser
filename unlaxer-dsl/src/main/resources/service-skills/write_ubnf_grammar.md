---
name: write_ubnf_grammar
description: UBNF文法を定義・編集する手順
volta:
  version: 2
  namespace: unlaxer
  locality: global
  applies_when: "UBNF文法を定義・編集するとき"
  requires:
    tools: [unlaxer__check, unlaxer__forest]
  min_role: VIEWER
---
# UBNF文法を書く手順

`unlaxer serve` の tool は、要求に入れた文法の文字列だけを調べる。ファイルを渡すのではなく、文法の本文をそのまま `grammar` に入れる。`@import` の先は読まない。

1. 文法を書く。改行は LF にする。

   ```
   grammar Sum {
     @package: example.sum
     @whitespace: javaStyle
     @ubnf: v2
     token NUM ::= CHAR_RANGE('0','9') ;

     @root
     @mapping(Sum, params=[left, right])
     Sum ::= NUM @left '+' NUM @right ;
   }
   ```

2. `unlaxer__check` に `grammar` と `target`（`java` か `rust`）を渡し、その言語の parser を生成できるかを見る。`portable` が `false` なら、`diagnostics` の `code` と `span` を見て直す。
3. `unlaxer__forest` に `grammar` と `input` を渡し、入力の構文木をすべて見る。`ambiguous` が `true` なら、読み方が 2 つ以上ある。`status` が `rejected` なら、`furthest` の位置で読めなくなっている。
4. 2 と 3 を、診断がなくなり、意図した木が 1 つだけになるまで繰り返す。

文法の書き方は、repository の `docs/` と `unlaxer-dsl/grammar/ubnf.ubnf` を見る。

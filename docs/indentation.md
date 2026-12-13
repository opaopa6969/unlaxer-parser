# 字下げで区切る文法（INDENT / DEDENT / NEWLINE）

Python のように、行頭の字下げでブロックを区切る文法を書く（#1113 の第 1 段）。字下げの深さは解析中に変わる状態なので、固定の BOL / EOL や lexical token では書けない。`@indentation: enabled` を付けた文法だけで、`INDENT`・`DEDENT`・`NEWLINE` の 3 つの名前が組み込みの印になる。

```ubnf
grammar Input {
 @package: example.indentation
 @whitespace: javaStyle
 @indentation: enabled
 token NAME = org.unlaxer.parser.clang.IdentifierParser
 @root @mapping(Module, params=[statements])
 Module ::= [ NEWLINE ] Statement @statements { NEWLINE Statement @statements } [ NEWLINE ] ;
 Statement ::= If | Pass ;
 @mapping(If, params=[condition, body])
 If ::= 'if' NAME @condition ':' Block @body ;
 @mapping(Block, params=[statements])
 Block ::= INDENT Statement @statements { NEWLINE Statement @statements } DEDENT ;
 @mapping(Pass, params=[name])
 Pass ::= NAME @name ;
}
```

`if x:\n  a\n  b\nc` は、`If`（本体は `a` と `b`）と `Pass`（`c`）になる。

## 書き方

- `@indentation: enabled` を 1 つだけ書く。値は `enabled` だけ。
- `INDENT` と `DEDENT` は、本体が 1 つの並び（`|` のない規則）の直下に、それぞれ 1 回ずつ、`INDENT` を先に書く。この規則をブロック規則と呼ぶ。`INDENT` の前や `DEDENT` の後ろに、ほかの要素を書いてもよい。
- `NEWLINE` は、どこに書いてもよい。
- 3 つの印は捕捉（`@name`）できない。値を持たないため。
- 設定を付けない文法では、3 つの名前は普通の名前のまま。規則や token に付けてよく、生成物も変わらない（#197）。

## 意味

空白は space と tab、改行は CR と LF（CR LF は 1 つの改行）。ある行の字下げは、行頭から最初の空白でない文字までの文字列そのもの。字下げの深さは、開いているブロックの字下げの並び（字下げの stack）で表し、空の stack が一番外（字下げ `""`）を表す。今の字下げは stack の一番上。

3 つの印は、まず位置 p から空白と改行を読み飛ばし、次の文字の位置 s を見る。s が行の最初の空白でない文字（s の前に、改行か入力の先頭までに空白しかない）のとき、その行の字下げを n とする。

| 印 | 成功する条件 | 読み進める範囲 | stack |
|---|---|---|---|
| `INDENT` | s が入力の終わりでなく、n が今の字下げより長く、今の字下げで始まる | p から s まで | n を積む |
| `NEWLINE` | n が今の字下げと同じ。または s が入力の終わりで、ブロックの外にいる | p から s まで | 変えない |
| `DEDENT` | 開いているブロックがあり、n（入力の終わりなら `""`）が今の字下げより短く、今の字下げで始まり、外側のどれかの字下げと同じ | 読まない（幅 0） | 1 つ降ろす |

- tab と space の混在は、「今の字下げで始まる」の条件で拒否する。tab 1 つの行の次に space 8 つの行が来ても、深くなったとはみなさない。
- 外側のどの字下げとも合わない字下げに戻る行（例: 4 つから 2 つへ戻るが、2 つの段がない）は、`DEDENT` が失敗する。
- 深くなる行の前に `INDENT` がなければ、`NEWLINE` が失敗する（予期しない字下げ）。
- 空行と、空白だけの行は、読み飛ばすので字下げを変えない。
- 1 つの行が複数のブロックを閉じるときは、ブロックごとに `DEDENT` が成功する。`DEDENT` は読み進めないので、外側の `NEWLINE` が同じ改行をもう一度見る。
- 失敗は、印を読み始めた位置 p に記録する。
- 3 つの印は、手前で区切りの空白がすでに読み飛ばしていても同じ結果になる。`@whitespace: javaStyle` では、空白・改行・`//`・`/* */` が区切りとして読み飛ばされるので、コメントだけの行も字下げを変えない。区切りの空白は、直前の要素の範囲に入る（ほかの `javaStyle` の規則と同じ）。

## 改行のあとの続き

改行で文が終わるかどうかは、文法が決める。`@whitespace: javaStyle` の文法では、区切りが改行を読み飛ばすので、`f(a,\n  b)` は 1 つの呼び出しになる。`@whitespace: none` の文法では、括弧の中で改行を許す規則を書かない限り、同じ入力を拒否する。行末の `\` による継続は、組み込みにしない。

## 戻し

ブロック規則に入るときの字下げの stack を覚えておき、成功・失敗・先読み・choice の試行のどれで抜けても、必ず元に戻す。`INDENT` の後で本体が失敗しても、積んだ字下げは呼び出し元へ漏れない。Java はブロック規則の `parse` を `Indentation.block` で包み、stack の変化を memo の状態の版（`markMemoizationStateChanged`）に反映する。Rust は `Expr::IndentationScope` で包み、ブロックの中にいる間は failure memo を使わない。memo の有無で結果は変わらない。Rust の incremental parser は、印を含む規則の結果を再利用しない。

## 組み合わせの制限

| 診断 | 理由 |
|---|---|
| `E-INDENTATION-SETTING` | 値が `enabled` でない、または設定が 2 つ以上ある |
| `E-INDENTATION-MODE` | `@tokenStream`・`@lexicalContext` と一緒に使った。印は原文を読むため、token の並びや字句 goal とは組み合わせない |
| `E-INDENTATION-NAME` | 規則や token に `INDENT`・`DEDENT`・`NEWLINE` の名前を付けた |
| `E-INDENTATION-CAPTURE` | 印を捕捉した |
| `E-INDENTATION-BLOCK` | `INDENT`・`DEDENT` がブロック規則の直下にない、対になっていない、`DEDENT` が先にある、または本体に `|` がある |

Java（`GrammarValidator`・`PortabilityCheck`・生成）と Rust（`unlaxer check`・`unlaxer generate`）は、同じ診断を同じ subject と原文の範囲で返す。

## 実装

| | Java | Rust |
|---|---|---|
| 印 | `org.unlaxer.dsl.runtime.Indentation.IndentParser` などの終端 | `Expr::Indentation(Indentation::Indent)` など |
| ブロック規則 | 規則クラスの `parse` を `Indentation.block` で包む | 規則の本体を `Expr::IndentationScope` で包む |
| 検査 | `org.unlaxer.dsl.codegen.Indentations` | `unlaxer-generator/src/indentation.rs` |

Java の `RustBackend` と native の生成器は、同じ Rust のコードを出す。

## 確かめ方

`spec-corpus/indentation/corpus.json` は、`@whitespace: none` と `javaStyle` の 2 つの文法に、同じ入力と、手で求めた期待値（受理、拒否のときの読み進めた位置と最遠の失敗位置、受理のときの AST と範囲）を持つ。tab と space の混在、合わない DEDENT、予期しない字下げ、改行のあとの続き、CR LF、空行、入力の終わりで閉じるブロック、失敗したブロックからの戻しを含む。`invalid.json` は、診断ごとの文法と、診断の範囲を持つ。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=IndentationConformanceTest -DrustConformance=true
cargo test --manifest-path rust/Cargo.toml -p unlaxer-runtime --lib layout
```

## 残り

第 2 段の自動セミコロン挿入は [自動セミコロン挿入](automatic-semicolon.md)、第 3 段の TSX の字句は [TSX の要素](tsx.md)。

# 自動セミコロン挿入（ASI）

JavaScript のように、`;` を書かなくても、改行・`}`・入力の終わりで文が終わる文法を書く（#1113 の第 2 段）。文が終わるかどうかは、直前の字句と次の字句のあいだに改行があるかで決まるので、固定の token では書けない。`@automaticSemicolon: enabled` を付けた文法だけで、`ASI` が組み込みの印になる。

```ubnf
grammar Input {
 @package: example.asi
 @whitespace: javaStyle
 @automaticSemicolon: enabled
 token NAME = org.unlaxer.parser.clang.IdentifierParser
 @root @mapping(Program, params=[statements])
 Program ::= { Statement @statements } ;
 Statement ::= Block | Simple ;
 @mapping(Block, params=[statements])
 Block ::= '{' { Statement @statements } '}' ;
 @mapping(Simple, params=[value])
 Simple ::= Sum @value End ;
 End ::= ';' | ASI ;
 @mapping(Sum, params=[terms])
 Sum ::= NAME @terms { '+' NAME @terms } ;
}
```

`a\nb` は 2 つの文、`a + b\n+ c` は 1 つの文（`a + b + c`）、`{ a }` は 1 つの文を含むブロックになる。`a b` は拒否する。

## 書き方

- `@automaticSemicolon: enabled` を 1 つだけ書く。値は `enabled` だけ。
- `ASI` は、どこに書いてもよい。ふつうは `End ::= ';' | ASI ;` のように、`;` の代わりとして書く。`;` を先に書くと、書かれた `;` を先に使う。
- `ASI` は捕捉（`@name`）できない。値を持たないため。
- 設定を付けない文法では、`ASI` は普通の名前のまま。規則や token に付けてよく、生成物も変わらない（#197）。
- `@indentation: enabled` と一緒に書くことは拒否しない（`ASI` は字下げの stack を読まず、変えない）。ただし、2 つを組み合わせた文法の期待値は、まだ corpus に持たない。

## 意味

空白は space と tab、改行は CR と LF。`ASI` は、位置 p から空白と改行を読み飛ばし、次の文字の位置 s を見る。次のどれかのとき成功し、p から s までを読み進める。

1. s が入力の終わり。
2. s の文字が `}`。
3. s の直前に続く空白と改行の中に、改行が 1 つ以上ある（次の字句が後の行から始まる）。

どれでもなければ失敗し、失敗は p に記録する。

- 読み飛ばす範囲が空でも成功することがある（幅 0）。たとえば `@whitespace: javaStyle` では、直前の要素の区切りが改行まで読み飛ばしているので、`ASI` は改行を後ろ向きに見つけて、読み進めずに成功する。どちらの場合も結果は同じ。区切りの空白は、直前の要素の範囲に入る（ほかの `javaStyle` の規則と同じ）。
- 3 の後ろ向きの確認は、空白と改行だけを見る。`javaStyle` の `// x` は改行で終わるので、行末のコメントのあとは改行とみなす。`/* x\n */` のように、コメントの中にある改行は数えない（JavaScript と違う）。コメントの中の改行を数えたいときは、文法でコメントを区切りにしない。
- `ASI` は解析の状態を持たない。読む位置と原文だけで結果が決まるので、memo の有無で結果は変わらず、戻しも要らない。

## 改行のあとの続き

改行で文が終わるかどうかは、文法が決める。PEG は、続けられる限り読み進めてから `ASI` を試すので、`@whitespace: javaStyle` の文法では、次の行が `+ c` のように前の式を続けられるとき、文は終わらない（JavaScript の「続けられないときだけ挿入する」と同じ向き）。`@whitespace: none` の文法では、改行を読み飛ばす規則を書かない限り、`Sum` は改行の前で終わり、`ASI` がその文を閉じる。そのため次の行の `+c` は文にならず、拒否する。

`return` の直後の改行で文を終わらせる規則（JavaScript の restricted production）は組み込みにしない。

## 組み合わせの制限

| 診断 | 理由 |
|---|---|
| `E-ASI-SETTING` | 値が `enabled` でない、または設定が 2 つ以上ある |
| `E-ASI-MODE` | `@tokenStream`・`@lexicalContext` と一緒に使った。印は原文を読むため、token の並びや字句 goal とは組み合わせない |
| `E-ASI-NAME` | 規則や token に `ASI` の名前を付けた |
| `E-ASI-CAPTURE` | 印を捕捉した |

Java（`GrammarValidator`・`PortabilityCheck`・生成）と Rust（`unlaxer check`・`unlaxer generate`）は、同じ診断を同じ subject と原文の範囲で返す。

## 実装

| | Java | Rust |
|---|---|---|
| 印 | `org.unlaxer.dsl.runtime.Indentation.AutomaticSemicolonParser` の終端 | `Expr::Indentation(Indentation::AutomaticSemicolon)` |
| 検査 | `org.unlaxer.dsl.codegen.Indentations`（字下げと同じ） | `unlaxer-generator/src/indentation.rs`（字下げと同じ） |

字下げの印と同じ仕組み（Rust では `Expr::Indentation` の種類の 1 つ）にしたので、`ASI` を使わない文法の実行の経路には、何も足していない。Java の `RustBackend` と native の生成器は、同じ Rust のコードを出す。Rust の incremental parser は、印を含む規則の結果を再利用しない（`ASI` は直前の改行を見るため）。

## 確かめ方

`spec-corpus/automatic-semicolon/corpus.json` は、`@whitespace: none` と `javaStyle` の 2 つの文法に、同じ入力と、手で求めた期待値（受理、拒否のときの読み進めた位置と最遠の失敗位置、受理のときの AST と範囲）を持つ。改行・`;`・`}`・入力の終わりで終わる文、CR LF、空行、同じ行に続く文の拒否、閉じていないブロックの拒否、改行のあとの続き、行末のコメント、コメントの中の改行を含む。`invalid.json` は、診断ごとの文法と、診断の範囲を持つ。字下げと同じテストが両方を読む。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=IndentationConformanceTest -DrustConformance=true
cargo test --manifest-path rust/Cargo.toml -p unlaxer-runtime --lib layout
```

## 残り

第 3 段の TSX の字句は [TSX の要素](tsx.md)。

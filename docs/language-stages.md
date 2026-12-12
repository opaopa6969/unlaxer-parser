# 言語を扱う機能の段階

UBNF でプログラミング言語を扱うために、何ができて、何が残っているかをまとめる（#1066）。段は独立していて、どの順で進めてもよい。

| 段 | 内容 | 状態 | 仕様・issue |
|---|---|---|---|
| 1 | 左再帰と曖昧な文法の、すべての構文木を調べる | 両言語で完了 | [すべての構文木を調べる](parse-forest.md) |
| 2 | 候補を優先順位で絞り、型付き AST にする | 未着手 | [#1112](https://github.com/opaopa6969/unlaxer-parser/issues/1112) |
| 3 | 字下げ・自動セミコロン・TSX の字句 | 両言語で完了 | [字下げ](indentation.md)・[自動セミコロン](automatic-semicolon.md)・[TSX の要素](tsx.md)・[#1113](https://github.com/opaopa6969/unlaxer-parser/issues/1113) |
| 4 | 引数付き規則を、規則の引数に渡す | 未着手 | [#1114](https://github.com/opaopa6969/unlaxer-parser/issues/1114) |
| 5 | Java・TypeScript・Rust の名前と型、C++ の template | 未着手 | [#1115](https://github.com/opaopa6969/unlaxer-parser/issues/1115) |

段 1 は、Earley や GLR と同じ範囲（左再帰、曖昧、限りない木を含む任意の文脈自由文法）を扱う。生成 parser に組み込まず、調べる道具にした。生成 parser の意味（PEG）と速さを変えないためである。

## いま、できること

| やりたいこと | 使うもの |
|---|---|
| 演算子の優先順位と結合を決める | `@leftAssoc`・`@rightAssoc`・`@precedence`（[左再帰](left-recursion.md)） |
| C++ の `a * b;` のような曖昧な部分を、候補のまま残す | [曖昧さを明示する profile](explicit-ambiguity-profiles.md) |
| 文法が曖昧かどうかを確かめる | [`unlaxer forest`](parse-forest.md) |
| 規則ごとに字句を切り替える | [文脈で変わる字句](contextual-lexing.md) |
| 字下げでブロックを区切る | `@indentation: enabled` の INDENT / DEDENT / NEWLINE（[字下げ](indentation.md)） |
| `;` を省いた文を、改行・`}`・入力の終わりで終える | `@automaticSemicolon: enabled` の ASI（[自動セミコロン](automatic-semicolon.md)） |
| TSX の要素の本文を `{` まで文字列にし、閉じタグを開きタグと照合する | 規則の `@whitespace(none)` と `CAPTURE_SCOPE` / `CAPTURE` / `SAME_AS`（[TSX の要素](tsx.md)） |
| 同じ形の規則を、引数を変えて使い回す | [引数付き規則](parameterized-rules.md) |
| Java・TypeScript・Rust の一部を読む | [言語 profile](language-profiles.md) |
| 型の検査を、その言語のコンパイラに任せる | [外部の解析器](external-language-providers.md) |

対象外の構文は `UNSUPPORTED` と報告する。報告できることは、対応していることを意味しない。

## 段に共通の決まり

- 段は、Java と Rust の両方で、同じ文法・入力・独立した期待値を照合して完了とする。
- 使わない文法の生成物と速さは変えない。
- 決められないときは、曖昧・未対応・上限超過のどれかを報告する。黙って一つを選ばない。

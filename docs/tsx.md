# TSX の要素（本文の文字列と、式への切り替え）

TSX の要素の本文では、`{` までが文字列になり、`{ … }` の中ではふつうの字句（空白・コメントを読み飛ばす式）に戻る。閉じタグは開きタグと同じ名前でなければならず、閉じていない要素は拒否する（#1113 の第 3 段）。

字下げ・自動セミコロンと違い、TSX には**新しい設定も組み込みの印も足さない**。どちらの性質も、規則ごとの空白の指定（[rule trivia](rule-trivia.md)）と、捕捉の照合（[CAPTURE / SAME_AS](general-owned-capture-syntax.md)）で、文法として書ける。

- 本文が文字列になるか式になるかは、読んでいる規則で決まる。本文の規則を `@whitespace(none)` にすると、文法の既定の空白（`javaStyle`）は本文に入らない。`{` の後ろの式の規則は既定の空白に戻る。
- 閉じタグの名前は、それまでに読んだ入力（開きタグ）で決まる。`CAPTURE_SCOPE` の中で開きタグの名前を `CAPTURE` し、閉じタグで `SAME_AS` と照合する。

そのため、TSX を使わない文法の生成物と実行の経路は、何も変わらない。

```ubnf
grammar Input {
 @ubnf: v2
 @package: example.tsx
 @whitespace: javaStyle
 token NAME ::= (CHAR_RANGE('a','z') | CHAR_RANGE('A','Z'))+;
 token CHARACTERS ::= NEGATION('<>{}')+;
 @root @mapping(Program, params=[name, value])
 Program ::= 'const' NAME @name '=' Expression @value ';' ;
 Expression ::= Element | Sum ;
 @mapping(Sum, params=[terms])
 Sum ::= NAME @terms { '+' NAME @terms } ;
 @whitespace(none) @mapping(Element, params=[open, children, close])
 Element ::= CAPTURE_SCOPE('<' CAPTURE(tag, NAME) @open '>' { Child @children } '</' SAME_AS(tag) @close '>') ;
 @whitespace(none)
 Child ::= Text | Element | Embedded ;
 @whitespace(none) @mapping(Text, params=[value])
 Text ::= CHARACTERS @value ;
 @whitespace(none) @mapping(Embedded, params=[value])
 Embedded ::= Open Expression @value '}' ;
 Open ::= '{' ;
}
```

`const a = <p>x {b + c} y</p>;` は、`p` の要素（子は文字列 `x `、式 `b + c`、文字列 ` y`）になる。

## 書き方

- 要素・子・文字列・式の埋め込みの規則（上の `Element`・`Child`・`Text`・`Embedded`）に `@whitespace(none)` を付ける。親の連接が子の前後に空白を入れる決まりなので、choice だけの規則（`Child`）にも付ける。付け忘れると、本文の空白やコメントの形の文字列が区切りとして読み飛ばされる。
- 本文の文字列は、`<`・`>`・`{`・`}` 以外の文字の並び（`NEGATION('<>{}')+`）にする。JSX と同じく、`>` と `}` は本文に書けない。
- 開きの `{` だけを、既定の空白の規則（上の `Open`）に置く。`{` の後ろの空白とコメントを読み飛ばすため。式の後ろの空白は、式の規則の区切りとして読み飛ばす。閉じの `}` は `@whitespace(none)` の規則に置き、`}` の後ろの本文の空白を残す。
- 開きタグの名前を `CAPTURE(tag, …)` し、閉じタグで `SAME_AS(tag)` と照合する。要素の全体を `CAPTURE_SCOPE(…)` で包み、入れ子の要素の名前が外側の閉じタグに漏れないようにする。
- 生成する規則のクラス名と token のクラス名がぶつからないように、文字列の token には規則と違う名前（上の `CHARACTERS`）を付ける。

## 意味

- **本文**: 要素の本文では、既定の空白を読み飛ばさない。空白・改行・`//` は文字列の一部になる。`{` で文字列が終わり、`Embedded` の中の式は既定の空白とコメントを読み飛ばす。`}` の後ろは、また本文になる。
- **閉じタグ**: `SAME_AS(tag)` は、開きタグで捕捉した名前を、大文字小文字やUnicode の正規化をせずにそのまま比べる。入れ子の要素は自分の `CAPTURE_SCOPE` の中で `tag` を上書きし、抜けるときに外側の名前へ戻す。そのため `<p><b>c</b> d</p>` の外側の閉じタグは `p` と比べる。
- **失敗と戻し**: 閉じタグが違う要素、閉じる前に入力が終わる要素、閉じていない `{`、本文の `}` は拒否する。失敗した要素の捕捉は、choice の試行・先読み・`CAPTURE_SCOPE` の出口のどれでも元に戻る。捕捉に関わる生成規則は memo を使わない（[CAPTURE / SAME_AS](general-owned-capture-syntax.md) の決まり）ので、memo の有無で結果は変わらない。
- **位置**: 位置はコードポイントで数える。文字列の範囲（span）は、前後の空白を含む本文そのもの。mapper が返す文字列の値は、既存の mapper の決まりどおり前後の空白を除く。原文どおりの本文は範囲から読む。

## 対象外

属性（`<a href="x">`）、自己終了の要素（`<br/>`）、fragment（`<>…</>`）、文字参照（`&amp;`）は、同じ書き方で文法に足せるが、corpus には入れていない。TSX の `<T>` が型引数か要素かの曖昧さ（`<T,>() => …`）と、JSX の空白の整形（行の前後の空白を捨てる規則）は組み込みにしない。後者は mapper か意味の段で行う。

## 確かめ方

`spec-corpus/tsx/corpus.json` は、上の文法と、手で求めた期待値（受理、拒否のときの読み進めた位置と最遠の失敗位置、受理のときの AST と範囲）を持つ。本文の空白、本文の `//`、本文の改行、`{` での切り替えと式の中の空白・コメント、入れ子の要素、式の中の要素、閉じタグの名前の違い、閉じていない要素（入力の終わり・入れ子・`{`）、本文の `}` を含む。字下げ・自動セミコロンと同じテストが、Java の生成 parser、Java から生成した Rust、native から生成した Rust の 3 つで照合する。

```sh
mvn -pl unlaxer-common,unlaxer-dsl -am test -Dtest=IndentationConformanceTest -DrustConformance=true
```

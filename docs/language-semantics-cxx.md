# C++ の名前による読み分け（#1115 の C++ の段）

C++ には、名前が型かどうかで構文が変わる場所がある。この段では、そのうち二つを、**宣言された名前の表**から
一つの読み方に決める。名前が表にないときは、黙って選ばず曖昧だと報告する。道具は
[`unlaxer forest --select --names`](forest-selection.md#名前の表で選ぶ--names1115)（Java の CLI と Rust の CLI が
同じ JSON を出す）。

```console
$ unlaxer forest --grammar cxx.ubnf --input stmt.cpp --select --names names.json
```

## 対象の版

C++23。参照は [WG21 N4950](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/n4950.pdf)（2023-05-10、
C++23 の最終作業草案）。既存の [名前 snapshot](versioned-name-snapshots.md) と同じ版で、表の version は
`n4950` と書く（照合するのは文法の `@namePredicate` の `version` との一致だけ）。

## 対象の構文

文法は共通 corpus の [`spec-corpus/parse-forest/select-cxx-names.ubnf`](../spec-corpus/parse-forest/select-cxx-names.ubnf)
に固定する。C++ の全文法を移植したものではなく、次の読み分けに要る最小の形である。

| 入力の形 | 読み方 | N4950 の箇所 | 名前の条件（`@namePredicate`） |
|---|---|---|---|
| `a * b;` | 宣言（`a` 型の pointer `b` を宣言する）`PointerDeclaration` | [stmt.ambig]、[dcl.ptr] | `a` が TYPE |
| `a * b;` | 式文（`a` と `b` の積）`ExpressionStatement(Multiply)` | [stmt.expr]、[expr.mul] | `a`・`b` が VALUE |
| `f(a<b, c>(d));` | 引数一つ: `a<b, c>(d)` は class template `a` の特殊化への関数形式の型変換 `FunctionalCast` | [temp.names]、[expr.type.conv] | `a` が TYPE、`b`・`c` が表にある（TYPE か VALUE） |
| `f(a<b, c>(d));` | 引数二つ: `a < b` と `c > (d)` の比較 `Less`・`Greater` | [temp.names]（`<` が template 引数の始まりになるのは、`a` が template の名前のときだけ）、[expr.rel] | `a`・`b`・`c`・`d` が VALUE |

関数呼び出しの `f` と、括弧の中の `d` も VALUE を求める。識別子は ASCII の英字の並び（数字・`_`・Unicode は対象外）。
文は `;` で終わる上の二つの形の並びで、空白とコメントは Java と同じ（`@whitespace: javaStyle`）。

## 名前の規則

- **名前の表**は呼び出し側が渡す JSON で、snapshot ごとに `id`・`version`・`types`・`values` を持つ（形は
  [名前の表で選ぶ](forest-selection.md#名前の表で選ぶ--names1115)）。表は入力の中の宣言から作らない。
  `a * b;` を宣言と読んでも `b` は表に加わらない（宣言の効果を後の文に伝えることは対象外）。
- TYPE は型の名前（class・typedef・alias）と **class template の名前**、VALUE は変数・関数の名前を表す。
  C++ では、名前探索で template が見つかったときだけ `a<` を template 引数の始まりと読む。この段では
  template の名前は class template に限り、表の TYPE で表す。
- 名前は、その読み方の規則の `@namePredicate` の `kind` と照らす。`type` は TYPE だけ、`value` は VALUE だけ、
  `resolved` は TYPE か VALUE を求める。**表で違う種類なら、その読み方を捨てる。表にないなら捨てずに「未知」とし、
  未知の名前を読む木は、一つしか残らなくても選ばない**（`selection.status` は `ambiguous`）。
- 結果の `selection.names` に、残った読み方で照らした名前（規則、snapshot、名前、位置、求めた種類、表の種類）を
  並べる。未知の名前はここに `found: "unknown"` で出る。

| 表 | `a * b;` | `f(a<b, c>(d));` |
|---|---|---|
| `a` が TYPE、ほかが VALUE | `PointerDeclaration` | `FunctionalCast` |
| すべて VALUE | `Multiply` | `Less`・`Greater` |
| `a` が表にない | 曖昧（2 候補、`a` が未知） | 曖昧（2 候補、`a` が未知） |

## 対象外と、その報告

| 対象外 | 報告 |
|---|---|
| 関数 template（`f<int>(x)` の `f` が関数 template）、`template`・`typename` の曖昧さ回避の語、`>>` の分割 | 対象の文法にないので、読めなければ `rejected`。文法を広げるときは別の段にする |
| 名前空間・修飾名（`std::vector`）、scope、宣言の後方への効果、overload 解決、型推論、template の実体化 | 名前の表に入れた分類だけを使う。表を作ることはこの段の外 |
| 表に snapshot がない、version が違う、表の形が違う | 使い方の誤り（終了コード 2） |
| `@namePredicate` の capture が字句・文字列でない、または一つの選択肢に一つでない | `unsupported`（`@namePredicate capture in R`） |
| 一つの規則に `@namePredicate` が二つ、`kind` が `type`・`value`・`resolved` でない | `unsupported`（`duplicate @namePredicate in R`・`@namePredicate kind in R`） |
| 表の名前に読み方を捨てられ、どの木も残らない（例: `a` が TYPE のときの `a(d);`） | `excluded`（`names` は空） |
| `--names` を付けずに `@namePredicate` の文法を調べる | 従来どおり `unsupported`（候補を間違えて出さない） |

### 第三者のコンパイラに任せる範囲

C++ の名前の表を作ること（宣言・include・名前空間・template の探索）、型検査、overload 解決、template の実体化は、
C++ のコンパイラの仕事である。この repository には C++ の [外部の解析器](external-language-providers.md) の profile は
ない。表は、コンパイラなどで作ったものを呼び出し側が渡す。ここで決めるのは、渡された表から読み方を一つに絞ることだけで、
その表が正しいかは確かめない。

## 検証

共通 corpus [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) の `select-cxx-names` の行が、
入力と名前の表と手で書いた期待値（選んだ木、`@mapping` の型の値、曖昧な場所と候補の数、照らした名前と種類、
未対応の報告）を持つ。Java は `ParseForestConformanceTest`（`-DrustConformance=true` で native の CLI と出力を byte で比べる）、
Rust は `rust/unlaxer-generator/tests/forest_select.rs` が同じ行を照合する。表が使えない行（snapshot の version の違い、
名前の重複、id の誤り、JSON でない、鍵の違い）は、両方の CLI が終了コード 2 と同じ 1 行を標準エラーに出すことを確かめる。
capture が規則の参照になっている文法は [`select-names-capture.ubnf`](../spec-corpus/parse-forest/select-names-capture.ubnf)。

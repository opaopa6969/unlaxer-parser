# Rust の構文による読み分け（#1115 の Rust の段）

Rust の式には、文脈自由文法として素直に書くと二通りに読める形がある。

- `f(a < b, c > (d))`: 引数が二つの比較か、型引数つきの呼び出しが一つか。
- `if x == S {} {}`: `S {}` が struct の式か、`{}` が `if` の block か。

TypeScript と同じく、Rust も**宣言された名前を見ずに、構文だけで一つに決める**。

- rustc の parser（`rustc_parse`）は、名前解決の前に構文木を作る。
- Rust の文法は、取り合いになる形をそもそも持たない。
  - 式の中の型引数には turbofish `::<` が要る。
  - 比較の演算子は続けて書けない。
  - `if` の条件には struct の式を書けない。

この段では、その文法を [`unlaxer forest --select`](forest-selection.md) の文法として固定する。そして、どの入力も rustc と同じ一つの木になる（あるいは rustc と同じく読めない）ことを確かめる。名前の表（`--names`）も、記号の読み手（`--claim`）も使わない。

```console
$ unlaxer forest --grammar exprs.ubnf --input stmt.rs --select
```

## 名前の表を使わない理由

`f(a < b, c > (d))` は、`a` が generic な関数でも、必ず二つの比較である。rustc で確かめると、`fn f(_: bool, _: bool)` に渡して通る。generic な関数を呼ぶには `a::<b>(d)` と書く。`a<b>(d)` と書くと、rustc は「comparison operators cannot be chained」で断る。

`if x == S {} { y }` も、`S` が unit struct かどうかに関わらず、`S` が条件の終わりで、`{}` が `if` の block、`{ y }` は次の block である。rustc で確かめると、`{ y }` が関数の値（i32）として通る。

このように、名前は読み方を変えない。名前の意味は、構文木を作ったあとに rustc の名前解決が決める（[第三者のコンパイラに任せる範囲](#第三者のコンパイラに任せる範囲)）。たとえば、path が関数か tuple struct か、match の arm の識別子が新しい束縛か定数か、などである。

## 対象の版

Rust 1.85.0、edition 2021。[言語 profile](language-profiles.md) の `lang/rust@0.1.0` と、[外部の解析器](external-language-providers.md) の `rustc` 1.85.0 と同じ版である。根拠は次の二つ。

- 1.85.0 の [The Rust Reference](https://doc.rust-lang.org/1.85.0/reference/) の該当する節
- 1.85.0 の `compiler/rustc_parse` の振る舞い

## 対象の構文

文法は、共通 corpus の [`spec-corpus/parse-forest/select-rust-exprs.ubnf`](../spec-corpus/parse-forest/select-rust-exprs.ubnf)
に固定する。Rust の全文法を移植したものではない。読み分けに要る最小の形である。

| 形 | 規則 | 例 | Reference / rustc |
|---|---|---|---|
| path の式（turbofish の型引数つき） | `Path` | `h`、`h::<T>`、`h::<V<V<T>>>` | Paths（式の中の generic args は `::` を要る）。型の中の `>>` は二つの `>` として閉じる |
| 呼び出し | `Call` | `f(a, b)`、`h::<T>(c)` | Call expressions |
| 比較（`==`・`<`・`>`、続けて書けない） | `Comparison` | `a < b`、`x == S { a }` | Operator precedence の表で比較は「Require parentheses」。rustc は続けた比較を断る |
| struct の式（field の省略形を含む） | `StructExpression`・`Field` | `S {}`、`S { a, b: c }` | Struct expressions |
| 括弧 | `Parenthesized` | `(S {})` | Grouped expressions |
| `if`（`else`・`else if` を含む） | `IfExpression` | `if x == S {} else {}` | If expressions: 条件は「Expression except struct expression」 |
| block（文の並びと、最後の式） | `Block` | `{ y }` | Block expressions |
| 型 | `TypePath` | `T`、`V<T>` | Paths in types |

文は三つである。

- `;` で終わる式
- `if`
- block

`if` と block は `;` なしで文になる（Statements の ExpressionStatement）。

**条件の中の struct の式**については、rustc の `Restrictions::NO_STRUCT_LITERAL` と同じく決める。

- 条件の式では、演算子の両側にも struct の式を書けない（`ConditionExpression`）。
- 括弧の中と、呼び出しの引数の中では書ける。

**字句**は、次のように決める。

- 識別子は、ASCII の英字 1 文字に限る。予約語（どれも 2 文字以上）と取り合わないためである。forest は先読みの字句を持たない。
- `if` と `else` は、後ろの空白までを一つの字句として読む。`ifa` を `if a` と読まないためである。
- 空白は、空白文字（U+0020）だけにする。

| 入力 | 読み方（rustc 1.85.0 と同じ） |
|---|---|
| `f(a < b, c > (d));` | `Call(f, [Comparison(a < b), Comparison(c > (d))])` |
| `h::<T>(c);` | `Call(Path(h, <T>), [c])` |
| `h::<V<V<T>>>(c);` | `>>>` を三つの `>` として閉じる |
| `if x == S {} {}` | `IfExpression(x == S, {})` と、次の文の `Block({})` |
| `if x == S {} { y }` | 同じく、次の block の値が `y` |
| `if x == (S {}) {} else {}` | 括弧の中は struct の式 |
| `if k(S {}) {}` | 呼び出しの引数の中は struct の式 |
| `x == S { a, b: c };` | 条件でないので struct の式 |
| `a < b > (c);`・`a < b > c;`・`h<T>(c);` | `rejected`（rustc: comparison operators cannot be chained） |
| `if S {} == x {}` | `rejected`（rustc: 条件は `S` で終わり、`== x` で誤り） |

## 対象外と、その報告

| 対象外 | 報告 |
|---|---|
| 2 文字以上の識別子、予約語を識別子として書くこと、raw identifier（`r#if`） | 文法にないので `rejected`。字句を広げるときは予約語を識別子から外すこと |
| 改行・tab・コメント（Rust の block comment は入れ子になる） | `rejected` |
| `let`、空の文（`;`。rustc は `if a {} else {};` を通す）、`while`・`match`・`for`・`loop`（条件や scrutinee の struct の制限も同じ） | `rejected`。文法を広げるときは、同じく struct の式を外した条件の式を使うこと |
| リテラル、`==`・`<`・`>` 以外の演算子、method の呼び出し、field の参照、閉包、block の式を演算子の中に書くこと、`if` を値として使うこと | `rejected` |
| 名前の意味（関数か tuple struct か定数か、match の arm の識別子が束縛か path か）、型の検査、trait の解決、借用 | 構文を変えないので、この段では調べない。rustc に任せる |

### 第三者のコンパイラに任せる範囲

名前解決・型の検査・trait の解決・借用の検査は、rustc の仕事である。[外部の解析器](external-language-providers.md) の `rustc` 1.85.0 の profile は、`VALIDATE` として型・所有権・lifetime・match の網羅を返す。この段が決めるのは、rustc と同じ構文木を一つ選ぶこと、あるいは rustc と同じく読めないと報告することだけである。

## 検証

共通 corpus [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) の `select-rust-exprs` の 14 行が、入力と手で書いた期待値を持つ。期待値は次のとおりである。

- 選んだ木
- `@mapping` の型の値と位置
- `rejected` の位置

照合するテストは二つある。

- Java は `ParseForestConformanceTest`。`-DrustConformance=true` で、Java の CLI と native の CLI の出力を byte で比べる。
- Rust は `rust/unlaxer-generator/tests/forest_select.rs` で、同じ行を照合する。

期待値を作るときに、rustc 1.85.0（edition 2021、`--emit=metadata`）で、同じ形の小さな関数を compile して照らした。

- 二つの比較は、二つの `bool` を取る関数に渡して通った。
- turbofish と `>>` は通った。
- 続けた比較は断られた。
- `if x == S {} { y }` は、後ろの block を値として通った。
- `if S {} == x {}` は断られた。
- 括弧の中と引数の中の struct の式は通った。

CI では rustc でこの照合をしない。

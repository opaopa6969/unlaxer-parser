# 候補の forest から一つの木を選ぶ（`unlaxer forest --select`）

[`unlaxer forest`](parse-forest.md) は、入力のすべての構文木を出す。`--select` を付けると、そこから
`@precedence`・`@leftAssoc`・`@rightAssoc` と、明示した絞り込み（`--prefer`）で候補を絞り、
一つに決まればその木と `@mapping` の型の形をした値を、決まらなければ曖昧な場所を出す（#1112、#1154）。**最初の候補を黙って選ぶことはしない。**

```console
$ unlaxer forest --grammar expr.ubnf --input input.txt --select
$ unlaxer forest --grammar stmt.ubnf --input input.txt --select --prefer Stmt=1
```

- Java の CLI と Rust の CLI は、同じ JSON を出す。
- `--select` を付けないときの出力は変わらない。生成する parser（PEG）も変わらない。
- 道具から使うとき: Java は `org.unlaxer.dsl.tooling.ForestSelection`、Rust は `unlaxer_generator::forest_select`。

## 注釈の意味

生成 parser での意味（[結合演算子の AST 投影](associative-projection.md)、検証の `E-PRECEDENCE-ORDER`）に合わせる。

- **`@precedence(level=N)` は、N が大きいほど強く結び付く。** 生成 parser の検証は、低い level の規則が高い level の
  規則を参照することを求める（`Expr` が 10 で `'-'`、`Term` が 20 で `'/'` なら、`/` が先に結び付く）。
- **`@leftAssoc` は、同じ level の演算子を左から結ぶ**（`1-2-3` は `(1-2)-3`）。`@rightAssoc` は右から結ぶ。
- level は規則ごとに付く。一つの規則に書いた演算子（`Expr ::= Expr '+' Expr | Expr '*' Expr`）は、すべて同じ level で、
  生成 parser の `Expr ::= NUM { ( '+' | '*' ) NUM }` と同じく左から（または右から）結ぶ。

次の文法は、生成 parser の検証と同じく、`--select` のとき `unsupported` で断る（終了コード 3）。forest 自体が断る
文法（`@predicate` など）は、そちらの理由を先に出す。規則は宣言順に調べる。

| 文法 | `subject` |
|---|---|
| 一つの規則に `@leftAssoc` と `@rightAssoc` | `@leftAssoc and @rightAssoc in R` |
| `@precedence` が二つ | `duplicate @precedence in R` |
| level が 2147483647 を超える | `@precedence in R` |
| 結合の注釈だけで `@precedence` がない | `@leftAssoc without @precedence in R`（`@rightAssoc` も同じ） |
| `@precedence` だけで結合の注釈がない | `@precedence without @leftAssoc or @rightAssoc in R` |
| 同じ level に `@leftAssoc` と `@rightAssoc` の規則がある | `mixed associativity at level N` |
| `--prefer` の規則がない、または選択肢の番号が範囲の外 | `--prefer R=N` |

同じ level で結合の注釈がない、という場合は作れない（上の表で断る）。結合を決めずに同じ level の演算子を並べると、
`1+2+3` の二つの木から一つを選ぶ根拠がない。黙って左を選ばず、文法の誤りとして断る。

## 読み方の level

node の読み方（`alternatives` の一つ）を、次の三つに分ける。範囲や繰り返しの node（`kind` が `rule` でないもの）は、
いつも「原子」である。

| 読み方 | 条件 | level |
|---|---|---|
| 単位 | 子が一つだけで、その子が規則の node | 子の読み方の level をそのまま使う |
| 演算子 | 規則に `@precedence(level=L)` があり、子が二つ以上で、最初か最後の子が規則の node | L |
| 原子 | ほか（`NUM`、`'(' Expr ')'`、`@precedence` のない規則の `A B` など） | なし |

演算子の読み方は、**被演算子**（最初と最後の子のうち、規則の node であるもの）に次を求める。間の子と、括弧・繰り返しの中の
規則は被演算子でない（`'(' Expr ')'` の中は、どの level でもよい）。条件を求めるのは、被演算子の演算子の読み方が親の演算子の側に
開いているときだけである。最初の被演算子なら、その読み方の最後の子が規則の node のとき、最後の被演算子なら、最初の子が規則の
node のときである。前置の `-3` を最後の被演算子に置く `2^-3` は、ほかにまとめ方がないので、level が低くても捨てない。

| 結合 | 最初の被演算子の level | 最後の被演算子の level |
|---|---|---|
| `@leftAssoc` | L 以上 | L より大きい |
| `@rightAssoc` | L より大きい | L 以上 |

「なし」はどの条件も満たす。単位の読み方は、親から受けた条件（と被演算子の位置）をそのまま子に渡す。条件を満たさない読み方は捨てる。
同じ node でも、親によって受ける条件が違うので、条件ごとに別に数える。

`1+2*3` を `Add ::= Expr '+' Expr`（10、左）、`Mul ::= Expr '*' Expr`（20、左）、`Expr ::= Add | Mul | NUM` で読むと、
`Mul` の最初の被演算子 `1+2`（`Add`、10）は 20 以上でないので捨て、`Add(1, Mul(2, 3))` が残る。

## 明示した絞り込み（`--prefer`）

`--prefer R=N` は、規則 R の node で、条件を満たす読み方の中に N 番目の選択肢（forest の `choice`、0 から数える）が
あれば、それだけを残す。なければ何もしない。規則ごとに一つ、何度でも書ける。

ぶら下がり else（`Stmt ::= 'if' '(' ID ')' Stmt 'else' Stmt | 'if' '(' ID ')' Stmt | ID ';'`）では、外側の `Stmt` の読み方が
選択肢 0（else が外側）と 1（else が内側）に分かれる。`--prefer Stmt=1` は、生成 parser と同じく内側に付ける。
注釈から決まらない曖昧さは、`--prefer` を書いた人だけが選べる。

一つの規則の中で同じ選択肢を違う形で読む曖昧さ（`Expr ::= Expr '+' Expr` の `1+2+3`、else を `[ 'else' Stmt ]` と書いたぶら下がり else）は、
`--prefer` では選べず、曖昧のまま報告する。

## 結果

`status` が `accepted` のとき、`selection` が最後に付く。`--select` のときの終了コードは、`selection` の `status` が
`selected` なら 0、ほかは 3。

| `selection.status` | 意味 | 一緒に出るもの |
|---|---|---|
| `selected` | 木が一つに決まった | `tree`、`value`（下の「型付きの値」） |
| `ambiguous` | 二つ以上残った | `derivations`（残った木の数。限りないときは `"infinite"`、1,000,000,000 で止める）、`ambiguities` |
| `excluded` | どの木も注釈の条件を満たさない | なし |
| `limit` | 選んだ木が大きすぎる | `limit`: `alternatives`（木の node の数が `--max-alternatives` を超えた） |

`tree` は入れ子の JSON で、node ごとに `node`（forest の番号）・`kind`・`rule`・`type`・`start`・`end`・
`alternative`（forest の `alternatives` の何番目か）・`choice`・`children` を持つ。子は
`{"capture":…,"tree":{…}}` か、forest と同じ文字列・字句の子である。

`ambiguities` は、根から一つに決まる所をたどり、初めて読み方が二つ以上残る node を、左から順に並べる。その下は
たどらない（どの読み方の下かで木が変わるので）。

| 項目 | 意味 |
|---|---|
| `node` | forest の node の番号。根が二つ以上残ったときは `null` |
| `rule`・`start`・`end` | その node の規則と範囲（コードポイント）。根のときは入口の規則、0、根の終わりの最大 |
| `candidates` | 残った読み方の数 |
| `alternatives` | 残った読み方。node の `alternatives` の番号（根のときは `roots` の番号） |

共通の入力と、手で書いた期待値は [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) の
`--select` の行にある。

## 型付きの値（`selection.value`）

木が一つに決まったとき、`selection` に `value` も付く（#1154）。`@mapping(T, params=[…])` の規則を、生成型
（Java の record `T`、Rust の struct `T`）と同じ型の名前と field の並びを持つ値にしたものである。

生成型の class を、forest の道具が直接作ることはしない。左再帰の文法は、生成 parser・AST・mapper の生成が
`E-LEFT-RECURSION` で断る（[左再帰](left-recursion.md)）。そのため、forest で調べたい文法の多くには、生成型の
class そのものがない。そこで、型の名前・field の名前と数・値の種類を生成型と同じにした値を、Java と Rust の両方で
同じ JSON に出す。道具から使うときは、Java は `ForestSelection.value`（record の `TypedValue`）、Rust は
`forest_select::value`（struct の `TypedValue` と enum の `Value`・`Field`）である。

### 値の作り方

木の node ごとに、次のように値を決める。

| node | 値 |
|---|---|
| `@mapping(T, params=[p1, …])` の規則 | 型 `T` の値。field は `params` の順で、それぞれ下の「捕捉」で集める |
| `@mapping` のない規則で、中に `@mapping` の規則の node があるもの | 左から最初の、その node の値（`@mapping` の node の中には入らない。`Expr ::= Add \| NUM`、`'(' Expr ')'`、`Program ::= Expr @value` は中身の値になる） |
| ほかの `@mapping` のない規則 | その範囲の文字列 |

`@mapping` のない規則の扱いは、生成 mapper の透過する別名（[純 mapped alias](pure-mapped-alias-migration.md)、
`MapperElementUtil.isTransparentMappedChoice`）に合わせた。中に `@mapping` の node があれば、その node を保ち、
なければ字句の規則と同じく文字列にする。

**捕捉**: `@mapping` の規則の読み方の子を、括弧・繰り返し・省略の node（`kind` が `rule` でない node）の中まで
左から順にたどる。ほかの規則の node の中には入らない。名前が `params` にある捕捉を、その field の値にする。

- 規則の node の捕捉は、その node の値。文字列・字句の捕捉と、括弧・繰り返しの node の捕捉は、その範囲の文字列
  （`( '+' | '-' ) @op` は `"+"`）。
- `params` にない捕捉は捨てる。生成型にその field がないからである。
- field が一つか並びかは、文法だけで決める。その名前の捕捉が `{ }`・`+`・`{n,m}`・`%` の中に一つでもあれば並び
  （Java の `List`、Rust の `Vec`）で、木の中に出た順に並べる。そうでなければ一つで、木に出なければ `null`
  （省略の中にある、または別の選択肢にある）。並びは、出なければ空になる。
- 一つの field に、木の中で二つ以上の捕捉が出たときは、最初のものを使う。

左再帰で書いた演算子 `Add ::= Expr @left ( '+' | '-' ) @op Expr @right` は、`Binary(left, op, right)` の三つとも
一つの field になる。生成 parser 向けに `Term @left { AddOp @op Term @right }` と書くと、`op` と `right` は並びになる。
これは、既存の生成型 `Binary left, List<String> op, List<Binary> right` と同じ形である。

### 文字列と位置

文字列は、その範囲で最初の字句の始まりから最後の字句の終わりまでの原文である（前の空白・注釈は含まず、間の空白は
含む）。値の `start`・`end` も同じ範囲（コードポイント）で、字句のない範囲では node の `end` を両方に使う。

| JSON | 意味 |
|---|---|
| `{"type":T,"rule":R,"start":…,"end":…,"fields":{p1:…,…}}` | `@mapping` の値。`rule` は実際に読んだ規則（同じ `T` を複数の規則が使うとき区別する） |
| `{"text":…,"start":…,"end":…}` | 文字列 |
| `[…]` | 並びの field |
| `null` | 木に出なかった一つの field |

値は入れ子だが、深い木でも再帰を使わずに書き出す。

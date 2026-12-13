# 候補の forest から一つの木を選ぶ（`unlaxer forest --select`）

[`unlaxer forest`](parse-forest.md) は、入力のすべての構文木を出す。`--select` を付けると、そこから
`@precedence`・`@leftAssoc`・`@rightAssoc` と、明示した絞り込み（`--prefer`・`--claim`）で候補を絞り、
一つに決まればその木と `@mapping` の型の形をした値を、決まらなければ曖昧な場所を出す（#1112、#1154）。**最初の候補を黙って選ぶことはしない。**

```console
$ unlaxer forest --grammar expr.ubnf --input input.txt --select
$ unlaxer forest --grammar stmt.ubnf --input input.txt --select --prefer Stmt=1
$ unlaxer forest --grammar calls.ubnf --input call.ts --select --claim GenericCall='<'
$ unlaxer forest --grammar cxx.ubnf --input stmt.cpp --select --names names.json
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
| `--claim` の規則がない、またはその規則の選択肢の一番外側に文字列 L がない | `--claim R=L` |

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

## 記号の読み手を決める（`--claim`、#1115）

`--claim R=L` は、文字列 L を規則 R に先に読ませる。forest の中に、位置 p の L を一番外側の子として読む R の node が
一つでもあれば、R でない規則（その規則の範囲や繰り返しの node を含む）の読み方のうち、位置 p の L を子として読むものを捨てる。
R の node が残るかどうかは問わない。

- L は、R のどれかの選択肢の一番外側に書いた文字列でなければならない（違えば `unsupported`、`subject` は `--claim R=L`）。
- 規則ごとに一つ、何度でも書ける。同じ規則を二度書く・`=` がない・規則か L が空、は使い方の誤り（終了コード 2）。
- `--select` と一緒にだけ使える。L に `=` を含めるときは、最初の `=` の後ろがすべて L になる（`--claim R==` の L は `=`）。

TypeScript は `f(a<b, c>(d))` を、`<b, c>` が型引数として読めて `(` が続くなら、型引数つきの呼び出しと読み、比較の読み方を捨てる。
これは「型引数を開く `<` を、呼び出しの規則に先に読ませる」ことで、`--claim GenericCall='<'` に当たる
（[TypeScript の構文による読み分け](language-semantics-typescript.md)）。`--prefer` は一つの node の選択肢しか選べないので、
引数の区切り方が違う読み方（`f(e, a<b, c>(d), g)` の二つ目の引数）は選べない。`--claim` は位置で決めるので、引数の数が違う読み方も捨てられる。

## 名前の表で選ぶ（`--names`、#1115）

`--names <file.json>` は、`@namePredicate` の規則の読み方を、渡した**宣言された名前の表**で絞る（`--select` と一緒にだけ
使える）。言語ごとの段で、名前で読み方が変わる場所を読み分けるために使う。対象の構文と規則は、段ごとに固定した。

- C++ の `a * b;`（宣言か式か）と `f(a<b, c>(d))`（template か比較か）: [C++ の名前による読み分け](language-semantics-cxx.md)
- Java の `a.b(c)` と `x = a.b` の `a`（変数か型か、JLS §6.5.2）: [Java の名前による読み分け](language-semantics-java.md)
- TypeScript は名前で読み方を変えないので、`--names` を使わない。型引数と比較は `--claim` で決める: [TypeScript の構文による読み分け](language-semantics-typescript.md)
- Rust も名前で読み方を変えないので、`--names` も `--claim` も使わない。turbofish・続けて書けない比較・条件の中の struct の式を文法に書けば、読み方は一つに決まる: [Rust の構文による読み分け](language-semantics-rust.md)

```json
{"snapshots": [{"id": "cxx23", "version": "n4950", "types": ["a"], "values": ["b", "c", "d", "f"]}]}
```

- 表の形: object の `snapshots` だけを持ち、snapshot は `id`・`version`・`types`・`values`（文字列の配列）だけを持つ。
  id・version・名前の綴りと数の上限（snapshot 64 個、名前の合計 4096、名前 256 code point）は、runtime の
  [名前 snapshot](versioned-name-snapshots.md)（Java `NameSnapshot`、Rust `names::Snapshot`）の検査をそのまま使う。
  同じ snapshot に同じ名前を二度書くこと（`types` と `values` にまたがる場合も）は誤り。
- 文法のすべての `@namePredicate` について、同じ `id` で同じ `version` の snapshot が要る（規則の宣言順に調べる）。
- `--select` がない・`--names` が二つ・値がない、はほかの option と同じく使い方の表示（終了コード 2）になる。
- 表が使えないときは、終了コード 2 と標準エラーの 1 行 `invalid --names: <理由>` になる（標準出力には何も出さない）。
  理由は Java と Rust で同じ文字列で、次の順に調べる。

  | 理由 | いつ |
  |---|---|
  | `cannot read name table` | ファイルを読めない（UTF-8 でない場合も） |
  | `malformed name table` | 厳密な JSON でない（BOM・コメント・引用符のない鍵も不可）、上の形でない、文字列が対になっていない surrogate を含む |
  | `duplicate snapshot name` | 一つの snapshot に同じ名前が二度ある |
  | `invalid name snapshot id`・`invalid name snapshot version`・`invalid snapshot name`・`name snapshot exceeds 4096 names` | runtime の snapshot の検査（snapshot ごとに、配列の順） |
  | `name snapshot count exceeds 64`・`duplicate name snapshot id`・`name snapshots exceed 4096 names` | runtime の snapshot の並びの検査 |
  | `missing name snapshot <id>@<version> for <規則>` | 文法の `@namePredicate` に合う snapshot がない（規則の宣言順で最初のもの） |

- `--names` を付けたときだけ、forest は `@namePredicate` を受理を変えない annotation として扱って候補を作る（付けないときは
  従来どおり `unsupported`）。`selection` が、候補のうち名前の表と合うものを選ぶ。

`@namePredicate(snapshot=S, version=V, name=N, kind=K)` を持つ規則の node の読み方ごとに、capture `N` の字句の綴りを
snapshot S で引く。

| `kind` | 表で TYPE | 表で VALUE | 表にない |
|---|---|---|---|
| `type` | 残す | 捨てる | 残して「未知」とする |
| `value` | 捨てる | 残す | 残して「未知」とする |
| `resolved` | 残す | 残す | 残して「未知」とする |

捨てた読み方は、`@precedence` の条件を満たさない読み方と同じく扱う（その読み方だけでできる木はなくなる）。
**未知の名前を読む木は選ばない。** 残った木が一つでも、その木が未知の名前を読むなら `selection.status` は `ambiguous`
（`derivations` は 1、`ambiguities` は空）になる。名前が表にないことを、黙って一方の種類と決めない。

capture `N` は、規則の各選択肢の一番外側に一つだけあり、字句（`token`）の参照か文字列でなければならない（括弧・繰り返し・
省略の中や、規則の参照は不可）。そうでない文法は `unsupported`（`subject` は `@namePredicate capture in R`）で断る。
一つの規則に `@namePredicate` が二つあれば `duplicate @namePredicate in R`、`kind` が `type`・`value`・`resolved` のどれでも
なければ `@namePredicate kind in R` で断る。

`--names` を付けたとき、`selection` には `names` も付く（`value` より前、`excluded` では空の配列）。残った木（`ambiguous` なら
残ったすべての木）で照らした名前を、`start`・`end`・`rule`・`snapshot`・`name`・`required` の順（文字列は code point の順）に並べ、同じものは
一つにまとめる。

| 項目 | 意味 |
|---|---|
| `rule`・`snapshot`・`name` | 照らした規則、snapshot、名前の綴り |
| `start`・`end` | 名前の位置（コードポイント） |
| `required` | 規則の `kind`（`type`・`value`・`resolved`） |
| `found` | 表での種類（`type`・`value`）、表にないとき `unknown` |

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

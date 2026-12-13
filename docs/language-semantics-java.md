# Java の名前による読み分け（#1115 の Java の段）

Java の文法には、名前が変数か型かで読み方が変わる場所がある。JLS はこれを「文脈であいまいな名前」
（AmbiguousName）と呼び、構文だけでは決めずに、その場所で見える宣言から読み直す（§6.5.2）。この段では、
そのうち二つを、**宣言された名前の表**から一つの読み方に決める。名前が表にないときは、黙って選ばずに曖昧だと
報告する。道具は C++ の段と同じ
[`unlaxer forest --select --names`](forest-selection.md#名前の表で選ぶ--names1115) である（Java の CLI と Rust の CLI が
同じ JSON を出す）。

```console
$ unlaxer forest --grammar java.ubnf --input Stmt.java --select --names names.json
```

```json
{"snapshots": [{"id": "java21", "version": "jls-se21", "types": ["a"], "values": ["c", "x"]}]}
```

## 対象の版

Java SE 21。参照は [The Java Language Specification, Java SE 21 Edition](https://docs.oracle.com/javase/specs/jls/se21/html/index.html)
（以下 JLS）。[言語 profile](language-profiles.md) の `lang/java@0.1.0`（Java 21）と、
[外部の解析器](external-language-providers.md) の `javac` 21.0.9 と同じ版である。名前の表の id は `java21`、
version は `jls-se21` と書く。照合するのは、文法の `@namePredicate` の `version` と一致するかどうかだけである。

## 対象の構文

文法は、共通 corpus の [`spec-corpus/parse-forest/select-java-names.ubnf`](../spec-corpus/parse-forest/select-java-names.ubnf)
に固定する。Java の全文法を移植したものではない。次の読み分けに要る最小の形である。

| 入力の形 | 読み方 | JLS の箇所 | 名前の条件（`@namePredicate`） |
|---|---|---|---|
| `a.b(c);` | `a` の値の instance method `b` を呼ぶ（`InstanceCall`） | §6.5.1（`(` の前の最も右の `.` の左は AmbiguousName）、§6.5.2、§15.12.1 | `a` が VALUE |
| `a.b(c);` | 型 `a` の static method `b` を呼ぶ（`StaticCall`） | 同上 | `a` が TYPE |
| `x = a.b;` | 変数 `a` の field `b`（`FieldAccess`） | §6.5.1（修飾された ExpressionName の `.` の左は AmbiguousName）、§6.5.2、§6.5.6.2 | `a` が VALUE |
| `x = a.b;` | 型 `a` の static field `b`（`StaticField`） | 同上 | `a` が TYPE |

ほかに、次の場所の単純名も VALUE を求める（§6.5.6.1）。

- 代入の左辺 `x`
- 引数や右辺に単独で書いた名前

method の名前 `b` と field の名前 `b` は、表で照らさない。修飾した側の型の member であり、それを決めるのはコンパイラだからである。

文の形は二つで、どちらも `;` で終わる。

- method の呼び出し文
- 単純名への代入 `x = …;`

引数と右辺には、上の 4 つの形と単純名を書ける。識別子は ASCII の英字の並びに限る。空白とコメントは Java と同じ（`@whitespace: javaStyle`）。

## 名前の規則

- **名前の表**は、呼び出し側が渡す JSON である。形は [名前の表で選ぶ](forest-selection.md#名前の表で選ぶ--names1115) にある。
  - 表は、入力の中の宣言から作らない。
  - 名前の有効範囲（§6.3）、import、継承した member、隠蔽（§6.4.1）を解いた結果、その場所で見える名前の分類を表に書く。
- **TYPE と VALUE の中身**
  - TYPE は、その場所で見える class・interface・enum・record の名前である。import した型、member の型、局所 class を含む。
  - VALUE は、局所変数・引数・field の名前である。§6.5.2 が ExpressionName に読み直す宣言の種類にあたる。
- **変数と型が同じ名前のとき**は、JLS では変数が型を覆い隠す（obscuring、§6.4.2）。
  - 表では VALUE だけに書く。
  - 同じ名前を `types` と `values` の両方に書くと、表の誤り（`invalid --names: duplicate snapshot name`）になる。
- 名前は、その読み方の規則の `@namePredicate` の `kind` と照らす。
  - **表で違う種類なら、その読み方を捨てる。**
  - **表にないなら、捨てずに「未知」とする。** 未知の名前を読む木は、一つしか残らなくても選ばない（`selection.status` は `ambiguous`）。
- JLS では、変数でも型でもない単純名は package の名前に読み直す（§6.5.2）。そのうえで、`a.b(c)` や `x = a.b` の `a` が package なら、コンパイルの誤りになる。
  - この段は、表にない名前を package とも誤りとも決めない。表が足りないだけのこともあるからである。
  - 未知として報告し、どの読み方も選ばない。
- 結果の `selection.names` に、残った読み方で照らした名前を並べる。並べるのは、規則・snapshot・名前・位置・求めた種類・表の種類である。

| 表 | `a.b(c);` | `x = a.b;` |
|---|---|---|
| `a` が TYPE、`c`・`x` が VALUE | `StaticCall` | `StaticField` |
| `a`・`c`・`x` が VALUE | `InstanceCall` | `FieldAccess` |
| `a` が表にない | 曖昧（2 候補、`a` が未知） | 曖昧（2 候補、`a` が未知） |

文ごとに読み分ける。たとえば `a.b(); x = c.d;` で `a` が TYPE、`c` が VALUE なら、`StaticCall` と `FieldAccess` になる。
単純名が TYPE のとき（`x = a;` で `a` が TYPE）は、どの読み方も残らず `excluded` になる。JLS でも、型の名前は単独では
式にならない（§6.5.6.1）。

## 対象外と、その報告

| 対象外 | 報告 |
|---|---|
| 3 つ以上つないだ名前（`a.b.c`、`java.util.List.of(x)`）、package の名前、`this`・`super`、リテラル、演算子、`new`、cast、配列、generics の型引数（`a.<T>b()`）、method 参照（`a::b`）、lambda | 対象の文法にないので、読めなければ `rejected`。文法を広げるときは別の段にする |
| Unicode・`_`・`$`・数字を含む識別子 | 同上（`rejected`）。予約語は区別しないので、表に予約語を書かないこと |
| member があるか（`a` に `b` があるか）、overload の解決（§15.12.2）、式の型、可視性、static でない member を型から呼ぶ誤り | 名前の表に入れた分類だけを使う。これらを決めることはこの段の外 |
| 表に snapshot がない、version が違う、表の形が違う、同じ名前が TYPE と VALUE の両方にある | 使い方の誤り（終了コード 2 と `invalid --names: …` の 1 行） |
| `@namePredicate` の capture が字句・文字列でない、一つの選択肢に一つでない、`kind` が違う | `unsupported`（`@namePredicate capture in R` など） |
| `--names` を付けずに `@namePredicate` の文法を調べる | 従来どおり `unsupported`（`@namePredicate in Variable`）。候補を間違えて出さない |

### 第三者のコンパイラに任せる範囲

次のことは Java のコンパイラの仕事である。

- 名前の表を作ること（有効範囲・import・継承・隠蔽・覆い隠しを解くこと）
- member の探索
- overload の解決
- 型の検査

この repository では、[外部の解析器](external-language-providers.md) の `javac` 21.0.9 の profile が `VALIDATE` と `DEFINITION` を返す。表は、コンパイラなどで作ったものを呼び出し側が渡す。ここで決めるのは、渡された表から読み方を一つに絞ることだけである。その表が正しいかは確かめない。

## 検証

共通 corpus [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) の `select-java-names` の
14 行が、入力・名前の表・手で書いた期待値を持つ。期待値は次のとおりである。

- 選んだ木
- `@mapping` の型の値
- 曖昧な場所と候補の数
- 照らした名前と種類
- 対象外の報告（`rejected`・`unsupported`・表の誤り）

照合するテストは二つある。

- Java は `ParseForestConformanceTest`。`-DrustConformance=true` で、Java の CLI と native の CLI の出力を byte で比べる。
- Rust は `rust/unlaxer-generator/tests/forest_select.rs` で、同じ行を照合する。

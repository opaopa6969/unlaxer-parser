# TypeScript の構文による読み分け（#1115 の TypeScript の段）

TypeScript の `a < b > (c)` と `f(a<b, c>(d))` は、文脈自由文法としては二通りに読める。

- `<` を、型引数つきの呼び出しの型引数の始まりと読む。
- `<` を、比較の演算子と読む。

C++ や Java と違い、TypeScript は**宣言された名前を見ずに、構文の規則だけで一つに決める**。この段では、その規則を
[`unlaxer forest --select --claim`](forest-selection.md#記号の読み手を決める--claim1115) で再現する。Java の CLI と Rust の CLI は、同じ JSON を出す。

```console
$ unlaxer forest --grammar calls.ubnf --input call.ts --select --claim GenericCall='<'
```

## 名前の表を使わない理由

TypeScript の parser は、型の情報を持たずに構文木を作る。たとえば `let a = 1, b = 2, c = 3; a<b>(c);` は、
`a`・`b`・`c` がどれも値でも、型引数つきの呼び出しと読む。そのうえで、型の検査が「`b` は値なのに型として使われている」という誤りを出す（TS2749）。

名前の表で比較の読み方を選ぶと、tsc と違う構文木を出してしまう。そこで、この段では `--names` を使わない。名前と型の検査は、すべて tsc に任せる（[第三者のコンパイラに任せる範囲](#第三者のコンパイラに任せる範囲)）。

## 対象の版

TypeScript 5.9.3。[言語 profile](language-profiles.md) の `lang/typescript@0.1.0` と、
[外部の解析器](external-language-providers.md) の `typescript` 5.9.3 と同じ版である。

TypeScript には、保守されている言語仕様がない。そこで、次の二つを根拠にする。

- 規則の言葉は、TypeScript Language Specification 1.8（2016 年、archive 済み）の §4.15.3「Grammar Ambiguities」から取る。
- 細部は、5.9.3 の compiler（`src/compiler/parser.ts` の `parseTypeArgumentsInExpression`・`canFollowTypeArgumentsInExpression`）の振る舞いに合わせる。

## 対象の構文

文法は、共通 corpus の [`spec-corpus/parse-forest/select-typescript-calls.ubnf`](../spec-corpus/parse-forest/select-typescript-calls.ubnf)
に固定する。TypeScript の全文法を移植したものではない。読み分けに要る最小の形である。

| 形 | 規則 | 例 |
|---|---|---|
| 識別子 | `Variable` | `a` |
| 括弧 | `Parenthesized` | `(a)` |
| 呼び出し | `Call` | `f(a, b)`、`f(x)(y)` |
| 型引数つきの呼び出し | `GenericCall` | `a<b>(c)`、`f(x)<T>(y)` |
| 型の表明（`.ts` の形） | `TypeAssertion` | `<T>a` |
| `as` による表明 | `AsExpression` | `a as T` |
| 比較（`<`・`>`、左から結ぶ） | `Compare` | `a < b > c` は `(a < b) > c` |
| 型（型引数・表明に書く） | `TypeReference`・`ParenthesizedType` | `b`、`(b)` |

- 文は、式に `;` を付けたものの並びである。
- 識別子は、ASCII の英字の並びに限る。
- 空白は、空白文字（U+0020）だけにする。改行・tab・コメントは対象外である。改行を入れると読み方が変わるため（[対象外と、その報告](#対象外とその報告)）。

## 読み分けの規則

**規則**: 呼び出しの後ろで、`<` から始まる字句の並びが型引数として読めて、その後ろに `(` が続くなら、その `<` は型引数の始まりである。その `<` を比較と読むほかの読み方は、すべて捨てる。

この規則は TS 1.8 §4.15.3 の言葉による。5.9.3 の `canFollowTypeArgumentsInExpression` も、`(` が続くときは型引数と読む。

型引数の候補は、この段の文法では `GenericCall` の node で表す。そこで規則は、`--claim GenericCall='<'` と同じになる。

- 型引数を開く `<` を、`GenericCall` に先に読ませる。
- `Compare` などのほかの規則が、同じ位置の `<` を読む読み方を捨てる。

規則は位置で決まるので、次のどちらの読み方も捨てられる。

- 同じ範囲を別の形で読むもの（`a < b > (c)` の比較の並び）
- 引数の数が違うもの（`f(a<b, c>(d))` の二つの引数）

| 入力 | `--claim GenericCall='<'` での読み方（tsc 5.9.3 と同じ） | `--claim` なし |
|---|---|---|
| `a < b > (c);` | `GenericCall(a, <b>, (c))` | 曖昧（2 候補） |
| `f(a < b, c > (d));` | `Call(f, [GenericCall(a, <b, c>, (d))])` | 曖昧（2 候補） |
| `f(e, a<b, c>(d), g);` | `Call(f, [e, GenericCall(…), g])` | 曖昧（2 候補） |
| `f(a < b, c > d);` | `Call(f, [Compare(a < b), Compare(c > d)])`（`>` の後ろが `(` でない） | 同じ |
| `<T>a<b>(c);` | `TypeAssertion(<T>, GenericCall(a, <b>, (c)))` | 曖昧（2 候補） |
| `f(x)<T>(y);` | `GenericCall(Call(f, [x]), <T>, (y))` | 曖昧（2 候補） |
| `a<(b)>(c);` | `GenericCall(a, <(b)>, (c))`（括弧の型） | 曖昧（2 候補） |
| `a < b > c;` | `Compare(Compare(a < b) > c)` | 同じ |
| `a as T;` | `AsExpression(a, T)` | 同じ |

`<T>a` と `a as T` は、この段の文法では曖昧にならない。`.ts` では `<T>a` は必ず型の表明として読まれ、`as` は表明の語として読まれる。

ほかの読み方と取り合いになる型（識別子と括弧の型）は、すべて文法に入れた。たとえば `a<(b)>(c)` で `(b)` を型と読めないと、TypeScript と違って比較を選んでしまうからである。

## 対象外と、その報告

| 対象外 | 報告 |
|---|---|
| instantiation expression（TypeScript 4.7 から。`a<b>;`、`f(a<b>)`、`a<b> == c`） | 文法にないので `rejected` |
| 改行・tab・コメント | `rejected`。`a<b>` のあとで改行すると、5.9.3 は改行を理由に型引数と読み、次の行を別の文にする（`a<b>\nc;` は `a<b>` と `c` の二つの文）。比較を選ばないよう、空白を空白文字に限った |
| `.tsx`（`<T>a` が JSX の要素になる） | 対象外。TSX の字句は [#1113](https://github.com/opaopa6969/unlaxer-parser/issues/1113) の段。この段の文法は `.ts` の形だけを持つ |
| 型引数つきの arrow 関数（`<T>(x) => x`）、配列・union・generic などの型、member の参照（`a.b`）、`new`、演算子 `<`・`>` 以外 | 文法にないので `rejected`。文法を広げるときは、型引数と取り合いになる形をすべて加え、tsc の読み方と照らすこと |
| 名前が型か値か、型引数の数が合うか、呼び出せるか | 構文を変えないので、この段では調べない。tsc の型の検査に任せる |
| `--claim` の規則がない、その規則の一番外側に `<` がない | `unsupported`（`--claim R=L`） |
| `--claim` を付けない | 規則を使わないので、取り合う入力は曖昧と報告する（候補を間違えて選ばない） |

### 第三者のコンパイラに任せる範囲

型の検査は、tsc の仕事である。名前が型の空間にあるか値の空間にあるか（TS2749 など）、型引数の数と制約、overload の解決、型の推論がこれにあたる。

この repository では、[外部の解析器](external-language-providers.md) の `typescript` 5.9.3 の profile が `VALIDATE` を返す。この段が決めるのは、tsc と同じ構文木を一つ選ぶことだけである。

## 検証

共通 corpus [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) の `select-typescript-calls` の 14 行が、入力と手で書いた期待値を持つ。期待値は次のとおりである。

- 選んだ木
- `@mapping` の型の値
- `--claim` なしの曖昧な場所と候補の数
- 対象外の報告（`rejected`・`unsupported`）

照合するテストは二つある。

- Java は `ParseForestConformanceTest`。`-DrustConformance=true` で、Java の CLI と native の CLI の出力を byte で比べる。
- Rust は `rust/unlaxer-generator/tests/forest_select.rs` で、同じ行を照合する。

期待値は、作るときに tsc 5.9.3 の parser（`ts.createSourceFile`）の構文木とも照らし、すべて一致した。CI では tsc を動かさない。

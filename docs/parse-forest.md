# すべての構文木を調べる（`unlaxer forest`）

`unlaxer forest` は、UBNF の文法を文脈自由文法として読み、入力のすべての構文木を JSON で出す。文法が曖昧かどうかを確かめたいとき、左再帰のまま書いた文法を試したいときに使う。

```console
$ unlaxer forest --grammar expr.ubnf --input input.txt
```

- Java の CLI と Rust の CLI は、同じ JSON を出す。
- **生成する parser は変わらない。** 生成 parser は、これまでどおり先に書いた選択肢を選び（PEG）、左再帰を受け付けない（[左再帰](left-recursion.md)）。
- 文法の検証（`check`）は通さない。左再帰があっても調べられる。

## 生成 parser との読み方の違い

| 文法 | 生成 parser | `unlaxer forest` |
|---|---|---|
| `A \| B` | 先に成功した方だけ | 両方 |
| `{ A }`・`A+`・`[ A ]` | できるだけ長く取り、戻らない | 取れる長さをすべて試す |
| 左再帰 | 生成できない | 使える |
| 字句（`token`） | 一つの長さに決まる | 同じ |
| 空白とコメント（`@whitespace`） | 字句の前で読み飛ばす | 同じ |
| `@leftAssoc`・`@rightAssoc`・`@precedence` | 木の形を決める | 効かない（候補は減らない）。`--select` で候補を絞る（[一つの木を選ぶ](forest-selection.md)） |
| `@mapping` | AST の型を作る | 型の名前を `type` に出す。`--select` で一つに決まれば、型の形をした値を出す（[型付きの値](forest-selection.md#型付きの値selectionvalue)） |

`@recovery`・`@declares`・`@eval` など、受理する入力を変えない annotation は無視する。

空の繰り返しは、新しい木として数えない。`{ [ 'a' ] }` に空の入力を与えた木は 1 つである。`A{2,}` のように下限があるときは、2 回までは空でもよく、3 回目からは何かを読む。

## 結果

終了コードは、受理が 0、`status` がほかの値のとき 3、使い方の誤りが 2、ファイルを読めないとき 4。

| `status` | 意味 | 一緒に出るもの |
|---|---|---|
| `accepted` | 入力の全体を読めた | 下の表 |
| `rejected` | 読めない | `furthest`: 一致した字句のうち、一番先の終わり |
| `unsupported` | この文法は調べられない | `subject`: 原因の構文と規則 |
| `invalid-grammar` | UBNF として読めない | 理由は標準エラーに出る |
| `limit` | 上限を超えた | `limit`: 超えた上限（`steps`・`nodes`・`alternatives`） |

`accepted` のとき:

| 項目 | 意味 |
|---|---|
| `ambiguous` | 木が 2 つ以上ある |
| `derivations` | 木の数。`A ::= A \| 'a'` のように限りなく作れるときは `"infinite"`、1,000,000,000 以上は 1,000,000,000 |
| `roots` | 全体を表す node の番号。ふつうは 1 つ。末尾の空白を字句としても読める文法では 2 つ以上になる |
| `nodes` | 同じ規則で同じ範囲の部分木は、1 つの node にまとめる |

node の項目:

| 項目 | 意味 |
|---|---|
| `kind` | `rule`（規則）、`group`・`optional`・`repeat`・`separated`（規則の中の括弧や繰り返し） |
| `rule` | 規則の名前。括弧や繰り返しでは、それを書いた規則の名前 |
| `type` | `@mapping` の型の名前。なければ `null` |
| `start`・`end` | 範囲（コードポイント）。`start` はその規則を試した位置なので、前の空白を含む |
| `alternatives` | この範囲の読み方。2 つ以上なら、ここが曖昧である |

読み方ごとに、`choice`（何番目の選択肢か）と `children`（子）が出る。子は、ほかの node の番号（`node`）か、文字列（`literal`）か、字句（`token`）で、文字列と字句には空白を除いた範囲が付く。`@` の名前は `capture` に出る。

`1+2*3` を `Expr ::= Expr '+' Expr | Expr '*' Expr | NUM` で調べると、`derivations` は 2 になり、全体を表す `Expr` の node が 2 つの読み方を持つ。

## 調べられない文法

読んだ内容で受理が変わる構文は、文脈自由文法で表せない。候補を間違って出すより、`unsupported` で断る。

- `@predicate`・`@namePredicate`（`--select --names` で名前の表を渡したときは調べられる。[名前の表で選ぶ](forest-selection.md#名前の表で選ぶ--names1115)）・`@backref`・`@typeof`・`@lexicalContext`・`@interleave`・`@longestChoice`・`@uniqueLongestChoice`
- `CAPTURE`・`SAME_AS`・`CAPTURE_SCOPE`・`COMMIT`・`LABEL`・`CATCH`・`ERROR`
- Java のクラスで書いた字句と、`UNTIL`・`LOOKAHEAD`・`CI` などの字句。使えるのは `::=` の字句、`CHAR_RANGE`・`ANY`・`NEGATION`・`EOF`・`EMPTY`
- 空の文字列、64 回を超える回数の指定、`@comment`・`@tokenStream` などの設定、複数の文法を持つファイル

## 上限

曖昧な文法は、木の数も調べる手間も大きくなる。次の上限を超えたら、途中までの結果を出さずに `limit` で終わる。

| option | 既定 | 数えるもの |
|---|---|---|
| `--max-steps` | 1,000,000 | 調べた（規則、位置、進み具合）の組 |
| `--max-nodes` | 10,000 | node |
| `--max-alternatives` | 20,000 | すべての node の読み方の合計 |

`--entry <規則>` を付けると、`@root` でない規則から調べる。

`--select`（と `--prefer <規則>=<番号>`）を付けると、注釈で候補を絞り、一つの木（と `@mapping` の型の値）か曖昧な場所を `selection` に出す（[一つの木を選ぶ](forest-selection.md)）。

## 道具から使う

- Java: `org.unlaxer.dsl.tooling.ParseForest.parse`
- Rust: `unlaxer_generator::forest::parse`

共通の入力と、手で書いた木は [`spec-corpus/parse-forest/cases.json`](../spec-corpus/parse-forest/cases.json) にある。

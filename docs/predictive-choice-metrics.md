# 予測分岐の効き目を数える（`@predictiveChoice`、#204）

`@predictiveChoice` は、次の入力から見て成功しえない候補を省いてから順に試す注釈である。省いた後に全部失敗すると、
全候補を試し直す。付けて得をするかは文法と入力で決まるので、生成された予測子を読む代わりに、実際の解析で数える。

既定では無効で、無効のときの費用は、選択 1 回につき null / `None` の確認だけである（確保も同期もない）。

```java
try (var context = ParseContext.withOptions(StringSource.createRootSource(source), options)) {
    context.enablePredictiveChoiceMetrics();               // 解析の前に。もう一度呼ぶと 0 に戻る
    MyParsers.getRootParser().parse(context);
    context.snapshotPredictiveChoiceMetrics().forEach(System.out::println);
}
```

```rust
let mut context = ParseContext::with_options(source, options);
context.enable_predictive_choice_metrics();
let _ = generated::parser::parse_context(&mut context);
for metrics in context.snapshot_predictive_choice_metrics() {
    println!("{metrics:?}");
}
```

## 指標

規則名ごとに 1 件、規則名の順に返る。

| Java | Rust | 意味 |
|---|---|---|
| `rule` | `rule` | 規則名。手書きの選択は、Java はクラス名、Rust はそれを含む規則の名前 |
| `evaluations` | `evaluations` | 選択を評価した回数 |
| `alternatives` | `alternatives` | その時の候補の数の合計 |
| `selected` | `selected` | 予測が許した候補の数の合計 |
| `pruned` | `pruned` | 1 回目の試行で省いた候補の数。予測がどれも許さないときは全候補を試すので、0 |
| `fastPathSuccesses` | `fast_path_successes` | 候補を省き、そのまま成功した回数 |
| `fullRetries` | `full_retries` | 候補を省いて失敗し、全候補を試し直した回数 |

- **結果でなく、した仕事を数える。** 後で取り消された枝も数に残る。memo から再生した分は評価していないので数えない。
  文法の性質を見るときは memo を切り、実際の負荷を見るときは使う設定のまま数える。
- 有効にすると、遅延診断（`DETAILED_ON_FAILURE`）の FIRST 集合による候補の除外を止める。除外すると、評価されたはずの
  候補が見えなくなるためである。受理・構文木・捕捉・scope・診断・位置は変わらない。
- 診断を取り直す入口は新しい文脈で 2 回解析する。計測は、渡した文脈の分だけである。

### Java と Rust の差

予測子の厳しさが違うので、次の入力では `selected` と、そこから決まる数が違う。受理は同じである。

- 空白と `/`: Java は全候補を残す。Rust は空白と comment を先読みしてから判定する。
- `NumberParser`: Java は `+`・`-`・`.` だけでも候補に残す。Rust は後に数字が続くことまで見る。

Rust の Classic（token の種類を指定する入口）は候補を省かずに評価し、省いた場合にどうなったかを数える。
全候補の試し直しが起きる入力では、その中にある選択の評価が 2 回でなく 1 回になる。

共通の期待値は [`conformance/predictive-choice-metrics/`](../conformance/predictive-choice-metrics/README.md)。

## 読み方の例: TinyExpression 3.0.0

TinyExpression の文法は、この注釈を使っていない。写しの中で、付けられる 25 規則の全部に付けて数えた
（Rust、`SafeFailures`、`Detailed`、`benchmarks/tiny-classic/corpus/` の式）。

| 式 | 評価 | 候補 | 選択 | 省略 | 一度で成功 | 試し直し |
|---|---:|---:|---:|---:|---:|---:|
| complex | 487 | 4,267 | 1,296 | 60% | 50% | 7% |
| comparison-heavy | 341 | 2,390 | 535 | 66% | 33% | 14% |
| large-match | 2,072 | 16,999 | 5,475 | 53% | 56% | 3% |
| fraud-1 | 859 | 9,073 | 2,647 | 63% | 50% | 8% |

complex の内訳（抜粋）:

| 規則 | 評価 | 候補/回 | 選択/回 | 省略 | 一度で成功 | 試し直し |
|---|---:|---:|---:|---:|---:|---:|
| `NumberFactor` | 66 | 13 | 1.8 | 86% | 92% | 8% |
| `SliceBaseReceiver` | 98 | 12 | 3.3 | 73% | 90% | 10% |
| `StringTerm` | 30 | 16 | 4.0 | 75% | 67% | 33% |
| `BooleanComparable` | 23 | 19 | 3.0 | 84% | 57% | 43% |
| `MathFunction` | 15 | 14 | 0.7 | 62% | 67% | 0% |
| `BooleanFactor` | 21 | 4 | 4.0 | 0% | 0% | 0% |
| `SliceBaseExpression` | 21 | 8 | 8.0 | 0% | 0% | 0% |
| `MulOp` | 26 | 2 | 0.0 | 2% | 4% | 0% |
| `EqualityOp` | 10 | 2 | 0.0 | 0% | 0% | 0% |

- **効く**: `NumberFactor`・`SliceBaseReceiver`。候補が多く、ほとんどを省いて 9 割が一度で成功する。
- **効かない**: `BooleanFactor`・`SliceBaseExpression`。どの候補も先頭が決まらない（再帰・空になりうる要素）ので、1 つも省けない。
- **意味がない**: `MulOp`・`EqualityOp`。演算子がない場所で評価されることがほとんどで、その時は全候補を試す。候補も小さい。
- **確かめてから**: `BooleanComparable`・`StringTerm`。よく省けるが、3〜4 割は失敗して試し直す。memo がなければ、試し直しは
  中の規則も評価し直すので、入れ子で高くつくことがある。

解析にかかる命令数では、`Detailed` は 11〜46% 減り、既定の `DetailedOnFailure` は変わらない（+0.1%）。後者では、FIRST 集合による
除外が注釈の有無によらず働き、予測子を使わないためである。
[計測の記録](../benchmarks/results/2026-12-20-predictive-choice-metrics.md)。

**判断の順序**: まず既定の診断の設定で困っているかを見る。`Detailed` で解析する場面（エディタの入力の途中など）が遅いときに、
写しの文法で数え、省略が大きく試し直しの少ない規則にだけ付ける。

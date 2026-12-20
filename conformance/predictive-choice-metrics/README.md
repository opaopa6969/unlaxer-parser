# 予測分岐の計測（#204）

`grammar.ubnf` の 2 つの `@predictiveChoice` を、`cases.tsv` の入力で数えた期待値。Java と Rust の生成パーサーが
同じ表を読む（`PredictiveChoiceMetricsConformanceTest`、Rust は `-DrustConformance=true`）。

- `Root` は `Items '!' | Items ';'` なので、`;` で終わる入力は `Items` を 2 回評価する。取り消された 1 回目も数に残る。
- `if(x);` は、`Item` が `if(` だけを選び、中の `x` で失敗して全候補を試し直す。中の `Item` はそのたびに評価される。
- `callx;`・`?;` は、どの候補も予測に合わない。このときは省略せず全候補を試すので、再試行も起きない。

指標の意味と使い方は [docs/predictive-choice-metrics.md](../../docs/predictive-choice-metrics.md)。

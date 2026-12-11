# 核の combinator・Not・Empty/EOF・graph utility（#853）

Java `CoreCombinatorParityTest`（`-DupdateCoreCombinators=true` で再生成）が実測し、Rust
`rust/unlaxer-runtime/tests/core_combinators.rs` が `Expr` で同じ値を照合する。

`cases.tsv` は 38 形 × 12 入力（空・EOF・不完全入力・CR/LF・非BMP・引用・数字を含む）。
列は token kind 4 種（consumed・matchOnly・virtualConsumed・virtualMatchOnly）を、反転なしと
反転ありで並べたもので、成功なら `consumed:matched`（コードポイント位置）、失敗なら `x`。

| Java | Rust |
|---|---|
| `Not(child)` / `Not(name, child)` | `child.java_not()`（`Expr::JavaNot`）。子は match-only で、受け継いだ反転のまま呼ばれる |
| `EmptyParser` / `EndOfSourceParser` | `Expr::JavaEmpty` / `Expr::Eof` |
| `Chain` / `Ordered` / `LazyChain` / `Flatten(Chain)` | `Expr::sequence` |
| `Choice` / `LazyChoice` | `Expr::choice` |
| `LongestChoice` / `LazyLongestChoice` | `Expr::longest_choice` |
| `UniqueLongestChoice` / `LazyUniqueLongestChoice` | `Expr::unique_longest_choice` |
| `PredictiveChoice` / `LazyPredictiveChoice` と `ChoicePredictor` の各 factory | `Expr::predictive_choice` と `Predictor` |
| `Zero` / `LazyZero` | `zero_match()` |
| `Reverse(List)` / `Reverse(Name, Parsers)` | 明示的に逆順にした `Expr::sequence`（varargs の constructor は Java でも逆順にしない） |
| `ParserWrapper(p, consumed, true)` | `p.invert_match().stop_invert().stop_consume()` |
| `ParserWrapper(p, virtual kind, invert)` | custom parser から `context.parse_with_token_mode(&p, kind, invert)` |

Lazy 版は、最初の parse で子を作る点だけが違う。Rust では、作り終えた `Expr` を一度だけ組み立てて使う。

Java の `PegLookahead` に当たる `not_ahead()` / `ahead()` は、子を consumed・反転なしで呼ぶ。
一方、Java の `Not` は外側の反転を子へ渡す。そのため、反転ありの列では両者の結果が違う。
`Expr::JavaNot` はこの Java の `Not` の意味を写したもので、`not_ahead()` の意味は変えていない。

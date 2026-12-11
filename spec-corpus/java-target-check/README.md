# `check --target java` の共通 corpus（#1068）

契約は [docs/portability-check.md](../../docs/portability-check.md#java-向け生成の検査1068)。

`cases.json` の各行は、文法（`source`、あれば import 先の `modules`）と、手で書いた期待値を持つ。

- `structure`: JSON の `structure`。`passed` のときだけ終了コード 0 で、ほかは 3。
- `diagnostics`: `[code, subject, 印の番号]`。import 先の規則の診断は、4 つ目に import 先のファイル名を書き
  （JSON の `source`）、印の番号はそのファイルの中で数える。`source` の `⟦` から `⟧` までが期待する範囲で、
  開く順に 0 から数える。印を取り除いた文法の code point で数えるので、LF と CRLF の両方に使える。
  番号が `null` のものは `span` も `null` になる。並びは範囲・code の順で、import 先の診断は root の後に続く。

読む側: `unlaxer-dsl/src/test/java/org/unlaxer/dsl/JavaTargetCheckConformanceTest.java`、
`rust/unlaxer-generator/tests/java_target.rs`。Java 側は、同じ文法を実際の生成 CLI にも渡し、
`passed` と生成の成功が一致することを確かめる。

# 選択済み Choice・NonOrdered の再実行（#847）

`cases.tsv` は Java の `ChoiceCommitAction` / `MatchedChoiceParser` と
`NonOrdered.NonOrderedCommitAction` / `MatchedNonOrderedParser`、Rust の
`ParseContext::parse_recorded_choice` / `parse_matched_choice` と
`parse_recorded_non_ordered` / `parse_matched_order` で共通に使う期待値。

- `choice` の候補は `ab`・`a`・`😀`・CRLF の順、`order` の子は `a`・`b`・`😀` の順。
  入力の `\r\n` は CRLF を表す。
- 形: `replay` は記録の後に再実行、`twice` は同じ記録を2回行い後の記録で置き換える、
  `loser` は記録して失敗した choice 候補の後に再実行、`ahead` は先読みの中で記録、
  `none` は記録なしで再実行、`retry` は記録して失敗した解析の後で `loser` と同じ解析をもう一度行う。
- `position` は解析後の消費位置（コードポイント）。MatchOnly では消費位置は 0 で、
  matched 位置がこの値になる。`selection` は解析後に context から見える記録
  （choice は候補番号、order は子の番号の列、`-` は記録なし）。

Java は parser の identity で記録を引き、Rust は明示 ID（`kind`・`set`）を使う。記録は
記録した transaction とともに rollback され、記録がなければ再実行は入力を消費せず失敗する。
Java は `SelectedChoiceParityTest`（consumed/matchOnly × memo × 診断3種）、Rust は
`rust/unlaxer-runtime/tests/selected_choice.rs`（`ParseContext::parse` と明示 Classic の
consumed/matchOnly × memo × 診断2種）で照合する。

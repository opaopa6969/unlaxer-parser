# 失敗診断の整形・位置・再実行可否（#856）

- `cases.tsv`: Java `DiagnosticFormatter.format(source, offset, message)` と
  `format(source, line, column, message)` の出力を Java で実測した表
  （`DiagnosticFormatterParityTest`、`-DupdateDiagnosticFormat=true` で再生成）。Rust
  `unlaxer_runtime::diagnostic_format::{format, format_line_column}` が同じ文字列を返すことを
  `rust/unlaxer-runtime/tests/diagnostic_format.rs` で照合する。位置はコードポイント、
  CRLF・CR・LF が行を終える。表示する行は LF で分けた行（CR は残る）で、行番号はその数に
  丸める。caret の字下げは Java と同じく桁数ぶんで、行のその UTF-16 単位が tab のときだけ tab を写す。
  Java の負の offset・行は 0 に丸められ、Rust の符号なし引数では表さない。
- `failure.tsv`: DETAILED で失敗した解析の最遠位置と、その 0 始まりの行・桁。Java
  `ParseFailureDiagnostics.getFarthestOffset/getLine/getColumn`、Rust
  `ParseDiagnostic.farthest.offset` と `diagnostic_format::line_column`。
- `safety.tsv`: 失敗時に DETAILED で再実行してよいか。Java
  `DiagnosticsSafety.isDeferredDiagnosticsSafe`（`org.unlaxer.parser` 配下を信頼し、他は
  `DiagnosticsAgnostic` の宣言が要る）と Rust `grammar_allows_deferred_diagnostics`
  （custom は `Expr::CustomWith { reads_diagnostics: false, replayable: true }` の宣言が要る）。
  `-` は対応する宣言の形がない列。Java の文字集合クラスはライブラリとして信頼されるが、Rust の
  `Expr::character` は任意の `fn(char) -> bool` で再実行可能と証明できないため false になる。
  この差は `Diagnostics::Auto` がどちらの方式を選ぶかだけで、診断の結果は変わらない。

`ParseFailureDiagnostics` の `TrialRecord`・`ParseStackElement`・`ExpectedHintCandidate`・
`getExpectedParsers`・`getDeepestMatchedRule` は Java の parser クラス名と Java の token 表示を
返す（上の文法で `getDeepestMatchedRule()` は `WordParser`）。Rust には parser クラスがないため、
同じ情報は rule 名の `RuleStack`（`conformance/rule-stack`）と期待名（`ParseDiagnostic.expected`、
`prior-matched-diagnostics`）で表す。

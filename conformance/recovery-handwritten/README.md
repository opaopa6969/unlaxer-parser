# 手書きの回復 parser（#854）

Java `HandwrittenRecoveryParityTest`（`-DupdateHandwrittenRecovery=true` で再生成）が
`SyncPointRecoveryParser` の全公開 constructor・`withMessage`・3 Mode と
`RecoveryDiagnostic.from(ParseContext)` / `from(Token)` で実測し、Rust
`rust/unlaxer-runtime/tests/recovery_handwritten.rs` が `Expr::recover` と
`ParseContext::recoveries()` で照合する。token 列の `-` は同期 token なし。`invalid` は Java の
constructor が拒否する token 集合（空・重複）で、Rust では回復なしの解析失敗になる。
`chain` は回復の後ろに `tail` を続け、外側の失敗で回復が戻ることを見る。

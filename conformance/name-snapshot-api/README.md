# 名前 snapshot の公開 API（#854）

Java `NameSnapshotApiParityTest`（`-DupdateNameSnapshotApi=true` で再生成）が
`NameSnapshot.validateId` / `validateVersion` / `validateName` / `bindingPrefix` /
`bindingsOf` / `fromContext` で実測し、Rust `rust/unlaxer-runtime/tests/name_snapshot_api.rs`
が `unlaxer_runtime::names` の同名の関数で照合する。結果は `ok`、値、または `!` と拒否の
message。`bindings` の引数は `id@version=T:型名,V:値名` を `;` で並べ、`many:N` は N 個の
空の snapshot。`context` の引数は束縛 `key=値,値` を `;` で並べ、id `a` を再構築する。
孤立サロゲートの名前は Rust の文字列で表せないので含めない。

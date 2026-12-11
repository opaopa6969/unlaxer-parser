# scopeと評価の共通コーパス

scope注釈を、解析から評価・IDEまで通して確かめる。JavaとRustの生成物に同じ入力を与え、
`corpus.json`の独立期待値と比べる（`ScopeEvaluationConformanceTest`、#1067）。

- `scopes.ubnf`: 変数・block・closure（`fn`は字句的、`dyn`は動的）を持つ小さな言語。
  `LetIn`は宣言した後で`Let`に戻るので、rollbackした宣言が残らないことも確かめる。
- `recovery.ubnf`: `@recovery`で丸ごと飛ばした規則は、宣言を残さない。

位置はすべてUnicodeコードポイントで、区間は末尾を含まない。

| 項目 | 意味 |
|---|---|
| `accepted` | 入力全体を受理する。`false`なら`visible`と`definitions`は空 |
| `ast` | typed ASTの全fieldと位置（書いていない例も、JavaとRustの一致は確かめる） |
| `scopes` | global（0番）以外のscope。`text`は範囲の原文から両端の空白を除いたもの |
| `bindings` / `references` | 解析で確定した順。`binding`は`bindings`の番号、`null`は未束縛 |
| `visible` | 位置`at`で見える宣言（名前順）。LSPの補完も同じものを返す |
| `definitions` | 位置`at`の名前が指す宣言。LSPの定義ジャンプも同じ場所を返す |
| `output` | `print`した値。評価時の未束縛は`unbound name: …`で終わる |
| `debug` | ASTを1つずつ進むDAPで、止まったnodeと`Bindings`に出る宣言 |
| `recovered` | 回復した木になる |

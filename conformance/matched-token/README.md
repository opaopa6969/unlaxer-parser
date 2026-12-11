# 過去に一致した token の再照合と word の変換（#852）

Java の `MatchedTokenParser`・`Slicer`・`WordParser.slice` / `effect` と、Rust の
`ParseContext::parse_matched_token`・`matched_tokens::Slicer` が共通に使う期待値。入力と word の
`\r`・`\n` は CR・LF を表す。

## `cases.tsv`

列は形・変換・入力・consumed の結果・matchOnly の結果。結果は
`ok 消費位置/matched位置 一致した word の範囲` または `fail 消費位置/matched位置 @失敗位置`
（コードポイント）。`T` は記録する繰り返し（`a`〜`c`・`A`〜`C`・`😀`・CRLF・LF の 0 個以上）、
`D` は記録しない同じ繰り返し、`M` は記録した token の再照合。

| 形 | 文法 |
| --- | --- |
| `replay` / `reused` | `T - M` / `T - M - M` |
| `twice` | `T - T - M`（古い順に試す） |
| `nested` / `joined` | `T - (T - M)`（内側が先） / `(T -) T - M`（内側が閉じたら古い順） |
| `loser` / `ahead` / `retry` / `none` | choice の敗者 / 先読み / 失敗した解析 / 記録なし、の後の `D - M` |
| `match-only` | match-only で記録した後の `D - M`（外側が consumed なら消え、matchOnly なら残る） |
| `inverted` / `optional` | `T - M` の `M` を反転 / `T - M? !` |

変換は、そのまま（`id`）、前半（`half`）、前半を逆順（`half-reversed`）、逆順（`reversed`）、
大文字（`upper`）、空（`empty`）と、`begin:end:step` の文字列。文字のない token は飛ばし、変換で
空になった token は幅 0 で一致する（反転すると失敗する）。

## `slices.tsv`

列は word・`begin:end:step`・結果・結果の逆順。添字はコードポイントで、負なら末尾から数える。
Python と違い、word の外を読むと `!range`。数でなければ `!number`。

Java は `MatchedTokenCorpusTest`（consumed/matchOnly × memo × 診断3種）、Rust は
`rust/unlaxer-runtime/tests/matched_tokens.rs`（`ParseContext::parse` と明示 Classic の
consumed/matchOnly × memo × 診断2種）で照合する。

# 補完候補の語と収集の停止（#850）

Java `SuggestParityTest`（`-DupdateSuggest=true` で再生成）が実測し、Rust
`rust/unlaxer-runtime/tests/suggest.rs` が `unlaxer_runtime::suggest` で同じ値を照合する。
位置はコードポイント。

- `recognize.tsv`: `SuggestableParser` の認識。5種の語集合（`sin`・`cos`・`sqrt` は
  ignoreCase、`exact` は区別、`folded` は ignoreCase で Kelvin 記号・ſ・ß/ẞ・Deseret を含む）×
  26入力 × token kind 4種 × 反転。各列は `状態@consumed:matched` か `x`。Java の
  `getToken` は反転を無視し、宣言順で最初に一致した語を読む。Rust の `Suggestable` は
  `Expr::Choice` ではない終端として同じ順に語を試す（Classic matchOnly の列の途中で
  matched cursor を戻さないため）。
- `suggests.tsv`: `getSuggests(test)` の語（`|` 区切り、Java `TreeSet` の UTF-16 順）。
  `-` は `Optional.empty`。接頭辞は試験文字列を末尾から UTF-16 単位で短くして作り、
  ignoreCase でも大文字小文字を区別する（`𐐨` は上位サロゲートだけの接頭辞で `𐐀x` に
  一致する）。孤立サロゲートの試験文字列は Rust の `&str` で表せないので含めない。
- `stops.tsv`: `SuggestsCollectorParser` を含む8形 × 21入力 × consumed/matchOnly の
  `状態@consumed:matched` と、最終木に残った collector の `位置[語の提供元=語,...]`
  （`-` は collector の token が木にない）。collector は Choice の候補として届くと入力を
  消費せずに consumed cursor 以降の残りから兄弟の候補を集め、`stopped` を返す。Chain は
  そこで止まって成功し、Occurs はその回を数えずに終わり、根の Choice では状態が `stopped`
  になる。Rust は `ParseContext::parse_suggesting_choice` が `Suggestion::Stopped` を値で
  返し、移植例が Chain と繰り返しを止める。Java の Choice と同じく、各候補（collector を
  含む）は親が Chain でなければ consumed cursor から始まる。

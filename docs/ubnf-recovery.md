# UBNF の回復（部分 AST）と block comment

追跡: #1069。Java と native Rust の frontend の共通契約。対象は UBNF ファイル自身で、生成した parser の
`@recovery` や `@whitespace: javaStyle` とは別。

## block comment

`/* ... */` は、空白と `//` コメントを置ける場所のどこにでも書ける。

- 最初の `*/` で閉じる。入れ子にはならない。
- 閉じていない `/*` は構文エラー。位置は `/*` の開始。
- 文字列リテラルの中の `//` と `/*` はコメントではない。
- 隣接で意味が変わる場所（`CAPTURE(` と `CAPTURE (`、`@leftAssoc` と `@ leftAssoc`、名前空間の `a.` など）では、
  空白と同じく「離れている」と数える。

opt-in の設定はない。以前は必ず構文エラーだったので、受理していたファイルの意味は変わらない。

## strict と回復

通常の入口（Java `UBNFMapper.parse` / `parseWithSource`、Rust `parse` / `parse_with_source`）は strict のまま。
最初のエラーで止まり、部分 AST を返さない。生成・check・CLI は strict だけを使う。

回復は、呼出し側が明示したときだけ動く。

| | Java | Rust |
|---|---|---|
| 入口 | `UBNFRecovery.parse(String)` | `unlaxer_ubnf::parse_with_recovery(source)` |
| 結果 | `Recovered(UBNFSourceSnapshot snapshot, List<Problem> problems)` | `Recovered { snapshot: SourceSnapshot, problems: Vec<Problem> }` |
| 問題 | `Problem(Construct construct, Optional<String> name, Span span)` | `Problem { construct, name, span }` |

`problems` が空なのは、strict が受理したときだけ。そのときの AST は strict と同じ。`span` は元の source の
code point 範囲（CRLF は 2、非 BMP 文字は 1）で、両言語で同じ値になる。

## 何が残り、何が問題になるか

1. source を宣言（grammar の見出し、`@import`、設定、token、規則）に切る。終わりは `;`、なければ次の宣言の始まり。
2. strict frontend が単独で受理する宣言だけを、元の位置のまま残す。一部だけ読めた規則は残さない。
3. ほかは 1 件ずつ problem にする。宣言の順序（import → 設定 → token → 規則）に反するものも problem。

| `construct` | `span` |
|---|---|
| `import` / `setting` / `token` / `rule` | 落とした宣言 |
| `grammar` | 閉じていない grammar の見出し、または何も残せなかった grammar 全体 |
| `unknown` | 宣言と分からない文字列 |

- `}` は、次の `grammar` か末尾より前の最後の 1 つだけが grammar を閉じる。ほかは壊れた規則の一部とみなす。
- 閉じていない grammar は、見出しを problem にしたうえで、宣言を残す。
- 改行をまたぐ文字列リテラルは、回復のときだけ行末で切る。
- 引数付き規則が壊れていても、その呼出しを含む規則は残る。
- 名前の未解決や `@root` の数など、strict の parse が調べないことは回復でも調べない。

## 検証

`spec-corpus/ubnf-block-comments/cases.json` と `spec-corpus/ubnf-recovery/cases.json` を、Java
（`UBNFBlockCommentTest`・`UBNFRecoveryTest`）と Rust（`ubnf_block_comments.rs`・`ubnf_recovery.rs`）が読む。

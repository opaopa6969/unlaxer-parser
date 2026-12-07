# 文字集合・字句合成・区切りの公開 parser（#849）

どちらの表も Java で実測し（`-DupdateCharacterRecipes=true` で再生成）、Rust の
`unlaxer_runtime::recipes` が同じ値になることを `rust/unlaxer-runtime/tests/character_recipes.rs`
で照合する。入力の `\t`・`\n`・`\r`・`\\`・`\uXXXX` は対応する文字を表す。

- `cases.tsv`（Java `CharacterRecipeParityTest`）: posix・ascii・elementary の1文字 parser 42 種
  （`MappedSingleCharacterParser` の集合・doInvert・`newWithout` を含む）× 40 入力。
  4 つの token kind の反転なし・反転ありの8列で、成功は `consumed:matched`、失敗は `x`。
  char で判定する Java の集合は補助平面の文字を拒否し、反転ではそれを受理する。Rust の
  `Expr::character` も同じ値になる。期待名（expected 文字列）は比べない。
- `composites.tsv`（Java `CompositeRecipeParityTest`）: EscapeInQuoted・Parentheses・
  NamedParentheses・Double/SingleQuoted・QuotedContents・Number・Exponent・Identifier・
  SpaceDelimitor・WhiteSpaceDelimited(Lazy)Chain・BlockComment・CPPComment・CStyleDelimitor・
  CStyleDelimitedLazyChain・WildCardInterleave。consumed と matchOnly の2列と、Java が parser の
  identity で取り出す部分（`getParenthesesed`・`getInnerParserParsed`・`QuotedParser.contents`・
  `getParsedWithConcattedCharcter` を `|` で連結）。Rust は明示の capture 名
  （`recipes::composite::INNER`・`CONTENTS`、interleave は capture の間の文字の並び）で取り出す。

`getParsedWithConcattedCharcter` は最後の interleave parser の後の文字の並びを落としていたので、
Java を直して末尾の並びも返す（`xxabyy` → `xx|ab|yy`）。

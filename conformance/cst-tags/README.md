# 規則のタグ・縮約した CST・解析後の条件（#851）

Java の `TagWrapper`・`TagBasedReducer`・`MetaFunctionTokenReducer`・`CreateMetaTokenSpecifier`・
`PredicateAnyMatchForParsedParser` と、Rust の `unlaxer_runtime::cst` が共通に使う期待値。入力の
`\r`・`\n` は CR・LF を表す。使い方と両言語の対応は [docs/cst-tags.md](../../docs/cst-tags.md)。

## `trees.tsv`

列は見方・タグの指定・入力・結果。結果は `消費位置 木`、解析の失敗は `fail`。文法は次のとおり。

```
Root = Item (Comma Item)* End?      Num = ("1" | "2")+              Comma = ","
Item = Num | Text | Group           Text = ("a" | "😀" | CRLF)+     End = ";"
Group = "(" Root? ")"
```

| 見方 | Java | Rust |
| --- | --- | --- |
| `original` | `getOriginalChildren` | 解析した `Tree` |
| `meta-off` | `createMetaOff` の `getOriginalChildren` | タグなしの `reduced_ast(_, true)` |
| `ast` | `getAstNodeChildren` | `ast_view` |
| `tag` / `meta` | `TagBasedReducer` / `MetaFunctionTokenReducer` | `reduced_ast(_, false)` / `reduced_ast(_, true)` |

タグの指定は、規則名が `NotASTNode`、`node:X` が `ASTNode`、`node-in-not:X` が
`ASTNode(NotASTNode(X))`、`show:X` が `notNode` を外す wrapper、`below:X`・`all:X`・`show-below:X` が
`addTagRecurciveChildrenOnly`・`addTagRecurcive`・`removeTagRecurciveChildrenOnly`。空白区切りで順に
適用し、`-` はタグなし。木の `'x'` は word、`*` は擬似 root、規則でない名前は combinator。Java の規則は
それ自身が combinator なので、Rust の規則の node とその本体の combinator の node は 1 つとして書く。

## `where.tsv`

列は形・入力・consumed の結果・matchOnly の結果。結果は
`ok|fail 消費位置/matched位置 公開した token の数`（失敗には `@失敗位置`）。`W` は「word `b` を含む」という
条件を付けた `T`、`T` は `a`・`b`・`😀`・CRLF の 1 個以上、`w` は 1 個だけの `W`。

| 形 | 文法 |
| --- | --- |
| `plain` / `chain` / `nested` | `W` / `W ,` / 全体にも条件を付けた `W , W` |
| `choice` / `optional` / `many` | `W \| T` / `W? T` / `w* T` |
| `not` / `ahead` / `inverted` | `!W T` / `&W T` / 反転した `w` |
| `retry` | `W` の後、同じ context で `T` |
| `capture` / `kept` | 条件の内側で capture し、敗者の後で replay / 勝者の後で `, replay` |

Java は `CstTagCorpusTest`（consumed/matchOnly × memo × 診断3種）、Rust は
`rust/unlaxer-runtime/tests/cst_tags.rs`（明示 Classic × memo × 診断2種）で照合する。

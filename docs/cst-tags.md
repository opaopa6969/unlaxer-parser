# 規則のタグ・縮約した CST・解析後の条件（#851）

解析した CST から不要な node を除いて見ることと、解析に成功した後で CST を調べて受理を決めることを、
Java と Rust の両方でできる。両言語の結果は [conformance/cst-tags](../conformance/cst-tags/README.md) で照合する。

| したいこと | Java | Rust |
| --- | --- | --- |
| 規則を AST から隠す | `new NotASTNode(rule)` | `tags.add(rule, cst::NOT_NODE)` |
| 隠したものを戻す | `TagWrapper`（`TagWrapperAction.remove`） | `tags.remove(rule, cst::NOT_NODE)` |
| 配下へまとめて付ける・外す | `addTagRecurcive`・`addTagRecurciveChildrenOnly`・`removeTagRecurciveChildrenOnly` | `add_below`・`remove_below`（規則自身には `add`・`remove`） |
| 隠したものを除いて見る | `token.getAstNodeChildren()` | `tree.ast_view(&tags)` |
| 除いた木を作る | `parsed.getRootToken(new TagBasedReducer())` | `tree.reduced_ast(&tags, false)` |
| combinator の node も除く | `parsed.getRootToken(true)`・`createMetaOff` | `tree.reduced_ast(&tags, true)` |
| 自分の基準で除く | `CommittedReducer` の実装 | `tree.reduced(\|node\| Reduction::…)` |
| 解析後の条件 | `new PredicateAnyMatchForParsedParser(child, predicate)` | `context.parse_where(&child, \|roots\| …)` |
| 条件の部品 | `TokenPredicators` | `CstNode` の `node().rule`・`node().span`・`parser_label()`・`flatten()` |

```rust
use unlaxer_runtime::cst::{RuleTags, NOT_NODE};

let mut tags = RuleTags::new();
tags.add(COMMA, NOT_NODE);
let visible = tree.ast_view(&tags)?; // tree はそのまま残り、node の番号も変わらない
```

## 決まり

- **タグの置き場所が違う。** Java は共有する parser の instance に付けるので、同じ parser を使うすべての
  解析に効く。Rust は文法から離した `RuleTags` に規則の番号で持ち、解析の後で読む。同じ文法を、解析ごとに
  別のタグで見られる。
- **`notNode` は、その node の配下もまとめて除く。** 子は昇格しない。子を昇格させるのは combinator の
  node を除くとき（Java の `MetaFunctionParser`。`LazyInstance` は除かない）だけである。
- `ASTNode` は `node` タグを付けるだけで、`notNode` を外さない。`ASTNode(NotASTNode(x))` は隠れたまま。
- root を隠すと、`TagBasedReducer` では名前のない root に置き換わる（Rust は `TOKEN_META_RULE`）。
  `getAstNodeChildren` と `ast_view` では root 自身は残る。
- 縮約した木では、root が直接集めた空の node（一致しなかった `?` など）も除く。それより下の空の node は残る。
- **条件に合わなければ、解析しなかったことになる。** 位置・token・capture・context の状態はすべて戻る。
  失敗の位置は子が一致した終わり。`?`・`*`・choice の中でも、ほかの失敗と同じに扱われる。
- 条件は解析のたびに呼ばれる。結果が入力と CST だけで決まらない条件を書くと、memo を使う解析の結果は
  保証されない。Rust の `parse_where` は custom parser から呼ぶので、規則の memo の対象にならない。

## Java で直したこと

- `PredicateAnyMatchForParsedParser` は、条件に合わなくても位置と token を戻していなかった。
- `addTagRecurciveChildrenOnly` などの配下の探索は、何も見つけないか、再帰する文法で `StackOverflowError` に
  なっていた。
- token の縮約が、共有する parser の子を書き換えていた。再帰する文法で `StackOverflowError` になっていた。
- `TokenPredicators` の `afterToken`・`beforeToken`・`relation` は、どの token も位置 0 から始まるものとして
  比べていた。

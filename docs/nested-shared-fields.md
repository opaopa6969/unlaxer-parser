# Nested field を共有する mapping と family

#637 は #583 のうち、複数の rule が同じ型付き nested record / variant を作る経路と、その field を family の共通 accessor から読む経路を扱う。`@nestedCaptures` を付けない既存 flat 共有 mapping の型合流は変更しない。

```ubnf
grammar Example {
  @package: example
  @root @mapping(Family) @commonField(value)
  Start ::= A | B;
  @nestedCaptures @mapping(Row,params=[value])
  A ::= 'a' [ {Leaf} ] @value;
  @nestedCaptures @mapping(Row,params=[value])
  B ::= 'b' [ {Leaf} ] @value;
  @mapping(Leaf,params=[text]) Leaf ::= '😀' @text;
}
```

A/B は同じ Java `Row(Optional<List<ExampleAST.Leaf>> value)` / Rust `Ast::Row { value: Option<Vec<Box<Ast>>>, ... }` を作る。Java の `Family.value()` と Rust の `common_family().value` は、この再帰型全体を返す。Rust の view は `&Option<Vec<Box<Ast>>>` を借用する。

## 共有できる条件

同じ mapping 型名を使う全 contributor が `@nestedCaptures` を明示し、parameter の名前・順序、Optional/List の全階層、leaf 型が一致する必要がある。node 葉は Java の mapped record / family 型名まで比較し、Rust が全 node を `Box<Ast>` で表すことを理由に異なる nominal 型を合流しない。enum は宣言名を比較する。text と i32 は別型である。

flat/nested 混在、内側 container の違い、異なる node / enum 型などは、両 host が `E-NESTED-SHAPE` で生成前に拒否する。Java structured diagnostic の規則を source snapshot の CP span に解決し、native diagnostic はその CP 範囲を表示する。Object / AstValue に広げて形を失わせない。共有するのは公開型の契約であり、literal や repetition の最小・最大数まで同じ文法であることは求めない。

共有型の比較は全 contributor の個別検証（capture traversal / schema depth の上限を含む）が終わってから行う。型ごとの共有比較は一度だけ行い、未検証の深い規則を先に再帰走査しない。

Java→Rust lowerer の共有 Field 合流では NestedShape を保持する。既存 3/4 引数の flat Field constructor に情報を落として作り直さない。

## Family と source map

異なる record が同じ nested field 型を持つ family の `@commonField` は既存の共通投影で動いており、この単位で実 consumer の検証範囲に含める。dotted family の field、text/node/enum の入れ子、field を持たない mapped sum 自身に `@nestedCaptures` が付いた場合も検証する。`@commonField` の通常条件（mapped sum、各 variant の field 存在と型一致など）は維持する。

実行時の capture 境界と mapper は #619/#626 の仕組みをそのまま使う。元 CST から直接 map し、共有する record のインスタンスや子 node の CP span を出現位置ごとに保持する。preferred snapshot は `ParseContext.getCurrent().getTokens()` にある committed root を渡す。sum parser の `Parsed.getRootToken()` が返す内側 token と、公開 root mapping API の入力契約を混同しない。

## Grouped sum owner（#697）

sum を持つ規則自体を nested にするときは、選択肢を並べた group 全体を 1 つの名前で capture する。

```ubnf
@nestedCaptures @mapping(Family) @commonField(text)
Value ::= @typeof(value) ( A | B ) @value;
@mapping(Family.A,params=[text]) A ::= '😀' @text;
@mapping(Family.B,params=[text]) B ::= 'b' @text;
```

次の条件を全部満たす規則を grouped sum owner と呼ぶ。

- `@mapping` に params がなく、型名に `.` を含まない。
- body は、名前付きの group 1 つだけ。
- group の各選択肢は、別の mapped 規則の単一参照。group を括弧で重ねてもよい。選択肢は 1 つでもよい。

grouped sum owner は、`Value ::= A | B;` と書いた sum と同じ型・値になる。

| 項目 | 意味 |
|---|---|
| 型 | `Value` 専用の field や node は作らない。参照元から見える型は Java では `Family`、Rust では `Box<Ast>`。`@commonField` は Java の `Family` の method と Rust の `common_family()` を加えるだけで、AST は変えない |
| 値 | 一致した選択肢の具体 node。別の sum を選択肢に置いても、最後の具体 node まで投影する |
| CP span | AST の span は、具体 node の規則が読んだ範囲。preferred の候補は owner と具体 node の 2 つが並び、owner の候補は owner が読んだ範囲を持つ。空白を読む文法では、owner の候補だけが先頭の空白を含む |
| 空・欠損 | owner の値は必ず 1 つある。欠損は、参照する側の Optional / List で表す |

capture の名前は params に並べられないので、sum を flat に書くときと同じく `@typeof(<capture の名前>)` を付ける。付けないと、これまでどおり `E-MAPPING-UNLISTED-CAPTURE` になる。

拒否する形は、両版で code と規則の位置が同じになる。

| 形 | 診断 |
|---|---|
| params のある nested owner に `@commonField` を付ける | `E-NESTED-SHAPE` |
| group が `[ … ]` / `{ … }`、選択肢に token を含む、group の前後に要素がある規則に `@commonField` を付ける | `E-COMMONFIELD-MISMATCH`（portability では `P-COMMONFIELD`） |
| 選択肢のどれかに共通 field がない、型が違う | 同上 |

`@commonField` のない grouped sum owner は、#697 より前は子を失った field のない node になっていた。再生成すると具体 node を返す。

独立期待値は `spec-corpus/nested-grouped-sum/cases.json` と `NestedGroupedSumConformanceTest` に置く。Java、Java host の Rust 生成、native Rust の候補・値・CP span・失敗の stage を比べ、公開型が flat に書いた sum と同じことも確かめる。

## 共通 oracle と残る範囲

`spec-corpus/nested-shared-fields/` と `NestedSharedFieldConformanceTest` は Java21 / Rust1.85 の両 host byte 一致、実 compile/map/manual eval、Java/Rust API schema・impact、common accessor、root/child CP、保持 source map、preferred 候補、不正 shape と失敗後の再利用を比較する。実行には `-DrustConformance=true` が必要。

両 host の portability check も `@nestedCaptures` を既知の annotation として扱う。対応する schema は `portable=true`、不正な nested shape は規則の CP 範囲を持つ `P-NESTED-SHAPE`、family 共通型の不一致は既存の `P-COMMONFIELD` となる。生成前診断の `E-*` と portability の `P-*` を区別する。他の未知 annotation の拒否は維持する。

[Nested separated](nested-separated-captures.md)、[mixed 葉](nested-mixed-values.md)、[公開 CST の mapper 防御](public-mapper-cst.md)は #646 / #653 / #635 で実装・共通検証を追加した。通常のauto-literal leafをnested ownerから評価する経路と、通常のauto-passthrough ownerからnested leafへ委譲する経路は[#673の共通consumer](../spec-corpus/nested-auto-eval/README.md)で値・callback順・CP・保持snapshotまで検証する。非再帰の透過aliasは両hostで対応済み。nested owner自身のauto-eval/associative/token-stream/grouped sumの拡張は #693〜#697 で対応済み。recursive/非透過helperの拒否契約は [typed nested](typed-nested-captures.md) で追跡する。閉じた #583 に未完了範囲を残さず、[台帳](parity-ledger.md) で区別する。

`@typeof`との合成は [nested typeof](nested-typeof.md)（#660）で対応し、private localとshared constructor fieldの型・空値のCP位置を比較する。

# Typed nested mixed values

`@nestedCaptures` の直接 choice を scalar 葉として扱う場合、text / i32 / mapped AST / enum を混在できる（#653、親 #583）。Optional と List の境界、空 List、欠損 Optional、宣言順、重複する値を保つ。例えば次の field は Java で `List<ExampleAST.NestedValue>`、Rust で `Vec<NestedValue>` になる。

```ubnf
grammar Example {
  @package: example @whitespace: none
  token N = NumberParser
  @root @nestedCaptures @mapping(Root,params=[values])
  Root ::= '[' { (Mode | Leaf | N | 'text') } @values ']';
  @enum Mode ::= 'sync' | 'auto';
  @mapping(Leaf,params=[text]) Leaf ::= '<' '😀' @text '>';
}
```

同種の text / i32 choice は従来の scalar 型を維持する。複数の alternative が mapped node または enum を含む場合は、同じ nominal 型の choice でも次の sum を使う。

| 意味 | Java `ExampleAST.NestedValue` | Rust `NestedValue` |
|---|---|---|
| 原文 text | `Text(String value)` | `Text { text: String, span: Span }` |
| i32 | `Integer(int value)` | `Integer { value: i32, span: Span }` |
| mapped node | `Node(ExampleAST value)` | `Node(Box<Ast>)` |
| enum `Mode` | `EnumMode(ExampleAST.Mode value)` | `EnumMode { value: Mode, span: Span }` |

Java は sealed interface と record、Rust は enum を生成する。grammar の各 enum に専用 variant がある。数値は既存の signed i32 契約であり、overflow と非整数表記は mapping 時に失敗する。text を正規化・trim しない。型の区別は CST の capture marker と元 rule に保持し、mapper は入力を再解析せずに読み出す。

この sum は nested 専用である。旧 flat mapping の Java `Object` / enum wrapper と Rust `AstValue` は変更しない。手書き Rust の既存 `AstValue` exhaustive match に variant を追加しない。生成型が必要な grammar では mapped name `NestedValue` / `NestedValue.*` と enum name `NestedValue` を生成前に拒否する。文法名・unmapped helper 名 `NestedValue` は別 namespace なので使用できる。

Java の保持可能な `SourceMappedAst` は各 wrapper の identity に元の CP span を保存する。Rust の scalar variant は `Span` を所有し、Node は元 AST の span を使う。補助文字・CRLF・EOF の zero length occurrence も CP 基準を維持する。新しい parse / map や元 CST の破棄後も、保持した値と span を使える。

manual evaluator の引数、shared mapping、commonField getter は実際の再帰型を使う。同じ mixed 葉・同じ container 階層は共有可能で、異なる container 階層は共有 mapping として拒否する。API schema / impact は field の再帰型、sum の variant と payload 型、生成位置・source rule origin を報告する。preferred snapshot の default candidate も通常 mapper と同じ値を返す。

DAP の AST step traversal は Optional / List 内の mapped node を宣言順に巡回する。これは mixed Node variant と、既存の uniform `List<Option<Node>>` の両方に適用する。text / i32 / enum は AST step にしない。

資源・不正入力の扱いは既存 nested snapshot と公開 mapper の上限を引き継ぐ。capture snapshot は最大 2 MiB の保持 text、65,536 要素、深さ 256 の制限を持つ（総作業メモリの上限という意味ではない）。公開 CST の cycle 等は mapper が明示失敗し、失敗後の正常入力の parse / map は使用可能。構文失敗は通常の rollback を保持する。

## container を選択肢に持つ choice（#693）

choice の選択肢の 1 つでも Optional / List（`[…]`・`{…}`・`…+`・`…{n}`・`… % …`）なら、その choice の値は
必ず `NestedValue` になる。**全部の選択肢が同じ形でも変わらない**（`'a'+ | 'b'+` も `List<String>` にはならない）。

```ubnf
@root @nestedCaptures @mapping(Root,params=[values])
Root ::= '[' ( Leaf+ | Mode | [ N ] ) @values ']';
```

| 意味 | Java | Rust |
|---|---|---|
| Optional の選択肢 | `NestedValue.Optional(java.util.Optional<NestedValue> value)` | `Optional { value: Option<Box<NestedValue>>, span: Span }` |
| List の選択肢 | `NestedValue.List(java.util.List<NestedValue> value)` | `List { value: Vec<NestedValue>, span: Span }` |

- 要素はすべて `NestedValue`。text・i32・node・enum の variant は scalar の選択肢と同じで、container の中の
  choice も再帰的に同じ型で持つ。
- 欠損した Optional は `value` が空で、幅 0 の範囲を持つ。空の List は要素 0 個で、範囲は同じく幅 0 になる。
  どの選択肢が成立したかは variant で区別できる。
- 範囲はその container が消費した原文の CP 範囲。separator と、separator の中の AST・DAP step は値に入らない。
- PEG の順序どおり、`[…]` や `{…}` は必ず成功するので、その後ろの選択肢には届かない。
- Rust の `canonical_json` は、欠損を `null`、List を配列で出す。DAP の AST step は中の mapped node を順に巡回する。
- この 2 つの variant は、container の選択肢を持つ grammar にだけ生成する。ほかの grammar の `NestedValue` と、
  手書きの `match` は変わらない。capture の外にある choice も従来どおり。

次の形は、Java・Java host の Rust 生成・native Rust が同じ `E-NESTED-SHAPE` と同じ規則範囲で拒否する:
`CATCH` の選択肢にある container、多要素 group の中の container choice、helper 規則を経由する mixed choice。

## 今回の範囲と残差

#653 で対応したのは、直接 choice の各 alternative が scalar で、その外側に Optional / List がある形。container を選択肢に置く形は #693 で追加した（次の章）。mapped / mixed 葉を含む多要素 group は早期拒否を維持する。unmapped alias / recursive helper を介した shape、auto-eval、associative projection、token-stream の組合せは、この変更の完了根拠に含めない。現在の対応範囲と拡張先（#694〜#697）は [typed nested capture の表](typed-nested-captures.md#nested-の対応範囲と拡張先)を参照する。separated list は #646 の境界を利用し、mixed item の Optional/List、nullable item、EOF zero leaf を共通 consumer で確認する。separator に mapped AST があっても、その値と DAP step は除外する。

`spec-corpus/nested-mixed-values/` の独立期待値を `NestedMixedValueConformanceTest` が検証する。Java 生成コードと、Java host / native host がそれぞれ出した Rust コードを実 compile / run し、6 種の解析 mode、値・型・CP・manual eval・DAP・preferred・保持 snapshot・失敗後 reuse を比較する。Rust 5 基本ファイルと DAP ファイルの byte 一致に加え、両出力を個別に実行する。予約名・不正 shape の source CP 診断、API schema / impact の両 host 一致、旧 flat / uniform nested の回帰も確認する。

```sh
RUSTUP_TOOLCHAIN=1.85.0 mvn -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=NestedMixedValueConformanceTest -DrustConformance=true \
  -Dsurefire.failIfNoSpecifiedTests=false
```

公開 mapper の requested-text 予算では、container と leaf の snapshot text、および mixed text/i32 の raw source 取得をそれぞれ計上する。例えば一要素 List の `text` は List snapshot 4 bytes＋Value snapshot 4 bytes＋値取得 4 bytes の合計12 bytes。これは論理的な累計取得量であり、heap 使用量の上限ではない。共有の小予算回帰は実際の上限定数を変えず、事前に予算を消費した公開入口で exact／1 byte 不足を比較する。

`@typeof`との合成は [nested typeof](nested-typeof.md)（#660）で追加し、scalar mixed wrapperの中の意味型と外側container型を区別して比較する。

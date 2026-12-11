# 明示的な nested capture の型付き生成

`@nestedCaptures` は rule 単位の opt-in である。annotation のない規則は従来の flat capture / mapper / evaluator API を使う。#619 は #583 の最初の型付き生成単位であり、nested AST 全体の完了を意味しない。

```ubnf
grammar Example {
  @package: example
  @root @nestedCaptures @mapping(Root, params=[value])
  Root ::= [ {'a'} ] @value;
}
```

上記の Java field は `Optional<List<String>>`、Rust field は `Option<Vec<String>>`。空入力でも optional の子である repetition が成功するため、結果は `Optional.of(List.of())` / `Some(vec![])` になる。`[[ 'a' ]] @value` の空入力は `Some(None)` 相当であり、outer optional 自体の不成立と区別する。JSON の `null` だけでは区別できないため共通試験は実際の typed 値と manual evaluator の再帰的な観測値も照合する。

## この単位で扱う形

- capture が所有する全体の形を明示した scalar、optional、repetition、bounded repetition、group。その葉は terminal または token 宣言による text / signed 32-bit integer。
- `NumberParser` / `DigitParser` の葉は Java `Integer` / Rust `i32`。optional/list を任意の順序で合成する。複数の scalar 要素だけからなる group は原文全体の text になる。
- list は出現順と重複を保つ。Java に合わせ、進捗しない nullable repetition は成功した最後の空 iteration を一度記録して停止する。
- capture 自体は container 全体に一度束縛される。annotation のない flat capture と異なり、個々の要素を同じ名前の独立 capture として再列挙しない。
- Java/Rust の生成 parser が実解析時に Value/Optional/List 境界を CST に保存し、mapper はその境界から型付き値を作る。capture 復元のために原文を再解析しない。
- text は元の Unicode scalar 列を保持する。正規化、quote 除去、trimming をしない。整数変換だけ Java `String.trim()` と同じ U+0000..U+0020 の端の文字を除外してから十進 `i32` として変換する。小数・範囲外は捕捉位置付き mapping error とする。
- 空白・コメントを読み飛ばす文法（`@whitespace` / `@comment` / `@interleave`）では、反復の各回と 1 要素の group の前後の trivia を値の外に置く（#696）。`{ '!' } @value` に `! /*x*/ !` を渡すと `["!", "!"]` になる。規則参照 1 つだけの反復（`{ ID }`・`Leaf+`）は、flat capture と同じく反復の間の trivia を自分では読まない。複数要素の scalar group の text は従来どおり 1 続きの原文なので、要素間と末尾の trivia を含む。
- AST root の source map は既存 CP span 契約。個々の container / leaf の原文 CP span は元 CST の `CaptureSnapshot` / `capture_tree::snapshot` から取得する。primitive / String 自体に新たな identity source map を付ける API ではない。
- manual evaluator には再帰型全体を渡す。Rust `Semantics` 引数は `&Option<Vec<String>>` のように集約値全体を借用する。既存 flat field の借用型は変更しない。
- Java API schema と両ホストの Rust API schema / impact は実際の再帰型、外側の cardinality、evaluator 引数型を報告する。

## 一般 capture / scope / replay との合成

`CAPTURE(name, body)` と `CAPTURE_SCOPE(body)` は型を決める際に body の形を引き継ぐ。たとえば `CAPTURE(word, [{'😀'}]) @value` は `Optional<List<String>>` / `Option<Vec<String>>` を生成する。実解析では一般 binding の保存・scope 退出・失敗時 rollback を実行し、型付けのためにその操作を省略しない。`SAME_AS(name)` の葉は text であり、空の binding の replay も present な空文字列として保存する。

この透過性は text / i32 / mapped node / enum、preferred metadata、同一 mapping の共有 shape 判定に適用する。outer / inner AST capture の重複や深さ制限は通常の group と同様に検査する。一般の binding 名と AST の field 名は別のままである。

AST field の入力由来という契約を nested 境界にも適用する。生成 parser は Java の `CaptureBoundaryParser.input` / Rust の `Expr::InputCaptureBoundary` で、子の実結果を collector が包む前に検査する。Generated / Projected token を field の入力 span として扱わない。通常 runtime の `CaptureBoundaryParser.value/optional/list/wrap` と `Expr::CaptureBoundary` は従来どおり Generated / Projected snapshot を扱える。一般 `CAPTURE` 自体の利用範囲を狭める変更ではない。

## 拒否と資源境界

capture は unique な外側の site であり、mapping params が全 site を列挙する。enclosing repetition 内の部分 capture、同名 site の合流、outer/inner capture の重複、container を含む複数要素 group / choice はこの単位では拒否する。暗黙に flat 化しない。

capture / typeof の準備走査も深さ 64 で停止し、schema 解析の再帰深さは 32 に制限する。準備走査は Java の `ChoiceBody` とその `SequenceBody` 代替枝を一つの論理 body と数え、native の body/alternatives 表現と揃える。これは AST の atomic/body/group 走査を含む解析深さであり、「container を必ず 32 個入れ子にできる」という保証ではない。不正な source shape は両 lowerer が `E-NESTED-SHAPE` で生成前に拒否する。Java の structured diagnostic は規則名から source snapshot の CP span へ解決でき、native diagnostic は規則の CP 範囲を表示する。public Rust IR も unsupported leaf / container / cardinality / typeof の組合せを検証する。

実行時 snapshot は #609 の上限（深さ 256 未満、訪問数 65,536、保持 UTF-8 text 合計 2 MiB）を共有する。これらは source 全体・既存 CST・生成 AST を含めた全プロセスメモリの上限ではない。

## 透過 rule alias

capture 内の rule reference が `@mapping` / `@skip` / `@enum` を持たない規則を指すとき、その規則を透過 alias として扱い、body の形をそのまま field 型と値へ反映する。

```ubnf
@root @nestedCaptures @mapping(Root,params=[value])
Root ::= '[' Items @value ']';
Items ::= [ Many ];
Many ::= { Glyph };
Glyph ::= '😀' | 'a';
```

上の field は Java `Optional<List<String>>`、Rust `Option<Vec<String>>` で、`[ { Glyph } ]` を直接書いた場合と同じ型・値・原文 CP span・preferred candidate（Java wrapper depth を含む）を返す。

- body が 1 要素の alias は、その要素を参照位置に書いたものとして nested path を下る（Java `ParserRuleEmitter.resolveNested`、Rust 両 host の lowering、両 host の preferred plan が同じ規則で展開する）。多段 alias も同様に展開する。この位置では alias 規則自身の CST node は作らない。alias の内側の複数要素 group / choice の helper は従来どおり alias 規則の parser として残る。
- body が choice または複数要素 sequence の alias は、展開せず一つの葉として扱う。形は body から決まり（text / i32 の choice や scalar の並び）、値はその規則 token の原文である。
- flat capture の「unmapped text alias は text のまま」という契約は変えない。nested では透過性を優先するため、`Cell ::= [NUM]` 経由の葉は直接書いた場合と同じ i32 になる。
- alias 展開も schema 解析の深さ 32 に数える（`spec-corpus/nested-alias-captures/depth-boundaries.json`）。
- alias の形は規則と深さごとに memo する。共有される複数要素 helper を何段重ねても検証は helper 規則数に比例する時間で終わる。
- capture の外にある choice の mixed 判定（Java `CaptureBindingPlan.markNestedMixed`、Rust lowering）は、helper 参照を含む choice を従来どおり mixed と見なさない。既存の受理済み文法の生成物は変わらない。
- 複数 field の検査は両 host とも mapping params の順、次に `@typeof` capture の出現順で行うので、最初に報告される拒否理由も一致する。

次の形は Java・Java host の Rust 生成・native Rust が同じ `E-NESTED-SHAPE`、同じ規則 CP 範囲、同じ説明文で生成前に拒否する。

| 形 | 説明文 |
| --- | --- |
| 循環する helper（直接・相互再帰、text だけの再帰 group も含む） | `nested capture through recursive helper X is not supported` |
| `@skip` 規則 | `nested capture through @skip rule X is not supported` |
| `@doc` 以外の annotation を持つ helper（rule-local trivia 等で host 間の意味が変わり得るため） | `nested capture through annotated helper X is not supported` |
| AST capture / `@typeof` / `CAPTURE` / `CAPTURE_SCOPE` / `SAME_AS` を含む helper | `nested capture through helper X with captures is not supported` |
| body が mixed choice（text と i32、node 等）になる helper | `nested capture through mixed-choice helper X is not supported` |
| mixed choice の alternative の中（直接・group 内・複数要素の一部）に helper 参照がある | `mixed choice alternative through helper X is not supported` |
| `@whitespace` / `@interleave` を持つ owner 規則での alias 展開 | `nested capture through a helper under rule-local trivia is not supported` |

共通 oracle は `spec-corpus/nested-alias-captures/`、検査は `NestedAliasCaptureConformanceTest`（`-DrustConformance=true`）である。

## nested の対応範囲と拡張先

| 組合せ | 状態 |
| --- | --- |
| text / i32 の直接 optional/list/group と manual evaluator | 本単位で両言語対応 |
| 直接 mapped node / enum の再帰 container | 後続 #626 で対応。[契約と検証範囲](nested-mapped-leaves.md)参照 |
| mixed value の再帰 container | #653 で直接 scalar choice の text/i32/node/enum を保持する専用 sum を生成。[型・CP・DAP・separated 合成](nested-mixed-values.md)参照。container を選択肢に持つ choice は #693 で対応（同文書の「container を選択肢に持つ choice」） |
| 非再帰の透過 rule alias を経由する container | 両版で対応。下記「透過 rule alias」参照 |
| 循環（再帰）helper を経由する nested capture | 両版で位置付き拒否で確定（`nested capture through recursive helper X is not supported`） |
| separated list | #646 で対応。[型・値・separator 境界の契約](nested-separated-captures.md)参照 |
| 同一 mapping 型を共有する複数規則 | #637 で全 recursive shape / nominal leaf / opt-in が一致する場合に対応 |
| nested family の `@commonField` | #637 で nested field の実 accessor と、field を持たない mapped sum の opt-in を検証。grouped sum owner（group 全体を 1 つ capture する sum）は [#697](nested-shared-fields.md#grouped-sum-owner697) で対応。field を持つ nested owner 自身の `@commonField` は sum ではないので両版で位置付き拒否 |
| nested 規則の `@typeof` | #660で既存の浅い意味型比較へ接続。[private/forward・空位置・shared/mixed](nested-typeof.md)参照 |
| nested 規則の `@leftAssoc` / `@rightAssoc` | #695 で対応。反復の各回を外側の List の 1 要素にする。[型と値](associative-projection.md#nested-capture-を所有する結合規則695)参照 |
| nested 所有規則自身の `@eval`（literal / passthrough / `strategy='manual'` / 未知の kind） | #694 で対応。container 全体を 1 つの値として渡す。[意味](evaluation-strategies.md#nested-capture-owners)参照。`conditional` / `binary_arithmetic` / `variable_ref` は平らな scalar field を読む kind なので両版で位置付き拒否 |
| nested 所有規則の `@skip` / `@enum` | 公開 mapping / 列挙値と nested field が両立しないため、両版で位置付き拒否で確定 |
| token-stream と nested の併用 | #696 で対応。4 つの字句 mode で同じ型と境界を使う。[意味](token-stream.md#nested-capture-との併用696)参照 |
| nested 値を扱う family commonField / preferred snapshot | #626 で直接 mapped family 葉の commonField と preferred を実検証。grouped sum owner は #697 で対応。確定した拒否境界は [台帳](parity-ledger.md) |

上表の「位置付き拒否」は Java（`NestedCaptures`）・Java host の Rust 生成・native Rust（`nested_captures.rs`）が同じ `E-NESTED-SHAPE` code、同じ規則 CP 範囲、同じ説明文で生成前に拒否し、出力を書かないことを意味する。説明文には追跡 issue 番号を含め、`spec-corpus/typed-nested-captures/invalid.json` の `detail` で 3 経路の一致を検査する。今後の拡張は各子 issue で扱う。

既存 preferred / flat AST family の契約は変更しない。新しい nested shape と全ての family / preferred / auto-eval 組合せの実用同等性は、この単位の検証だけで完了扱いにしない。

## 独立共通 oracle

`spec-corpus/typed-nested-captures/` は両言語に同じ入力と手書き期待型・値・境界 CP/text を与える。`TypedNestedCaptureConformanceTest` は Java21 と Rust1.85 の実生成物を compile し、両 frontend の Rust 出力 byte 一致、parse/map/manual eval、API schema / impact、不正 shape と mapping error、失敗後の再利用を照合する。実行には `-DrustConformance=true` が必要である。既存 `NestedCaptureConformanceTest` は annotation のない flat 契約の回帰として残す。

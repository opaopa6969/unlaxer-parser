# UBNF の移植可能性チェック — Java / Rust

Issue: [#157](https://github.com/opaopa6969/unlaxer-parser/issues/157)

## 何を確認するか

UBNF を Rust backend へ渡す前に、未対応の token・annotation・型指定などを
ソース位置付きで列挙する。Java host と native Rust host に同じ CLI / JSON 契約を提供する。
host（検査を実行する側）と target（生成先）はどちらも Java / Rust の二つで、4 通りすべてを使える。
以下は `--target rust` の契約で、`--target java` は[最後の章](#java-向け生成の検査1068)に書く。

`portable: true` は、現在の Rust backend の対応範囲・構造検証を通ったという意味。
同じ入力の Rust 生成も構造エラーなく成功することを契約とする（出力先の I/O エラーや
`--strict` による警告の失敗は別）。
生成コードのコンパイル、手書き semantics の実装、言語間の評価結果、LSP/DAP、全機能の
移植完了まで保証しない。対応範囲は [FULL-SPEC 対応表](../rust/FULL-SPEC.md) を参照する。
`ADAPTER` / `@tokenAdapter` は [token adapter 契約](token-adapters.md) に従って検査する。
custom binding の class / function の探索・コンパイルはせず、`portable: true` でも
外部 provider の実在・署名・意味的同値性を保証しない。

## CLI

repository root で実行する。native バイナリは実行時に Java / Maven / Cargo を必要としない。

```sh
cargo build --release --locked --manifest-path rust/Cargo.toml -p unlaxer-generator
rust/target/release/unlaxer check --target rust \
  --grammar unlaxer-dsl/src/test/resources/evolution/3/Evolution.ubnf --format json
```

Java host は [既存 generator の準備手順](../rust/README.md#java-frontendを使う既存経路) で
classpath を用意し、`generate` の代わりに `check` を指定する。

```sh
java -cp "unlaxer-dsl/target/classes:$(tr -d '\n' < unlaxer-dsl/target/rust-classpath.txt)" \
  org.unlaxer.dsl.CodegenMain check --target rust \
  --grammar unlaxer-dsl/src/test/resources/evolution/3/Evolution.ubnf --format json
```

- `--target <java|rust>` と `--grammar` は必須。`--format json` は省略可能。
- `check --help` はヘルプを表示する。未知・重複・不完全な option は拒否する。
- `--output` は受け付けない。既存の **`generate ... --check` は生成物の差分検査**であり、
  この移植可能性検査とは異なる。
- format 2 のファイル入力ではローカルの [字句 module](declarative-tokens.md#字句-grammar-の部品化と名前空間)
  も読む。文字列 API と format 1 の inventory は import 先を開かない。外部 parser class の探索・初期化、
  生成、コンパイル、対象コードの実行、subprocess 起動は行わない。
  Java は class 探索を除いた共通 validator を使う。native CLI は空の `PATH` でも動く。
- module 解決エラーは `P-MODULE`（終了 3）。解決後も、診断対象の node が root ソース由来なら
  元の Unicode CP 範囲を保持する（#776）。import を持つ grammar の作り直された node と、
  import と無関係な grammar の node の両方が対象。import 由来の合成 token や出典不明の
  node は、出典不明なら `span: null` とし、呼び出し側の参照位置を借用しない。import 先で宣言された node は
  `"source"` に [source ID](ubnf-rule-modules.md#source-id) を加え、`span` をその source の CP 範囲にする（#1065）。
  `P-STRUCTURE` も対象の規則・token を特定できればその出典と範囲を返す。特定できなければ grammar 宣言の範囲を返す。
  schemaVersion 1 と既存フィールドを維持する。`source` があるのは import 先の診断だけで、
  root の診断と位置不明の診断の形は変わらない。

`@whitespace` の値・規則注釈（引数なしは `javaStyle`）は、Java と同じく字句コンパイルに成功してから解決する（#923）。字句エラーがあると組込み `javaStyle` / `none` も `P-WHITESPACE` となり、値／注釈の元 span・subject を保持して `structure: blocked`・終了3を返す。`@comment` の宣言 whitespace 判定も字句エラー時には解決失敗とし、追加の `E-COMMENT-WHITESPACE` は出さない。generate は従来の先頭 `E-LEXICAL:` を維持する。独立期待値は [whitespace.json](../spec-corpus/feature-diagnostics/whitespace.json)。

| 終了コード | stdout | stderr |
|---|---|---|
| `0` | 検査成功の JSON 1 個（help の場合はヘルプ） | 空 |
| `3` | 構文不正・未対応・構造不正の JSON 1 個 | 空 |
| `2` | 空 | 引数エラー |
| `4` | 空 | 読み込み・UTF-8・path 等の I/O エラー |

`2` / `4` の説明文そのものは両 host の一致契約に含めない。

## API と JSON

Java: `PortabilityCheck.check(String)` → `Result(portable, structure, diagnostics)`。
Rust: `unlaxer_generator::portability::check(&str)` → `Report`（`to_json()` 付き）。
各診断は `code`、`subject`、optional な `span` と `severity()` を持つ。
診断の severity は現在すべて `error`。

```json
{"schemaVersion":1,"target":"rust","portable":true,"structure":"passed","diagnostics":[]}
```

失敗時の各診断の形:

```json
{"code":"P-ANNOTATION","severity":"error","span":{"start":12,"end":25},"subject":"doc"}
```

位置は元 UBNF の **Unicode code point の半開区間**。UTF-8 byte / Java UTF-16 / LSP 列ではない。
LF/CRLF は元入力のまま数え、escape 復号後の長さから逆算しない。
名前や引数の String が独立した source node を持たない場合は、その annotation / token 全体の
範囲を使う。元位置は [source snapshot](ubnf-source-snapshot.md) から取得する。

順序は root の `(start, end, code, subject)`、次に source ID ごとの import 先の診断、位置不明は末尾。同じ code・範囲・subject の重複だけを
取り除く。同じ内容が別位置・別 grammar に出現した場合は両方残す。位置付きの root 診断と
`span: null` の診断も別件とする。import 由来・出典不明でともに null の同じ code/subject は
従来どおり一件にまとめる。出典保持の変更（#776）は import のない単一ファイルに影響しない。
複数の構造エラーがある場合の優先順位は下記 #825 の契約に従う。
JSON 値と配列順を両 host で比較する。空白や `\n` / `\u000a` 等の escape 表現の byte 一致は
要求しない。同じ host・同じ入力の出力は決定的。

## 二段階の検査

1. 構文 AST 全体を走査し、独立に判定できる未対応機能を**全出現**収集する。
   入れ子の body、後続の rule、複数 grammar も途中で打ち切らない。
2. 未対応機能がなければ、既存の lowering / 構造 validator を使って root、capture 型、
   再帰、量指定子、結合性、名前衝突等を検査する。

| `structure` | 意味 |
|---|---|
| `passed` | 両段階を通過、`portable: true` |
| `blocked` | 未対応機能があり、依存する構造検証を実行できない |
| `failed` | 機能 inventory は通過したが、構造検証で拒否された |
| `unavailable` | UBNF の構文 AST を取得できない |

[複数 grammar](multiple-grammars.md) は独立に構造検証し、後続 grammar の失敗も収集する。
**各 grammar 内の構造検証は依然 fail-first**。`P-STRUCTURE` はすべての構造エラーや最小の参照位置を
列挙するものではない。構造検証が拒否した後、両 host の共通 validator の最初のエラーから
`causeCode` と対象を取得する。lowering の内部の検査順は host ごとに異なるため、例外の説明文から
対象名を推測しない。validator に対象がなければ grammar の範囲に限定する。
UBNF 構文失敗 `P-SYNTAX` は authoring LSP と同じ base parser の最遠失敗を CP 範囲と
`expectedTokens` で返す。部分 AST からの recovery は行わない。

`@lexicalContext` の検査中に宣言的 token の `E-LEXICAL:` が発生しても、inventory は例外で中断せず構造検査へ委ねる（#916）。他の inventory 診断がない場合、両 host とも終了コード3・`failed`・grammar 全体の `P-STRUCTURE` を返す。`E-LEXICAL-CONTEXT-*` の診断位置と、generate が返す最初の `E-LEXICAL:` は従来どおり。terminal 数の上限（`E-LEXICAL-CONTEXT-LIMIT`）と字句エラーが同居する場合も、native は Java と同じく字句エラーを優先し、check は `P-STRUCTURE`、generate は最初の `E-LEXICAL:` を返す。

## 診断コード（schemaVersion 1）

| code | 対象 / subject |
|---|---|
| `P-GRAMMAR-COUNT` | grammar が0件の AST / `expected one grammar`（ファイル全体）。複数 grammar は #714 で対応 |
| `P-GRAMMAR-NAME` | programmatic AST の不正な grammar 名 / 名前（通常のソース入力は frontend が構文検証） |
| `P-OUTPUT-COLLISION` | ASCII 大小文字を無視した grammar 名の衝突 / `grammar_` + 小文字名（後出 grammar 全体） |
| `P-IMPORT` | import / path |
| `P-SETTING` | 未対応 key または block setting / key（`@comment` は下の 2 code で検査） |
| `E-COMMENT-SETTING` | `@comment: { line: '//' }` 以外の形・重複 / `comment`（setting 全体の範囲）。全体の `@whitespace: javaStyle` と併記した場合は報告せず portable のまま（3.3.0 互換。警告 `W-COMMENT-IGNORED` は validator・`global_comment::warnings`・生成の警告（`GenerationWarnings` / `warnings::collect`、#777）が出す） |
| `E-COMMENT-WHITESPACE` | 名前付き global `@whitespace` と `@comment` の併記 / whitespace 名（`@comment` の範囲） |
| `P-WHITESPACE` | `none` / `javaStyle` 以外 / style |
| `P-EXTERNAL-TOKEN` | 実際の lowerer の組み込み対応表にない Simple token / class 名 |
| `E-REGEX-RETIRED` | 廃止された `REGEX(...)` / `RegexTokenParser`。宣言的字句式へ移行（公開済み3.3.0は変更なし） |
| `P-ADAPTER-DEFINITION` | adapter schema・ID・version・binding path 不正 / ID（不明なら `tokenAdapter`） |
| `P-ADAPTER-DUPLICATE` | 同じ ID/version の重複登録 / ID（後出 setting の範囲） |
| `P-ADAPTER-UNKNOWN` | 未登録 adapter 参照 / ID（token 全体） |
| `P-ADAPTER-VERSION` | 既知 ID の未登録 version / ID（token 全体） |
| `P-ANNOTATION` | 旧版の Simple annotation 未対応診断。#715 以降は Java と同じく受理して生成器は名前を使わず（警告 `W-ANNOTATION-IGNORED`、[契約](simple-annotations.md)）、発行しない（別用途へ転用しない） |
| `P-MAPPING-TYPE` | 対応しない mapping 型名 / class 名（投影しない skipped mapping を除く） |
| `P-FIELD-NAME` | 対応しない field 名 / param 名（投影しない skipped mapping を除く） |
| `P-INTERLEAVE` | 未対応 profile / profile 名 |
| `P-SCOPE-MODE` | 未対応 scope mode / mode 名 |
| `P-TYPEOF` | `@typeof` / capture 名（prefix 自体の範囲） |
| `P-QUALIFIED-REFERENCE` | 名前空間付き参照 / `namespace.name` |
| `P-ERROR-ELEMENT` | 旧版の`ERROR(...)`未対応診断。#329以降は生成対応により発行しない（別用途へ転用しない） |
| `P-EMPTY-LITERAL` | 旧版の空 literal 未対応診断。#713 以降は [Java 互換生成](empty-literal.md)により発行しない（別用途へ転用しない） |
| `P-NESTED-SHAPE` | nested capture schema の失敗 / `nested capture schema`（rule の範囲） |
| `P-COMMONFIELD` | commonField schema の失敗 / `commonField schema`（rule の範囲） |
| `P-STRUCTURE` | その他の構造検証失敗。`causeCode` と規則・token・grammar の名前。原因未確定なら `Rust structural constraints` |
| `P-SYNTAX` | 構文失敗 / `UBNF syntax`。最遠失敗の CP 範囲と `expectedTokens` |

mapping 型・field 名は `[A-Za-z][A-Za-z0-9_]*` で、`Self/self/super/crate` を除く。
field はさらに `span/semantics` を予約する。その他の衝突・型不整合は構造段階で検出する。
機能が追加されれば、その構文は inventory の対象から外れる。code 名を別の意味に転用しない。

## 複数の構造エラーの優先順位（#825）

Java-host の検証順を参照実装とし、native も同じ公開診断を返す。
エラーの文字列から常に commonField を優先するのではなく、次の段階順で判定する。

1. frontend の失敗は `structure: unavailable`（通常は `P-SYNTAX`）。REGEX 廃止・
   parameterized rule の位置付き診断は既存の専用 code を保つ。構造検証は行わない。
2. ファイル API の v2 import 解決が失敗すれば `P-MODULE` / `blocked`。
   次に全 grammar の名前・出力衝突と機能 inventory を収集する。一件でもあれば
   `blocked` としてそれらだけを返し、別 grammar にある構造エラーも調べない。
3. inventory を通過したら、各 grammar を独立に検証して最大一件を返す。
   bounded repeat の範囲・overflow、precedence overflow、REGEX 廃止、nested capture、
   raising operator の順に検証し、その後に commonField schema を検証する。
   前の段階で失敗したら後の schema エラーは選ばない。nested capture の失敗は
   `P-NESTED-SHAPE` / `nested capture schema` と問題の rule 全体の CP span、
   bounded / precedence の失敗は `P-STRUCTURE` になり、共通 validator から取得できる原因と対象の範囲を付ける。
   raising operator など inventory でも検出するものは通常 2 の段階で止まる。
4. commonField schema の失敗は `P-COMMONFIELD` / `commonField schema` と問題の
   rule 全体（annotation を含む）の CP span。後段の enum・typeof・eval・embedding・
   通常の lowering、さらに Java の共通 validator / native の `validate_ir` の失敗より優先する。
   これは `@eval` の有無や規則の前後によらない。schema はまず mapping 名の正規化衝突、
   次に sum family の循環、最後に commonField 宣言を調べ、それぞれ宣言順で最初の失敗を選ぶ。
   二規則の commonField がともに不正なら、同じ検証段階で先に宣言された規則を返す。
   一つの規則の中では、宣言した field の順に、その field の重複・予約名、続けて family の
   leaf ごとに mapping の引数・capture の欠落と型を調べる。field の型・cardinality・view 名も
   IR 生成前に確認する。型の解析で同じ mapping を共有する規則どうしの引数・cardinality の
   不一致が先に見つかれば、それは schema の失敗ではないので 5 の `P-STRUCTURE` になり、
   後の field・leaf・規則の schema エラーは選ばない。
5. 残る lowering / validator エラーは `P-STRUCTURE` とし、共通 validator の最初のエラーの
   原因コードと対象を返す。対象を特定できなければ grammar 全体の span とする。
   複数の通常エラーがあっても一件で、内部の例外の説明文は JSON に公開しない。

#833/#834/#835 で、通常の lowering 内の spec corpus 診断は global whitespace、宣言順の
規則診断（whitespace→mapping→結合性競合→precedence→interleave→scopeTree）、全規則の
precedence 欠如、未定義参照の順に検証し、root 欠如より先に返す。Java validator の root 欠如は
警告で、対象エラーを遮らない。lowering / generator の説明には Java と同じ `E-*:` が付くが、
上の段階順と JSON の code・span・終了コードは変わらない。通常構造エラーは引き続き
`P-STRUCTURE`、不正 whitespace/profile など inventory が検出するものは従来の `blocked` 診断となる。
#843 の重複注釈・結合性・longestChoice形状・importなし修飾参照も同じ段階で検査し、
元のcheck JSONを14入力のLF/CRLFで固定する。対象診断の詳細と複数エラーの共通入力は [spec corpus の実行契約](../spec-corpus/execution/README.md) を参照。

構造エラーがあれば `structure: failed`、終了コードは 3。
複数 grammar の診断は既存どおり span の start、end、code、subject の順で並べ、
位置不明は最後に置く。同じ code・subject でも位置が違えば別件。
単一エラーの出力、JSON schemaVersion 1、公開済み 3.3.0 は変更しない。

## nested と通常 field の Rust 型検証（#832）

Java-host の `check --target rust` は、Rust emitter と同じ commonField の型判定を使う。
Java 型が等しくても、Rust の nested field は recursive schema を持つ別の内部表現なので、
nested leaf と通常 leaf を同じ common field に直接混ぜると `P-COMMONFIELD` を返す。
この判定は #825 の commonField 検証段階で行い、後段の eval や別規則の schema エラーで
隠さない。IR ができた後にも emitter と共通の field 比較を行う。#832 では native の受理・拒否を維持する。

issue の入力（`A` だけに `@nestedCaptures`、両 leaf が scalar text `value` を持つ）では、
両 host とも `portable: false` / `structure: failed` / 終了コード 3、subject は
`commonField schema`。span は annotation を含む `Root` 規則で、LF は `{start:13,end:70}`、
CRLF は `{start:14,end:72}` となる。Rust 生成も従来どおり `E-COMMONFIELD-MISMATCH` で失敗する。

Java 向け生成の受理条件は変更しない。この入力は Java 向けには生成できる。
現行の Java CLI は `--grammar ... --output ... --generators Parser,AST,Mapper,Evaluator` を使い、
`generate --target java` という構文は持たない。ここでの拒否は Rust target の契約であり、
Java 向けの適否は [`check --target java`](#java-向け生成の検査1068) で調べる。

現在、nested leaf と通常 leaf を直接混ぜて Rust の field 型が一致する組合せはない。
正常例として、両 leaf の nested schema が等しい family、nested な sum 規則の下に通常 leaf を
置く family、通常 leaf の common field が同じ nested node を参照する family は引き続き
`passed` となり、両 Rust host の生成が成功する。共有 fixture でこれらを LF/CRLF とも確認する。

## commonField の正規化した型比較（#869）

両 leaf が `@nestedCaptures` の場合、`{ 'x' }` と `('x')+` は同じ `MANY TEXT`、
`[ 'x' ]` と `('x')?` は同じ `OPTIONAL TEXT` として比較する。通常 field の場合、
`(NUM | NUM)` と `('x' | 'y')` はどちらも Java の `Object` / Rust の `String` になる。
これら3入力の `check --target rust` は両 host とも `portable: true`、`structure: passed`、
診断なし、終了コード 0 を返し、`generate --target rust` の全生成ファイルも byte 一致する。

native の source 検証は nested の構造・leaf kind・mapped node の名義型を比較し、
生成直前には Rust IR field の一致を確認する。通常 group の子要素を再び名義型として比較しない。
通常 leaf の `{ 'x' }` / `('x')+` と `[ 'x' ]` / `('x')?`、および nested leaf の
`(NUM | NUM)` / `('x' | 'y')` は異なる型なので、従来どおり `P-COMMONFIELD`・終了コード 3 となる。
#832 の nested / 通常 field の直接混在の拒否も維持する。
正規化した shape が同じでも、`{ X }` と `( Y )+` のように mapped node の名義型が違えば
`P-COMMONFIELD` となる（`{ X }` と `( X )+` は受理し、両 host の Rust 型は `Vec<Box<Ast>>`）。

## 境界と回帰修正

- 両 host の Rust lowering で構造分析の深度上限を 256 に揃える。これは単なる rule 数ではなく、
  式・rule の入れ子を数える。長い alias chain は安定した `P-STRUCTURE` とし、Java の
  `StackOverflowError` による非 JSON 終了を防ぐ。
- 同じ precedence level に `leftAssoc` / `rightAssoc` が混在する文法は、Java 共通 validator
  と同様に native lowering も拒否する。check だけでなく native generate にも適用する。
- Java / Rust frontend の既知の構文・mapper 差をこの checker が解消するわけではない。
  frontend の受理範囲外の入力まで完全同値とは主張しない。共通 corpus と別の frontend
  conformance test で差を追跡する。敵対的な入力全般の資源量保証・sandbox でもない。

## 検証

```sh
cargo +1.85.0 test --locked --manifest-path rust/Cargo.toml
cargo +1.85.0 clippy --locked --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=PortabilityCheckTest,RustPortabilityConformanceTest,RustNativeGeneratorTest \
  -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false
```

共有 fixture は [`tests/fixtures/portability`](../rust/unlaxer-generator/tests/fixtures/portability/)。
18 件の未対応機能を持つ入力、同値の複数出現、Unicode、複数 grammar、構文/構造失敗、
同一 precedence の左右混在を検査する。13 fixture、5 種類の alias chain、2 種類の括弧の入れ子を
LF/CRLF で比較し、`target/rust-portability.tsv` に 40 ケースの JSON・終了コード一致を残す。
`imports.json` は Imported + One + Two、複数 import・同じ module の再利用・ネストした import、
同じ code/subject の root 出現と null 出現、作り直された rule/element/@lexicalContext、解決失敗と成功を固定する。
非 BMP 文字を含む9ケースを LF/CRLF で読み、両 host の JSON 全体を固定期待値（配列順・件数・CP 範囲を含む）と照合し、
`target/rust-portability-imports.tsv` に18ケースの証拠を残す。native の workspace test も同じ fixture を使う。
`structure-priority.json` は再現例と既存の `annotation-parity.ubnf` を含む122ケースを
LF/CRLF で検証する。enum・eval・embedding・typeof・未定義参照・IR 検証のエラー、
前段の syntax/module/inventory、bounded/precedence/nested、二規則の schema エラー、
複数 grammar の順序、既存 commonField corpus の型・cardinality、共有 mapping の不一致が
後の field・leaf・規則の schema エラーより先に `P-STRUCTURE` になることも固定する。
annotation・capture・再帰を持つ正常な enum alias も受理し、別の eval エラーを隠さないことを確認する。
両 host の JSON 全体と終了コードを比較し、`target/rust-portability-structure-priority.tsv`
に244ケースの証拠を残す。native workspace test も同じ固定期待値を読む。
#832 の8入力は直接混在の拒否・choice 順の反転・正常な3構成・eval/後続 schema との競合・
非 BMP 文字を含む複数 grammar の診断順を固定する。うち7入力は Rust 生成の終了コードと
失敗時の無出力、正常な3構成は両 host の全5生成ファイルの byte 一致も確認する。
直接混在の2入力と正常な3構成は Java 向け生成の成功も固定する。
#869 の14入力は3再現例・choice 順反転・非 BMP 文字の各3例と、従来の拒否を維持する3例、
mapped node の受理例とその名義型違いの拒否例。
LF/CRLF の全 JSON・終了コード・生成可否を検査する。成功する10入力では全5ファイルの byte 一致に加え、
両 host の生成物をそれぞれ compile・実行し、common accessor の Rust 型、空/複数/optional/choice/node の値、
AST variant と CP span、無効入力の拒否を共通の固定期待値に照合する。
既存の生成可能な 122 文法でも両 host の check 成功と 610 生成ファイルの byte 一致を検査する。
native CLI は `PATH=''` で実行し、入力・手書きファイルが変更されないことも確認する。

実 TinyExpression P4 は、revision `42bd00d208815ffb9f3f75143fce814d082d5678` の
`tools/tinyexpression-p4-lsp-vscode/grammar/tinyexpression-p4.ubnf` を使用する。
SHA-256 は `b3ebead02cf9c4ff2c8d8b56767ca51f3665331d7b84cf1f1fce79d600774347`。
CI の既存 downstream pin `7d7bd1c` も同じ grammar hash である。

この実文法はすでに **診断 0 件**。過去の未対応状態を装わず、元文法の成功に加え、コピーへ
`example.UnportedParser` と未対応の `@portabilityProbe` を明示的に注入した負例で 2 件の全件収集を検査する。
3.3.0 から `@doc` は両 Rust emitter が metadata として保持するため、未対応診断には含めない。
注入負例を実 TinyExpression の未対応件数として扱わない。

```sh
mvn -B -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=RustPortabilityConformanceTest -DrustConformance=true \
  -Dtinyexpression.grammar=/absolute/path/to/pinned/tinyexpression-p4.ubnf \
  -Dsurefire.failIfNoSpecifiedTests=false
```

この追加テストは LF/CRLF の baseline / 注入負例 4 ケースを
`target/rust-portability-tiny.tsv` に記録する。CI artifact はそれぞれ
`rust-conformance` と `tiny-portability-conformance`。素の `mvn test` は Rust 比較を skip し、
実 P4 テストには上記 property も必要。skip を一致の証拠にしない。

## Java 向け生成の検査（#1068）

`check --target java` は、Java の生成 CLI（`--generators AST,Parser,Mapper,Evaluator`）がその文法を
受理するかを、何も書き出さずに答える。`portable: true` は、その生成が成功するという意味。
生成した Java のコンパイルと、手書き部分の実装は保証しない。Java host と native Rust host は同じ JSON と
終了コードを返す。native Rust は JVM も class も使わない。

JSON は `target` が `java` になるほかは Rust target と同じ形で、`schemaVersion` は 1 のまま。
検査は次の順に進み、診断が出た段で止まる。段の中の診断は範囲・code・subject の順に並ぶ。
import した規則（[rule module](ubnf-rule-modules.md)）の診断は、Rust target と同じく `source` に宣言した source ID を、
`span` にその source の中の範囲を示し、root の診断の後に source ID の順で並ぶ（#1065）。

| 段 | 診断 | `structure` |
|---|---|---|
| 構文・字句・module | Rust target と同じ（`P-SYNTAX`・`P-MODULE` など） | `unavailable` / `blocked` |
| 出力先の配置 | `P-GRAMMAR-COUNT` / `P-GRAMMAR-NAME` / `P-OUTPUT-COLLISION` | `blocked` |
| 全 grammar の `GrammarValidator` | ERROR の code。範囲と subject は規則、規則に属さないものは grammar。警告は出さない | `failed` |
| 全 grammar の生成 | `P-STRUCTURE`「Java structural constraints」。範囲は grammar | `failed` |

- 文法は Java の `UBNFMapper` と同じく読む（#1146）。Java の keyword は語の境界を要らないので、`tokenA ::= 'a';` は
  `token A ::= 'a';`、`grammarT{` は `grammar T {` と読む。native は authoring LSP と同じ認識器
  （`rust/unlaxer-generator/src/authoring/failure`）で keyword の切れ目を求め、Java の構文が拒否すれば `P-SYNTAX` にする。
  これは `--target rust` でも同じ。
- `E-REGEX-RETIRED` の範囲は、class 名の始まりから、空白とコメントを除いた綴りの長さで終える（Java の
  `RegexRetirement.at`、#1146）。class 名の中に空白やコメントがあると、範囲は綴りの途中で終わる。
- 出力先は package と、大文字小文字を区別しない grammar 名で決まる。package が違う同名 grammar は、
  Rust target では衝突し、Java target では通る。
- Rust target だけの制限（外部 token の Rust 対応、Rust の予約語や module 名の衝突など）は報告しない。
- 写像つきの区切り（`(ID % M)*` の `M` が `@mapping` を持つ）は、Java の parser と mapper の生成が
  `SemanticCardinality` で値の形を調べる途中で拒否する（#1136）。調べるのは、まず結合規則でない規則の捕獲で、
  nested の規則も含む。集まりの要る捕獲が見つかると走査はそこで止まり、続いて nested でない規則の値を
  全部調べる。そのため同じ規則でも、前に集まりの要る捕獲があれば通る。native も同じ順に調べ、同じ答えを返す。
  Rust target は写像つきの区切りを nested の捕獲で受理する。
- `E-JAVA-TOKEN-FINAL` は、Unlaxer に含まれる parser（`org.unlaxer.parser.*`・`org.unlaxer.dsl.runtime.*`）だけを
  報告する。それ以外の class は、検査を動かす環境の classpath によって答えが変わるので、どちらの host でも調べない。
  含まれる final class の一覧は `rust/unlaxer-generator/src/validation/java-final-classes.json` にあり、
  Java のテストが実際の class と一致することを確かめる。

共通の期待値は [`spec-corpus/java-target-check`](../spec-corpus/java-target-check/README.md) にある。
Java のテストは、同じ文法を実際の生成 CLI にも渡して、答えと生成の成否が一致することを確かめる。

## 診断位置の拡張（#1214）

`schemaVersion` は 1 を維持する。既存の `code`・`severity`・`span`・`subject`・`source` の型と意味を保持し、
`P-SYNTAX` には `expectedTokens`、原因を特定できる `P-STRUCTURE` には `causeCode` を追加する。
未知の項目を読み飛ばす既存の利用者はそのまま読み取れる。既存コードを別のコードへ置き換えたり、
必須の版分岐を増やしたりせず、従来 nullable だった位置を具体化する追加変更として扱う。

`P-SYNTAX.span` は最遠失敗の CP から次の 1 CP までの半開区間。EOF では `start == end` となる。
`expectedTokens` は authoring LSP と同じく空白だけの候補を除き、重複を除いて辞書順に最大 20 件を返す。
LSP の UTF-16 の offset・range は JSON に流用せず、元ソースの CP に換算する。CRLF の CR と LF は
それぞれ 1 CP、補助平面文字は 1 CP と数える。mapper の意味変換が拒否し base parser が全文を
受理した場合は、その parser の最終位置と候補を使う。

`P-STRUCTURE.causeCode` は例として `E-RULE-UNDEFINED`。このとき `subject` は参照を含む規則名で、
`span` はその規則の注釈から末尾の `;` まで。token 固有の診断で対象を確定できる場合は token 宣言を
返す。原因コードのない lowering 固有の失敗は従来の grammar 範囲と `Rust structural constraints` を保ち、
`causeCode` を省略する。従来の `P-COMMONFIELD` / `P-NESTED-SHAPE` の優先順位は変えない。

Java の生成 CLI（通常の `--grammar ...` と `generate --target rust ...`）は構文失敗を
`UBNF パース失敗: 行:桁: expected ...` と表示する。行・桁は 1 始まり、桁は CP 単位で、CRLF は 1 改行。
`UBNFMapper.SyntaxException` の `span()`・`expectedTokens()`・`line()`・`column()` を再利用できる。
module 読み込みなど既存の利用者向けの `getMessage()` は保ち、CLI は `diagnosticMessage()` を使う。

固定期待値は [diagnostic-positions.json](../rust/unlaxer-generator/tests/fixtures/portability/diagnostic-positions.json)。
`;` 忘れ・未宣言の規則・EOF・token の失敗を、補助平面文字を含む LF / CRLF の入力で両 host・両 target に
照合する。Java 側では authoring LSP が使う base parser の失敗情報とも比較する。

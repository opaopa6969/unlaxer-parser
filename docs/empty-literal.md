# UBNF 空 literal `''` — Java / Rust 共通契約

Issue: [#713](https://github.com/opaopa6969/unlaxer-parser/issues/713)（親 #111）

Java の生成 parser は rule 本体の `''` を生成・compile できるが、Rust 移植検査は
`P-EMPTY-LITERAL` で拒否していた。両者を「狭い方」に揃えて Java を拒否するのではなく、
Java の既存の意味を実測し、両 Rust frontend（Java host / native）・移植検査・lowering・
runtime・生成コードをその意味に合わせた。公開済み 3.3.0 は変更しない。

## Java の二つの意味

Java の生成器は grammar の字句方式によって `''` を別の parser にする。

| grammar | Java 生成 parser | 意味 |
|---|---|---|
| 通常（`@tokenStream` も `@lexicalContext` もない） | `WordParser("")` | **常に失敗**。長さ0の source は `isPresent()` が偽なので、反転（invert）・matchOnly・memo の有無に関係なく成功しない。入力を消費せず、現在位置に期待候補 `''` を記録する。失敗した consuming leaf として `consume(0)` を呼ぶため、`[ ]` / `{ }` 直下では matched cursor が consumed cursor へ戻る |
| `@tokenStream: enabled` または `@lexicalContext` を使う | `Lexing.LiteralParser("")` | **幅0で成功**。lexing session・lexical goal の有無に関係なく成功する。Classic で反転したときだけ失敗し、長さ0なので `consume` を呼ばない |

宣言的 token（`token T ::= ''`）の `''` は字句式であり、どちらの grammar でも幅0で成功する。
これは従来から両 host で対応済みで、本変更の対象外である。

## Rust の表現と理由

| Java | Rust IR（`unlaxer_codegen::ir::Expression` / Java `GrammarIR`） | 生成 runtime 式 |
|---|---|---|
| `WordParser("")` | `EmptyWordToken` | `Expr::JavaEmptyWord` |
| `Lexing.LiteralParser("")` | `Literal("")` | `Expr::JavaEmptyLiteral` |

- 手書きの `Expr::literal("")` / `Expr::Literal("")` は PEG の空 literal として**常に成功する既存契約を保つ**。
  生成コードはこれを使わない。Classic token mode での `Literal("")` の既存挙動（WordParser と同じく失敗）も変えない。
- `JavaEmptyWord` は native では `""` を期待候補として現在の consumed 位置で失敗する（Rust の literal 失敗と同じ位置規則）。
  Classic では反転を含め常に失敗し、失敗した直接 consuming leaf として Java と同じ matched cursor の巻き戻しを受ける。
  FIRST 集合は空（必ず失敗）、memo・deferred diagnostics は他の終端と同じく安全。
- `JavaEmptyLiteral` は native では幅0で成功する（`Literal("")` と同じ）。Classic では非反転なら幅0の token を追加して成功し、
  反転なら失敗する。どちらの場合も cursor を動かさず、失敗後の matched cursor の巻き戻しもしない（巻き戻す leaf は
  runtime の `leaf_reset` の列挙で決まり、`JavaEmptyLiteral` はそこに含めない）。FIRST 集合は nullable。DetailedOnFailure の
  最初の pass は FIRST で候補を除外するので、ここを EMPTY にすると `'' '='` のような枝が誤って落ちる
  （corpus の LexicalContextChoice / TokenStreamChoice が検出する）。
- 新しい runtime 式を二つにしたのは、native / Classic のどちらかで既存の `Literal("")` や `Error` と意味が異なり、
  既存式を流用すると手書き API の契約か Java 互換のどちらかを壊すためである。`Error("")` は期待候補を記録しない点で
  `WordParser("")` と異なる。
- 構造上は非空 literal と同じ位置に置く。直接の `[ '' ]` は literal と同じく helper を作らず、繰り返し要素の `''` は
  Java の DelimitedChain と同じ trivia 境界で包む。`@leftAssoc` / `@rightAssoc` の非意味 delimiter としても扱う。
- nullable 判定は `EmptyWordToken` を非 nullable（成功しない）、`Literal("")` を nullable とする。両 host で同じ規則であり、
  生成物の byte 一致に影響する。予測子（`@predictiveChoice`）は既定どおり `Any` で、期待候補 `''` が失われない。
- opt-in の Rust LSP keyword には空文字列を入れない。
- opt-in の token trace（[#463](token-trace.md)）では、`JavaEmptyLiteral` の成功を幅0の `LexicalTokenParser` leaf として記録する。
  Java の `Lexing.LiteralParser("")` は `LexicalTokenParser` で、成功時に幅0の token を追加するためである（Rust の宣言的 token と同じ label）。
  `JavaEmptyWord` は成功しないので leaf を残さない。

### 後から入った機能との関係

- 失敗の frontier（[#706](prior-matched-diagnostics.md#grammar-呼び出しの-frontier706)、#734）: `JavaEmptyWord` の失敗は他の literal の失敗と同じ記録経路を通るので、
  grammar 呼び出しの中では max(consumed, matched) に記録される。正の `LOOKAHEAD` の後の `''` の失敗（MatchedCursor）は、Rust でも Java と同じ CP2 になった。
  `JavaEmptyLiteral` は token stream / lexical context の grammar だけで生成され、失敗しない（Classic の反転を除く）ので、session 内の consumed frontier の例外とは交わらない。
  Java の `EMPTY`（matched-only の1文字先読み、Rust `JavaEmpty`）は `''` とは別の要素であり、本変更はその扱いを変えない。
  ただし token stream / lexical context の grammar では Java が `EMPTY` にも `Lexing.LiteralParser("")` を使うので、Rust も `JavaEmptyLiteral` を生成する（[#1111](https://github.com/opaopa6969/unlaxer-parser/issues/1111)、IR は `EmptyLiteralToken`）。
- cut とラベル付き失敗（[#700](cut-and-labeled-failures.md)）: `COMMIT('')`・`COMMIT('', 'message')`・`LABEL(L, '')` は本体が必ず失敗するので、到達すれば必ず raise する。
  `CATCH` は通常どおり label を捕まえて代替へ進む。`E-RAISING-REPETITION` の nullable 判定（[#749](https://github.com/opaopa6969/unlaxer-parser/issues/749)）は、
  `''` を lowering と同じ条件で分ける。通常の文法では成功しない（nullable でない）ので、`{ COMMIT('') }`・`{ COMMIT('', 'm') }`・捕まえない `{ LABEL(L, '') }` は
  非空の `'z'` と同じく位置付きで拒否する（Java の `GrammarValidator` / `RaisingOperators`、native generator、両 portability check）。
  `@tokenStream` / `@lexicalContext` の文法では幅0で成功する（nullable）ので `{ COMMIT('') }` は拒否せず、反復は幅0の成功で正常に終わる。
  `CATCH({ LABEL(L, '') } 'x', 'y', L)` のように捕まえられる反復も拒否しない。Cut fixture は反復を `[ COMMIT('', 'never') ]` に変え、
  拒否は `spec-corpus/cut-labeled-failure/invalid.json`、受理は TokenStreamCommitRepeat / LexicalContextCommitRepeat / CaughtLabelRepeat で確かめる。
- rule stack（[#703](rule-stack-diagnostics.md)）: `''` の失敗も他の終端と同じく失敗した rule の frame を持つ。失敗した parse の stack と、成功して入力が残った parse の stack を両方比較する。
- `@autoCommit`（[#702](auto-commit.md)、#728）: FIRST 解析は `''` を nullable（`EPSILON`）として扱う。`WordParser("")` は成功しないので実際の FIRST より広い過大近似であり、
  挿入される `COMMIT` を減らす方向にしか働かない。挿入位置は両 frontend で同じ（生成物の byte 一致で確認）。

`P-EMPTY-LITERAL` はもう発行しない。code 名は別の意味に転用しない（[移植可能性チェック](portability-check.md)）。
`@enum` の `''` は従来どおり両 host で `E-ENUM`（定数名にできない）として拒否する。

## 共通 oracle と検証

[`spec-corpus/empty-literal`](../spec-corpus/empty-literal/) は 37 文法 220 入力。root / sequence / choice の rollback /
field capture の rollback / optional・repeat（capture 付き）/ `''+`・`''{0,3}`・`'' % ','`・`{ [ '' ] }` の進捗停止 /
`javaStyle` trivia / 先読み後の matched cursor / 宣言的 token の `''`・`LOOKAHEAD('')`・`NEGATIVE_LOOKAHEAD('')` /
tokenStream / lexicalContext / 左結合の prefix・tail delimiter / `COMMIT('')`・`[ COMMIT('', 'never') ]` /
`CATCH` で捕まえる `LABEL(L, '')` と捕まえない `LABEL(M, '')` / 入れ子 rule の rule stack / `@autoCommit` の後の `''` /
規則単位の `@lexicalContext` がある文法と tokenStream の choice の先頭の `''`（FIRST の nullable 分類）/
tokenStream・lexicalContext の `{ COMMIT('') }` と捕まえる `{ LABEL(L, '') }` の反復（#749）を含み、
非 BMP 文字・EOF・空入力の code point 位置を確認する。

各入力について次を記録する。

- `prefix`: 生成 parser の直接 parse の受理と consumed / matched cursor（memo OFF / SAFE_FAILURES で同一）
- `classic`: Classic token mode の consumed / matchOnly × 非反転 / 反転の 4 通り（memo 2 通りで同一）
- `diagnostic`: 全入力診断（memo 2 × Auto / Detailed / DetailedOnFailure の 6 通りで同一）
- `ruleStack`: Detailed の直接 parse の `[失敗時の rule stack, 入力が残ったときの rule stack]`（`offset:Rule@start>…|omitted`、memo 2 通りで同一）
- `ast`: 受理時の AST 全 field と code point span
- `cst`: 受理時の **commit 済み** rule 単位 CST（rule 名と code point 範囲。helper・終端は透過）。Java は `context.getCurrent().getTokens()`、Rust は `Tree.root` から読む（[#767 の根拠](root-choice-cst.md)）

`EmptyLiteralConformanceTest` は、素の `mvn test` でも Java 生成 parser（`javac` で compile）を oracle と照合する。
`-DrustConformance=true` では、Java host と native host の Rust 5 ファイルの byte 一致を確認したうえで、
**それぞれを別 binary として `rustc` で compile・実行**し、両方を同じ oracle と照合する。byte 一致は実行の代わりにしない。
native generator は空 `PATH` で起動する。

### Java 側の既存表示差

`diagnostic` は Rust 側の期待値であり、Java の既存表示が異なる入力だけ `javaDiagnostic` を記録する（受理・kind・primary offset は全入力で共通）。
空 literal の期待候補は Rust では `""`、Java では `''` と表示する。ほかの差は非空 literal に置き換えた対照文法でも同じく現れる既存差で、
空 literal 固有ではない。

### 人が読む表示（#750）

`diagnostic`・canonical JSON・LSP の `data.expectedTokens` に入る値は契約の一部なので、Rust では `""` のまま変えない。
変えたのは人が読む文字列だけで、Rust の LSP の message（`Expected … or …`）と `ParseError` / `ParseDiagnostic` の `Display`
（`expected …, …`）は、空の候補を `''` と表示する（`unlaxer_runtime::display_expected`）。以前は `Expected  or b` のように空白が並ぶだけで、
何が期待されたか読めなかった。空でない候補・区切り・LSP の range・code・kind、commit / label の宣言した message はそのまま。

| 表示 | Labeled の `a😀`（CP 1 で `''` と `b` を期待） |
|---|---|
| 生成 Java LSP の message | `Expected '' or 'b' (in WordParser)`（`expectedTokens` は `["''","'b'"]`） |
| 生成 Rust LSP の message | `Expected '' or b`（`expectedTokens` は `["","b"]`、range は UTF-16 の 1..3） |
| Rust `ParseDiagnostic` の `Display` | `syntax at code point 1: expected '', b` |
| Rust `ParseError` の `Display` | `at code point 1: expected '', b` |

`''` を選んだのは、Java の生成 LSP と同じ綴りで、両方の editor で同じ見た目になるためである。Java は literal をすべて引用符付きで表示し、
Rust は非空の literal を引用符なしで表示するので、空の候補だけを Java と同じ `''` にした。`<empty>` のような独自の表記は Java と食い違い、
Rust の非空 literal を引用符付きに変えるのは既存の表示を全部変えてしまう。ただし Rust では、2文字の literal `''`（引用符2個）の候補と
表示が同じになる（候補が `["", "''"]` なら `Expected '' or ''`）。値（`expectedTokens`）では区別できる。この制限は
`unlaxer-runtime` と `unlaxer-lsp` のテストで固定している。
`EmptyLiteralConformanceTest#generatedLanguageServersShowTheEmptyExpectedCandidate` は、Java の生成 LSP server を stdio で起動する。
`-DrustConformance=true` では、Java host と native host が生成した Rust の LSP ファイルが byte 一致することを確かめたうえで、
代表として Java host の生成物から Rust LSP server を 1 つ build し、stdio で起動する。どちらもこの入力の message・range・code・`data` を確かめる。

- Java は literal を引用符付きで表示し、`javaStyle` trivia の補助候補、同じ chain の後続要素、`RootParser` などの class 名、
  幅0で成功した token 名を候補に加え、trailing input の farthest 候補が異なる。Cut / Labeled / Stack / AutoCommit の `''` を `'z'` に
  置き換えた対照文法でも、後続要素（`'c'`・`'z'`）・`RootParser` が期待候補に加わる。
- 以前は MatchedCursor（先読みで matched cursor が進んだ後の失敗）の farthest も Java は matched 位置、Rust は consumed 位置で異なっていたが、
  #706 で Rust が Java に揃ったので、現在の差は引用符の表示だけである。
- 入力が余ったときの farthest も、`EMPTY` や先読みが matched cursor を進めた文法で Rust だけ先になっていたが、#1118 で揃えた
  （[入力の余りと trivia の失敗位置](prior-matched-diagnostics.md#入力の余りと-trivia-の失敗位置1118)）。EmptyToken* / Lookahead* の6文法で確かめる。

choice root の CST 差としていた CaptureRollback / Labeled / AutoCommit の3件は、Java の返却 `Parsed` の部分木と
Rust の commit 済み CST を比較した観測対象の誤りだった（#767）。Java 3.3.0 も choice root を context に commit し、
mapper はその root を要求する。返却 `Parsed` が選択した枝を返すのは既存の仕様である。`cst` は root を保持する共通期待値にし、
`javaCst` は削除した。host 別 CST 期待値をテストで禁止し、3件は通常入口と Classic consumed / matchOnly の CST も比較する。
公開 parser・生成物・Rust CST は変えない。判断と利用 API の区別は [root choice の CST 契約](root-choice-cst.md) を参照。

### 非空 lexical literal の Classic 反転（#768）

`@tokenStream` または規則単位の `@lexicalContext` がある文法では、非空 literal も Java の
`Lexing.LiteralParser`（`LexicalTokenParser`）になる。`LexicalTokenParser.parse(context, kind, invert)` は
lexical match の有無を反転し、反転成功時の長さを明示的に 0 にする。これは同じ開始位置で評価する `Not(literal)` と同じ負の
assertion の受理判定であり、`WordParser` の「同じ文字数の別の語を消費する」反転ではない。
`Not` と異なり、成功した literal 自身の幅0の token を指定された kind で残す。

| 非空 literal `ab` の反転 | 受理 | 消費幅・CST | cursor・失敗位置 |
|---|---|---|---|
| 不一致、短い入力、EOF | 成功 | 幅0の lexical leaf と rule CST | consumed / matched とも変更しない |
| lexical match が成功 | 失敗 | token を残さない | cursor を変更せず、直接 parse の失敗位置は max(consumed, matched) |
| goal に `ab` / `abc` があり入力が `abc` | 成功 | 最長一致の勝者は `abc` なので `ab` は幅0で反転成功 | cursor を変更しない |

Java のソースにある「inverted use is a pure assertion」という明示的な契約と、`Not` との比較テストが根拠である。
Java parser の実装・公開済み 3.3.0 は変更していない。Rust は両 frontend で非空 lexical literal を
IR `LexicalLiteral` → runtime `Expr::JavaLiteral` として生成し、通常の `Expr::Literal`（Classic では
`WordParser`）から区別する。現在の session / goal の有無だけで区別すると、別の規則だけに
`@lexicalContext` がある文法の literal を誤分類するため、生成時の parser 選択を保持する。
`JavaLiteral` は失敗時の `consume(0)` による matched cursor の reset 対象に含めない。
非 Classic の照合・FIRST・memo・completion は既存 literal と同じ経路を使う。

反転以外にも、同じ区別から次の3点が Java の `LexicalTokenParser` に揃う（いずれも token-stream / lexical-context 文法だけ）。

- Classic の非反転照合も session / lexical goal を通す。goal に `ab` / `abc` があり入力が `abc` なら、`ab` は Classic でも失敗する（以前は原文の前方一致で成功）。
- Java 互換の optional / repeat の中で literal が失敗しても、通常 parse・Classic とも matched cursor を consumed へ戻さない（`WordParser` の `consume(0)` がないため）。
- opt-in の token trace（[#463](token-trace.md)）の label は `WordParser` から `LexicalTokenParser` になる（`''` と同じ）。

corpus の追加8文法・104入力は、通常の `WordParser` の対照、root / optional / repeat / sequence、
lexical goal 内外、EOF・非 BMP・途中で切れた入力を含む。`classicStart: [consumed, matched]` で
先読み後や非 BMP の後の開始位置を設定し、4モードそれぞれの `classicCst`（rule CST）と
`classicFailure`（失敗時の CP 位置、成功なら null）を Java・Java-host Rust・native Rust 共通で固定した。
Java / Rust の直接 API テストでも、幅0 leaf の kind・source と失敗後の cursor を確認する。
既存の CI は同じ `EmptyLiteralConformanceTest` を実行し、証跡 TSV の必要行数を corpus から計算する。

```sh
RUSTUP_TOOLCHAIN=1.85.0 mvn -pl unlaxer-common,unlaxer-dsl -am test \
  -Dtest=EmptyLiteralConformanceTest -DrustConformance=true \
  -Dsurefire.failIfNoSpecifiedTests=false
```

結果は `unlaxer-dsl/target/empty-literal-java.tsv` と `unlaxer-dsl/target/rust-empty-literal.tsv` に残る。

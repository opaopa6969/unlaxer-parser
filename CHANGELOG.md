# Changelog

All notable changes to unlaxer-parser are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versions are published to Maven Central (`org.unlaxer:unlaxer-common`, `org.unlaxer:unlaxer-dsl`).

---

## [Unreleased]

### Added

- 宣言的 token の式に `XID_START` / `XID_CONTINUE` を追加した（#1213、Java・Rust）。Unicode 17.0.0 の表を `XID_IDENTIFIER` と共有し、1 scalar だけを読む。`'if' NEGATIVE_LOOKAHEAD(XID_CONTINUE)` で数字・下線・非 BMP 文字を含む識別子の境界を検査できる。同名の宣言を優先し、authoring LSP の補完にも追加した。[境界の書き方](docs/declarative-tokens.md#unicode-識別子の境界1213)。

- `@predictiveChoice` が候補をどれだけ省けたかを規則ごとに数える、既定で無効の計測を Java・Rust に追加した（#204）。`ParseContext.enablePredictiveChoiceMetrics()` / `enable_predictive_choice_metrics()`。[使い方](docs/predictive-choice-metrics.md)。

- Rust の生成 mapper に `map_with_source_map(&tree)` を追加した（#1216）。返す `SourceMappedAst` の `source_span_of(text)` で、型付き AST の文字の capture（単独・optional・list・入れ子の container・mapped node の中）の元の CP 範囲（終わりを含まない）を、Java の `parseWithSourceMap(source).sourceSpanOf(text)` と同じ値で取れる。field の文字列そのもので引くので、同じ文字列や空文字列が何度出ても区別できる。`Ast` の型と `map` は変わらず、使わないときの解析・mapping の処理も変わらない。Java の `@nestedCaptures` の入れ子の container の中の文字列も、`sourceSpanOf` で位置を返すようにした。共通 corpus は `spec-corpus/text-capture-spans/`。

- `DeclaresFirstSet`（Java）。独自の `parse` を持つ終端の parser が、先頭に来る文字を `FirstSets` に申告できる（#262）。

### Changed

- Rust 生成は、宣言的 token と名前付き空白の定義を `parser.rs` に 1 回だけ書き、参照はそれを呼ぶ（#1210、Java host・native）。解析の結果と公開 API は変わらない。40 語の token を 40 規則から参照する文法で、`parser.rs` が 927 KB から 39 KB に、playground の wasm が 1,065 KB から 845 KB に減り、生成した crate の release の組み立て直し（wasm32）が 9.3 秒から 0.7 秒になる。解析の命令数は変わらない。[移行の説明](docs/migration-after-3.3.0.md#400-の後の変更-字句の定義の置き場1210)。
- 名前付き空白（`@whitespace: 名前`）の文法でも、次の文字に合わない候補を試さずに飛ばす（#262、Java・Rust）。結果は変わらない。既定の設定で、TinyExpression の式の Rust の命令数が 44〜84%、Java の確保が 28〜72% 減る。`FirstSets.of` / `FirstSets::of` は、この文法の規則に「不明」でなく実際の先頭集合を返す。[記録](docs/performance-tuning-ja.md)。
- Rust の構文木は、1 要素の一覧に余分な容量を持たない（#211）。TinyExpression の式で、残る木のメモリが 20〜35% 減る。公開する型は変わらない。[記録](docs/performance-tuning-ja.md)。
- Rust の詳細診断（`Diagnostics::Detailed`）は、期待値の小さい集合を確保なしで記録する（#795）。Number の多い入力で Safe memoization を使うときの命令数が最大 8% 減る。結果と診断は変わらない。[記録](docs/performance-tuning-ja.md)。

### Fixed

- `@recovery(sync='\n')` で改行を同期点にできる（#1212、Java・Rust）。空白だけの片にある改行（LF・CR）を同期 token として残す。これまでは黙って `;` に置き換わっていた。**互換性の注意:** `sync` に書いた値がすべて空の文法（`sync=''`・`sync=' '`）は、生成と `check` が `E-ANNOTATION-RECOVERY-SYNC` で拒否する。`;` で同期するなら `sync=';'` と書く。[書き方と CRLF・CR の扱い](docs/error-recovery.md#同期tokenとunicode)。
- くり返しの中身が宣言した token 1 つ（`{ T }`・`T*`・`T+`・`T{n,m}`、`@f` 付きも）のときも、要素の間の空白とコメントを読み飛ばす（#1211、Java・Rust）。リテラル・group のくり返しや `T T` と同じになった。**互換性の注意:** `{ SEP } NAME` が `; ; x` も受理するなど、今まで拒否していた入力を受理する。1 文字の token から語を作る `Word ::= LETTER+;` は `a b c` も 1 語として読む。語の中を原子的にするには、くり返しを token の中に書くか、rule に `@whitespace(none)` を付ける。空白を読み飛ばさない rule の結果と生成物は変わらない。反映には再生成が要る。[契約と移行](docs/rule-trivia.md#くり返しの要素の間1211)。
- UBNF の VS Code 拡張で server が起動できないとき、通知を 1 つにした（#1116、Java・Rust の両 backend）。前は `vscode-languageclient` の通知と重なり、確かめる設定の名前が途中で切れていた。通知から出力を開ける。
- 深い式に間違いがあり、試し直しで解析の深さの上限に達したとき、それまでに見つけた最遠の構文の失敗も返す（#1194、Java・Rust）。Java は `ParseLimitException` の `farthestFailureOffset()`・`farthestExpected()`、Rust は `resource_limit` の `ParseDiagnostic.farthest`。上限で止まることと、上限の位置・文言は変わらない。生成した mapper で使うには再生成する。[契約](docs/java-parser-limits.md#間違いのある深い式)。
- Rust の debug build を rustc 1.100（stable）で作ると、深い入力・深い文法で上限のエラーの前に 2 MiB の thread stack を溢れて abort していたのを直した（#1205、Rust だけ）。再帰の経路にある runtime の `expression` と、generator の lowering・構造解析の関数の frame を小さくした。上限の値・診断・受理する入力は変わらない。1.85.0 と 1.100.1 で、上限に達するのに要る stack は最も深い形でも 2 MiB の約 71%。最新の stable で深さの試験を流す CI（`rust-stable-stack`）を足した。[約束する stack と計測](docs/java-parser-limits.md#rust-の-stack-の余裕と-rustc-の版1205)。
- 入門文書（`docs/getting-started*.md`）を、今の生成結果に合わせて書き直した（#1196）。3.3.0 でも、`@precedence` がないので文書のとおりには生成できなかった。文書と README のコードをそのまま生成・コンパイル・実行する試験（`GettingStartedGuideTest`）を足した。

## [4.0.0] - 2026-12-20

3.3.0 からのメジャー版。**利用側の修正が要る。** [移行の手順](docs/migration-after-3.3.0.md)に沿って、生成器と runtime を揃えて再生成する。

- **主な互換性の変更:** `REGEX` の廃止、生成される型の変更（enum・共通 field・Rust の数値 capture・AST family）、自動 `@eval` の `convertValue`、未変換の左再帰・未知の設定値・重複した設定の拒否、隣接した `CAPTURE(` などの予約。
- **主な追加:** `@predicate`、引数つきの規則と値渡し、`COMMIT` / `LABEL` / `CATCH`、規則の module、増分解析、全構文木（`unlaxer forest`）、scope を使う LSP / DAP、JVM 不要の `ubnf-language-server` と `unlaxer serve`（MCP）。
- **性能:** Rust の名前付き空白の中でも memo を使う。入れ子の式は、構文エラーがあっても、上限の深さまで段数にほぼ比例する時間で解析する（#1188）。
- Java 21 の artifact と Java 17 の `-jdk17` artifact は、これまでどおり別配布。Rust の crate は 0.1.0 のままで、crates.io には公開しない。

### Removed

- Node の MCP サーバ（`mcp/`）を消した（#1117）。本番の MCP サービスは 2026-12-17 から `unlaxer serve`（Rust）で動いている。[本番の切り替え](docs/aot-and-services.md#本番の切り替え2026-12-17)。

### Changed

- `@literalBoundary` の扱いを Java と Rust で揃えた（#1147）。`none` は両方で受け付ける（リテラルは従来どおり語の境界を見ずに照合する）。これまで Rust の生成と `check --target rust` は `none` も拒否し、TinyExpression 3.0.0 の文法から Rust を生成できなかった。**互換性の注意:** Java がこれまで黙って無視していた `none` 以外の値と重複は、`E-LITERAL-BOUNDARY` / `E-LITERAL-BOUNDARY-DUPLICATE` で拒否する。`word` は ubnfc の機能で、無視すると受理する入力が変わるため。
- Safe memoization は、記録したときより深い所でも結果を再利用する（#1188）。評価で実際に使った深さを記録し、今の深さに足しても上限に収まるときに使うので、memo の有無で資源エラーの有無は変わらない。Java の失敗・成功の memo は、記録どうしが共有する解析スタックの節を 1 回だけ予算に数える。Rust は規則の深さを memo の key から外した。3.3.0 の後の開発版では、8 段の `if` の中の構文エラーに 10 秒以上かかっていた（3.3.0 と修正後は約 40 ms）。[保持予算](docs/failure-memo-budget.md)、[深さの契約](conformance/memo-resource-depth/README.md)。
- 生成した Java の mapper が受け付ける CST の高さの上限を 256 から 1,024（解析の深さの上限と同じ）にする（#1188）。3.3.0 の後の開発版では、解析できた深い式を写像だけが `E-MAPPING-LIMIT` で拒否していた（TinyExpression の `if` は 27 段から）。[構造・上限](docs/public-mapper-cst.md)。
- Rust runtime は、名前付き空白（`@whitespace: NAME` と規則の `@whitespace(NAME)`）の中でも Safe memoization を使う（#1147）。これまでは memo が止まり、入れ子の深い入力の時間が指数的に増えた。TinyExpression 3.0.0 の文法では、60 秒で終わらなかった fraud 式が約 0.1 秒になる。受理する入力・CST・診断は変わらない。
- UBNF authoring LSP は、大文字小文字や NFC / NFD を区別しない volume（macOS の既定など）で、開いている文書と import の綴りがそこだけ違っても、disk の古い内容ではなく開いている文書を使う（#1116）。Java / Rust 共通。symbolic link と hard link は別のファイルのまま。
- Rust UBNF authoring LSP は、Windows の文書 URI と import（drive・UNC・`\`・大文字小文字）を Java と同じ規則で読む（#1116）。[Windows の path](docs/ubnf-authoring-lsp.md#windows-の-path1116)。
- native library のない環境（Windows・macOS・古い glibc・musl など）では、Java の disk reader が JDK 標準の読み方に切り替わり、3.3.0 と同じく import と package を読める（#1116）。Windows では、別の drive・share の import と device の名前を、disk に触る前に両版とも断る。`C:name`・別の drive の `d:name` のように、process の作業 directory で意味が変わる文書 URI と import も断る。[disk reader](docs/ubnf-disk-reader.md#library-を使えない環境1116)。
- `check` の native 側は、文法を Java の `UBNFMapper` と同じく読む（#1146）。`tokenA ::= 'a';` を `token A` と読むなど、語の境界のない keyword を authoring LSP と同じ認識器で区切る。`E-REGEX-RETIRED` の範囲も Java と同じく、空白とコメントを除いた class 名の綴りの長さで終える。認識器は `unlaxer-ubnf-lsp` から `unlaxer-generator` の `authoring` へ移した。
- `check` の CLI の答えを Java と native で揃えた（#1136）。`check --target java` は、写像つきの区切りを Java の生成と同じ条件で拒否する。`check --target rust` は、nested の規則の `@typeof` の誤りと、Java の型で食い違う `@commonField` を Java と同じ段で報告する（`P-STRUCTURE` / `P-NESTED-SHAPE` / `P-COMMONFIELD` が入れ替わらない）。native の Rust 生成も、family の型を IR の前に Java の型で比べ、Rust の field は IR の後で比べるようになった。
- `@declares` のある文法から生成した LSP は、その位置で見える宣言を補完の候補に加え、名前から宣言への移動（`definitionProvider`）に対応する。DAP は変数の scope に `Bindings` を足す。評価器は `ScopeTree` と `Environment` で、解析時の scope と評価時の closure を使える（#1067）。[契約](docs/generated-scope-effects.md)。
- UBNF authoring LSP の入力の境界を Java / Rust で揃えた（#902）。サロゲートペアの内側の位置、JDK 21 の文字分類、文書 URI の読み方とエラー、file でない文書を開いたときの扱いを、手書き149件の実 stdio で照合する。Java は、file 以外の URI（`jar:`・`jrt:` を含む）を開こうとしなくなり、そうした文書が開いていても import が E-MODULE にならない。native は `file:///` で異常終了しなくなった。
- UBNF の native frontend は、Java と同じく `@ typeof(…)`・`@ import …`（`@` の後に空白やコメントがある綴り）を、制約や import と見なさない（#902）。`要素 @ typeof(x) 要素 @名前` は Java の mapper と同じ制約に読み替え、`@import @root …` のように規則の前に置いた `@import` は注釈として扱う（#893）。
- UBNF の VS Code 拡張は、server を起動できなかったときの終了処理で失敗しなくなった（#902）。
- Rust UBNF authoring LSP に Java の意味診断をすべて接続した（#893）。`@nestedCaptures`・`@namePredicate`・`@commonField`・`@enum` の検査と、final な Java class への token の束縛を、JVM を起動せず Java と同じ順序・文面・位置で報告する。Java class は同梱の索引で判定し、`UNLAXER_JAVA_CLASS_INDEX` で provider を足せる。手書き134件を LF・CRLF・非BMP で両実 stdio の全JSONで照合する。nested の `@eval`・`@leftAssoc` / `@rightAssoc`・token stream・grouped sum（#694〜#697）も Java と同じ条件で受理・拒否する。
- `check --target java` の native 側は、Java の検査と同じ診断だけを返す（#893）。生成側の解析を重ねて、`E-COMMONFIELD-MISMATCH` を足したり、個々の診断の代わりに `P-STRUCTURE` を返したりしなくなった。
- Java の UBNF LSP が診断を出せなかった3つの文法を直した（#893）。共通の型解析が拒否する `@commonField`、`token NAME = XID_IDENTIFIER` などの組込みの宣言的 token、空白やコメントを含む `@whitespace(lib . GAP)`。
- UBNF ファイルに block comment `/* ... */` を書ける。strict の frontend とは別に、壊れた UBNF から部分 AST と落とした宣言の位置を返す入口（Java `UBNFRecovery.parse`、Rust `unlaxer_ubnf::parse_with_recovery`）を加えた。`ubnf.ubnf` から生成した parser と mapper が `ubnf.ubnf` を読み、同じ生成物を作り直すことを Java と native Rust の両方で検査する（#1069）。[回復と block comment](docs/ubnf-recovery.md)、[自己ホスト](docs/ubnf-self-hosting.md#fixpoint)。Java の mapper が `@precedence(level=/**/1)` や `@mapping(A . B)` の値にコメント・空白を含めていた不具合も直した。
- `@feature: ruleModulesV1` を書いた module から規則を import できる（#1065）。参照は `alias.Rule`。Java と native Rust の loader・check・生成・authoring LSP が、import した宣言の source ID と元位置を保持する。[契約](docs/ubnf-rule-modules.md)。`check --format json` の import 先の診断に `source` が加わる。Rust の `portability::Diagnostic` に `source` を追加し、`modules::resolve_ast` が `LinkedFile` を返すようにした。Java の `PortabilityCheck.Diagnostic` に `source` component を追加した（従来の constructor は残す）。
- Rust UBNF authoring LSP で、規則の多い文書を開く時間を master と同じ程度に戻す（#1024）。シンボルの範囲を JSON で複製するのをやめた。packaged VSIX の検査に、base だけの構文失敗と値だけの失敗を加えた。
- Rust UBNF authoring LSP の構文・module 診断の共通ケース205件を、すべて全JSONで Java と照合する（#894）。hover だけを見ていた9件を全JSONへ移し、ディスク上の module の変更・削除、package cache の破損と復旧を、次の文書通知で再診断することを固定した。
- Rust UBNF authoring LSP の構文認識を Java に揃える。構文診断と fallback hover は base LSP の parse、AST・検証・編集は `UBNFMapper` の parse に分ける。境界のない keyword、複数引数の parameterized 呼出し、mapper の値の失敗（Java と同じく `Valid UBNF`・診断なし・rename 拒否）、1024 frame を超える文書（Java と同じく保存も publish もしない）を共通17件の実 stdio で照合する（#1050）。通常 frontend と Java 製品は変更しない。
- Rust UBNF authoring LSP の import 先の失敗本文を Java `UBNFMapper` に揃える。root 失敗と残入力の `UBNF パース失敗: …`（80 UTF-16 単位）、CHAR_RANGE・REGEX 廃止・`@eval` 重複・parameterized 規則の値失敗、1024 frame の資源上限、境界のない keyword（`grammarT{…}`・`tokenA`）の受理と拒否を、共通34件の実 stdio 全JSONで照合する（#1049）。通常 frontend の診断と Java 製品は変更しない。
- Rust UBNF authoring LSP の本文失敗を Java bootstrap parser graph で再現する。annotation/FQN/group・EOFコメント・parameterized call・複数grammarの最遠位置、期待候補、deepest parser、全dataを独立39ケースで照合する（#1048）。通常frontendとJava製品は変更せず、import先本文とmapper値失敗・資源上限のhoverは #1049/#1050 で継続する。

- UBNF の `REGEX(...)` と旧 adapter binding を `E-REGEX-RETIRED` で拒否し、Java の `RegexTokenParser` 実行 API を削除した (PR #617、issue #612)。宣言的な `token NAME ::= expression;` へ置き換えて再生成する。[移行例と PEG の意味](docs/regex-retirement.md)。
- enum の AST field を scalar / optional / list とも宣言 enum 型へ揃え、enum-only root に wrapper を生成する。非 ASCII 定数名を共通の scalar escape に変更（例: `日本` → `U65E5__U672C_`）したため、再生成時に型・定数参照・root の利用箇所を更新する (PR #557)。混在 enum/Text/Node は Java `EnumValue` と Rust `AstValue` の enum variant を使い、網羅的な分岐も更新する (PR #563)。[enum の移行](docs/enum-values.md#migration-and-staged-scope)、[混在値](docs/enum-values.md#mixed-values)。
- Rust の直接の `NumberParser` / `DigitParser` capture を `String` から `i32` へ変更し、optional / list・`Semantics` 引数・canonical JSON も整数へ揃えた (PR #575、issue #566)。Java の field 型は従来どおり。再生成後の文字列変換を外し、低水準 IR の `Kind::Integer` を分岐に加える。[型・失敗条件・移行](docs/numeric-captures.md#compatibility-and-verification)。
- Java の `@commonField` accessor を実際の member の型・cardinality に揃えた (PR #570)。従来の `String` 前提の利用箇所を更新する。[型の契約](docs/common-fields.md)、[利用側の移行](docs/migration-after-3.3.0.md)。
- Java の自動 `@eval` literal / passthrough は unchecked cast に代わり `convertValue(Object)` の実装を要求する (PR #577)。再生成する evaluator に明示的な変換を実装する。Rust の自動評価も必要な変換・条件判定 hook を利用側が実装する。[値と移行](docs/evaluation-strategies.md#values-and-migration)。
- Rust の公開 IR `Rule` に `type_constraints` を追加した (PR #584)。直接構築する既存 consumer は `type_constraints: vec![]` を指定する。Java の旧 convenience constructor は保持する。[IR の移行](docs/typeof-constraints.md#generated-ir-and-verification)。
- Rust の引数なし AST family / alias は空の親 variant に代わり具体的な子 AST を返す (PR #597)。旧親 variant / `eval_family` の参照を再生成した具体子へ移す。[互換性と移行](docs/family-projection.md)。結合演算子の共有 literal spine は `NullableNode` を追加し、該当 operand / evaluator 引数を nullable Node 型へ変える (PR #605)。[型と移行](docs/associative-projection.md)。
- 生成 `CI('word')` の比較を Java/Rust 共通の Unicode 17.0.0 simple upper→lower に固定した (PR #534)。JDK に依存した受理ペアの期待値は再生成後に確認する。手書き Java `IgnoreCaseWordParser` は維持する。[生成 CI の契約](spec-corpus/case-insensitive/README-generated.md)、[移行手順](docs/migration-after-3.3.0.md)。
- Java も未変換の左再帰を警告だけで生成せず `E-LEFT-RECURSION` で拒否する (PR #600)。消費する基底と反復へ書き換える。[移行例](docs/left-recursion.md)。利用可能な final Java token class の継承も、生成前に `E-JAVA-TOKEN-FINAL` で拒否する (PR #645)。[置換する binding の条件](docs/java-token-bindings.md)。
- 一般規則の隣接した `CAPTURE(` / `SAME_AS(` / `CAPTURE_SCOPE(` と `COMMIT(` / `LABEL(` / `CATCH(` を組込み呼出しとして扱う (PR #641、#710)。既存の規則参照＋group の意味を保つ場合は名前と `(` の間に空白を入れる。[owned capture 構文](docs/general-owned-capture-syntax.md)、[cut 構文](docs/cut-and-labeled-failures.md)、[移行一覧](docs/migration-after-3.3.0.md)。
- 通常の `{0}` / `Repeat(0,0)` は子・terminator を実行しない (PR #611)。Classic の nullable repeat と separated list は、Rust 生成でも Java と同じく進捗しない成功を一度数えて停止する (PR #622、#623)。従来のゼロ回での副作用や no-progress 拒否を前提にした利用箇所を見直す。[ゼロ回と明示的な否定検査](docs/zero-repetition.md)、[反復](docs/nullable-repetition.md)、[区切り付き](docs/nullable-separation.md)、[移行](docs/migration-after-3.3.0.md)。
- Java memo の `PositionKey` に matched cursor の reset policy を追加した (PR #625)。旧5引数 constructor は reset=true として維持し、固定した record pattern / reflection は更新する。[移行](docs/memo-reset-policy.md)。Java/Rust の成功・失敗 memo に件数・payload の有限予算を適用し、失敗合計の既定は32 MiB、成功合計は16 MiBとした (PR #656、#661、#675)。memo 自体は既定 OFF、満杯では通常解析へ戻る。[失敗の設定・統計変更](docs/failure-memo-budget.md)、[成功の設定](docs/success-memo-budget.md)。
- Java/Rust の公開 CST mapping は不正な graph / span を `E-MAPPING-CST`、投影の資源上限を `E-MAPPING-LIMIT` で拒否する (PR #650、#682)。mapper を再生成し、手書き CST と失敗処理を確認する。[構造・上限](docs/public-mapper-cst.md)、[移行](docs/migration-after-3.3.0.md)。
- Java observer の失敗後は公開状態を復元して context の再利用を拒否する (PR #589)。close 後に新しい context で再試行する。通常 callback 例外の同 context 再試行と、資源失敗の fatal な扱いを区別する (PR #651、#636)。[observer](docs/parser-observer-failures.md)、[通常例外](docs/ordinary-parser-exceptions.md)、[資源失敗](docs/resource-abort-publication.md)。
- Rust Classic の atomic token 内部の trivia、Sequence の原文・CP 範囲、先行 matched cursor の診断を Java の契約へ揃えた (PR #607、#610、#658)。原文・位置を固定する利用側の期待値を見直す。[atomic](docs/classic-atomic-trivia.md)、[Sequence](docs/classic-sequence-trivia.md)、[診断](docs/prior-matched-diagnostics.md)、[移行](docs/migration-after-3.3.0.md)。下記の先読み capture・失敗位置修正も同じ移行一覧に含む (#706、#717、#729、#734)。
- Java/Rust LSP は初期化前の通常 request と重複 `initialize` を拒否する (PR #553)。再設定は明示的な `unlaxer/configure` へ移す。[移行例](docs/classic-lsp-lifecycle.md#migration-from-repeated-initialize)。TinyCalc / 新規 scaffold 拡張の最低 VS Code 版を1.97.2へ変更した (PR #689)。[editor の更新・起動手順](docs/rust-vscode-launch.md)。
- Java API impact は合法な overload を保持し、同名 method 群の `subject` に引数型列を含める (PR #579)。レポートの利用側は名前だけで一意と仮定しない。[差分の規則](docs/api-impact-report.md#差分の規則)、[移行](docs/migration-after-3.3.0.md)。
- 学習用 `unlaxer-learning` は未対応の `@enum` / `@typeof` を compile 時に明示拒否する (PR #581、#584)。対応済みの Java/Rust 生成 CLI・生成 Playground を使う。[利用境界](docs/enum-values.md#browser-lesson-boundary)、[移行](docs/migration-after-3.3.0.md)。

- global `@comment: { line: '//' }` を Java 生成器・Java-host Rust 生成器・native Rust 生成器で同じ意味にした (#712)。`@whitespace: javaStyle` と併記した場合は何も足さず、それ以外では全体の既定を継承する rule が Java の CPPComment（`//` から CR / LF / EOF の手前まで）だけを読み飛ばす。3.3.0 の利用者から見える変化は次のとおり。[契約](docs/rule-trivia.md#global-comment712)。
  - `@comment: { line: '//' }` 以外の形（`line` が `'//'` 以外、`line` が無い、余分な key や重複した key、スカラー値）、`@comment` の重複、名前付きの全体 `@whitespace` との併記は、`E-COMMENT-SETTING` / `E-COMMENT-WHITESPACE` で位置付きで拒否する。3.3.0 の Java はこれらを黙って生成していたので、生成できていた文法が通らなくなる。ただし全体の `@whitespace: javaStyle` と併記した場合は、3.3.0 が javaStyle 単独と同じに生成していたため拒否せず、生成物も変えずに警告 `W-COMMENT-IGNORED`（Java と Rust で同じ code と span）を出す。
  - `@comment` に規則ごとの `@whitespace` / `@interleave` を併記した文法では、3.3.0 の Java が継承 rule にも空白・block comment を読み飛ばさせていたのをやめたので、受理が変わる。例: `@whitespace R0 ::= 'a' R1 'd'; R1 ::= 'b' 'c';` に `a b c d` を与えると、3.3.0 は受理し、この版は位置 2 の syntax error になる。受理が変わらない入力でも、子 rule の node span と AST の source span が変わることがある（例: `R1[2,6]` → `R1[1,6]`）。
  - javaStyle も規則ごとの trivia も無い `@comment` だけの文法では、生成される public class の `<Grammar>LazyChain` と `<Grammar>SpaceDelimitor` が無くなり、`<Grammar>LineCommentLazyChain` と `<Grammar>LineCommentDelimitor` に置き換わる。これらを参照する手書きコードは compile できなくなり、CST に現れる parser class も変わる。javaStyle と `line: '//'` を併記する文法（tinyexpression P4 等）の Java 生成物は変わらない。
  - `@autoCommit` の `@comment` 対応は後述の #745 で追加した。

- UBNF の空 literal `''` を Rust 生成器でも Java と同じ意味で生成する (#713)。`unlaxer check --target rust` は `''` を含む文法を `P-EMPTY-LITERAL` で blocked とせず passed とし、通常の文法では Java の `WordParser("")`（常に失敗し、期待候補 `''` を記録する）、`@tokenStream` / `@lexicalContext` の文法では `Lexing.LiteralParser("")`（幅0で成功）として、Java host・native host の両方から生成する。runtime に `Expr::JavaEmptyWord` / `Expr::JavaEmptyLiteral` を追加し、手書きの `Expr::literal("")` の PEG 成功は変えない。cut・ラベル付き失敗・rule stack・`@autoCommit`・#706 の frontier 補正との組み合わせを含む19文法80入力を、Java 生成 parser と両 host の Rust を別々に compile・実行して比較する。[契約](docs/empty-literal.md)。
- 同一ファイルの複数 grammar を両 Rust host で独立生成・check できるようにした (#714)。単一 grammar の出力は維持し、複数では `grammar_<ASCII小文字名>/` と root `mod.rs` を生成する。[契約](docs/multiple-grammars.md)。
- Java 向け生成は package と小文字化した生成クラス名の組が衝突する場合を拒否し、report / manifest に検証エラーを出す (#714)。別 package の同名 grammar は従来どおり受理する。同一 package で完全同名、または大小文字だけ違うクラスは、case-insensitive な FS での上書きを防ぐため拒否する。
- Java 向け生成も全 generator の生成をメモリ内で終えてから書き出す (#714)。複数 grammar の後続エラーに加え、単一 grammar でも後続 generator が例外を投げた場合は生成ファイルを一つも書かない。
- 複数 grammar の生成失敗に grammar 名と元ソース CP 範囲を付け、Rust の root `mod.rs` は全子 module の後に書く。I/O エラーには失敗パスを付ける (#714)。Java-host Rust の出力先の祖先 symlink は従来どおり許容し、生成する子ディレクトリ・ファイルと明示した出力先自体の symlink は拒否する。native の祖先拒否は既存差として残す。OS 書き込み失敗時に既に書いた子ファイルを巻き戻す保証はしない。
- `E-RAISING-REPETITION` の nullable 判定で、通常の文法の空 literal `''`（Java の `WordParser("")`、常に失敗）を nullable とみなさないようにした (#749)。`{ COMMIT('') }`・`{ COMMIT('', 'm') }`・捕まえない `{ LABEL(L, '') }` は、Java の `GrammarValidator` / 生成器、native generator、両 portability check で位置付きで拒否する。`@tokenStream` / `@lexicalContext` の文法（`Lexing.LiteralParser("")`、幅0で成功）では従来どおり nullable で、拒否しない。Java と Rust の判定は lowering と同じ条件で揃えた。[契約](docs/empty-literal.md)。
- #729 の Parsed 原文の追跡を、owned capture（CAPTURE / SAME_AS / CaptureScope、call-by-value の脱糖後を含む）がある文法・式だけに限定した。未使用時は Parsed 原文を生成・伝搬せず、成功 memo にも保存しない。共有文法ごとの判定結果は Weak 参照で最大64件キャッシュし、小入力でも毎 parse の全 rule 走査を避ける。入れ子の呼び出しでは外側の追跡を引き継ぎ、終了時に復元する。原文の追加情報は既存の boxed source に移し、Rust の `Fragment` を x86_64 で 64 → 56 B（master と同サイズ）へ戻した。深さ255の非 Classic CAPTURE 再帰について、Rust 1.85.0・release（opt-level=3、debuginfo=1）で最小要求スタックを16 B刻み・各境界3回確認すると、A' `ae11e746` 747,904 B、修正前 `def95dc8` 784,640 B、修正後 768,256 B。A' 比の増加は約4.9%から約2.7%へ縮小したが、残差はある。再帰上限は変更していない。
- 生成に作用しない Simple annotation（`@custom` など、`@nestedCaptures`・`@autoCommit` 以外の `@name`）を、Java・Java-host Rust・native Rust のすべてで受理し、生成器は名前を使わない (#715)。生成物は、`@autoCommit` が解析しない文法では注釈が無い場合と byte 一致する。`@autoCommit` の解析は従来どおりこの注釈を持つ rule を opaque として外すので、`@autoCommit` を使う文法では挿入位置が変わり得て、警告文が `... is not used by the generator, but it excludes rule R from @autoCommit analysis` とそれを示す。3.3.0 の Java の挙動（受理して無視、parser IR には名前を残す）は変えず、native の `unlaxer check` は `P-ANNOTATION` で blocked とせず passed とする。注釈ごとに警告 `W-ANNOTATION-IGNORED`（span は注釈、近い既知名があれば `did you mean @leftAssoc?` の候補）を両 host で同じ code・位置・文字列で出す。native の frontend は Java に合わせ、`@ leftAssoc`（`@` の後に空白）を `@leftAssoc` として適用せず Simple annotation に、`@mapping`（引数が必要な名前を `(` なしで）を構文エラーにせず Simple annotation にする。生成物を変えない警告（`W-ANNOTATION-IGNORED`・`W-AUTO-COMMIT-SKIPPED`）を `GenerationWarnings.collect` / `unlaxer_generator::warnings::collect` に集め、native `unlaxer generate` と Java-host `generate --target rust` が stderr に `warning: CP <start>..<end>: <message>` を出し、新しい `--strict` / `--fail-on warning` で終了コード 5 として何も書かずに失敗する。Java の flag CLI は両方の警告を検証 warning（category `GENERAL`）として報告し（`--strict` で失敗）、その message を Rust CLI と同じ `warning: CP <start>..<end>: <message>` の 1 行にする（text 表示と JSON の `issues[].message` の両方。既存の警告の表示は変えない）。`GrammarValidator.validate` 自体はこの 2 つを返さない（書き換え後の木では位置と `@autoCommit` との関係が分からないため）。[契約](docs/simple-annotations.md)。
- UBNF 文法の `@precedence(level=N)`、量指定子 `{n}` / `{n,m}` / `{n,}`、`ADAPTER(..., version=N)` の数字を仕様どおり ASCII `0`–`9` に限定し、Java と Rust native の受理を揃えた (#811)。3.3.0 の Java は全角などの Unicode 数字も受理していたため、該当する `.ubnf` は ASCII 数字へ書き換える必要がある。公開クラス `org.unlaxer.dsl.bootstrap.UBNFParsers.DigitParser` も ASCII の数字だけに一致する。生成 parser が入力テキストを読む runtime の数字 token / combinator の挙動は変えない。
- failure/success memo hit 数を Java/Rust 間で一致を契約しない host 依存の内部会計として明文化した (#827)。公開 context API と Classic harness の結果にも適用し、追加の非 nested 文法を含む共通 corpus で生の hit と成否・cursor・診断・reset を全行照合する。runtime と cache 粒度は変更しない。[契約](conformance/chain-reset-after-failure/README.md#memo-hit-accounting)。
- Rust `unlaxer-dap` の失敗 response を Java（LSP4J）の形へ変更した (#900)。不正 thread / frame / variablesReference、停止前・終了後の next / continue、不正 launch、重複 configurationDone、未実装 request は `message:"Internal error."` と文字列 body（先頭行は Java と同じ例外）を返し、従来の `invalid thread` / `notStopped` / `invalid frame` / `invalid variables reference` / `no program specified` / `unsupported stepping mode` / `configurationDone requires a new launch` / `unsupported command` は message に出さない。未知 command は `Unsupported request method: <command>`。initialize 前の一律拒否（`not initialized`）を外し、breakpoint の line 省略を 0、負の line をそのまま受理する。CRLF 内部の token は launch で拒否せず、位置変換する request だけが失敗する (#899)。`Server::handle` の message 文字列で分岐していた利用側は `success` と body の先頭行で判定する。[失敗応答の一覧](docs/fixtures/dap-failures/README.md)。
- Rust DAP の型の緩い引数変換を Java/LSP4J・Gson の実 stdio に揃えた (#905)。数値文字列・浮動小数・非文字列 program/source を受理し、JSON の field 順序による Gson の2つの変換規則も保持する。変換不能な値は `Message could not be parsed.` と object body の診断を返す。生成 adapter が実装しない stepIn / evaluate / source などの request も、LSP4J と同じく全 field の引数 DTO を変換してから `UnsupportedOperationException` を返す。Classic / Generated / Projected 共通の独立期待値で成功値・失敗後状態・診断全文を検証する。`unlaxer-dap` は serde_json の `arbitrary_precision` を有効にする（同じ build の serde_json にも適用される。新しい crate は追加しない）。極端な指数（`1e2147483648` など）の例外文と `1e23` などの program 文字列化は Java では JDK17 と JDK21 で違い、Rust は JDK21 の値を返す。[境界値と互換性](docs/fixtures/dap-failures/README.md)。
- Rust DAP の launch 直後の token frame と、再 launch 時の前回準備済み変数・順序・行オフセット（source 解決後に parse が失敗した準備の offset を含む）を Java に揃えた (#938)。command 先行で arguments が2要素以上の配列の場合は、先頭だけを実行せず `Message could not be parsed.` を返す。Java が無応答になる点は意図した差として記録し、Classic / Generated / Projected の実 stdio を JDK17/21 で検証する。[状態と配列引数の契約](docs/fixtures/dap-failures/README.md#launch-直後の表示と複数要素の引数配列938)。
- Rust DAP の stackTrace から totalFrames を外し、launch/configurationDone/continue の event と response の到着順、準備失敗 output（Unix の IO 失敗本文と `Path.of` の `/` 正規化を含む）を Java/LSP4J の実 stdio に揃えた (#945)。next は DAP 仕様の response 先行を維持し、JVM 固有の hook 例外詳細とともに意図した差を固定する。Classic / Generated / Projected の全 body・wire 順序・本文を JDK17/21 で検証する。`Server::handle` の response は常に先頭とは限らない。[契約と client 実装の根拠](docs/fixtures/dap-failures/README.md#stacktrace-全-bodywire-順序準備失敗本文945)。
- custom parser が外部入口から戻る前に読む成功診断 CP は、Rust では記録済み transaction frame と実失敗による Java 以下の下限、入口から戻った後は Java と一致するという観測時点の契約を明文化した (#881)。共通 probe で途中値・最終値と読み取りの無作用を検証し、runtime の動作は変えない。[契約](conformance/chain-reset-after-failure/README.md#途中診断の観測時点の契約-881)。

- 生成した Rust parser の失敗位置と rule stack を Java に揃えた (#706)。UBNF の正の `LOOKAHEAD`・`EMPTY`・`UNTIL` が matched cursor だけを進めた後の失敗は、Java と同じく matched の到達位置（たとえば `R0 ::= 'a' AHEAD 'é'` に `ax` で CP1 → CP2）で報告され、その後に始まる rule の開始位置も同じく後ろへ進む。受理・cursor・CST・AST は変わらない。式単位の入口（`ParseContext::parse` など）と token stream の中は従来どおり。[契約](docs/prior-matched-diagnostics.md#grammar-呼び出しの-frontier706)。

### Added

- `unlaxer serve --http` に、待つ address を選ぶ `--bind <address>` を足した（#1117）。既定は今までどおり `127.0.0.1`。IPv4 / IPv6 の literal だけを受け付け（host 名・IPv4-mapped の IPv6 は断る）、1 行目の URL は実際に待っている address を出す（IPv6 は `[...]`）。認証はないので、loopback 以外で待つのは認証のある gateway の後ろだけにする。Java / Rust 共通で、引数の誤りは同じ文面・終了コード 2。[`--bind`](docs/aot-and-services.md#--bind)。
- `unlaxer serve` は、文法の検査（`check`）と構文木の列挙（`forest`）を MCP で使えるようにする（#1070）。stdio と loopback の HTTP（`/mcp`・`/healthz`）で動き、Java / Rust の CLI は同じ応答を返す。ファイルを読み書きせず、プロセスを起動しない。[使い方と、AOT を含む範囲](docs/aot-and-services.md)。
- `unlaxer forest` は、UBNF の文法を文脈自由文法として読み、入力のすべての構文木を JSON で出す（#1066）。左再帰と曖昧な文法を扱える。Java / Rust の CLI は同じ JSON を出す。生成する parser は変わらない。[使い方](docs/parse-forest.md)、[言語を扱う機能の段階](docs/language-stages.md)。
- sum を持つ規則自身に `@nestedCaptures` を付けられるようにした (#697)。`@mapping(Family) Value ::= @typeof(value) ( A | B ) @value;` は、`A | B` と書いた sum と同じ型・値になり、`@commonField` も付けられる。この形は、これまで `@commonField` がないと子を失った field のない node になっていた。再生成すると具体 node を返す。[意味](docs/nested-shared-fields.md#grouped-sum-owner697)。
- `@nestedCaptures` を `@tokenStream: enabled` の文法でも使えるようにした (#696)。4 つの字句 mode と型・値・位置は変わらない。[意味](docs/token-stream.md#nested-capture-との併用696)。
- 空白・コメントを読み飛ばす文法の `@nestedCaptures` を Java と Rust で揃えた (#696)。`{ '!' } @value` のような反復で、Java は 2 回目の前に空白があると失敗し、Rust は値に後ろの空白を混ぜていた。どちらも空白を値の外に置く。空白を読まない文法の生成物は変わらない。

- `@nestedCaptures` の規則に `@leftAssoc` / `@rightAssoc` を付けられるようにした (#695)。反復の各回の `op` / `right` が外側の List の 1 要素になり、その中の Optional / List は形を保つ。[型と値](docs/associative-projection.md#nested-capture-を所有する結合規則695)。

- 生成 Classic LSP（Java/Rust）の semantic tokens に、文法からの自動色付けと `full/delta`・`range` を追加 (#1063)。既定の legend は `valid`・`invalid` の後ろに `keyword`・`operator`・`number`・`string`・`variable` が加わり、`additionalSemanticTokenData` を上書きしていない Java サーバーも token を返す。色付けしないままにするには空の配列を返す。Rust の `ParseOptions` に公開 field `editor_token_trace` を追加した（構造体を直接組み立てる利用箇所は `..Default::default()` を使う）。[契約](docs/classic-rust-lsp.md#semantic-tokens)。
- 編集した文書を部分的に解析し直す `IncrementalParser` を Java / Rust に追加した (issue #1062)。編集の影響を受けない部分 CST を再配置・接合し、依存範囲が確定できない文法と失敗時は全文を解析する。[仕様](docs/incremental-cache.md#編集後の増分解析)。
- 生成 Classic LSP（Java/Rust）に範囲つき didChange と、登録済み provider の rename / formatting / codeAction を追加 (#1061)。`textDocumentSync` は Full から Incremental に変わる。文書 service を独自に置き換えて全文だけを扱う Java サーバーは `configureAdditionalCapabilities` で Full を設定し、`languageQueryTransports()` を接続済み操作に狭める。受理後は全文を再解析する。[契約](docs/classic-rust-lsp.md)。
- `@nestedCaptures` の規則自身に `@eval` の `literal` / `passthrough` / `strategy='manual'` を付けられるようにした (#694)。Optional / List は全体を 1 つの値として変換 hook へ渡し、`passthrough` は scalar の mapped node だけを評価する。[意味](docs/evaluation-strategies.md#nested-capture-owners)。

- `@nestedCaptures` の capture で、Optional / List を選択肢に持つ choice を使えるようにした (#693)。値は `NestedValue` の `Optional` / `List` variant になる。[契約](docs/nested-mixed-values.md#container-を選択肢に持つ-choice693)。
- `check --target java` を Java-host と native Rust の CLI に追加 (#1068)。Java の生成 CLI がその文法を受理するかを、生成物を書かずに同じ JSON・終了コードで答える。[契約](docs/portability-check.md#java-向け生成の検査1068)。
- Rust UBNF authoring LSP に未解決パーサーの FQN 修正候補、注釈の署名ヘルプ、文書全体のセマンティックトークンを追加した (#901)。

- Rust runtime に構築時の名前解決 `RuleNames` / `RuleNameError` を追加し、Java の Class/Supplier factory・lazy children・`ReferenceByNameParser`・`ReferenceParser` の移植経路を Java 6 経路・Rust 5 経路の共通 corpus（`conformance/parser-construction`）で固定した (#845)。[移植の契約](docs/rust-shared-grammar.md#java-parser構築からの移植845)。
- Rust の `RuleNames::share` は、規則本体の `Expr::Rule(index)` が rules の範囲外なら `RuleNameError::OutOfRange` で拒否する。別の table で作った参照が、parse 時に黙って choice の次の候補へ進むことがなくなる。共通 corpus に RootParserIndicator の範囲、名前参照の hit と root の cache、kind が null の key、入れ子の Chain/Choice の filter、LazyInstance の meta token を追加した (#845)。
- UBNF に名前付き汎用 semantic predicate `@predicate('name')` を追加 (issue #1006)。規則本体の成功候補の原文と code point 範囲に、呼出し側が登録した純粋条件を適用する。`false` は rollback して次の候補へ進み、未登録・callback 例外/`Err`/unwind panic・投影 source は `predicate_missing` / `predicate_error` / `predicate_source` の明示診断になる。Java は `SemanticPredicateBindings` と生成 mapper の `parseWithPredicates` / `diagnoseWithPredicates`、Rust は `semantic_predicates::Bindings` と生成 `parse_tree_detailed_with_semantic_predicates`。`@root` / `@mapping` / `@doc` 以外の規則注釈や `@namePredicate` との併用は `E-PREDICATE-COMBINATION` で拒否する。述語を使わない grammar の生成物は変わらない。Rust の低水準 Classic 入口では、virtual 種別で何も収集しなかった collector の内部 source を公開 token と同じ生成 `""` として扱い、token 種別だけから由来を推定しない（入力由来の空 virtual token は候補になる）。これに伴い同じ入口の `@f` / `capture_owned` の一部の判定が Java に揃う。残る owned capture の差は #1023。性能は未測定。[契約・制限](docs/semantic-predicates.md)。
- cut とラベル付き失敗を Java/Rust runtime および UBNF の `COMMIT` / `LABEL` / `CATCH` に追加 (PR #707、#710、issue #700)。確定エラーは recovery 境界へ、ラベル付き失敗は指定した CATCH へ伝わる。[契約](docs/cut-and-labeled-failures.md)。
- 一階の引数付き規則を両 frontend で生成前に単相化し、`F(=x, y)` の値渡し引数を `CAPTURE_SCOPE` / `CAPTURE` / `SAME_AS` へ展開する (PR #708、#711、issue #701、#704)。[引数付き規則](docs/parameterized-rules.md)、[値渡し](docs/call-by-value-arguments.md)。
- FIRST 集合と外側の文脈による cut 位置の lint、規則単位で opt-in する `@autoCommit` を追加。文法全体の `@whitespace: javaStyle` にも対応する (PR #724、#731、issue #702、#728)。対象外の警告は lint API から取得する。[条件と制限](docs/auto-commit.md)。
- `@autoCommit` を global `@comment: { line: '//' }` に対応させた (#745)。javaStyle 併記は従来と同じ開始集合、comment 単独・none 併記は `/` だけを trivia の開始として解析する。改行終端の先読みと COMMIT の消費位置を区別し、Java・両 Rust host で挿入・警告・受理集合・確定エラー位置を共通 corpus と差分 fuzz で検証する。対象外の comment 設定・規則 trivia は具体的な `W-AUTO-COMMIT-SKIPPED` reason を返す。[証明と制限](docs/auto-commit.md#行コメントのある文法745)。
- DETAILED 診断の最終エラーに、外側からの規則名・開始 CP を保持する rule stack を追加 (PR #723、issue #703)。Java/Rust runtime API と両 LSP の `relatedInformation` / `data.ruleStack` で取得できる。[契約](docs/rule-stack-diagnostics.md)。
- seed 付き文法・入力生成、差分比較、失敗例の縮小と corpus 化による property-based テストを追加 (PR #709、issue #705)。Java/Rust の受理・cursor・CST・AST・診断と設定間の不変条件、両 host の Rust 生成物を検証する。[seed の再現手順](docs/property-based-testing.md)。
- Java 公開 parser API の基準 revision 付き [全API対応表](docs/java-api-rust-parity.md)、JDK 構文木による型・static API の列挙と更新漏れ検査、Rust の利用経路・共通検証の不足を追跡する子 issue を追加 (#716)。runtime の挙動は変更しない。
- 行頭・source先頭・行終端の4公開parserとRust公開API移植例を独立corpusで共通検証し、Classic token kind・invert・両cursor・CST・診断・rollbackを固定。EmptyLine / WildCardLine の反復合成に残る差は #846 依存として明記 (#848)。Java の FIRST 除外の欠陥は #861 で修正し、全診断モードを共通期待値で検証する。
- 全API対応表の行を指す根拠に anchor（行頭の宣言文字列、必要なら宣言 scope）を持たせ、参照先の行の挿入・削除・宣言の改名でずれた根拠を検査で拒否する (#859)。`--remap` は anchor が一意に決まる行へ行番号だけを付け替え、見つからない・曖昧・形式不正の根拠があるか、付け替え後の検査（schema・公開 API の一致を含む）が一つでも失敗すれば JSON も Markdown も書き換えない。441 宣言の判定と根拠は変えない。
- Rust token DAP で detached generated token の本文を保持し、原文のゼロ幅 anchor で停止・breakpoint・変数表示できるようにした (#863)。Java は既存表示を維持し、原文 CP 範囲を明示する `tokenSourceSpan` hook を追加。Rust `Step` の手組みは `generated_text: None` を追加し、生成 DAP は両 host とも再生成する。[契約と共通 fixture](docs/token-trace.md#generated-token-の本文と原文-anchor863)。
- Rust token DAP が連結 source（`Projected`）の consumed terminal を保持した本文と論理 CP 範囲で表示するようにした (#889)。Java の既存表示・位置・停止順を共通 stdio fixture で固定し、custom terminal 用の明示 `add_traced_token_node` を追加。手組み `Step` は `projected_text: None` を追加し、生成 DAP は両 host とも再生成する。[契約](docs/token-trace.md#projected-token-の本文と論理-cp-範囲889)。
- Rust token DAP は Projected token の論理終端が原文末尾を越えても停止・変数表示を継続し、その step の `stackTrace` だけを Java と同じ失敗応答にする (#892)。範囲を切り詰めず、失敗後の next / continue / breakpoint と終了後の runtimeMode も共通 stdio で検証する。
- Rust DAP は CRLF 内部の token を保持し、Java と同じ位置変換 request だけを失敗させる (#899 / #900)。Classic / Generated / Projected の失敗応答を message・文字列 body の型と先頭行まで共通 stdio で検証し、JVM 固有の診断詳細の差を明記した。
- PBT に値引数・owned capture・先読み・memo、コメント後の frontier / rule stack、autoCommit の nullable / raising 検査、COMMIT / LABEL / CATCH の小さな組み合わせを追加 (#770)。独立した生成モードで既存 seed 列を保ち、Java/Rust の既存 oracle と手数上限で比較する。構文の出現・受理と失敗・memo 再生を検査する。
- Rust の `CI`、transactional `NonOrdered`、Java の明示 PEG assertion `PegLookahead` を追加 (PR #534、#551、#560)。[CI](spec-corpus/case-insensitive/README.md)、[NonOrdered](docs/nonordered-runtime.md)、[PEG assertion](docs/peg-assertions.md)。
- Rust の一般 parser / custom parser に4種の Classic token kind・invert・stopper を伝播し、Tiny の CodeStart / CodeEnd / LongCodeBlock へ接続した (PR #576、#608)。[token mode](docs/classic-token-propagation.md)、[Tiny](docs/tiny-classic-modes.md)。
- Java/Rust に原文を所有する capture / replay / scope と、一般 UBNF の `CAPTURE` / `SAME_AS` / `CAPTURE_SCOPE` を追加 (PR #603、#641)。明示的な Value / Optional / List 境界の immutable snapshot も取得できる (PR #620)。[owned capture](docs/owned-capture-replay.md)、[UBNF](docs/general-owned-capture-syntax.md)、[境界 snapshot](docs/nested-capture-boundaries.md)。
- 規則単位の `@nestedCaptures` による再帰型 Optional / List の生成を追加。text / i32 / mapped node / enum、共有 mapping と family accessor、owned capture との合成、separated list を扱う (PR #627、#638、#643、#648、#654)。[型と対応範囲](docs/typed-nested-captures.md)、[mapped 葉](docs/nested-mapped-leaves.md)、[共有 field](docs/nested-shared-fields.md)、[separated](docs/nested-separated-captures.md)。
- nested capture 内の混在 text / i32 / node / enum、浅い `@typeof` 比較、非再帰の透過 alias 経由の container を追加 (PR #659、#666、#699)。循環 helper や nested 所有規則自身の `@eval` 等は引き続き拒否する (PR #698)。[混在値](docs/nested-mixed-values.md)、[型比較](docs/nested-typeof.md)、[対応範囲表](docs/typed-nested-captures.md#nested-の対応範囲と拡張先)。
- Rust の typed enum / 混在 enum、`@commonField` family view、`@eval` 自動評価、mapping 時の `@typeof` を Java と共通の契約へ揃えた (PR #557、#563、#570、#575、#577、#584)。[enum](docs/enum-values.md)、[共通 field](docs/common-fields.md)、[評価](docs/evaluation-strategies.md)、[型制約](docs/typeof-constraints.md)。
- 再帰する透過 helper の値投影、Rust の preferred AST snapshot、具体 AST family と結合演算子の投影を追加 (PR #594、#595、#597、#605)。左結合の固定 literal および1段の Optional / Repeat delimiter にも対応する (PR #678、#681)。[再帰 helper](docs/recursive-helpers.md)、[preferred](docs/preferred-ast-snapshots.md)、[family](docs/family-projection.md)、[結合演算子](docs/associative-projection.md)。
- Java/Rust の上限付き snapshot cache、Rust の pure success / Classic token mode の memo 再生、rollback に対応する state version 付き failure memo を追加 (PR #565、#633、#640、#647)。Rust の pure success memo 再生は既定 OFF で、`ParseOptions::with_memoization(Memoization::SafeFailures)` を指定した opt-in。外部 callback を含む文法は既定で snapshot cache の対象外 (issue #613)。編集は全再解析し、unsafe callback や stateful success の暗黙再利用は行わない。[snapshot cache](docs/incremental-cache.md)、[pure success](docs/pure-success-memo.md)、[Classic](docs/classic-memo.md)、[state version](docs/stateful-failure-memo.md)。
- Java/Rust LSP の full semantic-token provider と、TinyCalc / `unlaxer init` 拡張での Java/Rust stdio backend 選択を追加 (PR #550、#556)。[semantic tokens](docs/classic-rust-lsp.md)、[起動・再設定](docs/rust-vscode-launch.md)。
- JVM 不要の Rust UBNF authoring server と VSIX の明示選択を追加。Java 基準の capability/request 表、実 stdio 共通 fixture、import/package 境界を固定し、第一段は診断の一部・hover・completion を提供する (#864)。残る診断/profile は #885、navigation・編集支援・packageSource・native 配布は #886。[対応範囲](docs/ubnf-authoring-lsp.md)。
- Rust UBNF authoring server に root・mapping・参照・左再帰などの validator 診断を接続し、同一/減少 version の Full change を Java と一致させた。76文法の全診断 JSON・VSIX 表示を照合する（#885、意味解析/classpath #893・syntax/module #894・profile #895 は継続）。
- native UBNF authoring LSP の grammar ヘッダー失敗を、通常 parser を変更しない専用 recognizer で追跡する。最遠位置・期待集合・全 data と stack/relatedInformation の不在を手書き29件の診断全JSONで Java に揃えた（#1024 の段階実装）。本文診断は #1048、import先本文は #1049、一般的な hover 構文認識は #1050 に残る。
- Rust UBNF authoring の根の syntax 診断 data、成功 grammar prefix の fallback hover、module URI/最終link失敗の全文と位置を Java に揃え、共通85ケースで検証した。深い構文の最遠失敗・期待集合とimport先parse診断は #1024 に残す（Refs #894）。
- Rust UBNF authoring に Java の AST binding に基づく定義/参照・rename・outline/folding・linked editing と検証済み package source 表示を追加。共通実 stdio 39件と両 backend の packaged VSIX で位置・拒否・readonly 境界を検証する（#886 第一単位、残る編集支援 #901・入力域/platform #902）。
- Rust UBNF authoring の initialize options・`unlaxer/configure`・experimental profile / languageQueryConsumer metadata を Java 基準へ揃えた。失敗時の設定保持、診断 gate、文書保持、同一/減少 version・range 付き Full change、未オープン URI への Full change、document version の型、package snapshot の寿命を実 stdio 共通62件で検証する (#895)。
- Java / Rust（native・Java-host）の既知差・未対応・条件付き skip を issue へ結ぶ [台帳](docs/parity-ledger.md) と JSON、host 別 corpus（JSON・JSON Lines・TSV・CSV・YAML、host 列の行）とテスト内の無条件 skip・差分表・除外集合の登録漏れ、文書の不一致を検出する既存 CI の検査を追加 (#771)。
- Rust に Java の任意 terminator 付き反復（`ChildOccursWithTerminator`・`Lazy*`・`Optional` / `ZeroOrOne` / `Repeat#newWithTerminator`・`WildCardStringTerminatorParser` の全 overload）に対応する `Expr::repeat_java_until(terminator, min, max)` を追加 (#846)。terminator を body より前に consumed・非反転で試し、consumed 系の親でだけ commit・matchOnly 系では rollback する。Java で CollectingParser になる terminator（Chain / Choice / Occurs 系に加え Commit・Label・伝播 wrapper・Not・PegLookahead）は Java と同じく commit でもう一度包む。4 token kind・invert・両 cursor・原 token と CST・失敗位置・raised failure・token trace の葉・capture / user state・資源失敗の復元を独立 corpus で両言語比較する。ParserWrapper / ParserHolder / MappedSingleCharacterParserHolder は既存の公開 API（既定形は `p.stop_consume().stop_invert()`）で写せることを、Java の実クラスと共通 fixture で確かめた。新しい式は memo / snapshot cache の対象にしない。[移植表と契約](conformance/terminated-repeat/README.md)。
- Rust に Java `FirstSets.of` / `FirstSet` に対応する公開 FIRST 照会 `FirstSets::of(&grammar)`（`rule(id)` / `expression(&expr)`）と `FirstSet`（定数・`of_code_points`・`union` / `union_starts`・`may_start_with` / `may_start`・Java と同じ書式の `Display`）を追加 (#853 の first-predictors)。parser と同じ不動点を呼出し時だけ計算した所有 snapshot を返し、parser は読まない。照会は custom parser / predicate を実行しない。Java 実測の toString・flag・全 ASCII と非 BMP を含む非 ASCII の `may_start` を共通 corpus で両言語照合し、各行の Java parser と Rust 式が同じ primitive であることは、受理と消費 code point 数の共通表（`accepts.tsv`）で両言語が実測照合する。同じ primitive の精度だけの差（EOF assertion・空の語・文字クラスの非 ASCII・Classic / PEG の否定先読み・ignoreCase 語・空 Chain/Choice）は host 別行に固定した。照会には資源上限がある。入れ子の深さは parser の実行上限と同じ 1,024、node 数は Java と同じ 100,000、不動点は Java と同じ 1,000 round まで。これを超えると、stack overflow で abort したり時間が際限なく伸びたりする代わりに、全 rule（`expression` はその式）を `UNKNOWN` にする。rule 数と `None` の境界は変わらない。parser の内部の表には上限を掛けていない。[対応表と契約](conformance/first-sets/README.md)。
- Rust に Java の `MatchedTokenParser`（過去に一致した token を変換して再照合する）に対応する `ParseContext::parse_matched_token` / `matched_tokens` / `with_token_frame` と、`Slicer` に対応する `matched_tokens::Slicer` を追加 (#852)。
- Rust に、規則のタグと縮約した CST（`unlaxer_runtime::cst` の `RuleTags`・`Tree::ast_view`・`Tree::reduced_ast`・`Tree::reduced`）と、解析した CST を調べて受理を決める `ParseContext::parse_where` を追加 (#851)。Java の `NotASTNode` / `TagWrapper`、`TagBasedReducer` / `MetaFunctionTokenReducer`、`PredicateAnyMatchForParsedParser` に対応する。[タグと縮約した CST](docs/cst-tags.md)。

### Fixed

- 生成した Rust parser の全入力診断で、`EMPTY` や `LOOKAHEAD` が matched cursor を進めた後の位置を Java に揃えた (#1118)。入力が余ったときの farthest は、記録済みの最遠の失敗を使う（失敗がなければ従来どおり先読みの到達）。空白を読む文法では、先読みの後ろで失敗した構文位置も Java と同じになる（例: javaStyle の `'a' LOOKAHEAD('xyz') 'x' 'q'` に `axyz` は CP2 から CP4）。受理と AST は変わらない。[位置の規則](docs/prior-matched-diagnostics.md#入力の余りと-trivia-の失敗位置1118)。
- `@tokenStream: enabled` と `@lexicalContext` の文法で、`token E = EMPTY` が Rust だけ次の 1 文字を matched cursor で先読みしていた (#1111)。Java と同じく何も読まない空一致にした。どちらも使わない文法の `EMPTY` は変わらない。[意味](docs/token-stream.md#対応する-profile)。
- Java の `PredicateAnyMatchForParsedParser` が条件に合わないときに位置と token を戻さない欠陥、parser の配下の探索（`addTagRecurciveChildrenOnly` など）と token の縮約が再帰する文法で `StackOverflowError` になる欠陥、`TokenPredicators` の前後・包含の判定が部分 source の中の位置を比べる欠陥を直した (#851)。
- Java の `Slicer` が負の添字を UTF-16 の長さで数え、非BMP の文字を含む word で位置がずれる欠陥、token の predicate で作った `MatchedTokenParser` の `slice` / `effect` が `NullPointerException` になる欠陥、`OldMatchedTokenParser` が rollback 済みの token を使い続ける欠陥を直した。再照合する token がない失敗も、Java / Rust とも cursor の位置で報告する (#852)。
- Rust で、種別を直接指定する入口（`parse_with_token_mode` / `parse_token`）が成功した後も `rule_stack()` が途中の失敗を返す欠陥を直した (#716)。
- Rust の返却 source の残差を Java に揃えた (#1023)。値境界・規則・`@f` は、host が返した投影（空を含む）と別種別の token を捨てず、Classic では呼び出し側の種別の collector になる。別種別の子だけを包む `@f` も field を CST に残す。token trace も値境界と `@f` を collector として記録する。Java 実測の共通表 `conformance/collector-source/boundary-token*.tsv`・`boundary-kinds.tsv`（2922 行）を両言語で照合する。
- Rust の深い文法で、LongestChoice（debug・release）、debug の Repeat の入れ子、Auto/memo 判定の補助再帰が、深さの資源エラーより先に 2 MiB の stack を使い切って abort していたのを直した (#1028)。LongestChoice の勝者を heap に移して再帰経路の frame を縮め（debug 4224→656 B）、Repeat の状態を helper に分け（debug 832→352 B）、補助の再帰は 256 段を超える部分木だけ heap の stack で同じ順序・短絡のまま走査する。active な expression が 1024 個までは受理し、1025 個から既存の資源エラーになる。元から受理・資源エラー・構文エラーで終わっていた結果は変わらない。確保は LongestChoice の評価で成功した候補があるときだけ +1 回。性能は未測定。
- Rust の FIRST 候補除外（deferred 診断の既定）で、深い文法の FIRST 集合の走査が `expression nesting below 1024` の資源エラーより先に stack overflow で abort する問題を修正した (#1027)。走査は解析がその位置から入れ子にできる段数（1024 − 現在の入れ子）で打ち切り、超えた候補は `UNKNOWN`（除外しない）として評価に回すので、除外 off と同じ資源エラーになる。浅い文法の FIRST 集合と解析結果は変わらない。入れ子 1024 の境界で除外が資源エラーを隠していた差（除外 on だけ受理）も、除外 off・Detailed と同じ資源エラーに揃う。Optional・Choice・Sequence・nullable 列・Repeat・TriviaScope・Capture・先読み・未到達 rule・入れ子 grammar を、深さ 1200/1500/2000（と 10000）× 診断 × memo × 除外 on/off/audit で専用の子 process（2 MiB）で検証する。Java は変えていない。`FirstSets` は非再帰の不動点で、対応する Optional・Choice・Chain・nullable Chain・ZeroOrMore・MatchOnly の同じ深さの graph を、除外 on/off とも `ParseLimitException` で返す（1 MiB と 2 MiB の thread で実測）。
- Rust の低水準 Classic 入口で、本体が規則参照だけの規則（手書きの `Rule { expression: Expr::Rule(n) }`。Java の 1 要素 `LazyChain`）が、内側の規則が返した source（選んだ子や生成 text）ではなく自身の収集を返すよう修正した。`capture_owned`・述語の候補・`InputCaptureBoundary`・`@f` が、本体が `Sequence[規則参照]` の規則と同じ値になる。UBNF の生成 grammar はこの形を `Sequence[Rule]` にするので届かない。Java 実測の共通表 420 行を両言語で照合する（#1023。生成 anchor と virtual `Chain[生成 "g"]` の収集 text の差は #1023 に残る）。
- Rust の低水準 Classic 入口で、virtual 種別の規則のうち本体が `Choice` のもの（Java `LazyChoice`）が、選んだ子の source を返すよう修正した。入力由来の子は、入力 capture 境界（`InputCaptureBoundary`）と `@f` で受理される。本体が規則参照だけの規則は、Java の 1 要素 `LazyChain` と同じく自身の収集を返す。Java 実測の共通表 624 行を両言語で照合する（#1023 の C の境界部分）。
- Rust の低水準 Classic 入口（`parse_with_token_mode`）の `capture_owned` が、token 種別と空 span から生成を推定せず、子が返した token の由来を記録するよう修正した。入力由来の空 virtual token と token を返さない PEG 成功（それを選んだ `Choice` / 生成規則を含む）は、Java `NamedCapture` と同じ子の後の cursor 位置の入力になる。Java 実測の共通表 516 行を両言語で照合する（#1023 の C の owned 部分。virtual 規則越しの入力 capture 境界と生成 anchor の差は #1023 に残る）。
- Java の supplier で作る子の list（`new Parsers(Supplier...)`・`new Parsers(Class...)`）が、途中の supplier の失敗後に、それまでに作った子だけを完成した list として返し、grammar を黙って変えていた欠陥を直した (#1014)。supplier の結果はローカルの list に集め、全部が返ってから一度だけ公開する。例外・`Error` の後は何も公開せず、次のアクセスで全 supplier を宣言順に呼び直す。supplier の中から同じ `Parsers` を読むと `IllegalStateException` になる（修正前は作りかけの子が見えていた）。null の子は従来どおり公開する。library と生成器は呼び出しごとに新しい `Parsers` を返すので、影響を受けるのは同じ `Parsers` を持ち続ける利用者 code。Rust はローカルの `Vec` を `OnceLock` に入れる形で、同じ fixture（construction.tsv の `lazy-children-*`、shared-graph.tsv の lazy-children first use）を両言語で照合する。
- Java の共有 parser graph を別々の `ParseContext` から同時に解析しても、遅延 cache が安全に公開されるようにした (#1007)。`ReferenceParser`・`MatchedChoiceParser`・`MatchedNonOrderedParser` は「解決済み flag と値」を不変の `Optional` 1 本にまとめ、`AbstractParser.getRoot()` は field を一度だけ読む。`AbstractParser.parserByName` と `ParserFactoryByClass` の初期化 map は `ConcurrentHashMap` にした。解決中の lock は持たず、初回の同時解決は各 thread が同じ結果を計算して公開する。同じ context の同時利用と、解析中の graph の変更は対象外。`computedInvertMatch`（TokenPrinter の `(inverted)` 表示）は直前の呼び出しの値で、token の性質ではないと明記した。共通 fixture `conformance/parser-construction/shared-graph.tsv` と cases.tsv を、Java・Rust の両方で 8 thread × 40 round 実行する。`AbstractParser.parse` を継承する利用者の parser が委譲先を初回に作る `getParser()` も、一度だけ作って子に足してから volatile で公開するようにした。修正前は、初回が重なると委譲先が複数作られて子に重複し、別 thread の走査が `ConcurrentModificationException` になり、親の設定前の委譲先を別 thread が解析して root を誤ることがあった。作成中の別 context は monitor で待ち、作成の例外は何も公開しない。子の追加は `Parsers` の list を差し替えて行う。委譲先の部分木の名前は作るまで検索に見えないので、凍結する graph は共有前に `getParser()` を呼ぶ（`docs/rust-shared-grammar.md`）。Rust では委譲先を grammar の外の `OnceLock` に置いて同じ fixture を実行する。
- Java の `ParserFactoryByClass.ClassAndKind(Class).kind()` が `NullPointerException` ではなく空の `Optional` を返し、`HasChildrenParser.newWithoutRecursive` が入れ子の子を自身の複製に置き換えずに各 combinator の型のまま一致した子孫だけを除くよう修正した。`ParserNameContext` は複数の親から届く同一 parser を重複にしない（別 parser の同名は従来どおり `IllegalStateException`）(#845)。
- 生成 Rust parser の token trace と token DAP が、中身がすべて除かれた Optional・反復・選択・グループ・規則を、Java と同じく leaf（step）にするよう修正した (#1135)。custom callback が virtual の Token だけを読む場合のほか、`[ 先読み ]` のような UBNF だけの文法でも起きていた。該当する文法では step の数と trace の件数が増える。`X{0,n}` の0回の label は、Java と同じ `Repeat` になる。
- 生成 Java の DAP・LSP・Mapper が、入力を末尾まで読んだかを root Token の本文の長さではなく consumed cursor で判定するよう修正した (#1133)。Java の collector が除く Token（virtual など）を custom callback が読む入力を、Rust と同じく受理する。ほかの文法では受理も `Parse error at offset N` も変わらない。生成 Mapper の内部 helper `consumedLengthCompat` の引数が変わるので、再生成すると生成物に差分が出る。
- 生成 Rust parser の custom callback が認識した leaf のうち、Java の collector が除くもの（match-only・virtual の leaf、callback が返さない node の leaf）を、token trace と予算から外した (#1076)。予算に収まる trace が token DAP で `Error::Limit` になる、または Java に無い leaf が trace に残る不具合だった。
- Rust の token trace 予算が、Classic collector が後で除く leaf（consumed 親の下の match-only token、virtual 親の下の `stop_consume` 終端など）まで数え、最終 trace が予算内でも `Error::Limit` を残していた不具合を修正した (#866)。最終 trace に残る leaf だけを件数・UTF-8 bytes に数え、本当に超えた場合は従来どおり Limit とする。受理・cursor・CST・capture・state、hard ceiling、generated text の複製前の検査、既定 OFF は変えない。Java の実 leaf を基準とする共通 corpus と、Rust の n-1/n/n+1・DAP protocol で検証する。AST value node 直下の custom callback の leaf は value node の kind が決まった時点で判定し、除かれる区間の leaf だけで生じた Limit は戻す。callback が認識したが返さない terminal の leaf は、collector が除くまで数える（Rust 側の保守的な境界）。[上限と collector の scope](docs/token-trace.md#上限custom-parsermemo)。
- 名前付き parser の Usage001 サンプルで class 参照する型を公開し、Java/Rust 共通の prefix 回帰を通常テストへ追加する（#1009）。
- package JSON の Java/Rust conformance を、全481ケースの期待値・生成物・通信・lock/cache 検査を保ったまま既存の1 JVM hostへ集約する。代表5ケースは Java CLI をプロセスとして起動し直し、exit・stderr 全文・生成物が集約版と一致することも照合する。高負荷時に両 shard が50分で打ち切られた実測から、既存2 shard の job 上限を75分へ見直す（#1035）。
- 学習シナリオの Java/Rust/browser wasm conformance の外部プロセス待機を共通の既定300秒と system property `unlaxer.conformance.processTimeoutSeconds` に変更し、高負荷 runner の固定60秒による失敗を抑える。timeout 時は stdout/stderr の末尾8 KiBを失敗メッセージに残し、子の cargo/rustc も終了する（#1034）。
- CI の全 job で build・テストの一時領域を `runner.temp` に統一し、Surefire と子 JVM にも明示的に渡して共有ホストの `/tmp` 枯渇を避ける。標準エラー出力とローカル実行時の OS 既定値は維持する（#1045）。
- Java `MatchedTokenParser` の空の slice/effect（偶数語の空 pivot、1文字語の空の前半）を入力位置の幅0一致に戻し（反転時は失敗、`WordParser("")` の不一致は維持）、context 全体に残って rollback 済み・前回の候補を使い続けていた候補 cache を撤去した。Usage003 Palindrome の5 recipe を既定 surefire と Rust の owned capture adapter から共通 fixture（再利用・外側失敗後の再試行・非BMP拒否を含む）で検証する（#1017）。
- XML tag の Usage002_02/03/04 サンプルで class 参照する型を公開し、元 sample と Java/Rust 共通の 70 入力 fixture（02 の名前非比較・03/04 の既出名照合・owned replay 版）を通常テストへ追加する。03/04 の Rust adapter は Java MatchedTokenParser の候補順（transaction stack 順、空要素名を含む）を close のたびに現在の capture から組み直し、#1017 の修正後の Java と同じく古い候補一覧を再利用しない。完了した要素の token が現在の stack に残っていれば候補に含め、rollback された選択肢の token は含めない。前方一致する名前の入れ子 close も共通期待値で照合し、候補の取り直しは 15 入力の共通 fixture（retry と同じ instance の連続使用）で固定する（#1016）。
- Java の Choice / PredictiveChoice は候補の開始時に適用される matched cursor の reset を先読み判定にも反映する。診断方針による受理差と nullable 候補の誤選択を修正し、Java/Rust の共通入力で検証した (#861)。
- Rust native の名前述語を宣言・body lowering より先に検証し、対象の宣言不正と重なる共通61入力（rootあり/なし）で Java validator / Java-host と同じ名前述語コードを先頭に返すことを確認。一般の profile / schema 検証フェーズの差は #917 で継続する。capture / kind の検証を全規則で終えてから snapshot version の整合性を調べる (#858)。

- Rust の `@f` が Java の LazyChain と同じく子の評価前に matched cursor の reset を解除し、`@f` が失敗して rollback したあともその解除を残すよう修正し、MatchOnly + reset=true の繰り返しを包む CAPTURE の受理・cursor・原文を Java に揃えた (#762)。
- Java / Rust の local import を通常ファイル・64 MiB以下に制限し、stat後の増大も上限＋1バイトで打ち切る。デバイス・FIFO・socket・directory・過大ファイルは同じ `E-MODULE` で拒否し、両 authoring stdio server の後続応答と CLI を共通fixtureで検証 (#890)。
- Java / Rust の package manifest/lock を8 MiBの有限読取りと対象別の共通診断・検査順に揃え、Javaには開いたchannelのseek/size検査を追加した。不正なUTF-8は両版とも `invalid JSON` にする。共通stdio・3 CLIのfixtureで通常時の拒否と後続応答を検証する (#908)。Javaのstat後の差替え競合（nonblocking open と完全なhandle型判定）は #907 / #911 に残す。
- authoring stdio の適合検証で server の予期しない終了・応答 timeout に backend、fixture、直前のメソッド、終了コード・signal、安全化した stderr 末尾を添える。stderr を継続読取りし、テスト JVM の heap を 8 GiB に制限、64 MiB 境界の stdio 検証後は CLI 起動前に server を解放してメモリの重複を抑える (#995)。local import の受理・診断・64 MiB 上限と既存の待ち時間は変えない。
- Rust UBNF authoring の JSON-RPC params エラー・Gson document version 変換・診断通知の `version: 0`・未知/未実装 method の応答を Java 固定実装に揃えた。独立全 JSON の共通168ケースで再試行と失敗時の状態保持を検証する (#994)。
- Rust UBNF authoring の JSON-RPC reader / InitializeParams DTO と型付き request、null id、生の数値 overflow を固定 Java に揃えた。didChange の contentChanges の不正 DTO も通知ごと破棄する。全6キー順・重複・positional arity・Integer 外の id と Java reader の無応答は恒久差の理由を明記し、両実 stdio の558ケースで再試行・旧設定/文書保持を検証する (#1001)。
- Rust UBNF authoring の position と version の Gson Integer 変換を共有し、他の authoring request DTO・workDoneToken・ClientCapabilities を機械生成型表で検査する。didChange の scalar text を Gson String として受理し、失敗時の状態保持と method 別の負位置・null DTO 欄を実 stdio の916ケースで照合する（#1005）。
- Rust UBNF authoring の didOpen scalar text と通知4種の scalar uri を共有 Gson String 変換で受理し、数値の原表記を保持する。index offset の32 bit wrapping と負位置の候補選択を Java に揃え、既存 JSON-RPC suite の951ケースで数値表記・UTF-16/CRLF・未終端 token 規則の字句判定・int 境界を照合する（#1033）。
- UBNF authoring LSP の ClientCapabilities enum 全21欄を sources JAR 由来の整数/文字列 reader に分け、params-before-method の小数・巨大数を Java と同じく受理する。遅延変換の scale 検査は stream 経路に掛けず、1024字以上の数値 token（Gson の unquoted STRING）と request DTO の整数 enum も同じ経路判定で受理する。Java reader の無応答には native の決定的 `-32700` を維持する恒久差を記録した。独立 raw oracle・全6キー順・Gson scale と数値長の境界・状態保持を既存 jsonrpc 4104件で検証する (#1031)。
- Rust UBNF authoring LSP で position、version、通常 request の Integer DTO の遅延変換を Gson に揃える。小数の切り捨て・32 bit 折返し、数値文字列、scale と数値 token 長の境界を区別し、変換後の定義位置や通知後の文書を含む実 stdio の4231ケースで検証する（#1052）。
- Java / Rust の cache artifact と明示 `local:` 依存を既存の通常ファイル・8 MiB bounded reader に接続し、FIFO・device・directory・過大・欠落の診断と検査順を共通化した。cache の既存 missing artifact 表示と raw hash を維持し、両 stdio・3 CLI・両 deps resolve の有限応答を検証する（Java の差替え競合は Refs #911）(#913)。
- package artifact の不正 UTF-8 を Java の既存診断 `E-PACKAGE: invalid UTF-8 artifact` に統一した。Rust は JSON 解析前に strict UTF-8 を検査し、cache の raw hash 不一致を先に報告する。共通29件で両 stdio・3 CLI・両 deps resolve を検証する (#919)。
- 明示 `local:` 依存のパスを Java の字句正規化規則に統一し、Rust の `..`・末尾 `/`・symlink と推移的依存の取得先を揃えた。NUL を含むパスは両版とも既存の `E-PACKAGE: cannot read local artifact` で拒否し、共通30件で両 deps resolve の lock/cache bytes と失敗時の不変性を検証する（単独サロゲートの JSON 拒否差は #926 に残る）(#921)。
- Java / Rust の grammar・manifest の基準を絶対・字句正規化したパスの親に統一し、deps inspect・package Playground・generate/check・authoring LSP の symlink / `..` による参照先の差を修正した。共通14形を両実 CLI・stdio・file API で検証する (#928)。
- package JSON の先頭 UTF-8 BOM を Java と同じく1つだけ受理し、Rust の単独サロゲート escape を local source・ID/version/lock 等の既存診断へ接続した。raw hash と Java の受理集合を維持し、共通127件で両 stdio・3 CLI・両 deps resolve を検証する。artifact file/entry/本文と HTTPS source の残差は #939 に分離する (#914, #926)。
- Rust の package JSON（manifest / lock / artifact）の検査・走査を Java の記述順に揃え、複数不正 member の最初の診断と重複 key の扱いを統一した。package 専用の入力表現で実装し、lock/cache の出力 bytes と workspace の JSON feature は維持する (#942)。
- HTTPS package の credentials JSON を既存 reader で読み、BOM・不正 JSON・空白・非 object・単独サロゲートの受理と診断を Java（Gson STRICT）に揃えた。CA/token の検査順と秘密値を出さない境界を共通 fixture で検証する (#943)。
- Unix の HTTPS credentials の既定場所を passwd home に揃え、空の override を Java と同じ作業ディレクトリ、末尾の `/` を除いた場所として扱う。JDK21 と同じく2バイト未満の passwd home は `HOME` へ fallback する。26形を両 resolve・3 CLI・snapshot 有無で検証し、JDK17/21 の passwd fallback 差は #964 に分離した (#958)。
- Unix credentials の例外 fallback の互換対象を JDK21 に確定した。不在・エラー・空 passwd home × HOME の9組合せを成功/不正 credentials・snapshot 有無で固定し、JDK17 の意図した差も CI で skip せず実行する。既存 native の選択と Java 製品コードは維持する (#964)。
- CLI の非 UTF-8 ロケール・生バイト名による JVM パス変換の限界を native の意図した恒久差として固定した。JDK17/21 と native の共通 fixture で host 別の診断・出力先と UTF-8 本文/生成 bytes、失敗時の lock/cache 不変を CI で検証する (#966)。
- HTTPS取得のTLS・接続・本文エラーとHTTP statusの診断をJavaに揃え、Rustも上限付き本文の完了後にstatusを判定する。8 MiBちょうどを受理し、要求していない101と本文を宣言した204をJavaと同じ取得失敗にする。redirect禁止・期限・認証境界を維持し、共通TLS fixtureで接続・本文の期限、失敗時のlock/cache不変と生成時の無通信を検証する。形の崩れた応答のframing差は#972で追跡する (#956)。
- ASCII HTTPS package URL の構文・host/port 検査を既存の Java URI parser 移植で統一し、path の角括弧・不正 port・hostname label・percent authority の拒否を通信前に揃えた。先頭0の IPv4 octet は Java と同じ10進 literal へ接続し、16文字以上の数字 host・末尾 dot・63文字超の label は接続前に取得失敗とする。全長65535 bytes以上の差は#977で追跡する。直接/推移的依存と snapshot 有無を共通 fixture で検証し、Unicode URL の既存挙動と非 scalar URL の送信禁止を維持する (#962)。
- Unicode HTTPS package URL の構文・診断を既存の Java URI 移植へ統一し、request target を Java HttpClient と同じ NFC・UTF-8 percent-encoding に揃えた。元の source/cache bytes と非 scalar URL の送信禁止を維持し、JDK17/21 の正規化データ版差を共通 fixture と文書で固定し、NFC で backtick になる U+1FEF の backend 拒否は #979 に分離する (#960)。
- HTTPS応答headerのnative上限を公称384 KiBへ揃え、CL+TE併記と未対応transfer codingを取得後に拒否する。JDK17/21のheader会計・ureqの128行制約・不正framingの恒久差を38形のhost別期待値として検証し（非200のCL+TE等はJavaと同じstatus診断）、成功時のraw lock/cacheと失敗時のsnapshot不変を維持する (#972)。
- native の HTTPS request target を ureq の公開 transport API で渡し、全長65535 bytes以上の URL と NFC で backtick になる U+1FEF を Java と同じ bytes で送れるようにした。TLS・framing・認証順は既存 backend に保ち、受信を止めた peer へ大きな target を送る場合も Java と同じく取得全体を20秒で打ち切る。JDK17/21 の直接/推移的依存と snapshot 有無を共通 fixture で検証する (#977、#979)。
- package JSON の空文書・非 object 最上位・深さの診断を Java（Gson 2.13.2 STRICT）に統一した。Rust は空文書を `expected object: document`、非 object と深さ256以上を `invalid JSON` とし、深さ255までを受理する。明示スタックと共通166件で BOM・snapshot・既存の記述順を検証する (#941)。
- package JSON の dependency・files/entry・lock の schema 診断を Java に揃えた。未使用の範囲外数値は表記のまま受理し、serde_json の feature 統合によらない数値・object 読取りと共通38件で検証する (#947)。
- package JSON の entry・files key/本文・HTTPS source に lossless な UTF-16 表現を導入し、Rust の JSON 先行拒否を Java の schema/path/URL 境界へ接続した。単独サロゲートを含む HTTPS source は JDK17/21 の `URI.create` を UTF-16 units 上へ移植した判定で検査し、置換した URL を作らず送信しない。未使用本文と resolve の raw bytes を維持し、実際に読む UBNF 本文の残差は #959、正常 Unicode URL の既存差は #960、ASCII URL の構文差は #962 で追跡する (#939)。
- native Rust CLI の入口 grammar / import 先の欠落・ディレクトリ・権限拒否で、終了コードと stderr 最終行を Java に揃えた。generate の import I/O と Playground の入口 I/O は4、check の既存 JSON は維持し、共通26形を実 CLI で照合する。native authoring LSP の local import `E-MODULE` message も Java と一致する (#932, #934)。
- native Rust CLI の出力先 I/O（`--check` の比較と既存生成物の読取り、書込み失敗、子 directory の書込み順を含む）・不正 UTF-8・Playground readiness の stderr を Java に統一した。実 CLI の LF/CRLF 共通 fixture で無出力と既存 check JSON を検証し、構文エラーの位置付き native 診断は意図した差として維持する (#937)。
- native Rust frontend の旧 REGEX 移行診断をファイル全体の構文解析後へ移し、余分なセミコロンや前後の構文エラーでは Java と同じ `P-SYNTAX` を選ぶようにした。旧宣言の実行拒否と CP 位置を維持し、入口/local import・LF/CRLF・非 BMP の共通 fixture で両 CLI を検証する (#949)。
- native UBNF frontend の名前空間参照を Java に揃え、`a .N`・`a. b.N` など連続しない接頭辞を移行診断より先に構文エラーにする。最後の名前の前の空白・コメント（`a. N`）は Java 同様に受理し、正常な import の生成物を維持する (#986)。
- native Rust の rule を含む local module の拒否診断に絶対元パスを付け、generate / deps inspect と authoring LSP の表示を Java に揃えた。入口・推移的 import、非 ASCII・非 BMP・空白パスと LF/CRLF を共通 fixture で検証し、check / Playground の P-MODULE は維持する (#988)。
- native Rust の複数 grammar・不正 module feature・network import の E-MODULE 拒否末尾へ対象パス/URLを付け、Java の全診断と揃えた。字句正規化・symlink 非解決・推移的 import、URL の元表記と通信前拒否を共通 CLI / authoring stdio fixture で固定した (#999)。
- native UBNF frontend の CHAR_RANGE・v2 escape・宣言的字句 range・重複 annotation 引数の値エラーを全体構文認識後へ保留し、後続構文不正を Java と同じく優先する。最初の値／移行診断を維持し、native 固有の入れ子上限後の走査は #996 に分離した (#983)。
- native UBNF は規則本体の AST 上限128段後も明示 stack で構文を認識し、後続の構文不正を旧 REGEX・値診断より優先する。Java の構文到達境界と frame 上限の残差、debug 2 MiB stack の10,000段を共通 fixture で検証し、AST の上限と正常入力の走査を維持する (#996)。
- native Rust の generate / Playground の出力先パスを Java に揃えた。成功 stdout は generate の末尾・連続 `/` を整理し、Playground は絶対・字句正規化したパスを表示する。不存在成分を含む `..`・`.` を含む作成先の失敗文、生成先の親の symlink の検査順と mode 444 の既存生成物の書込み失敗も一致させ、generate の symlink 祖先拒否は理由付きの意図した差として維持する。[移行案内](docs/migration-after-3.3.0.md) (#952)。
- native Rust の generate が既存生成物の mode を保持し、hard link と書込み不可 directory 内の書込み可能な既存ファイルは Java と同じその場書込みへ退避する。通常 rename の失敗時保護を維持し、退避時の部分書込みと所有者・ACL・xattr の保存境界を共通 fixture・台帳に明記した (#971)。
- native Rust の `playground --profile` で profile 自体と参照 grammar の入力 I/O を Java の終了4・パス・不正 UTF-8 の長さ表示へ揃えた。空・BOM・CRLF の形式エラーと正常な68生成ファイルも共通 fixture で検証し、参照 grammar の構文エラーは generate と同じ意図した差（位置付き native 診断）として固定する (#953)。
- native Rust の `playground` の5 option（grammar/profile/package/manifest/output）で空白だけの値を Java `String.isBlank` と同じ終了2へ揃えた。JDK17/21 共通の25文字を判定し、NBSP 等はパス・識別子として保持する。usage の実行ファイル名付き表示は意図した差として固定した (#974)。
- Rust の token-stream / lexical-context 文法の非空 literal の Classic 反転を Java の幅0 assertion に揃え、EOF・lexical goal・先読み後の cursor・CST・失敗位置を両 Rust host の共通 corpus で固定した (#768)。同じ区別により、これらの文法では Classic の非反転照合も lexical goal を通し、optional / repeat 内の literal の失敗で matched cursor を戻さず、token trace の label が `LexicalTokenParser` になる。Java の既存挙動は変更しない。
- 量指定子 `{n}` / `{n,m}` / `{n,}` の整数 overflow を Java / Java-host Rust / native Rust の検証・生成で `E-BOUNDED-OVERFLOW` と元ソース CP 範囲として報告し、公開済み AST の整数型 API を維持した。境界値・非 BMP・未使用/ゼロ回反復を共通 fixture で検証し、仕様 corpus の既知差を削除 (#783)。
- `@precedence` の level overflow を Java / Java-host Rust / native Rust 共通の `E-PRECEDENCE-OVERFLOW` と元ソース CP 範囲で診断し、逆順境界と量指定子 overflow が併存する場合の診断順・`E-BOUNDED-INVALID` を Java に揃えた。overflow した level は優先度の順序・結合性の比較から除き、Parser IR export と BNF 変換も sentinel を出力せず同じ診断で拒否する。共通 corpus で境界値・先頭ゼロ・長い数字列・入れ子・未使用ルールを検証 (#802)。
- UBNF の量指定子 `{n}` / `{n,m}` / `{n,}` 内の全トークン間で通常の空白・`//` 行コメントを許し、Java / Java-host Rust の受理を Rust native に揃えた (#818)。3.3.0 の Java が拒否していた `{2, 3}` を受理し、コメント中の数字やカンマを境界値に混入させない。数字の途中を分割する `{1 0}` は両 frontend とも引き続き拒否する。
- Rust preferred AST の合成 capture を CST metadata 専用の `Expr::MetadataCapture` に分離し、通常 parser・Java と Classic の成否・cursor・原文・AST が異なる問題を修正 (#788)。Java/Rust 両生成ホストに適用し、ユーザーの `@f` の原文検査と reset 契約 (#762) は維持する。
- Rust の `@f` が生成・投影原文を Choice／rule 経由や全入力解析で受理する問題を修正し、Java と同じ入力由来検査・失敗位置を保つ (#761)。
- CI の memo budget 適合性の証跡 gate が、libtest の進捗行（`test X ... `）と Rust の oracle の `BUDGET` 行が同じ行に混ざると 600 件を 599 件と数えて落ちる問題を修正 (#789)。Rust の oracle は stdout ではなく環境変数 `UNLAXER_TEST_FAILURE_BUDGET_EVIDENCE` / `UNLAXER_TEST_SUCCESS_BUDGET_EVIDENCE` のファイルへ全行をまとめて書き、gate は `scripts/check-memo-budget-evidence.py` で Java / Rust の TSV の header・列数・値・case id・キーの一意性と全組み合わせ・600 行を検査する。キーの値は証跡から推定せず Java/Rust の固定した全600構成と照合する。再実行開始時に古い TSV を消し、Rust の証跡は全プロセス成功後に公開する。コンパイル・テスト失敗時のログも artifact `memo-budget-evidence` に残す。600 ケースと Java / Rust の oracle は変えていない。
- Rust の LSP の message と `ParseError` / `ParseDiagnostic` の `Display` で、空の期待候補（通常の文法の `''`）を Java の生成 LSP と同じ `''` と表示する (#750)。以前は `Expected  or b` のように候補が見えなかった。canonical JSON・`data.expectedTokens` の値 `""`、空でない候補の表示、LSP の range・code は変えない。表示用に `unlaxer_runtime::display_expected` を追加した。[表示の対応](docs/empty-literal.md#人が読む表示750)。
- Java host の Rust 生成で、整数 field の判定を native と同じ capture の規則へ統一し、無関係な規則を含む Java AST 型推論が作業量上限に達して生成に失敗する差を修正 (#758)。`@typeof` の制約の capture も同じ規則で判定する。不要な固定点呼び出しを省き、作業量上限・Java target の型推論・生成 parser/runtime は変更しない。再現例と filler 数の変種で両 host の生成物 5 ファイルが byte 一致することを検証。
- 生成した Rust parser の Number token が、不完全な指数（`2e`・`2e+`）で Java の `NumberParser` と同じく指数記号・符号の後を失敗位置として記録するよう修正 (#717)。`R0 ::= NUM 'a'` に `2e` の診断は CP1 → CP2（`2e+` は CP3）。受理と消費は従来どおり仮数部まで。共通 oracle `conformance/number-token/cases.tsv` を追加し、PBT の既知差 `number-incomplete-exponent` を削除。
- Rust native Number の仮数部・小数点・指数の内部失敗を、Java の `NumberParser` と同じ位置・候補・記録順で記録する (#752)。`Number.not_ahead()` に `2a` の診断は CP0 → CP1、`1e1e` は CP0 → CP3。Number 全体の失敗と不完全な指数の期待候補は、従来の `number` から Java と同じ名前（`SignParser`・`DigitParser`・`OneOrMore`・`.`・`Chain`・`NumberParser` など）に変わる。公開 `ParseError.expected` の並び（整列・重複除去）は変えない。記録は Detailed のときだけで、遅延診断（full-input API の Auto / DetailedOnFailure）の成功パスは変わらない。Detailed の成功パスは Number ごとに数件の記録が増える（[測定](conformance/number-token/README.md#性能)、#795）。
- provider transport の通常拒否と意図した timeout の予算を Java/Rust 共通 fixture で分離し、正常応答付き stderr の上限超過と stdout/stderr のちょうど 4MiB の受理を検証する (#721)。製品の timeout 既定値は変更しない。
- Rust の非 Classic 経路の CAPTURE が、Java と同じ子の root token の原文を保存するよう修正 (#729)。直接の LOOKAHEAD の値を保持し、consumed の Chain・EMPTY・UNTIL の先読み部分は値に含めない。SAME_AS は保存した値を consumed cursor から再照合する。入口のモード選択・AST field capture・CST は従来どおり。Classic 経路でも Choice／rule 参照が owned capture へ返す Parsed の原文を、CST に commit する原文と分離する。field capture と CaptureBoundary は commit 済み原文を使い、公開 `ParseMatch.span` も従来の値を保つ（先読み Choice の consumed span は `[0,0]`）。Optional／Recovery／CaptureBoundary が直接の先読み原文を集めないことを Java/Rust で検証した。field capture（`@f`）自身も子の Parsed 原文を破棄し、外側の owned capture へ伝えない。Classic・非 Classic・成功 memo 再生を共通 corpus と直接 API で固定した。
- CI の必須 opt-in を実 Surefire XML と Python unittest の skip / ゼロ実行検査で保証し、固定 revision の実 Tiny Catalog 証跡を保存する (#719)。
- JDK17 artifacts job で HTTPS credentials の場所・JSON 適合性を実行し、`javaSelected17` の別期待値と必須2メソッドの skip 0 を検査する (#967)。
- 正の `LOOKAHEAD` の後に呼んだ rule が、中の trivia（global `@comment`・javaStyle・名前付き whitespace）や消費で matched cursor を下げてから失敗したとき、生成した Rust parser の診断位置が Java より小さかった問題を修正 (#753)。Java と同じく、失敗した rule の frame の開始 max(consumed, matched) を失敗位置として記録する（`a//c\nxy` で CP5 → CP7、`R1 ::= 'x' 'q'` の `axyz` で CP2 → CP4）。trivia の後の matched cursor は Java の transaction cursor のまま変えない。rule でない group・選択の frame は対象外（#793）。[説明](docs/prior-matched-diagnostics.md#失敗した-rule-frame-の開始753)。
- 正の `LOOKAHEAD` の後の group・選択・入れ子 group・回数指定の反復（`'x'{2}`）が失敗したとき、Rust の診断位置が Java より手前になる問題を修正 (#793)。既存 checkpoint の復元後に失敗した式の frame 開始を候補に加え、`axyz` は両版で syntax CP4 となる。matched cursor と成功時の挙動を維持し、Java と両 Rust 生成経路の6設定を共通 corpus で検証する。
- Rust の Classic 経路で、直接の正の LOOKAHEAD を AST field capture（`@f`）にした値が外側の CAPTURE に先読みの原文として渡る問題を修正 (#742)。Java の `@f` は LazyChain の collector なので、子の原文の TokenKind が現在の kind と違うときは Choice／rule と同じく現在の kind で集め直す。`CAPTURE(w, AHEAD @f) SAME_AS(w)` は入力 `x` で `w` が空文字列、context の両 cursor は CP0 になり、Java と一致する。
- Rust host の Rust 生成器で、再帰する未 mapping 規則の値の種類・個数を固定点から求め、反復・separated 内の preferred AST 用の深さと schema hash を Java host に揃えた (#730)。PBT seed 59 の生成物不一致を解消し、縮小した2文法を共有回帰 corpus に追加した。
- `W-COMMENT-IGNORED` を Java / Rust の共通警告収集 API と3経路の生成 CLI に統合し、同じ message・CP span、重複しない表示、`--strict` / `--fail-on warning` の終了コード 5 と無出力を揃えた。生成物は javaStyle 単独と同一のまま (#777)。`GrammarValidator.validate` と UBNF LSP の診断は #748 と同じくこの警告を返す（flag CLI だけが validator の行を捨て、収集 API の位置付きの行を一度表示する）。flag CLI の text 表示と JSON の `issues[]` では、この警告の `message` が subject（`comment`）から `warning: CP <start>..<end>: W-COMMENT-IGNORED: comment: ...` の 1 行に、`rule` が空から `comment` に、hint が `Remove this @comment setting (docs/rule-trivia.md).` に変わる。
- 両 Rust host の `check` が v2 import を含むファイルでも root ソース由来の診断の Unicode CP 範囲を保持し、別 grammar・別位置の同じ code/subject をまとめないよう修正 (#776)。import 由来・出典不明の診断は引き続き `span: null` とし、JSON schema と単一ファイルの契約は維持する。
- native Rust の `check` で複数の構造エラーが同居した際の優先順位を Java-host に揃えた (#825)。`@eval`・enum・embedding などより commonField schema のエラーを先に返し、その規則の CP span を保持する。bounded/precedence/nested と syntax/module/inventory の先行判定、単一エラー、JSON schema は維持する。
- Java-host の `check --target rust` が、nested leaf と通常 leaf の commonField 型不一致を生成前に `P-COMMONFIELD` として報告するよう修正 (#832)。Rust emitter と型判定を共有し、native と同じ規則の CP span・subject・終了コード 3 を返す。Java 向け生成と既存 corpus の受理・拒否は維持する。
- native Rust の `@commonField` 型比較を Java-host に揃え、nested の `{x}` / `(x)+` と `[x]` / `(x)?`、通常 capture の `(NUM|NUM)` / `('x'|'y')` を受理するよう修正 (#869)。同じ nested 構造・mapped node の名義型と Rust IR 型を比較し、両 host の check・生成物・AST の型/値/CP span を揃える。通常 leaf の容器の綴り違いと nested leaf の数値/text 不一致は引き続き拒否する。
- spec corpus の参照・mapping・whitespace・結合性/precedence・profile 診断を両 Rust host で Java validator の独立期待値に揃えた (#833, #834, #835)。対象コードを説明の先頭に付け、規則診断を root 欠如より先に返す。元入力を維持して既知差16件を解消し、check JSON と既存 CP 範囲は保持する。
- 両 Rust host の残る宣言診断を Java validator に揃えた (#843)。重複 interleave/scopeTree、precedence が1つある結合性の mapping 欠如・params の left/op/right 欠落・repeat 欠如・rightAssoc 非canonical、longestChoice 形状、import なし修飾参照に `E-*:` を付け、root 欠如・未定義参照より前の検査順を統一した。修飾参照の従来説明、単一エラーの CP 範囲・終了コード、check JSON、#825 / #833–#835 の優先順位と成功時生成物は維持する。
- Rust の adapter/token-contract 診断を Java の共有 registry に揃え、宣言・参照の安定整列、重複 token key の最初の subject、isBlank/trim の空白判定を修正 (#897)。生成器・check・authoring で共用し、LSP 専用補正を除去。既存 check のソース位置順と成功時生成物を維持する。
- native Rust の不正な `@feature` の check/generate 診断を Java-host に揃え、VERSION/UNKNOWN の subject を `feature`、check を Java の inventory/構造検査経路に統一した (#910)。generate の字句エラーに `E-LEXICAL:` を付け（import 先と `@lexicalContext` の前段検査を含む）、authoring LSP の既存診断と成功時生成物を維持する。
- Java の `check --target rust` が `@lexicalContext` と宣言的 token の字句エラーの同居で例外終了する不具合を修正 (#916)。構造検査の `P-STRUCTURE`・終了コード3を native と揃え、lexical-context 固有診断と generate の先頭エラーを維持する。native が terminal 数の上限（`E-LEXICAL-CONTEXT-LIMIT`）を字句エラーより先に報告していた順序も Java に揃えた。
- native Rust の不正・重複した `@ubnf` の check/generate 診断をJava-hostに揃えた (#918)。文字列値は構造検査の `P-STRUCTURE` に委ね、block値の `P-SETTING` は維持。生成時の文言・重複優先と `@whitespace: none` の入口処理を含む検査順をLF/CRLFの共通fixtureで固定し、authoringの詳細診断と正しいv1/v2の生成物を保つ。
- native Rust の whitespace 判定を Java 参照契約に揃え、字句コンパイル失敗時は組込み名・引数なし注釈も `P-WHITESPACE`・`structure: blocked`・終了3とする (#923)。`@comment` の whitespace 判定（字句エラー時は `E-COMMENT-WHITESPACE` を追加しない）は従来から Java と同じ結果で、これも含めて LF/CRLF の全 check JSON と generate の先頭エラーを共通 fixture で固定する。check の字句コンパイルは grammar ごとに1回にまとめ、`@whitespace` の数に比例しない。
- UBNF LSP が生成警告を CLI と同じ `GenerationWarnings.collect` から取得し、`W-COMMENT-IGNORED`・`W-ANNOTATION-IGNORED` を同じ code・message・ソース範囲で一度だけ表示するよう修正 (#798)。CP span は既存の LSP 位置変換で UTF-16 の range に変換し、validator 由来の重複を除く。LSP は編集用に解析済みの snapshot を新しい `GenerationWarnings.collect(UBNFSourceSnapshot)` に渡し、キー入力ごとの再解析（文書あたり2回）を省く（`@autoCommit` を含みうる文書だけは CLI と同じく書いたままの形を解析し直す）。`GrammarValidator.validate` の戻り値は維持する。
- Rust native generator の debug ビルドが 2 MiB stack で深い `[ ]`・`( )?` を生成すると stack overflow する問題を修正 (#805)。ソース出力の書式化と lowering の透明な group を再帰の大きな frame から分離し、Java と同じ生成物と既存の深さ上限診断を維持する。frontend の構文解析も再帰する frame を小さくし、`CAPTURE(…)`・`CAPTURE_SCOPE(…)`・`COMMIT(…)`・`LABEL(…)`・`CATCH(…)` の 104 段以上、引数付き規則の呼出しの 126 段で起きていた stack overflow を解消した（受理する文法・AST・診断は不変）。上限付近の生成・診断を 2 MiB で固定し、両 host の全5ファイルを byte 比較する。[契約](docs/java-parser-limits.md)。
- PBT の harness が seed 81 で止まる問題を修正 (#739)。原因は memo なし PEG の指数的な探索で、`CAPTURE` / `SAME_AS` を含む相互再帰の文法は `SAFE_FAILURES` でも memo されず、Java の受理判定も Rust も 54 CP の予備の導出で数分以上返らなかった。harness は観測前に各入力を Java の `ParseOptions.DEFAULT` で 1 回解析して parser transaction 数を数え、100,000（`-Dpbt.stepBudget`）を超えた入力を両 host とも観測せず件数と入力を記録する。corpus は除外する入力を `overBudget` に過不足なく書く。縮小例を回帰 corpus に追加し、corpus と予備の選別の両方の経路を時間上限付きのテストで確かめる。子プロセスには標準入力をファイルから渡して timeout を起動時点から数え、timeout のときも進捗行から止まった入力を報告する。seed `1..320` は約 3 分・finding 0 で完走する。parser と runtime は変更していない。[説明](docs/property-based-testing.md#入力ごとの手数の上限739)。
- Java host の Rust 生成で、再帰する規則の値の形を native と同じく lowered IR 上の固定点で求め、構造解析の深さ 256 を共有するよう修正 (#740)。再帰する helper を括弧で包んだ文法（`H ::= 'n' R0 | 'y' (…H…)+ | 'a'`、separator 側の再帰も同じ）を 85〜122 段（separator 側は 84 段から）で `E-RECURSIVE-SHAPE` により拒否していたのをやめ、native と同一の生成物を出す。123 段からは両 host とも `structural analysis depth exceeds 256`。固定点は呼び出し元の深さを引き継がず 0 から数える（両 host）。このため native も、Java host が以前から受理していた文法（再帰する helper を `[ ]`・`{ }`・`CAPTURE`・`CAPTURE_SCOPE` で 62 段包んだもの、82 個の規則参照の列の先の再帰など）を受理するようになった。既存の生成物は変わらない。整数 field の判定で Java の型推論が深さの上限に達した場合だけ、native の `numeric_fields.rs` と同じ capture の規則を使う（作業量の上限と非収束は従来どおり失敗）。Java の Java 生成の上限は変えていない。UBNF frontend の入れ子の上限が Java（parser frame 1024、形により 126〜168 段）と Rust（本体 128 段）で異なることを契約として [docs/java-parser-limits.md](docs/java-parser-limits.md) に記載し、両方の境界をテストで固定した (#741)。
- Java の Java 生成が、深い括弧に包まれた再帰 helper を受理するよう修正 (#754)。固定点解析で単一選択肢の choice を追加の深さに数えず、Rust の preferred projection も同じ数え方に揃えた。深さ256・作業量100万の上限と値の計算は維持する。再現文法の84〜122段で Java parser/AST/mapper と両 Rust host の生成・解析結果を検証し、Java生成単体の126段成功・127段診断を cold な `-Xss1m -Xint` JVM でも固定した。[上限の契約](docs/java-parser-limits.md)。

- root choice の CST 比較を Java 3.3.0 の commit 済み root に揃え、`javaCst` の別期待値3件を削除した (#767)。Java の返却 `Parsed` は選択枝、生成 mapper と Rust `Tree` は commit 済み木を使うという API の区別を契約化し、両 Rust 生成経路・Classic・非 root choice の共通回帰を追加。Java の返却 `Parsed.getRootToken()` は最上位の choice（入れ子の choice rule を含む）を外した token なので、Classic のデータモデル文書（ja / en）と根拠文書に入口ごとの違いと commit 済み root の取り方を書いた。corpus の host 別期待値は診断表示（`javaDiagnostic` / `rustDiagnostic`）以外をテストが拒否する。公開 parser・生成物・Rust CST の利用者に見える振る舞いは変えない。[根拠](docs/root-choice-cst.md)。

- 共有 self-hosted runner の Rust 使用ジョブを `RUSTUP_TOOLCHAIN=1.85.0` に固定し、toolchain のインストール時に全体の既定値を変更しないよう修正 (#738)。Cargo と Java テストの子プロセスの `rustc` が並行ジョブの影響で異なる版になり、`E0514` で失敗する競合を防ぐ。
- Rust の lexing session 内で grammar を 2 段以上入れ子に呼ぶと、正の `LOOKAHEAD` 後の frontier 補正が復活する問題を修正 (#734)。session の範囲を入れ子へ引き継ぎ、何段でも consumed の失敗位置と rule frame 開始位置を保つ。session 外と shared call の子では従来どおり補正する。[契約](docs/rule-stack-diagnostics.md)。
- Java の `SAFE_FAILURES` で Choice の成功 memo を再生すると、CAPTURE の値と解析位置が memo OFF と変わる問題を修正 (#744)。Choice は miss のとき選んだ子の `Parsed` を返すが、hit では commit した Choice token を root にした `succeeded` の `Parsed` を返していたため、子が match-only の先読みだと `w` が `x` から空文字列になり、`stopped` を返す子は `succeeded` に変わって message も失われた。成功 entry に返した `Parsed` の token・status・message を同じ snapshot で保持し、hit でも同じ `Parsed` を返す。memo key は変えない。返す token の ID 配列（16 B + 4 B/件）、保持する message（64 B + 2 B/文字）、CST から外れた token の部分木を保存前に成功 memo の予算に計上するため、予算が飽和する入力では成功 entry・hit がわずかに減る（PR の計測文法で hit 9925 → 9864、2797 → 2792）。予算に収まらない entry は保存しない。[契約](docs/pure-success-memo.md)。
- Rust の `SAFE_FAILURES` で `(!Num 'x') | Num` に `-` / `+` を与えた際、負の先読み内の Number failure memo を再生せず期待候補の `negative lookahead` が欠ける問題を修正 (#794)。Java の Chain と同じく、Chain に当たる rule（Sequence・Number・Identifier・CAPTURE など、式の評価で reset を false にするもの）の matched cursor reset policy を memo lookup 前に false に揃える。失敗した rule の後の reset policy は memo OFF と同じに保つ。rule 深さの key・再帰上限・memo 予算は維持する。[共通 oracle](conformance/number-token/README.md)。
- Rust の通常経路で失敗した Chain が owner の matched cursor reset を元に戻していた差を修正 (#809)。Java と同じ false を memo OFF / SAFE_FAILURES の miss・hit 後に残し、rule 参照・rule 単位の空白/字句 context・`@scopeTree`/`@declares`・`@backref`・COMMIT / LABEL は Java と同じく透過させ、同じ context の後続 LOOKAHEAD / NEGATIVE_LOOKAHEAD / UNTIL / EMPTY・診断位置を揃える。候補や外側 transaction の rollback と資源中断の復元は維持する。[読み取り経路と共通 oracle](conformance/chain-reset-after-failure/README.md)。
- Rust の name scope / predicate 成功後に子の Chain の reset=false が親へ漏れ、Classic の rule 参照・透過 wrapper（手組みの `StopConsume` / `StopInvert` を含む）失敗後には逆に false が失われる差を修正 (#814)。Java の frame 境界に揃え、同じ context の後続 `NonOrdered(LOOKAHEAD)` の成否・consumed・matched を memo OFF / SAFE_FAILURES、生成 Java と両 Rust host の共通 corpus で固定する。[実測と境界](conformance/chain-reset-after-failure/README.md#name-frame-と-classic-の実測-814)。
- Rust の値投影用 `ValueBoundary` / `TextValue` が失敗した Chain の owner reset=false を失う問題を修正 (#820)。生成 Java の実行を基準に、helper 本体と生成 mixed 候補の後続 `NonOrdered(LOOKAHEAD)` を照合する。失敗後の透過 wrapper と SAFE_FAILURES の lookup 前の判定を共有し、`StopConsume` / `StopInvert` も同じ一覧へ揃える。[生成位置と共通 oracle](conformance/chain-reset-after-failure/README.md#値投影境界の実測-820)。
- Rust の通常呼出でも、Java に対応する frame の開始時に owner reset=true なら matched を consumed へ戻すよう修正 (#829)。先読み後に同じ context で Choice 等を呼ぶときの受理・拒否を Java に揃え、Chain の begin 前の reset=false と回数0の反復の保持を維持する。生成 Java の共通 corpus、両 Rust host、通常 / Classic と memo・診断設定で検証する。
- Rust の rule を介さない frame の診断に reset 前の `max(consumed, matched)` を反映し、直接の MatchOnly / Not と LongestChoice / UniqueLongestChoice などを Java に揃える (#838)。負の先読み成功の到達位置は失敗候補と区別して外側の frame（MatchOnly の直下を含む）へ伝え、診断 OFF・memo hit・cursor / reset の契約を維持する。
- Rust の正の先読みから成功時の診断到達位置を記録し、nested mixed grammar と後続 MatchOnly の診断を Java に揃える (#826)。Classic capture の失敗 frame と、先読みの後の native UNTIL の失敗した終端候補も記録し、成功時の到達位置より実際の失敗候補を優先する。成否・両 cursor・reset・memo hit は維持する。先読みのない通常呼出への拡張は次項の #872 / #876 を参照。
- Rust の生成 Java 互換経路で、先読みが先行しない通常呼出の成功時診断 CP を Java に揃える (#872、#876)。UNTIL の失敗した終端試行を優先し、実失敗がなければ成功 frame の到達位置を返す。診断 OFF・走査ループ・native PEG 式入口の契約と成否・両 cursor・reset・memo hit は維持する。記録点は成功した transaction frame で、その外の Chain / literal の最終消費は次項の #878 で補う。
- Rust の生成 Java 互換経路で、transaction frame の外の Chain / literal の最終消費を外部入口の成功時に記録し、AUTO / DETAILED の診断 CP を Java に揃える (#878)。入口ごとに診断設定の分岐1つが増えるが、ノードごとの走査・照合・transaction と Java runtime は変更しない。Classic・native PEG・DETAILED_ON_FAILURE の結果と成否・両 cursor・reset・memo hit は維持する。入口が戻る前の custom parser による途中診断は #881 の制限として分離する。
- Rust Classic の `Expr::JavaUntil`（UBNF `UNTIL(...)`）の CST を Java の `WildCardStringTerminatorParser` に揃え、終端 `Choice(MatchOnly(word))` とその commit の2段を残す (#846)。受理・cursor・leaf は変わらないが、Classic token tree の段数を固定した利用側は期待値を見直す。

- Java frontend の annotation 名の prefix 誤認、`@eval` の名前付き引数と `@commonField` の comma 後 trivia の解析を修正 (PR #540)。左再帰の診断順と `@eval` パラメータの表示順も決定的にした (PR #726)。
- Java の token stream / lexical context 内の literal capture と、左結合の同じ parser class を使う literal の取得箇所を修正 (PR #672、#677)。[token stream](docs/token-stream.md)、[結合演算子](docs/associative-projection.md)。
- LSP の最遠構文失敗位置、Java 生成補完 literal の escaping、DAP 切断後の終了と transport 失敗通知、初期化未完了の LSP 起動失敗後の cleanup を修正 (PR #554、#561、#562、#691)。[LSP 診断](docs/classic-lsp-diagnostics.md)、[起動と終了](docs/rust-vscode-launch.md)。
- Java/Rust の packaged IDE 検証で、意図的な 1000 ms の起動タイムアウトを回復起動へ持ち越す flake を修正 (#874)。正常起動前に元の制限へ戻し、1 秒を超える起動完了でも回復することを両 backend で検証する。
- Java/Rust の VS Code 拡張と scaffold で、正常 LSP shutdown と process の自然終了に共通の 5000 ms 上限を設け、CPU quota 飽和時の 1000 ms 期限超過と通知直後の強制終了を修正 (#880)。packaged IDE 検証で遅延した shutdown、終了コード 0、強制終了なしを確認する。
- Java/Rust の packaged IDE 検証で、応答しない server の initialize 受信記録を読み出す前に子が終了すると失敗する競合を修正 (#981)。明示 restart の 1000 ms タイムアウト後に同じ PID の受信履歴・TERM 無視・SIGKILL 終了を確認し、起動中断の試験では生存確認を別に行う。
- memo 再試行で資源の深さ制限を飛び越えないようにした (PR #639)。`E-RAISING-REPETITION` の検査を実際に捕まえる失敗種別へ揃え、Rust CATCH の循環検査での stack overflow を修正 (PR #727、#733)。[cut / label の契約](docs/cut-and-labeled-failures.md)。

## [3.3.0] - 2026-10-16

### Added

- Java/Rust の stateful な `@recovery` と回復診断・CST marker を追加 (#331)。失敗した試行の cursor/capture/scope/登録状態を戻して同期点へ進む。回復領域を含む木は通常の typed mapper が拒否し、評価値を捏造しない。[契約](docs/error-recovery.md)。
- `@tokenStream: enabled` で直接解析・trivia cache・遅延 token 化・事前 token 化を解析ごとに選択できる。名前付きの空白/コメント定義、module/package import、明示した terminal 集合を切り替える lexical context を Java/Rust の両生成経路に追加 (#385, #393, #377, #467)。既定は従来の直接解析。[token stream](docs/token-stream.md)、[lexical context](docs/contextual-lexing.md)。
- immutable parse bindings による adapter の合成と、同じ ParseContext・元入力上で明示登録した別 grammar の公開 entry を呼ぶ shared-input language calls を追加 (#369)。境界内を全文解析する `@embedded` と、現在位置から prefix を消費する共有入力呼出しを区別し、状態・元文書の CP span・子 CST の所有を保持する。[bindings](docs/parse-composition.md)、[embedded](docs/embedded-grammar-declarations.md)、[shared calls](docs/shared-language-calls.md)。
- URI/version/原文に束縛した snapshot、CP/UTF-16/UTF-8/LSP 変換、多段 source map、言語領域、partial CST/editor result と言語 query の転送を追加。未完成の埋込み領域、空領域、EOF でも所有元を検査し、古い snapshot の応答や曖昧な edit を拒否する。[source map](docs/source-maps-and-language-regions.md)、[query forwarding](docs/language-query-forwarding.md)。
- 共通の型・scope・symbol モデル、文書間 symbol index、型関係と上限付き呼出し推論、snapshot/dependency を管理する semantic queries、条件付きの解析 phase pipeline、別 JSON に記述する宣言的意味規則を Java/Rust に追加。補完・hover・定義・診断の provider と、原文 trivia を保持する検査付き rename/edit plan へ接続する。[意味モデル](docs/semantic-model.md)、[型推論](docs/type-system.md)、[query](docs/semantic-queries.md)、[意味規則](docs/declarative-semantics.md)、[edit](docs/source-preserving-edits.md)。
- UBNF package の builtin/local/HTTPS 依存、exact version・SHA-256・推移依存を固定する manifest/lock/cache、語彙の出典表示を Java/native Rust CLI に追加 (#368, #401, #407, #412)。取得は明示した `deps resolve` だけで行い、通常の生成/check はオフライン。`std/layout` を同梱し、credential を lock や grammar と分離する。[package 契約](docs/ubnf-packages.md)。
- Java 21 / TypeScript 5.9.3 / Rust 1.85.0 の固定した**部分文法**と source-only language package、明示 profile 選択、登録した外部解析 provider、LSP/Playground の capability 表示を追加。実 javac/TypeScript/rustc の provider は明示設定時に利用し、対象言語全体の構文・意味対応とは区別する。[profile](docs/language-profiles.md)、[外部 provider と機能差](docs/external-language-providers.md)。
- `@uniqueLongestChoice` と version 付き immutable name snapshot による `@namePredicate` を追加。最大消費の候補が一意な場合だけ選び、同率/空一致、未知の名前分類、version 不一致を拒否する。既存 ordered/longest choice の選択規則は維持する。[曖昧性](docs/explicit-ambiguity-profiles.md)、[名前判定](docs/versioned-name-snapshots.md)。
- Unicode 17.0.0 固定の `XID_IDENTIFIER` と v2 の scalar escape、`GraphemeIndex` / `GraphemeLength`、snapshot に結び付く G/CP/UTF-16/UTF-8 境界変換、1 extended grapheme cluster を消費する `GraphemeParser` を追加 (#335, #288, #510)。Java/Rust 共通データを用い、書記素の公式766ケースと独立 oracle を検証する。[XID](spec-corpus/xid-identifier/README.md)、[書記素](docs/grapheme-coordinates.md)。
- Classic Rust の framed stdio LSP と、両 host の opt-in `--lsp` 生成を追加。full document sync、profile、構文/意味診断、keyword/typed/provider 補完、provider hover/definition を対応範囲として公開する (#451)。[契約](docs/classic-rust-lsp.md)。
- Classic Rust の framed stdio DAP と、両 host の opt-in `--dap` 生成を追加。typed AST と上限付き実 terminal trace による AST/token inspection、breakpoint/next/continue、変数 hook を Java と共通検証する (#462, #463)。portable token metadata と明示した consume/invert stopper API も追加 (#438)。[DAP](docs/classic-rust-dap.md)、[token trace](docs/token-trace.md)、[metadata](docs/portable-token-metadata.md)。

- VSIX の ▶ / Help から保存済み UBNF → 生成 parser → WASM playground を開く操作 (#358)。
  画面内に環境準備・保存・再生成・トラブル時の案内を追加。信頼済み workspace のみ、
  新規生成先・shell 不使用・時間制限付きで実行し、配布 VSIX の実 webview まで検証する。
- Java-hosted / native Rust の `playground --grammar --output` から parser、vendored runtime、
  WASM wrapper、静的ブラウザ UI を生成。CST/AST、診断、消費位置、`@doc` catalog、
  authoring help を同梱する (#356)。生成物の一致と Java/Rust/WASM の共通70入力を検証。
- UBNF のメタ文法自身から playground を生成し、入門文法と自身を読めることを検証。
- UBNF VSIX の画面内 catalog/help。6 段階の入門、全文サンプルと成功・失敗入力、
  構文検索、症状別の修正方法、新規文書で開く操作を追加 (#354)。サンプルの
  Java / Rust 生成 parser・AST・Unicode 位置を共通テストで検証する。
- Rust の両生成経路で `@doc` を順序付き `RULE_DOCS` metadata として保持。
  認識と AST は変えず、portability check でも対応済みとして扱う。

### Changed

- 過深解析を通常の構文不一致と区別して中断する。Java は同時 parser frame 1024 を超えると `ParseLimitException` (`ULX-PARSE-DEPTH-LIMIT`) を返し、Rust は rule 呼出256 / 同時 expression1024 の上限を公開再入にも適用して `resource_limit` を返す (#506, #516)。否定 assertion/optional/choice/recovery はこの制限を成功へ変換しない。上限に達した context は再利用せず、新しい context を作る。Java は close 時に登録 transaction 状態を復元する。[Java](docs/java-parser-limits.md)、[Rust の上限と適用範囲](rust/README.md)。
- Java `PositionResolver` の EOF は最終行の実際の CP 列を返す。従来の常時0列に依存した表示/テストは更新が必要。CP↔UTF-16 の EOF 双方向変換と CRLF 内部の scalar 境界を保持し、`lines` / `lineSize` に改行で終わらない最終行を含める (#503)。空入力と末尾改行後の仮想空行は line slice に追加しない。snapshot の LSP 変換は引き続き CRLF 内部を拒否する。

- UBNF LSP の用語をメタ文法の AST から抽出。宣言的 token を索引へ登録し、
  既定の snippet は外部 Java parser binding ではなく v2 の認識定義を使用する。
- Maven artifactの版を3.3.0へ更新。Java 21 / Java 17の別artifactと、既定のCP単位のcursor/spanを維持する。

### Fixed

- Java `REGEX` が UTF-16 の一致幅を CP 数として消費し、補助文字の後ろまで誤消費する問題を修正 (#505)。指定 TokenKind の現在位置を使うため match-only の位置も正しくなる。反転不一致は存在しない matcher group を読まず次の1 scalar を消費し、EOF/ゼロ幅一致では非空 token を作らない。Rust の汎用 REGEX 対応を追加したものではない。[共通 Unicode 契約](spec-corpus/unicode-tokens/README.md)。
- Java/Rust snapshot の逆位置変換を候補ごとの再走査から単一走査へ変更し、二乗時間を解消 (#509)。CP/UTF-16/UTF-8/LSP の結果、EOF、CRLF、符号化途中位置の拒否を維持する。
- DAP の `configurationDone` 再送による step 巻戻りと終了後の stopped event を防止し、launch ごとに一度だけ受理する (#504)。breakpoint の source path を正規化した program と照合し、別 source の要求で既存 breakpoint を上書きしない (#507)。[lifecycle/source 契約](docs/classic-rust-dap.md)。
- Java/Rust LSP の shutdown 後 request を InvalidRequest で拒否し、exit によって transport と所有 worker を終了する (#508)。組込み API は host process を終了せず、stdio main が status を適用する。shutdown 後の exit は0、shutdown のない exit / exit のない EOF は1。[終了契約](docs/classic-rust-lsp.md)。
- 空の埋込み文書の origin anchor、未閉鎖領域の EOF 所有、shared-input 呼出しの lexical session 分離、古い snapshot から構築した非同期 query の拒否、consumer への意味診断公開を修正。package cache は推移依存の検証後に公開し、manifest/lock/artifact の上限は両言語とも UTF-8 byte 数で判定する。

- UBNF VSIX の import-aware 補完・hover・定義移動と module 診断 (#360)。開いた module の
  編集を反映し、AST 起点の rename でコメント・文字列・capture と grammar ごとのスコープを区別する。
  未完成・曖昧・外部公開 token の rename は拒否し、画面内 help で対応範囲を明記。
- VSIX が実行時依存の `vscode-languageclient` を除外していた梱包設定を修正。
  配布 VSIX を隔離した VS Code に読み込み、拡張起動・help・Java LSP 補完を CI で検証する。
- 配布VSIXの内部versionを3.3.0へ更新。従来の0.3.0固定値ではなく、今回の配布ファイル名と同じ版をインストール時に識別できるようにする (#523)。
- 配布VSIXに既存MIT LICENSE本文を同梱する。著作権表示・許諾条件を変更せず、リポジトリrootの本文と同一内容を収録する (#529)。

### Release notes

- Maven の版は **3.3.0**、UBNF の書式は **v2**。Java 21 の通常 artifact と Java 17 の `-jdk17` artifact は引き続き別配布。同じ source tree を使い、既存 CP cursor/Token/CST/AST span の単位を変更しない。
- 書記素は表示桁幅や正規化ではない。家族 `👨‍👩‍👧‍👦` は1G/7CP/11UTF16/25UTF8。G→CP/UTF16/UTF8 は対象 snapshot の表で変換し、逆変換のクラスタ内部は strict に拒否する。前後境界は floor/ceiling を明示する。長さだけの換算はできず、開始/終了の変換と差分が必要。[契約](docs/grapheme-coordinates.md)。
- 再帰上限は文法の括弧数そのものではなく runtime frame 数を制限する。Java/Rust で数値・同じ入力の最大深さ・失敗表現を同一化しない。検証対象は Java `-Xss1m` 以上、Rust 2MiB thread stack。任意 callback の独自再帰、独自 parser の通知省略、極小 stack、mapper 等の別再帰を隔離する sandbox ではない。[本番品質の対象](docs/production-quality.md)、[Java 上限](docs/java-parser-limits.md)。
- token stream は明示 opt-in。最長一致と literal 優先により、直接解析と受理言語が変わる場合がある。例えば `'if' ID` に対する `ifx` は direct と token mode で異なり得る。`XID_IDENTIFIER` は legacy ASCII identifier の置換ではなく、先頭 `_` を受理しない追加 token。[token stream](docs/token-stream.md)、[XID](spec-corpus/xid-identifier/README.md)。
- Rust は引き続き汎用 `REGEX` / `CASE_INSENSITIVE` / 任意 Java parser の自動移植、incremental parse cache、全 consume/invert/MatchedToken 互換を完了扱いにしない。Java `MatchOnly` と Rust PEG `ahead()` は既存の異なる契約を保つ。[対応表](rust/FULL-SPEC.md)、[positive assertion](docs/positive-assertion-contracts.md)。
- Rust LSP の cancellation/semanticTokens/rename/format/code-action transport、高度な DAP/live evaluator 制御、任意の下流 VSIX からの Rust 起動は今回の範囲外。runtime の query/edit API の実装と protocol 全機能の対応は区別する。部分言語 profile は公式言語全体の parser ではなく、一般左再帰/GLR/Earley、rule/evaluator/host-code import、Grapheme の tokenStream lexical opcode も未対応。[対応表](rust/FULL-SPEC.md)。
- Rust workspace は **0.1.0 / Rust 1.85** の別版体系を維持し、全 crate の `publish = false` を変更しない。crates.io 公開は行わない。GitHub Release の native generator / example assets は、Maven artifact と別の配布物として対象 platform・同梱 license を明記する。
- Java/Rust の本番品質は公開した対応範囲と固定検証条件に対するもの。エンジン再利用評価 #435 は隔離実験であり、Classic の engine/既定値を変更せず、ubnfc を production engine として組み込まない。[品質基準](docs/production-quality.md)、[実験結論](docs/engine-reuse-experiment-ja.md)。

## [3.2.0] - 2026-10-03

### Added

- UBNF format 2 の宣言的 token (`token NAME ::= expression;`) から Java/Rust の
  認識処理を生成。文字範囲・補集合・反復・位置検査・純粋な先読み・局所 raw
  `CAPTURE` / `SAME_AS` により NUMBER・IDENTIFIER・STRING・可変長 fence を
  host の認識クラスへ依存せず定義できる (#339)。
- `@import alias from 'path'` による字句 grammar の部品化。alias を名前空間とし、
  定義元の参照と capture scope を保存する。共通 loader は 1 ファイル 1 grammar の
  宣言的 token 部品を対象とし、Java/native Rust のファイル API と CLI で解決する (#341)。
- 外部 token の target-neutral adapter registry、UBNF v2 の認識・消費契約、
  read-only context accessor を追加。従来の FQN token は互換形式として維持する (#321, #334)。
- UBNF source snapshot、code point 単位の位置付き diagnostics、Java/native Rust の
  portability check と生成 API 差分レポートを追加 (#319, #320, #322)。
- Java/Rust で scope-less capture equality、skip による AST 投影境界を整合させ、
  両 Rust generator に `ERROR` 要素と atomic long code-block token の生成を追加
  (#317, #324, #326, #330)。
- [図でわかる UBNF v2](docs/ubnf-v2-illustrated-ja.md): 6 枚の図、実行可能な grammar、
  Java/Rust 共通の 41 入力ケースを含む入門。本文と例の一致もテストする (#348)。

### Fixed

- Rust failure memo の保持量を制限し、backtracking 後にも cache を再利用する (#315)。
- 宣言的 token の文字認識で Unicode scalar の意味を統一。Java の孤立 surrogate は
  拒否し、非 BMP 文字は両言語で 1 code point として扱う (#343)。
- UBNF の設定値に後続コメントが混入しないよう、識別子成分から値を構築する (#343)。

### Release notes

- Maven の版は **3.2.0**、UBNF の書式は **v2**。公開済み 3.1.1 には上記の新機能はない。
  親 POM と Java 21 / Java 17 の 4 library artifact を一緒に公開する。
- Rust crate の版体系は別管理。今回 crates.io への公開は行わない。
- 既存 Parser 全体の宣言化、任意 context の可変操作、共通 loader の rule module、
  Unicode property、引数付き token は完了扱いにしない。
- CI は repository 専用 self-hosted runner label を使用する。公開条件は CI 成功、
  guarded release script、Central 上の全 artifact の確認であり、ローカル成功だけでは公開しない。

## [3.1.1] - 2026-09-26

### Added
- **Java 17 artifacts** `org.unlaxer:unlaxer-common-jdk17` and `org.unlaxer:unlaxer-dsl-jdk17` (#311):
  the same sources, packages and classes as `unlaxer-common` / `unlaxer-dsl`, compiled with
  `--release 17` (class file major 61), with their own flattened POM, sources and javadoc jars.
  **Java 17 users: depend on `<artifact>-jdk17`** instead of the plain artifact;
  `unlaxer-dsl-jdk17` depends on `unlaxer-common-jdk17` only. They are built by the new reactor
  modules `unlaxer-common-jdk17/` and `unlaxer-dsl-jdk17/` (no copied sources) and published by
  `scripts/release-central.sh` / `release-central.yml` together with the main artifacts.
- `CodegenMain --java-release 21|17` (`new EvaluatorGenerator(17)`): with `17` all generated Java
  (Parser / AST / Mapper / Evaluator / LSP / DAP) compiles with `--release 17`. Only the Evaluator
  dispatch changes, to an `instanceof` chain in the same order as the sealed `switch`; a stale
  dispatch that misses a new AST variant is then reported at run time
  (`IllegalStateException("unhandled node: ...")`) instead of by javac (`not.exhaustive`). Missing
  handwritten `evalXxx` semantics are still compile errors. The default stays `21` (output
  unchanged) and `argsHash` only changes when a non-default value is given.
- CI: a JDK 17 job builds and tests the `-jdk17` modules on Java 17 and requires class file major 61
  in their jars; the JDK 21 build requires major 65 in the main jars.

### Changed
- The main artifacts `unlaxer-common` / `unlaxer-dsl` are unchanged: still built for Java 21
  (major 65), same generated output by default.
- The sources compile with `--release 17` so that one source tree serves both builds: Java 21
  pattern-matching `switch` in `unlaxer-dsl` (code generators, validator, mapper, Rust lowering) was
  rewritten as equivalent `instanceof` chains in the same case order (an `IllegalStateException`
  where the switch had no `default`, previously unreachable for sealed types). `new String(byte[])` /
  `getBytes()` / reading a `.ubnf` file now name UTF-8 explicitly (the Java 18+ default), so the
  Java 17 build decodes exactly like the Java 21 one. No behaviour change for non-null input.
- Tests that compile generated sources in memory use `--release 17` (the Evaluator follows the
  running JDK: sealed `switch` with `--release 21` on Java 21+, `--java-release 17` on Java 17).

## [3.1.0] - 2026-09-25

### Added
- Java `Memoization.SAFE_FAILURES` also replays safe successes for exact classes directly implementing `SafeSuccessMemoizable`. Entries retain rule-local diagnostics, independent token snapshots, cursors, and choice selections.
- The Java generator proves success safety transitively, excludes listener/state-dependent rules and uncertified custom tokens, and marks generated whitespace delimitors. Runtime replay also covers their `Occurs` entry point. Memoization remains off by default; Rust behavior and generated Rust sources are unchanged.
- `Source.sourceRange()`: a default method that returns a token's `[start, start+length)` extent directly, without building an intermediate `CursorRange` (#286).
- `docs/engine-selection-guide-ja.md`: a decision guide between unlaxer Classic (this repository's combinator runtime) and the sibling `ubnfc` UBNF compiler — what each one offers, a decision procedure, and the maintenance policy (Classic performance work stops at round 6 below; ubnfc is where further speed work goes). Linked from the READMEs (#303).
- `.github/workflows/release-central.yml` (`workflow_dispatch`): publishes `org.unlaxer:unlaxer-parser` to Maven Central from GitHub Actions as an alternative to the local `scripts/release-central.sh` path, with a secrets-free `guard` job that checks the version/confirmation/monthly cap before any credentialed step (#304).
- AGENTS.md and test Javadoc now document that `RustUbnfFrontendConformanceTest` (and other `-DrustConformance=true` tests) are skipped under a plain `mvn test` and verified only in CI; a skipped run now prints an `[assumption] ...` line naming the property instead of silently passing (#283).
- `scripts/release-central.sh` now prefers `~/.m2/settings-central.xml` (or a `MAVEN_SETTINGS` override) for Maven Central credentials, since `~/.m2/settings.xml` on the release machine is rewritten by unrelated self-hosted-runner jobs' `actions/setup-java` steps and loses the `central` server entry (#305).

### Changed
- The parse tree itself is smaller. A sub-source is now a view over its root's code point array
  (start/length) with its String materialized on demand instead of a fresh `String` and `int[]`
  per source; empty child lists share one immutable backing list until first written; a source's
  depth and both offsets are int fields behind the same accessors; and the root position resolver
  keeps its three indices in `int[]` instead of `HashMap`s with one boxed entry per code point.
  On a 20 KB input the tree retained by a parse falls from 34.7 MB / 1,256,693 objects to
  23.2 MB / 756,303 objects (-33% / -40%). `TokenList.toSource` only takes the view when the
  children are verifiably one contiguous slice of the root and otherwise concatenates as before,
  so nothing about the produced tokens changes. Rust behavior is unchanged: `unlaxer-runtime`'s
  `Tree` already stores nodes as spans over one owned source.
- The packrat memo table no longer keeps every entry for the whole parse. Entries whose start
  position falls more than `unlaxer.memo.window` code points (default 1024) behind the furthest
  position the cursor reached are dropped, which bounds the memo live set by the grammar's
  backtracking distance instead of the input length; on a 20 KB input the peak entry count falls
  from 102,054 to 8,424 with identical memo hit counts. Eviction cannot change a parse result — a
  miss simply re-parses — and a probe below the watermark widens the window past twice the
  observed look-back, so a grammar that backtracks further degrades to the previous behaviour.
  Inputs shorter than the window are untouched. Set `-Dunlaxer.memo.evictBelowFrontier=false` to
  restore the previous table. Rust behavior is unchanged.
- The UBNF bootstrap (`UBNFMapper`/`UBNFParsers`) now rejects trailing unconsumed input after a
  grammar file's closing `}` (e.g. `grammar G { R ::= 'x'; } garbage`) with a positioned
  `IllegalArgumentException` (`line N, column M`), and accepts an empty grammar body
  (`grammar G { }`), matching both the spec (`unlaxer-dsl/specs/ubnf-syntax.md`) and the Rust
  `unlaxer-ubnf` frontend, which already behaved this way. Previously the Java bootstrap silently
  accepted a prefix of the input and rejected empty grammars. Trailing whitespace and trailing
  `//` comments remain accepted (#278, #280, #283).
  - The `RustUbnfFrontendConformanceTest` fixture that had encoded the old (incorrect) Java
    behaviour as a known cross-language difference is fixed to assert the new, spec-conforming
    rejection, including that Java and Rust report the same line/column (#283).
- Chained (3+ segment) dotted rule references (`a.b.Value`) in `unlaxer-dsl/grammar/ubnf.ubnf`
  now parse correctly through the *generated* self-hosting frontend, matching the hand-written
  `UBNFParsers`/Rust `unlaxer-ubnf` frontends, which already accepted them. The `QuantifiedRef`
  production changed from a single optional dot to an unbounded `{ IDENTIFIER '.' }` repeat
  (#284, #285).
- Deferred-diagnostics mode (`ParseOptions.Diagnostics.DETAILED_ON_FAILURE`) no longer builds or
  retains the bookkeeping objects that failure recording doesn't read on a mode where recording
  is already skipped: per-call `ParseFrame` push/pop and memo-transaction-frame management are
  trimmed to what transaction replay still needs semantically. Counted on `complex-x64`: no
  change in observable results, measurable reduction in objects created per parse (#263, #287).
- Deferred-diagnostics mode also now computes each parser's FIRST set (leading code points, as a
  fixed point over the combinator graph) once and uses it to skip a choice candidate, chain
  element, or repetition body whose leading code point cannot match — without opening a
  transaction, creating a `Token`, or touching the memo table for it. This only applies when
  diagnostics are deferred and no listener/action/trial recording is active; `DETAILED` mode
  executes exactly the same instructions as before. Disable with
  `-Dunlaxer.parser.firstSetExclusion.disabled=true` (#292, #302). See **Performance** below.
- Spec documentation corrections found by the sibling `ubnfc` project's spec-derived oracle
  corpus: several error-code names documented in `validation.md`/`annotations.md`
  (`E-MAPPING-EXTRA-CAPTURE`, `E-ASSOC-WITHOUT-PRECEDENCE`, `E-PRECEDENCE-WITHOUT-ASSOC`) did not
  match what `GrammarValidator` and ubnfc actually emit (`E-MAPPING-UNLISTED-CAPTURE`,
  `E-ASSOC-NO-PRECEDENCE`, `E-PRECEDENCE-NO-ASSOC`); the docs are renamed to the implemented
  names. Implementations are unchanged — both implementations already agreed with each other, so
  the spec text was the stale side (#277, #279).
- Release policy: the "one Maven Central publish per calendar month" rule is now a guideline, not
  a hard cap. `release/central-release-queue.yml`'s `maxPublishOperationsPerCalendarMonth` is
  raised to accommodate multiple ready candidates in the same month, and readiness (green CI,
  updated changelog, version bump) gates a release instead of a fixed publish count (#296, #299).

### Fixed
- A repetition body was skipped one iteration too eagerly: the "skip when nothing was consumed"
  check compared the wrong cursor pair, so a failed terminal that reset the matched-but-not the
  consumed cursor could make a following repetition wrongly treat its body as a no-op and accept
  input it should have rejected (e.g. `(T) ['x'] (U) 'ab'` incorrectly accepting `"ab"`). The
  check now requires the consumed and matched cursors to coincide before skipping. Found by the
  Rust conformance CI job's cross-language corpus, not by either implementation's own test suite
  (#302).
- `UBNFMapper`'s hand-written `toAtomicElement`/`toQuantifiedRef` only ever used the first two
  identifiers of a dotted rule reference (`namespace = segments[0]`, `name = segments[1]`),
  silently dropping segments beyond the second for 3+ segment references even though parsing
  itself already accepted them. Both call sites now share a `buildRuleRef()` helper: the last
  identifier is always `name`, everything before it joins with `.` into `namespace` (#285).

### Performance
Six rounds of profiling work against issue #276/#292 targeted the packrat combinator runtime's
opt-in deferred-diagnostics mode (`ParseOptions.Diagnostics.DETAILED_ON_FAILURE`), using the
`complex` (332 B) and `complex-x64` (20,923 B, `complex` concatenated 64x) tinyexpression P4
fixtures. Each round is its own A/B session on a shared, noisy host (load average observed
7-49), measured as wall-clock minimum over repeated interleaved runs; a round's "before" number
is that round's own baseline run, not necessarily the previous round's "after" number, so
`complex`'s value moves within measurement noise round to round while `complex-x64` shows the
cumulative effect of shrinking allocation and the live object set:

| Round | Case | PR | What changed | `complex` before → after | `complex-x64` before → after |
|---|---|---|---|---:|---:|
| 1 | 32 | #281 | Stop allocating always-empty per-token/per-diagnostic-frame containers (-12% allocation) | 14.38 → 14.54 ms | 1,552.84 → 1,390.95 ms (-10.4%) |
| 2 | 33 | #286 | Token ranges without `CursorRange`; expected-source index without `IdentityHashMap` (-27% allocation) | 12.28 → 9.95 ms (-18.9%) | 1,276.26 → 989.86 ms (-22.4%) |
| 3 | 34 | #287 | Stop building `DETAILED_ON_FAILURE` bookkeeping the mode never reads (#263) | 8.109 → 6.294 ms (-22.4%, median) | 664.836 → 568.791 ms (-14.4%, median) |
| 4 | 35 | #289 | Evict packrat memo entries outside the backtracking window (peak entries 102,054 → 8,424 on x64) | 5.920 → 5.998 ms (±noise) | 558.187 → 498.397 ms (-10.7%) |
| 5 | 36 | #291 | Shrink the retained CST itself: source views, shared empty lists, unboxed value objects (-33%/-40% retained memory) | 6.673 → 5.794 ms (-13.2%) | 550.735 → 466.352 ms (-15.3%) |
| 6 | 37 | #302 | Runtime FIRST-set candidate exclusion (rule evaluations -41%, transactions -47% on x64) | 7.129 → 5.087 ms (-28.6%) | 419.701 → 370.888 ms (-11.6%) |

Across the six rounds, `complex-x64` wall-clock minimum went from round 1's baseline (~1,553 ms)
to round 6's result (~371 ms) on this host; allocation, GC pause time, and operation counts each
fell by roughly a third to a half per round and are the more load-independent evidence for the
improvement (see `docs/performance-tuning-ja.md` cases 32-37 for the full JFR/GC-log breakdown).
**Issue #292's target of `complex-x64` ≤ 350 ms in deferred mode was not confirmed on this shared
host** — the best observed minimum was 370.9 ms; subtracting GC pause and extrapolating the
round's CPU-time improvement onto round 5's quieter-host baseline (466 ms) estimates roughly
290 ms, but this has not been directly measured.

Default (`DETAILED`) diagnostics mode was not the target of this work and is deliberately
untouched by the FIRST-set exclusion (round 6 changes zero instructions on that path). Round 6
re-verified no regression: operation counts and allocation are bit-identical between base and
candidate, and wall-clock time on the four fixtures moved by -0.5% to +4.8% (noise), e.g.
`complex-x64` 667.4 ms → 658.6 ms.

### Deprecated
- Nothing is removed in this release. `Token.tokenString`/`tokenRange` (deprecated since an
  earlier release in favor of `sourceRange()` and related accessors) remain as working bridges;
  their removal is deferred to 4.0, consistent with this being a backward-compatible minor
  release.

### Tests
- The spec-derived UBNF oracle is now a permanent test on both implementations. 129 cases derived
  from the normative sentences of `unlaxer-dsl/specs/{ubnf-syntax,annotations,validation}.md`
  (origin: the sibling `ubnfc` repository; see `spec-corpus/ubnf/SOURCE.md`) are committed under
  `unlaxer-dsl/src/test/resources/spec-corpus/ubnf/` and driven by `UbnfSpecCorpusTest` (Java
  bootstrap: 126 cases through `UBNFMapper` and `GrammarValidator`, including canonical-AST
  expectations) and `rust/unlaxer-ubnf/tests/spec_corpus.rs` (Rust frontend: the 108 parse-scope
  cases) from the same fixture files. Both tests also verify that every cited heading and sentence
  still exists verbatim in the spec, so editing the spec breaks this repository's tests rather
  than the sibling's. One documented deviation is pinned with its observed behaviour
  (`quantifier/huge-bound`: the Java mapper throws `NumberFormatException` before
  `E-BOUNDED-OVERFLOW` can be reported).
- `ParseEqualityGoldenTest` turns the round 3-5 one-off equality dumps into a committed golden
  file. 35 inputs x {shipped, memo-safe grammar} x {DETAILED, DETAILED_ON_FAILURE} x
  {memo OFF, SAFE_FAILURES} = 280 combinations dump the whole CST (kinds, parsers, source kinds,
  offsets, ranges, code point and char lengths, child counts, source strings), the memo and
  transaction counters, and every `ParseFailureDiagnostics` getter. Regenerate with
  `-Dunlaxer.golden.regenerate=true`.
- `ParserScalingSmokeTest` pins the "the parser itself is linear" result of cases 32-36 with
  load-independent counters: transactions, memo hits and entries, and `getThreadAllocatedBytes`
  must not grow by more than x1.3 per byte between x1, x4 and x16 concatenations, for both a
  generated parser (with memoization) and the shipped UBNF bootstrap.
- Non-BMP coverage for the offset conversions: `LSPNonBmpOffsetTest` drives a generated LSP server
  and pins that code point offsets become UTF-16 offsets before they reach `Position`, and
  `UbnfNonBmpOffsetTest` pins the bootstrap's line/column reporting across surrogate pairs. The
  DAP side was already covered by `DAPNonBmpLineMappingTest` and the Rust side by
  `rust/unlaxer-ubnf/tests/frontend.rs`.

## [3.0.15] - 2026-09-01

### Added
- Generated Mappers expose `mapParsedToken(Token[, preferredAstSimpleName])` and return both the selected token and mapped AST. Consumers can map an existing parse tree without reflection into private mapper methods or state.
- Public parser boundary behavior now has regression coverage for source cursors, repeat bounds, case-insensitive words, and supplementary code points.
- Java grammar settings can explicitly certify stateless custom token aliases for safe failure memoization with repeatable `@memoSafeToken: ALIAS` declarations; invalid, duplicate, and non-simple aliases are rejected deterministically.

### Deprecated
- Correctly spelled public APIs now replace `Source.sourceToStgring()`, `NonTerminallSymbol`, and `HierarcyLevel`. The misspelled symbols remain as source- and behavior-compatible deprecated bridges and will not be removed before 3.2.0.

### Changed
- `ScopeStore.addReference` / `addDiagnostic` no longer advance the memoization state version.
  References and symbol diagnostics are write-only during parsing (read after the parse), so
  recording them cannot change what a memoized rule produces; advancing the version on every
  `$var` reference made the rest of the parse miss the memo table. tinyexpression's five-level
  nested `if` formula parses in about 0.1 s instead of 4-6 s with `Memoization.SAFE_FAILURES`
  (#269). Declarations and scope depth still advance the version.
- Maven Central publication now defaults to bundle-only mode and requires the organization-wide monthly release guard to opt into upload. The Central publishing plugin is updated to 0.11.0 so token identifiers are not written to release logs.

### Fixed
- The `javaStyle` whitespace profile now generates both line and block comment parsers.
- Generated DAP adapters convert parser code-point offsets to UTF-16 coordinates, including non-BMP source characters.
- Rule/token parser-name collisions are diagnosed for regex, negation, and character-range tokens, and their duplicate wrappers are not emitted.
- `MappedSingleCharacterParser` no longer indexes its ASCII lookup table for non-ASCII input in inverted mode.
- The MCP server rejects unsafe input/output paths instead of allowing traversal outside its intended roots.

---

## [3.0.14] - 2026-08-26

### Added
- Generated DAP adapters can now override `resolveDebugSource(...)` to select a line-aligned DSL slice from a container document while retaining the original file path, line mapping, and breakpoint coordinates. The default hook preserves the prior whole-file behavior.

---

## [3.0.13] - 2026-08-26

### Added
- Generated LSP syntax diagnostics now expose the stable code `ULX-PARSE-001`, the farthest failure position, expected tokens/hints/parsers, and the deepest matched rule. The same values are included in `Diagnostic.data` as a deterministic repair envelope for editor extensions and LLM clients.
- Grammar validation now rejects rule/token names that resolve to the same generated parser class with `E-RULE-TOKEN-NAME-COLLISION`, preventing a generated parser from silently recursing into itself at runtime.
- Generated DAP adapters expose their runtime-variable refresh hook to language-specific adapters, allowing a typed application context to be edited and re-evaluated without hand-editing generated code.

### Fixed
- Generated LSP servers now diagnose failed empty input and underline only the failing character (or the zero-width EOF position) instead of marking the entire remaining document. Parser code-point offsets are converted to LSP UTF-16 positions, including after non-BMP characters. Hover uses the same actionable parse message as diagnostics.
- Railroad SVG node IDs are now deterministic traversal IDs instead of JVM identity hashes, so regenerating an unchanged grammar no longer creates review noise for humans or LLMs.

---

## [3.0.12] - 2026-08-26

### Added
- **Runnable generated DAP/VSIX path**: `DAPLauncherGenerator` now emits a concrete stdio launcher with `main()`, so a UBNF project generated with `DAP,DAPLauncher` can be started directly from a VSIX. The scaffold and TinyCalc example default to AST stepping and entry stop, and a generated-adapter smoke test covers launch, stop, stack, and variables.
- **Application runtime hook for generated DAP adapters**: generated adapters expose `runtimeVariables(source, runtimeMode, launchArguments)`. UBNF continues to generate protocol, source mapping, breakpoints, and structural stepping; language-specific evaluation and typed variables can be supplied without coupling `unlaxer-dsl` to an application runtime.

### Changed
- Java generated parsers now expose immutable, default-off `ParseOptions` with
  `Memoization.SAFE_FAILURES`. Generated dependency analysis marks only exact classes proven free
  of scope, declaration, back-reference, custom-parser, and other state-dependent behavior;
  failures replay rule-local diagnostics, successes are never cached, and the deprecated
  `enableMemoize()` / `memoize()` adapters obey the same fail-closed policy (#194).
- DAP launch uses standard `program` with `formulaSource` retained as a compatibility alias, and separates execution `runtimeMode` from structural `steppingMode`.
- AST stepping fails explicitly when AST mapping is unavailable instead of silently switching to token stepping.
- `StringSource.peek` no longer double-allocates: it returned `new StringSource(this, subSource(...), offset)`, wrapping an already-equivalent `subSource` in a second `StringSource` (a redundant String + int[] copy on every peek — a hot path in deeply nested grammars). Now returns the single `subSource` directly. Byte-for-byte equivalent; full `unlaxer-common` suite green (108 files). NOTE: this halves peek allocation but does **not** by itself bring the deeply nested-`if` formula (tinyexpression #19 example 5) under a second — that case is GC/allocation-bound and needs dedicated profiling (its cost is not `(rule,position)` re-derivation, which memoization already removes).

---

## [3.0.10] - 2026-06-28

### Added
- **Opt-in packrat memoization** (`unlaxer-common`, issue #40). Enable per parse session via `parseContext.enableMemoize()` or `new ParseContext(source, ParseContext.memoize())`. Memoizes the outcome of parsing a rule (`ChainInterface`/`ChoiceInterface`/`AbstractParser`) at a position, keyed by `(parser identity, consumed, matched, tokenKind, invertMatch)`, collapsing the exponential backtracking that ambiguous-paren expression grammars trigger (downstream hang in opaopa6969/tinyexpression#19). **Off by default — default parsing is byte-for-byte unaffected** (full `unlaxer-common` suite green: 108 test files, 0 failures).
  - **Failure memoization**: a rule that already failed at a position cannot succeed on a retry, so the retry short-circuits instead of re-deriving the whole sub-tree. A failing input that was ~2^depth (≈11.5s at depth 18, intractable beyond) parses in milliseconds. A `TransactionListener` (scope tree / declarations / back-reference) is never failure-memoized, since its outcome can depend on mutable scope state.
  - **Success memoization**: a rule that already succeeded at a position replays its cached tokens (deep-copied via `Token.deepCopy()` — `parent` is mutable, so shared instances would corrupt the tree) and advances the cursor, instead of re-deriving. Only applied to **success-memoizable** rules — those whose sub-tree contains no `TransactionListener` — so scope/declaration/back-reference side effects are never skipped. Token-tree parity (on vs off) is verified by test. NOTE: because expression rules that reference variables embed a `@backref` (`VariableRef`) listener, they are excluded from success memoization; failure memoization already collapses the exponential for those grammars (see `docs/packrat-memoization.md`).

---

## [3.0.9] - 2026-06-27

### Fixed

- **Multiple non-assoc rules mapping to one AST class only generated from one rule (tinyexpression #32, nested slice)**: when two `@mapping` rules target the same class with DIFFERENT capture structures — e.g. `SliceExpr`: `SliceBaseExpression`'s `@value` is a `SliceBaseReceiver` while `SliceNestedExpression`'s `@value` is a `SliceBaseExpression` (the mapped class itself) — the generated `to<Class>` was emitted from a single representative rule and mis-resolved tokens of the other rule (a nested slice `'gateman'[::-1][0:4]` dropped the inner `[::-1]`, grabbing the innermost receiver). `emitPlainMappingBody` now dispatches each additional non-assoc rule by `token.parser.getClass()` (resolution extracted to `emitPlainMappingResolution`), with the representative rule as the unguarded fallback — exactly one rule is guarded and the other falls through, so the result is correct regardless of representative choice. Single-rule and structurally-identical multi-rule classes (e.g. `IfExpr`'s `ArgumentTernary`) are behavior-unchanged.
- **`findCapturedToken` fallback leaked an absent capture into a nested sub-expression**: the global descendant fallback let an outer slice's ABSENT `@step` (`[0:4]`) match the inner `[::-1]`'s step. The fallback is now a BOUNDED descendant search (`findDescendantsBounded`) that stops at `CAPTURE_BOUNDARY_PARSERS` — the set of all rule parser classes that map to their own AST node — so a capture missing at this level cannot cross into a separate captured sub-node. Captures genuinely nested under anonymous wrappers (Optional/Group/Repeat) still resolve. `MapperRuleEmitter.emitUtilities` now takes `(parsersClass, mappedRuleNames)`.

---

## [3.0.8] - 2026-06-27

### Fixed

- **Mapper captures used a global descendant index that miscounted across nesting (tinyexpression #32, load-bearing `if` shadow)**: scalar/optional capture resolution emitted `findDescendantByIndex(token, ParserClass, n)`, which recurses through ALL descendants. When the captured parser class also appears nested inside a *sibling* capture's subtree, the global Nth-of-class index points at the wrong node. Concretely, `IfExpression`'s `@thenExpr`/`@elseExpr` (`Expression`) were mis-resolved to an `Expression` nested inside the `@condition` — e.g. `if(min(0,0)==0){1}else{0}` mapped `thenExpr` to a `0` from the condition instead of the literal `1`, so the pure-AST evaluation took the wrong branch. Captures are direct children of the rule's Chain, so resolution is now **structural-position based**: new `findCapturedToken` prefers the rule token's direct children (`findDirectDescendants`) and only falls back to the global descendant index when no direct child of the class exists — backward-compatible where the old index was already correct. Fixes if-branch and slice-index resolution on the AST path (downstream tinyexpression: `min`/`max` and many `if(...)` cases now evaluate faithfully without the source shadow).
- **`@name`/identifier-token captures resolved to empty on the AST path (#43 family; tinyexpression #32)**: for a fully-qualified token parser, the parse tree holds the generated *wrapper* subclass (`<Grammar>Parsers.IdentifierParser`, per ParserTokenEmitter / `resolveParserClass` "Plan S"), but `MapperElementUtil.parserClassLiteral` referenced the base `org.unlaxer.parser.clang.IdentifierParser`. Since `findDescendants` matches by exact `getClass()`, the capture silently came back empty (e.g. `VariableRefExpr.name`, import `@alias`/`@method`), and only the source-snippet shadow recovered it. It now mirrors `resolveParserClass` exactly: the wrapper class for fully-qualified token parsers, the base class for short-named ones.

---

## [3.0.7] - 2026-06-26

### Fixed

- **Associative folds flattened transparent-choice operands to source text (#43 family; tinyexpression #32)**: a `@leftAssoc`/`@rightAssoc` rule whose operands reference a transparent mapped choice with no `@mapping` of its own (e.g. `StringExpression ::= StringTerm @left { '+' @op StringTerm @right }`, where `StringTerm ::= StringMatchExpression | SliceExpression | VariableRef | …`) inferred its operand fields as `String` and emitted `stripQuotes(firstTokenText(token))`, silently dropping the matched node. Such operands are now inferred as `Object` and resolved to their real AST node via the existing `mapTransparentValue(token)` helper. The same widening applies to comparison rules over transparent choices (e.g. `BooleanEqualityExpression ::= BooleanComparable @left EqualityOp @op BooleanComparable @right`). Downstream (tinyexpression #32) this makes string concatenation and boolean-equality operands evaluate faithfully on the AST instead of via a source re-parse.
  - `MapperTypeResolver.inferTypeFromElement` and `ASTGenerator.inferTypeFromElement` now yield `Object` (not `String`) for a reference to a transparent mapped choice, via the new `MapperTypeResolver.isTransparentMappedChoice` (same ≥2-distinct-mapped-alternatives criterion as `MapperElementUtil.isTransparentMappedChoice`).
  - `MapperRuleEmitter`'s assoc-fold emission now maps left/right operands through `mapExpressionForTargetType` (which routes `Object` + transparent choice to `mapTransparentValue`), delegating to the prior `mapExpressionForElement` behavior for AST-class / `String` operand types — so number-style and node-operand folds are unchanged.

---

## [3.0.6] - 2026-06-26

### Fixed

- **MapperGenerator dropped heterogeneous `@value` captures to source text (#43 family)**: a `@value` bound to a transparent choice rule with no `@mapping` of its own whose alternatives map to several different AST classes (e.g. `BooleanFactor ::= … | BooleanComparable @value`, where `BooleanComparable ::= InMethod | IsPresentFunction | …`) was emitted as `stripQuotes(firstTokenText(token))`, silently flattening the matched node (an `InExpr`, `IsPresentExpr`, …) to its source string. The generated mapper now resolves the real node via a new `mapTransparentValue(token)` helper (`mapToken` → `findBestMappedToken` → text fallback), so the `Object`-typed field carries the actual AST node. Downstream (tinyexpression #32) this makes `.in()` / `isPresent` / dot-predicate boolean factors inside `if(...)` conditions evaluate faithfully on the AST instead of via a source re-parse. New `MapperElementUtil.isTransparentMappedChoice` gates the change (≥2 distinct mapped alternatives → `Object` field, so emitting a node-or-text value is type-safe). Golden mapper snapshots updated.

---

## [3.0.5] - 2026-06-25

### Fixed

- **MapperGenerator collapsed heterogeneous assoc operands to `firstTokenText` (#43 family)**: left-/right-associative rules (`@leftAssoc`/`@precedence`) whose operands were function or conditional factors (e.g. `abs(-3)+pow(2,3)`) dropped the function node or recursed into `StackOverflowError`. Operands are now mapped to their real AST node via `mapAssocOperand*` (#43 case 1).
- **Variadic `{ ',' X @rest }` capture re-collected the leading scalar (#43 case 3)**: a variadic list re-walked the first operand, so e.g. range-membership checks evaluated as always-true. The repeat capture now skips the leading scalar.
- **Generated `findDescendants` recursed past rule boundaries**: it collected nested matches, so `findDescendantByIndex(StringExpr, 1)` could pick a deeply-nested literal instead of the rule-level operand, breaking `node.left()/right()` resolution (e.g. string comparison). It now collects rule-level matches only.

### Added

- **Rich UBNF VS Code extension** (`ubnf-vscode` 0.2.0): the UBNF grammar editor is now on par with the tinyexpression extension. `UBNFLanguageServerExt` wires `GrammarValidator` into live diagnostics (all `E-*`/`W-*` codes incl. left-recursion), adds quick fixes (`W-TOKEN-UNRESOLVED` → insert fully qualified parser class), context-aware completion (annotation snippets, bundled parser FQNs, declared rule/token names, block snippets), hover docs for annotations and rules, go-to-definition / references / rename / linked editing, document outline, folding, signature help for annotation arguments, and a full semantic-token highlighter. The TextMate grammar was rewritten (15 scopes), client-side snippets added, and the extension now reports server start failures.

### Fixed (ubnf-vscode)

- **ubnf-vscode server jar was unlaunchable**: the shaded jar's `Main-Class` pointed at the abstract generated `UBNFLspLauncher` (no `main`). It now points at `UBNFLspLauncherExt`.

---

## [3.0.4] - 2026-06-12

### Fixed

- **Regression in 3.0.3: `@scopeTree`/`@declares`/`@backref` scope features silently broken** (found by tinyexpression downstream verification): `ChainInterface.parse()`'s self-notification (introduced in 3.0.3 via #31) passed the raw pre-collect child token list to `onCommit`, while the dispatcher path passed the collected rule token. Generated listeners therefore never registered symbol declarations — LSP definition / linked-editing / hover-set / completion features broke. Self-notification now lives in `TransactionListenerContainer` (the single source of begin/commit/rollback events), guaranteeing payload parity for all parser types. `ChainInterface.parse()` is reverted to its 3.0.2 body, which also removes an unconditional `TokenList` copy on every failed chain parse (performance).
- `ScopeStore.registerDispatcher` is now a deprecated **no-op**: the container's self-notification makes forwarding redundant, and keeping the dispatcher active would double-notify. Existing callers remain source- and behavior-compatible.

### Notes

- Downstream verification: tinyexpression `p4-smoke` (86 tests) and LSP module smoke (25 tests) pass against 3.0.4; both had failures against 3.0.3.

---

## [3.0.3] - 2026-06-12

### Fixed

- **`ParseContext.peek(CodePointIndex, CodePointIndex)` infinite recursion** (#30, #31, #32): the overload delegated to itself and threw `StackOverflowError` when called. It now delegates to the source.
- **`SingleCharacterParser` supplementary code point handling** (#30, #31, #33): matching is now code-point based via a new primary `isMatch(int codePoint)` hook; `isMatch(char)` remains as a `@Deprecated` backward-compatible bridge for existing subclasses. `WildCardCharacterParser` continues to match supplementary characters (e.g. emoji).
- **`ParserCursor.addMatchedPosition(Index)` infinite recursion** (#37): found by the newly introduced Error Prone check; now converts to `CodePointOffset` and delegates.
- **Generated `@declares`/`@backref` listeners** could throw `NoSuchElementException` on partially-built token structures: `ParserRuleEmitter` now emits `getChildWithParserAsOptional(...).orElse(null)` instead of the throwing `getChildWithParser(...)`.

### Added

- **`TransactionListener` auto-notification** (#30, #31, #34): `ChainInterface.parse()` now calls `onBegin`/`onCommit`/`onRollback` directly on parsers that implement `TransactionListener`. The `ScopeStore.registerDispatcher` workaround is still supported and now skips `ChainInterface` implementors to avoid double notification.
- **Left-recursion warnings in the codegen pipeline** (#36): `CodegenMain`/`CodegenRunner` now report `W-LEFT-RECURSION` issues through the standard validation report machinery (stderr summary, `--strict`, `--fail-on warning`, report files). New structured API: `GrammarValidator.detectLeftRecursionIssues(GrammarDecl)`.
- **`W-TOKEN-UNRESOLVED` fully-qualified-name suggestions** (#36): when a token declaration uses an unqualified parser class name that exists in a bundled parser package, the warning hint lists the candidates (e.g. `Did you mean 'org.unlaxer.parser.elementary.NumberParser'?`).
- **Migration guide** (#35): `docs/migration-2.x-to-3.x.md` (+ Japanese) consolidating all 2.x → 3.x breaking changes and a pre-flight validation procedure, based on downstream feedback (#27, #28).
- **Static analysis in CI** (#37): Error Prone (bug-class ERROR checks) + SpotBugs (`threshold=High`, baseline in `config/spotbugs-exclude.xml`) via the `static-analysis` Maven profile.

### Notes

- **3.0.2 was never published to Maven Central** (#27); its changes are included in this release. Upgrade directly from 3.0.1 to 3.0.3.
- **The parent POM `org.unlaxer:unlaxer-parser` is published again as of this release.** The 3.0.x child POMs previously referenced a parent version absent from Central (latest published parent was 2.8.0).
- The 3.0.0 "Removed" section below was amended retroactively: `new StringSource(String)`, `StringBase`/`StringSource2`/`StringIndexAccessor*`, and `WildCardStringTerninatorParser` were removed in 3.0.0 but previously undocumented (#27, #28).
- README now documents the API deprecation policy and clarifies the `foundation-poisonpills` artifact status.

---

## [3.0.2] - 2026-04-20 (not published to Maven Central — see 3.0.3)

### Added

- **Left-recursion detection** (#25, #26): `GrammarValidator.validateWithWarnings(GrammarDecl)` new method that detects direct and indirect left-recursive cycles in a grammar and returns `Optional<List<String>>` warnings. **Warning only — never throws.** Existing grammars continue to parse without modification.
- **`@Generated` annotation** (#24): All codegen output files now carry `@javax.annotation.processing.Generated("<GeneratorClass>")`. Enables IDEs and tools (e.g. Checkstyle, SonarQube) to skip generated code. No breaking API change.

### Notes

- No API changes from 3.0.1. Safe to upgrade **from 3.0.1** without code changes.
- Projects upgrading from **2.x** must review the [3.0.0 breaking changes](#300---2026-04-18) below and the [2.x → 3.x migration guide](./docs/migration-2.x-to-3.x.md). Earlier revisions of the 3.0.0 entry omitted several removals (e.g. `new StringSource(String)`); they are now listed under 3.0.0 Removed (reported by downstream feedback #27, #28).
- CI workflow already present at `.github/workflows/maven.yml`; no new workflow needed.

---

## [3.0.1] - 2026-04-19

### Fixed

- **Simple wrapper generation**: `ParserGenerator` now skips generating a Simple wrapper class when the wrapper name conflicts with an existing rule name (issue #22). This was causing a compile error in grammars where a rule and its derived wrapper shared the same identifier.

### Notes

- No API changes from 3.0.0. Safe to upgrade from 3.0.0 without code changes.
- Downstream projects still on **2.x** should review the [2.8.0 → 3.0.0 breaking changes](#3-0-0---2026-04-xx) before upgrading.

---

## [3.0.0] - 2026-04-18

### Added

- **Bootstrap / self-hosting**: `unlaxer-dsl/grammar/ubnf.ubnf` (the UBNF grammar written in UBNF) now drives generation of `UBNFParsers.java`, `UBNFAST.java`, and `UBNFMapper.java` inside `org.unlaxer.dsl.bootstrap.generated`. The hand-written bootstrap files are retained as a verification target but are no longer the authoritative source.
- **`@enum` annotation**: Generate Java `enum` types from grammar rule alternatives. Replaces hand-written switch boilerplate in evaluators.
- **`@commonField` annotation**: Lift shared fields from multiple `@mapping` variants into a common sealed-interface method.
- **`AtomicElement` re-architecture**: `UBNFAST` body types now use a sealed `AtomicElement` hierarchy; `QuantifiedRef` covers postfix quantifiers (`?`, `*`, `+`) uniformly.
- **Token type inference**: `NumberParser` tokens are now inferred as `int` in `ASTGenerator` and `MapperTypeResolver`, eliminating manual casts.
- **Plan S — Simple token wrappers**: For every token rule without a `@mapping`, a lightweight value-record wrapper (e.g., `NumberToken(int value)`) is generated, making AST nodes fully typed without boilerplate.
- **Grammar `@import`**: Import rules from another `.ubnf` file with `@import alias from 'path'`. Enables grammar composition and shared rule libraries (issue #9).
- **Incremental parsing**: LSP `didChange` events are now connected to an incremental parse layer, reducing re-parse cost on keystroke (issue #10).

### Changed

- **`CodegenMain` replaces `UbnfCodeGenerator`** as the CLI entry point. Update your Maven `exec-maven-plugin` configuration:
  - Old: `<mainClass>org.unlaxer.dsl.UbnfCodeGenerator</mainClass>`
  - New: `<mainClass>org.unlaxer.dsl.CodegenMain</mainClass>`
- **`UBNFAST.TokenDecl`** is now a sealed interface (`Simple` / `Until` / `Negation` / `Lookahead` / `NegativeLookahead`). Code that `instanceof`-checks `TokenDecl` against the old class must be updated.
- **`@mapping` params order** is now strictly positional and validated at codegen time. Grammars with out-of-order `params=` lists will produce a build warning and may generate incorrect mappers.
- `groupId` and `developers` are now explicit in child POM files (Maven Central coordinate resolution fix).

### Removed

- `UbnfCodeGenerator` (old CLI class) — removed. Use `CodegenMain`.
- **`new StringSource(String)`** (single-argument constructor) — removed during the StringSource/StringSource2 unification. Use `StringSource.createRootSource(String)` instead. *(Added to this entry retroactively — reported by tinyexpression, #28.)*
- **`StringBase`, `StringIndexAccessor`, `StringIndexAccessorImpl`, `StringSource2`** — removed; replaced by Java 21 standard APIs and the unified `StringSource` (#7). *(Added retroactively — reported by onigiri-parser, #27.)*
- **`WildCardStringTerninatorParser`** (typo class name) — removed; use the correctly spelled `WildCardStringTerminatorParser`. Note the constructor signature is `WildCardStringTerminatorParser(boolean, Parser)`. *(Added retroactively — #27, #28.)*

### Downstream Drift Warning

> The following projects were validated against **2.x** and have not been tested against 3.0.0 / 3.0.1. Breaking changes in `CodegenMain`, `UBNFAST`, and `@mapping` params ordering may affect them.
>
> - [tinyexpression](https://github.com/opaopa6969/tinyexpression) — last validated 2.8.0
> - [onigiri-parser](https://github.com/opaopa6969/onigiri-parser) — last validated 2.6.0
> - [fraud-alert](https://github.com/opaopa6969/fraud-alert) — last validated 2.8.0

---

## [2.8.0] - 2026-04-10

### Added

- `@scopeTree` / `@declares` / `@backref` annotations: semantic scope modeling for symbol definition, resolution, and backreference constraints in generated LSP diagnostics.
- UBNF extension Tier 1–4 completions: `UNTIL`, `+` quantifier, `NEGATION`, `LOOKAHEAD`, `NEGATIVE_LOOKAHEAD` token forms (see `UBNF-EXTENSION-ROADMAP.md`).
- `IntegerValue.lessEquals` fix + `CodePointIndex.of(int)` / `CodePointIndex.ZERO` (issue #15, #16).

### Changed

- `WildCardStringTerminatorParser` now takes a constructor argument for the terminator string (breaking change for direct users of this elementary parser).

---

## [2.6.0] - 2026-03-15

### Added

- Self-hosting milestone: `ubnf.ubnf` can be processed by unlaxer-dsl to generate all six artifact types (Parsers, AST, Mapper, Evaluator, LSP, DAP). See `docs/ubnf-self-hosting.md`.
- Railroad diagram export (`RailroadMain`, `UBNFToRailroad`).
- BNF converter (`UBNFToBNFConverter`) for documentation tooling.

### Fixed

- `IntegerValue.lessEquals` off-by-one.

---

## [2.0.0] - 2026-01-20

### Added

- Parser IR (`ParserIrDocument`, `ParserIrAdapter` SPI) — a parser-agnostic intermediate representation allowing non-UBNF parsers to plug into the codegen pipeline.
- `GrammarToParserIrExporter` — exports UBNF grammar rules as ParserIR nodes with annotations.
- `ParserIrConformanceValidator` — validates IR documents against the v1 schema.
- `GrammarValidator` — static analysis of token declarations and rule references, emitting structured warnings (e.g., `W-TOKEN-UNRESOLVED`).

### Changed

- Minimum Java version raised from 17 to **21**.
- `unlaxer-dsl` package root reorganized: `codegen/`, `bootstrap/`, `ir/`, `runtime/` subpackages.

---

## [1.0.0] - 2025-09-01

### Added

- Initial public release of `unlaxer-common` and `unlaxer-dsl`.
- Core parser combinators: `Chain`, `Choice`, `ZeroOrMore`, `OneOrMore`, `Optional`, `NonOrdered`, `Not`, `Flatten`.
- Elementary parsers: `SingleCharacterParser`, `WordParser`, `NumberParser`, `QuotedParser`, `EndOfSourceParser`, `WildCardStringParser`, and more.
- UBNF grammar format with `@root`, `@mapping`, `@leftAssoc`, `@rightAssoc`, `@whitespace`.
- Code generators: `ParserGenerator`, `ASTGenerator`, `MapperGenerator`, `EvaluatorGenerator`, `LSPGenerator`, `DAPGenerator`.
- Published to Maven Central.

# Java 公開 parser API と Rust の対応表

基準: `origin/master` の `ce26e97915faa65c706c0f90aad7e9769be71bba`（2026-12-11）。親 [#716](https://github.com/opaopa6969/unlaxer-parser/issues/716) / [#111](https://github.com/opaopa6969/unlaxer-parser/issues/111)。

第1段は棚卸し・対応表・子 issue 分割。runtime の変更や全API parity の完了宣言ではない。

## 列挙範囲と更新

- `unlaxer-common/src/main/java/org/unlaxer/parser/**/*.java` の全階層（combinator / elementary / posix / referencer に加え ascii / clang / incremental と root package）。public class だけでなく interface / enum / record / 公開nested型も含む。
- 関連境界は `org/unlaxer/Parser*.java`、`*Tag*.java`、Name / Parsed / Token / TokenKind / TokenList / TokenPredicators / TransactionElement / CapturedValue / Committed / TypedToken / TokenEffecterWithMatcher と、`context` / `capture` / `reducer` / `listener` package の全階層（ParseContext が実装する interface、ParseOptions、失敗診断、name snapshot、portable metadata、capture snapshot、memo 設定、reducer、listener）。package 単位で走査するため、これらへ新しい公開型を足すと検査が失敗する。source座標一般・editor・DSL生成API全体は機能群表の範囲で、このparser宣言一覧には含めない。
- 公開 static method は factory の命名を推測せず utility も全件列挙。interfaceの暗黙publicも含み、overloadは引数型で分ける。constructor・instance method・field・合成enum values等は型行の動作監査に含め、個別宣言行は作らない。非公開outer内のpublic型、private/protected、コメント、文字列内の偽宣言は除く。
- JDK 21+ の javac parse-only AST を使用し、依存解決・ビルド・annotation processor・外部取得を行わない。追加ファイルは実ソースの再走査で検出する。判定は名前検索ではなくJava parse/構築処理とRust Expr/実行処理を読み、共通corpusと実行testの対応範囲を区別した。
- 初期機能群表は `79975781` 時点の `rust/FULL-SPEC.md`。これは機能単位の記録であり、この全宣言表による個別監査へ接続する。
- [機能群表](../rust/FULL-SPEC.md)・[既知差台帳](parity-ledger.md)の既存契約と未解決差も併読する。言語固有は検証不要という意味ではない。
- #848: 行境界4型の共通検証に続き、#846 の任意 terminator 付き反復で EmptyLine / WildCardLine の2型を検証。詳細は conformance/line-boundary/README.md。
- #853 first-predictors: `c8495067` を基準に公開 FIRST 照会を共通 corpus（conformance/first-sets）で検証。同 issue の legacy-not / core-combinators / empty-eof / graph-utilities は共通 corpus（conformance/core-combinators）で検証し、Java Not の写しとして `Expr::JavaNot` を追加。宣言の棚卸し基準revisionは据え置く。
- #851: tag・meta node・解析後の条件（meta-function / tag-wrapper / not-ast-node / parsed-predicate）を共通 corpus（conformance/cst-tags）で検証し、Rust に `unlaxer_runtime::cst` を追加。詳細は docs/cst-tags.md。
- #1216: 生成 mapper の `parseWithSourceMap(source).sourceSpanOf(text)`（文字の capture の元の CP 範囲）に当たる Rust の口は、生成 mapper の `map_with_source_map(&tree)?.source_span_of(text)`（`unlaxer_runtime::mapping::SourceMapped`）。field の文字列そのもので引き、同じ文字列・空文字列も区別する。`Ast` の型と `map` は変えない。単独・optional・list・入れ子の container・mapped node の中の文字列を、共通 corpus（spec-corpus/text-capture-spans）で Java と両生成器の Rust で照合する。DSL 生成 API なのでこの parser 宣言一覧の行には含めない。説明は rust/README.md。
#716 再監査（2026-12-11）: origin/master `ce26e979` に #1023・#852・#851・#716 のブランチを積んだ状態で、455宣言（型337・static118）を再走査した。対応済み393・言語固有62・未対応0・共通検証なし0。#716 本文が名指しした12項目はすべて対応済み。
この表の範囲外の公開型: `org.unlaxer` の `ast` / `base` / `editor` / `expressiontree` / `mapper` / `pipeline` / `source` / `util` 系 package と、root package の残り（座標・source・listener 以外の補助）。parser の公開 API ではないので #716 の対象にせず、機能群表（rust/FULL-SPEC.md）と既知差台帳で扱う。

```sh
python3 scripts/check-java-api-parity.py --list
python3 scripts/check-java-api-parity.py
python3 scripts/check-java-api-parity.py --write-doc
python3 scripts/check-java-api-parity.py --remap --write-doc
python3 -m pytest -q scripts/tests
```

JSON の apis は監査済み宣言の固定一覧。--write-doc は未登録宣言を自動承認せず失敗する。
新しい公開型・static overload、削除、signature 変更は実ソースとの集合比較で失敗する。
line は現行ソースから表示し、宣言の移動だけでは API 変更としない。根拠は監査時のコード・既存テストであり、今回それらを再実行したという意味ではない。
行を指す根拠は location と anchor（その行の先頭の宣言文字列。識別子の途中では切らない）を持ち、anchor がファイル内、scope があればその宣言の字下げブロック内で一意に一致する行を指していなければ失敗する。
参照先の行の挿入・削除でずれたら --remap が anchor から行番号だけを付け替える。付け替え後の全検査（anchor が見つからない・複数行に一致する・形式が不正な根拠、schema、公開 API の一致）が一つでも失敗すれば JSON も Markdown も書き換えず失敗し、宣言の改名・削除は人が再監査する。

## 状態と追跡

| 状態 | API 行数 |
|---|---:|
| 対応済み（記載した共通契約） | 398 |
| 対応あり・全API共通検証なし | 0 |
| 未対応（記載した動作） | 0 |
| 言語固有（移植境界あり） | 67 |

対応済みは記載した契約・fixture の範囲を指す。言語固有も免除ではなく、実用上同等な構築・移植境界の検証を子 issue で追跡する。
memo 安全宣言は既存 [#184](https://github.com/opaopa6969/unlaxer-parser/issues/184) に集約し、重複 issue は作らない。

## 子 issue

| issue | 意味単位・分割理由 |
|---|---|
| [#845 parity: parser構築・名前参照・identityのRust移植境界を共通corpusで固定する](https://github.com/opaopa6969/unlaxer-parser/issues/845) | 反射・Class/Supplier・lazy graph・名前参照の構築境界を一つの意味単位にする。Java機構を削除せず、Rustの明示Rule ID/registryへの移植と失敗条件を検証する。 |
| [#846 parity: 任意terminator付き反復のRust利用経路と共通corpusを追加する](https://github.com/opaopa6969/unlaxer-parser/issues/846) | body/terminatorの実行順序とcursor・CST・所有状態を一体で扱う。固定文字列JavaUntilだけで全Overloadを完了にしない。 |
| [#847 parity: 選択済みChoice・NonOrderedの再実行をRustと共通検証する](https://github.com/opaopa6969/unlaxer-parser/issues/847) | 過去に選んだbranch/occurrence順をtransactionalに保存・再実行する意味単位。文字列replayとは分ける。 |
| [#848 parity: 行頭・source先頭・行終端parserのRust利用経路を共通検証する](https://github.com/opaopa6969/unlaxer-parser/issues/848) | CR/LF/CRLF/EOFと初期cursorに依存する境界判定をまとめる。EmptyLine/WildCardLineの合成は任意terminator付き反復の子issueに依存する。 |
| [#849 parity: ASCII・POSIX・引用・括弧の公開parserをRustの字句構成と共通corpusへ対応付ける](https://github.com/opaopa6969/unlaxer-parser/issues/849) | 認識部品は既にあるため、公開文字集合・字句合成・抽出の共通oracleを追加し、不足だけ実装する。行頭や任意terminatorの基盤は別issue。 |
| [#850 parity: SuggestableParser・Suggestの候補と停止結果をRustで利用可能にする](https://github.com/opaopa6969/unlaxer-parser/issues/850) | parserのprefix候補算法、suggestedBy、Collectorのstoppedを一体で固定する。LSPの一般completionがあることだけで対応済みにしない。 |
| [#851 parity: parser tag・meta node・解析後CST predicateのRust移植経路を揃える](https://github.com/opaopa6969/unlaxer-parser/issues/851) | 共有parserのtagと原CST/reduced CST・解析後predicateの境界をまとめる。@skipとNotASTNodeの異なる子昇格を明示する。 |
| [#852 parity: MatchedTokenの履歴選択・slice・effectをRustのowned replayと共通検証する](https://github.com/opaopa6969/unlaxer-parser/issues/852) | 旧token selectorと派生wordのsource変換が一つの認識経路を作るためまとめる。新OwnedCapture/Replayの既存契約は保持する。 |
| [#853 parity: 公開combinatorの構築variant・wrapper・FIRST照会を共通corpusで固定する](https://github.com/opaopa6969/unlaxer-parser/issues/853) | 既存Expr経路を公開API行へ接続する共通検証。holder引数、Reverse overload、Classic Not、公開FIRST照会の不足は具体的に実装する。性能改善やmemo安全宣言は含めない。 |
| [#854 parity: ParseContext・解析結果・metadataの公開API利用経路を共通corpusで固定する](https://github.com/opaopa6969/unlaxer-parser/issues/854) | contextと返却された結果の所有/抽出境界を一体で検証する。既存portable metadata/recovery/cacheの契約を再利用し、raw Objectやstopped等の不足を明記して埋める。 |
| [#856 parity: 失敗診断・ParseOptions・RuleStack・RaisedFailureの公開APIを共通corpusで固定する](https://github.com/opaopa6969/unlaxer-parser/issues/856) | 失敗位置・期待候補・rule stack・raised failure・資源上限と、それを選ぶ ParseOptions の診断設定を一つの意味単位にする。既存 rule-stack/prior-matched/resource-abort の corpus を再利用し、TrialRecord 等の未比較項目と DiagnosticsSafety の移植境界を埋める。memo 設定は #854 と #184 に残す。 |

## issue #716 の重点12項目

| Java API | 個別判定・根拠 |
|---|---|
| `ChildOccursWithTerminator` | [対応済み（記載した共通契約）](#terminated-repeat) |
| `MatchedChoiceParser` | [対応済み（記載した共通契約）](#selected-choice) |
| `StartOfLineParser` | [対応済み（記載した共通契約）](#start-of-line) |
| `SuggestableParser / Suggest` | [対応済み（記載した共通契約）](#suggest) |
| `TagWrapper` | [対応済み（記載した共通契約）](#tag-wrapper) |
| `MetaFunctionParser` | [対応済み（記載した共通契約）](#meta-function) |
| `ReferenceByNameParser` | [対応済み（記載した共通契約）](#reference-by-name) |
| `NotASTNode` | [対応済み（記載した共通契約）](#not-ast-node) |
| `PredicateAnyMatchForParsedParser` | [対応済み（記載した共通契約）](#parsed-predicate) |
| `EscapeInQuotedParser` | [対応済み（記載した共通契約）](#escape-in-quoted) |
| `ParenthesesParser` | [対応済み（記載した共通契約）](#parentheses) |
| `MatchedNonOrderedParser` | [対応済み（記載した共通契約）](#selected-order) |

## 判定の根拠と利用経路

### construction

**対応済み（記載した共通契約）**。Java の Class/Supplier/newInstance factory・lazy children・共有instance と Rust の Rule index・RuleNames・OnceLock<SharedGrammar>・都度 share_grammar が同じ grammar を構築し、cases.tsv（通常/空/EOF/不完全/CRLF/非BMP、同一rule再利用、choice敗者、MatchOnly先読み、外側失敗後の再試行、consumed/matchOnly×invert、全memo/diagnostics）の cursor・失敗CP・RuleStack と、根の token・getOriginalTokens 相当・葉 token が一致する。中間 node は言語間で比較しない（Java は combinator token を持ち、Rust の Fragment は省く。meta-function の境界、#851）。代わりに各言語のテストが、中間 node を含む原 CST 全体が構築経路間で等しいことを検査する（Rust の Custom source 版 NotProbe は Expr が異なるので別群）。construction.tsv は factory の同一性・失敗時の非cache・(kind, class) key と kind なし key の等価・null kind の NullPointerException（既存挙動。Rust の key は Option で null がない）・lazy children の一回構築・独立context（Java の global scope map / Rust の set_state は次の context に残らず、graph は capture/scope/user state を持たない）・循環（Java eager は StackOverflowError。Rust の OnceLock 再入は現実装で deadlock するので実行しない。lazy/Rule index は成功）・左再帰の資源上限・RootParserIndicator の範囲を両言語で実行する。RootParserIndicator では、Java の getRoot/findFirstFromRoot（ReferenceByNameParser・ReferenceParser）・findFirstToParent/findParents・getPath・ParserHierarchy.isRoot・ParserPrinter が indicator で止まる。Rust は scope ごとに別 grammar と RuleNames を持たせ、外側の名前を scope の table に登録しない。どちらも失敗 RuleStack は呼び出し元の frame を保つ。newWithoutRecursive は入れ子の Chain/Choice の型と Name を保ち、tag は写さない（既存の挙動。tag は #851）。子が 1 つの Commit からその子を除くと、構築時に IndexOutOfBoundsException になる（Rust の移植では構築エラー）。parent pointer・ParserFinder/ParserPath の親走査・PseudoRoot・Name の kind 別等価は Java 固有で、`-` 行に理由と Rust の代替不変条件を記す。ChildOccurs と ParserPrinter は、Rust の Expr variant / RuleStack 上の adapter 例で実行する。StaticParser（ascii/elementary の具象 class が implements）・Initializable・ParserInitializer は呼び出し元のない marker である。instanceof や型引数からの参照がなく、ParserFactoryByClass/ParserFactoryBySupplier の initialize() 呼び出しはコメントアウトされている。観測できる動作がないことを marker-no-effect 行（initialize 0 回・同一 instance・通常 parse）で固定し、Rust には対応物を持たない。LazyInstance は Transaction.commit と MetaFunctionTokenReducer で CST に作用するので、meta-function 判定へ移した。凍結した共有 graph を別々の context で同時に解析する場合（#1007）も、shared-graph.tsv（参照の名前/predicate、nullable、再帰、Unicode、失敗後の再利用）・cases.tsv・RootParserIndicator の scope を両言語が 8 thread × 40 round で各行の期待値と照合する。Java は遅延 cache（ReferenceParser と Matched* の参照先、AbstractParser.root は不変 Optional 1 本、parserByName と ParserFactoryByClass の初期化 map は ConcurrentHashMap）を lock なしで公開し、初回の同時解決は各 thread が同じ結果を計算する。Rust は不変の Arc grammar を共有する。AbstractParser.parse を継承する利用者 parser の委譲先（createParser の結果）は、親の monitor の下で一度だけ作り、親を設定して子の list を差し替えて足してから volatile field で公開する（作成中の別 context は待ち、例外は何も公開しない）。Rust は委譲先を grammar の外の OnceLock に置き、両言語とも shared-graph.tsv を first-use と凍結済みで照合し、construction.tsv の lazy-delegate-* 行で一度だけの作成・失敗後の再作成を共通に、付け足し・走査・再入・cache 寿命・凍結前の検索を Java 固有行で固定する。同じ context の同時利用と、利用者が解析中に行う graph 変更は対象外。AbstractPropagatableSource.computedInvertMatch は TokenPrinter の (inverted) 表示だけが読む直前の呼び出しの値で、並行時は他の context の値になり得る（Rust に対応物はない）。context と結果の metadata は #854 で扱う。ClassAndKind(Class).kind() の NPE、newWithoutRecursive の子置換、ParserNameContext の同一instance重複拒否は #845 で修正した。

利用経路: `RuleNames::new([...])` で名前を宣言して `reference(name)` から `Expr::Rule(id)` を作り `share(rules)` で共有、または `static G: OnceLock<SharedGrammar>` + `get_or_init`。失敗し得る factory は成功後だけ cell を set し、kind 付き key は key ごとの共有値。identity は `Arc::ptr_eq`、token の生成元は `Node.rule == id`。 RootParserIndicator の scope は、scope 用の `RuleNames` と別の `SharedGrammar` を作り、外側の rule から `Expr::Custom` で `context.parse_shared_grammar(scope, 0, false)` を呼ぶ。Rule ID は発行した table で共有した grammar にだけ有効なので、rules を作り直すときは table と参照も作り直す。

実装: [rust/unlaxer-runtime/src/lib.rs#L406](../rust/unlaxer-runtime/src/lib.rs#L406)、[rust/unlaxer-runtime/src/lib.rs#L650](../rust/unlaxer-runtime/src/lib.rs#L650)、[unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L14](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L14)、[unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryBySupplier.java#L11](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryBySupplier.java#L11)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[rust/unlaxer-runtime/tests/parser_construction.rs](../rust/unlaxer-runtime/tests/parser_construction.rs)、[rust/unlaxer-runtime/tests/shared_grammar.rs](../rust/unlaxer-runtime/tests/shared_grammar.rs)

共通 fixture: [conformance/parser-construction/cases.tsv](../conformance/parser-construction/cases.tsv)、[conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)

追跡: [#845](https://github.com/opaopa6969/unlaxer-parser/issues/845)、[#851](https://github.com/opaopa6969/unlaxer-parser/issues/851)、[#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### reference-by-name

**対応済み（記載した共通契約）**。ReferenceByNameParser の root からの名前探索と Rust の構築時解決（RuleNames::reference、未登録は reference_or_never の never-match）が cases.tsv の再帰参照・未登録 alternative（choice敗者）・全kind/invert/memo/diagnostics で同じ結果になる。ParserNameContext と RuleNames の重複拒否（別parserの同名は両方拒否、同一rule/instanceの再利用は受理）・未登録 lookup・preorder 先頭一致・miss 後の再探索（Java は miss を cache しない。Rust は新しい table で rules を作り直して再解決する）、hit と root の cache（Java は hit を instance ごとに、root を最初の getRoot() で保持し、graph の変更や付け替えの後も自動では解決し直さない。Rust の共有済み grammar も Rule ID を変えない）、RootParserIndicator の範囲を construction.tsv で比較する。Rust の RuleNames は重複・未登録・宣言順不一致・範囲外の Rule index を構築エラーにする。ID は発行した table の grammar 専用で、作り直した rules に古い ID を流用すると、範囲内なら別の rule を指す（rule-names-stale-id）。そのため参照も作り直す。Expr::Custom の callback 内で使う index は検査できず、callback 側の責任とする。

利用経路: `let names = RuleNames::new(["Root", "Item"])?; names.reference("Item")?` → `Expr::Rule(1)`、`names.share(rules)?`。Java 互換の寛容な未登録は `names.reference_or_never("Missing")`。UBNF の `Root ::= Item;` は既存の生成経路。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceByNameParser.java#L29](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceByNameParser.java#L29)、[unlaxer-common/src/main/java/org/unlaxer/parser/AbstractParser.java#L209](../unlaxer-common/src/main/java/org/unlaxer/parser/AbstractParser.java#L209)、[unlaxer-common/src/main/java/org/unlaxer/parser/AbstractParser.java#L163](../unlaxer-common/src/main/java/org/unlaxer/parser/AbstractParser.java#L163)、[unlaxer-common/src/main/java/org/unlaxer/ParserNameContext.java#L13](../unlaxer-common/src/main/java/org/unlaxer/ParserNameContext.java#L13)、[rust/unlaxer-runtime/src/rule_names.rs#L90](../rust/unlaxer-runtime/src/rule_names.rs#L90)、[rust/unlaxer-runtime/src/rule_names.rs#L120](../rust/unlaxer-runtime/src/rule_names.rs#L120)、[rust/unlaxer-runtime/src/rule_names.rs#L153](../rust/unlaxer-runtime/src/rule_names.rs#L153)、[rust/unlaxer-runtime/src/lib.rs#L160](../rust/unlaxer-runtime/src/lib.rs#L160)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[rust/unlaxer-runtime/tests/parser_construction.rs](../rust/unlaxer-runtime/tests/parser_construction.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java)

共通 fixture: [conformance/parser-construction/cases.tsv](../conformance/parser-construction/cases.tsv)、[conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)

追跡: [#845](https://github.com/opaopa6969/unlaxer-parser/issues/845)

### reference-predicate

**対応済み（記載した共通契約）**。ReferenceParser の Predicate<Parser>（名前 equality と GrammarRule 名の任意 predicate）は最初の解析で一度だけ評価し、hit も miss も instance の寿命の間 cache する。Rust は predicate を構築時に一度だけ評価して `Expr::Rule(id)` か never-match を保持し、rules を拡張しても解決済み式を保つ。cases.tsv の両 predicate 経路と construction.tsv の miss cache・以後の評価0回・Referencer.AbstractReference の非cache探索で比較する。任意 Java class/instance predicate は、構築時に rule 名/metadata 上の predicate へ移す。

利用経路: `NAMES.iter().position(|name| predicate(name)).map_or(Expr::JavaEmptyWord, Expr::Rule)` を構築時に一度だけ評価する。毎回の探索（Referencer）は現在の rule vector への lookup 関数。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceParser.java#L72](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceParser.java#L72)、[unlaxer-common/src/main/java/org/unlaxer/parser/referencer/Referencer.java#L27](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/Referencer.java#L27)、[rust/unlaxer-runtime/src/lib.rs#L160](../rust/unlaxer-runtime/src/lib.rs#L160)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[rust/unlaxer-runtime/tests/parser_construction.rs](../rust/unlaxer-runtime/tests/parser_construction.rs)

共通 fixture: [conformance/parser-construction/cases.tsv](../conformance/parser-construction/cases.tsv)、[conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)

追跡: [#845](https://github.com/opaopa6969/unlaxer-parser/issues/845)

### meta-function

**対応済み（記載した共通契約）**。MetaFunctionParser は空 marker だが、MetaFunctionTokenReducer（`Parsed.getRootToken(true)`）の子昇格に作用する。createMetaOff（CreateMetaTokenSpecifier、旧綴り CreateMetaTokenSprcifier）は combinator の token を作らないので、同じ縮約を解析中に行うのと等しい。Rust は Classic 入口の combinator node を `CstNode::is_meta_function` で見分け、`Tree::reduced_ast(tags, true)` が原 CST を残したまま昇格した木を作る（#851）。CommittedReducer / AbstractTokenReducer を自作する経路は `Tree::reduced` に閉包を渡す。Committed の originalTokens は `TokenInfo::original_tokens`、TerminalSymbol / NonTerminalSymbol / NodeReduceMarker / CollectingParser は挙動のない marker または共通実装。AbstractTokenReducer が共有 parser の children を書き換え、再帰文法で StackOverflowError になる欠陥を直した。共通 corpus conformance/cst-tags/trees.tsv（原 CST・meta-off・AST view・tag 縮約・meta 縮約、空・EOF・CRLF・非BMP・入れ子・再帰）で両言語の木を照合する。LazyInstance（LazyOccurs 系）は昇格から外れ createMetaOff でも token を残す Java 固有の型で、construction.tsv の lazy-instance-meta-token 行に固定した。Rust で残したい combinator は `Tree::reduced` の閉包で Keep を返す。

利用経路: `context.parse_with_token_mode(...)` の node を `context.tree(node)` で木にし、`tree.reduced_ast(&RuleTags::new(), true)`。combinator を残さない通常の `Expr` 解析では、規則の node だけの CST が初めから得られる。docs/cst-tags.md。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/MetaFunctionParser.java#L3](../unlaxer-common/src/main/java/org/unlaxer/parser/MetaFunctionParser.java#L3)、[unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L125](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L125)、[unlaxer-common/src/main/java/org/unlaxer/reducer/MetaFunctionTokenReducer.java#L8](../unlaxer-common/src/main/java/org/unlaxer/reducer/MetaFunctionTokenReducer.java#L8)、[rust/unlaxer-runtime/src/lib.rs#L4757](../rust/unlaxer-runtime/src/lib.rs#L4757)、[unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSpecifier.java#L3](../unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSpecifier.java#L3)、[unlaxer-common/src/main/java/org/unlaxer/reducer/CommittedReducer.java#L6](../unlaxer-common/src/main/java/org/unlaxer/reducer/CommittedReducer.java#L6)、[unlaxer-common/src/main/java/org/unlaxer/Committed.java#L15](../unlaxer-common/src/main/java/org/unlaxer/Committed.java#L15)、[unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L127](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L127)、[unlaxer-common/src/main/java/org/unlaxer/parser/LazyInstance.java#L3](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyInstance.java#L3)、[rust/unlaxer-runtime/src/cst.rs#L260](../rust/unlaxer-runtime/src/cst.rs#L260)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java)、[rust/unlaxer-runtime/tests/cst_tags.rs](../rust/unlaxer-runtime/tests/cst_tags.rs)

共通 fixture: [conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)、[conformance/cst-tags/trees.tsv](../conformance/cst-tags/trees.tsv)

追跡: [#851](https://github.com/opaopa6969/unlaxer-parser/issues/851)

### terminated-repeat

**対応済み（記載した共通契約）**。ChildOccursWithTerminator / Occurs と Lazy* / Optional / ZeroOrOne / Repeat の terminator は body より前に、親の kind・invert に関係なく parse(context)（consumed・非反転）で独自 transaction 内に試す。成功は consumed 系の親でだけ commit され CollectingParser（Chain/Choice/Occurs 系と Commit・Label・stopper・NotPropagatableSource・Not・PegLookahead など ConstructedSingleChildParser 全部）は二重に収集され、matchOnly 系の親では rollback して停止する。min/max・max 到達後の未試行・nullable body/terminator の停止・Transaction.begin の matched reset・raised failure を含め、Rust `Expr::repeat_java_until`（`Expr::JavaTerminatedRepeat`）で実装した。独立した terminated-repeat corpus 732 行で4 token kind・invert・prior matched・reset 方針・両 cursor・原 token と kind 別 CST・失敗 CP・token stack を、所有状態 24 行で capture / user state / 終端呼出し回数 / 外側失敗後の再試行と同一 parser 再利用を、memo 2×診断3モードで比較する。Java 側は各型の全公開 constructor・newWithTerminator・Lazy 形を同じ行で実行する。wrappers 2342 行（23 scenario）で Commit/Label・3つの伝播 wrapper・cut/label 後の失敗と Choice/MatchOnly 越しの raise・生成形 rule（LazyChain/LazyChoice）・Not/MatchOnly/PegLookahead・NameResolutionScope の terminator を raised failure と token trace の葉まで、raised-state 112 行で cut/label/CatchLabels 下の capture・user state の rollback を、resource-abort の terminator/body 4 行で資源失敗の復元を比較する。手書きの非 collecting rule class が1段深いのは既存の #845 境界、ParserWrapper/ParserHolder/MappedSingleCharacterParserHolder は holders 1592 行（16 scenario）で、Java の全 constructor と Rust の既存公開 API recipe（既定形は `p.stop_consume().stop_invert()`）を terminator・body・Chain 要素の位置で比較する。consumed+invert 固定・virtual kind 固定の ParserWrapper は、`Expr::Custom` から `parse_with_token_mode(&p, kind, invert)` を呼ぶ形で同じ表に比較する（#716）。Rust の custom parser の失敗は transaction ごと戻るので、失敗時に matched を戻す Java との差が出る 8 組（reset 方針なし・prior matched）は表に入れず README に記す。createMetaToken=false は meta-function 行で扱う。新 variant は memo 不安全・snapshot cache 非承認で、FIRST は Java と同じく body と terminator の和。

利用経路: `Expr::literal("a").repeat_java_until(Expr::literal(";"), 0, None)`（ZeroOrMore(inner, terminator)）。min/max は OneOrMore=(1, None)、Optional/ZeroOrOne=(0, Some(1))、Repeat#newWithTerminator=(min, Some(max))。Java の Class/Supplier/Lazy 指定・Name・ASTNodeKind は Rust の Expr 値と Rule 名へ移し（#845 の構築境界）、反射 identity は持ち込まない。UBNF 構文は追加しない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChildOccursWithTerminator.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChildOccursWithTerminator.java#L12)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Occurs.java#L67](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Occurs.java#L67)、[rust/unlaxer-runtime/src/lib.rs#L278](../rust/unlaxer-runtime/src/lib.rs#L278)、[rust/unlaxer-runtime/src/lib.rs#L488](../rust/unlaxer-runtime/src/lib.rs#L488)、[rust/unlaxer-runtime/src/lib.rs#L5788](../rust/unlaxer-runtime/src/lib.rs#L5788)、[rust/unlaxer-runtime/src/lib.rs#L5847](../rust/unlaxer-runtime/src/lib.rs#L5847)、[unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L131](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L131)、[rust/unlaxer-runtime/src/lib.rs#L9231](../rust/unlaxer-runtime/src/lib.rs#L9231)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java)、[rust/unlaxer-runtime/tests/terminated_repeat.rs](../rust/unlaxer-runtime/tests/terminated_repeat.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/ResourcePublicationTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/ResourcePublicationTest.java)、[rust/unlaxer-runtime/tests/resource_publication.rs](../rust/unlaxer-runtime/tests/resource_publication.rs)

共通 fixture: [conformance/terminated-repeat/cases.tsv](../conformance/terminated-repeat/cases.tsv)、[conformance/terminated-repeat/state.tsv](../conformance/terminated-repeat/state.tsv)、[conformance/terminated-repeat/wrappers.tsv](../conformance/terminated-repeat/wrappers.tsv)、[conformance/terminated-repeat/holders.tsv](../conformance/terminated-repeat/holders.tsv)、[conformance/terminated-repeat/raised-state.tsv](../conformance/terminated-repeat/raised-state.tsv)、[conformance/resource-abort/cases.tsv](../conformance/resource-abort/cases.tsv)、[conformance/terminated-repeat/README.md](../conformance/terminated-repeat/README.md)

追跡: [#846](https://github.com/opaopa6969/unlaxer-parser/issues/846)

### until-variants

**対応済み（記載した共通契約）**。WildCardStringTerminatorParser の6 constructor（文字列群/単一 parser、MatchOnly 化の有無、Name 付き）は ZeroOrMore(WildCardStringParser, terminator) で、文字列群は Choice の terminator。parse(context) は呼出し元の resetMatchedWithConsumed を false にしてから始める。terminated-repeat corpus の until 系行で全 constructor を Java 側で実行し、Rust は `Expr::Any.repeat_java_until(..)` と既存 `Expr::JavaUntil` で同じ行を比較する。既存 JavaUntil は Classic CST の終端 Choice が1段浅かったため、Java と同じ Choice(MatchOnly(word)) に揃えた。

利用経路: `WildCardStringTerminatorParser(";", "\r\n")` ⇔ `Expr::Any.repeat_java_until(Expr::choice([Expr::literal(";").match_only(), Expr::literal("\r\n").match_only()]), 0, None)`。`(false, ...)` は match_only を外し、`(Parser)` は `t.match_only()`、`(false, Parser)` は `t`。固定1文字列は従来どおり `Expr::JavaUntil(";")` / UBNF `UNTIL(';')`。直接の `parse(context)` 呼出しは `set_reset_matched_with_consumed(false)` の後に Consumed で parse する。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringTerminatorParser.java#L17](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringTerminatorParser.java#L17)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringTerminatorParser.java#L63](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringTerminatorParser.java#L63)、[rust/unlaxer-runtime/src/lib.rs#L488](../rust/unlaxer-runtime/src/lib.rs#L488)、[rust/unlaxer-runtime/src/token.rs#L1183](../rust/unlaxer-runtime/src/token.rs#L1183)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java)、[rust/unlaxer-runtime/tests/terminated_repeat.rs](../rust/unlaxer-runtime/tests/terminated_repeat.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java)

共通 fixture: [conformance/terminated-repeat/cases.tsv](../conformance/terminated-repeat/cases.tsv)、[conformance/terminated-repeat/README.md](../conformance/terminated-repeat/README.md)

追跡: [#846](https://github.com/opaopa6969/unlaxer-parser/issues/846)

### selected-choice

**対応済み（記載した共通契約）**。MatchedChoiceParser は ChoiceCommitAction が commit 時に記録した Choice の子を再実行する。Rust は Java の parser identity の代わりに明示 ID を使い、`ParseContext::parse_recorded_choice(id, alternatives)` が最初に成功した候補の番号を transactional な parse state に記録し、`parse_matched_choice(id, alternatives)` が同じ候補を現在の cursor・継承した Classic 引数で再解析する（#847）。記録は記録した transaction とともに rollback され（choice 敗者・先読み・外側失敗後の再試行）、同じ ID の後の記録が置き換える。記録がなければ入力を消費せず失敗する。共通 corpus conformance/selected-choice/cases.tsv（非BMP・CRLF・空入力・不完全入力を含む30行）を Java は consumed/matchOnly × memo × 診断3種、Rust は ParseContext::parse と明示 Classic consumed/matchOnly × memo × 診断2種で受理・両 cursor・記録した選択について照合する。

利用経路: custom parser から `context.parse_recorded_choice("kind", &alternatives)` と `context.parse_matched_choice("kind", &alternatives)`。記録は `selected_choice(id)` で読める。専用 UBNF 構文はない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedChoiceParser.java#L13](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedChoiceParser.java#L13)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceCommitAction.java#L7](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceCommitAction.java#L7)、[rust/unlaxer-runtime/src/selection.rs#L36](../rust/unlaxer-runtime/src/selection.rs#L36)、[rust/unlaxer-runtime/src/selection.rs#L59](../rust/unlaxer-runtime/src/selection.rs#L59)

テスト: [unlaxer-common/src/test/java/org/unlaxer/referencer/MatchedChoiceParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/referencer/MatchedChoiceParserTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java)、[rust/unlaxer-runtime/tests/selected_choice.rs](../rust/unlaxer-runtime/tests/selected_choice.rs)

共通 fixture: [conformance/selected-choice/cases.tsv](../conformance/selected-choice/cases.tsv)

追跡: [#847](https://github.com/opaopa6969/unlaxer-parser/issues/847)

### selected-order

**対応済み（記載した共通契約）**。MatchedNonOrderedParser は NonOrderedCommitAction が記録した子の順序を Ordered（Chain）で再実行する。Rust は明示 ID で `ParseContext::parse_recorded_non_ordered(id, children)` が各子を一度ずつ、未使用の最初に一致した子から選んで順序を transactional な parse state に記録し、`parse_matched_order(id, children)` がその順序の列として再解析する（#847）。rollback・置き換え・記録なしの失敗は selected-choice と同じ。Java の MatchedNonOrderedParser は記録がないとき getOrdered の null で NullPointerException になっていたため、失敗として返すよう直した。共通 corpus は selected-choice と同じ。

利用経路: custom parser から `context.parse_recorded_non_ordered("set", &children)` と `context.parse_matched_order("set", &children)`。記録は `selected_order(id)` で読める。専用 UBNF 構文はない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedNonOrderedParser.java#L16](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedNonOrderedParser.java#L16)、[rust/unlaxer-runtime/src/selection.rs#L71](../rust/unlaxer-runtime/src/selection.rs#L71)、[rust/unlaxer-runtime/src/selection.rs#L111](../rust/unlaxer-runtime/src/selection.rs#L111)

テスト: [unlaxer-common/src/test/java/org/unlaxer/referencer/MatchedNonOrderedParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/referencer/MatchedNonOrderedParserTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java)、[rust/unlaxer-runtime/tests/selected_choice.rs](../rust/unlaxer-runtime/tests/selected_choice.rs)

共通 fixture: [conformance/selected-choice/cases.tsv](../conformance/selected-choice/cases.tsv)

追跡: [#847](https://github.com/opaopa6969/unlaxer-parser/issues/847)

### nonordered

**対応済み（記載した共通契約）**。各 child 出現を一度だけ宣言順優先で選ぶ認識・CST入力順・両cursor・登録stateのrollbackは共通 oracle に対応。getOrdered の parser identity 再利用は selected-order の別行で追跡する。

利用経路: `Expr::non_ordered([Expr::literal("a"), Expr::literal("b")])`。専用 UBNF 構文はない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NonOrdered.java#L22](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NonOrdered.java#L22)、[rust/unlaxer-runtime/src/lib.rs#L4786](../rust/unlaxer-runtime/src/lib.rs#L4786)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NonOrderedParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NonOrderedParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NonOrderedStateTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NonOrderedStateTest.java)、[rust/unlaxer-runtime/tests/nonordered.rs](../rust/unlaxer-runtime/tests/nonordered.rs)

共通 fixture: [spec-corpus/nonordered/cases.tsv](../spec-corpus/nonordered/cases.tsv)、[spec-corpus/nonordered/state.tsv](../spec-corpus/nonordered/state.tsv)

### start-of-line

**対応済み（記載した共通契約）**。CP0 または直前CR/LFを認識し、CRLF途中も真。invert=trueは非行頭でも失敗する。独立した line-boundary corpus で4 token kind（virtual consumedはmatchedを参照）・invert・両cursor・CST・失敗CP・二重rollbackと同一instance再試行をmemo2×診断3モードで比較する。新しいruntime APIは追加せず、Classicはtokenを作らないadapterを使う。関連static factoryの4経路とcache/独立instanceも実行する。

利用経路: 既存UBNF `token Boundary ::= BOL;` / `Expr::Lexical(.., LexicalExpression { op: Op::BOL, .. })`。Classicは `conformance/line-boundary/probe.rs` の `Expr::Custom` adapterがtoken_modeとposition/matched_positionを読み、同じLexicalExpression境界を検査する。語彙tokenとは零幅tokenの生成とinvertの契約を分ける。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfLineParser.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfLineParser.java#L15)、[rust/unlaxer-runtime/src/lexical.rs#L64](../rust/unlaxer-runtime/src/lexical.rs#L64)、[rust/unlaxer-runtime/src/lib.rs#L140](../rust/unlaxer-runtime/src/lib.rs#L140)、[conformance/line-boundary/probe.rs#L20](../conformance/line-boundary/probe.rs#L20)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DeclarativeTokenConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DeclarativeTokenConformanceTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ContextualLexingConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ContextualLexingConformanceTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java)、[rust/unlaxer-runtime/tests/line_boundary.rs](../rust/unlaxer-runtime/tests/line_boundary.rs)

共通 fixture: [spec-corpus/declarative-tokens/tokens.ubnf](../spec-corpus/declarative-tokens/tokens.ubnf)、[spec-corpus/declarative-tokens/runtime.json](../spec-corpus/declarative-tokens/runtime.json)、[spec-corpus/contextual-lexing/corpus.json](../spec-corpus/contextual-lexing/corpus.json)、[conformance/line-boundary/cases.tsv](../conformance/line-boundary/cases.tsv)、[conformance/line-boundary/transactions.tsv](../conformance/line-boundary/transactions.tsv)、[conformance/line-boundary/lexical.tsv](../conformance/line-boundary/lexical.tsv)、[conformance/line-boundary/README.md](../conformance/line-boundary/README.md)

追跡: [#848](https://github.com/opaopa6969/unlaxer-parser/issues/848)

### line-composition

**対応済み（記載した共通契約）**。固定Java 21の544行を、4種類のtoken kind、invert、reset、memo 2種、診断3種で照合。受理・両cursor・原CST/縮約CST・診断位置・状態/metadataのrollbackに加え、Choice敗者・先読み・外側失敗後の再試行を共通検証する。

利用経路: conformance/line-boundary/probe.rs の composed_line。BOL、ASCII空白または任意1CPを読むbodyの repeat_java_until(line_end().match_only(), 0, None)、行終端を連結する。#846のterminator停止・親kind別commit/rollbackを利用する。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyLineParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyLineParser.java#L12)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardLineParser.java#L7](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardLineParser.java#L7)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Occurs.java#L67](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Occurs.java#L67)、[conformance/line-boundary/probe.rs#L66](../conformance/line-boundary/probe.rs#L66)、[conformance/line-boundary/probe.rs#L310](../conformance/line-boundary/probe.rs#L310)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java)、[rust/unlaxer-runtime/tests/line_boundary.rs](../rust/unlaxer-runtime/tests/line_boundary.rs)

共通 fixture: [conformance/line-boundary/composed-lines.tsv](../conformance/line-boundary/composed-lines.tsv)、[conformance/line-boundary/transactions.tsv](../conformance/line-boundary/transactions.tsv)、[conformance/line-boundary/compositions.tsv](../conformance/line-boundary/compositions.tsv)、[conformance/line-boundary/repeat-choice.tsv](../conformance/line-boundary/repeat-choice.tsv)、[conformance/line-boundary/char-class.tsv](../conformance/line-boundary/char-class.tsv)、[conformance/line-boundary/README.md](../conformance/line-boundary/README.md)

追跡: [#848](https://github.com/opaopa6969/unlaxer-parser/issues/848)、[#846](https://github.com/opaopa6969/unlaxer-parser/issues/846)

### suggest

**対応済み（記載した共通契約）**。SuggestableParser は対象語を宣言順に試して最初に一致した語を読む終端で、ignoreCase は equalsIgnoreCase、反転は無視する。getSuggests は試験文字列を末尾から UTF-16 単位で短くし、最初に対象語が得られた接頭辞の語集合（TreeSet 順、接頭辞比較は ignoreCase でも大文字小文字を区別）を返す。SuggestsCollectorParser は Choice の候補として届くと入力を消費せず、兄弟の SuggestableParser すべてについて consumed cursor 以降の残りの候補を集め、stopped を返す（Chain はそこで止まって成功し、Occurs はその回を数えずに終わる）。Rust は `unlaxer_runtime::suggest`（#850）: `Suggestable { id, ignore_case, targets }` が Parser として同じ終端で読み（Expr::Choice ではないので Classic matchOnly の列の途中でも matched cursor を戻さない）、`suggests(test)` が同じ算法、`ParseContext::parse_suggesting_choice(&[Alternative])` が Choice と collector を合わせ、Java の stopped 状態を値 `Suggestion::Stopped { span, suggests }` として返す。suggestedBy の parser identity は明示 ID。共通 corpus conformance/suggest/ の recognize.tsv（5種×26入力×token kind 4種×反転、非BMP・CRLF・空入力・Kelvin記号・ſ・Deseret）、suggests.tsv（5種×27入力）、stops.tsv（Chain・後続付き Chain・根の Choice・OneOrMore・ZeroOrMore・繰り返し Chain・外側失敗後の再試行・非 suggestable の兄弟の8形×21入力×consumed/matchOnly、状態・両 cursor・最終木に残った collector の位置と候補）を両言語で照合する。Rust の Chain/Occurs の停止は移植例（tests/suggest.rs）が値を見て行う。孤立サロゲートは Rust の文字列で表せないので試験入力に含めない。getSuggestString は利用者が実装する抽象メソッドでライブラリからの呼び出しがなく、Rust では利用者の関数になる。Java の未接続 addSuggests は対象外。

利用経路: custom parser から `context.parse_suggesting_choice(&[Alternative::Suggestable(&sin), Alternative::Collector])` を呼び、`Suggestion::Stopped` なら列を止める。候補だけなら `Suggestable::suggests(text)` か `suggest::collect(&suggestables, text)`。専用 UBNF 構文はない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/SuggestableParser.java#L17](../unlaxer-common/src/main/java/org/unlaxer/parser/SuggestableParser.java#L17)、[unlaxer-common/src/main/java/org/unlaxer/parser/Suggest.java#L6](../unlaxer-common/src/main/java/org/unlaxer/parser/Suggest.java#L6)、[unlaxer-common/src/main/java/org/unlaxer/parser/SuggestsCollectorParser.java#L16](../unlaxer-common/src/main/java/org/unlaxer/parser/SuggestsCollectorParser.java#L16)、[rust/unlaxer-runtime/src/suggest.rs#L23](../rust/unlaxer-runtime/src/suggest.rs#L23)、[rust/unlaxer-runtime/src/suggest.rs#L78](../rust/unlaxer-runtime/src/suggest.rs#L78)、[rust/unlaxer-runtime/src/suggest.rs#L158](../rust/unlaxer-runtime/src/suggest.rs#L158)

テスト: [unlaxer-common/src/test/java/org/unlaxer/SuggestsCollectorParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/SuggestsCollectorParserTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/SuggestParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/SuggestParityTest.java)、[rust/unlaxer-runtime/tests/suggest.rs](../rust/unlaxer-runtime/tests/suggest.rs)

共通 fixture: [conformance/suggest/recognize.tsv](../conformance/suggest/recognize.tsv)、[conformance/suggest/suggests.tsv](../conformance/suggest/suggests.tsv)、[conformance/suggest/stops.tsv](../conformance/suggest/stops.tsv)

追跡: [#850](https://github.com/opaopa6969/unlaxer-parser/issues/850)

### tag-wrapper

**対応済み（記載した共通契約）**。Java の TagWrapper は構築時に共有 parser の instance へ Tag を付け外しする。Rust は grammar から離した `cst::RuleTags`（規則番号→名前の集合）に持ち、解析の後で読むので、同じ grammar を別のタグで見られる（#851）。Tag の識別子は Rust では文字列でよく、Tag.of(Enum/Class) は名前にする。配下への伝播（RecursiveTaggable・PropagatedTag）は `add_below` / `remove_below`。Java の配下探索は childrenOnly が常に空になり、再帰文法では StackOverflowError になっていたため直した。共通 corpus conformance/cst-tags/trees.tsv の below / all / show / show-below と順序の行で照合する。

利用経路: `let mut tags = RuleTags::new(); tags.add(rule, "name").add_below(&rules, rule, "name");` を grammar の隣に置き、`tags.has(node.node().rule, "name")` で読む。docs/cst-tags.md。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/TagWrapper.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/TagWrapper.java#L10)、[unlaxer-common/src/main/java/org/unlaxer/ParserTaggable.java#L8](../unlaxer-common/src/main/java/org/unlaxer/ParserTaggable.java#L8)、[rust/unlaxer-runtime/src/cst.rs#L24](../rust/unlaxer-runtime/src/cst.rs#L24)

テスト: [unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java)、[rust/unlaxer-runtime/tests/cst_tags.rs](../rust/unlaxer-runtime/tests/cst_tags.rs)

共通 fixture: [conformance/cst-tags/trees.tsv](../conformance/cst-tags/trees.tsv)

追跡: [#851](https://github.com/opaopa6969/unlaxer-parser/issues/851)

### not-ast-node

**対応済み（記載した共通契約）**。NotASTNode は子へ notNode tag を付け、Token の AST view（getAstNodeChildren）と TagBasedReducer はその node を配下ごと除く（子は昇格しない）。ASTNode は node tag を付けるだけで notNode を外さない。Rust は `RuleTags` の `NOT_NODE` と `Tree::ast_view` / `Tree::reduced_ast`（#851）。原 CST と node 番号は変わらない。root を除くと擬似 root に置き換わり、縮約では root が直接集めた空の node も除く点を含め、共通 corpus conformance/cst-tags/trees.tsv で wrapper の順序・入れ子・再帰・CRLF・非BMP を照合する。UBNF の @skip（生成 mapper の探索を省く）とは別の機能。

利用経路: `tags.add(rule, cst::NOT_NODE)` と `tree.ast_view(&tags)?`（TagBasedReducer は `tree.reduced_ast(&tags, false)?`）。docs/cst-tags.md。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NotASTNode.java#L8](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NotASTNode.java#L8)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ASTNode.java#L8](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ASTNode.java#L8)、[unlaxer-common/src/main/java/org/unlaxer/reducer/TagBasedReducer.java#L7](../unlaxer-common/src/main/java/org/unlaxer/reducer/TagBasedReducer.java#L7)、[rust/unlaxer-runtime/src/cst.rs#L245](../rust/unlaxer-runtime/src/cst.rs#L245)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/SkipMappingConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/SkipMappingConformanceTest.java)、[unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java)、[rust/unlaxer-runtime/tests/cst_tags.rs](../rust/unlaxer-runtime/tests/cst_tags.rs)

共通 fixture: [conformance/cst-tags/trees.tsv](../conformance/cst-tags/trees.tsv)

追跡: [#851](https://github.com/opaopa6969/unlaxer-parser/issues/851)

### parsed-predicate

**対応済み（記載した共通契約）**。PredicateAnyMatchForParsedParser は子の成功後、rootToken.flatten のいずれかが Token predicate に合致しなければ失敗にする。Rust は `ParseContext::parse_where(parser, |roots| ...)` が返却 CST の root を見せ、拒否すれば transaction ごと戻す（#851）。TokenPredicators は `CstNode` の rule・span・parser_label・flatten への普通の条件として書く。Java は拒否しても cursor と token が残り、Optional / ZeroOrMore で包むと Chain が失敗していたため、一つの transaction に直した。afterToken / beforeToken / relation は部分 source の cursorRange（常に 0 始まり）を比べていたため root の位置に直した。共通 corpus conformance/cst-tags/where.tsv（120行、consumed/matchOnly × memo × 診断）で受理・両cursor・公開 token 数・失敗位置と、choice 敗者・反復・先読み・反転・再試行・capture の rollback を照合する。

利用経路: custom parser から `context.parse_where(&child, |roots| roots.iter().flat_map(|r| r.flatten()).any(|n| ...))`。pathEndsWith / parentPathEndsWith（parser の名前の経路）は規則番号の条件で書く。docs/cst-tags.md。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PredicateAnyMatchForParsedParser.java#L13](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PredicateAnyMatchForParsedParser.java#L13)、[rust/unlaxer-runtime/src/cst.rs#L299](../rust/unlaxer-runtime/src/cst.rs#L299)、[unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L7](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L7)

テスト: [unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/reducer/CstTagCorpusTest.java)、[rust/unlaxer-runtime/tests/cst_tags.rs](../rust/unlaxer-runtime/tests/cst_tags.rs)

共通 fixture: [conformance/cst-tags/where.tsv](../conformance/cst-tags/where.tsv)

追跡: [#851](https://github.com/opaopa6969/unlaxer-parser/issues/851)

### escape-in-quoted

**対応済み（記載した共通契約）**。EscapeInQuotedParser（backslash と任意の1コードポイント、復号なし）を `recipes::composite::escape_in_quoted()` に対応付け、共通表 composites.tsv で consumed/matchOnly の受理・両 cursor を照合する（#849）。

利用経路: `recipes::composite::escape_in_quoted()`。引用全体は `quoted(quote)` または `Expr::Quoted`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EscapeInQuotedParser.java#L9](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EscapeInQuotedParser.java#L9)、[rust/unlaxer-runtime/src/recipes.rs#L298](../rust/unlaxer-runtime/src/recipes.rs#L298)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java)

共通 fixture: [conformance/character-recipes/composites.tsv](../conformance/character-recipes/composites.tsv)、[unlaxer-dsl/src/test/resources/lexical/corpus.json](../unlaxer-dsl/src/test/resources/lexical/corpus.json)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### parentheses

**対応済み（記載した共通契約）**。ParenthesesParser / NamedParenthesesParser（SpaceDelimitor で区切った括弧）を `recipes::composite::parentheses(inner)` / `named_parentheses(name, inner)` に対応付けた（#849）。Java が parser identity で取り出す getParenthesesed / getInnerParserParsed は、Rust では明示 capture 名 `composite::INNER` で取り出す。共通表 composites.tsv で受理・両 cursor・取り出した原文を照合する。

利用経路: `recipes::composite::parentheses(inner)` と `context.captured(recipes::composite::INNER)`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ParenthesesParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ParenthesesParser.java#L12)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/NamedParenthesesParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/NamedParenthesesParser.java#L12)、[rust/unlaxer-runtime/src/recipes.rs#L323](../rust/unlaxer-runtime/src/recipes.rs#L323)、[rust/unlaxer-runtime/src/recipes.rs#L332](../rust/unlaxer-runtime/src/recipes.rs#L332)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java)

共通 fixture: [conformance/character-recipes/composites.tsv](../conformance/character-recipes/composites.tsv)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### character-recipes

**対応済み（記載した共通契約）**。ASCII/POSIX と SingleCharacter/SingleString/MappedSingleCharacter の公開 parser 42 種（集合・doInvert・newWithout を含む）を、Rust `unlaxer_runtime::recipes::{posix,ascii,elementary}` の同じ文字集合の `Expr::character` に対応付けた（#849）。Java で実測した共通表 conformance/character-recipes/cases.tsv（40 入力。非BMP・CRLF・制御文字・空入力を含む）で、4 token kind × 反転あり/なしの受理と両 cursor を両言語で照合する。char で判定する Java の集合が補助平面の文字を拒否し反転で受理することも同じ。期待名の文字列は比べない。

利用経路: `recipes::posix::alphabet()` など Java クラス名に対応する関数。任意の MappedSingleCharacterParser / newWithout は `Expr::character(label, predicate)` に同じ集合を書く。POSIX 名を Unicode 標準関数へ広げない。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleCharacterParser.java#L14](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleCharacterParser.java#L14)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleStringParser.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleStringParser.java#L15)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/MappedSingleCharacterParser.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/MappedSingleCharacterParser.java#L10)、[rust/unlaxer-runtime/src/recipes.rs#L32](../rust/unlaxer-runtime/src/recipes.rs#L32)、[rust/unlaxer-runtime/src/recipes.rs#L165](../rust/unlaxer-runtime/src/recipes.rs#L165)、[rust/unlaxer-runtime/src/recipes.rs#L243](../rust/unlaxer-runtime/src/recipes.rs#L243)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[rust/unlaxer-runtime/tests/token_propagation.rs](../rust/unlaxer-runtime/tests/token_propagation.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/posix/CharacterRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/posix/CharacterRecipeParityTest.java)

共通 fixture: [conformance/character-recipes/cases.tsv](../conformance/character-recipes/cases.tsv)、[conformance/token-propagation/cases.tsv](../conformance/token-propagation/cases.tsv)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### lexical-composites

**対応済み（記載した共通契約）**。Number / Exponent / Identifier / QuotedParser（Parts、contents、QuotedContentsParser）/ Double・SingleQuotedParser を `recipes::composite` の同じ構成の式に対応付けた（#849）。引用符は Java の ParserWrapper と同じく Consumed・反転なしで解析する。QuotedParser.contents は capture 名 `composite::CONTENTS` で取り出す。共通表 composites.tsv で consumed/matchOnly の受理・両 cursor・contents を照合する。専用 atom の `Expr::Number` / `Identifier` / `Quoted` は既存 corpus で別に検証済み。

利用経路: `recipes::composite::{number, exponent, identifier, quoted, quoted_contents, double_quoted, single_quoted}`、または既存の `Expr::Number` / `Identifier` / `Quoted`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L19](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L19)、[rust/unlaxer-runtime/src/recipes.rs#L381](../rust/unlaxer-runtime/src/recipes.rs#L381)、[rust/unlaxer-runtime/src/recipes.rs#L348](../rust/unlaxer-runtime/src/recipes.rs#L348)、[rust/unlaxer-runtime/src/recipes.rs#L395](../rust/unlaxer-runtime/src/recipes.rs#L395)、[rust/unlaxer-runtime/src/lib.rs#L147](../rust/unlaxer-runtime/src/lib.rs#L147)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[rust/unlaxer-runtime/tests/number_token.rs](../rust/unlaxer-runtime/tests/number_token.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RustConformanceTest.java)

共通 fixture: [conformance/character-recipes/composites.tsv](../conformance/character-recipes/composites.tsv)、[conformance/number-token/cases.tsv](../conformance/number-token/cases.tsv)、[unlaxer-dsl/src/test/resources/lexical/corpus.json](../unlaxer-dsl/src/test/resources/lexical/corpus.json)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### word-transforms

**対応済み（記載した共通契約）**。WordParser の slice/reverse/effect と Slicer は、構築時に word を変換して別の WordParser を作る。Rust は `matched_tokens::Slicer`（CP 単位の begin/end/step、負は末尾から、`pythonian`、逆順）で変換した word から `Expr::Literal`（空は JavaEmptyWord、無視は CaseInsensitive）を作る。任意 effect は普通の文字列関数でよい（#852）。範囲外は Java の例外に対応する `SliceError`。Java の Slicer は負の添字を UTF-16 長で数え、非BMP を含む word で位置がずれていたため CP 長に直した。共通 corpus conformance/matched-token/slices.tsv（140行、空・非BMP・CRLF・範囲外・数でない文字）で結果と逆順、変換した word の受理・拒否を照合する。Expr::Literal は 'static の word を取るため、grammar を組み立てるホストが word の寿命を持つ。JDK依存の IgnoreCaseWordParser と Unicode17 固定の CaseInsensitive の差は jdk21-legacy-delta.tsv に記録する。

利用経路: `let word = Slicer::new("abca").pythonian("::-1")?.get()?` の文字列を `Expr::Literal`／`Expr::CaseInsensitive` の word にする（空なら `Expr::JavaEmptyWord`）。解析中に決まる word は `parse_matched_token`（historical-replay）。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L21](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L21)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/IgnoreCaseWordParser.java#L3](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/IgnoreCaseWordParser.java#L3)、[unlaxer-common/src/main/java/org/unlaxer/util/Slicer.java#L11](../unlaxer-common/src/main/java/org/unlaxer/util/Slicer.java#L11)、[rust/unlaxer-runtime/src/matched_tokens.rs#L21](../rust/unlaxer-runtime/src/matched_tokens.rs#L21)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParserTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/referencer/MatchedTokenCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/referencer/MatchedTokenCorpusTest.java)、[unlaxer-common/src/test/java/org/unlaxer/util/SlicerTest.java](../unlaxer-common/src/test/java/org/unlaxer/util/SlicerTest.java)、[rust/unlaxer-runtime/tests/case_insensitive.rs](../rust/unlaxer-runtime/tests/case_insensitive.rs)、[rust/unlaxer-runtime/tests/matched_tokens.rs](../rust/unlaxer-runtime/tests/matched_tokens.rs)

共通 fixture: [conformance/matched-token/slices.tsv](../conformance/matched-token/slices.tsv)、[spec-corpus/case-insensitive/jdk21-legacy-delta.tsv](../spec-corpus/case-insensitive/jdk21-legacy-delta.tsv)

追跡: [#852](https://github.com/opaopa6969/unlaxer-parser/issues/852)

### historical-replay

**対応済み（記載した共通契約）**。MatchedTokenParser は呼出しごとに現在の token stack から predicate で候補を集め（#1017）、slice/effect/reverse 後の word を順に試す。Rust は token の predicate の代わりに明示名を使い、`capture_owned(name)` の transactional な履歴を `ParseContext::parse_matched_token(name, project)` が同じ順に変換して照合する（#852）。文字のない token は飛ばし、空の投影は幅0で一致して反転時は失敗する。Java の transaction に当たる寿命は、MatchOnly・`capture_scope` の破棄と、内側の列の候補を先に試す `with_token_frame` で書く。候補がない失敗は Java では診断に残らず位置が手前になっていたため、両言語とも cursor で報告するよう直した。predicate で作った parser の slice/effect が NullPointerException になる欠陥と、Old版が rollback 済みの token を使い続ける欠陥も直した。候補の一覧（ScopeVariable.matchedToken）は `matched_tokens(name)`。共通 corpus conformance/matched-token/cases.tsv（86行、非BMP・CRLF・EOF・choice敗者・先読み・再試行・入れ子・反転）を Java は consumed/matchOnly × memo × 診断3種、Rust は ParseContext::parse と明示 Classic × memo × 診断2種で受理・両cursor・一致した word の範囲・失敗位置について照合する。

利用経路: 記録する parser を `capture_owned("word")` で包み、custom parser から `context.parse_matched_token("word", |word| ...)`。変換なしの最新の値だけなら `Expr::Replay("word")`、UBNF は `CAPTURE/SAME_AS`。Usage003 の Palindrome と Usage002 の XML tag の移植例は conformance/samples。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedTokenParser.java#L25](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedTokenParser.java#L25)、[unlaxer-common/src/main/java/org/unlaxer/parser/referencer/OldMatchedTokenParser.java#L19](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/OldMatchedTokenParser.java#L19)、[rust/unlaxer-runtime/src/matched_tokens.rs#L162](../rust/unlaxer-runtime/src/matched_tokens.rs#L162)、[rust/unlaxer-runtime/src/matched_tokens.rs#L209](../rust/unlaxer-runtime/src/matched_tokens.rs#L209)、[rust/unlaxer-runtime/src/lib.rs#L4942](../rust/unlaxer-runtime/src/lib.rs#L4942)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/OwnedCaptureTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/OwnedCaptureTest.java)、[rust/unlaxer-runtime/tests/owned_capture.rs](../rust/unlaxer-runtime/tests/owned_capture.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/referencer/MatchedTokenCorpusTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/referencer/MatchedTokenCorpusTest.java)、[rust/unlaxer-runtime/tests/matched_tokens.rs](../rust/unlaxer-runtime/tests/matched_tokens.rs)、[unlaxer-common/src/test/java/sample/PalindromeSampleTest.java](../unlaxer-common/src/test/java/sample/PalindromeSampleTest.java)、[rust/unlaxer-runtime/tests/palindrome_sample.rs](../rust/unlaxer-runtime/tests/palindrome_sample.rs)

共通 fixture: [conformance/matched-token/cases.tsv](../conformance/matched-token/cases.tsv)、[conformance/owned-capture/cases.tsv](../conformance/owned-capture/cases.tsv)、[conformance/samples/palindrome.tsv](../conformance/samples/palindrome.tsv)

追跡: [#852](https://github.com/opaopa6969/unlaxer-parser/issues/852)

### owned-capture

**対応済み（記載した共通契約）**。名前付き owned capture/replay、capture scope、Input/Projected/Generated の provenance と失敗後状態は共通 corpus の契約に対応。旧 MatchedTokenParser の任意 selector/変換を含まない。

利用経路: `expr.capture_owned("x").capture_scope()`、`Expr::Replay("x")`。UBNF `CAPTURE/CAPTURE_SCOPE/SAME_AS`。

実装: [rust/unlaxer-runtime/src/lib.rs#L503](../rust/unlaxer-runtime/src/lib.rs#L503)、[rust/unlaxer-runtime/src/lib.rs#L4942](../rust/unlaxer-runtime/src/lib.rs#L4942)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamedCapture.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamedCapture.java#L15)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureScope.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureScope.java#L15)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ReplayParser.java#L18](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ReplayParser.java#L18)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/OwnedCaptureTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/OwnedCaptureTest.java)、[rust/unlaxer-runtime/tests/owned_capture.rs](../rust/unlaxer-runtime/tests/owned_capture.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/OwnedCaptureConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/OwnedCaptureConformanceTest.java)

共通 fixture: [conformance/owned-capture/cases.tsv](../conformance/owned-capture/cases.tsv)、[conformance/owned-capture/state.tsv](../conformance/owned-capture/state.tsv)、[conformance/owned-capture/failures.tsv](../conformance/owned-capture/failures.tsv)

### capture-boundaries

**対応済み（記載した共通契約）**。明示 value/optional/list/input capture boundary と origin、CaptureSnapshot.from の所有値・CP span・全token kind・reset・rollbackを共通 corpus で検証する。snapshot の INVALID_TREE/LIMIT は Java/Rust 各テストが同じ分類を確認するが、共通 fixture の行ではない。

利用経路: `Expr::CaptureBoundary(kind, child)` / `InputCaptureBoundary` と `capture_tree::snapshot`。UBNF nested capture 生成経路も既存。

実装: [rust/unlaxer-runtime/src/lib.rs#L200](../rust/unlaxer-runtime/src/lib.rs#L200)、[rust/unlaxer-runtime/src/capture_tree.rs#L1](../rust/unlaxer-runtime/src/capture_tree.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L7](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L7)、[unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L10](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L10)、[rust/unlaxer-runtime/src/capture_tree.rs#L103](../rust/unlaxer-runtime/src/capture_tree.rs#L103)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/CaptureBoundaryTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/CaptureBoundaryTest.java)、[rust/unlaxer-runtime/tests/capture_boundaries.rs](../rust/unlaxer-runtime/tests/capture_boundaries.rs)

共通 fixture: [conformance/capture-boundaries/runtime.tsv](../conformance/capture-boundaries/runtime.tsv)、[conformance/input-capture-boundary-reset/cases.tsv](../conformance/input-capture-boundary-reset/cases.tsv)

### classic-propagation

**対応済み（記載した共通契約）**。MatchOnly と consume/invert stopper の実 leaf 伝播・両cursor・CST・所有stateの復元は共通 corpus の契約。PEG先読みとは区別する。

利用経路: `expr.match_only()/invert_match()/stop_invert()/stop_consume()` と `ParseContext::parse_classic`。Java NotPropagatableSource は invert_match。

実装: [rust/unlaxer-runtime/src/lib.rs#L586](../rust/unlaxer-runtime/src/lib.rs#L586)、[rust/unlaxer-runtime/src/token.rs#L1](../rust/unlaxer-runtime/src/token.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/MatchOnly.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/MatchOnly.java#L10)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/GeneralTokenPropagationTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/GeneralTokenPropagationTest.java)、[rust/unlaxer-runtime/tests/token_propagation.rs](../rust/unlaxer-runtime/tests/token_propagation.rs)

共通 fixture: [conformance/token-propagation/cases.tsv](../conformance/token-propagation/cases.tsv)、[conformance/token-propagation/state.tsv](../conformance/token-propagation/state.tsv)

### propagation-markers

**対応済み（記載した共通契約）**。利用者定義の AbstractPropagatableSource（反転を合成し委譲するだけ）と InvertMatchPropagationStopper（PropagationStopper）を rule 参照越しに使い、Rust の Custom parser（token_mode を反転して子を parse）・invert_match・stop_invert と cases.tsv の consumed/matchOnly×invert で cursor・CST・失敗CPが一致する。PropagatableDestination の親 source 読み出し（source なし false、parse 後 true）は Rust の context.token_mode().invert と比較する。Java は計算済み反転を共有 parser instance に保存し parse 前の読み出しは IllegalStateException、Rust は context ごとの token_mode に置き共有 graph に状態を持たない（construction.tsv）。marker の付与だけでは Rust の安全宣言にしない。

利用経路: `expr.invert_match()` / `expr.stop_invert()` / `stop_consume()`、利用者定義は `Expr::Custom(f)` で `let mode = context.token_mode(); context.parse_with_token_mode(&child, mode.kind, !mode.invert)`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/AbstractPropagatableSource.java#L36](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/AbstractPropagatableSource.java#L36)、[unlaxer-common/src/main/java/org/unlaxer/parser/PropagatableDestination.java#L20](../unlaxer-common/src/main/java/org/unlaxer/parser/PropagatableDestination.java#L20)、[rust/unlaxer-runtime/src/lib.rs#L190](../rust/unlaxer-runtime/src/lib.rs#L190)、[rust/unlaxer-runtime/src/token.rs#L234](../rust/unlaxer-runtime/src/token.rs#L234)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[rust/unlaxer-runtime/tests/parser_construction.rs](../rust/unlaxer-runtime/tests/parser_construction.rs)、[rust/unlaxer-runtime/tests/token_propagation.rs](../rust/unlaxer-runtime/tests/token_propagation.rs)

共通 fixture: [conformance/parser-construction/cases.tsv](../conformance/parser-construction/cases.tsv)、[conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)、[conformance/token-propagation/cases.tsv](../conformance/token-propagation/cases.tsv)

追跡: [#845](https://github.com/opaopa6969/unlaxer-parser/issues/845)

### peg-assertion

**対応済み（記載した共通契約）**。PegLookahead は両cursor・CST・登録stateを復元し、極性をClassic invertから分離する。両言語が共通 cases/state を実行する。

利用経路: `expr.ahead()` / `expr.not_ahead()`。Java Not（match-only child）とは別契約。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PegLookahead.java#L17](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PegLookahead.java#L17)、[rust/unlaxer-runtime/src/lib.rs#L580](../rust/unlaxer-runtime/src/lib.rs#L580)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/PegLookaheadTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/PegLookaheadTest.java)、[rust/unlaxer-runtime/tests/peg_assertion.rs](../rust/unlaxer-runtime/tests/peg_assertion.rs)

共通 fixture: [conformance/peg-assertion/cases.tsv](../conformance/peg-assertion/cases.tsv)、[conformance/peg-assertion/state.tsv](../conformance/peg-assertion/state.tsv)

### legacy-not

**対応済み（記載した共通契約）**。Java Not は子を matchOnly・受け継いだ反転で呼び、子が成功すれば失敗、失敗すれば幅0で成功して状態と診断を戻す（committed/labeled の失敗は伝える）。Rust は `Expr::JavaNot`（`child.java_not()`、#853）が同じ意味を持つ。`not_ahead()` は Java PegLookahead（子を consumed・反転なしで呼ぶ）の写しで、反転ありの列で Not と結果が違うので置き換えない。固定 pattern は従来どおり `Expr::JavaLookahead { positive: false }`。共通 corpus conformance/core-combinators/cases.tsv の not_word・not_chain・not_choice・not_repeat・not_not・not_then_any・word_then_not・named_not を、12入力（空・EOF・CRLF・非BMP を含む）× token kind 4種 × 反転で両言語の受理と両 cursor を照合する。旧写し `match_only().not_ahead()` に戻すと反転ありの行が失敗することを確かめた。Name 付き constructor は名前を付けるだけで、Rust では rule 名で表す。Occurs の terminator にした Not(Word) の二重収集は terminated-repeat の wrappers.tsv で比較済み。

利用経路: 任意の子は `child.java_not()`、固定 pattern は `Expr::JavaLookahead { pattern, positive: false }`。PEG の否定先読みが欲しいときは `not_ahead()`（Java PegLookahead）。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Not.java#L9](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Not.java#L9)、[rust/unlaxer-runtime/src/lib.rs#L290](../rust/unlaxer-runtime/src/lib.rs#L290)、[rust/unlaxer-runtime/src/lib.rs#L605](../rust/unlaxer-runtime/src/lib.rs#L605)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java)、[rust/unlaxer-runtime/tests/core_combinators.rs](../rust/unlaxer-runtime/tests/core_combinators.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/GeneralTokenPropagationTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/GeneralTokenPropagationTest.java)

共通 fixture: [conformance/core-combinators/cases.tsv](../conformance/core-combinators/cases.tsv)、[conformance/core-combinators/README.md](../conformance/core-combinators/README.md)

追跡: [#853](https://github.com/opaopa6969/unlaxer-parser/issues/853)

### cut-labels

**対応済み（記載した共通契約）**。通常失敗のcommit/label昇格、指定labelのcatch、原位置とstate rollbackを共通 corpus で比較する。資源失敗を通常の選択へ吸収しない。

利用経路: `expr.commit()/label("x")/catch_labels(other, ["x"])`。UBNF `COMMIT/LABEL/CATCH`。

実装: [rust/unlaxer-runtime/src/lib.rs#L5522](../rust/unlaxer-runtime/src/lib.rs#L5522)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Commit.java#L22](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Commit.java#L22)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Label.java#L22](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Label.java#L22)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CatchLabels.java#L28](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CatchLabels.java#L28)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CutLabeledFailureTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CutLabeledFailureTest.java)、[rust/unlaxer-runtime/tests/cut_labeled_failure.rs](../rust/unlaxer-runtime/tests/cut_labeled_failure.rs)

共通 fixture: [conformance/cut-labeled-failure/cases.tsv](../conformance/cut-labeled-failure/cases.tsv)、[conformance/cut-labeled-failure/state.tsv](../conformance/cut-labeled-failure/state.tsv)

### core-combinators

**対応済み（記載した共通契約）**。Chain・Ordered・Choice・LongestChoice・UniqueLongestChoice・PredictiveChoice（ChoicePredictor の literal・number・identifier・quoted・anyOf・any の全 factory）・Zero と、それぞれの Lazy 版を、共通 corpus conformance/core-combinators/cases.tsv の12入力 × token kind 4種 × 反転で両言語の受理と両 cursor を照合する（unique_tie は同じ長さの候補が2つある場合）。Lazy 版は最初の parse で子を作るだけなので、Rust では作り終えた Expr を一度組み立てて使う。Ordered は Chain の別名。ChoiceInterface.choiced(token) は Choice の token の AST 子の先頭を返す helper で、子が AST node でないと例外になる（Java の既存の挙動）。Rust では Choice の CST node の子を `Node::children` で読む。collect/createMetaToken は Java の token 木を組み立てる設定で、受理と cursor は変えない。Rust の CST は独自の縮約を持つので、この行の対象外とする。min/max 反復の terminator は terminated-repeat の行で扱う。

利用経路: 予測分岐の計測は `enable_predictive_choice_metrics` と `PredictiveChoiceMetrics`。`Expr::sequence/choice/longest_choice/unique_longest_choice/predictive_choice` と `Predictor`、`zero_match()`。Lazy 版は作り終えた Expr を rule にする。

実装: [rust/unlaxer-runtime/src/lib.rs#L418](../rust/unlaxer-runtime/src/lib.rs#L418)、[rust/unlaxer-runtime/src/lib.rs#L6609](../rust/unlaxer-runtime/src/lib.rs#L6609)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChainInterface.java#L11](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChainInterface.java#L11)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L14](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L14)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java)、[rust/unlaxer-runtime/tests/core_combinators.rs](../rust/unlaxer-runtime/tests/core_combinators.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/LongestChoiceTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/LongestChoiceTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/UniqueLongestChoiceTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/UniqueLongestChoiceTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/PredictiveChoiceTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/PredictiveChoiceTest.java)、[rust/unlaxer-runtime/tests/longest_choice.rs](../rust/unlaxer-runtime/tests/longest_choice.rs)、[rust/unlaxer-runtime/tests/unique_longest.rs](../rust/unlaxer-runtime/tests/unique_longest.rs)、[rust/unlaxer-runtime/tests/zero_repeat.rs](../rust/unlaxer-runtime/tests/zero_repeat.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/PredictiveChoiceMetricsConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/PredictiveChoiceMetricsConformanceTest.java)

共通 fixture: [conformance/core-combinators/cases.tsv](../conformance/core-combinators/cases.tsv)、[conformance/core-combinators/README.md](../conformance/core-combinators/README.md)、[conformance/predictive-choice-metrics/cases.tsv](../conformance/predictive-choice-metrics/cases.tsv)

追跡: [#853](https://github.com/opaopa6969/unlaxer-parser/issues/853)、[#204](https://github.com/opaopa6969/unlaxer-parser/issues/204)

### graph-utilities

**対応済み（記載した共通契約）**。Flatten は子の子を Chain にし、Reverse は List と (Name, Parsers) の constructor だけ子を逆順にする（varargs の constructor は逆順にしない）。ParserHolder・MappedSingleCharacterParserHolder は受け取った引数を捨てて child.parse(context) を呼び、ParserWrapper は保存した kind・反転で子を呼ぶ。共通 corpus conformance/core-combinators/cases.tsv の flatten_chain・flatten_choice・reverse_list・reverse_named_parsers・reverse_varargs・reverse_named_varargs・wrapper_consumed_inverted・wrapper_virtual_consumed・wrapper_virtual_match_only_inverted・chain_wrapper_match_only を、12入力 × token kind 4種 × 反転で両言語の受理と両 cursor を照合する。kind を virtual に固定する ParserWrapper は、custom parser から `parse_with_token_mode(&p, kind, invert)` を呼べば、受け継いだ引数を無視して同じ値になる。holder の既定形・matchOnly 固定・matchOnly+反転固定・ParserHolder(MatchOnly) は、#846 の holders.tsv で比較済み。consumed+反転固定・virtual kind 固定は、その custom parser を `.stop_consume().stop_invert()` で包む（virtual は包まず、terminator では本体を Sequence にする）と CST・葉も一致し、holders.tsv で照合する（#716）。`p.invert_match()` は自分の node を持つので CST が1段深く、この写しには使わない。createMetaToken=false は Java の token 木の組み立て方を決める設定で、受理と cursor を変えず、meta-function 行で照合する。

利用経路: `ParserWrapper(p)` / `ParserHolder(p)` / `MappedSingleCharacterParserHolder(c)` ⇔ `p.stop_consume().stop_invert()`（Chain なら素の `p` も可）、`ParserWrapper(p, matchOnly, false)` / `ParserWrapper(MatchOnly(p))` ⇔ `p.match_only()`、`ParserWrapper(p, matchOnly, true)` ⇔ `p.invert_match().match_only()`、`ParserHolder(MatchOnly(p))` ⇔ `p.match_only().stop_consume().stop_invert()`。素の `p` と `Expr::sequence([p])` は CST の段数がずれるので写しにならない。Flatten は `Expr::sequence(children)`、Reverse は明示 `Vec::reverse`。Reverse の varargs は Java でも反転しないので、名前から全constructorを逆順扱いしない。 kind・反転を固定する一般形は、custom parser から `context.parse_with_token_mode(&p, kind, invert)` を呼ぶ。`ParserWrapper(p, consumed, true)` は `p.invert_match().stop_invert().stop_consume()`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Reverse.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Reverse.java#L10)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Flatten.java#L13](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Flatten.java#L13)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserHolder.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserHolder.java#L10)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserWrapper.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserWrapper.java#L10)、[rust/unlaxer-runtime/src/token.rs#L1](../rust/unlaxer-runtime/src/token.rs#L1)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/TerminatedRepeatParityTest.java)、[rust/unlaxer-runtime/tests/terminated_repeat.rs](../rust/unlaxer-runtime/tests/terminated_repeat.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java)、[rust/unlaxer-runtime/tests/core_combinators.rs](../rust/unlaxer-runtime/tests/core_combinators.rs)

共通 fixture: [conformance/terminated-repeat/holders.tsv](../conformance/terminated-repeat/holders.tsv)、[conformance/terminated-repeat/README.md](../conformance/terminated-repeat/README.md)、[conformance/core-combinators/cases.tsv](../conformance/core-combinators/cases.tsv)、[conformance/core-combinators/README.md](../conformance/core-combinators/README.md)

追跡: [#846](https://github.com/opaopa6969/unlaxer-parser/issues/846)、[#853](https://github.com/opaopa6969/unlaxer-parser/issues/853)

### trivia-recipes

**対応済み（記載した共通契約）**。SpaceDelimitor / WhiteSpaceDelimitedChain・LazyChain / BlockComment / CPPComment / CStyleDelimitor / CStyleDelimitorElements / CStyleDelimitedLazyChain を `recipes::composite` の同じ構成（終端は match-only の任意 terminator 付き反復）に対応付けた（#849）。共通表 composites.tsv で consumed/matchOnly の受理・両 cursor（CPPComment の match-only 終端で matched が先に進む値を含む）を照合する。

利用経路: `recipes::composite::{space_delimitor, white_space_delimited, block_comment, cpp_comment, cstyle_delimitor, cstyle_delimited}`。文法全体の trivia は既存の `trivia_scope` / `line_comment_scope` / UBNF `@whitespace` 等。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/combinator/WhiteSpaceDelimitedLazyChain.java#L16](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/WhiteSpaceDelimitedLazyChain.java#L16)、[unlaxer-common/src/main/java/org/unlaxer/parser/clang/BlockComment.java#L10](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/BlockComment.java#L10)、[unlaxer-common/src/main/java/org/unlaxer/parser/clang/CPPComment.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/CPPComment.java#L15)、[rust/unlaxer-runtime/src/recipes.rs#L303](../rust/unlaxer-runtime/src/recipes.rs#L303)、[rust/unlaxer-runtime/src/recipes.rs#L318](../rust/unlaxer-runtime/src/recipes.rs#L318)、[rust/unlaxer-runtime/src/recipes.rs#L443](../rust/unlaxer-runtime/src/recipes.rs#L443)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RuleTriviaConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RuleTriviaConformanceTest.java)

共通 fixture: [conformance/character-recipes/composites.tsv](../conformance/character-recipes/composites.tsv)、[conformance/token-propagation/sequence-trivia.tsv](../conformance/token-propagation/sequence-trivia.tsv)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### wildcard-interleave

**対応済み（記載した共通契約）**。WildCardInterleaveParser（指定 parser か任意の1コードポイントの反復）を `recipes::composite::wild_card_interleave(parsers)` に対応付けた（#849）。getParsedWithConcattedCharcter の文字の並びの再結合は、Rust では interleave parser の capture の間の原文として取り出す。Java は最後の interleave parser の後の並びを落としていたので、末尾も返すよう直した。共通表 composites.tsv で受理・両 cursor・再結合した並びを照合する。

利用経路: `recipes::composite::wild_card_interleave([p.capture("part")])` と、capture の間の原文を並びとする mapper（tests/character_recipes.rs）。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardInterleaveParser.java#L20](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardInterleaveParser.java#L20)、[rust/unlaxer-runtime/src/recipes.rs#L448](../rust/unlaxer-runtime/src/recipes.rs#L448)、[rust/unlaxer-runtime/src/lib.rs#L478](../rust/unlaxer-runtime/src/lib.rs#L478)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/CompositeRecipeParityTest.java)

共通 fixture: [conformance/character-recipes/composites.tsv](../conformance/character-recipes/composites.tsv)

追跡: [#849](https://github.com/opaopa6969/unlaxer-parser/issues/849)

### empty-eof

**対応済み（記載した共通契約）**。EmptyParser は EOF でなければ matched cursor を1文字進め、consumed cursor は動かさない（反転では進めない）。EndOfSourceParser は入力の終わりでだけ成功する。Rust は `Expr::JavaEmpty` / `Expr::Eof` で、純 PEG の `Expr::Empty` とは置き換えない。共通 corpus conformance/core-combinators/cases.tsv の empty・eof・word_then_empty・word_then_eof・match_only_then_empty・empty_then_word を、12入力（空・非BMP・CRLF を含む）× token kind 4種 × 反転で両言語の受理と両 cursor を照合する。NonOrdered の中での境界は nonordered の表で比較済み。

利用経路: `Expr::JavaEmpty` / `Expr::Eof`。UBNF の `EMPTY` / `EOF`。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyParser.java#L12)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfSourceParser.java#L11](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfSourceParser.java#L11)、[rust/unlaxer-runtime/src/lib.rs#L309](../rust/unlaxer-runtime/src/lib.rs#L309)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/CoreCombinatorParityTest.java)、[rust/unlaxer-runtime/tests/core_combinators.rs](../rust/unlaxer-runtime/tests/core_combinators.rs)、[rust/unlaxer-runtime/tests/nonordered.rs](../rust/unlaxer-runtime/tests/nonordered.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NonOrderedParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NonOrderedParityTest.java)

共通 fixture: [conformance/core-combinators/cases.tsv](../conformance/core-combinators/cases.tsv)、[conformance/core-combinators/README.md](../conformance/core-combinators/README.md)、[spec-corpus/nonordered/cases.tsv](../spec-corpus/nonordered/cases.tsv)

追跡: [#853](https://github.com/opaopa6969/unlaxer-parser/issues/853)

### unicode-ci

**対応済み（記載した共通契約）**。UnicodeIgnoreCaseWordParser の固定Unicode17 simple fold、原文CP、invert/match-only、派生wordの契約。JDK依存の旧IgnoreCase版は別行。

利用経路: `Expr::case_insensitive("text")`、UBNF `CI(...)`。

実装: [rust/unlaxer-runtime/src/lib.rs#L408](../rust/unlaxer-runtime/src/lib.rs#L408)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParser.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParser.java#L15)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParserTest.java)、[rust/unlaxer-runtime/tests/case_insensitive.rs](../rust/unlaxer-runtime/tests/case_insensitive.rs)

共通 fixture: [spec-corpus/case-insensitive/runtime.tsv](../spec-corpus/case-insensitive/runtime.tsv)

### grapheme

**対応済み（記載した共通契約）**。Unicode17 拡張書記素境界で1clusterを認識し、原文CP span・rollbackを共通 oracle で検証する。

利用経路: `Expr::Grapheme` / UBNF `GRAPHEME`。

実装: [rust/unlaxer-runtime/src/grapheme.rs#L1](../rust/unlaxer-runtime/src/grapheme.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/GraphemeParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/GraphemeParser.java#L12)

テスト: [unlaxer-common/src/test/java/org/unlaxer/source/GraphemeTest.java](../unlaxer-common/src/test/java/org/unlaxer/source/GraphemeTest.java)、[rust/unlaxer-runtime/tests/grapheme.rs](../rust/unlaxer-runtime/tests/grapheme.rs)

共通 fixture: [spec-corpus/grapheme/parser.tsv](../spec-corpus/grapheme/parser.tsv)

### name-snapshots

**対応済み（記載した共通契約）**。明示 immutable name snapshot の predicate と必要snapshotの entry boundaryは既存共通corpusで位置・失敗・rollbackを比較する。任意Token predicateとは別。

利用経路: `Expr::NamePredicate` / `NameResolutionScope`、`ParseContext::with_name_snapshots`。

実装: [rust/unlaxer-runtime/src/lib.rs#L210](../rust/unlaxer-runtime/src/lib.rs#L210)、[rust/unlaxer-runtime/src/names.rs#L1](../rust/unlaxer-runtime/src/names.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamePredicateParser.java#L9](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamePredicateParser.java#L9)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NamePredicateConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NamePredicateConformanceTest.java)、[rust/unlaxer-runtime/tests/name_scope_token_mode_reset.rs](../rust/unlaxer-runtime/tests/name_scope_token_mode_reset.rs)

共通 fixture: [unlaxer-dsl/src/test/resources/name-predicate/corpus.json](../unlaxer-dsl/src/test/resources/name-predicate/corpus.json)

### recovery

**対応済み（記載した共通契約）**。SyncPointRecoveryParser と Rust `Expr::recover(mode, tokens, message)` は sync/before-sync/skip の進み方、CST marker、state rollback が既存共通 corpus（spec-corpus/recovery/corpus.json、生成 parser 経由）で一致し、RecoveryConformanceTest は Java `RecoveryDiagnostic.from(ParseContext)` / `from(Token)` を Rust `ParseContext::recoveries()` / `Tree::recoveries()` と比べる。#854 で手書きの全公開 constructor（同期 token だけ・Name 付き・Mode 指定）と `withMessage`、3 Mode、空・重複 token の拒否、外側 Chain の失敗での rollback を conformance/recovery-handwritten/cases.tsv（7 構築×5 token 集合×9 入力、非BMP・CRLF・空入力を含む）で両版から照合し、Java では成功時に from(ParseContext) と from(Token) の一致も確かめる。Java の既定 message（syntax error: skipped to sync point）は Rust では明示の引数、Java が constructor で拒否する token 集合は Rust では回復なしの解析失敗になる。

利用経路: `expr.recover(RecoveryMode::Sync | BeforeSync | Skip, [";"], "message")`、`ParseContext::recoveries()` / `Tree::recoveries()`、UBNF `@recovery`。

実装: [rust/unlaxer-runtime/src/lib.rs#L567](../rust/unlaxer-runtime/src/lib.rs#L567)、[rust/unlaxer-runtime/src/lib.rs#L5434](../rust/unlaxer-runtime/src/lib.rs#L5434)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L11](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L11)

テスト: [rust/unlaxer-runtime/tests/recovery.rs](../rust/unlaxer-runtime/tests/recovery.rs)、[rust/unlaxer-runtime/tests/recovery_handwritten.rs](../rust/unlaxer-runtime/tests/recovery_handwritten.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/HandwrittenRecoveryParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/HandwrittenRecoveryParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RecoveryConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/RecoveryConformanceTest.java)

共通 fixture: [conformance/recovery-handwritten/cases.tsv](../conformance/recovery-handwritten/cases.tsv)、[spec-corpus/recovery/corpus.json](../spec-corpus/recovery/corpus.json)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### context-results

**対応済み（記載した共通契約）**。Parsed（succeeded/stopped/failed）・ParserCursor・Token・Token.empty・TokenKind（4種と反転）・TokenList・TransactionElement・ParseContext と withOptions・ParseContextBase・ParserContextScopeTree・Transaction と追加 commit action・TransactionalState・MutationAwareTransactionalState は、Rust の `ParseContext`（parse/parse_classic/parse_with_token_mode/transaction、position/matched_position、state・scope）、`ParseResult`/`ParseMatch`、`Tree` と token metadata として使える。共通 corpus で次を両版から照合する: 4 token kind×反転の両 cursor（character-recipes）、stopped を含む状態と両 cursor（suggest/stops.tsv、Rust は Suggestion::Stopped）、幅0の token と container（error-container）、transaction と commit action による記録の rollback（selected-choice。Java ChoiceCommitAction は AdditionalPreCommitAction）、token の portable metadata と単語の CST（token-metadata）、scope の入れ子（scopes.rs）。Java の object graph の走査 helper・診断の内部 record・thread-local など Rust に同じ形のない入口は別評価 context-java-hooks（言語固有）に分ける。

利用経路: `ParseContext::parse/parse_classic/transaction`、`position()/matched_position()`、`state/with_scope`、`Tree` と token metadata。任意外部副作用は登録state以外rollback対象にならない。

実装: [rust/unlaxer-runtime/src/lib.rs#L2688](../rust/unlaxer-runtime/src/lib.rs#L2688)、[rust/unlaxer-runtime/src/lib.rs#L2791](../rust/unlaxer-runtime/src/lib.rs#L2791)、[rust/unlaxer-runtime/src/lib.rs#L2973](../rust/unlaxer-runtime/src/lib.rs#L2973)、[unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39)、[rust/unlaxer-runtime/src/token.rs#L1](../rust/unlaxer-runtime/src/token.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L31](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L31)

テスト: [rust/unlaxer-runtime/tests/character_recipes.rs](../rust/unlaxer-runtime/tests/character_recipes.rs)、[rust/unlaxer-runtime/tests/error_container.rs](../rust/unlaxer-runtime/tests/error_container.rs)、[rust/unlaxer-runtime/tests/scopes.rs](../rust/unlaxer-runtime/tests/scopes.rs)、[rust/unlaxer-runtime/tests/selected_choice.rs](../rust/unlaxer-runtime/tests/selected_choice.rs)、[rust/unlaxer-runtime/tests/suggest.rs](../rust/unlaxer-runtime/tests/suggest.rs)、[rust/unlaxer-runtime/tests/token_metadata.rs](../rust/unlaxer-runtime/tests/token_metadata.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/ErrorContainerParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ErrorContainerParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/SuggestParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/SuggestParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SelectedChoiceParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/posix/CharacterRecipeParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/posix/CharacterRecipeParityTest.java)

共通 fixture: [conformance/character-recipes/cases.tsv](../conformance/character-recipes/cases.tsv)、[conformance/error-container/cases.tsv](../conformance/error-container/cases.tsv)、[conformance/selected-choice/cases.tsv](../conformance/selected-choice/cases.tsv)、[conformance/suggest/stops.tsv](../conformance/suggest/stops.tsv)、[conformance/token-metadata/metadata.tsv](../conformance/token-metadata/metadata.tsv)、[conformance/token-metadata/words.tsv](../conformance/token-metadata/words.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### parse-bindings

**対応済み（記載した共通契約）**。withBindings は map/listを固定し、文字列の順序・重複・空を保持する共通契約。Rustは所有権、Javaはcopyで保持する。

利用経路: `ParseContext::with_bindings(source, map, options)`。

実装: [rust/unlaxer-runtime/src/lib.rs#L2482](../rust/unlaxer-runtime/src/lib.rs#L2482)、[unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ParseBindingsConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ParseBindingsConformanceTest.java)

共通 fixture: [spec-corpus/parse-bindings/runtime.json](../spec-corpus/parse-bindings/runtime.json)

### error-container

**対応済み（記載した共通契約）**。ErrorMessageParser.expected(message[, name]) は入力を読まずに失敗し、その位置の期待候補に message を出す。Rust は `Expr::Error(message)`。通常 constructor は入力を消費せずに成功し、consumed cursor に幅0の token を置く container で、ContainerParser.getRangedContents が parser class で木から集める。Rust は幅0の名前付き capture を返す parser に移し、最終 capture を名前で絞る（parser class の代わりに明示名）。共通 corpus conformance/error-container/cases.tsv（6形×10入力×consumed/matchOnly）で受理、両 cursor、最終木に残る container の範囲と message（matchOnly でも consumed 位置、choice 敗者・外側失敗では残らない）、失敗時の最遠位置と期待候補を両版で照合する。Java の DETAILED 診断は先頭要素の失敗位置にも後続要素の期待候補を並べるが、これは診断表示の既知差（diagnostic-display）で、表はヒントの parser に到達する形に限る。

利用経路: 失敗 hint は `Expr::Error("expected")`。成功 container は幅0の `Capture { name, span }` を返す custom parser（rust/unlaxer-runtime/tests/error_container.rs）と、名前による capture の抽出。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/ErrorMessageParser.java#L15](../unlaxer-common/src/main/java/org/unlaxer/parser/ErrorMessageParser.java#L15)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ContainerParser.java#L16](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ContainerParser.java#L16)、[rust/unlaxer-runtime/src/lib.rs#L318](../rust/unlaxer-runtime/src/lib.rs#L318)、[rust/unlaxer-runtime/src/token.rs#L1](../rust/unlaxer-runtime/src/token.rs#L1)

テスト: [unlaxer-common/src/test/java/org/unlaxer/ErrorMessageParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/ErrorMessageParserTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/ErrorContainerParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ErrorContainerParityTest.java)、[rust/unlaxer-runtime/tests/error_container.rs](../rust/unlaxer-runtime/tests/error_container.rs)

共通 fixture: [conformance/error-container/cases.tsv](../conformance/error-container/cases.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### first-predictors

**対応済み（記載した共通契約）**。Java FirstSet（EMPTY/EPSILON/UNKNOWN・ofCodePoints・asNullable・withNonAscii・union・unionStarts・isUnknown・isNullable・mayStartWith・equals/hashCode・toString）と FirstSets.of(Parser) を、Rust 公開 `FirstSet`（同名の定数・`of_code_points`・`as_nullable`・`with_non_ascii`・`union`・`union_starts`・`is_unknown`・`is_nullable`・`may_start_with`/`may_start`・Eq/Hash・Java と同じ書式の Display）と `FirstSets::of(&grammar)` の `rule(id)`/`expression(&expr)` へ対応させた。Rust の公開照会は parser の内部表（first::table と cache）と同じ不動点を、資源上限付きで呼出し時だけ実行し（深さ 1,024・式 node 100,000・1,000 round を超えると全 rule が UNKNOWN、rule 数と None の境界は不変）、呼出し側所有の snapshot を返す。parser はそれを読まず、通常 parse の field・分岐・確保は増えない。共通 first-sets corpus（38 id・48行）で Literal/Choice/Sequence/Optional/Repeat/EOF assertion/残りを消費する反復/非BMP/nullable/独自parser/左再帰・相互再帰と集合演算を、Java 実測の toString・flag・全ASCII/入力末尾/非ASCII3点の may_start に両言語で照合し、照会が独自 parser の parse と Rust の Custom/Character callback を実行しないことを検査する。各行の Java parser と Rust 式は生成器の対応か同じ意味の公開 API の組で、accepts.tsv の21 id で受理・消費 code point 数を両版が8入力で実測照合する。同じ primitive の精度だけの差10組（Java EOF assertion の body 集合・空の語 WordParser("")・SingleCharacterParser の非ASCII・Character predicate・Classic Not・PegLookahead・UnicodeIgnoreCaseWordParser・空 Chain/Choice）は host 別行と parity-ledger `first-set-query` に記す。Rust の Eq/Hash は trivia も比べる（表示は Java と同じ）。幅0成功の空 literal の Java 対 Lexing.LiteralParser("") は unlaxer-dsl にあり共通行はない。Rust だけの trivia は `skips_trivia` で別に報告し、範囲外 rule は `None`、範囲外 `Expr::Rule` は UNKNOWN。言語固有: Serializable は持たず Copy 値、Java の parser instance cache は Rust にない、資源上限は値を Java に揃えたが数え方が違い（Java は共有 instance・幅優先 round・深さ上限なし、Rust は式の木の node・rule id 順の round・深さ 1,024）境界の位置は一致しない、ofCodePoints の負数・surrogate は char で表せない。表にない Java parser 型（反転・MatchOnly・recovery など）の1型ずつの共通行は作らず、Java の規則（不明な型は UNKNOWN として除外しない）と、除外しても結果が変わらないこと（FirstSetExclusionTest・candidate_exclusion）で押さえる。

利用経路: Java の `DeclaresFirstSet` は独自の `parse` を持つ終端 parser が先頭集合を申告する口で、Rust は式が閉じた enum なので口は要らず、`first::of` が `LexicalToken` と `LexicalTriviaScope` の字句式から同じ集合を求める（共通表 `conformance/first-sets/lexical.tsv`、#262）。`FirstSets::of(&grammar).rule(id)`（Java `FirstSets.of(parser)` の rule 単位）、inline 式は `FirstSets::expression(&expr)`、集合は `FirstSet::of_code_points([..])` と `union`/`union_starts`。`may_start_with(Option<char>, whitespace)` の `whitespace` は parse の trivia 方針で、Java と同じ観測は `false`。新たな memo 安全宣言・性能施策は含めない（#184/#197）。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/FirstSet.java#L19](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSet.java#L19)、[unlaxer-common/src/main/java/org/unlaxer/parser/FirstSets.java#L60](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSets.java#L60)、[rust/unlaxer-runtime/src/first.rs#L57](../rust/unlaxer-runtime/src/first.rs#L57)、[rust/unlaxer-runtime/src/first.rs#L163](../rust/unlaxer-runtime/src/first.rs#L163)、[rust/unlaxer-runtime/src/first.rs#L268](../rust/unlaxer-runtime/src/first.rs#L268)、[rust/unlaxer-runtime/src/first.rs#L297](../rust/unlaxer-runtime/src/first.rs#L297)、[rust/unlaxer-runtime/src/first.rs#L310](../rust/unlaxer-runtime/src/first.rs#L310)、[rust/unlaxer-runtime/src/lib.rs#L59](../rust/unlaxer-runtime/src/lib.rs#L59)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/FirstSetParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/FirstSetParityTest.java)、[rust/unlaxer-runtime/tests/first_sets.rs](../rust/unlaxer-runtime/tests/first_sets.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/FirstSetExclusionTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/FirstSetExclusionTest.java)、[rust/unlaxer-runtime/tests/candidate_exclusion.rs](../rust/unlaxer-runtime/tests/candidate_exclusion.rs)

共通 fixture: [conformance/first-sets/cases.tsv](../conformance/first-sets/cases.tsv)、[conformance/first-sets/README.md](../conformance/first-sets/README.md)

追跡: [#853](https://github.com/opaopa6969/unlaxer-parser/issues/853)

### rule-diagnostics

**対応済み（記載した共通契約）**。GrammarRule の明示名（NamedChain/Choice・Supplier 経路）とクラス名既定（ItemParser→Item）の両方で、cases.tsv の失敗 RuleStack（DETAILED/AUTO、DETAILED_ON_FAILURE は記録なし）が Rust Rule.name の RuleFrame と一致する。nameOf の null/空白 override の class fallback・WordParser→Word と ParserPrinter の simple/detail/mostDetail は Java 固有の表示で construction.tsv の Java 列に固定し、Rust は常に明示の Rule.name と RuleStack を使う。

利用経路: `Rule { name: "Item", expression }` に名前を明示し、`ParseContext::rule_stack()` / `parse_detailed_shared_with_rule_stack` で frame を読む。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/GrammarRule.java#L26](../unlaxer-common/src/main/java/org/unlaxer/parser/GrammarRule.java#L26)、[unlaxer-common/src/main/java/org/unlaxer/parser/ParserPrinter.java#L7](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserPrinter.java#L7)、[rust/unlaxer-runtime/src/rule_stack.rs#L198](../rust/unlaxer-runtime/src/rule_stack.rs#L198)

テスト: [unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/ParserConstructionParityTest.java)、[rust/unlaxer-runtime/tests/parser_construction.rs](../rust/unlaxer-runtime/tests/parser_construction.rs)、[rust/unlaxer-runtime/tests/rule_stack.rs](../rust/unlaxer-runtime/tests/rule_stack.rs)

共通 fixture: [conformance/parser-construction/cases.tsv](../conformance/parser-construction/cases.tsv)、[conformance/parser-construction/construction.tsv](../conformance/parser-construction/construction.tsv)、[conformance/rule-stack/cases.tsv](../conformance/rule-stack/cases.tsv)

追跡: [#845](https://github.com/opaopa6969/unlaxer-parser/issues/845)

### incremental

**対応済み（記載した共通契約）**。SnapshotParseCache（Revisions・Stats）と IncrementalParseCache（CachedChunk・CacheStats・splitIntoChunks）は Rust `incremental::SnapshotParseCache` / `IncrementalParseCache` に対応する。既存の編集 corpus（spec-corpus/incremental-cache）は生成 parser の再利用と全再解析の一致を比べる。#854 で公開操作（put・get・getOrCompute 相当・invalidate・invalidateAll・clear・getCached・isCached・size・stats）を操作列として共通 corpus conformance/incremental-api/cases.tsv で両版から実行し、各操作の hit/miss と統計（件数・UTF-16 単位数・hits・misses）、LRU の追い出し、件数・単位数の上限、上限0、同じ鍵の置き換え、非BMP・CRLF を照合する。splitIntoChunks は区切り・引用符と escape・非BMP の区切り（一致しない）・区切りなしを含む12例で照合する。CachedChunk.hash（SHA-256）は Java の内部鍵で取得経路がなく、CacheStats.hitRate は hits/misses からの派生値。編集後の部分 CST の再配置・接合は、Java `IncrementalParser`（Mode・Outcome）と Rust `incremental::IncrementalParser` が #1062 で対応する。spec-corpus/incremental-splicing の編集列を両版の生成 parser で実行し、mode・再利用範囲・再解析範囲・破棄数・AST・失敗位置を期待値と、CST・AST・診断を全文解析と照合する。

利用経路: `incremental::SnapshotParseCache::new(max_entries, max_utf16_units)` と `IncrementalParseCache`、`stats()`、`IncrementalParseCache::split_into_chunks(source, &[";"])`。編集は `incremental::IncrementalParser::new(&grammar, root, whitespace, &["Statement"])` の `parse` と `edit`。

実装: [rust/unlaxer-runtime/src/incremental.rs#L1](../rust/unlaxer-runtime/src/incremental.rs#L1)、[unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParseCache.java#L21](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParseCache.java#L21)、[rust/unlaxer-runtime/src/incremental.rs#L18](../rust/unlaxer-runtime/src/incremental.rs#L18)、[rust/unlaxer-runtime/src/incremental.rs#L194](../rust/unlaxer-runtime/src/incremental.rs#L194)、[rust/unlaxer-runtime/src/incremental.rs#L342](../rust/unlaxer-runtime/src/incremental.rs#L342)、[unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParser.java#L32](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParser.java#L32)

テスト: [rust/unlaxer-runtime/tests/incremental.rs](../rust/unlaxer-runtime/tests/incremental.rs)、[rust/unlaxer-runtime/tests/incremental_api.rs](../rust/unlaxer-runtime/tests/incremental_api.rs)、[unlaxer-common/src/test/java/org/unlaxer/parser/incremental/IncrementalApiParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/incremental/IncrementalApiParityTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/IncrementalCacheConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/IncrementalCacheConformanceTest.java)、[rust/unlaxer-runtime/tests/incremental_splice.rs](../rust/unlaxer-runtime/tests/incremental_splice.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/IncrementalSplicingConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/IncrementalSplicingConformanceTest.java)

共通 fixture: [conformance/incremental-api/cases.tsv](../conformance/incremental-api/cases.tsv)、[spec-corpus/incremental-cache/chunks.tsv](../spec-corpus/incremental-cache/chunks.tsv)、[spec-corpus/incremental-cache/edits.json](../spec-corpus/incremental-cache/edits.json)、[spec-corpus/incremental-splicing/edits.json](../spec-corpus/incremental-splicing/edits.json)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)、[#1062](https://github.com/opaopa6969/unlaxer-parser/issues/1062)

### token-memo

**言語固有（移植境界あり）**。Token.MemoSnapshot と prepareMemoSnapshot は Java object graphのcopy/予算境界。Rustのowned memo payloadは別表現。parser identityと任意host objectの安全宣言は既存#184で扱い重複issueを作らない。 公開 API 行の利用経路と、既存 memo corpus（memo-reset-policy・classic-memo・pure-success-memo）への接続は #854 で確認済み。 Token.rebase は増分解析（#1062）が保持した Token 木を新しい原文の位置へ写す Java 内部の copy で、Rust は CST の node を直接写す。

利用経路: 既存 memo options と pure-success-memo 契約。利用者が任意stateful parserを成功cacheへ無条件登録する機能ではない。

実装: [unlaxer-common/src/main/java/org/unlaxer/Token.java#L23](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L23)、[rust/unlaxer-runtime/src/lib.rs#L1](../rust/unlaxer-runtime/src/lib.rs#L1)

テスト: [rust/unlaxer-runtime/tests/pure_success_memo.rs](../rust/unlaxer-runtime/tests/pure_success_memo.rs)

共通 fixture: [conformance/pure-success-memo/generated-cases.json](../conformance/pure-success-memo/generated-cases.json)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)、[#184](https://github.com/opaopa6969/unlaxer-parser/issues/184)

### start-of-source

**対応済み（記載した共通契約）**。tokenKindの参照cursorがCP0かをinvertとXORして認識する。独立した line-boundary corpus で4 token kind（virtual consumedはmatchedを参照）・invert・両cursor・CST・失敗CP・二重rollbackと同一instance再試行をmemo2×診断3モードで比較する。新しいruntime APIは追加せず、Classicはtokenを作らないadapterを使う。関連static factoryの4経路とcache/独立instanceも実行する。

利用経路: 既存UBNF `token Boundary ::= BOF;` / `Expr::Lexical(.., LexicalExpression { op: Op::BOF, .. })`。Classicは `conformance/line-boundary/probe.rs` の `Expr::Custom` adapterがtoken_modeとposition/matched_positionを読み、同じLexicalExpression境界を検査する。語彙tokenとは零幅tokenの生成とinvertの契約を分ける。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfSourceParser.java#L13](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfSourceParser.java#L13)、[rust/unlaxer-runtime/src/lexical.rs#L63](../rust/unlaxer-runtime/src/lexical.rs#L63)、[rust/unlaxer-runtime/src/lib.rs#L140](../rust/unlaxer-runtime/src/lib.rs#L140)、[conformance/line-boundary/probe.rs#L20](../conformance/line-boundary/probe.rs#L20)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DeclarativeTokenConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DeclarativeTokenConformanceTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ContextualLexingConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ContextualLexingConformanceTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java)、[rust/unlaxer-runtime/tests/line_boundary.rs](../rust/unlaxer-runtime/tests/line_boundary.rs)

共通 fixture: [spec-corpus/declarative-tokens/tokens.ubnf](../spec-corpus/declarative-tokens/tokens.ubnf)、[spec-corpus/declarative-tokens/runtime.json](../spec-corpus/declarative-tokens/runtime.json)、[conformance/line-boundary/cases.tsv](../conformance/line-boundary/cases.tsv)、[conformance/line-boundary/transactions.tsv](../conformance/line-boundary/transactions.tsv)、[conformance/line-boundary/lexical.tsv](../conformance/line-boundary/lexical.tsv)、[conformance/line-boundary/README.md](../conformance/line-boundary/README.md)

追跡: [#848](https://github.com/opaopa6969/unlaxer-parser/issues/848)

### portable-metadata

**対応済み（記載した共通契約）**。PortableTokenMetadata の register/registerGenerated、extra/related の追加・削除、snapshot と transaction rollback は Rust token metadata（NodeId/TokenInfo、put_token_extra/put_related_token/add_token_node）と共通 metadata.tsv/words.tsv で比較する。任意 Java Object を持つ Token の extraObject は context-results の別行。

利用経路: `ParseContext::token_node_id/token_info/put_token_extra/remove_token_extra/put_related_token/add_token_node`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L15](../unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L15)、[rust/unlaxer-runtime/src/token.rs#L51](../rust/unlaxer-runtime/src/token.rs#L51)、[rust/unlaxer-runtime/src/token.rs#L323](../rust/unlaxer-runtime/src/token.rs#L323)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java)、[rust/unlaxer-runtime/tests/token_metadata.rs](../rust/unlaxer-runtime/tests/token_metadata.rs)

共通 fixture: [conformance/token-metadata/metadata.tsv](../conformance/token-metadata/metadata.tsv)、[conformance/token-metadata/words.tsv](../conformance/token-metadata/words.tsv)

### name-snapshot-api

**対応済み（記載した共通契約）**。NameSnapshot/Requirement と NameResolution の begin/end/matches/reject/failure は、withBindings 経由の解決・未解決・snapshot 欠落を memo/diagnostics 設定ごとに共通 name-snapshots corpus で両 host が比較する（生成 parser から呼ばれる static は Rust runtime 内部の解決処理）。#854 で validateId・validateVersion・validateName・bindingPrefix・bindingsOf・fromContext を Rust `names::validate_id` / `validate_version` / `validate_name` / `binding_prefix` / `bindings_of` / `from_context`（`binding_prefix` と `from_context` を公開）と共通 corpus conformance/name-snapshot-api/cases.tsv で照合する。長さの上限（128・256 code point）、ASCII 外・制御文字、64件の上限、重複 id、束縛からの再構築（version の件数違い、type と value の重複名、不正な名前）の拒否 message まで一致する。孤立サロゲートの名前は Rust の文字列で表せない。

利用経路: `ParseContext::with_name_snapshots` と `names::Snapshot`、`names::{validate_id, validate_version, validate_name, binding_prefix, bindings_of, from_context}`、`Expr::NamePredicate`/`NameResolutionScope`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L6](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L6)、[unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L7](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L7)、[rust/unlaxer-runtime/src/names.rs#L27](../rust/unlaxer-runtime/src/names.rs#L27)、[rust/unlaxer-runtime/src/names.rs#L161](../rust/unlaxer-runtime/src/names.rs#L161)、[rust/unlaxer-runtime/src/names.rs#L101](../rust/unlaxer-runtime/src/names.rs#L101)、[rust/unlaxer-runtime/src/names.rs#L138](../rust/unlaxer-runtime/src/names.rs#L138)

テスト: [rust/unlaxer-runtime/tests/name_snapshot_api.rs](../rust/unlaxer-runtime/tests/name_snapshot_api.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/NameSnapshotApiParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/NameSnapshotApiParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NameSnapshotTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NameSnapshotTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NameSnapshotConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/NameSnapshotConformanceTest.java)

共通 fixture: [conformance/name-snapshot-api/cases.tsv](../conformance/name-snapshot-api/cases.tsv)、[spec-corpus/name-snapshots/runtime.json](../spec-corpus/name-snapshots/runtime.json)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### parse-options-diagnostics

**対応済み（記載した共通契約）**。ParseOptions の Diagnostics 設定、DETAILED の最遠失敗・期待名・rule stack、COMMIT/LABEL の RaisedFailure、深さ上限と LongestChoice の試行上限の ParseLimitException は、Rust の ParseOptions/Diagnostics・ParseDiagnostic・RaisedFailure・RuleStack・resource_limit と既存共通 corpus（rule-stack、prior-matched-diagnostics、resource-abort、nested-longest-choice）で比較する。#1194 で、上限より先の最遠の構文失敗（ParseLimitException.farthestFailureOffset/farthestExpected と Rust の ParseDiagnostic.farthest・ParseContext::syntax_failure_before_limit）を conformance/depth-limit-syntax で両言語照合した。#856 で、DiagnosticFormatter の offset 版・行桁版の出力（Java 実測 192 行、CRLF/CR/非BMP/tab/空/範囲外）、最遠失敗の行・桁（failure.tsv）、DiagnosticsSafety/DiagnosticsAgnostic と Rust grammar_allows_deferred_diagnostics/CustomWith 宣言の再実行可否（safety.tsv）を conformance/diagnostic-format で両言語照合した。Java の文字集合クラスは信頼され Rust の Expr::character は不透明な関数のため false になる差は、Auto の方式選択だけで診断結果は変わらないことを README に記す。Java の parser クラス名を返す試行履歴・スタック要素・期待ヒントは failure-introspection 行。 Java の LongestChoice の候補試行上限は ParseOptions で指定できる（#1029）。Rust の全入力入口は勝者を保持するため、同じ文法でも Java の上限に達する形を受理する。Rust の Classic 入口は Java と同じく勝者を再実行し、同じ上限を ParseOptions::with_longest_choice_attempt_limit で共有する（#1030）。 種別を直接指定する入口（`parse_with_token_mode` / `parse_token`）も、最も外側の成功で rule stack を空にする（#716、conformance/rule-stack/direct-entry.tsv 20 行）。

利用経路: `ParseOptions::default().with_diagnostics(Diagnostics::Detailed)`、失敗時の `ParseDiagnostic`（`farthest`・`expected`）、`RaisedFailure`、`RuleStack`、整形は `diagnostic_format::{format, format_line_column, line_column}`、再実行可否は `grammar_allows_deferred_diagnostics` と `Expr::CustomWith { reads_diagnostics, replayable }`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L6](../unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L6)、[unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L9](../unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L9)、[unlaxer-common/src/main/java/org/unlaxer/context/RuleStack.java#L21](../unlaxer-common/src/main/java/org/unlaxer/context/RuleStack.java#L21)、[unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L19](../unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L19)、[rust/unlaxer-runtime/src/lib.rs#L676](../rust/unlaxer-runtime/src/lib.rs#L676)、[rust/unlaxer-runtime/src/lib.rs#L698](../rust/unlaxer-runtime/src/lib.rs#L698)、[rust/unlaxer-runtime/src/lib.rs#L850](../rust/unlaxer-runtime/src/lib.rs#L850)、[rust/unlaxer-runtime/src/lib.rs#L878](../rust/unlaxer-runtime/src/lib.rs#L878)、[rust/unlaxer-runtime/src/diagnostic_format.rs#L30](../rust/unlaxer-runtime/src/diagnostic_format.rs#L30)、[rust/unlaxer-runtime/src/diagnostic_format.rs#L12](../rust/unlaxer-runtime/src/diagnostic_format.rs#L12)、[rust/unlaxer-runtime/src/lib.rs#L7225](../rust/unlaxer-runtime/src/lib.rs#L7225)

テスト: [rust/unlaxer-runtime/tests/depth_limit_syntax.rs](../rust/unlaxer-runtime/tests/depth_limit_syntax.rs)、[rust/unlaxer-runtime/tests/diagnostic_format.rs](../rust/unlaxer-runtime/tests/diagnostic_format.rs)、[rust/unlaxer-runtime/tests/diagnostics_policy.rs](../rust/unlaxer-runtime/tests/diagnostics_policy.rs)、[rust/unlaxer-runtime/tests/nested_longest_work.rs](../rust/unlaxer-runtime/tests/nested_longest_work.rs)、[rust/unlaxer-runtime/tests/prior_matched_diagnostics.rs](../rust/unlaxer-runtime/tests/prior_matched_diagnostics.rs)、[rust/unlaxer-runtime/tests/resource_publication.rs](../rust/unlaxer-runtime/tests/resource_publication.rs)、[rust/unlaxer-runtime/tests/rule_stack.rs](../rust/unlaxer-runtime/tests/rule_stack.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/DiagnosticFormatterParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/DiagnosticFormatterParityTest.java)、[unlaxer-common/src/test/java/org/unlaxer/context/PriorMatchedDiagnosticsTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/PriorMatchedDiagnosticsTest.java)、[unlaxer-common/src/test/java/org/unlaxer/context/ResourcePublicationTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/ResourcePublicationTest.java)、[unlaxer-common/src/test/java/org/unlaxer/context/RuleStackTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/RuleStackTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NestedLongestChoiceTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/NestedLongestChoiceTest.java)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DepthLimitSyntaxConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/DepthLimitSyntaxConformanceTest.java)

共通 fixture: [conformance/depth-limit-syntax/cases.tsv](../conformance/depth-limit-syntax/cases.tsv)、[conformance/diagnostic-format/cases.tsv](../conformance/diagnostic-format/cases.tsv)、[conformance/diagnostic-format/failure.tsv](../conformance/diagnostic-format/failure.tsv)、[conformance/diagnostic-format/safety.tsv](../conformance/diagnostic-format/safety.tsv)、[conformance/nested-longest-choice/cases.tsv](../conformance/nested-longest-choice/cases.tsv)、[conformance/prior-matched-diagnostics/cases.tsv](../conformance/prior-matched-diagnostics/cases.tsv)、[conformance/resource-abort/cases.tsv](../conformance/resource-abort/cases.tsv)、[conformance/rule-stack/cases.tsv](../conformance/rule-stack/cases.tsv)、[conformance/rule-stack/direct-entry.tsv](../conformance/rule-stack/direct-entry.tsv)

追跡: [#856](https://github.com/opaopa6969/unlaxer-parser/issues/856)

### memo-policy

**対応済み（記載した共通契約）**。Memoization の設定と ParseOptions#withMemoization は Rust `ParseOptions { memoization: Memoization::.., .. }` に対応し、既存共通 corpus（conformance/memo-reset-policy、conformance/classic-memo）で設定別の受理・両 cursor・状態を両版で比べる。memo table の操作 hook と安全 marker は Java の combinator 実装の内部契約で、別評価 memo-table-hooks（言語固有）に分ける。context-aware memo の方針は #184 が正本。

利用経路: `ParseOptions { memoization: Memoization::.., .. }`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/Memoization.java#L4](../unlaxer-common/src/main/java/org/unlaxer/context/Memoization.java#L4)、[rust/unlaxer-runtime/src/lib.rs#L664](../rust/unlaxer-runtime/src/lib.rs#L664)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/MemoResetPolicyTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/MemoResetPolicyTest.java)、[rust/unlaxer-runtime/tests/memo_reset_policy.rs](../rust/unlaxer-runtime/tests/memo_reset_policy.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/ClassicMemoizationConformanceTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/ClassicMemoizationConformanceTest.java)、[rust/unlaxer-runtime/tests/classic_memo.rs](../rust/unlaxer-runtime/tests/classic_memo.rs)

共通 fixture: [conformance/memo-reset-policy/cases.tsv](../conformance/memo-reset-policy/cases.tsv)、[conformance/classic-memo/cases.tsv](../conformance/classic-memo/cases.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### debug-observers

**言語固有（移植境界あり）**。ParserListener/TransactionListener と listener container、breakpoint holder、debug specifier、ParserContextPrinter は JVM の parser instance とログ出力に結び付くホストの観測機構。Rust は上限付きの実 token trace と DAP の breakpoint/変数 hook を別契約で持つ。observer 例外の伝播と状態復元は observer-failures corpus で両 host を比較するが、listener の呼出し順・出力文字列・breakpoint の全API同値は検証しない。 2026-12-11 の #716 再監査でも言語固有のまま残した。Rust に listener API を足せない理由は言語の制約ではなく、parser instance を渡す API を作らない設計判断である。呼出し順まで Rust で要るときは、受け入れ条件を付けた issue を別に作る。

利用経路: `token_trace` による trace 取得、生成 host の `--dap`。任意 listener は ParseContext の外の明示 callback/adapter へ移す。

実装: [unlaxer-common/src/main/java/org/unlaxer/listener/ParserListener.java#L8](../unlaxer-common/src/main/java/org/unlaxer/listener/ParserListener.java#L8)、[unlaxer-common/src/main/java/org/unlaxer/context/TransactionListenerContainer.java#L12](../unlaxer-common/src/main/java/org/unlaxer/context/TransactionListenerContainer.java#L12)、[rust/unlaxer-runtime/src/token_trace.rs#L9](../rust/unlaxer-runtime/src/token_trace.rs#L9)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/ObserverFailureTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/ObserverFailureTest.java)、[rust/unlaxer-runtime/tests/observer_failures.rs](../rust/unlaxer-runtime/tests/observer_failures.rs)、[unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/TokenTraceConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/TokenTraceConformanceTest.java)、[rust/unlaxer-runtime/tests/token_trace.rs](../rust/unlaxer-runtime/tests/token_trace.rs)

共通 fixture: [conformance/observer-failures/cases.tsv](../conformance/observer-failures/cases.tsv)、[conformance/token-trace/leaves.tsv](../conformance/token-trace/leaves.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

### line-terminator

**対応済み（記載した共通契約）**。LineTerminatorParser / EndOfLineParserのCRLF→CR→LF→EOFの順序、Classicの4kind/invert、両cursor/reset、原CST/reduced CST、失敗CP、isEndOfSourceとstatic構築経路を独立corpusで比較する。memo OFF/SAFE_FAILURESと診断3モード、choice敗者・先読み・外側失敗後の再試行も比較。候補begin前のresetを反映しないJava FIRST除外は#861で修正し、旧Java専用例外30行を除いて全診断modeを主の共通oracleへ照合する。Rustは既存の正しいClassic経路を維持する。

利用経路: `Expr::choice([Literal("\r\n"), Literal("\r"), Literal("\n"), Eof])`。`probe.rs::line_end` をそのまま使い、診断モードで分岐するadapterは置かない。既存の語彙EOLは非消費の別契約としてlexical.tsvで比較する。

実装: [unlaxer-common/src/main/java/org/unlaxer/parser/elementary/LineTerminatorParser.java#L12](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/LineTerminatorParser.java#L12)、[unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfLineParser.java#L3](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfLineParser.java#L3)、[rust/unlaxer-runtime/src/lib.rs#L421](../rust/unlaxer-runtime/src/lib.rs#L421)、[conformance/line-boundary/probe.rs#L58](../conformance/line-boundary/probe.rs#L58)、[conformance/line-boundary/probe.rs#L79](../conformance/line-boundary/probe.rs#L79)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L39](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L39)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/LineBoundaryConformanceTest.java)、[rust/unlaxer-runtime/tests/line_boundary.rs](../rust/unlaxer-runtime/tests/line_boundary.rs)

共通 fixture: [conformance/line-boundary/cases.tsv](../conformance/line-boundary/cases.tsv)、[conformance/line-boundary/transactions.tsv](../conformance/line-boundary/transactions.tsv)、[conformance/line-boundary/lexical.tsv](../conformance/line-boundary/lexical.tsv)、[conformance/line-boundary/README.md](../conformance/line-boundary/README.md)

追跡: [#848](https://github.com/opaopa6969/unlaxer-parser/issues/848)、[#861](https://github.com/opaopa6969/unlaxer-parser/issues/861)

### semantic-predicates

**対応済み（記載した共通契約）**。#1006 の UBNF `@predicate` 用 runtime。Java の install（registry 所有コピー・64件・名前形式）/ Scope（全 requirement の entry 前検証・memo/FIRST 停止）/ Parser（CST 透過・false の rollback・sticky な predicate_missing/error/source/scope_missing）/ Candidate（原文 text と code point span）/ failure は、生成 Java・Java frontend の Rust・native Rust を別々に実行する共通 corpus で候補集合・prefix cursor・AST・診断を各診断 mode と memo OFF/ON で比較する。begin/end/test は生成 wrapper と Scope が呼ぶ内部手順で、直接呼出しの均衡契約は Java 単体だけ。Rust の低水準 context に registry を install しない場合は sticky 失敗を残さない（Java は predicate_missing）差を文書化した。任意の CST を見る条件は parsed-predicate 行（`ParseContext::parse_where`）で扱う。

利用経路: UBNF `@predicate('name')` と生成 `parse_tree_detailed_with_semantic_predicates`、runtime の `semantic_predicates::Bindings` / `ParseContext::with_semantic_predicates` / `Expr::SemanticPredicate` / `Expr::SemanticPredicateScope` / `parse_detailed_shared_with_semantic_predicates`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L14](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L14)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateParser.java#L19](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateParser.java#L19)、[unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateScope.java#L16](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateScope.java#L16)、[rust/unlaxer-runtime/src/semantic_predicates.rs#L46](../rust/unlaxer-runtime/src/semantic_predicates.rs#L46)、[rust/unlaxer-runtime/src/lib.rs#L224](../rust/unlaxer-runtime/src/lib.rs#L224)、[rust/unlaxer-runtime/src/lib.rs#L2207](../rust/unlaxer-runtime/src/lib.rs#L2207)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/SemanticPredicateConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/SemanticPredicateConformanceTest.java)、[unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SemanticPredicateParserTest.java](../unlaxer-common/src/test/java/org/unlaxer/parser/combinator/SemanticPredicateParserTest.java)、[rust/unlaxer-runtime/src/semantic_predicates.rs](../rust/unlaxer-runtime/src/semantic_predicates.rs)、[rust/unlaxer-generator/tests/semantic_predicate.rs](../rust/unlaxer-generator/tests/semantic_predicate.rs)、[rust/unlaxer-runtime/tests/semantic_predicate_source.rs](../rust/unlaxer-runtime/tests/semantic_predicate_source.rs)

共通 fixture: [unlaxer-dsl/src/test/resources/semantic-predicate/corpus.json](../unlaxer-dsl/src/test/resources/semantic-predicate/corpus.json)、[unlaxer-dsl/src/test/resources/semantic-predicate/invalid.json](../unlaxer-dsl/src/test/resources/semantic-predicate/invalid.json)

### request-cancellation

**対応済み（記載した共通契約）**。Java の ParseCancellation は要求ごとの協調キャンセル scope を thread-local に置き、check() と解析境界でトークンを確認する。Rust は cancellation::with_token が同じ scope を thread-local に置き、is_cancelled() を解析境界で確認する。通常の解析ではトークンを置かない。生成 Classic LSP の Java/Rust 実 stdio に同じ fixture（開始前・実行中・完了との競合・未知 ID・EOF/exit の後始末・後続要求・UTF-16 診断範囲）を送り、-32800 の応答回数と後続状態を照合する。

利用経路: `unlaxer_runtime::cancellation::with_token(Arc<AtomicBool>, || ...)` で要求の scope を作り、解析境界で `cancellation::is_cancelled()` を確認する。生成 LSP は `unlaxer-lsp` の要求 worker が ID ごとのトークンを渡す。

実装: [rust/unlaxer-runtime/src/cancellation.rs#L19](../rust/unlaxer-runtime/src/cancellation.rs#L19)、[rust/unlaxer-runtime/src/cancellation.rs#L10](../rust/unlaxer-runtime/src/cancellation.rs#L10)、[unlaxer-common/src/main/java/org/unlaxer/context/ParseCancellation.java#L7](../unlaxer-common/src/main/java/org/unlaxer/context/ParseCancellation.java#L7)

テスト: [unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ClassicLspCancellationConformanceTest.java](../unlaxer-dsl/src/test/java/org/unlaxer/dsl/codegen/ClassicLspCancellationConformanceTest.java)

共通 fixture: [docs/fixtures/classic-lsp/cancellation.json](../docs/fixtures/classic-lsp/cancellation.json)

追跡: [#1057](https://github.com/opaopa6969/unlaxer-parser/issues/1057)

### failure-introspection

**言語固有（移植境界あり）**。ParseFailureDiagnostics の TrialRecord・ParseStackElement・ExpectedHintCandidate と DiagnosticFormatter.format(Source, ParseFailureDiagnostics) の文言は、Java の parser オブジェクトのクラス名（getDeepestMatchedRule は例えば WordParser）と Java の token 表示から作られる。Rust には parser クラスがないため、同じ情報を rule 名の RuleStack と期待名 ParseDiagnostic.expected で表す（#856）。整形の配置（行・桁・caret）は diagnostic_format で共通に照合済み。

利用経路: `ParseDiagnostic.expected` を `display_expected` で連結した文言を `diagnostic_format::format(source, diagnostic.farthest.offset, &message)` に渡す。rule の文脈は `RuleStack` の rule 名。

実装: [rust/unlaxer-runtime/src/diagnostic_format.rs#L30](../rust/unlaxer-runtime/src/diagnostic_format.rs#L30)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/DiagnosticFormatterParityTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/DiagnosticFormatterParityTest.java)、[rust/unlaxer-runtime/tests/diagnostic_format.rs](../rust/unlaxer-runtime/tests/diagnostic_format.rs)

共通 fixture: [conformance/diagnostic-format/README.md](../conformance/diagnostic-format/README.md)

追跡: [#856](https://github.com/opaopa6969/unlaxer-parser/issues/856)

### memo-table-hooks

**言語固有（移植境界あり）**。PackratMemoTable の lookup/replay/commitSuccess/memoizeFailure/positionKeyOf/successKey/beginFailure/memoizeSuccess と Entry・PositionKey、SafeFailureMemoizable/SafeSuccessMemoizable marker は、Java の combinator が自分の parse の中で呼ぶ memo 表の hook と、parser class 単位で cache してよいと宣言する marker。Rust の memo は runtime の評価器の内部にあり、生成 rule の安全性は generator/runtime が判定し、custom parser は Parser trait の transaction で rollback されるので、利用者が memo 表を直接操作したり任意の custom parser を成功 cache へ登録したりする公開経路はない（#184 の方針で、安全性の判定なしに cache しない）。観測できる効果（memo の有無で受理・cursor・状態が変わらないこと）は memo-reset-policy・classic-memo・pure-success-memo の共通 corpus で両版を照合している。 IncrementalParseContext と Reuse は Java の IncrementalParser が memo 表の hook から部分木を接合するための内部 context。Rust は同じ処理を runtime の評価器の内部に持つ。公開の利用経路は assessment `incremental` を参照する。

利用経路: `ParseOptions { memoization: Memoization::.., .. }` で memo を選び、custom parser は `Parser` の実装として transaction に任せる。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L37](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L37)、[rust/unlaxer-runtime/src/lib.rs#L664](../rust/unlaxer-runtime/src/lib.rs#L664)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/MemoResetPolicyTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/MemoResetPolicyTest.java)、[rust/unlaxer-runtime/tests/memo_reset_policy.rs](../rust/unlaxer-runtime/tests/memo_reset_policy.rs)、[unlaxer-common/src/test/java/org/unlaxer/context/ClassicMemoizationConformanceTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/ClassicMemoizationConformanceTest.java)、[rust/unlaxer-runtime/tests/classic_memo.rs](../rust/unlaxer-runtime/tests/classic_memo.rs)

共通 fixture: [conformance/memo-reset-policy/cases.tsv](../conformance/memo-reset-policy/cases.tsv)、[conformance/classic-memo/cases.tsv](../conformance/classic-memo/cases.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)、[#184](https://github.com/opaopa6969/unlaxer-parser/issues/184)

### context-java-hooks

**言語固有（移植境界あり）**。Token.AbstractDescendantFinder・ChildrenKind・ScanDirection、TokenList の combinedCursorRange/toSource、TypedToken、TokenEffecterWithMatcher は Java の token object graph を走査・型付け・書き換える helper。Rust の CST は `Tree` の node 番号と `Span` で、子の走査は `Node::children`（node 番号の列）、位置は `Span`、原文は `Tree::text(span)`、型付けは rule ID と capture 名で表す。ParseContext#getParseContextWithCurrentThread は Java の thread-local、ParseContextEffector は Java の構築時 callback、memoize() は Java の packrat 表を有効にする入口（Rust は ParseOptions の memoization）、DiagnosticSpeculation/FailureDiagnostic/LocalDiagnostic は Java の診断の内部 record、TransactionMetrics は Java の transaction 計数。AfterParse・GlobalScopeTree・PositionedElements は Java の parser object に付く後処理・scope 木・位置付き要素の interface、ParseException は Java の例外型で、Rust は `Result<_, ParseError>` を返す。いずれも観測できる結果（受理・両 cursor・CST・状態・診断）は context-results・diagnostic 系の共通 corpus で比べ、この形そのものは移植しない。

利用経路: `ParseContext`（`ParseOptions` で memo・診断を選ぶ）、`Tree` と `Span`、`ParseError`。

実装: [unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39)、[rust/unlaxer-runtime/src/lib.rs#L2688](../rust/unlaxer-runtime/src/lib.rs#L2688)

テスト: [unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java](../unlaxer-common/src/test/java/org/unlaxer/context/PortableTokenMetadataTest.java)、[rust/unlaxer-runtime/tests/token_metadata.rs](../rust/unlaxer-runtime/tests/token_metadata.rs)

共通 fixture: [conformance/token-metadata/metadata.tsv](../conformance/token-metadata/metadata.tsv)

追跡: [#854](https://github.com/opaopa6969/unlaxer-parser/issues/854)

## 全公開 API（機械列挙との一致を検査）

各行は上の判定へ対応する。static は factory 以外の公開 utility も保守的に含める。

| Java API / 宣言位置 | 種別 | 状態 | Rust 経路・根拠 |
|---|---|---|---|
| [`CapturedValue`](../unlaxer-common/src/main/java/org/unlaxer/CapturedValue.java#L6) | type | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`CapturedValue#from(Source,Source,int)`](../unlaxer-common/src/main/java/org/unlaxer/CapturedValue.java#L32) | static | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`CapturedValue#provenanceOf(Source,Source)`](../unlaxer-common/src/main/java/org/unlaxer/CapturedValue.java#L20) | static | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`CapturedValue.Provenance`](../unlaxer-common/src/main/java/org/unlaxer/CapturedValue.java#L7) | type | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`Committed`](../unlaxer-common/src/main/java/org/unlaxer/Committed.java#L15) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`Name`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#classBaseOf(Object)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L49) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#of(Class<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L37) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#of(Class<?>,Specifier<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L41) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#of(Class<?>,String)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L45) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#of(Enum<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L33) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Name#of(String)`](../unlaxer-common/src/main/java/org/unlaxer/Name.java#L29) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`Parsed`](../unlaxer-common/src/main/java/org/unlaxer/Parsed.java#L3) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`Parsed.Status`](../unlaxer-common/src/main/java/org/unlaxer/Parsed.java#L7) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`ParserCursor`](../unlaxer-common/src/main/java/org/unlaxer/ParserCursor.java#L6) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`ParserFinder`](../unlaxer-common/src/main/java/org/unlaxer/ParserFinder.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserFinderFromRoot`](../unlaxer-common/src/main/java/org/unlaxer/ParserFinderFromRoot.java#L10) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserFinderToChild`](../unlaxer-common/src/main/java/org/unlaxer/ParserFinderToChild.java#L13) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserFinderToRoot`](../unlaxer-common/src/main/java/org/unlaxer/ParserFinderToRoot.java#L10) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserHierarchy`](../unlaxer-common/src/main/java/org/unlaxer/ParserHierarchy.java#L14) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserHierarchy.NameKind`](../unlaxer-common/src/main/java/org/unlaxer/ParserHierarchy.java#L29) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserNameContext`](../unlaxer-common/src/main/java/org/unlaxer/ParserNameContext.java#L9) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserPath`](../unlaxer-common/src/main/java/org/unlaxer/ParserPath.java#L11) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`ParserTaggable`](../unlaxer-common/src/main/java/org/unlaxer/ParserTaggable.java#L8) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`PropagatedTag`](../unlaxer-common/src/main/java/org/unlaxer/PropagatedTag.java#L6) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`RecursiveTaggable`](../unlaxer-common/src/main/java/org/unlaxer/RecursiveTaggable.java#L6) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`RecursiveTaggable.PropagatedTaggable`](../unlaxer-common/src/main/java/org/unlaxer/RecursiveTaggable.java#L52) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L5) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#classBaseOf(Object)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L49) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#of(Class<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L37) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#of(Class<?>,Specifier<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L41) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#of(Class<?>,String)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L45) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#of(Enum<?>)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L33) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Tag#of(String)`](../unlaxer-common/src/main/java/org/unlaxer/Tag.java#L29) | static | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`TaggableAccessor`](../unlaxer-common/src/main/java/org/unlaxer/TaggableAccessor.java#L3) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`Token`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L23) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`Token#empty(TokenKind,EndExclusiveCursor,Parser)`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L485) | static | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`Token#prepareMemoSnapshot(TokenList,List<Token>,long)`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L159) | static | 言語固有（移植境界あり） | [token-memo](#token-memo) |
| [`Token#prepareMemoSnapshot(TokenList,long)`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L148) | static | 言語固有（移植境界あり） | [token-memo](#token-memo) |
| [`Token.AbstractDescendantFinder`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L765) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`Token.ChildrenKind`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L56) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`Token.MemoSnapshot`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L335) | type | 言語固有（移植境界あり） | [token-memo](#token-memo) |
| [`Token.MemoSnapshot.Replay`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L374) | type | 言語固有（移植境界あり） | [token-memo](#token-memo) |
| [`Token.ScanDirection`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L606) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`TokenEffecterWithMatcher`](../unlaxer-common/src/main/java/org/unlaxer/TokenEffecterWithMatcher.java#L6) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`TokenKind`](../unlaxer-common/src/main/java/org/unlaxer/TokenKind.java#L7) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TokenKind#of(boolean)`](../unlaxer-common/src/main/java/org/unlaxer/TokenKind.java#L14) | static | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TokenList`](../unlaxer-common/src/main/java/org/unlaxer/TokenList.java#L19) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TokenList#combinedCursorRange(TokenList,PositionResolver)`](../unlaxer-common/src/main/java/org/unlaxer/TokenList.java#L259) | static | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`TokenList#of(List<Token>)`](../unlaxer-common/src/main/java/org/unlaxer/TokenList.java#L78) | static | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TokenList#of(Token[])`](../unlaxer-common/src/main/java/org/unlaxer/TokenList.java#L82) | static | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TokenList#toSource(TokenList,SourceKind)`](../unlaxer-common/src/main/java/org/unlaxer/TokenList.java#L305) | static | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`TokenPredicators`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L7) | type | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#afterToken(Token)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L54) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#allMatch()`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L50) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#beforeToken(Token)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L58) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#hasTag(Tag)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L73) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#hasTagInParent(Tag)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L77) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#noMatch()`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L46) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#parentPathEndsWith(String)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L86) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#parserImplements(Class<?>[])`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L9) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#parsers(Class<? extends Parser>[])`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L21) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#parsersMatchWithClass(Parser[])`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L34) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#pathEndsWith(String)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L82) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TokenPredicators#relation(Token,RangesRelation)`](../unlaxer-common/src/main/java/org/unlaxer/TokenPredicators.java#L62) | static | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`TransactionElement`](../unlaxer-common/src/main/java/org/unlaxer/TransactionElement.java#L18) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`TypedToken`](../unlaxer-common/src/main/java/org/unlaxer/TypedToken.java#L10) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`capture.CaptureSnapshot`](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L10) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`capture.CaptureSnapshot#from(Token)`](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L31) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`capture.CaptureSnapshot.Element`](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L12) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`capture.CaptureSnapshot.Error`](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L22) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`capture.CaptureSnapshot.SnapshotException`](../unlaxer-common/src/main/java/org/unlaxer/capture/CaptureSnapshot.java#L23) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`context.BreakPointSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/context/BreakPointSpecifier.java#L10) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.BreakPointSpecifierWithParser`](../unlaxer-common/src/main/java/org/unlaxer/context/BreakPointSpecifierWithParser.java#L10) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.CombinedDebugSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/context/CombinedDebugSpecifier.java#L6) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.CreateMetaTokenSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSpecifier.java#L3) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`context.CreateMetaTokenSpecifier#of(boolean)`](../unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSpecifier.java#L19) | static | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`context.CreateMetaTokenSprcifier`](../unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSprcifier.java#L7) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`context.CreateMetaTokenSprcifier#of(boolean)`](../unlaxer-common/src/main/java/org/unlaxer/context/CreateMetaTokenSprcifier.java#L25) | static | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`context.DiagnosticFormatter`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticFormatter.java#L22) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.DiagnosticFormatter#format(Source,ParseFailureDiagnostics)`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticFormatter.java#L74) | static | 言語固有（移植境界あり） | [failure-introspection](#failure-introspection) |
| [`context.DiagnosticFormatter#format(Source,int,String)`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticFormatter.java#L34) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.DiagnosticFormatter#format(Source,int,int,String)`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticFormatter.java#L60) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.DiagnosticsAgnostic`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticsAgnostic.java#L10) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.DiagnosticsSafety`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticsSafety.java#L12) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.DiagnosticsSafety#isDeferredDiagnosticsSafe(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/context/DiagnosticsSafety.java#L21) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.Memoization`](../unlaxer-common/src/main/java/org/unlaxer/context/Memoization.java#L4) | type | 対応済み（記載した共通契約） | [memo-policy](#memo-policy) |
| [`context.MutationAwareTransactionalState`](../unlaxer-common/src/main/java/org/unlaxer/context/MutationAwareTransactionalState.java#L12) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.NameResolution`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L7) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution#begin(ParseContext,List<NameSnapshot.Requirement>)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L23) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution#end(ParseContext,Frame)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L59) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution#failure(ParseContext)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L90) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution#matches(ParseContext,String,String,String,String,int,int)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L65) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution#reject(ParseContext,String,int,int,String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L84) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution.Failure`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L10) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameResolution.Frame`](../unlaxer-common/src/main/java/org/unlaxer/context/NameResolution.java#L11) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L6) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#bindingPrefix(String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L33) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#bindingsOf(List<NameSnapshot>)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L35) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#fromContext(ParseContext,String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L53) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#validateId(String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L19) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#validateName(String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L28) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot#validateVersion(String)`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L23) | static | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot.Kind`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L7) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.NameSnapshot.Requirement`](../unlaxer-common/src/main/java/org/unlaxer/context/NameSnapshot.java#L8) | type | 対応済み（記載した共通契約） | [name-snapshot-api](#name-snapshot-api) |
| [`context.PackratMemoTable`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L37) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#beginFailure(ParseContext,Parser)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L327) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#commitSuccess(ParseContext,Parser,TokenKind,boolean,PositionKey,ParseContext.FailureDiagnostic,Parser,Parsed)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L217) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#lookup(ParseContext,Parser,TokenKind,boolean)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L122) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#memoizeFailure(ParseContext,Parser,TokenKind,boolean,ParseContext.FailureDiagnostic)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L307) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#memoizeSuccess(ParseContext,ParseContext.FailureDiagnostic)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L334) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#positionKeyOf(ParseContext,TokenKind,boolean)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L374) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#replay(ParseContext,Parser,TokenKind,boolean,Entry)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L161) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable#successKey(ParseContext,Parser,TokenKind,boolean,ParseContext.FailureDiagnostic)`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L204) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable.Entry`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L51) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.PackratMemoTable.PositionKey`](../unlaxer-common/src/main/java/org/unlaxer/context/PackratMemoTable.java#L40) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.ParseCancellation`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseCancellation.java#L7) | type | 対応済み（記載した共通契約） | [request-cancellation](#request-cancellation) |
| [`context.ParseCancellation#check()`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseCancellation.java#L16) | static | 対応済み（記載した共通契約） | [request-cancellation](#request-cancellation) |
| [`context.ParseContext`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L39) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.ParseContext#getParseContextWithCurrentThread()`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L2029) | static | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseContext#memoize()`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L857) | static | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseContext#withBindings(Source,Map<String, ? extends List<String>>,ParseOptions,ParseContextEffector[])`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L725) | static | 対応済み（記載した共通契約） | [parse-bindings](#parse-bindings) |
| [`context.ParseContext#withNameSnapshots(Source,List<NameSnapshot>,ParseOptions,ParseContextEffector[])`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L731) | static | 対応済み（記載した共通契約） | [name-snapshots](#name-snapshots) |
| [`context.ParseContext#withOptions(Source,ParseOptions,ParseContextEffector[])`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L716) | static | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.ParseContext.DiagnosticSpeculation`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L1213) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseContext.FailureDiagnostic`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L961) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseContext.LocalDiagnostic`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContext.java#L1590) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseContextBase`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContextBase.java#L13) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.ParseContextEffector`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseContextEffector.java#L3) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.ParseFailureDiagnostics`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L9) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.ParseFailureDiagnostics.ExpectedHintCandidate`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L84) | type | 言語固有（移植境界あり） | [failure-introspection](#failure-introspection) |
| [`context.ParseFailureDiagnostics.ParseStackElement`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L43) | type | 言語固有（移植境界あり） | [failure-introspection](#failure-introspection) |
| [`context.ParseFailureDiagnostics.TrialRecord`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseFailureDiagnostics.java#L15) | type | 言語固有（移植境界あり） | [failure-introspection](#failure-introspection) |
| [`context.ParseLimitException`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseLimitException.java#L9) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.ParseOptions`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L6) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.ParseOptions#defaults()`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L47) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.ParseOptions#withMemoization(Memoization)`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L51) | static | 対応済み（記載した共通契約） | [memo-policy](#memo-policy) |
| [`context.ParseOptions.Diagnostics`](../unlaxer-common/src/main/java/org/unlaxer/context/ParseOptions.java#L8) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.ParserContextPrinter`](../unlaxer-common/src/main/java/org/unlaxer/context/ParserContextPrinter.java#L11) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.ParserContextPrinter#get(ParseContext,OutputLevel)`](../unlaxer-common/src/main/java/org/unlaxer/context/ParserContextPrinter.java#L13) | static | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.ParserContextScopeTree`](../unlaxer-common/src/main/java/org/unlaxer/context/ParserContextScopeTree.java#L12) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.ParserDebugSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/context/ParserDebugSpecifier.java#L6) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.PortableTokenMetadata`](../unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L15) | type | 対応済み（記載した共通契約） | [portable-metadata](#portable-metadata) |
| [`context.PortableTokenMetadata.Info`](../unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L26) | type | 対応済み（記載した共通契約） | [portable-metadata](#portable-metadata) |
| [`context.PortableTokenMetadata.NodeId`](../unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L16) | type | 対応済み（記載した共通契約） | [portable-metadata](#portable-metadata) |
| [`context.PortableTokenMetadata.Snapshot`](../unlaxer-common/src/main/java/org/unlaxer/context/PortableTokenMetadata.java#L34) | type | 対応済み（記載した共通契約） | [portable-metadata](#portable-metadata) |
| [`context.PredictiveChoiceMetrics`](../unlaxer-common/src/main/java/org/unlaxer/context/PredictiveChoiceMetrics.java#L17) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`context.RaisedFailure`](../unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L19) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.RaisedFailure#commit(String,int)`](../unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L44) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.RaisedFailure#label(String,int)`](../unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L48) | static | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.RaisedFailure.Kind`](../unlaxer-common/src/main/java/org/unlaxer/context/RaisedFailure.java#L22) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.RuleStack`](../unlaxer-common/src/main/java/org/unlaxer/context/RuleStack.java#L21) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.RuleStack.Frame`](../unlaxer-common/src/main/java/org/unlaxer/context/RuleStack.java#L32) | type | 対応済み（記載した共通契約） | [parse-options-diagnostics](#parse-options-diagnostics) |
| [`context.SafeFailureMemoizable`](../unlaxer-common/src/main/java/org/unlaxer/context/SafeFailureMemoizable.java#L8) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.SafeSuccessMemoizable`](../unlaxer-common/src/main/java/org/unlaxer/context/SafeSuccessMemoizable.java#L9) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.SemanticPredicateBindings`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L14) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#begin(ParseContext,List<String>)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L58) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#end(ParseContext,Frame)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L121) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#failure(ParseContext)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L127) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#install(ParseContext,Map<String, Predicate<Candidate>>)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L35) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#requireName(String)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L45) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings#test(ParseContext,String,Source,int)`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L79) | static | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings.Candidate`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L19) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings.Failure`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L20) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.SemanticPredicateBindings.Frame`](../unlaxer-common/src/main/java/org/unlaxer/context/SemanticPredicateBindings.java#L21) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`context.Transaction`](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L31) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.Transaction.AdditionalCommitAction`](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L224) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.Transaction.AdditionalPostCommitAction`](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L230) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.Transaction.AdditionalPreCommitAction`](../unlaxer-common/src/main/java/org/unlaxer/context/Transaction.java#L226) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`context.TransactionDebugSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/context/TransactionDebugSpecifier.java#L6) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.TransactionListenerContainer`](../unlaxer-common/src/main/java/org/unlaxer/context/TransactionListenerContainer.java#L12) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`context.TransactionMetrics`](../unlaxer-common/src/main/java/org/unlaxer/context/TransactionMetrics.java#L4) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`context.TransactionalState`](../unlaxer-common/src/main/java/org/unlaxer/context/TransactionalState.java#L7) | type | 対応済み（記載した共通契約） | [context-results](#context-results) |
| [`listener.BreakPointHolder`](../unlaxer-common/src/main/java/org/unlaxer/listener/BreakPointHolder.java#L8) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.BreakPointHolder.BreakPointMethod`](../unlaxer-common/src/main/java/org/unlaxer/listener/BreakPointHolder.java#L11) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.CombinedDebugListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/CombinedDebugListener.java#L16) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.DebugParserListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/DebugParserListener.java#L16) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.DebugTransactionListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/DebugTransactionListener.java#L19) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ExplicitBreakPointHolder`](../unlaxer-common/src/main/java/org/unlaxer/listener/ExplicitBreakPointHolder.java#L13) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ExplicitBreakPointHolderWithParser`](../unlaxer-common/src/main/java/org/unlaxer/listener/ExplicitBreakPointHolderWithParser.java#L14) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.LogOutputCountListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/LogOutputCountListener.java#L3) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.LogTriggeredParserListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/LogTriggeredParserListener.java#L11) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.OutputLevel`](../unlaxer-common/src/main/java/org/unlaxer/listener/OutputLevel.java#L3) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ParserListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/ParserListener.java#L8) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ParserListener.ParseParameters`](../unlaxer-common/src/main/java/org/unlaxer/listener/ParserListener.java#L37) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ParserListenerContainer`](../unlaxer-common/src/main/java/org/unlaxer/listener/ParserListenerContainer.java#L13) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.ParserListenerSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/listener/ParserListenerSpecifier.java#L10) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`listener.TransactionListener`](../unlaxer-common/src/main/java/org/unlaxer/listener/TransactionListener.java#L12) | type | 言語固有（移植境界あり） | [debug-observers](#debug-observers) |
| [`parser.AbstractParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/AbstractParser.java#L20) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.AfterParse`](../unlaxer-common/src/main/java/org/unlaxer/parser/AfterParse.java#L7) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`parser.ChainParsers`](../unlaxer-common/src/main/java/org/unlaxer/parser/ChainParsers.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ChildOccurs`](../unlaxer-common/src/main/java/org/unlaxer/parser/ChildOccurs.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ChoiceParsers`](../unlaxer-common/src/main/java/org/unlaxer/parser/ChoiceParsers.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.CollectingParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/CollectingParser.java#L12) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.ConstructedAbstractParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ConstructedAbstractParser.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.DeclaresFirstSet`](../unlaxer-common/src/main/java/org/unlaxer/parser/DeclaresFirstSet.java#L12) | type | 対応済み（記載した共通契約） | [first-predictors](#first-predictors) |
| [`parser.ErrorMessageParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ErrorMessageParser.java#L15) | type | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.ErrorMessageParser#expected(String)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ErrorMessageParser.java#L47) | static | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.ErrorMessageParser#expected(String,Name)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ErrorMessageParser.java#L51) | static | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.FirstSet`](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSet.java#L19) | type | 対応済み（記載した共通契約） | [first-predictors](#first-predictors) |
| [`parser.FirstSet#ofCodePoints(int[])`](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSet.java#L48) | static | 対応済み（記載した共通契約） | [first-predictors](#first-predictors) |
| [`parser.FirstSets`](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSets.java#L33) | type | 対応済み（記載した共通契約） | [first-predictors](#first-predictors) |
| [`parser.FirstSets#of(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/FirstSets.java#L60) | static | 対応済み（記載した共通契約） | [first-predictors](#first-predictors) |
| [`parser.GlobalScopeTree`](../unlaxer-common/src/main/java/org/unlaxer/parser/GlobalScopeTree.java#L8) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`parser.GrammarRule`](../unlaxer-common/src/main/java/org/unlaxer/parser/GrammarRule.java#L12) | type | 対応済み（記載した共通契約） | [rule-diagnostics](#rule-diagnostics) |
| [`parser.GrammarRule#nameOf(Object)`](../unlaxer-common/src/main/java/org/unlaxer/parser/GrammarRule.java#L26) | static | 対応済み（記載した共通契約） | [rule-diagnostics](#rule-diagnostics) |
| [`parser.HasChildParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/HasChildParser.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.HasChildrenParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/HasChildrenParser.java#L8) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Initializable`](../unlaxer-common/src/main/java/org/unlaxer/parser/Initializable.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.LazyAbstractParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyAbstractParser.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.LazyInstance`](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyInstance.java#L3) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.LazyOccursParserSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyOccursParserSpecifier.java#L6) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.LazyParserChildSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyParserChildSpecifier.java#L5) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.LazyParserChildrenSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/LazyParserChildrenSpecifier.java#L8) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.MetaFunctionParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/MetaFunctionParser.java#L3) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.NodeReduceMarker`](../unlaxer-common/src/main/java/org/unlaxer/parser/NodeReduceMarker.java#L7) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.NonTerminalSymbol`](../unlaxer-common/src/main/java/org/unlaxer/parser/NonTerminalSymbol.java#L6) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.NonTerminallSymbol`](../unlaxer-common/src/main/java/org/unlaxer/parser/NonTerminallSymbol.java#L7) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.ParseException`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParseException.java#L3) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`parser.Parser`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L13) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#checkTokenParsedBySpecifiedParser(Token,Class<? extends Parser>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L89) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#get(Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L54) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#get(Supplier<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L66) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#getSupplier(Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L58) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#isTokenParsedBySpecifiedParser(Token,Class<? extends Parser>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L84) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parser#newInstance(Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parser.java#L70) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryByClass`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L11) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryByClass#get(ASTNodeKind,Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L33) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryByClass#get(Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L23) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryByClass#newInstance(Class<T>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L62) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryByClass.ClassAndKind`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryByClass.java#L82) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryBySupplier`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryBySupplier.java#L9) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserFactoryBySupplier#get(Supplier<? extends Parser>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserFactoryBySupplier.java#L21) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserInitializer`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserInitializer.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParserPrinter`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserPrinter.java#L5) | type | 対応済み（記載した共通契約） | [rule-diagnostics](#rule-diagnostics) |
| [`parser.ParserPrinter#get(Parser,OutputLevel)`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParserPrinter.java#L7) | static | 対応済み（記載した共通契約） | [rule-diagnostics](#rule-diagnostics) |
| [`parser.Parsers`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parsers.java#L11) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parsers#of(List<Parser>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parsers.java#L110) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Parsers#of(Parser[])`](../unlaxer-common/src/main/java/org/unlaxer/parser/Parsers.java#L116) | static | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.ParsersSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/ParsersSpecifier.java#L8) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.PositionedElements`](../unlaxer-common/src/main/java/org/unlaxer/parser/PositionedElements.java#L7) | type | 言語固有（移植境界あり） | [context-java-hooks](#context-java-hooks) |
| [`parser.PropagatableDestination`](../unlaxer-common/src/main/java/org/unlaxer/parser/PropagatableDestination.java#L9) | type | 対応済み（記載した共通契約） | [propagation-markers](#propagation-markers) |
| [`parser.PropagatableSource`](../unlaxer-common/src/main/java/org/unlaxer/parser/PropagatableSource.java#L3) | type | 対応済み（記載した共通契約） | [propagation-markers](#propagation-markers) |
| [`parser.PseudoRootParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/PseudoRootParser.java#L10) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.RootParserIndicator`](../unlaxer-common/src/main/java/org/unlaxer/parser/RootParserIndicator.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.StaticParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/StaticParser.java#L3) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.Suggest`](../unlaxer-common/src/main/java/org/unlaxer/parser/Suggest.java#L6) | type | 対応済み（記載した共通契約） | [suggest](#suggest) |
| [`parser.SuggestableParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/SuggestableParser.java#L17) | type | 対応済み（記載した共通契約） | [suggest](#suggest) |
| [`parser.Suggests`](../unlaxer-common/src/main/java/org/unlaxer/parser/Suggests.java#L8) | type | 対応済み（記載した共通契約） | [suggest](#suggest) |
| [`parser.SuggestsCollectorParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/SuggestsCollectorParser.java#L16) | type | 対応済み（記載した共通契約） | [suggest](#suggest) |
| [`parser.TerminalSymbol`](../unlaxer-common/src/main/java/org/unlaxer/parser/TerminalSymbol.java#L8) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.ascii.BackSlashParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/BackSlashParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.DivisionParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/DivisionParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.DoubleQuoteParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/DoubleQuoteParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.EqualParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/EqualParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.GreaterThanParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/GreaterThanParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.LeftParenthesisParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/LeftParenthesisParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.LessThanParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/LessThanParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.MinusParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/MinusParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.PlusParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/PlusParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.PointParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/PointParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.RightParenthesisParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/RightParenthesisParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.ascii.SlashParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/ascii/SlashParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.clang.BlockComment`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/BlockComment.java#L10) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.clang.CPPComment`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/CPPComment.java#L15) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.clang.CStyleDelimitedLazyChain`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/CStyleDelimitedLazyChain.java#L16) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.clang.CStyleDelimitor`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/CStyleDelimitor.java#L9) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.clang.CStyleDelimitorElements`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/CStyleDelimitorElements.java#L7) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.clang.IdentifierParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/clang/IdentifierParser.java#L11) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.combinator.ASTNode`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ASTNode.java#L8) | type | 対応済み（記載した共通契約） | [not-ast-node](#not-ast-node) |
| [`parser.combinator.AbstractPropagatableSource`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/AbstractPropagatableSource.java#L12) | type | 対応済み（記載した共通契約） | [propagation-markers](#propagation-markers) |
| [`parser.combinator.CaptureBoundaryParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L7) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#input(Kind,Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L44) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#list(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L80) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#list(Parser,int,int)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L77) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#optional(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L73) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#originOf(org.unlaxer.Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L17) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#value(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L66) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser#wrap(Kind,Parser)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L61) | static | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser.Kind`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L9) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureBoundaryParser.Origin`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureBoundaryParser.java#L14) | type | 対応済み（記載した共通契約） | [capture-boundaries](#capture-boundaries) |
| [`parser.combinator.CaptureScope`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CaptureScope.java#L15) | type | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`parser.combinator.CatchLabels`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/CatchLabels.java#L28) | type | 対応済み（記載した共通契約） | [cut-labels](#cut-labels) |
| [`parser.combinator.Chain`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Chain.java#L15) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChainInterface`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChainInterface.java#L11) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChildOccursWithTerminator`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChildOccursWithTerminator.java#L12) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.Choice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Choice.java#L12) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoiceCommitAction`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceCommitAction.java#L7) | type | 対応済み（記載した共通契約） | [selected-choice](#selected-choice) |
| [`parser.combinator.ChoiceInterface`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L14) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoiceInterface#choiced(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoiceInterface.java#L71) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L9) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#any()`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L15) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#anyOf(ChoicePredictor[])`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L25) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#identifier()`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L21) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#literal(String)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L17) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#number()`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L19) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor#quoted(char)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L23) | static | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.Any`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L30) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.AnyOf`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L104) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.Identifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L82) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.Literal`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L50) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.Number`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L69) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ChoicePredictor.Quoted`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ChoicePredictor.java#L95) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.Commit`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Commit.java#L22) | type | 対応済み（記載した共通契約） | [cut-labels](#cut-labels) |
| [`parser.combinator.ConstructedCombinatorParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ConstructedCombinatorParser.java#L13) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.combinator.ConstructedOccurs`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ConstructedOccurs.java#L11) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.ConstructedSingleChildParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ConstructedSingleChildParser.java#L10) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.combinator.ContainerParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ContainerParser.java#L16) | type | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.combinator.ContainerParser#getRangedContents(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ContainerParser.java#L45) | static | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.combinator.ContainerParser#getRangedContents(Token,Class<? extends ContainerParser<T>>)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ContainerParser.java#L52) | static | 対応済み（記載した共通契約） | [error-container](#error-container) |
| [`parser.combinator.DoConsumePropagationStopper`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/DoConsumePropagationStopper.java#L18) | type | 対応済み（記載した共通契約） | [classic-propagation](#classic-propagation) |
| [`parser.combinator.Flatten`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Flatten.java#L13) | type | 対応済み（記載した共通契約） | [graph-utilities](#graph-utilities) |
| [`parser.combinator.InvertMatchPropagationStopper`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/InvertMatchPropagationStopper.java#L9) | type | 対応済み（記載した共通契約） | [classic-propagation](#classic-propagation) |
| [`parser.combinator.Label`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Label.java#L22) | type | 対応済み（記載した共通契約） | [cut-labels](#cut-labels) |
| [`parser.combinator.LazyChain`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyChain.java#L14) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyChoice.java#L14) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyCombinatorParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyCombinatorParser.java#L11) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.combinator.LazyLongestChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyLongestChoice.java#L15) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyOccurs`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyOccurs.java#L15) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LazyOneOrMore`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyOneOrMore.java#L6) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LazyOptional`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyOptional.java#L5) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LazyPredictiveChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyPredictiveChoice.java#L16) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyRepeat`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyRepeat.java#L5) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LazyUniqueLongestChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyUniqueLongestChoice.java#L15) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyZero`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyZero.java#L5) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LazyZeroOrMore`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyZeroOrMore.java#L5) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LazyZeroOrOne`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LazyZeroOrOne.java#L5) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.LongestChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LongestChoice.java#L13) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.LongestChoiceInterface`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/LongestChoiceInterface.java#L21) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.MappedSingleCharacterParserHolder`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/MappedSingleCharacterParserHolder.java#L10) | type | 対応済み（記載した共通契約） | [graph-utilities](#graph-utilities) |
| [`parser.combinator.MatchOnly`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/MatchOnly.java#L10) | type | 対応済み（記載した共通契約） | [classic-propagation](#classic-propagation) |
| [`parser.combinator.NamePredicateParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamePredicateParser.java#L9) | type | 対応済み（記載した共通契約） | [name-snapshots](#name-snapshots) |
| [`parser.combinator.NameResolutionScope`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NameResolutionScope.java#L9) | type | 対応済み（記載した共通契約） | [name-snapshots](#name-snapshots) |
| [`parser.combinator.NamedCapture`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NamedCapture.java#L15) | type | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`parser.combinator.NonOrdered`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NonOrdered.java#L22) | type | 対応済み（記載した共通契約） | [nonordered](#nonordered) |
| [`parser.combinator.NonOrdered.NonOrderedCommitAction`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NonOrdered.java#L135) | type | 対応済み（記載した共通契約） | [selected-order](#selected-order) |
| [`parser.combinator.NoneChildParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NoneChildParser.java#L9) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.combinator.Not`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Not.java#L9) | type | 対応済み（記載した共通契約） | [legacy-not](#legacy-not) |
| [`parser.combinator.NotASTNode`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NotASTNode.java#L8) | type | 対応済み（記載した共通契約） | [not-ast-node](#not-ast-node) |
| [`parser.combinator.NotPropagatableSource`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/NotPropagatableSource.java#L10) | type | 対応済み（記載した共通契約） | [classic-propagation](#classic-propagation) |
| [`parser.combinator.Occurs`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Occurs.java#L16) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.OneOrMore`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/OneOrMore.java#L7) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.Optional`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Optional.java#L7) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.Ordered`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Ordered.java#L11) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ParserHolder`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserHolder.java#L10) | type | 対応済み（記載した共通契約） | [graph-utilities](#graph-utilities) |
| [`parser.combinator.ParserWrapper`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ParserWrapper.java#L10) | type | 対応済み（記載した共通契約） | [graph-utilities](#graph-utilities) |
| [`parser.combinator.PegLookahead`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PegLookahead.java#L17) | type | 対応済み（記載した共通契約） | [peg-assertion](#peg-assertion) |
| [`parser.combinator.PredicateAnyMatchForParsedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PredicateAnyMatchForParsedParser.java#L13) | type | 対応済み（記載した共通契約） | [parsed-predicate](#parsed-predicate) |
| [`parser.combinator.PredictiveChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PredictiveChoice.java#L15) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.PredictiveChoiceInterface`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PredictiveChoiceInterface.java#L12) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.PropagationStopper`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/PropagationStopper.java#L3) | type | 対応済み（記載した共通契約） | [propagation-markers](#propagation-markers) |
| [`parser.combinator.RecoveryDiagnostic`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L11) | type | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.RecoveryDiagnostic#from(ParseContext)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L13) | static | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.RecoveryDiagnostic#from(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L20) | static | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.RecoveryDiagnostic.Marker`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/RecoveryDiagnostic.java#L36) | type | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.Repeat`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Repeat.java#L7) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.Reverse`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Reverse.java#L10) | type | 対応済み（記載した共通契約） | [graph-utilities](#graph-utilities) |
| [`parser.combinator.SemanticPredicateParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateParser.java#L19) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`parser.combinator.SemanticPredicateScope`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SemanticPredicateScope.java#L16) | type | 対応済み（記載した共通契約） | [semantic-predicates](#semantic-predicates) |
| [`parser.combinator.SingleChildCollectingParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SingleChildCollectingParser.java#L7) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`parser.combinator.SyncPointRecoveryParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SyncPointRecoveryParser.java#L34) | type | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.SyncPointRecoveryParser#withMessage(Parser,String,String[])`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SyncPointRecoveryParser.java#L95) | static | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.SyncPointRecoveryParser.Mode`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/SyncPointRecoveryParser.java#L36) | type | 対応済み（記載した共通契約） | [recovery](#recovery) |
| [`parser.combinator.TagWrapper`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/TagWrapper.java#L10) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`parser.combinator.TagWrapper.TagWrapperAction`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/TagWrapper.java#L26) | type | 対応済み（記載した共通契約） | [tag-wrapper](#tag-wrapper) |
| [`parser.combinator.UniqueLongestChoice`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/UniqueLongestChoice.java#L13) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.WhiteSpaceDelimitedChain`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/WhiteSpaceDelimitedChain.java#L17) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.combinator.WhiteSpaceDelimitedLazyChain`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/WhiteSpaceDelimitedLazyChain.java#L16) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.combinator.Zero`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/Zero.java#L7) | type | 対応済み（記載した共通契約） | [core-combinators](#core-combinators) |
| [`parser.combinator.ZeroOrMore`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ZeroOrMore.java#L7) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.combinator.ZeroOrOne`](../unlaxer-common/src/main/java/org/unlaxer/parser/combinator/ZeroOrOne.java#L7) | type | 対応済み（記載した共通契約） | [terminated-repeat](#terminated-repeat) |
| [`parser.elementary.AbstractTokenParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/AbstractTokenParser.java#L15) | type | 対応済み（記載した共通契約） | [construction](#construction) |
| [`parser.elementary.DoubleQuotedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/DoubleQuotedParser.java#L6) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.EParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.EmptyLineParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyLineParser.java#L12) | type | 対応済み（記載した共通契約） | [line-composition](#line-composition) |
| [`parser.elementary.EmptyParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EmptyParser.java#L12) | type | 対応済み（記載した共通契約） | [empty-eof](#empty-eof) |
| [`parser.elementary.EndOfLineParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfLineParser.java#L3) | type | 対応済み（記載した共通契約） | [line-terminator](#line-terminator) |
| [`parser.elementary.EndOfSourceParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EndOfSourceParser.java#L11) | type | 対応済み（記載した共通契約） | [empty-eof](#empty-eof) |
| [`parser.elementary.EscapeInQuotedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/EscapeInQuotedParser.java#L9) | type | 対応済み（記載した共通契約） | [escape-in-quoted](#escape-in-quoted) |
| [`parser.elementary.ExponentParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ExponentParser.java#L12) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.GraphemeParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/GraphemeParser.java#L12) | type | 対応済み（記載した共通契約） | [grapheme](#grapheme) |
| [`parser.elementary.IgnoreCaseWordParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/IgnoreCaseWordParser.java#L3) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.elementary.LineTerminatorParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/LineTerminatorParser.java#L12) | type | 対応済み（記載した共通契約） | [line-terminator](#line-terminator) |
| [`parser.elementary.MappedSingleCharacterParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/MappedSingleCharacterParser.java#L10) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.MultipleParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/MultipleParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.NamedParenthesesParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/NamedParenthesesParser.java#L12) | type | 対応済み（記載した共通契約） | [parentheses](#parentheses) |
| [`parser.elementary.NamedParenthesesParser#getInnerParserParsed(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/NamedParenthesesParser.java#L29) | static | 対応済み（記載した共通契約） | [parentheses](#parentheses) |
| [`parser.elementary.NumberParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/NumberParser.java#L15) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.ParenthesesParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ParenthesesParser.java#L12) | type | 対応済み（記載した共通契約） | [parentheses](#parentheses) |
| [`parser.elementary.ParenthesesParser#getParenthesesed(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ParenthesesParser.java#L38) | static | 対応済み（記載した共通契約） | [parentheses](#parentheses) |
| [`parser.elementary.QuotedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L19) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.QuotedParser#contents(Token)`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L101) | static | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.QuotedParser.Parts`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L21) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.QuotedParser.QuotedContentsParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/QuotedParser.java#L75) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.ReplayParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/ReplayParser.java#L18) | type | 対応済み（記載した共通契約） | [owned-capture](#owned-capture) |
| [`parser.elementary.SignParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SignParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.SingleCharacterParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleCharacterParser.java#L14) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.SingleQuoteParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleQuoteParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.SingleQuotedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleQuotedParser.java#L3) | type | 対応済み（記載した共通契約） | [lexical-composites](#lexical-composites) |
| [`parser.elementary.SingleStringParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SingleStringParser.java#L15) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.SpaceDelimitor`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/SpaceDelimitor.java#L12) | type | 対応済み（記載した共通契約） | [trivia-recipes](#trivia-recipes) |
| [`parser.elementary.StartOfLineParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfLineParser.java#L15) | type | 対応済み（記載した共通契約） | [start-of-line](#start-of-line) |
| [`parser.elementary.StartOfSourceParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/StartOfSourceParser.java#L13) | type | 対応済み（記載した共通契約） | [start-of-source](#start-of-source) |
| [`parser.elementary.UnicodeIgnoreCaseWordParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/UnicodeIgnoreCaseWordParser.java#L15) | type | 対応済み（記載した共通契約） | [unicode-ci](#unicode-ci) |
| [`parser.elementary.WildCardCharacterParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardCharacterParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.WildCardInterleaveParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardInterleaveParser.java#L20) | type | 対応済み（記載した共通契約） | [wildcard-interleave](#wildcard-interleave) |
| [`parser.elementary.WildCardLineParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardLineParser.java#L7) | type | 対応済み（記載した共通契約） | [line-composition](#line-composition) |
| [`parser.elementary.WildCardStringParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.elementary.WildCardStringTerminatorParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WildCardStringTerminatorParser.java#L17) | type | 対応済み（記載した共通契約） | [until-variants](#until-variants) |
| [`parser.elementary.WordParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L21) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.elementary.WordParser.BeginSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L130) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.elementary.WordParser.EndSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L131) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.elementary.WordParser.RangeSpecifier`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L132) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.elementary.WordParser.WordEffector`](../unlaxer-common/src/main/java/org/unlaxer/parser/elementary/WordParser.java#L133) | type | 対応済み（記載した共通契約） | [word-transforms](#word-transforms) |
| [`parser.incremental.IncrementalParseCache`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParseCache.java#L21) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.IncrementalParseCache.CacheStats`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParseCache.java#L170) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.IncrementalParseCache.CachedChunk`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParseCache.java#L40) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.SnapshotParseCache`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/SnapshotParseCache.java#L14) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.SnapshotParseCache.Revisions`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/SnapshotParseCache.java#L15) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.SnapshotParseCache.Stats`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/SnapshotParseCache.java#L18) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.posix.AlphabetNumericParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/AlphabetNumericParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.AlphabetNumericUnderScoreParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/AlphabetNumericUnderScoreParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.AlphabetParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/AlphabetParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.AlphabetUnderScoreParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/AlphabetUnderScoreParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.AsciiParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/AsciiParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.BlankParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/BlankParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.ColonParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/ColonParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.CommaParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/CommaParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.ControlParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/ControlParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.DigitParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/DigitParser.java#L10) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.DotParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/DotParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.GraphParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/GraphParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.HashParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/HashParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.LowerParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/LowerParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.PrintParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/PrintParser.java#L6) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.PunctuationParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/PunctuationParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.SemiColonParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/SemiColonParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.SpaceParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/SpaceParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.UpperParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/UpperParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.WordParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/WordParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.posix.XDigitParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/posix/XDigitParser.java#L5) | type | 対応済み（記載した共通契約） | [character-recipes](#character-recipes) |
| [`parser.referencer.MatchedChoiceParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedChoiceParser.java#L13) | type | 対応済み（記載した共通契約） | [selected-choice](#selected-choice) |
| [`parser.referencer.MatchedNonOrderedParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedNonOrderedParser.java#L16) | type | 対応済み（記載した共通契約） | [selected-order](#selected-order) |
| [`parser.referencer.MatchedTokenParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedTokenParser.java#L25) | type | 対応済み（記載した共通契約） | [historical-replay](#historical-replay) |
| [`parser.referencer.MatchedTokenParser.ScopeVariable`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/MatchedTokenParser.java#L95) | type | 対応済み（記載した共通契約） | [historical-replay](#historical-replay) |
| [`parser.referencer.OldMatchedTokenParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/OldMatchedTokenParser.java#L19) | type | 対応済み（記載した共通契約） | [historical-replay](#historical-replay) |
| [`parser.referencer.OldMatchedTokenParser.ScopeVariable`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/OldMatchedTokenParser.java#L77) | type | 対応済み（記載した共通契約） | [historical-replay](#historical-replay) |
| [`parser.referencer.ReferenceByNameParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceByNameParser.java#L12) | type | 対応済み（記載した共通契約） | [reference-by-name](#reference-by-name) |
| [`parser.referencer.ReferenceParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceParser.java#L15) | type | 対応済み（記載した共通契約） | [reference-predicate](#reference-predicate) |
| [`parser.referencer.ReferenceParser#of(Name)`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/ReferenceParser.java#L68) | static | 対応済み（記載した共通契約） | [reference-predicate](#reference-predicate) |
| [`parser.referencer.Referencer`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/Referencer.java#L9) | type | 対応済み（記載した共通契約） | [reference-predicate](#reference-predicate) |
| [`parser.referencer.Referencer.AbstractReference`](../unlaxer-common/src/main/java/org/unlaxer/parser/referencer/Referencer.java#L14) | type | 対応済み（記載した共通契約） | [reference-predicate](#reference-predicate) |
| [`reducer.AbstractTokenReducer`](../unlaxer-common/src/main/java/org/unlaxer/reducer/AbstractTokenReducer.java#L12) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`reducer.CommittedReducer`](../unlaxer-common/src/main/java/org/unlaxer/reducer/CommittedReducer.java#L6) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`reducer.MetaFunctionTokenReducer`](../unlaxer-common/src/main/java/org/unlaxer/reducer/MetaFunctionTokenReducer.java#L8) | type | 対応済み（記載した共通契約） | [meta-function](#meta-function) |
| [`reducer.TagBasedReducer`](../unlaxer-common/src/main/java/org/unlaxer/reducer/TagBasedReducer.java#L7) | type | 対応済み（記載した共通契約） | [not-ast-node](#not-ast-node) |
| [`reducer.TagBasedReducer.NodeKind`](../unlaxer-common/src/main/java/org/unlaxer/reducer/TagBasedReducer.java#L10) | type | 対応済み（記載した共通契約） | [not-ast-node](#not-ast-node) |
| [`Token#rebase(TokenList,Source,StringSource,int)`](../unlaxer-common/src/main/java/org/unlaxer/Token.java#L410) | static | 言語固有（移植境界あり） | [token-memo](#token-memo) |
| [`context.IncrementalParseContext`](../unlaxer-common/src/main/java/org/unlaxer/context/IncrementalParseContext.java#L38) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.IncrementalParseContext.Reuse`](../unlaxer-common/src/main/java/org/unlaxer/context/IncrementalParseContext.java#L242) | type | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.IncrementalParseContext.Reuse#isBounded(Parser)`](../unlaxer-common/src/main/java/org/unlaxer/context/IncrementalParseContext.java#L282) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`context.IncrementalParseContext.Reuse#of(Parser,Set<? extends Class<? extends Parser>>)`](../unlaxer-common/src/main/java/org/unlaxer/context/IncrementalParseContext.java#L264) | static | 言語固有（移植境界あり） | [memo-table-hooks](#memo-table-hooks) |
| [`parser.incremental.IncrementalParser`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParser.java#L32) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.IncrementalParser.Mode`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParser.java#L34) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |
| [`parser.incremental.IncrementalParser.Outcome`](../unlaxer-common/src/main/java/org/unlaxer/parser/incremental/IncrementalParser.java#L58) | type | 対応済み（記載した共通契約） | [incremental](#incremental) |

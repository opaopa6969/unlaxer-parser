# UBNF authoring LSP の Java / Rust 対応

## syntax failure の固定棚卸し（#894）

Java 参照は `d8af6d9be6ad45cdad5eddf0a040cd5ce80d0602`。
生成 server の root は generated/UBNFParsers の shim から bootstrap/UBNFParsers へ委譲する。
LSPServerEmitter.emitParseDocument の doParse / publishDiagnostics / parseErrorMessage、
ParseContext.getParseFailureDiagnostics / getUnconsumedInputRuleStack と UbnfEditorIndex を棚卸しした。
UBNFMapper.parseWithSource は全入力と mapper 値検査も要求するため、
その最初の例外を LSP の syntax failure と同一視しない。

| 欄 | 固定 Java の情報源・変換 | native frontend の現状 / 今回の扱い |
|---|---|---|
| code / severity / source | ULX-PARSE-001 / Error / unlaxer | 既存値は同じ。これだけで完全一致とはしない |
| schemaVersion / kind / data.code | publishDiagnostics が 1 / syntax / ULX-PARSE-001 を組立てる | #1048の失敗時graph replayで根・ヘッダー・本文のdataを組立てる |
| offset / range / line / character | failed frame の最遠 CP、部分成功なら consumed との最大。UTF-16 へ変換し、range は1 CP、CRLFを分断しない | 通常frontendの最初のerror spanは維持。LSP失敗時の別経路で本文も最遠試行を再現する（#1048） |
| consumedLength / totalLength | root の成功 token 全文の UTF-16 長。root 失敗は0、複数 grammar の部分成功は成功 prefix。total は String.length | LSP失敗時のgraph replayから成功prefixのUTF-16消費長を得る。本文dataも対応（#1048）。mapper値失敗・資源上限でもbase parseの消費長を返す（#1050） |
| expectedTokens / expectedHints / expectedParsers | 最遠で失敗した各 frame の子を深さ2まで展開し TerminalSymbol の hint を収集。innermost terminal も追加。各配列を distinct/sorted/limit(20) | 通常frontendは単一期待のみ。LSP専用graph replayで本文まで試行を再現する（#1048）。文字列から推測しない |
| deepestMatchedRule | trial recording がなければ最遠失敗 stack の最深 parser class 名 | UBNFFile/GrammarDecl/Identifierに加えAnnotation/RuleBody等のgraphも再現し、最遠frameのclass名を返す（#1048） |
| ruleStack / ruleStackOmitted / relatedInformation | GrammarRule の失敗で最遠に達した stack（frame数最大、同数は先着）。成功 prefix の残入力 stack は別 API。offset一致時だけ公開し frame 開始を CP→UTF16 変換 | bootstrap UBNF parser は GrammarRule 非実装のため参照の通常syntaxでは欄自体が不在。存在しない stack を空配列として捏造しない。native 一般 runtime の stack はこの frontend とは別 |
| fallback hover | Ext は base DocumentState の consumedLength を表示。editor snapshot の成功/失敗とは別 | 最初の frontend error offset を表示していた。失敗時の prefix 再認識へ分離 |
| module/package | 個別 import の失敗は宣言 range で順に集約。URI変換/最終link失敗は文書先頭で説明prefix付き。既存 resolver が lock/hash/依存/境界を検証 | 個別解決は既存 Resolver を継続使用。最終link/URIのLSP envelopeを合わせる。import先のsyntax本文は#1049でUBNFMapperの文面へ揃えた |

rule の写像は `UBNFFileParser → UBNFFile`、`GrammarDeclParser → GrammarDecl`、
`AnnotationParser → Annotation`、`RuleBodyParser → RuleBody` として ubnf.ubnf に合わせる。
根のkeyword失敗の最深 terminal は `WordParser` で、これは Java が data に返す class 名を保つ。
ただし grammar を1つも消費せず、入力全体が trivia で末尾が改行のない `//` コメントの場合は、
CPPComment の LineTerminator が試す EndOfSourceParser 内部の否定検査で wildcard の失敗も記録するため、最深は `WildCardCharacterParser`、期待集合は改行3種を含む7個になる。
syntax 診断の range と data.line/character は DocumentSnapshot の規則（CR・LF・CRLF をそれぞれ1改行）で数え、
LF だけを数える module 回復 range とは別に扱う。

#1048はJava combinatorの投機的失敗をLSP専用graphで再現する。
mapper値失敗・資源上限のhoverは#1050、import先本文は#1049で接続した。この棚卸しだけで親を完了扱いにしない。
通常frontendへの計測追加は#197の凍結と正常系コスト維持に反するため採用しない。

追跡: #864、親 #111。Java 参照 revision は `465b434eb7b1321bc5450600401869fde7a18e13`（#888 / #896 merge 後）。第一段の基準は `b96a9c07`。
生成した言語の LSP と、ここで扱う `.ubnf` 文法作者向け LSP は別のサーバーである。
Java の既存経路は維持し、Rust は対応した capability だけを広告する。

## コードとテストから固定したインターフェース

参照実装: `unlaxer-dsl/ubnf-vscode/src/main/java/org/unlaxer/dsl/lsp/ubnf/UBNFLanguageServerExt.java`、
`UbnfEditorIndex.java`、継承元を出力する `LSPServerEmitter.java` / `LSPQueryEmitter.java`。
参照テスト: 同 module の `UBNFLanguageServerExtTest`、`UbnfImportEditorTest`、
`UBNFLanguageServerTest` および `scripts/vsix-suite.cjs`。

| Java capability / wire method | Java の実際の振る舞い | Rust 現在の対応・共通検証 |
|---|---|---|
| `initialize`, `initialized`, `shutdown`, `exit` | Full sync、UTF-16、初期化前/終了後 request を拒否 | 実 stdio 共通 fixture |
| `textDocument/didOpen`, `didChange`, `didClose`, `didSave` | open buffer を索引化し import 元を更新。Full change、close 後は disk に戻る | 実 stdio 共通 fixture |
| `$/setTrace`, `$/cancelRequest`, workspace configuration / watched files | 標準通知（基準 server の no-op を含む） | no-op、同期処理 |
| `textDocument/publishDiagnostics` | parse `ULX-PARSE-001`、GrammarValidator、GenerationWarnings、module error | syntax / generation warnings / module error、validator は[対応表](#validate-の呼出順と-rust-利用経路)のとおり全検査（#893） |
| `hoverProvider`: `textDocument/hover` | catalog/annotation、宣言・由来・文書内参照数、parse status | catalog/annotation、ローカル/直接 import token の hover、共通 fixture |
| `completionProvider`: `textDocument/completion` | resolve=false、trigger `@`, `=`, `.`。annotation/FQN/snippet、lexical/whitespace/scope別候補と textEdit | 同じ data と scope/直接 import 候補、共通 fixture |
| `definitionProvider`: `textDocument/definition` | AST の binding、外部 token / package URI | #886 第一単位、共通実 stdio / packaged VSIX |
| `referencesProvider`: `textDocument/references` | 文書内参照と includeDeclaration、外部宣言 | #886 第一単位、共通実 stdio / packaged VSIX |
| `renameProvider`: `textDocument/rename` | 完全文法の非公開ローカル binding のみ。重複/予約語等を拒否 | #886 第一単位、共通実 stdio / packaged VSIX |
| `documentSymbolProvider`: `textDocument/documentSymbol` | grammar に token/rule を入れ子表示、不完全入力の回復 | #886 第一単位、共通実 stdio / packaged VSIX |
| `foldingRangeProvider`: `textDocument/foldingRange` | grammar block と複数行 rule | #886 第一単位、共通実 stdio / packaged VSIX |
| `linkedEditingRangeProvider`: `textDocument/linkedEditingRange` | rename と同じ安全な binding の ranges | #886 第一単位、共通実 stdio / packaged VSIX |
| `codeActionProvider`: `textDocument/codeAction` | `W-TOKEN-UNRESOLVED` の FQN quick fix | #901 共通実 stdio / packaged VSIX |
| `signatureHelpProvider`: `textDocument/signatureHelp` | trigger `(`, `,`、annotation signature | #901 共通実 stdio / packaged VSIX |
| `semanticTokensProvider`: `textDocument/semanticTokens/full` | full=true、10 token types、modifier declaration。不完全入力でも動く | #901 共通実 stdio / packaged VSIX。full のみ広告 |
| `ubnf/packageSource` | 検証済み index にある package source だけを返す | #886 第一単位、元位置/hash/cache寿命/任意URI拒否と packaged VSIX |
| `unlaxer/configure`（継承） | profile / client capability を再設定し cache 無効化 | #895：同じ options と experimental metadata、成功/失敗・全置換・文書保持を共通62件で検証 |

将来機能の formatting、workspace 全体索引、completion resolve、semantic delta は今回の parity 条件に混ぜない。
未知 request は `-32601 Unsupported request method: <method>`、lsp4j 宣言済み未実装 request は `-32603 Internal error.`（#994）。全診断/profile は [#885](https://github.com/opaopa6969/unlaxer-parser/issues/885)、
navigation/編集支援/packageSource/native 配布の親は [#886](https://github.com/opaopa6969/unlaxer-parser/issues/886)。
AST navigation と編集支援に続いて、入力域・文書 URI・起動失敗を [#902](#入力の境界902) で検証した。Linux x64 以外は [#1116](https://github.com/opaopa6969/unlaxer-parser/issues/1116)。

## FQN 修正候補・署名ヘルプ・セマンティックトークン（#901）

Java の編集支援は `465b434eb7b1321bc5450600401869fde7a18e13` を参照した。現行 Java の注釈データは既存の共通契約で確認する。

- FQN quick fix はクライアントから渡された `W-TOKEN-UNRESOLVED` 診断を順に処理する。メッセージ内の単引用符付き FQN それぞれに、元の診断と range を含む edit を返す。閉じた文書でも同じ入力から同じ edit を返す。
- signature help はカーソルまでの行から開いている注釈呼び出しを探し、署名、Markdown の説明、パラメーターを返す。Java と同様に行の prefix 全体のコンマ数を activeParameter にする。
- semantic tokens は現行の文書を行単位で字句走査する。文法が不完全でも UTF-16 の差分位置と長さを返し、10 種のトークン型を full provider で広告する。

[共通実 stdio 10ケース](../scripts/ubnf_authoring_editing.py) は手書き入力と独立期待値で、順序とキーの有無、LF/CRLF、非BMP、不完全入力、複数文書、診断 DTO の返却内容を比較する。同じ VSIX の Java と JVM 不在を指定した Rust で、修正候補の置換範囲、署名、セマンティックトークンを確認する。

## 実行と境界

`cd rust && RUSTUP_TOOLCHAIN=1.85.0 cargo build -p unlaxer-ubnf-lsp --release` で
`target/release/ubnf-language-server` を作る。stdin/stdout は既存 `unlaxer-lsp` の framed JSON-RPC を使い、JVM を起動しない。
VSIX は `ubnfLsp.server.backend=rust` と `ubnfLsp.server.rustPath`（実行ファイルの絶対パス）で選択する。
既定は Java。変更後は Reload Window。native executable は VSIX に同梱しない（[方針](#native-artifact-の方針配布公開は行わない)）。
Playground の生成は従来どおり Java/Node/Rust toolchain を使う。

import は既存 `modules::resolve` / `packages::Resolver` を通す。package の lock/hash/依存/境界を検証し、
自動取得・resolve・書込み・コード実行はしない。local import の disk reader は Java/Rust とも
symlink の解決先が通常ファイルの場合だけ読み、1ファイル64 MiBまでに制限する（[#890](https://github.com/opaopa6969/unlaxer-parser/issues/890)、
[読取り契約](ubnf-packages.md#local-import-の読取り境界890)）。開いたローカル `.ubnf` buffer は disk より優先し、
package の検証済み source を editor buffer で上書きしない。URI は percent encoding を復号して local file を読む。
位置は frontend の UTF-8 byte / CP span を編集時に UTF-16 へ変換し、parser 本体は変更しない。

共通入力・独立期待値は `spec-corpus/ubnf-authoring-lsp/`、実 Java/Rust stdio 比較は
`UbnfAuthoringProtocolConformanceTest`。限定一致と未対応の診断を区別して検証する。

## 第一段の検証範囲

共通 22 文書と 5 import/package シナリオ（計27件）を両実 stdio server へ送る。
completion は順序・snippet・documentation・textEdit を含む全 JSON、対象 hover と
生成警告は全 JSON を比較する。CRLF、非BMP直後の UTF-16 textEdit、同名宣言衝突、
複数 grammar、コメント中の偽宣言、不完全 annotation/FQN/qualified import を含む。
独立期待値のラベル・除外ラベル・説明・診断コードを確認してから Java/Rust を比較する。

位置は LSP 仕様と Java `UbnfEditorIndex.offset` に合わせ、行末を超える character は行末（`\n` の直前）、
文書末を超える line は文書末に丸める。completion の置換範囲と hover の単語は Java の
`Character.isLetterOrDigit`（UTF-16 単位なので補助文字は単語に含めない）に合わせ、修飾子は Java の
`([A-Za-z_]\w*\.)\w*$` と同じく最後の `alias.` だけを使う（先頭が `.` なら修飾なし）。共通 fixture の
`past-line-end`・`non-ascii-prefix`・`leading-dot`・`nested-qualifier`・`supplementary-letter-hover` で固定した。
サロゲートペアの内側の位置と、BMP の文字分類は[入力の境界](#入力の境界902)で揃えた。
同じ version 以下の `didChange` も Java と同じく適用する（#885 の診断76文法で検証）。

構文エラーと module error も、診断の全 JSON を両 server で比べる（#1024）。第一段では、構文エラーは両方が拒否することだけを、
module error は一部のキーだけを見ていた。構文エラーの各欄の独立した期待値は `syntax-status.json` にある（後述）。
重複ルール宣言の fixture は補完候補の抑制と、両validatorが診断しないことを全JSONで比較する。

ローカル module の未保存変更、change/close/save 後の再通知、percent encoded URI、
package の固定 hash/由来、hash 不一致・lock 欠落・package 境界逸脱の拒否を検証する。
virtual package path に開いた偽 buffer が検証済み source を置換できないこと、
server が manifest/lock/cache を書き換えないことも両版で検証する。
file URI の読み方は[文書 URI](#文書-uri902) にまとめた。

CI は `ubnf-authoring` 必須契約の12メソッドと、基準135件・navigation39件・local import 17件・package metadata 27件・artifact 39件・artifact UTF-8 29件・JSON-RPC 558件の実行件数を別々に検査する。
packaged VSIX は従来 Java smoke を保持し、別の隔離 profile で Java executable を不存在に設定して
Rust の completion/hover/診断と変更後の修復、および両 backend の definition/references・rename・documentSymbol・foldingRange・linkedEditingRange・readonly package source を確認する。最後に拡張の `deactivate` で
native server の子プロセスが終了し、残らないことを確認する（tinycalc-vscode #874/#880 と同じ後始末の水準）。
native executable 自体は外部パスを指定し、VSIX 内に同梱したとは扱わない。

## 検証コマンドと mutation

- `cd rust && RUSTUP_TOOLCHAIN=1.85.0 cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
- 隔離 Maven repository と JDK21 で `-pl unlaxer-dsl/ubnf-vscode -am test -Dtest=UbnfAuthoringProtocolConformanceTest,UBNFLanguageServerExtTest,UbnfImportEditorTest,UBNFLanguageServerTest,GrammarValidatorTest,RustUbnfFrontendConformanceTest,PackageResolverConformanceTest,GenerationWarningsConformanceTest -DrustConformance=true -Dsurefire.failIfNoSpecifiedTests=false`。
- `python3 scripts/verify-optin-tests.py ubnf-authoring`、`python3 -m pytest -q scripts/tests`、両 parity checker、`actionlint .github/workflows/maven.yml`。
- VSIX 作成後 `node scripts/vsix-smoke.mjs target/ubnf-lsp-authoring.vsix` を Java と `UBNF_TEST_BACKEND=rust UBNF_TEST_RUST_PATH=<絶対パス>` の2経路で実行。headless 環境は `xvfb-run -a`、Chrome/Electron は `--password-store=basic`。

UTF-16 を CP 数に変える、local buffer overlay を外す、generation warning を空にする3変異で、
それぞれ共通 stdio fixture が失敗することを確認した。PR #888 のレビューで、位置の丸めを外す、置換範囲を ASCII に戻す、
修飾子を最初の区切りに戻す、hover の単語に補助文字を含める、importer の再通知を外す、VSIX suite の `deactivate` を外す
6変異でも、それぞれ共通 fixture・Rust テスト・packaged VSIX が失敗することを確認した。protocol テストの `@Test` を外すと、
残ったテスト自体が成功しても必須メソッド検査が失敗する。全変異を復元して再検証する。

## #885: validator 診断の接続（全条件の完了ではない）

Java 基準は PR #888 merge 後の `d8af6d9be6ad45cdad5eddf0a040cd5ce80d0602`。
`GrammarValidator.validate` の全 1624 行と `detectLeftRecursionIssues`、呼出先を調べた上で、
構文成功後の診断収集を `unlaxer_generator::validation::collect` に接続した。
既存 lowering は root/schema を前提とする fail-fast API なので、LSP の全診断収集には直接使わない。
lexical / adapter / token-contract / feature / token-stream / comment / lexical-context / embedding /
raising の解析は既存実装を再利用し、Java の authoring message/hint の組立てを分離する。
通常 parser、frontend の受理条件、Java validator、公開済み3.3.0は変更しない。

`spec-corpus/ubnf-authoring-lsp/diagnostics.json` は77文法の手書き全 JSON oracle。
従来27件と合わせ103件を両実 stdio で実行する。両 server を比較するだけでなく、各結果を独立期待値へ照合する。
`code` / `severity` / `source` / `message` / `range` とキーの有無・診断配列の順序を検査し、診断や位置のフィルタ・正規化はしない。
Java validator 診断には `data` と `relatedInformation` が**存在しない**ため、Rust も省略し、全 JSON 検査でこれも固定する。
これは `ULX-PARSE-001` の data を省略してよいという意味ではない（#894）。

range は rule 所属がある場合、Java の文書全体の最初の同名宣言（grammar 名も含む）を指す。
宣言は Java `UbnfEditorIndex` と同じく各 grammar の名前・token・rule の AST node の範囲内だけで探し、
rule 本体に書かれた `token R` や `grammar R` を宣言と取り違えない。
一般診断は `0:0–0:1`。`W-TOKEN-UNRESOLVED` は token の宣言行にある parserClass detail を指す。
detail は Java `tokenDetail` の正規表現と `strip()` に従い、名前と `=` の間にコメントがあれば空文字列（宣言行の `n:0–n:0`）になる。
Rust の byte span を UTF-16 に変換し、CRLF と非BMPの後、複数 grammar の同名宣言も固定した。
生成警告→各 grammar の validate→advisory 左再帰という Java の順序を保持する。
同じ・小さい version の Full `didChange` も Java に従って適用し、全77文法で診断の置換・修復と
別文書の open/close、save、close 後の query、session の shutdown/exit を検査する。

### validate の呼出順と Rust 利用経路

以下は全呼出先の棚卸しであり、全行の完全一致宣言ではない。`接続` は実装済み、
#893 で未接続の行はなくなった。個別入力の完全一致は corpus と[意味解析の共通ケース](#意味解析の共通ケース893)の範囲に限る。
`W-` の severity は Warning (=2)、その他（`P-` を含む）は Error (=1)。source は `ubnf-validator`。
message は Java の `message + " — " + hint`。hint を捨てたり、CLI の短い message に置換したりしない。

| 順序・Java 検査 | code / Rust 利用経路 | 状態 |
|---|---|---|
| RegexRetirement | `E-REGEX-RETIRED` / `validation::collect` | 接続。Java の mapper は `REGEX(...)`・`RegexTokenParser` を値の失敗として先に拒否するので、editor では両方とも診断なしになる（#1050）。検証まで届くのは AST を直接作る呼出しだけ |
| LeftRecursionAnalysis.requireValid | `E-LEFT-RECURSION`, `E-LEFT-RECURSION-LIMIT` / `validation::recursion` | 接続。token 優先、nullable、256深さ/1M work を維持。編集診断は Java と同じく1択の本体も段に数える（#893）。生成の検査は Java の Rust backend と同じく、深さの超過を構造解析が報告するため従来の数え方のまま |
| NestedCaptures.problems | `E-NESTED-SHAPE` / `validation::nested` | 接続（#893）。rule ごとに最初の失敗を集め、失敗が1件もないときだけ共有 schema を比べる。shape・所有の判定は `nested_captures` を再利用 |
| validateScalarRanges / validateCaseInsensitiveTokens | `E-TOKEN-RANGE-SURROGATE`, `E-CI-EMPTY`, `E-CI-SCALAR` | 接続。不対 surrogate を含む文書は両 server とも受け取らず前の文書を保つので、`E-CI-SCALAR` は editor では出ない（#893） |
| LexicalCompiler.compile | `E-LEXICAL` / `lexical::compile_syntax` | 接続。Java message の `E-LEXICAL:` prefix を付ける。duplicate/undefined/cycle/version/SAME_AS を比較。宣言的 token だけを宣言順に調べる（#893） |
| TokenAdapterRegistry.build | `P-ADAPTER-{DEFINITION,DUPLICATE,UNKNOWN,VERSION}` / `adapters::AdapterRegistry::from_grammar` | 接続。宣言検査に加え Java と同じく各 `ADAPTER(...)` token 参照も検査し、span なしの Java と同じ code→subject（UTF-16順）で整列。空白だけの `context`・NBSP は #897 で Java の isBlank/trim に適合 |
| TokenContractRegistry.build | `P-TOKEN-CONTRACT-{VERSION,DEFINITION,DUPLICATE}` / `adapters::token_contract_diagnostics` | 接続。span なしの Java と同じ code 順に整列し、重複した `token` key は最初の値を subject にする（#897 で生成器・check と共有し、authoring 専用補正を削除）。空白だけの `context`・NBSP は #897 で Java の isBlank/trim に適合 |
| UBNFFeatures.validate | `E-FEATURE-{VERSION,UNKNOWN,DUPLICATE}` / `adapters::feature_diagnostics` | 接続。VERSION/UNKNOWN subject は `feature`、非v2を最優先する。#910 で生成器との共有関数へ統一し、authoring 専用補正を削除。check の inventory は Java と同じく feature を意味検査せず、構造検査で報告する |
| TokenStreamGrammar.problems | `E-TOKEN-STREAM-{SETTING,VERSION,TRIVIA,TOKEN,ANNOTATION}` / `token_stream::problems` | 接続 |
| GlobalComment.problems / warnings | `E-COMMENT-{SETTING,WHITESPACE}` / `global_comment::problems` | 接続。`W-COMMENT-IGNORED` は Java LSP と同じく GenerationWarnings だけから出す |
| LexicalContexts.requireValid | `E-LEXICAL-CONTEXT[-VERSION,-DUPLICATE,-TOKEN,-LITERAL,-LIMIT]` / `lexical_contexts::validate` | 接続。rule 順、rule 内は literal → token（#916、#893 で fixture 化） |
| NamePredicates.requireValid | `E-NAME-PREDICATE-{DUPLICATE,IDENTITY,KIND,CONFLICT,CAPTURE,VERSION,LIMIT,LEFT-RECURSION}` / `lowering::validate_name_predicates` | 接続（#893）。`@predicate` の有無によらず調べる。CAPTURE の本文は `rule:name`。rule 内の無関係な capture の形の失敗も報告する |
| EmbeddedGrammarEmitter.declarations | `E-EMBEDDING` / `embedded::validate` | 接続 |
| RaisingOperators.problems | `E-COMMIT-EMPTY-MESSAGE`, `E-CATCH-{EMPTY,DUPLICATE-LABEL,UNKNOWN-LABEL}`, `E-RAISING-REPETITION` / `raising::problems` | 接続。Java LSP は message に CP suffix を含めない。Rust CLI 用 `Problem::message` を流用せず code/rule/subject から組み立てる |
| validateGlobalWhitespace | `E-WHITESPACE-GLOBAL-{DUPLICATE,STYLE}` / `validation::globals` + 既存 lexical compiler | 接続 |
| validateUbnfFormat / validateMemoSafeTokens | `E-UBNF-VERSION[-DUPLICATE]`, `E-MEMO-SAFE-TOKEN-{VALUE,DUPLICATE,UNDEFINED,KIND}` / `validation::globals` + builtin registry | 接続 |
| validateRootPresence | `W-GENERAL-NO-ROOT` / `validation::globals` | 接続。Java LSP の declarative token library 例外を保持 |
| validateTokens | `W-TOKEN-UNRESOLVED` / `validation::tokens` + `JavaClasses` | 接続。候補は[Java class の索引](#java-class-の索引893)から出す |
| validateJavaTokenBindings | `E-JAVA-TOKEN-FINAL` / `JavaClasses::final_bindings` | 接続（#893）。[Java class の索引](#java-class-の索引893)で判定し、JVM を起動しない |
| validateRuleTokenParserNameCollisions / validateAdapterTokenParserNameCollisions | `E-RULE-TOKEN-NAME-COLLISION`, `E-TOKEN-ADAPTER-NAME-COLLISION` / `validation::tokens` | 接続 |
| validateBoundedRepeatElements | `E-BOUNDED-{OVERFLOW,INVALID}` / `validation::rules::bounded` | 接続。dead zero-count内部も走査 |
| validateCommonFields | `E-COMMONFIELD-MISMATCH` / `validation::schema` + `validation::types` | 接続（#893）。型の推論は Java `ASTGenerator.inferType` と同じ順序。`missing field` と `missing capture` を分ける |
| validateEnumRules | `E-ENUM` / `validation::schema` | 接続（#893）。Java `EnumSchema.validate` の順に最初の1件 |
| rule whitespace / mapping | `E-WHITESPACE-RULE-{STYLE,DUPLICATE}`, `E-MAPPING-{DUPLICATE-PARAM,MISSING-CAPTURE,UNLISTED-CAPTURE}` / `validation::rules::collect` | 接続。capture/typeofを含め収集 |
| validateAssoc | `E-ASSOC-{BOTH,NO-MAPPING,MAPPING-PARAM,MISSING-CAPTURE,NO-REPEAT}`, `E-RIGHTASSOC-NONCANONICAL` / 同上 | 接続。欠落した3captureを個別に報告 |
| choice profiles | `E-UNIQUE-LONGEST-{DUPLICATE,SHAPE,LIMIT,CONFLICT}`, `E-LONGEST-CHOICE-{DUPLICATE,SHAPE,ASSOC}`, `E-PREDICTIVE-CHOICE-{DUPLICATE,SHAPE,ASSOC,CONFLICT}` / 同上 | 接続 |
| validatePrecedence | `E-PRECEDENCE-{DUPLICATE,OVERFLOW,NEGATIVE,NO-ASSOC}` / 同上 | 接続。sourceからの負数受理はfrontend契約で別検査 |
| validateAdvancedAnnotations / validateScopeCaptures / validateCatalogAnnotations | `E-ANNOTATION-DUPLICATE-{INTERLEAVE,BACKREF,SCOPETREE,DECLARES}`, `E-ANNOTATION-{INTERLEAVE-PROFILE,SCOPETREE-MODE,RECOVERY-SYNC,DECLARES-CAPTURE,BACKREF-CAPTURE,CATALOG-NO-CAPTURE}` / 同上 | 接続 |
| validateTypeofElements | `E-TYPEOF-{MAPPING,MISSING-CAPTURE,UNKNOWN-CAPTURE}` / 同上 | 接続 |
| validatePrecedenceTopology / validateAssociativityConsistency | `E-PRECEDENCE-{ORDER,MIXED-ASSOC}`, `E-ASSOC-NO-PRECEDENCE` / 同上 | 接続 |
| validateUndefinedRuleRefs | `E-RULE-UNDEFINED` / 同上 | 接続。宣言順の候補、UTF-16 Levenshtein<=2、重複参照抑制。Java legacy query が postfix/separated を辿らない点も保持 |
| unique-longest cycle branch / detectLeftRecursionIssues | `E-UNIQUE-LONGEST-LEFT-RECURSION`, `W-LEFT-RECURSION[-LIMIT]` / `validation::recursion` + `collect` | 接続。advisoryは最後に追加 |

range 付きの `didChange` は両版とも先頭の text を全文として適用する（#895）。空 change は文書を変えない。

`validateRustDeclarations` は生成器向け別APIであり、この Java LSP は呼ばない。
単なる rule 名重複（従来 `duplicate` fixture）では Java validator は診断しないため、独自の重複エラーを足さない。
このfixtureは両serverで `[]` を確認し、以前の `validatorGap` ラベルだけを完全一致へ変更した。

### 意味解析の共通ケース（#893）

`spec-corpus/ubnf-authoring-lsp/validator.json` の手書き134件を、LF・CRLF・非BMP を含むコメント付きの3通りで
両実 stdio へ送り、診断の全 JSON を期待値と比べる。期待値は Java のソースの文面と順序から書き、応答から作らない。
runner が補うのは位置だけで、規則名の綴りから UTF-16 の範囲を計算する。各ケースで open → 修正 → 元の誤り → save →
close を行う。ほかに次の5件を同じ suite で検査する。

| ケース | 確かめること |
|---|---|
| import 先の buffer | module を壊すと importer の意味診断が `E-MODULE` に替わり、直す・閉じると意味診断に戻る |
| 不対サロゲート | 両 server とも前の文書を保つ（Java は例外、native は `-32700` も返す） |
| provider 3件 | 下の索引なし・あり・壊れた索引 |

- **順序**: 1つの検査の失敗は次の検査を隠さない。`@nestedCaptures` は rule ごと、common field・enum・名前述語は
  それぞれ最初の1件を報告する。複数 grammar は grammar ごとに検証と左再帰の警告を出してから次へ進む。
- **例外にしない**: 共通の型解析が grammar を拒否すると（`Incompatible shared mapping schema …`、
  `Mapped semantic separator is unsupported` など）、Java の `GrammarValidator.validate` は例外を投げ、
  Java server は診断を何も出せなかった。editor だけが使う `validateForEditor` で、同じ文面を
  `E-COMMONFIELD-MISMATCH`（rule なし）として報告する。CLI と生成の挙動は変えていない。
- **nested の受理（#694〜#697）**: `NestedCaptures.problems` と同じ順に調べる。結合規則の `{ op right }` は
  List のくり返しとして shape に足し、`@mapping(Sum)` で捕まえた1つの group は sum の node として扱う。
  生成側の解析（`nested_captures.rs`）とは検査の順序と文面が違うため、`validation/nested.rs` に分けてある。
  `check --target java` もこの検査だけを使う。
- **`@whitespace(lib . GAP)`**: Java の mapper が区切りの空白・コメントごと名前にして、正しい指定を拒否していた。
  `@whitespace: lib . GAP` と同じく識別子だけをつなぐ。
- **`token NAME = XID_IDENTIFIER`**: 宣言的な式を持たない組込み token で Java の索引作りが例外になり、
  文書全体の診断が出なかった。式のない宣言には参照がないものとして扱う。
- **深い入れ子**: editor 用の解析だけ規則本体を256段まで組み立てる。公開の `parse` / `parse_source` と生成の
  上限128は変えない。深い文書でも止まらないよう、`ubnf-language-server` は16 MiB の stack で動く。

探索として、repository 内の文法3,000件、それらを機械的に変えた8,000件、型の組合せ4,000件、名前述語3,000件も
両 server へ送り、差がないことを確かめた（独立 oracle の代わりにはしない）。

### Java class の索引（#893）

Java server は class path から `Class.forName` で調べる。native は JVM を起動しないので、索引で同じ答えを出す。

| class | 判定 |
|---|---|
| 同梱の索引にある final class | `E-JAVA-TOKEN-FINAL`。入れ子の class は `Outer.Inner` の名前で調べる |
| 同梱の索引にある5 package の parser | 短い名前の `W-TOKEN-UNRESOLVED` に候補を出す |
| 索引にない class（未知の FQN を含む） | 何も報告しない。Java の class path にない class と同じ |
| `ADAPTER(...)` の `java` class | 宣言した FQN を同じ索引で調べる |

同梱の索引は、Unlaxer の jar（`unlaxer-common`・`unlaxer-dsl`・LSP server）と JDK 21 の `java.base` の
公開 `java.*` を対象とする（`java-classes.json`、`java-final-classes.txt`）。必須の Java テスト
`bundledFinalClassesMatchJavaClasspath` が、索引の class が final であること、`org.unlaxer.parser` と `java.base` の
final class に漏れがないことを照合する。足りない名前はテストの失敗に出るので、その行を足す。

利用者の provider は、起動前に環境変数 `UNLAXER_JAVA_CLASS_INDEX` へ次の形のファイルを渡して足す。

```text
# 1行に1つ。final でない class は class と書く
class com.example.OpenTokenParser
final com.example.Provider.SealedTokenParser
```

同梱の class と同じ名前は無視する（class path の先頭にあるのと同じ）。読めないとき・形が違うときは stderr に知らせ、
同梱の索引だけで動く。どの経路でも class の読込み・JVM の起動・通信・lock の更新はしない。

### 分割と残る受け入れ条件

- [#893](https://github.com/opaopa6969/unlaxer-parser/issues/893): 意味解析・Java classpath・表現境界を接続した（下の2節）。
- [#894](https://github.com/opaopa6969/unlaxer-parser/issues/894): `ULX-PARSE-001` の expected/stack/data/relatedInformation、consumedLength hover、module全文/複数失敗/URI位置。
- [#895](https://github.com/opaopa6969/unlaxer-parser/issues/895): initialize options と `unlaxer/configure`、experimental profile / languageQueryConsumer、cache/lifecycle を共通62件で接続・検証。
- [#994](https://github.com/opaopa6969/unlaxer-parser/issues/994): JSON-RPC 層を共通168ケースで検証。params 自体の欠落・型違い、document version の Gson 型変換、publishDiagnostics の `version: 0`、未知/未実装 method の応答（後述）。

既存の型解析に依存する全診断と、parser failure provenance、session profile は別の契約である。
一つの巨大な移植で Java の機能を省く代わりに、今回の診断接続を独立して revert できる単位とし、
未達の条件を各子 issue に残した。PR は `Refs #885`。#885 / #864 / #111 は open のまま。
CI は既存 `UbnfAuthoringProtocolConformanceTest` の3メソッドを必須化するため、新規クラスの `-Dtest` 追加は不要。
packaged VSIX は Java/Rust 両方で共通の `vsix-diagnostics.cjs` を実行し、Warning/Error のコード・message・rangeと修復を確認する。

#885 の追加 mutation は、validator 収集を空にする、rule range を `0:0–0:1` にする、
message から hint を外す、同じ/減少 version を拒否する4変異で共通実 stdio が失敗した。
新規 bundled class 候補テストの `@Test` を外す変異では Maven の残り2メソッドが成功しても、
`verify-optin-tests.py ubnf-authoring` が必須メソッド欠落を拒否した。変異を復元し3メソッドを再検証した。
PR #896 のレビューでは、候補提示の閾値を `< 2` にする、`ADAPTER(...)` token 参照の検査を外す、
宣言検索の AST node 範囲の制限を外す3変異が、それぞれ追加 fixture（`closest-name-*`、`adapter-token-references`、
`declaration-not-body-grammar-keyword`）で共通実 stdio を失敗させることを確認し、復元した。

## #886 第一単位: AST navigation と package source

Java/Rust の同じ stdio fixture を、`UbnfAuthoringProtocolConformanceTest#nativeAndJavaServersShareNavigationFixtures` で実行する。
`navigation.json` の29文書は source と手書きの binding/outline/folding の期待値を持ち、
`scripts/ubnf_authoring_navigation.py` の10シナリオが複数文書・import/package・キャッシュ寿命を検査する。
全39件で各ホストを独立期待値へ照合し、range・順序・キー有無・rename エラー全文を正規化しない。
従来103件とは別の必須メソッドにし、CI のテスト契約は削除・skip を失敗にする。

- definition は AST に由来する use と一意な宣言、references は同じ Symbol の文書内 use に結び付く。
  宣言は token→rule の順で、次に lexical reference→global policy→rule body/annotation の順を保つ。
  `includeDeclaration` はローカル宣言の有無と、外部定義の末尾追加を制御する。
  複数 alias / grammar が同じ外部宣言を指す場合はその文書内で共有し、別の開いた文書まで索引を広げない。
- rename / linked editing は source origin が一致する AST binding だけを許可する。
  token library の公開 token、外部 token、alias、capture、文字列/comment、重複・予約語・不正な新名、
  不完全入力・module失敗は拒否する。補完用の回復宣言から編集を許可しない。
  parameterized rule の合成名が実宣言に対応しない場合も拒否する。展開が同じ位置を複製する場合の
  references の重複は Java と同じく保持する。COMMIT / LABEL / CATCH / CAPTURE / CAPTURE_SCOPE と
  `@autoCommit` が挿入する COMMIT の中の参照は、group と同じく両版で use に含める。
  以前は Java も辿らず、rename が中の参照を残して文法を壊していたため、PR #903 のレビューで両版を直した。
- `a .N` / `a. b.N` は両版とも構文エラーになる（#986）。Java の namespace prefix は連続した文字列だからである。
  `a. N` は受理する。未使用の parameterized rule の中でも同じ（`input-boundaries.json` の `spellings`）。
- documentSymbol は grammar に token/rule を入れ子にし、各宣言名を selectionRange にする。
  不完全入力は masked source の非重複検索で回復し、その grammar range は文書全体になる。
  folding は Java の行単位 heuristic を維持する。comment 中の `::=`/`;` も対象になり、
  CRLF の grammar 行は Java regex の `.*` が `\r` に一致しないため grammar fold を返さない。
  これらを黙って改善して Java と異なる結果にしない。

package 定義先は `ubnf-package:/<sha256>/<encoded-file>` と元 source の UTF-16 range を返す。
外部 URI は検証済み resolver identity から構築する。local import の定義先は JDK の `Path.toUri()` と同じく
`-_.!~*'()` と `:@&=+$,;/` をそのまま残し、ほかを `%XX` にする（PR #903 のレビューで修正）。`ubnf/packageSource` は直前の索引作成で得た
snapshot の検索だけを行い、URI を resolver に渡さず、ファイル読取り・ネットワーク取得・cache更新をしない。
開いた直後は Java の refreshImporters と同じく自文書の索引が消えるため、definition/outline 等の
索引作成後に source が利用可能になる。他文書の通知は既存 importer を再索引化する。
検証後に artifact が変わっても source request 自体は snapshot を返し、次の索引作成時に再検証して破損を拒否する。
未検証hash・path traversal・file/http URI・未知URIは null。cache file と同じ file URI の偽bufferは
検証済みpackageを置換しない。import削除/closeでsnapshotを消し、manifest/lock/cacheを書き換えない。

VSIX は既存の file-only selector と `ubnf-package` content provider を保持する。両 backend で
実際に定義先を開き、readonly provider の元 source・hash・range を確認する。
特殊な `ubnf-package:` 文書を wire で直接 didOpen しても、importer の検証済み source は置き換わらない。
以前の Java は、開いている文書の URI を順に path へ変える途中で `Provider "ubnf-package" not installed` となり、
importer が E-MODULE になっていた。今は両版とも、file でない文書を読取りの候補から外す（#902）。

## native artifact の方針（配布・公開は行わない）

この段階は source build と外部絶対パスを選択する。VSIX に native binary を同梱せず、
Java 既定、Rust は明示選択のままとする。Rust 選択時に Java へ自動切替せず、起動エラーを既存 output に示す。
明示された実行ファイル以外を取得・探索・自動更新しない。Playground の生成 toolchain は別の要件である。

| platform / target triple | artifact 名を採用する場合の規約 | 現段階 |
|---|---|---|
| Linux x64 / `x86_64-unknown-linux-gnu` | `ubnf-language-server-<revision>-x86_64-unknown-linux-gnu` | **検証済み**: build、実 stdio、外部 path での packaged IDE、起動失敗。[JVM の見えない実際の VS Code](#jvm-のない実際の-vs-code-で確かめたこと1116)でも確認 |
| Linux arm64 / `aarch64-unknown-linux-gnu` | 同じ規約で target triple を置換 | 未提供・未検証（#1116）。URI の規則は同じ |
| macOS arm64 / `aarch64-apple-darwin` | 同じ規約 | **検証済み**（未提供）: build、`cargo test`、実 stdio の入力の境界。packaged IDE は未検証（#1116） |
| macOS x64 / `x86_64-apple-darwin` | 同じ規約 | 未提供・未検証（#1116）。URI の規則は同じ |
| Windows x64 / `x86_64-pc-windows-msvc` | 同じ規約＋`.exe` | **検証済み**（未提供）: build、`cargo test`、Java server との実 stdio の比較、起動失敗の表示。path の規則は[下](#windows-の-path1116)。packaged IDE は未検証（#1116） |

確定した扱いは次のとおり。

| 項目 | 決めたこと |
|---|---|
| 配布物 | 作らない。名前の規約だけを上の表で決める。公開済み 3.3.0・Central・GitHub Release は変えない |
| VSIX | native binary を同梱しない。どの platform でも同じ VSIX で、Java が既定 |
| 選択 | `ubnfLsp.server.backend=rust` と `ubnfLsp.server.rustPath`。絶対パスを勧める。既定値の `ubnf-language-server` は PATH から探す |
| hash の確認 | 自分で build したものは、下の再現コマンドで作り、`sha256sum` で記録する。将来配布するときは、`<artifact 名>.sha256` を並べ、展開の前に照合する |
| 実行 bit | 拡張は付けない。`cargo build` の出力には付いている。ない場合は起動失敗になる |
| 起動失敗 | `UBNF language server failed to start (rust). Check ubnfLsp.server.rustPath. …` を表示し、原因を出力 `UBNF LSP` に残す。通知はこの 1 つだけで、`Go to output` で出力を開く。子 process は残らず、Java へ自動で切り替えない。文書は編集できる |
| 非対応 platform | Java の既定を使う。自動で取得・更新しない |

```sh
cd rust
RUSTUP_TOOLCHAIN=1.85.0 cargo build --locked -p unlaxer-ubnf-lsp --release
sha256sum target/release/ubnf-language-server
```

できた実行ファイルの絶対パスを `ubnfLsp.server.rustPath` に設定する。将来同梱するときは、target ごとに隔離し、
その OS の上で、JVM のない設定の全 capability・URI・起動失敗・終了処理を検証することを受け入れ条件にする。

packaged IDE の検査は、ほかに起動できない 3 つの設定を別々の profile で開く（`vsix-launch-failure.cjs`）。
存在しない `rustPath`、実行 bit のない `rustPath`、存在しない `javaPath` について、上の表示・子 process がないこと・
文書を編集できること・終了処理が失敗しないことを確かめる。起動しなかった client を止めようとして終了処理が
失敗していたので、拡張を直した。

#886 第一単位の mutation は、公開tokenの編集許可、AST安全条件の除去、UTF-16→CP誤変換、
package snapshotの欠落、namespace回復の除去、CRLF foldingの変更、rename固有の拒否除去、
任意file URIの読み取り追加という8変異を、共通実stdioがすべて検出することを確認した。
navigation必須メソッドの `@Test` を除く変異も、残り3件のMaven成功後にopt-in契約が失敗する。
復元後、4必須メソッドと両suiteを再実行する。これらは既存parserの性能作業ではない。

### 実機で確かめたこと（#1116）

2026-12-16 に、commit `d0e3df61` を次の 2 台で確かめた。CI は Linux x64 のままなので、この 2 つは手で流した結果である。

| | Windows x64 | macOS arm64 |
|---|---|---|
| OS | Windows 11（10.0.26300.9457）、NTFS | macOS 26.6.2（25G83）、APFS（大文字小文字を区別しない） |
| toolchain | rustc 1.99.1、`x86_64-pc-windows-msvc` | rustc 1.98.1、`aarch64-apple-darwin` |
| `cargo test --locked -p unlaxer-ubnf-lsp` | 8件成功 | 8件成功 |
| `input-boundaries` の実 stdio | Java（Temurin 25.0.3）と 190件が一致 | Java がないので、native だけを手書きの期待値と 173件照合（`--rust-only`） |
| 乱数の比較 | URI・import・開いている文書の組 3,000件が Java と一致 | — |
| 「実行できない rustPath」 | 下の6種類すべてで同じ表示（Node 24.16.0） | — |

- Windows の Java server は、common と dsl の jar を Linux で、拡張の 6 ファイルを JDK 25 で build した。JDK 25 は Unicode 16 で
  文字を数えるので、JDK 21（Unicode 15）の表で書いた3件（`ᲊ`・`Ɤ`・`ᲊgrammar`）だけ外した。
- 起動失敗は、拡張の本体と `vscode-languageclient` を VS Code の代わりの API の上で動かして確かめる
  （`scripts/launch-failure.test.mjs`。`npm run test:help` に入っている）。Windows には実行 bit がないので、存在しない path・directory・
  ふつうのファイル・中身がプログラムでない `.exe`・空の `.exe`・`.cmd` を使う。どれも上の表示になり、子 process は残らず、
  Java へ切り替わらない。原因の欄だけが違う（`ENOENT`・`spawn UNKNOWN`・`EFTYPE`・`EINVAL`）。

Java のない機械での流し方:

```sh
(cd rust && cargo build --locked -p unlaxer-ubnf-lsp -p unlaxer-generator)
python3 scripts/check-ubnf-authoring-lsp.py --rust-only --suite input-boundaries \
  --rust "$PWD/rust/target/debug/ubnf-language-server" --output /dev/null
```

Windows では `--java`・`--classpath`・`--rust …\ubnf-language-server.exe` を渡し、`PYTHONUTF8=1` にして `JAVA_TOOL_OPTIONS` を外す。

### JVM のない実際の VS Code で確かめたこと（#1116）

2026-12-30 に、packaged VSIX を実際の VS Code に入れ、JVM の見えない環境で操作した。手で流した結果で、CI には入れていない。
CI の `vsix-smoke.mjs` は VSIX を展開して API で確かめる。こちらは VSIX を `--install-extension` で入れ、キー入力と画面、窓を閉じた後まで見る。

| | |
|---|---|
| OS | Ubuntu 22.04.3（WSL2、kernel 6.18.33.2）、x64。画面は WSLg |
| VS Code | 1.151.1（`5333c1dd678257d8b3d71cbd683e0923ad2d3d0d`、linux-x64 の tar.gz） |
| VSIX | `ubnf-lsp-4.0.0.vsix`（`55e0480e` に、下の通知の修正を加えて build） |
| native server | 同じ commit の `ubnf-language-server`（rustc 1.85.0、release） |
| 設定 | `ubnfLsp.server.backend=rust` と `rustPath` の絶対パスだけ。`javaPath` は既定の `java` のまま |
| JVM のない環境 | `java*` を除いた PATH、`JAVA_HOME` なし。拡張ホストの中から `java` が見えないことを確かめる |

| 項目 | 結果 | 画像 |
|---|---|---|
| 補完 | API と Ctrl+Space の候補一覧の両方に規則が出る | [候補一覧](images/ubnf-vsix-1116/edit-completion.png) |
| 定義 | API の範囲が正しい（非 BMP 文字の後）。F12 で規則へ移る | [移動後](images/ubnf-vsix-1116/edit-definition.png) |
| rename | F2 で名前を打つと、宣言と 2 つの参照が変わる。既にある名前は断り、文書は変わらない | [入力](images/ubnf-vsix-1116/edit-rename-input.png)・[確定後](images/ubnf-vsix-1116/edit-rename-applied.png) |
| 診断 | 未定義の規則が波線と Problems に出る。構文の間違いも出て、直すと消える | [間違い](images/ubnf-vsix-1116/edit-diagnostics.png)・[直した後](images/ubnf-vsix-1116/edit-repaired.png) |
| Reload Window | 前の server が終わり、新しい server 1 つで補完できる | — |
| 終了 | VS Code を閉じると、native server を含めて起動したプロセスが残らない。VS Code 本体を SIGKILL しても残らない | — |
| 起動失敗（存在しない `rustPath`） | 通知が出て、出力に `ENOENT` が残る。server も java も起動せず、文書は編集・保存できる | [通知](images/ubnf-vsix-1116/missing-notification.png) |
| 起動失敗（実行 bit のない `rustPath`） | 同じ。原因は `EACCES` | [出力](images/ubnf-vsix-1116/plain-output.png) |

画面で見て分かった不具合を 1 つ直した。起動に失敗すると `vscode-languageclient` の通知と拡張の通知が重なり、拡張の通知が
「Check ubnfLsp.se…」で切れて、どの設定を見ればよいか読めなかった。起動するまでは拡張の通知だけを出す。

流し方（VS Code は公式の tar.gz を展開する。HOME・user-data・extensions は毎回一時ディレクトリに作り、終わると消す）:

```sh
unlaxer-dsl/ubnf-vscode/scripts/vscode-check/run.sh <VS Code の展開先> unlaxer-dsl/ubnf-vscode/target/ubnf-lsp-4.0.0.vsix \
  "$PWD/rust/target/release/ubnf-language-server" <新しく作る出力先>
```

## 入力の境界（#902）

手書きの174件（`spec-corpus/ubnf-authoring-lsp/input-boundaries.json`）を両実 stdio へ送り、独立した期待値と、
両版の JSON の一致を確かめる。期待値は Java のソースと Unicode 15 の文字分類から書き、応答から作らない。

### 位置と文字

| 入力 | 両版の扱い |
|---|---|
| サロゲートペアの内側の位置 | 拒否しない。completion は、その位置に幅 0 で挿入する。hover は文書の状態を返す |
| 負の行・character、必須引数の欠落 | [#1005](#gson--dto-受理域の追補1005) の表のとおり。共通 fixture は `jsonrpc.json` |
| 単語の範囲（completion の置換、hover） | Java `Character.isLetterOrDigit(char)` = Lu・Ll・Lt・Lm・Lo・Nd の BMP 文字。Mn・Mc・Me・Nl・No と補助文字は単語に入らない |
| 回復索引の語の境界（`\b`） | ASCII の単語文字に加え、文字か数字に付いた Mn を単語の続きと見る（JDK の正規表現と同じ） |
| 行の中の CR・U+0085・U+2028・U+2029 | 正規表現の `.` と `$` に合わせる。annotation の補完は区切りの後では出ず、修飾子は行末の 1 文字の前でも認める |
| ASCII でない空白（U+00A0・U+3000 など） | 空白と見なさない |
| `@ typeof(…)`・`@ import …` | `@` と語の間が空くと、ふつうの capture・annotation として読む（CLI も同じ。native の frontend を直した） |

文字分類は JDK 21（Unicode 15.0）の表を `rust/unlaxer-generator/src/authoring/java-unicode.txt` に置く。必須の Java テスト
`nativeCharacterCategoriesMatchReferenceJdk` が、実際の JDK から作り直して照合する。Rust の標準ライブラリの
新しい Unicode 版には従わない。

### 文書 URI（#902）

`URI.create` と `Path.of(URI)`（Unix）の規則を native に移した。エラーは、規則の中で最初に見つかるものを、
UTF-16 の位置つきで E-MODULE として出す。import のない文書では、URI は読まない。

| URI | 両版の扱い |
|---|---|
| `file:///a/%E3%81%82.ubnf` | percent を復号した byte 列を path にする。UTF-8 でない `%e9` も byte のまま使う |
| `file:///a/あ.ubnf`（復号前の非 ASCII） | `Bad escape`。VS Code は percent-encode して送る |
| `file:/a/あ.ubnf`・`FILE:///…` | Java は `java.io.File` を通すので、UTF-8 の文字として読む。native も同じ |
| 予約文字 `#` `?` `%` `[` | path に入れるときは percent-encode が要る。`;=&$+,!'()*~@:` はそのままでよい |
| 空白・制御文字・ASCII でない空白 | `Illegal character in <部品> at index <位置>` |
| `%00` | `Nul character not allowed` |
| `file://host/…`（UNC を含む）・query・fragment・相対・scheme なし | それぞれの理由で拒否する |
| `file:///C:/…` | Unix では、ふつうの `/C:/…` という path |
| `file:///`（directory がない） | `URI does not name a file`。以前は、Java は NPE の文面、native は異常終了だった |
| file 以外の scheme（`ubnf-package:`・`untitled:`・`http:`・`jar:`・`jrt:` など） | `Provider "<scheme>" not installed`。以前の Java は、JDK が持つ `jar:`・`jrt:` の中を開こうとした |

file 以外の URI の文書を開いても、ほかの文書の import は変わらない。`ubnf/packageSource` は、索引作成で検証済みの
source だけを返し、URI を開かない。

**残る差**: `file://[/…`・`file://a]/…` のように、authority に壊れた角括弧がある URI は、両版とも拒否するが文面が違う。
native は IPv6 の表記を解析せず、`URI has an authority component` と答える。

探索として、位置・文字を散らした文書 400 件（要求 35,200 件）と URI 1,500 件を両 server へ送り、上の残る差だけで
あることを確かめた（独立 oracle の代わりにはしない）。19種の変異（位置・文字分類・語の境界・行の区切り・
URI の各規則・`@` の後の空白）を、この suite がすべて検出する。

### Windows の path（#1116）

Windows では、文書 URI と import を JDK の `WindowsUriSupport`・`WindowsPath` と同じ規則で読む。規則は文字列だけの関数
（`rust/unlaxer-generator/src/windows_path.rs`）にし、`input-boundaries.json` の `windows` の75件を、どの OS でも Rust の単体試験が、
Windows では実 stdio の比較が使う。

| 入力 | 両版の扱い |
|---|---|
| `file:///c%3A/a/main.ubnf`・`file:///C:/…`・`file:/C:/…` | drive の path。書いた綴りのまま表示し、比べるときは大文字小文字を区別しない |
| `file://server/share/…`・`file:////server/share/…` | UNC。host 名でない authority・port・user info は、それぞれの理由で断る |
| `file:///a/main.ubnf`、import `'/a/m.ubnf'` | 作業 directory の drive、または文書と同じ drive・share |
| import の `\`・`/`・`.`・`..` | どちらも区切り。root より上には出ない |
| `<` `>` `:` `"` `\|` `?` `*`、制御文字、名前の末尾の空白 | `Illegal char <…>`・`Trailing char < >` と位置。`m.ubnf:名前`（別の stream）・`//?/` も入る |
| `NUL`・`COM1`・`con.ubnf`・`//./pipe/…` | ふつうの名前として比べる。開いている文書でなければ、調べずに「通常ファイルでない」と断る |
| 別の drive・share の import | 文書を開いていても、読む前に `'other' has different root` などで断る |
| `file:///C:main.ubnf`、別の drive の `'d:m.ubnf'` | process の作業 directory で意味が変わるので断る。以前の Java は、drive がないと文書を黙って捨てた |
| 定義の URI | Java と同じく、ASCII でない文字を escape しない（`file:///C:/あ/m.ubnf`） |

開いていない module と package は、両版とも disk から読む（[library を使えない環境](ubnf-disk-reader.md#library-を使えない環境1116)）。
別の drive・share と device を先に断るので、import を調べるだけで別の host や named pipe につながることはない。
2026-12-20 に Windows 11 の実機（rustc 1.99.1、Temurin 25.0.3）で、disk から読む 4 件を含む 193 件が Java と一致した。

**残る差**: IPv6 の host（`file://[::1]/share/…`）を native は断る。Java の JDK 25 は `\\?\C:\…` の import を受け入れるが、
native は断る。大文字小文字の対応は native が Unicode 16 で、JDK 21 とは5文字（U+019B・U+0264・U+1C8A・U+A7CD・U+A7DB）が違う。

### 同じファイルの別の綴り（#1116）

macOS の既定の volume は、大文字と小文字、NFC と NFD を区別しない。以前は両版とも、開いている文書と import の綴りが
そこだけ違うと、開いている文書ではなく disk の古い内容を読んだ。今は、綴りが違っても同じ directory の項目なら、開いている文書を使う。

- 同じ項目かどうかは、名前の違う段だけ、リンクをたどらずに device と inode を比べて決める。名前の規則は推測しないので、
  大文字小文字を区別する volume では別のファイルのままになる。
- symbolic link と hard link は、それぞれ別の項目として扱う（以前と同じ）。
- まだ disk にない文書は、綴りが一致したときだけ使う。
- 同じ綴りの文書が開いていれば、それを優先する。

`input-boundaries.json` の `entries` の9件で確かめる。volume が区別するかどうかは、検査がその場で調べて期待値を選ぶ。
macOS arm64 の APFS では、大文字小文字の3件と NFC / NFD の3件が、どれも開いている文書になった（native）。
Java は、大文字小文字を区別しない NTFS を Linux から見た volume で、大文字小文字の3件を native と照合した
（`UBNF_ENTRY_VOLUME` で場所を指定する）。Mac に Java がないので、Java の NFC / NFD は確かめていない。

### 閉じていない引数付きの呼び出しの段数（#1137）

`P(P(P(…` のように、閉じていない引数付きの呼び出しが N 段ある文書は、以前は両版とも N に対して指数時間かかった
（native の server で 12 段 1.3 秒、60 段あまりで 13 分以上。Java の `check` も 120 段で 8 分以上）。

- **原因**: Java の `UBNFParsers` の `AtomicElement` は、引数付きの名前に続く `(` をまず呼び出し（`ParameterizedCall`）として
  読み、失敗すると、同じ名前を参照（`QuantifiedRef`）として読み直し、続く `(` を group として読む。呼び出しの引数と
  group の本体は、同じ位置から同じ `RuleBody` を読むので、呼び出しが失敗したときは group も必ず失敗する。それでも
  段ごとに 2 回ずつ読むので、閉じていない段が 1 つ増えるたびに仕事が倍以上になる。native の server は、Java の
  mapper の受理と診断を同じ parser の graph（`bootstrap-graph.json`）で再生するので、同じだけ遅かった。native の
  `unlaxer check` は自前の frontend で読むので速かった。
- **直し**: `QuantifiedRef` の先頭の否定の先読み（`CAPTURE(` などの組み込みの呼び出しを除く）に、「引数付きの名前の直後の `(`」を
  足した。引数付きの名前の直後に `(` があれば呼び出しとしてだけ読み、参照と group には読み直さない。読み直しは必ず失敗
  していたので、受理する文書は変わらない。読み直しが記録していた失敗は、呼び出しが同じ位置・同じ深さで先に記録して
  いるので、`ULX-PARSE-001` の位置・文面・期待の一覧も変わらない。native は graph を Java から作り直しただけで、再生の
  コードは変えていない。
- **確かめ**: `input-boundaries.json` の `depths` は、閉じていない呼び出し（1・12・40・100 段）、引数のある閉じていない
  呼び出し（12・40 段）、閉じた呼び出し（12・40・100 段）、Java の parser の frame の上限を超える 200 段を、両版の server に
  送り、診断と時間の上限（`seconds`、CI の負荷でも落ちないよう 30 秒）を確かめる。`check` を持つ例は、両版の
  `check --target rust --format json` も同じ上限で流し、同じ出力（`P-SYNTAX`、終了コード 3）を確かめる。

## #890: local import の有限読取り

`spec-corpus/ubnf-authoring-lsp/local-imports.json` の共通17件を両実 stdio server、
Java-host Rust/native Rust の生成 CLI、および従来の Java flag CLI に送る。
`/dev/stdin`・`/proc/self/fd/0`・`/dev/zero`・`/dev/null`、テスト内で `mkfifo` する FIFO、Unix socket、directory、
symlink の通常/非通常/過大な実体、FIFO への symlink の連鎖と `..` を含む相対パス、64 MiB + 1 の sparse file、64 MiB ちょうどの有効な module を含む。
新しい拒否診断は message を含む全JSON（CRLF・非BMPを含む root の UTF-16 range）で一致を要求する。
各 didOpen の publishDiagnostics 後、同じ server の completion（64 MiB境界は未open文書のhover）と close 後の hover が返ることも必須とする。
成功時は両 Rust 生成 CLI の出力5ファイルを比較し、失敗時は部分出力がないことを確認する。
既存103＋39件と package/local module corpus は既存の期待値で引き続き検証する。

`LocalImportReaderTest` と Rust の `packages::tests::local_reader_*` は、open 前の拒否、
上限ちょうど、stat 後に増えるストリームの上限＋1バイトでの打切り、strict UTF-8 を直接検証する。
Rust は stat 後に FIFO・過大ファイルへ差し替えた open も、開いた handle の再検査で止まらず拒否することを検証する（Java の残りは #907）。
テストの opener 差替えにより競合をタイミングに依存せず再現し、読み過ぎる変異を必ず失敗させる。
通常parserのホットパスには変更を加えない。

64 MiBの正常文字列の読取り成功はreader単体でも検証する。有効な64 MiBコメントは既存Java parserの解析に時間がかかるため、このfixtureだけstdio待ち480秒・CLI待ち240秒、suite全体900秒の有限deadlineを使う。これは製品のtimeout設定や性能作業ではない（#197）。この変更は許容サイズ内の文法の解析時間を制限しない。

#910 の [feature 共通 corpus](../spec-corpus/feature-diagnostics/README.md) で12文法×LF/CRLFを追加し、
既存103件を含む baseline stdio は135件。feature の全JSONと同一/減少versionでの修復を比較する。
既存 lexical 診断の prefix・range は維持し、CLI生成時の prefix 修正とは別経路で検証する。

## package metadata の読取り（#908）

manifest/lock は両 backend で各8 MiBの bounded reader を通し、lock I/O、manifest 検証、lock JSON検証の順に処理する。
`package-documents.json` の共通27件で全診断JSONと後続requestを比較し、同じfileを3 CLIにも送る。
競合のない通常時の条件を満たしたので #908 は閉じる。Javaのstat後の差替え競合と完全なhandle型判定は #907/#911 に残す。
[上限・診断・競合の制限](ubnf-packages.md#manifest--lock-の-disk-読取り908残り-911)。


## package artifact の読取り（#913）

cache と明示 resolve の local artifact は既存 reader の8 MiB制限とhandle再検査を共用する。
`package-artifacts.json` の39件を両stdio・3 CLIに送り、全診断と後続requestを確認する。
local source は固定cacheから読む通常経路では取得せず、明示 `deps resolve` だけで両版の拒否を確認する。
[文言を維持した理由・検査順・Java競合の制限](ubnf-packages.md#cache--local-artifact-の-disk-読取り913)。

#919 の `package-artifact-utf8.json` は29件の共通 raw bytes で不正 UTF-8 診断と raw hash の優先順を照合する。
両 stdio の全診断と後続request、3 CLI、local の両 `deps resolve` を同じ fixture で検証する。

## initialize / configure の固定棚卸し（#895）

Java 参照は `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`（origin/master、2026-10-30）。`LSPServerEmitter.emitLifecycleMethods` /
`emitProfileMethods`、`LSPQueryEmitter.emit`、実生成 `UBNFLanguageServer` と
`UBNFLanguageServerExt` を対象とする。Java の製品コード・診断文は変更しない。

| 入力・状態 | Java の受理/拒否・応答 | native に移す契約 |
|---|---|---|
| options 省略/null/空 object、配列・scalar、未知 key | languageProfile key のある object 以外は既定設定として受理 | 同じ。未知 key は provider や I/O を有効にしない |
| languageProfile が object 以外 | -32602 `languageProfile must contain tsv and entry` | 同じ全文 |
| profile object の key が tsv/entry の2つ以外 | -32602 `languageProfile must contain only tsv and entry` | 同じ全文 |
| tsv/entry が文字列以外 | -32602 `languageProfile fields must be strings` | 同じ全文 |
| entry が UBNFFile 以外 | -32602 `languageProfile entry must match generated root` | 同じ全文 |
| TSV が不正 / grammar が UBNF 以外 / entry をローカル parse 不可 | LanguageProfile.parse/select の -32602（失敗時は設定復元） | 共通 profile validator を再利用 |
| 有効な profile | canonical TSV・language/package/version/grammar/entry を experimental.languageProfile に保存 | 同じ metadata。ファイル・provider の読込みなし |
| experimental.languageQueryConsumer | schemaVersion=1、PARSE 以外の7操作。transport は VALIDATE/COMPLETION/HOVER/DEFINITION、providerRegistered/available は全 false。profileAllowed は既定 true、profile 指定時は SUPPORTED/PARTIAL のみ true | 同じ全 JSON |
| profile による広告 | COMPLETION はキー削除、HOVER/DEFINITION/RENAME/CODE_ACTION は false、FORMAT 不可なら documentFormattingProvider/documentRangeFormattingProvider=false。他は拡張の capability を保持 | native も同じ capability と metadata を返す |
| configure | initialize と同形の params/result。設定全置換（省略で既定へ）。成功時 parse cache 無効化、失敗時旧設定保持。文書を保持し自動再診断しない | 同じ。native の解析/query は毎回再構築し profile に依存した古い結果を再利用しない |
| 再設定後の document query | Ext の hover/completion/navigation は基底の profile gate を通らず応答する。診断は基底 VALIDATE gate を通る | この実挙動を維持 |
| packageSource snapshot | configure は Ext.indexByUri を消さない。document notification は refreshImporters で消す | 同じ寿命 |
| initialize 前 / 重複 initialize / shutdown 後 | -32002 `Server not initialized` / -32600 `Server already initialized` / -32600 `Server has shut down` | 同じ全文。失敗 initialize は再試行可能 |
| initialize/configure/shutdown の通知 | 実行せず無視。通知専用 method の request は -32600 `Notification method requires a notification` | 同じ lifecycle 境界 |
| exit | shutdown 後0、それ以外1で process 終了。以降 wire request は送れない | 同じ終了境界。handle 層も終了後拒否 |
| 同一/減少 version、range 付き Full change | Ext は version/range を見ず先頭 text を全文適用。空 change は文書不変 | native も適用。複数文書・再設定後の query/診断で検証 |
| 未オープン URI への didChange、document version の型 | Ext の parseDocument が未オープン URI も開いて診断する。version は lsp4j の Integer として読むだけで値は使わない（省略/null/32bit 整数は受理、範囲外・非整数の小数・真偽値・object は通知ごと破棄） | 同じ。#994 で Gson の数値文字列・整数値の小数の型変換と診断 version を追加（後述） |

Java の semanticTokens/codeAction/signatureHelp の実装と広告は維持する。
Rust の同じ広告と編集支援の応答は #901 の共通 fixture で検証する。

棚卸しに対する検証は [configuration.json](../spec-corpus/ubnf-authoring-lsp/configuration.json) と
[既存 stdio checker の configuration suite](../scripts/ubnf_authoring_configuration.py) で行う。
入力40種の失敗 initialize と同じ40種の再設定、未知 options 10種、既定/制限/混合/ローカル profile、
複数文書の診断・同一/減少 version・range/空/複数 change、import buffer の変更後の全 hover/completion JSON、
package snapshot の保持と次の query の再検証、未オープン URI の Full change と document version の型、初期化前/重複/通知誤用/終了境界を含む62ケースである。
profile の source URL や未知の catalogPath を読み込まず、providerRegistered/available は false を維持する。
両ホストの InitializeResult は独立した全 JSON 期待値で検証する。既存 UbnfAuthoringProtocolConformanceTest の必須メソッドに登録している。

native は query と parse を現 buffer から毎回構築し、構成に依存した結果を再設定後に再利用しない。
Java の基底 snapshot parse cache は設定成功時に無効化されるが、Ext の index はその対象ではない。VALIDATE 無効時は診断から index を作らない。
そのため configure では既に検証した package source snapshot を消さず、次の query で import を再検証する。
semantic-token multiline/overlap flags を含む initialize/configure の受理も検証する。行単位の full provider 契約は #901 に記録する。

## JSON-RPC 層の固定契約（#994）

参照は #895 と同じ `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`。
生成 `UBNFLanguageServer` / `lifecycleEndpoint` と `UBNFLanguageServerExt`、
`UBNFLspLauncherExt`、LSP4J 0.23.1 / Gson 2.13.2 を固定した。
Java 製品コード・既存 capability・公開済み3.3.0・通常 parser のホットパスは変更しない。
JSON-RPC 入力境界だけを native へ移し、新しい crate・ネットワーク・lock更新・コード実行は追加しない。

| 入力 / 観測項目 | Java の固定挙動 | native の選択と理由 |
|---|---|---|
| initialize/configure の params 欠落、null、`[null]` | `-32603 Internal error.`。initialize は未初期化、configure は旧設定と文書を保持 | 同じ code/message と状態。Java の NPE は欠陥だが、製品を変更せず失敗境界を保つ方が最小・可逆 |
| params の `[]`、scalar、`[7]`、capabilities の scalar/array | Gson が `-32700 Message could not be parsed.` | lifecycle dispatch より先に型を検査。失敗で構成を変更しない。InitializeParams の top-level 欄と実測した入れ子 DTO の検査を #1001 で追加（後述） |
| `[有効 InitializeParams]` | 単一 positional 引数として受理 | 同じ。失敗後の initialize 再試行をこの形でも確認 |
| document version | 省略/null/i32 に加え、数値文字列・整数値の小数・指数を Gson `nextInt` で受理。値の大小は無視 | `Integer.parseInt` 相当の BMP 数字、続いて double→i32→double の一致で判定。ASCII前後空白、符号、浮動小数suffix/16進浮動小数文字列も共通 fixture。範囲外・非整数・真偽値/object/array は通知ごと破棄 |
| publishDiagnostics | Ext は documentVersions を更新せず常に `version: 0`。configure 自体は通知しない | 同じ欄を追加。実 version を推測して送らず、観測契約を維持 |
| 未知 request | `-32601 Unsupported request method: <method>` | 全 message を一致させる |
| 未知 `$/` request（cancelRequest/progress/foo 等） | `result: null`。宣言済み通知 `$/setTrace` の request は従来の `-32600` | 同じ。lifecycle の前後では従来の未初期化/終了エラーを維持 |
| lsp4j 宣言済み未実装 request | `-32603 Internal error.` | 38 method を固定リストで扱う。willSaveWaitUntil/formatting/codeLens/documentHighlight/prepareRename/workspace symbol/executeCommand/willCreateFiles 等を含む。機能を実装したり広告したりせず default method の失敗を維持 |
| error.data | Internal error は JVM stack trace、parse error は Gson/JsonReader の説明 object | この2エラーの Java `data` のみ比較から除外。JVM の呼出履歴や Gson のクラス名・reader位置を native に捏造せず、実装詳細を安定契約にしないため。存在と型を検査し、code/message/id/result と他のキーは独立全 JSON と厳密比較 |

手書き fixture は `spec-corpus/ubnf-authoring-lsp/jsonrpc.json`。
`configuration.json` の既存の手書き InitializeResult/profile/診断 oracle も再利用する。
実測値を oracle に書き戻さず、12不正 params × initialize/configure、47 version × didOpen/didChange、
47 method、再試行/回復/終了の3件、計168ケースを両実 stdio に送る。
失敗 initialize 後の新 request は未初期化エラー、再試行は成功する。
失敗 configure 後は既存文書の全 hover、毎回新しいURIへの didOpen と診断抑制を確認し、
成功 configure 後の全診断 JSON により旧 VALIDATE gate の保持と回復を検証する。
不正 version の change は既存の異なる文書を保持し、全 documentSymbol JSON と通知不在を確認する。

共通 checker は、従来 suite の `diagnostics()` でも uri/version/diagnostics 以外のキーを拒否し、
新 suite は params 全体を独立 oracle に比較する。request の id を params より先に送信し、
null/省略/空配列/false/0/空文字を勝手に `{}` へ変換しない。
`UbnfAuthoringProtocolConformanceTest.nativeAndJavaServersShareJsonRpcFixtures` を既存
self-hosted CI の必須契約へ追加する。Java driver の `-Xmx8g`、runs-on、重い local-imports suite は維持する。

codeAction/signatureHelp/semanticTokens full の応答は #901 の共通 fixture で検証する。
#1001 で reader / DTO 境界を追補した。#994 の168件を残し、新たな390件を加えた計558件を
同じ `nativeAndJavaServersShareJsonRpcFixtures` で実行する。新しい test class/job は追加しない。
この成功を全 DTO・全 raw frame の同等性や親 #885/#864/#111 の完了とは扱わない。

### reader / DTO の選択と恒久差（#1001）

固定 Java revision は引き続き `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`。
LSP4J 0.23.1 `MessageTypeAdapter.read/parseParams`、`InitializeParamsTypeAdapter.read`、
Gson 2.13.2 の実 server を棚卸しした。method が既知なら stream から DTO を読み、
params が method より先なら JsonElement を保留して全キー読取り後に DTO へ変換する。
id はその時点まで読めた値だけが Java の error 回復に使われる。

| 手書き入力 / 境界 | 固定 Java の観測 | native の選択・理由 |
|---|---|---|
| id/method/params の全6キー順、object params | 全て受理 | 同じ。JSON文字列内のキー風の文字列や escaped property name を raw 検索で誤認しない |
| `params:[]`、method → params → id | reader の DTO 変換が id 読取り前に失敗し、応答なし | **恒久差**: 最終 id 付き `-32700 Message could not be parsed.` を維持。LSP4J/Gson reader の欠陥を模倣して client を固めず、JSON-RPC に沿った決定的応答を返す。他の5順は両版とも id 付き同エラー |
| positional arity 0 / 1 / 2 | 0は前行。method が params より先の `[{}]` は受理、`[null]` は `-32603 Internal error.`、`[{},{}]` は reader が失敗し応答なし。params が先なら単一引数の unwrap がなく、これらの配列は id 付き `-32700` | 0/1は同じ。methodより後の params は単一引数として unwrap、保留した配列は Java の決定的エラーに揃える。arity 2の Java 無応答だけは **恒久差** とし、native の id 付き `-32700` を維持（reader欠陥・client停止回避・JSON-RPC応答の理由は前行と同じ） |
| object の `capabilities:null`、単一 positional の同値 | Java setter が NPE で reader を失敗させ、応答なし。ただし params が method より先の配列は `-32700` | **恒久差**: object / stream の単一 positional は native の既定 capability による成功応答を維持。Java側のnull setter欠陥に合わせて client を固めず、JSON-RPC request を完結させる。保留配列の決定的エラーは同じ |
| `workDoneToken:{}` / `[]` / `true` | Either adapter が reader を失敗させ、応答なし | **恒久差**: native は従来どおり未使用 token を無視して成功を返す。Java reader 欠陥の移植は client を停止させるため安全でない。JSON-RPC request への決定的応答を維持する。数値 `1.5` は両版 `-32700`、文字列/null は受理 |
| InitializeParams の他欄・入れ子の型違い | id 付き `-32700 Message could not be parsed.`、initialize 未初期化 / configure 旧状態保持 | 同じ。対象の正確な範囲は下記。成功値の coercion と未知キー・untyped options は削らない |
| 型付き request の params `7` / `[]` / `"x"` / `false` | 宣言済み50 methodで id 付き `-32700`（実装/default method の dispatch より先） | 同じ。hover/formatting/documentSymbol/packageSource の単一 positional 正常形も比較。#901 の既存 Java 3機能を削らず、不正DTOのparse errorだけをnativeへ追加する |
| hover の `textDocument:7`、`position.line:[]` / 生 `1e400` | id 付き `-32700` | 同じ。#1001 時点の範囲。#1005 で受理域・他method・ClientCapabilities を下表の範囲へ拡張した |
| 重複 id / method / params | 既知methodの params は出現ごとに検査。正常な重複 id/method は最後の値。不正paramsを後の正常paramsで上書きしても先のparse errorを返す | 同じ入力で比較する。nativeはstream失敗時点の既読idを回復し（未読の場合は最終id付き応答を維持）、先の不正DTOで生じたerrorを後のparamsで消さない。未知methodで保留したparamsは最終methodで変換する。InitializeParamsのtop-level欄も出現ごとに検査する。全ての異種method切替や不正idのreader回復を同等と主張しない |
| `"id":null`（未知 / `$/foo` / formatting） | 通知として扱い、結果/errorを返さない | 同じ。無いidと同じ通知判定にする。readerの故障ではないため、通知をrequestに変える理由はない |
| Integer に収まらない数値 id（`0.5`、`2147483648`、`10000000000`、生 `1e400` / `-1e400`）、bool / array / object の id | reader が id を読めず、応答なし | **恒久差**: native は数値 id をそのまま返す（bool / array / object は `id:null` の `-32600 Invalid Request`）。JSON-RPC は応答の id を request と同じ値にすることを求める。Java reader の無応答を移植すると client を固めるため、他の無応答と同じ理由で移植しない |
| 整数値の小数・指数表記の id（`1.0`、`1E0`、`1e-400`） | Integer に変換し、`1` / `0` を返す | **恒久差**: native は request の数値をそのまま返す。JSON-RPC の「同じ値」に沿い、JSON の数値として等しいため client の対応付けは変わらない |
| didChange version の生 `1e400`、contentChanges の不正 DTO（`range` / `range.start` / `rangeLength` の型違い・生 `±1e400`、2件目以降の不正な change） | 通知を黙って破棄し、元文書を保持。Gson が全 change を読んでから Ext が先頭 text だけを使う | 同じ。native も全 change の `range`・`rangeLength`・`text` を検査してから先頭 text を適用する。null や Gson が変換できる値（`"0"`、`1e-400`、`"1"`）は両版とも受理する。`unlaxer-ubnf-lsp` 自身が serde_json `arbitrary_precision` を要求する。`-p` / `--workspace` の feature 統合に依存しない。新しい crate は追加しない。JSON を全体で受理した後 DTO Integer 変換で拒否し、request は元id付き `-32700`、通知は応答なし |
| error.data / stderr | -32603 の data は JVM stack trace、-32700 の data は Gson の説明 object。無応答時の stderr に NPE 等 | data の**内容だけ**を比較から外し、存在と型は検査する（#994 と同じ）。VM呼出履歴・Gson内部位置を移植する契約がないため。stderr の stack trace はwire応答ではなく比較対象外。id/code/message/result/他のキーの有無は全JSON比較 |

DTO の検査範囲は `processId`（Gson Integer）、`rootPath/rootUri/locale/trace`（Gson String）、
`clientInfo` と `name/version`、`workspaceFolders` と要素の `uri/name`、`workDoneToken` の数値、
`capabilities` の top-level `workspace/textDocument/notebookDocument/window/general`、代表的な
`textDocument.hover`、`textDocument.completion.completionItem.snippetSupport`、
`workspace.workspaceEdit`、`window.workDoneProgress`。null/省略は Java の受理域を保つ（capabilities null の恒久差は表のとおり）。
`processId:"1"`、`rootUri:1`、`rootPath:true`、`initializationOptions:7`、未知キー、
clientInfo/folder内の scalar→String、`hover.contentFormat:7` / `general.positionEncodings:7` の受理も固定する。
以上は #1001 時点の検査範囲。#1005 では下記の生成型表へ拡張した。全methodの内部DTOや将来版のparity完了とはしない。

fixture の `reader.orders` / `reader.orderParams` / `reader.duplicates` は手書きraw frameで、
serializeし直さず両実serverへ同じ文字列を送る。生の数値 `1e400`・重複キー・escaped key・順序を保持する。
oracleは実測結果から作らず、fixture内の明示されたcode/messageとホスト別の成功/無応答表を使う。
無応答は後続requestが有限の応答 timeout（suite 共通の既定20秒。共有 runner の負荷で JVM 起動や GC が遅れても誤検知しない）内に処理された後、共有の**1秒deadline**で余分なframeがないことを確認する。
失敗initializeを同じ未初期化serverへ順次送り、最後の正常initializeが成功することを確認する。
成功するinitializeだけ別sessionで検証して既初期化エラー・後続request・正常終了も調べ、JVM起動回数を抑える。
configureの失敗後は、旧文書の全hover/documentSymbolと新規URIの診断抑制で旧設定・文書を検証し、
後の正常configureで診断が回復することも従来どおり検査する。nativeだけ成功する恒久差のconfigureには
同じrestricted profileを渡し、対応表の選択と状態保持を混同しない。

#1001 の558件の直接stdio処理は、共有ホスト上で
JDK21 **17.663秒**、JDK17 **21.043秒**（suiteの elapsedSeconds）だった。
#994 の168件は約2.7秒/4.4秒だったため、今回の追加時間は約15秒/17秒で目標1分未満。
CIに新しいjobやlocal-importsの重複実行を足さず、self-hosted runs-onとJava serverの `-Xmx8g` を保つ。
`processId` 型検査だけを外した隔離nativeコピーは、実stdioの不正initializeが成功を返して新suiteに検出された。
正常コードでは同じfixtureが両JDKで成功する。変異はworktreeへ残さない。

### Gson / DTO 受理域の追補（#1005）

参照は同じ固定 Java `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`。Java 製品コードは変更しない。
指定 revision から別領域に構築した実生成 server と native へ、手書き raw frame と
実測から作らない独立全 JSON oracle を JDK17/JDK21 で送る。同じ必須 jsonrpc suite を
558→916件（358件追加）に拡張し、既存 test class/job、self-hosted runs-on、
Java server の `-Xmx8g`、既定応答 timeout 20秒を維持する。

| 境界 / 判断 | 固定 Java | native の選択と理由 |
|---|---|---|
| position の Integer | `"0"` / `" 0"` / `1.0` / `0E5` / `1e-400` / `"1e0"`、BMP数字、16進浮動文字列を Gson で変換。省略/null の primitive欄は0 | version と同じ `gson_integer` / `stream_int` を共有して受理。範囲外・非整数・container/bool は dispatch 前の元id付き `-32700 Message could not be parsed.` |
| 負の位置 | hover/completion は負の character に `-32603 Internal error.`。navigation は line/character を0へ丸める。hover/completion の存在しない line の語/行prefixは空 | method 別に同じ結果/エラー。型が正しい負値を共通の InvalidParams に置換しない |
| hover 以外の入れ子 DTO | `textDocument:7` / `uri:[]`、completion `position:7`、definition `line:"x"`、references `context:7`、rename `newName:[]`、codeAction `range:7`、packageSource `uri:[]` は元id付き `-32700` | 同じ。lifecycle/製品 dispatch 前に検査し、既存文書・設定を変更しない。#901 の既存 Java 機能を削らず不正DTOの拒否だけを追加 |
| workDoneToken の数値 | 整数値（`1.0` / underflow の0を含む）は受理。非整数/範囲外に元id付き `-32700` | lsp4j の継承欄から機械列挙した38標準request、および initialize/configure で同じ Integer 検査。文字列/null は受理 |
| workDoneToken の `{}` / `[]` / bool | Either reader の欠陥で無応答 | **恒久差**: #1001 と同じく未使用tokenを無視しnativeの決定的応答を維持。clientを停止させる欠陥を移植しない。hoverの `{}` を後続barrier＋1秒deadlineでも検証 |
| ClientCapabilities | synchronization、applyEdit、markdown、hover.dynamicRegistration、window.showMessage、workspaceFolders の指定の型違いは元id付き `-32700` | 全ClientCapabilitiesの欄名/型グラフを単一生成表で検査。initialize は未初期化、configure は旧設定・文書・新入力のVALIDATE gateを保持。null/未知キー/experimental は維持 |
| didChange text scalar | 数値/真偽値を String に変換して先頭changeをFull snapshotとして適用 | 同じ `gson_string` を検査と適用に共有。`7` / bool / 小数 / 指数 / 生 `1e400` を受理し、負の0や指数の原表記をraw frameから保持。後続changeの型違いも全体破棄し、元文書を保持 |
| null DTO 欄（レビュー追補） | `textDocument` の null/省略は `-32603 Internal error.`。`uri` の null/省略は未オープン文書として各 method の空結果。references の `context` null は宣言の参照に達したときだけ `-32603`。rename の `newName` null は編集可能な対象でだけ `-32603`、それ以外は既存の rename error | 同じ順序で再現する。`-32602 document URI required` / `newName required` の独自エラーは返さない。手書き oracle 31件を同じ suite に追加 |
| references `includeDeclaration` の文字列 | Gson の primitive boolean は文字列を `Boolean.parseBoolean`（大小無視の `true`）で変換 | 検査と同じ変換 `gson_boolean` で消費する。`"TRUE"` は宣言を含め、`"yes"` は含めない |
| Either の token 不一致（container/bool/数値） | `partialResultToken:{}`、Diagnostic `code:{}`、ParameterInformation `label:{}`、`publishDiagnostics.tagSupport:7`、`semanticTokens.requests.full:7` などは Either adapter が token を読まずに失敗し無応答 | **恒久差**: workDoneToken 以外は native が元id付き `-32700` を返す（workDoneToken は上記のとおり受理）。client を固める欠陥を移植しない。#1031 の enum 無応答と同じ分類 |

型表は `rust/unlaxer-ubnf-lsp/src/lsp4j-dto-schema.json` 一か所に置く。
`scripts/generate-lsp4j-dto-schema.py <org.eclipse.lsp4j-0.23.1-sources.jar>` で再生成でき、
元JARのSHA-256、version、requestとDTOの対応を記録する。継承欄を含む106 DTO / 299欄であり、
ClientCapabilitiesの全到達欄と、hover/completion/definition/references/rename/documentSymbol/
foldingRange/linkedEditingRange/codeAction/signatureHelp/semanticTokens full の11 requestを含む。
packageSourceはJava独自recordのuri Stringを別途検査する。標準の未実装requestはtop-level paramsと
該当するworkDoneTokenを検査するが、それら全methodの内部DTOを移植したとは主張しない。
Gson/lsp4jのscalar変換・単一要素collection・tokenによるEither分岐を保ち、nullや未知キーを
過剰拒否しない。型表はサーバーの実測結果やfixtureから生成しない。

この型グラフの成功を全raw frame（入れ子の重複キーを含む）/全DTO adapterの同等性とはしない。
追加調査で completionItemKind.valueSet の `1.5` は Java EnumTypeAdapter が無応答になることを
両JDKで確認し、受け入れ条件付き [#1031](https://github.com/opaopa6969/unlaxer-parser/issues/1031) に分離した。
native は決定的parse errorを返す。調査・分類と受理域の修正は下記 #1031 を参照。#1005 の指定の決定的parse errorと混同しない。
レビューで分離した didOpen の scalar text/uri と int overflow は、下記 #1033 で対応する。
error.data の比較範囲と親 #885/#864/#111、#893/#894/#901/#902 の継続は従来どおり。

直接stdioの885件は共有ホスト上で JDK21 **31.461秒** / JDK17 **34.664秒**、
追加したrequest/position/scalar部の計測は **3.831秒 / 5.105秒**だった。
従来558件の記録（17.663秒 / 21.043秒）に対する差は約14秒で、suite全体でも1分未満。
新しいjobや重いsuiteの重複を足さず、追加CI時間1分未満の目標内に収める。
レビュー追補の31件を加えた916件は、同じ共有ホストで直接stdio JDK21 **20.949秒** / JDK17 **21.437秒**（追加部 3.278秒 / 3.267秒）だった。
生成表の106 DTO/299欄と38 workDone methodは、JARのreflectionによる別実装でも照合した。
`workspace.applyEdit` のboolean検査だけを無効化した隔離コピーは、今回追加の不正initializeを
成功させてしまい、独立oracleとの比較で検出された。正常コードは同じ入力を拒否する。

### scalar 通知と int overflow の追補（#1033）

参照は固定 Java `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`（LSP4J 0.23.1 / Gson 2.13.2）。
Java 製品コードは変更せず、既存の必須 jsonrpc suite を916→951件へ拡張する。

| 境界 / 判断 | 固定 Java | native の選択と理由 |
|---|---|---|
| didOpen の scalar text | 数値・真偽値を Gson String へ変換し、文書を開く。数値は `1.50` / `0E5` / `-0` / `1e400` の原表記 | #1032 の `gson_string` を共有して受理。raw object の decoded key を走査する共通の原表記保持を didChange と共有し、String 変換を重複実装しない。独立の診断全JSON（`data.totalLength` が4/3）で `1.50` と `1.5` を区別する |
| didOpen / didChange / didSave / didClose の scalar uri | 同じ Gson String 変換。open はそのキーへ作成、change は先頭snapshotを置換、save は importer をrefresh、close はその文書を削除 | 4通知とも共有変換と数値原表記を使う。request の scalar uri lookup も同じ文字列へ変換する。別表記 URI の文書を同時に置き、対象の更新・削除と別文書保持を比較。save は空の文書検査だけで済ませず、生きた importer の再通知で検証する |
| `start + character` が `Integer.MAX_VALUE` と一致 / 直後 | UTF-16 start と非負 character を Java int で加算してから行末との最小値を選ぶ。2行目以降では負へwrapし、scope/useに一致しない。通常補完は40件、wrapしない行末はローカル規則込み42件 | **同じ**。明示的 `i32::wrapping_add` を使い、負の index offset は lookup 対象なしとして扱う。行内 prefix/word の丸めは独立に保持。決定的な応答で client 停止はないので、reader 無応答の恒久差と同列にしない |
| hover / definition / references / rename / linkedEditingRange | 同じ offset を共有。負値では hover は既存fallback、definition/referencesは空、renameは既存の安全なrename拒否、linkedEditingRangeはnull | 全て同じ signed offset 判定を共有。hover の keyword/annotation help は Java と同じく index lookup より先。型の正しいoverflowを parse error にしない。documentSymbol/foldingRange はpositionを使わない |

手書き raw frame と静的な独立全JSON oracleを同じ実 stdio suiteへ追加した。
completion の40候補は文法・help catalog・snippet契約から転記し、server実測値から生成しない。
LF文書のUTF-16 startは0/12/35/50、非BMPコメント＋CRLF文書では7/20/44/60。
未終端の `token T ::=` 行（start 12）では、wrap した offset で Java の `lastIndexOf("::=", offset)` が -1 になり、
字句用ではなく通常の40候補になる。native が丸めた行末 offset で字句状態を判定すると字句用候補になり、この oracle で検出する。
行末へ丸めた offset は半開区間 `[start, end)` の use に入らないため、navigation 4 method と hover の use 判定では
wrap と丸めを観測上区別できない。これらは同じ signed offset を通す回帰確認で、wrap を検出するのは completion の
scope（閉区間）と字句状態だけである（レビューで navigation 側の wrap を外す mutation が suite を通ることを確認した）。
1行目（加算overflowなし）、MAX_VALUE直前/一致/直後、最大character、存在しない行を確認する。
Java server の `-Xmx8g`・runner既定timeout 20秒・self-hosted runs-on・既存test class/jobを維持する。
通常parserのホットパス、公開3.3.0、editor parseのnetwork/lock/実行境界、新規crateは変更しない。
全DTO/全raw frameや親 #885/#864/#111 の完了は主張しない。

固定 revision の実生成 server と native の949ケースは JDK21 **26.505秒**、JDK17 **43.091秒**。
今回の追加部はそれぞれ **0.400秒 / 0.720秒**（suite内の計測区間）で、追加CI時間1分未満の目標内。
レビューで字句判定の2件を足した951ケースは JDK21 **24.738秒**、JDK17 **26.539秒**（追加部 0.408秒 / 0.351秒）。
両JDKの関係するSurefireテストは各43件、failure/error/skip 0。JDK17は同じJava sourceを
`--release 17` で別領域へ再コンパイルし、17版common/dslと同じSurefireから実行する。
didOpen text変換・通知uri変換・text原表記・uri原表記・wrapping加算・didSaveのscalar uri受理を
個別に外すmutationは、いずれも追加oracleで検出する。

### syntax / module 診断の限定対応（#894）

#894 の限定対応は共通 [syntax-status.json](../spec-corpus/ubnf-authoring-lsp/syntax-status.json) /
[stdio runner](../scripts/ubnf_authoring_syntax_status.py) で検証する（後述の追加を含め全205件、すべて全JSON）。
14根失敗は空文書・無効入力・非BMP・trivia・LF/CRLF・成功prefix・複数grammarを全JSONで照合する。
JavaのChainはrollback後の自身のcursorで失敗候補を登録するため、根の前にtriviaがあると
parentのbrace候補は最遠へ届かず、期待集合は空文書の5候補ではなく3候補になる。
通常のbootstrap UBNFにはGrammarRuleがないためstack関連欄・relatedInformationは不在が正しい。

不完全annotation/FQN/group・無効body・複数grammarの9ケース（`statusFailures`）は、#1048 の graph replay ができるまで
fallback hover だけを比較していた。いまは診断とhoverの両方を全JSONで照合する。第一段のincomplete-annotationの
host別hover期待値は削除した。

30 module/package形をLF/CRLFの60ケースで検証する。欠落・複数失敗・循環、alias衝突、未解決token、
network拒否、非file/相対/opaque/authority/query/fragment/escape/space URI、
missing/stale lock・raw hash・依存未宣言・artifact依存/identity不一致を含む。
URI失敗はimportごとの推測位置へ変換せず、Javaの外側catchの全文と文書先頭rangeにする。
最終link失敗も同じ外側説明prefixを付け、個別import失敗は宣言順に集約する。
Java editorはsource snapshotではなくASTをresolveするため、複数grammar時にnative CLI resolverが足す
grammar名/CP範囲の外側wrapperを、このASTのspanと照合して除く。resolverの原因本文は保持する。
複数文書のopen/change/save/closeでimporter再診断・同じ/減少version・local overlayの復帰、
終了後requestの全error JSONを検証する。全package/local入力のbytesが不変で、lock更新・取得をしない。

module と package は、問い合わせのたびに open buffer とディスクを読み直す。診断を出し直すのは、どれかの文書の
open / change / save / close の通知を受けたときである。開いていない文書の save でも、ほかの importer を診断し直す。
module の書換え・削除・復旧、package cache の hash 不一致と復旧、definition への即時の反映、
lock と cache を書き換えないことを `disk-module-and-package-refresh` で固定する。

深い構文の最遠位置は #1048、import 先の本文は #1049、構文認識の一般化は #1050 で接続した。
URIの任意Unicode/percent-decodingと特殊非file bufferは[入力の境界](#入力の境界902)、DTO受理域は#1005。
#893のvalidator意味解析・#901のcapabilityには手を入れていない。

### grammar ヘッダーの失敗 provenance（#1024 の段階実装）

固定 Java `d8af6d9be6ad45cdad5eddf0a040cd5ce80d0602` の
`UBNFFileParser → GrammarDeclParser → IdentifierParser` を、ubnf.ubnf の
`UBNFFile → GrammarDecl → Identifier` へ対応付けた失敗時専用 recognizer を追加した。
対象は `grammar` / identifier / 開き brace より前の失敗。本文へ進んだ場合と
ヘッダー内の改行なし `//` コメントは認識を中断し、従来の native 診断を維持する。
未対応を最遠位置の置換や期待文面の推測で埋めない。

各 terminal の失敗だけでなく、identifier の成功末尾で失敗した反復の子、trivia の Choice / CPPComment、
rollback 後の Chain と root の失敗を記録する。ParseContext と同じく失敗 parser の子を深さ2まで展開し、
表示hintがないときはparser class名へfallbackし、innermost terminal のhintも追加する。
最遠位置が進むと期待集合を捨て、同位置では集合を併合し、最も深いframe（同数は先着）のclass名を選ぶ。
LSPの各候補配列はdistinct/sorted/limit20。全data欄とキー有無、message/rangeを独立期待値で照合し、
bootstrapにはGrammarRuleがないため `ruleStack` / `ruleStackOmitted` / `relatedInformation` は付けない。

手書き29件を既存syntax-status runnerと必須JUnitメソッドへ追加した。EOF、不正identifier/brace、
Javaがword境界を要求しないkeyword prefix、identifier末尾の失敗（非ASCII文字を含む）、終端ありコメント（CR単独終端を含む）、単独の `/`、NBSP、
LF/CR/CRLF/VT/FF/非BMPと成功prefix後の2個目・3個目のgrammarを含む。
期待値は固定ソースから記し、実server応答から生成しない。追加29件は診断params全JSONだけを契約とし、
語彙hoverとfallbackの一般化をここで合格扱いにしない。
20件を超える候補の切捨てとinnermost terminalはsynthetic graphのunit testで検証し、
この入力域で20件を超える候補を実stdioで検査したとは主張しない。

この段階で残した [#1048](https://github.com/opaopa6969/unlaxer-parser/issues/1048)（本文診断・EOF comment、後述の節で接続済み）、
[#1049](https://github.com/opaopa6969/unlaxer-parser/issues/1049)（import先parse本文、後述の節で接続済み）、
[#1050](https://github.com/opaopa6969/unlaxer-parser/issues/1050)（hover構文認識、後述の節で接続済み）。
全体の結果は後述の「syntax failure provenance の完了条件（#1024）」にまとめる。Java製品、通常parser、公開3.3.0、新crate、
resolverのネットワーク/lock/実行境界に変更はない。

### ClientCapabilities enum reader の追補（#1031）

参照は固定 Java `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34`、LSP4J 0.23.1 / Gson 2.13.2。
Java 製品と公開済み3.3.0は変更しない。ClientCapabilities 以下の全 enum 欄（整数10か所、
String 定数クラスに対応する文字列11か所）へ、手書き raw frame で18入力を個別に送った。
JDK17 / JDK21 とも initialize は **受理276 / 決定的エラー62 / 無応答40**。
`id → method → params` での境界は次のとおり。collection 欄は**要素**の入力を示す。

| raw 値 | 整数 enum: Java 17 / 21 | 文字列 enum: Java 17 / 21 | native の判断と理由 |
| --- | --- | --- | --- |
| `1` / `"1"` / `1.0` | 受理 | 受理 | 同じ。整数値の小数を過剰拒否しない |
| `1.5` | 無応答 | 受理 | 整数 enum だけ元id付き `-32700 Message could not be parsed.`。reader の NumberFormatException を移植しない恒久差 |
| `0` / `999` / `-1` | 受理（未知定数は null） | 受理（Gson String） | 同じ受理。定数の allowlist で拒否しない |
| `2147483648` / `999999999999999999999999999999999` / `1e400` | 無応答 | 受理 | 整数 enum だけ上記と同じ恒久差 |
| 正しい名前・文字列定数 | 受理 | 受理 | 同じ |
| `"unknown"` / `"1.5"` | 受理（名前照合も失敗すれば null） | 受理（文字列を保持） | 同じ。数値**文字列**へ nextInt の制約をかけない |
| `null` | 受理 | 受理 | 同じ |
| `[]` / `{}` | id付き `-32700` | id付き `-32700` | 同じ code/message/id。Gson 固有 error.data は存在・型だけ確認 |
| `true` / `false` | id付き `-32700` | 受理（Gson String） | 同じ。整数/文字列 enum を区別する |

全欄の個別実測（各18入力、両JDKの結果が一致）:

| capabilities 以下の欄 | 種類 | JDK17 / JDK21: 受理 / エラー / 無応答 |
| --- | --- | --- |
| `textDocument.completion.completionItemKind.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.completion.completionItem.insertTextModeSupport.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.completion.insertTextMode` | integer | 10 / 4 / 4 |
| `textDocument.completion.completionItem.tagSupport.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.documentSymbol.symbolKind.valueSet[]` | integer | 10 / 4 / 4 |
| `workspace.symbol.symbolKind.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.documentSymbol.tagSupport.valueSet[]` | integer | 10 / 4 / 4 |
| `workspace.symbol.tagSupport.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.publishDiagnostics.tagSupport.valueSet[]` | integer | 10 / 4 / 4 |
| `textDocument.rename.prepareSupportDefaultBehavior` | integer | 10 / 4 / 4 |
| `textDocument.completion.completionItem.documentationFormat[]` | string | 16 / 2 / 0 |
| `textDocument.hover.contentFormat[]` | string | 16 / 2 / 0 |
| `textDocument.signatureHelp.signatureInformation.documentationFormat[]` | string | 16 / 2 / 0 |
| `textDocument.foldingRange.foldingRangeKind.valueSet[]` | string | 16 / 2 / 0 |
| `textDocument.codeAction.codeActionLiteralSupport.codeActionKind.valueSet[]` | string | 16 / 2 / 0 |
| `textDocument.semanticTokens.formats[]` | string | 16 / 2 / 0 |
| `textDocument.semanticTokens.tokenTypes[]` | string | 16 / 2 / 0 |
| `textDocument.semanticTokens.tokenModifiers[]` | string | 16 / 2 / 0 |
| `workspace.workspaceEdit.resourceOperations[]` | string | 16 / 2 / 0 |
| `workspace.workspaceEdit.failureHandling` | string | 16 / 2 / 0 |
| `general.positionEncodings[]` | string | 16 / 2 / 0 |

全6キー順も独立 oracle で区別する。`params` が `method` より先の3順では、Java は
JsonTreeReader / LazilyParsedNumber による遅延変換を使い、整数 enum の `1.5`（切捨て）や
巨大数（int への折返し、未知定数は null）も受理する。native が拒否していたこの成功経路を
互換化した。Ext はこれらの client enum 値を消費しないため、観測するのは受理・応答と設定・文書の状態。
遅延変換では Gson NumberLimits の scale の絶対値10000未満を維持し、
`1e9999` / `1e-9999` は受理、`1e10000` / `1e-10000` / `0e10000` の無応答には native の決定的エラーを返す。
この scale 検査は遅延変換だけのもので、`method` が先の stream 経路（JsonReader.nextInt の double 往復）では
`1e-10000` / `0e10000` / `1e-9999` は 0 として受理し、`1e9999` は Infinity で無応答となる。
レビューで、PR 初版が遅延変換の検査を stream 経路にも掛け、Java が受理するこれらを過剰拒否していたことを
両JDKの実stdioで確認して修正した。また Gson の lenient JsonReader は1024字の buffer を埋める数値 token を
unquoted STRING として返すため、1024字以上の数値は両経路で名前照合（未知は null）となり受理される。
NumberLimits の長さ10000字の上限はこの規則より先に到達しないので検査しない（1023字の `1.5000…` は
stream で無応答・遅延で受理、1024字は両経路で受理）。
`method → params → id` では token 型違いの parse error も id が回復できず無応答となる。
これも #1001 / Either と同じ恒久差であり、native は最終id付きの決定的エラーを維持する。

| 経路 | Java | native / 判断 |
| --- | --- | --- |
| method が先、整数 enum の非整数・int外数値 | 無応答 | 元id付き `-32700` を維持する恒久差。client を停止させない |
| params が先、整数 enum の通常の非整数・巨大数 | 受理 | 遅延変換の受理へ修正。Java の成功を過剰拒否しない |
| params が先、Gson NumberLimits を超える数値 | 無応答 | 決定的 `-32700` の恒久差 |
| method が先、double で厳密な整数になる `1e-10000` / `0e10000` | 受理 | 受理（遅延変換の scale 検査を stream 経路へ掛けない） |
| 1024字以上の数値 token（両経路） | 受理（unquoted STRING） | 受理 |
| request DTO の整数 enum（completion の `context.triggerKind` 等） | 上と同じ stream / 遅延の規則 | 同じ経路判定で揃える。codeAction / signatureHelp の応答は #901 の共通 fixture で検証 |
| token 型違い、id を読取り済み / 遅延変換 | id付き `-32700` | code/message/id が同じ |
| token 型違い、method→params→id | 無応答 | id 回復不能を移植しない恒久差 |

型表は同じ sources JAR の宣言と**各欄自身の Javadoc link**から enum の種類・定数を生成する。
106 DTO / 299欄は維持し、全体20 enum domain（ClientCapabilities は16 domain）を記録する。
整数 enum と String 定数クラスを区別し、未知値を閉じた集合として検査しない。
実測や fixture から型表を生成せず、手書きの欄名リストは製品 reader / 生成スクリプトに置かない。
独立 fixture の21欄と生成型グラフの全到達欄を照合し、継承・文字列定数 discovery もテストする。

既存必須 jsonrpc suite は **951→4104ケース**。全21欄×18入力×6キー順、
Gson scale 境界と1023/1024字の数値 token を list・scalar の2欄×全6キー順（stream / 遅延で別 oracle）、
completion の `context.triggerKind` の18入力×全6キー順、scalar/空配列/null の collection、
配列要素の container を検証する。
失敗 initialize は未初期化の同じ server で繰り返し、後続 request と initialize 再試行を確認する。
成功 initialize は全欄を同時に含む14セッションで別途確認する。configure の失敗には既定 profile
への変更を試み、旧 profile の VALIDATE gate・旧文書の全 hover/documentSymbol・新規文書の解析を
確認する。無応答は後続 barrier と共有1秒 deadline で遅延応答も拒否する。
Java server の `-Xmx8g`、runner の既定timeout20秒、self-hosted runs-on を維持する。
子プロセスは #1046 の TestProcesses.builder を使い、同じ helper source を test source の symlink で共有する。

通常の Integer DTO の遅延変換は下記の #1052 を参照。
全raw frame・全DTO adapterのparity完了、親 #885/#864/#111 の完了とはしない。

PR初版の直接stdio 3851件は JDK21 **85.819秒** / JDK17 **68.816秒**。
追加 enum 区間は **44.441秒 / 45.294秒**で、追加CI時間1分未満の目標内。
同じ固定Javaを使った変更前951件の JDK21 は42.091秒、suite全体の差は43.728秒だった。
レビュー後の4104件は、同じ固定Java（JDK21）・同じ時間帯（load average 約20）で直列に測り、
変更前951件 **26.85秒**、PR初版3851件 **72.16秒**、最終4104件 **79.66秒**（差 +52.8秒）。
JUnit の jsonrpc 待機は他の長い suite と同じ240秒（test timeout 300秒）に広げ、負荷時の誤失敗を避ける。
隔離m2の関係テストは両JDK各43件（failure/error/skip 0）、Rust workspaceは817件、
Pythonは222件＋585 subtestsが成功した。遅延enumの検査を従来の整数検査に戻す隔離mutationは
`jsonrpc/1031/initialize/limits/CompletionItemKind/1e-10000/1` で誤ってinitializeを成功させ、独立oracleが検出した。
レビューで追加した mutation（stream 経路に遅延検査を戻す・1024字規則を外す・request DTO を常に stream 扱い）は
それぞれ `accepted-initialize/1e-10000/0`、`configure/limits/CompletionItemKind/1.5/len1024/0`、
`request/CompletionTriggerKind/1.5/1` で検出された。


### 通常 Integer DTO の遅延変換（#1052）

LSP4J 0.23.1 / Gson 2.13.2、固定 Java `384fcf3eb1c0ce3e207ac580cec5fcac4b478b34` の
実 stdio を参照する。#1031 の最終 params の経路判定を Position、didOpen/didChange の version、
contentChanges の range/rangeLength、initialize/configure の processId と ClientCapabilities、
生成型表にある request DTO の Integer 欄で共有する。読み取りと dispatch が同じ変換を使い、
hover と navigation は実際に変換された line/character で位置を解決する。

| 入力・境界 | method が先（JsonReader） | params が先（JsonTreeReader） |
| --- | --- | --- |
| `1.5` / `-1.5` | `-32700` | 0 に向けて切り捨て、1 / -1 |
| `4294967297` / `4294967297.9` / `18446744073709551617` | `-32700` | 下位32 bitを符号付き int として保持し、すべて1 |
| `"1"` / `"١"` | 1 | 1 |
| `"1.0"` / `"1e0"` / `" 1"` / `"0x1p0"` | double fallback で1 | Integer.parseInt で `-32700` |
| `1e-9999` / `1e-10000` / `0e10000` | double で0 | `1e-9999` は0。後二者は Gson NumberLimits の scale 制限で `-32700` |
| `1e9999` / `1e10000` | `-32700` | 前者は32 bitで0。後者は scale 制限で `-32700` |
| 1023字 / 1024字の `1.000…e0` | 両方1 | 1023字なら1、1024字なら unquoted STRING が Integer.parseInt で `-32700` |
| `null` / 省略、配列・オブジェクト・真偽値 | primitive Position 欄は既定値0、nullable Integer は null。配列・オブジェクト・真偽値は `-32700` | 同じ |
| workDoneToken、partialResultToken | 数値分岐は Integer。文字列分岐と1024字以上の unquoted STRING は String | 同じ分岐で数値だけ遅延 Integer 変換 |

Java が応答する場合は id/code/message/result を一致させる。method→params→id で Integer の
変換が失敗すると Java reader は id を回復できず無応答となる。#1001 と同じ恒久差として、
クライアントが応答を待ち続けないよう native は元id付き `-32700 Message could not be parsed.` を返す。
型不正の通知は適用されず、診断を発行せずに直前の文書を保持する。version は DTO の変換後に
サービスが捨てる値なので、文書が開くか更新されるかと診断の `version: 0` で観測する。
range/rangeLength も Full sync では使わないが、後続 change を含め DTO 全体の変換を先に確認する。

既存必須 jsonrpc suite を **4104→4231ケース**へ拡張する。手書き raw frame と、文法上の
参照・定義位置および変換規則に基づく独立 oracle を使う。代表値の全6キー順、符号や指数原表記を
含む1023 / 1024字境界、変換後の定義位置と負の hover 位置、未初期化の維持と initialize 再試行、
configure 失敗後の旧 profile の VALIDATE gate と旧文書、後続 request を確認する。Java の無応答は
後続 barrier と1秒 deadline で照合する。#901 は codeAction / signatureHelp の製品機能を追跡する。

### 本文の失敗 provenance（#1048）

前述のヘッダー限定経路を、`failure/graph.rs` のbootstrap graph replayへ拡張した。
基準 `d8af6d9b` の構造に、master `ce26e979` に含まれる `@predicate`（#1006）の追加を反映する。
`BootstrapFailureGraph` はJavaのparser構造だけを抽出する。診断応答やfixtureを入力にしない。
364ノードの名前・子順・terminal hint・文字集合・反復境界を固定し、必須の
`authoringDataMatchesTheJavaReference` でJava構造との完全一致を検査する。
通常parserへの計測追加、JVM起動、新crate、resolver境界の変更はない。

Chainのrollback、Choiceの先着、反復の終端失敗、Notの成功時の診断取消し、quoteの反転、
commentの終端試行を再現する。候補は失敗parserから深さ2まで展開し、innermost terminalを加え、
空欄除去・重複除去・整列・上限20を適用する。同位置の最深frameを選び、同深度なら先着を保つ。
匿名classの空名を候補に加えない。bootstrapにはGrammarRuleがないためstack欄・relatedInformationは不在。
基底LSPのParseContextはmapper用のPARAMETERIZED_SYNTAX状態を設定しない。
そのためparameterized宣言があっても呼出しは通常の参照とgroupとして認識し、複数引数のcommaで失敗する。
mapper状態を混入してより先へ進む誤りを6件の独立fixtureで検出する。
lexical bodyは構文だけを認識し、CHAR_RANGE等の値検証でsyntax成功を取り消さない。

独立した本文39ケースを `syntax-status.json` の `bodyFailures` に追加した。
不完全mapping/FQN/group/引用符、EOFコメント、parameterized call、複数grammarの成功prefix、
不正文字、LF/CR/CRLF、非BMPのUTF-16位置を全JSONで比較する。
本文先頭・group先頭では20を超える候補が出るため、実stdioでも切捨てを検査する。
既存114件を保持し全153件へ拡張した。hover-only 9件はsyntax全JSONの証拠に数えない。
探索用に9文法の611個のprefixも両実serverへ送りsyntax診断の差がないことを確認したが、
これは独立oracleの代替にはしない。意味診断の差1件は #893 の対象。

正常5入力は各backendの同一process内で20周warmup後100周、master/HEADの順序を交互に測定した。
中央値（ms）はmaster `[0.624, 0.744, 0.684, 0.713, 0.677]`、変更版
`[0.633, 0.753, 0.702, 0.701, 0.687]`。最大差約2.6%であり、大きな退行は観測していない。
性能改善の主張や #197 のfreeze解除はしない。
replay接続除去・候補展開深さ1・上限19・同深度後着の4 mutationに加え、mapper状態を使う誤りも実stdio suiteで検出する。
深さ1024では不完全な診断を返さず、2 MiB stackで安全に打ち切る。
この資源失敗時の文書状態とmapper値失敗のhoverは #1050、import先本文は次の #1049、
全体の残差と監査は #894/#1024および親issueで継続する。

追加39ケースの実stdio区間はJDK21で0.630秒、JDK17で0.842秒。
JDK17は同一Java sourceを `--release 17` で再コンパイルし、構造照合と153件の実stdioを
JUnit 2件・failure/error/skip 0で実行した。packaged VSIXの両backendにも同じ独立fixtureから
mapping・未終端quote・非BMP不正文字の3件を送り、表示message/severity/source/rangeと修復を検査する。

### import 先の失敗本文（#1049）

Java の editor は import 先を `UBNFMapper` で読み、例外の `getMessage()` を宣言範囲の `E-MODULE` に載せる。
native は通常 frontend の `行:列: message` を載せていた。`failure/mapper.rs` で Java の文面へ揃える。

| 失敗 | Java の文面 | native の求め方 |
|---|---|---|
| root の失敗 | `UBNF パース失敗: ` + 先頭80 UTF-16単位 | graph replay の root 失敗 |
| 残入力 | `UBNF パース失敗: line L, column C に未消費の入力があります: ` + 残り80 UTF-16単位 | replay の消費長。行は LF だけ、列は UTF-16 |
| 文字クラスの値 | `E-TOKEN-… at code points [s,e), line L, column C` | frontend の値エラーの span |
| v2 でない CHAR_RANGE | `CHAR_RANGE token N minimum/maximum must be …`、`… requires minimum <= maximum` | 値エラーの位置より前の字句 |
| REGEX の廃止 | `E-REGEX-RETIRED: … at code points …` | 同上（trivia を除いた長さ） |
| `@eval` の重複 | `duplicate @eval argument K` | frontend の値エラー |
| parameterized 規則 | `E-PARAM-…: … (line L, column C)` | frontend の展開エラー |
| frame 上限 | `ULX-PARSE-DEPTH-LIMIT: active parser frames exceed 1024 at code-point offset N` | replay の 1025 個目の frame の位置 |

値の失敗は全文の syntax が成功した後だけ報告する。
Java の keyword は語の境界を要求しない。`grammarT{…}`・`tokenA ::= …` は受理され、`ANYoot R ::= …` は
拒否される。native が1つの名前と読み、Java が keyword で切る可能性のある綴り（`token…` の宣言、`= ANY…`／`EOF…`／`EMPTY…`、
`@predicate…`／`@namePredicate…`）があるとき、または括弧の入れ子が深いときだけ、成功した場合も recognizer を動かす。受理なら `parse_source_with_breaks` が原文の位置のまま識別子を区切る。
それ以外の成功した import には、字句の走査のほかに処理を加えない。

JSON package の本文にある単独サロゲートは保持し、文面に写すときだけ UTF-8 の出力と同じく `?` になる。
editor は Java と同じく AST を link するので、複数 grammar の位置 wrapper を除く処理は要らなくなった。

手書き34件（`syntax-status.json` の `moduleParses`）を実 stdio の全JSONで照合する。期待値は Java のソースの
文面から書き、応答から生成しない。期待値を書いた後の探索として、壊した import 4,000件と手書き130件も両 server へ
送り、差がないことを確かめた（独立 oracle の代わりにはしない）。

editor 用の解析は規則本体の入れ子を256段まで組み立てる（#893）。Java の 1024 frame の上限はそれより浅いので、
native だけの上限には届かない。

### hover と編集権限の構文認識（#1050）

Java の editor は1つの文書を独立に2回 parse する。native も `failure::document` で2つに分けた。

| | base LSP の `doParse` | `UBNFMapper.parseWithSource` |
|---|---|---|
| 決めるもの | `ULX-PARSE-001`、fallback hover（`Valid UBNF` / `Parse error at offset N`） | AST、検証、索引、rename などの編集権限 |
| parameterized の宣言 | 知らない。複数引数の呼出しは `,` で失敗する | 知っている |
| 値の失敗（REGEX 廃止、CHAR_RANGE、`@eval` 重複、`E-PARAM-…`） | 影響しない | AST なし。例外の本文は捨てられる |

そのため、値だけが失敗した文書は診断なし・hover `Valid UBNF`・rename 拒否になる。失敗の本文を知らせないのは
親切とは言えないが、Java の editor と同じ応答にする。import 先の同じ失敗は `E-MODULE` に載る（#1049）。
複数引数の呼出しは構文診断と検証診断の両方が出る。

- **keyword の境界**: Java の keyword は語の境界を要求しない。`grammarA{}`・`tokenX ::= …` を受理し、
  `token A = ANYoot` を拒否する。`@root` などの引数なし annotation は境界を検査するので `@rootR` は1つの名前である。
  keyword が名前に続く宣言の位置は、`UbnfEditorIndex` の `\bgrammar\s+` などの検索では見つからない。
  Java と同じく宣言なし（診断は文書先頭、rename 拒否）にする。
- **資源上限**: 1024 frame を超える文書では Java の didOpen / didChange が例外になり、文書を保存せず、
  publish もせず、importer も更新しない。native も同じく前の文書を保つ。上限に届く可能性は括弧の入れ子だけで判定し、
  届きうるときだけ replay で確かめる。
- **import の回復**: mapper が失敗した文書の import は、Java の正規表現 `@import\s+…\s+from\s+'…'` と同じ範囲だけを読む。
  NUL を含むパスは `Nul character not allowed: …`。

追加17件（`syntax-status.json` の `recognition` 16件と資源上限の手順）は、診断の全JSON・文末の hover・rename の拒否を
実 stdio で照合する。期待値は Java のソースから書き、応答から生成しない。探索としては keyword の連結・分断
5,678件と乱数の壊した文法2,400件を両 server に送った（独立 oracle の代わりにはしない）。

graph replay は候補名の集合を毎回作っていたため、実用の文法（`ubnf.ubnf`、約15KB）で1回約100msかかっていた。
失敗した節点を bit 集合で持ち、名前は最後に展開する形にして約8msになった。正常な文法では recognizer を動かさない。

### syntax failure provenance の完了条件（#1024）

| 完了条件 | 満たしたもの |
|---|---|
| 失敗時専用の recognizer で、期待候補の展開・innermost terminal・整列と上限20・deepest parser・UTF-16 位置・キーの有無を再現する | `failure/graph.rs` の replay（ヘッダー、#1048 の本文）。364ノードの構造は必須の `authoringDataMatchesTheJavaReference` で Java と照合する |
| 独立した全JSON oracle を両実 stdio（JDK 17 / 21）で検査する | `syntax-status.json` の全205件。期待値は手書きで、応答から作らない |
| fallback hover と構文認識を統合し、値の失敗で root の成功を消さない | #1050 の `failure::document` |
| import 先の失敗を全 `E-MODULE` JSON で比較する | #1049 の `moduleParses` 34件と、#894 の module / package 30形 × LF / CRLF |
| 正常入力で退行しない | 下の計測 |
| 第一段の限定一致を完全一致にする | baseline 175件の構文エラーと module error も、診断の全 JSON を比べる。`syntax-accept-reject-only` のラベルを廃止した |
| packaged VSIX | 診断3件（#1048）に、base だけの構文失敗と、値だけの失敗（診断なし・`Valid UBNF`）を加え、両 backend で検査する |

正常な文書を開くときの時間を、入力ごとに新しい server で測り直した。シンボルごとに JSON の範囲を組み立てて
複製していたため、規則の多い文書（`ubnf.ubnf`）が遅くなっていた。範囲を小さな構造体にし、字句の文字列と走査の複製を減らした。

release build、20周の warmup 後 200周、master `ce26e979` と同じ入力を交互に送った中央値（ms、2回）:

| 入力 | master | この変更 |
|---|---|---|
| 小さい文法 | 0.127 / 0.129 | 0.124 / 0.122 |
| parameterized | 0.141 / 0.139 | 0.181 / 0.169 |
| `ubnf.ubnf`（約13KB） | 3.864 / 3.521 | 3.948 / 3.645 |
| `boundaries.ubnf` | 0.167 / 0.163 | 0.159 / 0.155 |
| CRLF・非BMP | 0.131 / 0.142 | 0.128 / 0.140 |

共用マシンの load average は約50で、差の数%は揺れの範囲である。

recognizer を必要としない文書で増えるのは、字句の走査だけである。parameterized の文書は、base LSP の parse を
別に行うため、この処理の分だけ時間が増える。通常の parser（`unlaxer_ubnf::parse`）に処理は加えていない。

`@ typeof` のような綴りと URI の全域は[入力の境界](#入力の境界902)で扱う。
